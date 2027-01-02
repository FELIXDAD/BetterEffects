//! An OpenFX file supplies its own effect list. Use the same on-disk records,
//! process supervision and rendering nodes as other isolated image effects.
use super::*;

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
    let mut bundles = bae_ofx_host::discover(&bae_ofx_host::roots());
    if bundles.is_empty() {
        return vec![];
    }
    let Some(runner) = helper() else {
        for (path, _) in bundles {
            known.failure(
                Unused {
                    path,
                    why: format!("{}: {NO_RUNNER}", bae_ofx_host::RUNNER),
                    effects: vec![],
                },
                notices,
                None,
            );
        }
        return vec![];
    };
    let file = cache_file.path.with_file_name("ofx-plugins.json");
    let cache = Mutex::new(Cache::open(&file, &runner));
    // Publish warm files before opening any code, silent files last.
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
    let exe = runner.clone();
    let describe: Describe = Box::new(move |path, _| {
        let mut r = Runner::start_for(&exe, path)?;
        r.watch_cpu(bae_platform::process::cpu_time);
        r.stay_in_background(bae_platform::process::lower_priority);
        // An unsupported host, licence request or hidden window ends this attempt.
        // Leave the diagnosis in the cache until the file changes or an explicit rescan.
        r.describe(path)
    });
    let learned = Arc::new(crate::learned::Learned::load(
        file.with_file_name("ofx-learned.json"),
    ));
    let mut names = Vec::new();
    for (path, group) in bundles {
        if !startup.enabled(&path) {
            continue;
        }
        let now = stamp(&path);
        let (effects, detail) = read_file(&cache, &describe, &path, &[], now, false, again);
        let mut failures = Vec::new();
        for (index, item) in effects.into_iter().enumerate() {
            let info = match item {
                Ok(info) => info,
                Err(why) => {
                    failures.push(why);
                    continue;
                }
            };
            let Some(mut def) = info.native else { continue };
            let name = &def.match_name;
            if !name.starts_with("ofx/") || name != &info.match_name || names.contains(name) {
                continue;
            }
            let source = (path.clone(), index as u32, now);
            if known.effects.lock().get(name) == Some(&source) {
                names.push(name.clone());
                continue;
            }
            if !group.is_empty() {
                def.category = format!("{}/{}", bae_ofx_host::CATEGORY, group);
            }
            let plugin = Arc::new(Plugin::new(
                path.clone(),
                index as u32,
                def.name.clone(),
                runner.clone(),
                notices.clone(),
                name.clone(),
                learned.clone(),
            ));
            let mut effect = AexEffect::new((*def).clone(), plugin, info.params, info.caps);
            effect.registries = Some(registries.clone());
            let name = name.clone();
            let ready = Prepared {
                id: registry_id(&name).into_owned(),
                effect: Arc::new(effect),
                def: Arc::from(def),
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
    cache.lock().write(&file);
    names
}

#[cfg(test)]
mod tests;
