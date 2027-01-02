//! One set of source identities and destinations for the entire handoff.
//! Each project has its own resolution base and rewrite table. A queue of
//! unique files, not recursive calls to pack(), closes the graph.
use super::*;
use crate::collect::literal;
use bae_model::asset::join_relative;

pub(super) fn location(locator: &AssetLocator, file: &AssetFile) -> AssetLocation {
    if let Some(rel) = file.relative.as_ref().filter(|r| r.starts_with(ASSETS_DIR))
        && locator.package().is_some_and(|p| p.contains(rel))
    {
        return AssetLocation::Packaged { entry: rel.clone() };
    }
    locator.locate(file)
}

fn usage(stage: &Stage, path: &PrimPath) -> String {
    let labels: Vec<_> = path
        .ancestors()
        .filter_map(|p| {
            let v = stage.prim(&p)?;
            if !(v.is_a(&bae_model::PrimType::COMP) || v.is_a(&bae_model::PrimType::LAYER)) {
                return None;
            }
            v.value("name")?.as_str().map(str::to_owned)
        })
        .collect();
    if labels.is_empty() {
        path.to_string()
    } else {
        format!("{} ({path})", labels.join(" / "))
    }
}

fn problem(stage: &Stage, asset: &AssetEntry, detail: &str) -> (PrimPath, String) {
    let mut uses = asset
        .users
        .iter()
        .map(|p| usage(stage, p))
        .collect::<Vec<_>>()
        .join(", ");
    if uses.is_empty() {
        uses = asset.path.to_string();
    }
    (asset.path.clone(), format!("{uses} — {detail}"))
}

pub(super) fn members(
    locator: &AssetLocator,
    stage: &Stage,
    asset: &AssetEntry,
    at: &mut AssetLocation,
    issues: &mut Vec<(PrimPath, String)>,
) -> Result<Vec<FileSource>, PackageError> {
    let file = asset.file.as_ref().expect("file asset");
    let path = file
        .relative
        .as_deref()
        .filter(|_| !is_absolute(&file.original))
        .unwrap_or(&file.original);
    let mut files = match (&asset.sequence, &*at) {
        (None, AssetLocation::File { path: p, .. }) => {
            let mut absent = Vec::new();
            let others = crate::companions::walk(p, asset.pictures.as_deref(), &mut absent);
            for name in absent {
                issues.push(problem(stage, asset, &format!("{path} → {name}")));
            }
            std::iter::once(p.clone())
                .chain(others)
                .map(FileSource::Disk)
                .collect()
        }
        _ => locator.files(asset, at)?,
    };
    let Some(seq) = &asset.sequence else {
        if files.is_empty() {
            issues.push(problem(stage, asset, path));
        }
        return Ok(files);
    };
    if files.is_empty() {
        issues.push(problem(stage, asset, path));
        let candidate = if is_absolute(path) {
            PathBuf::from(path)
        } else {
            let Some(base) = locator.base_dir() else {
                return Ok(files);
            };
            join_relative(base, path)
        };
        // The frame in the file reference itself may be gone. An explicit
        // partial export must still keep all surviving frames.
        if candidate.parent().is_some_and(Path::is_dir)
            && let Ok(frames) = sequence::members_on_disk(&candidate, seq.pattern.as_deref())
            && let Some(first) = frames.first().filter(|p| p.is_file())
        {
            *at = AssetLocation::File {
                path: first.clone(),
                via: crate::FoundVia::Relative,
            };
            files = frames.into_iter().map(FileSource::Disk).collect();
        }
    }
    if seq.pattern.as_deref().is_some_and(|p| p.starts_with("*.")) || files.is_empty() {
        return Ok(files);
    }
    let Some(n) = sequence::parse(&files[0].file_name()) else {
        return Ok(files);
    };
    // A user-selected search folder may hold only the missing frames.
    // Keep the existing frames, and never pick one of two namesakes.
    if !locator.resolver.search_dirs.is_empty() {
        let mut have = std::collections::BTreeMap::new();
        for f in files.drain(..) {
            if let Some(frame) = sequence::parse(&f.file_name()) {
                have.insert(frame.number, f);
            }
        }
        let mut extra = HashMap::new();
        let low = *have.keys().next().unwrap_or(&n.number);
        let high = *have.keys().next_back().unwrap_or(&n.number);
        for dir in &locator.resolver.search_dirs {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for e in entries.flatten() {
                let Some(frame) = sequence::parse(&e.file_name().to_string_lossy()) else {
                    continue;
                };
                if (low..=high).contains(&frame.number)
                    && !have.contains_key(&frame.number)
                    && frame.same_sequence(&n)
                    && e.path().is_file()
                {
                    extra
                        .entry(frame.number)
                        .and_modify(|candidate| *candidate = None)
                        .or_insert(Some(FileSource::Disk(e.path())));
                }
            }
        }
        have.extend(extra.into_iter().filter_map(|(i, f)| Some((i, f?))));
        files.extend(have.into_values());
    }
    let mut expected = n.number;
    let mut end = None;
    if file.trim_start.is_none()
        && let Some(view) = stage.prim(&asset.path)
    {
        if view
            .value(crate::collect::attrs::SEQUENCE_FIRST_FRAME)
            .is_some()
        {
            expected = seq.first_frame;
        }
        if let (Some(Value::FrameRate(rate)), Some(Value::Time(d))) =
            (view.value("frame_rate"), view.value("duration"))
            && rate.num > 0
            && rate.den > 0
            && d.0 > 0
        {
            end = Some(expected.saturating_add(rate.time_to_frame(*d)));
        }
    }
    let frame = |i: i64| format!("{}{:0width$}{}", n.prefix, i, n.suffix, width = n.digits);
    for value in files
        .iter()
        .filter_map(|f| sequence::parse(&f.file_name()).map(|n| n.number))
        .chain(end)
    {
        if value > expected {
            let mut range = frame(expected);
            if value > expected.saturating_add(1) {
                range.push_str(&format!(" … {}", frame(value - 1)));
            }
            issues.push(problem(stage, asset, &format!("{path} → {range}")));
        }
        expected = expected.max(value.saturating_add(1));
    }
    Ok(files)
}

