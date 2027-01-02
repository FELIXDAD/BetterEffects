//! Trusted bundle index. No dynamic loading and no shared images in this process.
use bae_aex_host::catalog::{
    Answer, Effects, IndexCache, IndexReply, IndexRequest, Prepared, ProbeReply, Query,
    read_cached, stamp,
};
use bae_aex_host::ipc::RunnerError;
use bae_ipc::{protocol_output, read_message, write_message};
use std::cell::{Cell, RefCell};
use std::io;

struct Channel {
    input: io::StdinLock<'static>,
    output: std::fs::File,
}

impl Channel {
    fn next(&mut self) -> io::Result<Query> {
        let bytes = read_message(&mut self.input)?;
        let IndexRequest::Catalog(query) =
            bae_model::read_json(&bytes).map_err(io::Error::other)?;
        Ok(query)
    }
    fn send(&mut self, answer: Answer<Prepared>) -> io::Result<()> {
        write_message(&mut self.output, &IndexReply::Catalog(answer))
    }
    fn inspect(&mut self) -> io::Result<Result<Effects<Prepared>, RunnerError>> {
        self.send(Answer::Inspect)?;
        Ok(match self.next()? {
            Query::Results(message) => match bae_model::read_json(message.as_bytes()) {
                Ok(ProbeReply::Described(items)) => Ok(items),
                Ok(ProbeReply::Failed(error)) => Err(RunnerError::Failed(error)),
                Err(error) => Err(RunnerError::Crashed(format!(
                    "invalid OpenFX response: {error}"
                ))),
            },
            Query::Failed(error) => Ok(vec![Err(error)]),
            Query::Crash(why) => Err(RunnerError::Crashed(why)),
            Query::CudaCrash => Err(RunnerError::CudaCrashed),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}

/// Read the same cache as AE, asking the editor to supervise only the misses.
/// A disconnected editor must not become a persistent plug-in failure.
pub fn catalog() -> io::Result<()> {
    let mut pipe = Channel {
        input: io::stdin().lock(),
        output: protocol_output()?,
    };
    let Query::Open(file, again) = pipe.next()? else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let cache = IndexCache::open(&file, &std::env::current_exe()?).shared();
    let mut bundles = bae_ofx_host::discover(&bae_ofx_host::roots());
    bundles.sort_by_cached_key(|(path, _)| {
        let c = cache.lock();
        let now = stamp(path);
        if c.files.get(path).is_some_and(|f| f.stamp == now) {
            0
        } else if c.silent.get(path) == Some(&now) {
            2
        } else {
            1
        }
    });
    pipe.send(Answer::Paths(
        bundles.iter().map(|(p, _)| p.clone()).collect(),
    ))?;
    // The editor can skip disabled files but cannot request arbitrary paths.
    let mut paths = bundles.into_iter();
    loop {
        let (path, blocked) = match pipe.next()? {
            Query::Get(path, blocked) => (path, blocked),
            Query::Close => break,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let Some((_, group)) = paths.find(|(p, _)| *p == path) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let channel = RefCell::new(&mut pipe);
        let disconnected = Cell::new(None);
        let inspect = |_: &std::path::Path, _| {
            channel.borrow_mut().inspect().unwrap_or_else(|e| {
                disconnected.set(Some(e));
                Err(RunnerError::Failed(String::new()))
            })
        };
        let (mut entries, detail) = read_cached(
            &cache,
            &inspect,
            &path,
            &[],
            stamp(&path),
            false,
            again,
            blocked,
        );
        if let Some(e) = disconnected.take() {
            return Err(e);
        }
        for entry in &mut entries {
            if let Ok(info) = entry {
                let name = info.get("match_name").and_then(Prepared::as_str);
                let native = info
                    .get("native")
                    .and_then(|d| d.get("match_name"))
                    .and_then(Prepared::as_str);
                if name != native || !name.is_some_and(|id| id.starts_with("ofx/")) {
                    *entry = Err("Invalid OpenFX description".into());
                    continue;
                }
                if !group.is_empty() {
                    info["native"]["category"] =
                        Prepared::String(format!("{}/{}", bae_ofx_host::CATEGORY, group));
                }
            }
        }
        pipe.send(Answer::File(entries, detail))?;
    }
    cache.lock().write(&file);
    pipe.send(Answer::Closed)
}
