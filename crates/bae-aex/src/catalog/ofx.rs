//! An OpenFX file supplies its own effect list. Use the same on-disk records,
//! process supervision and rendering nodes as other isolated image effects.
use super::*;
use bae_aex_host::catalog::{Answer, Query};

pub(crate) fn helper() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return crate::runner_exe();
    }
    let path = std::env::var_os("BAE_OFX_RUNNER")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                std::env::current_exe()
                    .ok()?
                    .with_file_name(bae_ofx_host::RUNNER),
            )
        })?;
    path.is_file().then_some(path)
}

pub(super) fn register(
    registries: &AppEffectRegistries,
    notices: &Notices,
    cache_file: &CacheFile,
    known: &Known,
    done: &mut Registered,
    again: bool,
) -> Vec<String> {
    let Some(startup) = &known.startup else {
        return vec![];
    };
    let Some(root) = bae_ofx_host::roots().into_iter().find(|p| p.is_dir()) else {
        return vec![];
    };
    let mut names = Vec::new();
    let mut scan = || -> Result<(), RunnerError> {
        let runner = helper()
            .ok_or_else(|| RunnerError::Start(format!("{}: {NO_RUNNER}", bae_ofx_host::RUNNER)))?;
        let file = cache_file.path.with_file_name("ofx-plugins.json");
        let mut catalog = Runner::start_catalog(&runner)?;
        let Answer::Paths(bundles) = catalog.catalog(Query::Open(file.clone(), again))? else {
            return Err(bad_reply());
        };
        let learned = Arc::new(crate::learned::Learned::load(
            file.with_file_name("ofx-learned.json"),
        ));
        for path in bundles {
            if !startup.enabled(&path) {
                continue;
            }
            let now = stamp(&path);
            let mut answer =
                catalog.catalog(Query::Get(path.clone(), blocked_quarantine(&path)))?;
            while let Answer::Inspect = answer {
                let read = Runner::start_for(&runner, &path).and_then(|mut r| {
                    r.watch_cpu(bae_platform::process::cpu_time);
                    r.stay_in_background(bae_platform::process::lower_priority);
                    r.describe(&path)
                });
                answer = catalog.catalog(match read {
                    Ok(entries) => Query::Results(entries),
                    Err(RunnerError::Crashed(why)) => Query::Crash(why),
                    Err(RunnerError::CudaCrashed) => Query::CudaCrash,
                    Err(e) => Query::Results(vec![Err(e.to_string())]),
                })?;
            }
            let Answer::File(effects, detail) = answer else {
                return Err(bad_reply());
            };
            let mut failures = Vec::new();
            for (index, item) in effects.into_iter().enumerate() {
                let mut info = match item {
                    Ok(info) => info,
                    Err(why) => {
                        failures.push(why);
                        continue;
                    }
                };
                let Some(def) = info.native.take() else {
                    continue;
                };
                let name = &def.match_name;
                if names.contains(name) {
                    continue;
                }
                let source = (path.clone(), index as u32, now);
                if known.effects.lock().get(name) == Some(&source) {
                    names.push(name.clone());
                    continue;
                }
                let name = name.clone();
                let ready = match prepare_defined(
                    registries,
                    notices,
                    &runner,
                    (&path, index as u32),
                    *def,
                    &info,
                    &learned,
                    &OFF.lock(),
                ) {
                    Ok(Some(ready)) => ready,
                    Ok(None) => continue,
                    Err(why) => {
                        failures.push(why);
                        continue;
                    }
                };
                match publish(registries, &name, ready) {
                    Ok(()) => {
                        known.effects.lock().insert(name.clone(), source);
                        names.push(name);
                        done.effects += 1;
                    }
                    Err(why) => failures.push(why),
                }
            }
            if !failures.is_empty() {
                let why = failures.join("\n");
                done.problems.push(why.clone());
                known.failure(
                    Unused {
                        path,
                        why,
                        effects: vec![],
                    },
                    notices,
                    detail,
                );
            }
        }
        if !matches!(catalog.catalog(Query::Close)?, Answer::Closed) {
            return Err(bad_reply());
        }
        Ok(())
    };
    if let Err(e) = scan() {
        let why = e.to_string();
        done.problems.push(why.clone());
        known.failure(
            Unused {
                path: root,
                why,
                effects: vec![],
            },
            notices,
            None,
        );
    }
    names
}

fn bad_reply() -> RunnerError {
    RunnerError::Failed("Invalid OpenFX catalog response".into())
}

#[cfg(test)]
mod tests;