pub(super) fn tokens(source: &str, mut visit: impl FnMut(std::ops::Range<usize>, String)) {
    if !source.contains(['\'', '"', '\x60']) {
        return;
    }
    for (span, kind) in bae_anim::expression_tokens(source) {
        if kind == bae_anim::ExpressionToken::String
            && !source[..span.start]
                .trim_end()
                .strip_suffix('(')
                .is_some_and(|s| {
                    ["footage", "comp", "thisProject.item"]
                        .iter()
                        .any(|name| s.trim_end().ends_with(name))
                })
            && let Some(text) = literal(&source[span.clone()])
        {
            visit(span, text);
        }
    }
}

pub(super) fn rewrite(text: &str, links: &HashMap<String, String>, from: &str) -> Option<String> {
    if links.is_empty() {
        return None;
    }
    if let Some(new) = links.get(text) {
        return Some(format!("{from}{new}"));
    }
    let mut out = String::new();
    let mut last = 0;
    tokens(text, |span, value| {
        if let Some(new) = links.get(&value) {
            out.push_str(&text[last..span.start]);
            let quoted = serde_json::Value::String(format!("{from}{new}")).to_string();
            out.push_str(&quoted);
            last = span.end;
        }
    });
    if last == 0 {
        return None;
    }
    out.push_str(&text[last..]);
    Some(out)
}

pub(super) fn banned(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        "aex"
            | "dll"
            | "dylib"
            | "plugin"
            | "so"
            | "exe"
            | "ttf"
            | "otf"
            | "ttc"
            | "otc"
            | "woff"
            | "woff2"
            | "pfa"
            | "pfb"
    )
}

pub(super) fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

pub(super) fn find(locator: &AssetLocator, text: &str, base: Option<&Path>) -> Option<FileSource> {
    if text.is_empty() || text.contains(['\n', '\r', '\0']) || text.len() > 4096 {
        return None;
    }
    let path = text
        .strip_prefix("file://")
        .unwrap_or(text)
        .replace('\\', "/");
    if path.starts_with(ASSETS_DIR) && locator.package().is_some_and(|pkg| pkg.contains(&path)) {
        return Some(FileSource::Packaged(path));
    }
    let exists = |p: &Path| {
        p.is_file()
            || (p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bae"))
                && p.join("project.json").is_file())
    };
    if is_absolute(&path) {
        if exists(Path::new(&path)) {
            return Some(FileSource::Disk(path.into()));
        }
        for m in &locator.resolver.mappings {
            if let Some(mapped) = m.apply(&path)
                && exists(Path::new(&mapped))
            {
                return Some(FileSource::Disk(mapped.into()));
            }
        }
    } else {
        for parent in base
            .into_iter()
            .chain(locator.base_dir())
            .chain(locator.base_dir().and_then(Path::parent))
        {
            let p = join_relative(parent, &path);
            if exists(&p) {
                return Some(FileSource::Disk(p));
            }
        }
    }
    let mut candidates = locator
        .resolver
        .search_dirs
        .iter()
        .map(|p| p.join(name_of(&path)))
        .filter(|p| exists(p));
    let p = candidates.next()?;
    candidates.next().is_none().then_some(FileSource::Disk(p))
}

