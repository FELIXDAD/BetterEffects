//! The optional Roto model. Only an explicit Download may use the network.
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::Read as _,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    Problem, Product, fetch,
    signature::{Statement, to_hex},
};

pub const FILE: &str = "BAE-ROTO-1.0.0-etam-ti512.zip";
const VERSION: &str = "1.0.0";
const LIMIT: u64 = 40_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Inspect,
    Use,
    Download,
    Remove,
}
pub enum State {
    Ask,
    Missing,
    /// Valid on disk. Neither Inspect nor Download retains a model.
    Installed,
    /// Hand these bytes to the renderer. Never reopen the path after verification.
    Ready(Vec<u8>),
}

fn signed(text: &str, product: &Product) -> Result<Statement, Problem> {
    Statement::read(text, &product.keys)
        .filter(|s| {
            s.product == "BAE-ROTO"
                && s.version == VERSION
                && s.file == FILE
                && (1..=LIMIT).contains(&s.size)
        })
        .ok_or(Problem::NotSigned)
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, Problem> {
    let mut file = fs::File::open(path).map_err(|e| Problem::of(&e, path))?;
    let size = file.metadata().map_err(|e| Problem::of(&e, path))?.len();
    if size > limit {
        return Err(Problem::Damaged);
    }
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)
        .map_err(|e| Problem::of(&e, path))?;
    Ok(bytes)
}

fn load(dir: &Path, product: &Product, action: Action) -> Result<State, Problem> {
    let signature = read(&dir.join("model.sig"), 2048)?;
    let s = signed(
        std::str::from_utf8(&signature).map_err(|_| Problem::NotSigned)?,
        product,
    )?;
    let path = dir.join("model.zip");
    if action != Action::Use {
        let io = |e| Problem::of(&e, &path);
        return if fs::metadata(&path).map_err(io)?.len() == s.size && s.is_of(&path).map_err(io)? {
            Ok(State::Installed)
        } else {
            Err(Problem::Damaged)
        };
    }
    let bytes = read(&path, s.size)?;
    if bytes.len() as u64 != s.size || to_hex(&Sha256::digest(&bytes)) != s.sha256 {
        return Err(Problem::Damaged);
    }
    Ok(State::Ready(bytes))
}

/// The shell runs all operations on a worker, including a cached load.
pub fn run(
    data: &Path,
    action: Action,
    product: &Product,
    stop: &AtomicBool,
) -> Result<State, Problem> {
    let root = data.join("roto");
    let io = |e| Problem::of(&e, &root);
    fs::create_dir_all(&root).map_err(io)?;
    let _lock = crate::state::locked(&root.join("download.lock"))
        .map_err(io)?
        .ok_or(Problem::Elsewhere)?;
    let dir = root.join(VERSION);
    let partial = root.join(format!("{VERSION}.part"));
    if dir.is_symlink() || partial.is_symlink() {
        return Err(Problem::Damaged);
    }
    let clear = |path: &Path| -> Result<(), Problem> {
        if path.exists() {
            for name in ["model.zip", "model.sig"] {
                let file = path.join(name);
                if file.exists() {
                    fs::remove_file(file).map_err(io)?;
                }
            }
            fs::remove_dir(path).map_err(io)?;
        }
        Ok(())
    };
    let asked = root.join("asked");
    if matches!(action, Action::Use | Action::Inspect) {
        if dir.exists() {
            return load(&dir, product, action);
        }
        if action == Action::Inspect {
            return Ok(State::Missing);
        }
        return match fs::File::create_new(asked) {
            Ok(_) => Ok(State::Ask),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(State::Missing),
            Err(e) => Err(io(e)),
        };
    }
    if !asked.exists() {
        fs::File::create_new(asked).map_err(io)?;
    }
    if action == Action::Remove {
        clear(&dir)?;
        clear(&partial)?;
        return Ok(State::Missing);
    }
    if dir.exists()
        && let Ok(model) = load(&dir, product, action)
    {
        return Ok(model);
    }
    let url = |base: &str| format!("{base}/download/roto-v{VERSION}/{FILE}");
    let (text, claim) = fetch::first(&product.releases, |base| {
        if stop.load(Ordering::Relaxed) {
            return Err(Problem::Stopped);
        }
        let text = fetch::text(&format!("{}.sig", url(base)), 2048)?;
        let claim = signed(&text, product)?;
        Ok((text, claim))
    })?;
    let urls: Vec<_> = product.releases.iter().map(|base| url(base)).collect();
    fs::create_dir_all(&partial).map_err(io)?;
    let archive = partial.join("model.zip");
    fetch::verified(
        &urls,
        &archive,
        claim.size,
        fetch::Control::Stop(stop),
        &|_| {},
        &|| claim.is_of(&archive).map_err(io),
    )?;
    if stop.load(Ordering::Relaxed) {
        return Err(Problem::Stopped);
    }
    fs::write(partial.join("model.sig"), text).map_err(io)?;
    clear(&dir)?;
    fs::rename(partial, dir).map_err(io)?;
    Ok(State::Installed)
}