/// An opaque descriptor still says the old path after extraction. Give
/// its file a stable directory, so the next export can recover that exact
/// copy without storing a machine's paths in the manifest or guessing by leaf.
pub(super) fn restore(
    value: &str,
    package: Option<&PackageReader>,
    root: Option<&Path>,
) -> (String, Option<FileSource>) {
    let digest = bae_model::asset::hash_reader(&mut value.as_bytes(), &|| false).expect("memory");
    let group = format!("{}-link", &digest[..24]);
    let key = format!("{ASSETS_DIR}{group}/{}", sanitize(name_of(value)));
    let found = if package.is_some_and(|p| p.contains(&key)) {
        Some(FileSource::Packaged(key))
    } else {
        root.map(|p| p.join(key))
            .filter(|p| p.is_file())
            .map(FileSource::Disk)
    };
    (group, found)
}

impl Plan {
    pub(super) fn extra(
        &mut self,
        src: FileSource,
        owner: &PrimPath,
        package: Option<&PackageReader>,
        group_name: Option<&str>,
    ) -> String {
        let file = src.file_name();
        if group_name.is_some()
            || matches!(extension(&file).as_str(), "gltf" | "glb" | "obj" | "fbx")
        {
            if let Some(name) = self.names.placed.get(&self.names.key(&src)) {
                return name.clone();
            }
            let group = match &src {
                FileSource::Disk(path) => {
                    let mut absent = Vec::new();
                    let others = crate::companions::walk(path, None, &mut absent);
                    self.issues.extend(
                        absent
                            .into_iter()
                            .map(|n| (owner.clone(), format!("{owner} — {file} → {n}"))),
                    );
                    std::iter::once(src.clone())
                        .chain(others.into_iter().map(FileSource::Disk))
                        .collect()
                }
                FileSource::Packaged(key) => {
                    crate::resolve::packaged_group(package.or_else(|| self.locator.package()), key)
                }
            };
            let placed = match group_name {
                Some(key) => self.names.place_named_folder(key, &group),
                None => self.names.place_folder(&file, &group),
            };
            let name = placed[0].0.clone();
            for (file, (dest, fresh)) in group.into_iter().zip(placed) {
                if fresh {
                    self.add_file(file, dest, owner);
                }
            }
            return name;
        }
        let (name, fresh) = self.names.place_file(&src);
        if fresh {
            self.add_file(src, name.clone(), owner);
        }
        name
    }

    pub(super) fn add_file(&mut self, source: FileSource, name: String, owner: &PrimPath) {
        let size = self.locator.size(&source);
        self.owners.insert(self.files.len(), owner.clone());
        self.files.push(PlannedFile {
            name,
            source,
            size,
            untrimmed: size,
            expected: None,
            skip: false,
            in_place: false,
        });
    }

    fn link(&mut self, stage: &Stage, owner: &PrimPath, value: &str, required: bool) {
        if self.links.contains_key(value) || value.is_empty() || stage_path(stage, value) {
            return;
        }
        if banned(value) {
            if required || is_absolute(value) {
                self.warnings
                    .push(Warning::new(WarningCode::EffectFiles, name_of(value)));
            }
            return;
        }
        if let Some(src) = find(&self.locator, value, None) {
            let name = self.extra(src, owner, None, None);
            self.links.insert(value.into(), name);
        } else if required
            || (is_absolute(value)
                && Path::new(value).extension().is_some()
                && !value.contains(['\n', '\r', '\0']))
        {
            self.issues
                .push((owner.clone(), format!("{} — {value}", usage(stage, owner))));
        }
    }

    fn extension_files(&mut self, stage: &Stage, value: &serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                for v in map.values() {
                    self.extension_files(stage, v);
                }
            }
            serde_json::Value::Array(list) => {
                for v in list {
                    self.extension_files(stage, v);
                }
            }
            serde_json::Value::String(text) if text.contains(['/', '\\', '.']) => {
                self.link(stage, &PrimPath::root(), text, false);
                tokens(text, |_, s| self.link(stage, &PrimPath::root(), &s, false));
            }
            _ => {}
        }
    }

    pub(super) fn dependencies(
        &mut self,
        source: &PackSource<'_>,
        options: &PackOptions,
    ) -> Result<(), PackageError> {
        if options.project_only {
            return Ok(());
        }
        let stage = source.stage;
        if let Some(manifest) = source.manifest {
            for (key, value) in &manifest.extra {
                if key != MANIFEST_KEY && key != "view" {
                    self.extension_files(stage, value);
                }
            }
        }
        for i in &self.items {
            for &file in &i.files {
                self.owners
                    .entry(file)
                    .or_insert_with(|| i.entry.path.clone());
            }
        }
        for path in stage.traverse() {
            source.check()?;
            let Some(view) = stage.prim(&path) else {
                continue;
            };
            if !options.roots.is_empty()
                && path.ancestors().any(|a| {
                    stage
                        .prim(&a)
                        .is_some_and(|p| p.is_a(&bae_model::PrimType::COMP))
                        && !self.inventory.comps.contains(&a)
                })
            {
                continue;
            }
            if view.is_a(&bae_model::PrimType::ASSET)
                && self
                    .inventory
                    .asset(&path)
                    .is_some_and(|a| !a.is_used() && (!options.include_unused || options.reduce))
            {
                continue;
            }
            for r in view.references() {
                if let Some(key) = &r.project {
                    if key == "." && self.locator.package().is_some() {
                        self.links.insert(key.clone(), key.clone());
                    } else {
                        self.link(stage, &path, key, true);
                    }
                }
            }
            for attr in view.attr_names() {
                if matches!(attr, "file:relative" | "file:original" | "file:hash")
                    || attr == packet::PACKET
                {
                    continue;
                }
                let Some(spec) = view.attr(attr) else {
                    continue;
                };
                if let Some(e) = &spec.expression {
                    tokens(&e.source, |_, s| self.link(stage, &path, &s, false));
                }
                for v in spec
                    .value
                    .iter()
                    .chain(spec.keyframes.values().map(|k| &k.value))
                {
                    let Value::String(s) = v else {
                        continue;
                    };
                    let required = attr.ends_with("_file")
                        || attr.ends_with(":file")
                        || attr.ends_with(":path");
                    if (required || s.contains(['/', '\\', '.'])) && !stage_path(stage, s) {
                        self.link(stage, &path, s, required);
                        tokens(s, |_, s| self.link(stage, &path, &s, false));
                    }
                }
            }
        }
        let comps = self.inventory.comps.clone();
        let mut manual = Vec::new();
        let names = crate::effect_files::said(stage, &comps, &mut |path, value| {
            if !self.links.contains_key(value) && !banned(value) && is_absolute(value) {
                let (group, stored) = restore(
                    value,
                    self.locator.package(),
                    source.location.and_then(Path::parent),
                );
                if let Some(file) = stored.or_else(|| find(&self.locator, value, None)) {
                    let name = self.extra(file, path, None, Some(&group));
                    self.links.insert(value.to_owned(), name);
                }
            }
            self.link(stage, path, value, true);
            if let Some(entry) = self.links.get(value) {
                let message = format!("{entry} → {value}");
                if !manual.contains(&message) {
                    manual.push(message);
                }
            }
        });
        manual.extend(names);
        if !manual.is_empty() {
            self.warnings
                .push(Warning::new(WarningCode::EffectFiles, manual.join("\n")));
        }
        Ok(())
    }
}

fn stage_path(stage: &Stage, s: &str) -> bool {
    s.starts_with('/') && PrimPath::new(s).is_ok_and(|p| stage.has_prim(&p))
}

fn full(options: &PackOptions) -> PackOptions {
    PackOptions {
        include_unused: true,
        roots: Vec::new(),
        reduce: false,
        trim: None,
        ..options.clone()
    }
}

fn standalone(path: &Path) -> Result<Project, bae_model::ProjectError> {
    Project::open_with(
        path,
        &OpenOptions {
            load_references: false,
        },
    )
}

impl Plan {
    pub(super) fn build(
        source: &PackSource<'_>,
        options: &PackOptions,
    ) -> Result<Self, PackageError> {
        let mut names = Names::default();
        if let Some(path) = source.location {
            names
                .placed
                .insert(source_key(&FileSource::Disk(path.into())), ".".into());
        }
        let detached = if source.stage.attached_projects().next().is_some() {
            Some(copy_stage(source.stage)?)
        } else {
            None
        };
        let local = PackSource {
            stage: detached.as_ref().unwrap_or(source.stage),
            ..*source
        };
        let mut plan = Self::local(&local, options, names, Vec::new())?;
        let mut cursor = 0;
        while cursor < plan.files.len() {
            let index = cursor;
            cursor += 1;
            source.check()?;
            let file = &plan.files[index];
            if !matches!(extension(&file.name).as_str(), "bae" | "baez") {
                plan.inspect(index, source)?;
                continue;
            }
            let (path, child) = match &file.source {
                FileSource::Disk(p) => (p.clone(), standalone(p)),
                FileSource::Packaged(key) => {
                    let p = plan
                        .archives
                        .get(&index)
                        .map(PathBuf::as_path)
                        .or(source.location)
                        .ok_or_else(|| PackageError::NoSuchEntry(key.clone()))?;
                    (p.to_owned(), Project::embedded(p, key))
                }
            };
            let child = match child {
                Ok(project) => project,
                Err(err) => {
                    let user = plan
                        .owners
                        .get(&index)
                        .cloned()
                        .unwrap_or_else(PrimPath::root);
                    plan.issues.push((
                        user.clone(),
                        format!("{user} — {} ({err})", to_slash(&path)),
                    ));
                    continue;
                }
            };
            let input = PackSource {
                stage: &child.stage,
                manifest: Some(&child.manifest),
                location: Some(&path),
                ..*source
            };
            let start = plan.files.len();
            let mut nested = Self::local(
                &input,
                &full(options),
                std::mem::take(&mut plan.names),
                std::mem::take(&mut plan.files),
            )?;
            plan.files = std::mem::take(&mut nested.files);
            plan.names = std::mem::take(&mut nested.names);
            for i in start..plan.files.len() {
                if matches!(plan.files[i].source, FileSource::Packaged(_)) {
                    plan.archives.insert(i, path.clone());
                }
            }
            let name = &plan.files[index].name;
            plan.issues.extend(
                nested
                    .issues
                    .drain(..)
                    .map(|(owner, msg)| (owner, format!("{name} → {msg}"))),
            );
            plan.owners.extend(nested.owners.drain());
            plan.warnings.append(&mut nested.warnings);
            plan.inventory
                .fonts
                .extend(nested.inventory.fonts.iter().cloned());
            plan.fonts.append(&mut nested.fonts);
            plan.children.push(LinkedProject {
                file: index,
                origin: plan.files[index].source.clone(),
                project: child,
                plan: nested,
            });
        }
        for (used, font) in plan.inventory.fonts.iter().zip(&plan.fonts) {
            if font.status == FontStatus::Missing && !options.project_only {
                let path = used.users.first().cloned().unwrap_or_else(PrimPath::root);
                plan.issues
                    .push((path.clone(), format!("{path} — {}", used.name)));
            }
        }
        plan.warn(options);
        if let Some(trim) = &options.trim
            && plan.children.is_empty()
            && plan.links.is_empty()
            && !source.stage.traverse().iter().any(|p| {
                source.stage.prim(p).is_some_and(|view| {
                    view.attr_names().iter().any(|a| {
                        view.attr(a)
                            .and_then(|spec| spec.expression.as_ref())
                            .is_some_and(|e| {
                                e.source.contains("footage") || e.source.contains("thisProject")
                            })
                    })
                })
            })
        {
            plan.plan_trims(source.stage, trim);
        }
        if options.fail_on_missing && !plan.issues.is_empty() {
            return Err(PackageError::MissingAssets(
                plan.issues.into_iter().map(|(path, _)| path).collect(),
            ));
        }
        Ok(plan)
    }

    pub(super) fn stage_children(
        &mut self,
        options: &PackOptions,
        staging: &StagingDir,
        folder: Option<&Path>,
    ) -> Result<(), PackageError> {
        for (&idx, path) in &self.archives {
            let f = &mut self.files[idx];
            if let FileSource::Packaged(key) = &f.source {
                let dest = staging.path()?.join("inputs").join(&f.name);
                PackageReader::open(path)?.extract_entry(key, &dest)?;
                f.source = FileSource::Disk(dest);
            }
        }
        for LinkedProject {
            file: idx,
            project: child,
            plan,
            ..
        } in &mut self.children
        {
            let f = &mut self.files[*idx];
            let out = staging.path()?.join("children").join(&f.name);
            let from = if let Some(root) = folder {
                root_name(&mut plan.links, root);
                prefix(&f.name)
            } else {
                String::new()
            };
            let mut copy =
                plan.packaged_project(&PackSource::project(child), &full(options), &from)?;
            fs::create_dir_all(out.parent().unwrap()).map_err(io_err(&out))?;
            copy.write_baez(&out, &[])?;
            f.size = fs::metadata(&out).map_err(io_err(&out))?.len();
            f.source = FileSource::Disk(out);
        }
        for (i, data) in self.rewrites.drain() {
            let f = &mut self.files[i];
            let out = staging.path()?.join("rewritten").join(&f.name);
            fs::create_dir_all(out.parent().unwrap()).map_err(io_err(&out))?;
            fs::write(&out, &data).map_err(io_err(&out))?;
            f.size = data.len() as u64;
            f.source = FileSource::Disk(out);
        }
        Ok(())
    }
}

fn root_name(links: &mut HashMap<String, String>, root: &Path) {
    for target in links.values_mut().filter(|v| *v == ".") {
        *target = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
}

pub(super) fn prefix(entry: &str) -> String {
    let levels = entry.split('/').count() - usize::from(is_baez(Path::new(entry)));
    BESIDE.repeat(levels)
}

pub(super) fn unpack_projects(
    root: &mut Project,
    output: &Path,
    folder: &Path,
    files: &[String],
) -> Result<(), PackageError> {
    let mut links: HashMap<_, _> = files.iter().map(|n| (n.clone(), n.clone())).collect();
    rebase(root, &links, BESIDE)?;
    links.insert(".".into(), ".".into());
    root_name(&mut links, output);
    for name in files
        .iter()
        .filter(|n| matches!(extension(n).as_str(), "bae" | "baez"))
    {
        let path = folder.join(name);
        let Ok(mut child) = standalone(&path) else {
            continue;
        };
        if child.manifest.extra.contains_key(MANIFEST_KEY) {
            rebase(&mut child, &links, &prefix(name))?;
            child.save()?;
        }
    }
    Ok(())
}

fn rebase(
    project: &mut Project,
    links: &HashMap<String, String>,
    from: &str,
) -> Result<(), PackageError> {
    use bae_model::Op;
    for value in project.manifest.extra.values_mut() {
        drop_json_paths(value, &|text| rewrite(text, links, from));
    }
    let stage = &mut project.stage;
    let mut ops = Vec::new();
    for layer in stage.sublayers() {
        for path in layer.paths() {
            let Some(spec) = layer.spec(path) else {
                continue;
            };
            let mut references = spec.references.clone();
            for reference in &mut references {
                if let Some(key) = &mut reference.project
                    && let Some(value) = links.get(key)
                {
                    *key = format!("{from}{value}");
                }
            }
            if references != spec.references {
                ops.push((
                    layer.id().clone(),
                    Op::SetReferences {
                        path: path.clone(),
                        references,
                    },
                ));
            }
            for (name, attr) in &spec.attrs {
                if name == "name" || name == "comment" {
                    continue;
                }
                let mut next = attr.clone();
                if let Some(e) = &mut next.expression
                    && let Some(text) = rewrite(&e.source, links, from)
                {
                    e.source = text;
                }
                for v in next
                    .value
                    .iter_mut()
                    .chain(next.keyframes.values_mut().map(|k| &mut k.value))
                {
                    if let Value::String(s) = v
                        && let Some(text) = rewrite(s, links, from)
                    {
                        *s = text;
                    }
                }
                if next != *attr {
                    ops.push((
                        layer.id().clone(),
                        Op::SetAttr {
                            path: path.clone(),
                            attr: name.to_string(),
                            spec: Some(next),
                        },
                    ));
                }
            }
        }
    }
    stage.transact(&AuthorId::system(), "Unpack", |tx| {
        tx.allow_locked(|tx| {
            ops.into_iter()
                .try_for_each(|(id, op)| tx.apply_to(&id, op))
        })
    })?;
    Ok(())
}
