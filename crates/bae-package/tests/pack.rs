//! End-to-end packaging tests. Every fixture is generated here: a project whose
//! assets are scattered over several folders, an image sequence, an unused
//! asset, a missing one, a solid, nested comps and a text layer.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bae_model::asset::hash_file;
use bae_model::{AssetFile, AuthorId, CommandRegistry, PrimPath, Project, Stage, WriteJob};
use bae_package::embed::{self, Carried, Footage, LeftOut, Preparation};
use bae_package::{
    AssetLocation, AssetLocator, AssetStatus, FoundVia, PackOptions, PackSource, PackageError,
    PackageReader, WarningCode, WriteOptions, collect_files, open_project, pack, scan, unpack,
};
use serde_json::{Value as Json, json};

fn p(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

fn who() -> AuthorId {
    AuthorId::new("user:test").unwrap()
}

/// Deterministic pseudo-random bytes (stand-in for media; packaging never decodes).
fn bytes(seed: u32, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    project: Project,
    registry: CommandRegistry,
}

/// The original files, with their content and modification time.
struct Originals(Vec<(PathBuf, Vec<u8>, SystemTime)>);

impl Originals {
    fn capture(paths: &[PathBuf]) -> Self {
        Originals(
            paths
                .iter()
                .map(|p| {
                    (
                        p.clone(),
                        fs::read(p).unwrap(),
                        fs::metadata(p).unwrap().modified().unwrap(),
                    )
                })
                .collect(),
        )
    }

    fn assert_unchanged(&self) {
        for (p, data, mtime) in &self.0 {
            assert_eq!(
                &fs::read(p).unwrap(),
                data,
                "{} content changed",
                p.display()
            );
            assert_eq!(
                &fs::metadata(p).unwrap().modified().unwrap(),
                mtime,
                "{} mtime changed",
                p.display()
            );
        }
    }
}

impl Fixture {
    fn run(&mut self, id: &str, params: Json) -> Json {
        self.registry
            .execute(&mut self.project.stage, &who(), id, params)
            .unwrap_or_else(|e| panic!("{id}: {e}"))
            .output
    }

    fn create(&mut self, path: &str, t: &str) {
        self.run("prim.create", json!({"path": path, "prim_type": t}));
    }

    fn set(&mut self, path: &str, attr: &str, value: Json) {
        self.run(
            "attr.set",
            json!({"path": path, "attr": attr, "value": value}),
        );
    }

    fn asset(&mut self, path: &str, kind: &str, file: Option<&Path>) {
        self.create(path, "Asset");
        self.set(path, "kind", json!({"type": "enum", "value": kind}));
        if let Some(f) = file {
            let base = self.project.base_dir().map(Path::to_owned);
            let file = AssetFile::from_path(f, base.as_deref(), true).unwrap();
            self.run("asset.set_file", json!({"path": path, "file": file}));
        }
    }

    fn layer(&mut self, path: &str, kind: &str, source: Option<(&str, &str)>) {
        self.create(path, "Layer");
        self.set(path, "kind", json!({"type": "enum", "value": kind}));
        if let Some((ty, target)) = source {
            self.set(path, "source", json!({"type": ty, "value": target}));
        }
    }

    fn empty() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut registry = CommandRegistry::with_builtins();
        bae_package::commands::register(&mut registry);
        Self {
            root: tmp.path().canonicalize().unwrap(),
            _tmp: tmp,
            project: Project::new(),
            registry,
        }
    }

    /// Asset files: a (next to the project), b (another folder), seq (third
    /// folder, 3 frames + an unrelated file), c (unused), d (missing), a solid.
    fn new() -> (Self, Originals) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let a = root.join("work/footage/a.mov");
        let b = root.join("shared/stills/b.png");
        let seq: Vec<PathBuf> = (1..=3)
            .map(|i| root.join(format!("renders/seq/shot_{i:04}.png")))
            .collect();
        let c = root.join("music/c.wav");
        write(&a, &bytes(1, 64 * 1024));
        write(&b, &bytes(2, 3000));
        for (i, f) in seq.iter().enumerate() {
            write(f, &bytes(10 + i as u32, 2000 + i));
        }
        write(&root.join("renders/seq/notes.txt"), b"not a frame");
        write(&c, &bytes(3, 5000));

        let mut registry = CommandRegistry::with_builtins();
        bae_package::register_commands(&mut registry);
        let mut project = Project::new();
        fs::create_dir_all(root.join("work")).unwrap();
        project.save_as(root.join("work/Film.bae")).unwrap();
        let mut fx = Fixture {
            _tmp: tmp,
            root: root.clone(),
            project,
            registry,
        };

        fx.create("/assets", "Folder");
        fx.asset("/assets/a", "footage", Some(&a));
        fx.asset("/assets/b", "footage", Some(&b));
        fx.asset("/assets/seq", "sequence", Some(&seq[0]));
        fx.set(
            "/assets/seq",
            "sequence:pattern",
            json!({"type": "string", "value": "shot_####.png"}),
        );
        fx.asset("/assets/c", "footage", Some(&c));
        fx.asset("/assets/d", "footage", None);
        let gone = AssetFile {
            relative: Some("../gone/d.mov".into()),
            original: bae_model::asset::to_slash(&root.join("gone/d.mov")),
            size: 1234,
            mtime_ms: None,
            hash: None,
            trim_start: None,
        };
        fx.run("asset.set_file", json!({"path": "/assets/d", "file": gone}));
        fx.asset("/assets/solid", "solid", None);

        fx.create("/comps", "Folder");
        fx.create("/comps/pre", "Comp");
        fx.create("/comps/pre/layers", "Folder");
        fx.layer(
            "/comps/pre/layers/still",
            "footage",
            Some(("asset_ref", "/assets/b")),
        );
        fx.layer(
            "/comps/pre/layers/seq",
            "footage",
            Some(("asset_ref", "/assets/seq")),
        );
        fx.layer("/comps/pre/layers/title", "text", None);
        fx.set(
            "/comps/pre/layers/title",
            "text:source",
            json!({"type": "text_document", "value": {"text": "Hi", "font": "Inter-Regular", "font_size": 72.0}}),
        );
        fx.create("/comps/main", "Comp");
        fx.create("/comps/main/layers", "Folder");
        fx.layer(
            "/comps/main/layers/plate",
            "footage",
            Some(("asset_ref", "/assets/a")),
        );
        fx.layer(
            "/comps/main/layers/bg",
            "solid",
            Some(("prim_ref", "/assets/solid")),
        );
        fx.layer(
            "/comps/main/layers/nest",
            "pre_comp",
            Some(("prim_ref", "/comps/pre")),
        );
        fx.create("/comps/other", "Comp");
        fx.create("/comps/other/layers", "Folder");
        fx.layer(
            "/comps/other/layers/x",
            "footage",
            Some(("asset_ref", "/assets/d")),
        );
        fx.project.save().unwrap();

        let mut files = vec![a, b, c];
        files.extend(seq);
        (fx, Originals::capture(&files))
    }

    fn file_of(&self, asset: &str) -> AssetFile {
        AssetFile::from_prim(&self.project.stage.prim(&p(asset)).unwrap()).unwrap()
    }

    fn source(&self) -> PackSource<'_> {
        PackSource::project(&self.project)
    }

    /// Rename every original asset folder: the package must not need them.
    fn move_originals_away(&self) {
        for d in ["work/footage", "shared", "renders", "music"] {
            let from = self.root.join(d);
            let to = self.root.join(format!("{}-moved", d.replace('/', "-")));
            fs::rename(from, to).unwrap();
        }
    }
}

fn status(report: &bae_package::PackageReport, path: &str) -> AssetStatus {
    report.asset(&p(path)).unwrap().status
}

#[test]
fn collects_used_unused_fonts_through_nested_comps() {
    let (fx, _) = Fixture::new();
    let all = bae_package::collect::collect(&fx.project.stage, &Default::default());
    let used: Vec<&str> = all.used().map(|a| a.path.as_str()).collect();
    assert_eq!(
        used,
        [
            "/assets/a",
            "/assets/b",
            "/assets/seq",
            "/assets/d",
            "/assets/solid"
        ]
    );
    let unused: Vec<&str> = all.unused().map(|a| a.path.as_str()).collect();
    assert_eq!(unused, ["/assets/c"]);
    assert_eq!(all.fonts.len(), 1);
    assert_eq!(all.fonts[0].name, "Inter-Regular");
    assert_eq!(all.fonts[0].users, [p("/comps/pre/layers/title")]);

    // Scoped to the main comp: the pre-comp's assets count, `other` does not.
    let main = bae_package::collect::collect(
        &fx.project.stage,
        &bae_package::CollectOptions {
            roots: vec![p("/comps/main")],
        },
    );
    let used: Vec<&str> = main.used().map(|a| a.path.as_str()).collect();
    assert_eq!(
        used,
        ["/assets/a", "/assets/b", "/assets/seq", "/assets/solid"]
    );
    assert_eq!(
        main.asset(&p("/assets/b")).unwrap().users,
        [p("/comps/pre/layers/still")]
    );
}

#[test]
fn baez_opens_complete_after_the_originals_are_moved() {
    let (fx, originals) = Fixture::new();
    let out = fx.root.join("handoff/Film.baez");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    let report = pack(&fx.source(), &out, &partial(), WriteOptions::default()).unwrap();

    assert_eq!(status(&report, "/assets/a"), AssetStatus::Packed);
    assert_eq!(status(&report, "/assets/c"), AssetStatus::Packed);
    assert_eq!(status(&report, "/assets/d"), AssetStatus::Missing);
    assert_eq!(status(&report, "/assets/solid"), AssetStatus::NoFile);
    let seq = report.asset(&p("/assets/seq")).unwrap();
    assert_eq!(seq.files, 3, "every frame, not the notes file");
    assert_eq!(
        seq.packaged_as.as_deref(),
        Some("assets/shot/shot_0001.png")
    );
    assert_eq!(
        report
            .asset(&p("/assets/a"))
            .unwrap()
            .packaged_as
            .as_deref(),
        Some("assets/a.mov")
    );
    assert_eq!(report.stats.packed, 4);
    assert_eq!(report.stats.missing, 1);
    assert_eq!(report.stats.files, 6);
    assert_eq!(
        report.stats.asset_bytes,
        64 * 1024 + 3000 + 5000 + 2000 + 2001 + 2002
    );
    assert!(report.stats.output_bytes.unwrap() > report.stats.asset_bytes);
    let codes: Vec<WarningCode> = report.warnings.iter().map(|w| w.code).collect();
    assert!(codes.contains(&WarningCode::MissingAssets));
    assert!(codes.contains(&WarningCode::FontsNotEmbedded));
    assert!(!report.is_self_contained());

    // Packing only read the originals; the open project is unchanged.
    originals.assert_unchanged();
    let a = fx.project.stage.prim(&p("/assets/a")).unwrap();
    assert_eq!(
        AssetFile::from_prim(&a).unwrap().relative.as_deref(),
        Some("../footage/a.mov")
    );

    fx.move_originals_away();
    let opened = open_project(&out).unwrap();
    assert_eq!(opened.missing(), [p("/assets/d")]);
    for (asset, original) in [
        ("/assets/a", &originals.0[0]),
        ("/assets/b", &originals.0[1]),
        ("/assets/c", &originals.0[2]),
        ("/assets/seq", &originals.0[3]),
    ] {
        let AssetLocation::Packaged { entry } = opened.locate(&p(asset)) else {
            panic!("{asset} not in the package");
        };
        let pkg = opened.assets.package().unwrap();
        assert_eq!(pkg.read_entry(&entry).unwrap(), original.1, "{asset}");
    }
    // Media entries are stored: a plain byte range of the .baez.
    let pkg = PackageReader::open(&out).unwrap();
    let entry = pkg.entry("assets/a.mov").unwrap().clone();
    assert!(entry.stored);
    let mut raw = fs::File::open(&out).unwrap();
    raw.seek(SeekFrom::Start(entry.offset + 100)).unwrap();
    let mut buf = [0u8; 16];
    raw.read_exact(&mut buf).unwrap();
    assert_eq!(buf, originals.0[0].1[100..116]);
    let mut reader = pkg.open_entry("assets/a.mov").unwrap();
    reader.seek(SeekFrom::End(-16)).unwrap();
    reader.read_exact(&mut buf).unwrap();
    assert_eq!(buf, originals.0[0].1[64 * 1024 - 16..]);
    assert_eq!(reader.read(&mut buf).unwrap(), 0);
    // Project data is compressed.
    let mut zip = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    assert_eq!(
        zip.by_name("project.json").unwrap().compression(),
        zip::CompressionMethod::Deflated
    );
    let manifest = opened.project.manifest.extra.get("package").unwrap();
    assert_eq!(manifest["fonts"], json!(["Inter-Regular"]));

    // Unpacked into a folder, every packed asset resolves by its relative path.
    let dir = fx.root.join("received");
    let film = dir.join("Film.bae");
    let unpacked = unpack(&out, &film).unwrap();
    assert_eq!(unpacked.missing, [p("/assets/d")]);
    assert!(film.is_file());
    let opened = open_project(&film).unwrap();
    match opened.locate(&p("/assets/seq")) {
        AssetLocation::File { path, via } => {
            assert_eq!(via, FoundVia::Relative);
            assert_eq!(fs::read(path).unwrap(), originals.0[3].1);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        fs::read(dir.join("assets/shot/shot_0003.png")).unwrap(),
        originals.0[5].1
    );
}

#[test]
fn collect_files_writes_a_project_folder() {
    let (fx, originals) = Fixture::new();
    let dir = fx.root.join("collected");
    let film = dir.join("Film.bae");
    let report = collect_files(&fx.source(), &film, &partial()).unwrap();
    assert!(film.is_file());
    assert_eq!(report.stats.packed, 4);
    originals.assert_unchanged();
    // Copies keep the original modification time (fingerprints match).
    assert_eq!(
        fs::metadata(dir.join("assets/a.mov"))
            .unwrap()
            .modified()
            .unwrap(),
        originals.0[0].2
    );

    fx.move_originals_away();
    // The whole folder may move.
    let moved = fx.root.join("somewhere else");
    fs::rename(&dir, &moved).unwrap();
    let film = moved.join("Film.bae");
    let opened = open_project(&film).unwrap();
    assert_eq!(opened.missing(), [p("/assets/d")]);
    let AssetLocation::File { path, via } = opened.locate(&p("/assets/b")) else {
        panic!("b missing");
    };
    assert_eq!(via, FoundVia::Relative);
    assert_eq!(fs::read(path).unwrap(), originals.0[1].1);

    // Saved as `.baez`, the collected footage goes in.
    let mut project = opened.project;
    let baez = fx.root.join("Again.baez");
    embed::save_as(&mut project, &baez).unwrap();
    fs::remove_dir_all(moved.join("assets")).unwrap();
    assert_eq!(open_project(&baez).unwrap().missing(), [p("/assets/d")]);

    // Never over another project, nor among another one's footage.
    let err = collect_files(&fx.source(), &film, &partial()).unwrap_err();
    assert!(matches!(err, PackageError::OutputExists(_)), "{err}");
    let other = fx.root.join("taken/Other.bae");
    write(&fx.root.join("taken/assets/a.mov"), b"another project's");
    let err = collect_files(&fx.source(), &other, &partial()).unwrap_err();
    assert!(matches!(err, PackageError::OutputNotEmpty(_)), "{err}");
    assert_eq!(
        fs::read(fx.root.join("taken/assets/a.mov")).unwrap(),
        b"another project's"
    );
}

/// A project saved as `.baez` (its assets are in it) unpacks into
/// one that finds its footage without them.
#[test]
fn a_saved_baez_unpacks_with_its_footage() {
    let (mut fx, _) = Fixture::new();
    let out = fx.root.join("work/Film.baez");
    fx.save_complete(&out, &mut Carried::new());
    fx.move_originals_away();
    let film = fx.root.join("received/Film.bae");
    let unpacked = unpack(&out, &film).unwrap();
    assert_eq!(unpacked.missing, [p("/assets/d")]);
    let opened = open_project(&film).unwrap();
    let AssetLocation::File { path, .. } = opened.locate(&p("/assets/a")) else {
        panic!("a missing");
    };
    assert_eq!(path, fx.root.join("received/assets/a.mov"));
    assert_eq!(fs::read(path).unwrap(), bytes(1, 64 * 1024));
}

#[test]
fn scope_unused_and_missing_options() {
    let (fx, _) = Fixture::new();
    let options = PackOptions {
        roots: vec![p("/comps/main")],
        include_unused: false,
        ..Default::default()
    };
    let report = scan(&fx.source(), &options).unwrap();
    assert_eq!(status(&report, "/assets/c"), AssetStatus::Excluded);
    // Missing, but outside the scope: excluded, not reported missing.
    assert_eq!(status(&report, "/assets/d"), AssetStatus::Excluded);
    assert_eq!(report.stats.missing, 0);
    assert_eq!(report.stats.packed, 3);
    assert!(report.stats.output_bytes.is_none());

    let out = fx.root.join("main.baez");
    pack(&fx.source(), &out, &options, WriteOptions::default()).unwrap();
    let pkg = PackageReader::open(&out).unwrap();
    assert!(pkg.contains("assets/a.mov"));
    assert!(!pkg.contains("assets/c.wav"));

    let strict = PackOptions {
        fail_on_missing: true,
        ..Default::default()
    };
    let err = pack(
        &fx.source(),
        &fx.root.join("x.baez"),
        &strict,
        WriteOptions::default(),
    )
    .unwrap_err();
    match err {
        PackageError::MissingAssets(paths) => assert_eq!(paths, [p("/assets/d")]),
        other => panic!("{other}"),
    }
    assert!(!fx.root.join("x.baez").exists());

    // Existing output: refused unless overwriting.
    let err = pack(&fx.source(), &out, &options, WriteOptions::default()).unwrap_err();
    assert!(matches!(err, PackageError::OutputExists(_)), "{err}");
    pack(
        &fx.source(),
        &out,
        &options,
        WriteOptions { overwrite: true },
    )
    .unwrap();
    // Never onto the project or an asset.
    let a = fx.root.join("work/footage/a.mov");
    let err = pack(&fx.source(), &a, &options, WriteOptions { overwrite: true }).unwrap_err();
    assert!(matches!(err, PackageError::OutputIsSource(_)), "{err}");

    // Trimming without a movie trimmer: planned in a scan, whole files and a
    // warning when written.
    let trim = PackOptions {
        fail_on_missing: false,
        trim: Some(Default::default()),
        ..Default::default()
    };
    let report = scan(&fx.source(), &trim).unwrap();
    let a = report.asset(&p("/assets/a")).unwrap();
    assert_eq!(a.trim.unwrap().passthrough, None);
    let report = pack(
        &fx.source(),
        &fx.root.join("t.baez"),
        &trim,
        WriteOptions::default(),
    )
    .unwrap();
    assert!(report.asset(&p("/assets/a")).unwrap().trim.is_none());
    assert_eq!(report.stats.trimmed, 0);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.code == WarningCode::TrimNotAvailable)
    );
}

#[test]
fn repacking_an_opened_package_needs_no_originals() {
    let (fx, originals) = Fixture::new();
    let first = fx.root.join("first.baez");
    pack(&fx.source(), &first, &partial(), WriteOptions::default()).unwrap();
    fx.move_originals_away();

    let opened = open_project(&first).unwrap();
    let second = fx.root.join("out/second.baez");
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    let report = pack(
        &PackSource::project(&opened.project),
        &second,
        &partial(),
        WriteOptions::default(),
    )
    .unwrap();
    assert_eq!(report.stats.packed, 4);
    assert!(
        report
            .asset(&p("/assets/a"))
            .unwrap()
            .source
            .as_deref()
            .unwrap()
            .ends_with("first.baez!/assets/a.mov")
    );
    let reopened = open_project(&second).unwrap();
    let AssetLocation::Packaged { entry } = reopened.locate(&p("/assets/seq")) else {
        panic!("seq");
    };
    assert_eq!(
        reopened
            .assets
            .package()
            .unwrap()
            .read_entry(&entry)
            .unwrap(),
        originals.0[3].1
    );
    assert_eq!(
        reopened
            .assets
            .package()
            .unwrap()
            .read_entry("assets/shot/shot_0002.png")
            .unwrap(),
        originals.0[4].1
    );
    // No staging leftovers next to the output.
    let names: Vec<_> = fs::read_dir(second.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["second.baez"]);
}

#[test]
fn renamed_psd_relinks_only_its_missing_layers_in_one_step() {
    let mut fx = Fixture::empty();
    let old = fx.root.join("source.psd");
    let other = fx.root.join("elsewhere/source.psd");
    let new = fx.root.join("renamed.PSD");
    for path in [&old, &other] {
        write(path, b"one layered source");
    }
    for (id, name) in ["Chart", "TileA", "TileB", "Other"].into_iter().enumerate() {
        let item = format!("/{name}");
        fx.asset(&item, "footage", Some(if id == 3 { &other } else { &old }));
        fx.set(&item, "psd:layer", json!({"type":"int","value":id}));
        fx.set(
            &item,
            "name",
            json!({"type":"string","value":format!("{name}/source.psd")}),
        );
    }
    fs::rename(&old, &new).unwrap();
    fs::remove_file(&other).unwrap();
    let chosen = json!({"path":"/Chart", "file":new});
    let out = fx.run("asset.relink", chosen);
    assert_eq!(out["relinks"].as_array().unwrap().len(), 3);
    let check = |fx: &Fixture, path: &Path| {
        for (id, item) in ["/Chart", "/TileA", "/TileB", "/Other"]
            .into_iter()
            .enumerate()
        {
            let prim = fx.project.stage.prim(&p(item)).unwrap();
            let file = AssetFile::from_prim(&prim).unwrap();
            assert_eq!(
                file.original,
                bae_model::asset::to_slash(if id == 3 { &other } else { path })
            );
            assert_eq!(
                prim.value("psd:layer"),
                Some(&bae_model::Value::Int(id as i64))
            );
        }
    };
    check(&fx, &new);
    fx.project.stage.undo(&who()).unwrap();
    check(&fx, &old);
}

#[test]
fn relink_finds_the_other_moved_assets() {
    let (mut fx, _) = Fixture::new();
    // The whole tree moves to another "volume".
    let moved = fx.root.join("nas");
    fs::create_dir_all(&moved).unwrap();
    for d in ["shared", "renders", "music"] {
        fs::rename(fx.root.join(d), moved.join(d)).unwrap();
    }
    let locator = AssetLocator::for_project(&fx.project).unwrap();
    let missing = |fx: &Fixture, locator: &AssetLocator| -> Vec<String> {
        bae_package::collect::collect(&fx.project.stage, &Default::default())
            .assets
            .into_iter()
            .filter(|a| {
                a.file
                    .as_ref()
                    .is_some_and(|f| locator.locate(f).is_missing())
            })
            .map(|a| a.path.to_string())
            .collect()
    };
    assert_eq!(
        missing(&fx, &locator),
        ["/assets/b", "/assets/seq", "/assets/c", "/assets/d"]
    );

    let location = fx.project.location().unwrap().to_owned();
    let out = fx.run(
        "asset.relink",
        json!({
            "path": "/assets/b",
            "file": moved.join("shared/stills/b.png"),
            "project": location,
        }),
    );
    let relinked: Vec<&str> = out["relinks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].as_str().unwrap())
        .collect();
    assert_eq!(relinked, ["/assets/b", "/assets/seq", "/assets/c"]);
    assert_eq!(
        out["mapping"]["to"],
        bae_model::asset::to_slash(&moved) + "/"
    );
    assert_eq!(out["still_missing"], json!(["/assets/d"]));
    assert_eq!(missing(&fx, &locator), ["/assets/d"]);
    let b = AssetFile::from_prim(&fx.project.stage.prim(&p("/assets/b")).unwrap()).unwrap();
    assert!(b.hash.is_some(), "hash kept when the old reference had one");

    // One undo step.
    fx.project.stage.undo(&who()).unwrap();
    assert_eq!(
        missing(&fx, &locator),
        ["/assets/b", "/assets/seq", "/assets/c", "/assets/d"]
    );
}

#[test]
fn nearby_project_and_share_paths_require_one_unambiguous_source() {
    for share in [r"Z:\来源", r"\\localhost\bae-missing-fixture\来源"] {
        let (mut fx, _) = Fixture::new();
        let found_dir = fx.root.join("定位");
        let project_dir = fx.root.join("work");
        // A `.bae` folder of an earlier version: footage in it is found too.
        let location = fx.project.location().unwrap().to_owned();
        fs::remove_file(&location).unwrap();
        fx.project.save_as_folder(&location).unwrap();
        fx.create("/moved", "Folder");
        for (id, name) in [
            ("anchor", "key.png"),
            ("sibling", "next.png"),
            ("child", "子/sub.png"),
            ("project", "附件/note.png"),
            ("first", "甲/dup.png"),
            ("second", "乙/dup.png"),
            ("ambiguous", "选项/two.png"),
            ("isolated", "序列/x1001.png"),
            ("wrong", "changed.png"),
            ("online", "live.png"),
            ("searched", "found.png"),
        ] {
            let item = format!("/moved/{id}");
            fx.asset(
                &item,
                if id == "isolated" {
                    "sequence"
                } else {
                    "footage"
                },
                None,
            );
            let original = if id == "online" {
                write(&fx.root.join("live.png"), b"old");
                bae_model::asset::to_slash(&fx.root.join("live.png"))
            } else {
                format!(r"{share}\{}", name.replace('/', r"\"))
            };
            fx.set(
                &item,
                "file:original",
                json!({"type":"string", "value":original}),
            );
        }
        fx.set(
            "/moved/wrong",
            "file:size",
            json!({"type":"int","value":99}),
        );
        fx.set(
            "/moved/searched",
            "file:size",
            json!({"type":"int","value":3}),
        );
        for name in [
            "key.png",
            "next.png",
            "子/sub.png",
            "dup.png",
            "序列/x1001.png",
            "changed.png",
            "live.png",
            "found.png",
        ] {
            write(&found_dir.join(name), b"new");
        }
        for dir in [&found_dir, &project_dir] {
            write(&dir.join("选项/two.png"), b"two");
        }
        write(&project_dir.join("附件/note.png"), b"near");
        write(&location.join("inside/found.png"), b"old");
        let locator = AssetLocator::for_project(&fx.project).unwrap();
        let plan = bae_package::plan_relink(
            &fx.project.stage,
            &locator,
            &p("/moved/anchor"),
            &found_dir.join("key.png"),
            true,
        )
        .unwrap();
        let ids = |paths: Vec<&PrimPath>| {
            paths
                .iter()
                .filter(|p| p.as_str().starts_with("/moved/"))
                .map(|p| p.name().to_owned())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let expected = |v: &[&str]| {
            v.iter()
                .map(|s| s.to_string())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(
            ids(plan.relinks.iter().map(|r| &r.path).collect()),
            expected(&["anchor", "sibling", "child", "project", "ambiguous"])
        );
        // two.png was found at its exact mapped address; only fallback matches require uniqueness.
        assert_eq!(
            ids(plan.still_missing.iter().collect()),
            expected(&["first", "second", "isolated", "wrong"])
        );

        // A copied project may have two fallback candidates, neither at the mapped address.
        fx.set(
            "/moved/ambiguous",
            "file:original",
            json!({"type":"string","value": format!(r"{share}\别处\选项\two.png")}),
        );
        let plan = bae_package::plan_relink(
            &fx.project.stage,
            &locator,
            &p("/moved/anchor"),
            &found_dir.join("key.png"),
            true,
        )
        .unwrap();
        assert!(plan.still_missing.contains(&p("/moved/ambiguous")));
        assert!(matches!(
            bae_package::plan_relink(
                &fx.project.stage,
                &locator,
                &p("/moved/isolated"),
                &found_dir.join("序列/x1001.png"),
                true
            ),
            Err(PackageError::Unsupported(_))
        ));
        let checks = std::cell::Cell::new(0);
        assert!(matches!(
            bae_package::resolve::plan_relink_nearby(
                &fx.project.stage,
                &locator,
                &p("/moved/anchor"),
                &found_dir.join("key.png"),
                true,
                None,
                || {
                    checks.set(checks.get() + 1);
                    checks.get() > 4
                }
            ),
            Err(PackageError::Cancelled)
        ));
        let revision = fx.project.stage.revision();
        fx.create("/concurrent", "Folder");
        assert!(
            fx.registry
                .execute(
                    &mut fx.project.stage,
                    &who(),
                    "asset.set_files",
                    json!({"assets":plan.relinks,"revision":revision})
                )
                .is_err()
        );
        let anchor =
            AssetFile::from_prim(&fx.project.stage.prim(&p("/moved/anchor")).unwrap()).unwrap();
        assert!(anchor.original.starts_with(share));
        fx.set(
            "/moved/anchor",
            "file:size",
            json!({"type":"int","value":150}),
        );
        let replacement = bae_package::plan_relink(
            &fx.project.stage,
            &locator,
            &p("/moved/anchor"),
            &found_dir.join("key.png"),
            true,
        )
        .unwrap();
        assert_eq!(replacement.relinks.len(), 1);
        assert!(replacement.mapping.is_none());
    }
}

/// A computer the footage was not imported on does not know where it was: a
/// project next to it only says so from itself, a `.baez` names the file.
#[test]
fn others_are_found_where_only_names_or_relative_paths_are_known() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (old, new) = (root.join("job/footage"), root.join("disk/moved"));
    let files = [("a.png", 10), ("b.png", 20), ("sub/c.png", 30)];
    for (name, size) in files {
        write(&new.join(name), &bytes(size, size as usize));
    }
    let location = root.join("job/Film.bae");
    let locator = AssetLocator::new(Some(location.clone()), Vec::new());
    let plan = |relative: bool, chosen: &str, size: i64| {
        let mut fx = Fixture::empty();
        for (name, size) in files {
            let path = format!("/{}", &name[name.len() - 5..name.len() - 4]);
            fx.asset(&path, "footage", None);
            let file = name.rsplit('/').next().unwrap();
            let original = format!("local:{size:016x}/{file}");
            fx.set(
                &path,
                "file:original",
                json!({"type":"string","value":original}),
            );
            fx.set(&path, "file:size", json!({"type":"int","value":size}));
            if relative {
                let relative = format!("../footage/{name}");
                fx.set(
                    &path,
                    "file:relative",
                    json!({"type":"string","value":relative}),
                );
            }
        }
        fx.set("/a", "file:size", json!({"type":"int","value":size}));
        let stage = &fx.project.stage;
        let (a, chosen) = (p("/a"), new.join(chosen));
        let plan = match chosen.ends_with("a.png") {
            true => bae_package::plan_relink(stage, &locator, &a, &chosen, true),
            false => {
                bae_package::resolve::plan_others(stage, &locator, &a, &chosen, None, || false)
            }
        }
        .unwrap();
        assert_eq!(plan.still_missing, []);
        let found: Vec<String> = plan.relinks.iter().map(|r| r.path.to_string()).collect();
        (found, plan.replaced, plan.mapping.is_some())
    };
    assert!(!old.exists());
    let all = ["/a", "/b", "/c"].map(str::to_owned).to_vec();
    assert_eq!(plan(true, "a.png", 10), (all.clone(), false, true));
    assert_eq!(plan(false, "a.png", 10), (all.clone(), false, false));
    // Exported again since: another file, but the rest is there.
    assert_eq!(plan(true, "a.png", 11), (all.clone(), true, false));
    // Renamed as well: only the others are relinked, it is replaced.
    fs::rename(new.join("a.png"), new.join("a final.png")).unwrap();
    assert_eq!(
        plan(true, "a final.png", 10),
        (all[1..].to_vec(), true, false)
    );
    assert_eq!(
        plan(false, "a final.png", 10),
        (all[1..].to_vec(), true, false)
    );
    // Files of other sizes are others.
    write(&new.join("b.png"), b"other");
    write(&new.join("sub/c.png"), b"other");
    let mut fx = Fixture::empty();
    for (path, name) in [("/a", "a.png"), ("/b", "b.png")] {
        fx.asset(path, "footage", None);
        let original = bae_model::asset::to_slash(&old.join(name));
        fx.set(
            path,
            "file:original",
            json!({"type":"string","value":original}),
        );
        fx.set(path, "file:size", json!({"type":"int","value":10}));
    }
    let chosen = new.join("a final.png");
    let plan = bae_package::resolve::plan_others(
        &fx.project.stage,
        &locator,
        &p("/a"),
        &chosen,
        None,
        || false,
    )
    .unwrap();
    assert_eq!((plan.relinks.len(), plan.still_missing), (0, vec![p("/b")]));
}

/// Files of one name and size in two folders: the one not touched since, or
/// none.
#[test]
fn of_several_files_with_the_name_only_a_certain_one_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write(&root.join("a.png"), b"aa");
    write(&root.join("one/b.png"), b"bb");
    write(&root.join("two/b.png"), b"bb");
    let old = fs::File::options()
        .write(true)
        .open(root.join("two/b.png"))
        .unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    let locator = AssetLocator::new(None, Vec::new());
    for (time, found) in [
        (Some(1_000_000_000i64), true),
        (Some(5), false),
        (None, false),
    ] {
        let mut fx = Fixture::empty();
        for (path, name) in [("/a", "local:1/a.png"), ("/b", "local:2/b.png")] {
            fx.asset(path, "footage", None);
            fx.set(path, "file:original", json!({"type":"string","value":name}));
            fx.set(path, "file:size", json!({"type":"int","value":2}));
        }
        if let Some(time) = time {
            fx.set("/b", "file:mtime", json!({"type":"int","value":time}));
        }
        let a = root.join("a.png");
        let plan = bae_package::plan_relink(&fx.project.stage, &locator, &p("/a"), &a, true);
        let plan = plan.unwrap();
        let b = plan.relinks.iter().find(|r| r.path == p("/b"));
        assert_eq!(b.is_some(), found, "{time:?}");
        assert_eq!(plan.still_missing.is_empty(), found);
        if let Some(b) = b {
            assert!(
                b.file.original.ends_with("two/b.png"),
                "{}",
                b.file.original
            );
        }
    }
}

#[test]
fn set_files_writes_where_the_winning_opinion_is() {
    let (mut fx, _) = Fixture::new();
    // A stronger sublayer overrides the relative path; the edit target is root.
    fx.run("sublayer.create", json!({"id": "anim/shot010", "index": 0}));
    fx.run("sublayer.set_edit_target", json!({"id": "anim/shot010"}));
    fx.set(
        "/assets/a",
        "file:relative",
        json!({"type": "string", "value": "../somewhere/a.mov"}),
    );
    fx.run("sublayer.set_edit_target", json!({"id": "root"}));

    let mut file = AssetFile::from_prim(&fx.project.stage.prim(&p("/assets/a")).unwrap()).unwrap();
    file.relative = Some("assets/a.mov".into());
    fx.run(
        "asset.set_files",
        json!({"assets": [{"path": "/assets/a", "file": file}]}),
    );
    let a = fx.project.stage.prim(&p("/assets/a")).unwrap();
    assert_eq!(
        a.value("file:relative").and_then(|v| v.as_str()),
        Some("assets/a.mov")
    );
    assert_eq!(
        a.attr_source("file:relative").unwrap().as_str(),
        "anim/shot010"
    );
    // `file:original` stayed where it was authored.
    assert_eq!(a.attr_source("file:original").unwrap().as_str(), "root");
}

#[test]
fn commands_pack_scan_collect_unpack() {
    let (mut fx, originals) = Fixture::new();
    let location = fx.project.location().unwrap().to_owned();
    let out = fx.root.join("cmd.baez");
    let report = fx.run(
        "package.pack",
        json!({"output": out, "fail_on_missing":false, "project": location, "include_unused": false}),
    );
    assert_eq!(report["kind"], "baez");
    assert_eq!(report["stats"]["packed"], 3);
    assert_eq!(report["stats"]["excluded"], 1);
    let scan = fx.run("package.scan", json!({"project": location}));
    assert_eq!(scan["stats"]["missing"], 1);
    let dir = fx.root.join("cmd/cmd.bae");
    let collected = fx.run(
        "package.collect",
        json!({"output": dir, "fail_on_missing":false, "project": location}),
    );
    assert_eq!(collected["kind"], "folder");
    let unpacked = fx.run(
        "package.unpack",
        json!({"package": out, "output": fx.root.join("cmd-unpacked/cmd.bae")}),
    );
    // `c` was left out: the package does not say where it is here.
    assert_eq!(unpacked["missing"], json!(["/assets/c", "/assets/d"]));
    originals.assert_unchanged();

    // Every command is described for agents.
    for id in [
        "package.scan",
        "package.pack",
        "package.collect",
        "package.unpack",
        "asset.relink",
        "asset.set_files",
    ] {
        let info = fx.registry.get(id).unwrap().info();
        assert!(info.params_schema["properties"].is_object(), "{id}");
    }
}

#[test]
fn path_mappings_and_packages_resolve_before_search() {
    let (fx, _) = Fixture::new();
    // A reference written on Windows: Z:/stills/b.png, Z: is the "NAS" here.
    let file = AssetFile {
        relative: None,
        original: "Z:/stills/b.png".into(),
        size: 3000,
        mtime_ms: None,
        hash: Some(hash_file(&fx.root.join("shared/stills/b.png")).unwrap()),
        trim_start: None,
    };
    let mapping = bae_model::PathMapping {
        from: "Z:/".into(),
        to: bae_model::asset::to_slash(&fx.root.join("shared")) + "/",
    };
    let locator = AssetLocator::new(None, vec![mapping]);
    assert!(matches!(
        locator.locate(&file),
        AssetLocation::File {
            via: FoundVia::Mapped,
            ..
        }
    ));
    // Without the mapping, a search directory finds it by name + fingerprint.
    let locator = AssetLocator::new(None, Vec::new()).with_search_dirs([fx.root.clone()]);
    assert!(matches!(
        locator.locate(&file),
        AssetLocation::File {
            via: FoundVia::Searched,
            ..
        }
    ));
    // UNC paths map the same way.
    let unc = bae_model::PathMapping {
        from: "//server/share/".into(),
        to: "/Volumes/share/".into(),
    };
    assert_eq!(
        unc.apply("//server/share/proj/a.mov").unwrap(),
        "/Volumes/share/proj/a.mov"
    );
}

#[test]
fn stage_only_source_works_for_unsaved_projects() {
    let (fx, _) = Fixture::new();
    // Same stage, no location: relative paths cannot resolve, originals can.
    let stage: &Stage = &fx.project.stage;
    let report = scan(&PackSource::stage(stage, None), &partial()).unwrap();
    assert_eq!(report.stats.packed, 4);
    assert_eq!(
        report.asset(&p("/assets/a")).unwrap().source.as_deref(),
        Some(bae_model::asset::to_slash(&fx.root.join("work/footage/a.mov")).as_str())
    );
}

#[test]
fn assets_sharing_files_are_packed_once() {
    let (mut fx, originals) = Fixture::new();
    // A second asset on the same movie, and one on another frame of the same sequence.
    let a = fx.root.join("work/footage/a.mov");
    let frame2 = fx.root.join("renders/seq/shot_0002.png");
    fx.asset("/assets/a2", "footage", Some(&a));
    fx.asset("/assets/seq2", "sequence", Some(&frame2));
    let out = fx.root.join("shared.baez");
    let report = pack(&fx.source(), &out, &partial(), WriteOptions::default()).unwrap();
    assert_eq!(report.stats.packed, 6);
    assert_eq!(report.stats.files, 6, "no file twice");
    assert_eq!(
        report
            .asset(&p("/assets/a2"))
            .unwrap()
            .packaged_as
            .as_deref(),
        Some("assets/a.mov")
    );
    let seq2 = report.asset(&p("/assets/seq2")).unwrap();
    assert_eq!(
        seq2.packaged_as.as_deref(),
        Some("assets/shot/shot_0002.png")
    );
    assert_eq!(seq2.files, 3);

    fx.move_originals_away();
    let opened = open_project(&out).unwrap();
    let AssetLocation::Packaged { entry } = opened.locate(&p("/assets/seq2")) else {
        panic!("seq2");
    };
    assert_eq!(
        opened.assets.package().unwrap().read_entry(&entry).unwrap(),
        originals.0[4].1
    );
}

/// Issue #131: packing keeps the manifest's other fields — the desktop app's
/// saved view (open comps), path mappings — even through the commands, which
/// only see the stage.
#[test]
fn packing_keeps_the_manifest_fields() {
    let (mut fx, _) = Fixture::new();
    let view =
        json!({"comps": [{"path": "/comps/main", "time": 705600000}], "active": "/comps/main"});
    fx.project
        .manifest
        .extra
        .insert("view".into(), view.clone());
    fx.project.manifest.path_mappings = vec![bae_model::PathMapping {
        from: "Z:/".into(),
        to: "/Volumes/NAS/".into(),
    }];
    let location = fx.project.location().unwrap().to_owned();
    fx.project.save().unwrap();
    let manifest_of = |path: &std::path::Path| bae_package::read_manifest(path).unwrap();
    assert_eq!(manifest_of(&location).extra.get("view"), Some(&view));

    // The command (MCP's package_pack) with the project's location.
    let out = fx.root.join("视图 保留.baez");
    fx.run(
        "package.pack",
        json!({"output": out, "fail_on_missing":false, "project": location}),
    );
    let packed = manifest_of(&out);
    assert_eq!(
        packed.extra.get("view"),
        Some(&view),
        "view lost by package.pack"
    );
    // Folders of this computer and its NAS do not go along.
    assert_eq!(packed.path_mappings, []);
    assert!(packed.extra.contains_key("package"), "package note");
    // The library call with the opened project, and a package packed again.
    let opened = Project::open(&out).unwrap();
    let again = fx.root.join("again.baez");
    bae_package::pack(
        &bae_package::PackSource::project(&opened),
        &again,
        &partial(),
        bae_package::WriteOptions::default(),
    )
    .unwrap();
    assert_eq!(manifest_of(&again).extra.get("view"), Some(&view));
}

// ---- what a package says about the computer it was made on ----

/// Everything that is in `path`, a project's file or a folder with one, as
/// text: names, every byte (packed entries unpacked, also read as UTF-16),
/// and each edit and value in its documents, which compress what they hold.
fn all_text(path: &Path) -> String {
    let mut text = String::new();
    let mut bytes = Vec::new();
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap().flatten() {
            text.push_str(&entry.file_name().to_string_lossy());
            text.push_str(&all_text(&entry.path()));
        }
        return text;
    }
    let raw = fs::read(path).unwrap();
    if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(&raw)) {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            if entry.name().unwrap().ends_with(".loro") {
                let doc = bae_model::loro::LoroDoc::new();
                doc.import(&content).unwrap();
                let all = doc
                    .export_json_updates(&Default::default(), &doc.oplog_vv())
                    .unwrap();
                text.push_str(&serde_json::to_string(&all).unwrap());
            }
            bytes.extend(content);
        }
    }
    bytes.extend(raw);
    text.push_str(&String::from_utf8_lossy(&bytes));
    for shift in 0..2.min(bytes.len()) {
        let wide: Vec<u16> = bytes[shift..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        text.push_str(&String::from_utf16_lossy(&wide));
    }
    text
}

/// A package goes to other people: nothing in it says whose computer it was
/// made on, or which folders are there, not in the edits made before either.
/// It is the project as it is, without what was changed and deleted.
#[test]
fn a_package_says_nothing_about_the_computer_it_was_made_on() {
    const USER: &str = "xiaoming.zhang";
    const FOLDER: &str = "Geheimer Kunde";
    let secrets = [USER, FOLDER, "abgelehnt", "deleted-scene"];
    let (mut fx, _) = Fixture::new();
    let home = fx.root.join("Users").join(USER).join(FOLDER);
    let clip = home.join("plate.mov");
    write(&clip, &bytes(31, 4000));
    let rejected = home.join("abgelehnt.mov");
    write(&rejected, &bytes(32, 500));

    // Imported from the user's folder, as macOS and as Windows write it.
    fx.asset("/assets/mac", "footage", Some(&clip));
    let file = fx.file_of("/assets/mac");
    let windows = AssetFile {
        original: format!("C:/Users/{USER}/{FOLDER}/plate.mov"),
        ..file.clone()
    };
    fx.asset("/assets/win", "footage", Some(&rejected));
    fx.run(
        "asset.set_file",
        json!({"path": "/assets/win", "file": windows}),
    );
    // One that is not found any more, one deleted, a comp deleted.
    let lost = AssetFile {
        relative: Some(format!("../Users/{USER}/{FOLDER}/lost.mov")),
        original: format!(r"\\nas\{USER}\{FOLDER}\lost.mov"),
        ..file
    };
    fx.asset("/assets/lost", "footage", None);
    fx.run(
        "asset.set_file",
        json!({"path": "/assets/lost", "file": lost}),
    );
    fx.asset("/assets/gone", "footage", Some(&rejected));
    fx.run("prim.delete", json!({"path": "/assets/gone"}));
    fx.create("/comps/deleted-scene", "Comp");
    fx.run("prim.delete", json!({"path": "/comps/deleted-scene"}));
    // A path an effect noted; a name that was changed.
    let layer = "/comps/main/layers/plate";
    let text = |s: &str| json!({"type": "string", "value": s});
    for path in [
        format!(r"C:\Users\{USER}\{FOLDER}\film.cube"),
        format!("/Users/{USER}/{FOLDER}/film.cube"),
    ] {
        fx.set(layer, "lut_file", text(&path));
    }
    fx.set(layer, "name", text("abgelehnt"));
    fx.set(layer, "name", text("Plate"));
    // What scripts and After Effects keep in the project's XMP.
    let packet = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\" \
         xmlns:my=\"http://example.com/my/\" xmpMM:DocumentID=\"{USER}\" my:kept=\"by a script\">\
         <dc:creator><rdf:Seq><rdf:li>{USER}</rdf:li></rdf:Seq></dc:creator>\
         <my:last>/Users/{USER}/{FOLDER}/film.cube</my:last></rdf:Description></rdf:RDF></x:xmpmeta>"
    );
    fx.set(layer, "ae:xmpPacket", text(&packet));
    fx.project.manifest.path_mappings = vec![bae_model::PathMapping {
        from: "Z:/".into(),
        to: format!("/Users/{USER}/{FOLDER}/"),
    }];
    fx.project.save().unwrap();
    let before = all_text(fx.project.location().unwrap());
    for secret in secrets {
        assert!(before.contains(secret), "the check finds {secret}");
    }

    let out = fx.root.join("handoff/Film.baez");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    let options = partial();
    pack(&fx.source(), &out, &options, WriteOptions::default()).unwrap();
    let folder = fx.root.join("collected");
    collect_files(&fx.source(), &folder.join("Film.bae"), &options).unwrap();
    let alone = fx.root.join("alone");
    let project_only = PackOptions {
        project_only: true,
        ..partial()
    };
    collect_files(&fx.source(), &alone.join("Film.bae"), &project_only).unwrap();
    for package in [&out, &folder, &alone] {
        let text = all_text(package);
        for secret in secrets
            .iter()
            .copied()
            .chain([&*bae_model::asset::to_slash(&fx.root)])
        {
            assert!(!text.contains(secret), "{secret} in {}", package.display());
        }
    }

    // It is the same project, and its footage is found in it.
    let opened = open_project(&out).unwrap();
    assert_eq!(opened.missing(), [p("/assets/d"), p("/assets/lost")]);
    let stage = &opened.project.stage;
    let value = |path: &str, attr: &str| stage.prim(&p(path)).unwrap().value(attr).cloned();
    assert_eq!(
        value(layer, "name"),
        Some(bae_model::Value::String("Plate".into()))
    );
    assert_eq!(
        value(layer, "lut_file"),
        Some(bae_model::Value::String("film.cube".into()))
    );
    let Some(bae_model::Value::String(packet)) = value(layer, "ae:xmpPacket") else {
        panic!("the packet of scripts stays");
    };
    assert!(
        packet.contains("my:kept=\"by a script\"")
            && packet.contains("<my:last>film.cube</my:last>")
    );
    let file = AssetFile::from_prim(&stage.prim(&p("/assets/win")).unwrap()).unwrap();
    assert_eq!(file.original, "plate.mov");
    assert_eq!(file.relative.as_deref(), Some("assets/plate.mov"));
    let paths = |stage: &Stage| -> Vec<PrimPath> { stage.traverse() };
    assert_eq!(paths(stage), paths(&fx.project.stage));
}

// ---- saving as a project that carries its footage ----

impl Fixture {
    /// Saves to `target` with everything the project shows. `carried`: what
    /// the file had of it when it was saved last.
    fn save_complete(&mut self, target: &Path, carried: &mut Carried) -> LeftOut {
        let found = self.prepare(target, carried);
        found.apply(&mut self.project.stage).unwrap();
        let left_out = found.left_out.clone();
        let saved = found
            .into_contents(self.project.contents())
            .write(target, WriteJob::default())
            .unwrap();
        self.project.saved(&saved);
        *carried = embed::carried(&self.project.stage);
        left_out
    }

    fn prepare(&self, target: &Path, carried: &Carried) -> Preparation {
        let footage = Footage::of(&self.source());
        footage.prepare(target, carried, None, None).unwrap()
    }
}

fn entries(package: &Path) -> Vec<(String, u64)> {
    PackageReader::open(package)
        .unwrap()
        .entries()
        .map(|e| (e.name.clone(), e.size))
        .collect()
}

/// Every file goes in, also what no layer uses (an expression may read it), a
/// proxy, the textures of a 3D model and a mask's Photoshop file; what is
/// missing is said.
#[test]
fn a_saved_baez_holds_everything_the_project_shows() {
    let (mut fx, originals) = Fixture::new();
    let proxy = fx.root.join("music/proxy.mov");
    write(&proxy, &bytes(4, 700));
    fx.asset("/assets/a/proxy", "footage", Some(&proxy));
    let model = fx.root.join("shared/models/cube.obj");
    write(&model, b"mtllib cube.mtl\nv 0 0 0\n");
    write(
        &fx.root.join("shared/models/cube.mtl"),
        b"map_Kd tex/wood.png\n",
    );
    write(&fx.root.join("shared/models/tex/wood.png"), &bytes(5, 90));
    fx.asset("/assets/cube", "model", Some(&model));
    let psd = fx.root.join("shared/matte.psd");
    write(&psd, &bytes(6, 80));
    fx.create("/comps/main/layers/plate/masks", "Folder");
    fx.create("/comps/main/layers/plate/masks/pixels", "Mask");
    let mask = AssetFile::from_path(&psd, None, false).unwrap();
    fx.run(
        "asset.set_file",
        json!({"path": "/comps/main/layers/plate/masks/pixels", "file": mask}),
    );

    let out = fx.root.join("handoff/Film.baez");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    let left_out = fx.save_complete(&out, &mut Carried::new());
    assert_eq!(
        left_out.missing,
        [("d.mov".to_owned(), fx.file_of("/assets/d").original.clone())]
    );
    let relative = fx.file_of("/assets/a").relative;
    assert_eq!(relative.as_deref(), Some("assets/a.mov"));
    originals.assert_unchanged();

    // Here, the originals are used: nothing to take out of the package.
    let here = open_project(&out).unwrap();
    assert!(matches!(
        here.locate(&p("/assets/a")),
        AssetLocation::File { .. }
    ));

    // Another computer: only the package.
    fx.move_originals_away();
    let there = open_project(&out).unwrap();
    assert_eq!(there.missing(), [p("/assets/d")]);
    let package = PackageReader::open(&out).unwrap();
    let read = |asset: &str| match there.locate(&p(asset)) {
        AssetLocation::Packaged { entry } => package.read_entry(&entry).unwrap(),
        other => panic!("{asset}: {other:?}"),
    };
    assert_eq!(read("/assets/a"), bytes(1, 64 * 1024));
    assert_eq!(read("/assets/b"), bytes(2, 3000));
    assert_eq!(read("/assets/seq"), bytes(10, 2000));
    assert_eq!(read("/assets/c"), bytes(3, 5000));
    assert_eq!(read("/assets/a/proxy"), bytes(4, 700));
    let mask = "/comps/main/layers/plate/masks/pixels";
    let mask = AssetFile::from_prim(&there.project.stage.prim(&p(mask)).unwrap()).unwrap();
    assert_eq!(
        package.read_entry(&mask.relative.unwrap()).unwrap(),
        bytes(6, 80)
    );
    let names: Vec<String> = entries(&out).into_iter().map(|(n, _)| n).collect();
    for name in [
        "assets/shot/shot_0003.png",
        "assets/cube/cube.obj",
        "assets/cube/cube.mtl",
        "assets/cube/tex/wood.png",
    ] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    assert!(!names.iter().any(|n| n.ends_with("notes.txt")));
}

/// Later saves copy only what is new or changed; what was removed from the
/// project goes, unless the package has the only copy.
#[test]
fn saving_a_baez_again_copies_only_what_changed() {
    let (mut fx, _) = Fixture::new();
    let out = fx.root.join("work/Film.baez");
    let mut carried = Carried::new();
    fx.save_complete(&out, &mut carried);
    let first = entries(&out);
    let again = fx.prepare(&out, &carried);
    assert!(again.bytes() == 0 && !again.edits(), "{again:?}");
    fx.save_complete(&out, &mut carried);
    assert_eq!(entries(&out), first);

    // Rendered anew and reloaded: the copy is replaced.
    let b = fx.root.join("shared/stills/b.png");
    write(&b, &bytes(20, 3100));
    let file = AssetFile::from_path(&b, None, false).unwrap();
    fx.run("asset.set_file", json!({"path": "/assets/b", "file": file}));
    // A frame more, and reloaded.
    write(&fx.root.join("renders/seq/shot_0004.png"), &bytes(13, 2003));
    let first = fx.root.join("renders/seq/shot_0001.png");
    let file = AssetFile::from_path(&first, None, false).unwrap();
    fx.run(
        "asset.set_file",
        json!({"path": "/assets/seq", "file": file}),
    );
    // New footage.
    let e = fx.root.join("music/e.wav");
    write(&e, &bytes(6, 400));
    fx.asset("/assets/e", "footage", Some(&e));
    // Removed footage: `c` can be copied again, `a` cannot.
    fx.run("prim.delete", json!({"path": "/assets/c"}));
    fx.run("prim.delete", json!({"path": "/assets/a"}));
    fs::remove_file(fx.root.join("work/footage/a.mov")).unwrap();
    fx.save_complete(&out, &mut carried);
    let now = entries(&out);
    assert_eq!(now.len(), 7, "{now:?}");
    let size = |name: &str| now.iter().find(|(n, _)| n == name).map(|(_, s)| *s);
    assert_eq!(size("assets/b.png"), Some(3100));
    assert_eq!(size("assets/shot/shot_0004.png"), Some(2003));
    assert_eq!(size("assets/e.wav"), Some(400));
    assert_eq!(size("assets/c.wav"), None);
    assert_eq!(size("assets/a.mov"), Some(64 * 1024));

    // Saved elsewhere as a `.bae`: what is in the package goes along.
    let bae = fx.root.join("elsewhere/Film.bae");
    fs::create_dir_all(bae.parent().unwrap()).unwrap();
    fx.project.save_as(&bae).unwrap();
    fx.move_originals_away();
    assert_eq!(open_project(&bae).unwrap().missing(), [p("/assets/d")]);
}

/// Two people save the same package: each one's footage is found.
#[test]
fn footage_of_two_people_stays_in_the_package() {
    let (mut fx, _) = Fixture::new();
    let out = fx.root.join("work/Film.baez");
    let mut carried = Carried::new();
    fx.save_complete(&out, &mut carried);
    let mut other = Project::open(&out).unwrap();
    let theirs = fx.root.join("music/theirs.wav");
    write(&theirs, &bytes(7, 300));
    fx.asset("/assets/theirs", "footage", Some(&theirs));
    fx.save_complete(&out, &mut carried);

    embed::save(&mut other).unwrap();
    fx.move_originals_away();
    let opened = open_project(&out).unwrap();
    assert!(matches!(
        opened.locate(&p("/assets/theirs")),
        AssetLocation::Packaged { .. }
    ));
    assert_eq!(opened.missing(), [p("/assets/d")]);
}

fn handoff_omits_local_checkpoints(collect: bool) {
    use std::io::Write as _;
    let (fx, _) = Fixture::new();
    let local = fx.project.location().unwrap();
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(local)
        .unwrap();
    let mut zip = zip::ZipWriter::new_append(file).unwrap();
    let entry = format!("checkpoints/nodes/{}", "e".repeat(64));
    zip.start_file(&entry, zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"private-checkpoint-value").unwrap();
    zip.finish().unwrap();
    assert!(all_text(local).contains("private-checkpoint-value"));
    let out = fx.root.join(if collect {
        "give/Film.bae"
    } else {
        "Film.baez"
    });
    if collect {
        collect_files(&fx.source(), &out, &partial()).unwrap();
    } else {
        pack(&fx.source(), &out, &partial(), WriteOptions::default()).unwrap();
    }
    let bytes = all_text(&out);
    for secret in [
        "private-checkpoint-value",
        "checkpoints/nodes/",
        &bae_model::asset::to_slash(&fx.root),
    ] {
        assert!(!bytes.contains(secret));
    }
}
#[test]
fn collect_does_not_send_private_checkpoint_paths() {
    handoff_omits_local_checkpoints(true);
}
#[test]
fn pack_does_not_send_private_checkpoint_paths() {
    handoff_omits_local_checkpoints(false);
}

fn partial() -> PackOptions {
    PackOptions {
        fail_on_missing: false,
        ..Default::default()
    }
}

fn use_only() -> PackOptions {
    PackOptions {
        roots: vec![p("/main")],
        include_unused: false,
        reduce: true,
        ..Default::default()
    }
}

#[test]
fn handoff_expression_names_proxies_and_uncertain_lookups() {
    let mut fx = Fixture::empty();
    fx.create("/main", "Comp");
    fx.layer("/main/title", "text", None);
    fx.create("/nested", "Comp");
    fx.set("/nested", "name", json!({"type":"string","value":"图形"}));
    fx.layer("/nested/clip", "footage", Some(("asset_ref", "/still")));
    for (id, name) in [
        ("/data", "表格.csv"),
        ("/still", "still.png"),
        ("/still/proxy", "proxy.png"),
        ("/other", "other.wav"),
    ] {
        let path = fx.root.join(name);
        write(&path, name.as_bytes());
        fx.asset(id, "footage", Some(&path));
        fx.set(id, "name", json!({"type":"string","value":name}));
    }
    let source =
        r#"comp( /* a */ '图形').width + footage("表格.csv").width // footage("other.wav")"#;
    let set = |fx: &mut Fixture, text: &str| {
        fx.run(
            "attr.set_expression",
            json!({"path":"/main/title","attr":"opacity","source":text}),
        );
    };
    set(&mut fx, source);
    let out = fx.root.join("表达式.baez");
    pack(&fx.source(), &out, &use_only(), WriteOptions::default()).unwrap();
    let opened = open_project(out).unwrap();
    assert!(opened.project.stage.has_prim(&p("/nested")));
    assert!(!opened.project.stage.has_prim(&p("/other")));
    for id in ["/data", "/still", "/still/proxy"] {
        assert!(
            matches!(opened.locate(&p(id)), AssetLocation::Packaged { .. }),
            "{id}"
        );
    }
    for text in [
        "footage('other' + ext)",
        "thisProject.item(i)",
        "comp(name)",
        "let f = footage; f(x)",
    ] {
        set(&mut fx, text);
        let report = scan(&fx.source(), &use_only()).unwrap();
        assert_eq!(report.stats.packed, 4, "{text}");
    }
}

#[test]
fn handoff_reports_holes_and_requires_consent_before_overwriting() {
    let (mut fx, _) = Fixture::new();
    fs::remove_file(fx.root.join("renders/seq/shot_0002.png")).unwrap();
    let out = fx.root.join("safe.baez");
    write(&out, b"previous");
    let report = scan(&fx.source(), &Default::default()).unwrap();
    let detail = serde_json::to_string(&report).unwrap();
    for s in [
        "shot_0002.png",
        "/comps/pre/layers/seq",
        "/comps/other/layers/x",
        "gone/d.mov",
    ] {
        assert!(detail.contains(s), "{s} in {detail}");
    }
    assert!(
        pack(
            &fx.source(),
            &out,
            &Default::default(),
            WriteOptions { overwrite: true }
        )
        .is_err()
    );
    assert_eq!(fs::read(&out).unwrap(), b"previous");
    assert!(
        fx.registry
            .execute(
                &mut fx.project.stage,
                &who(),
                "package.collect",
                json!({"output":fx.root.join("folder/copy.bae")})
            )
            .is_err()
    );
    let partial = PackOptions {
        fail_on_missing: false,
        ..Default::default()
    };
    let report = pack(
        &fx.source(),
        &out,
        &partial,
        WriteOptions { overwrite: true },
    )
    .unwrap();
    assert!(!report.is_self_contained());
    let reader = PackageReader::open(out).unwrap();
    assert!(reader.contains("assets/shot/shot_0003.png"));
}

#[test]
fn handoff_walks_linked_projects_and_survives_unpack() {
    let mut fx = Fixture::empty();
    let base = fx.root.join("原始");
    fs::create_dir(&base).unwrap();
    let mut originals = Vec::new();
    for (id, next) in [("A", "B"), ("B", "C"), ("C", "A")] {
        fx.project = Project::new();
        let loc = base.join(format!("{id}.bae"));
        fx.project.save_as(&loc).unwrap();
        fx.create("/main", "Comp");
        fx.create("/main/link", "Folder");
        fx.run("prim.set_references",json!({"path":"/main/link","references":[{"project":format!("../{next}.bae"),"prim":"/main"}]}));
        let clip = base.join(id).join("同名.wav");
        write(&clip, id.as_bytes());
        fx.asset("/clip", "footage", Some(&clip));
        fx.layer("/main/sound", "audio", Some(("asset_ref", "/clip")));
        let shared = base.join("shared.json");
        if !shared.exists() {
            write(&shared, b"{}");
        }
        fx.asset("/common", "footage", Some(&shared));
        fx.project.save().unwrap();
        originals.extend([loc, clip]);
    }
    let before = Originals::capture(&originals);
    fx.project = Project::open(base.join("A.bae")).unwrap();
    let out = fx.root.join("film.baez");
    pack(&fx.source(), &out, &Default::default(), Default::default()).unwrap();
    before.assert_unchanged();
    fs::rename(&base, fx.root.join("moved")).unwrap();
    let check = |out: &Path| {
        let opened = open_project(out).unwrap();
        let pkg = opened.assets.package().unwrap();
        assert_eq!(
            pkg.entries().filter(|e| e.name.ends_with(".bae")).count(),
            2
        );
        assert_eq!(
            pkg.entries().filter(|e| e.name.ends_with(".json")).count(),
            1
        );
        let mut stage = &opened.project.stage;
        for id in ["A", "B", "C"] {
            let item = stage.prim(&p("/clip")).unwrap();
            let f = AssetFile::from_prim(&item).unwrap();
            assert_eq!(
                pkg.read_entry(f.relative.as_deref().unwrap()).unwrap(),
                id.as_bytes()
            );
            if id != "C" {
                let key = stage.prim(&p("/main/link")).unwrap().references()[0]
                    .project
                    .as_ref()
                    .unwrap()
                    .clone();
                stage = stage.attached_project(&key).unwrap();
            }
        }
    };
    check(&out);
    let folder = fx.root.join("folder/new.bae");
    unpack(&out, &folder).unwrap();
    let a = Project::open(&folder).unwrap();
    assert!(a.stage.attached_projects().next().is_some());
    let again = fx.root.join("new.baez");
    pack(
        &PackSource::project(&a),
        &again,
        &Default::default(),
        Default::default(),
    )
    .unwrap();
    check(&again);
}

#[test]
fn handoff_effect_and_literal_paths_are_portable() {
    let mut fx = Fixture::empty();
    fx.create("/main", "Comp");
    fx.layer("/main/layer", "footage", None);
    fx.create("/main/layer/fx", "Effect");
    let lut = fx.root.join("调色.cube");
    let data = fx.root.join("data.json");
    write(&lut, b"lut");
    write(&data, b"{}");
    fx.set(
        "/main/layer/fx",
        "lut_file",
        json!({"type":"string","value":bae_model::asset::to_slash(&lut)}),
    );
    fx.run("attr.set_expression",json!({"path":"/main/layer","attr":"opacity","source":format!("read('{}')",bae_model::asset::to_slash(&data))}));
    let out = fx.root.join("out.baez");
    pack(&fx.source(), &out, &use_only(), Default::default()).unwrap();
    let opened = open_project(out).unwrap();
    let stage = &opened.project.stage;
    let reader = opened.assets.package().unwrap();
    let effect = stage.prim(&p("/main/layer/fx")).unwrap();
    assert_eq!(
        reader
            .read_entry(effect.value("lut_file").unwrap().as_str().unwrap())
            .unwrap(),
        b"lut"
    );
    let layer = stage.prim(&p("/main/layer")).unwrap();
    assert!(
        layer
            .attr("opacity")
            .unwrap()
            .expression
            .as_ref()
            .unwrap()
            .source
            .contains("assets/data.json")
    );
    assert_eq!(reader.read_entry("assets/data.json").unwrap(), b"{}");
}

#[test]
fn related_files_are_recursive_and_missing_network_links_are_reported() {
    let mut fx = Fixture::empty();
    fx.create("/main", "Comp");
    fx.layer("/main/title", "text", None);
    let base = fx.root.join("input");
    let preset = base.join("preset.ffx");
    let psd = base.join("layers.psd");
    let smart = base.join("对象.json");
    let script = base.join("code.jsx");
    let data = base.join("数据.csv");
    let model = base.join("chair.gltf");
    let to_slash = bae_model::asset::to_slash;
    write(
        &model,
        br#"{"images":[{"uri":"tex/a.png"}],"buffers":[{"uri":"motion.bin"}]}"#,
    );
    write(&base.join("tex/a.png"), b"texture");
    write(&base.join("motion.bin"), b"cache");
    write(&data, b"x,y\n1,2");
    write(
        &script,
        format!("read({})", json!(to_slash(&data))).as_bytes(),
    );
    write(&smart, br#"{"source":"code.jsx"}"#);
    write(
        &psd,
        format!("8BPS\0lnkE\0file://{}\0", to_slash(&smart)).as_bytes(),
    );
    write(&preset, format!("\0{}\0", to_slash(&psd)).as_bytes());
    fx.asset("/chair", "footage", Some(&model));
    fx.set(
        "/main/title",
        "preset_file",
        json!({"type":"string","value":to_slash(&preset)}),
    );
    fx.set(
        "/main/title",
        "cache:path",
        json!({"type":"string","value":"//offline.invalid/archive/roto.cache"}),
    );
    let report = scan(&fx.source(), &Default::default()).unwrap();
    let warnings = serde_json::to_string(&report.warnings).unwrap();
    assert!(
        warnings.contains("offline.invalid") && warnings.contains("/main/title"),
        "{warnings}"
    );
    let output = fx.root.join("related.baez");
    assert!(
        pack(
            &fx.source(),
            &output,
            &Default::default(),
            Default::default()
        )
        .is_err()
    );
    let report = pack(&fx.source(), &output, &partial(), Default::default()).unwrap();
    assert!(!report.is_self_contained());
    fs::rename(&base, fx.root.join("hidden")).unwrap();
    let reader = PackageReader::open(&output).unwrap();
    for suffix in [
        "chair.gltf",
        "tex/a.png",
        "motion.bin",
        "preset.ffx",
        "layers.psd",
        "对象.json",
        "code.jsx",
        "数据.csv",
    ] {
        assert!(
            reader.entries().any(|e| e.name.ends_with(suffix)),
            "{suffix}"
        );
    }
    let script = String::from_utf8(reader.read_entry("assets/code.jsx").unwrap()).unwrap();
    assert_eq!(script, "read(\"数据.csv\")");
}

#[test]
fn repack_embedded_child_uses_the_outer_archive_without_borrowing_a_namesake() {
    let mut fx = Fixture::empty();
    let clip = fx.root.join("relative/take.wav");
    write(&clip, b"child");
    fx.create("/main", "Comp");
    fx.asset("/clip", "footage", Some(&clip));
    let child = fx.root.join("relative/child.baez");
    pack(
        &fx.source(),
        &child,
        &Default::default(),
        Default::default(),
    )
    .unwrap();
    fs::remove_file(clip).unwrap();
    fx.project = Project::new();
    fx.project
        .save_as(fx.root.join("relative/main.bae"))
        .unwrap();
    fx.create("/main", "Comp");
    fx.create("/main/ext", "Folder");
    fx.run(
        "prim.set_references",
        json!({"path":"/main/ext","references":[{"project":"../child.baez","prim":"/main"}]}),
    );
    let take = fx.root.join("root/take.wav");
    write(&take, b"main");
    fx.asset("/clip", "footage", Some(&take));
    let first = fx.root.join("first.baez");
    pack(
        &fx.source(),
        &first,
        &Default::default(),
        Default::default(),
    )
    .unwrap();
    fs::rename(fx.root.join("relative"), fx.root.join("gone")).unwrap();
    fs::remove_file(take).unwrap();
    let input = Project::open(first).unwrap();
    let out = fx.root.join("second.baez");
    pack(
        &PackSource::project(&input),
        &out,
        &Default::default(),
        Default::default(),
    )
    .unwrap();
    let opened = open_project(&out).unwrap();
    let reader = opened.assets.package().unwrap();
    let child = opened
        .project
        .stage
        .attached_project("assets/child.baez")
        .unwrap();
    for (stage, expected) in [(&opened.project.stage, "main"), (child, "child")] {
        let file = AssetFile::from_prim(&stage.prim(&p("/clip")).unwrap()).unwrap();
        assert_eq!(
            reader
                .read_entry(file.relative.as_deref().unwrap())
                .unwrap(),
            expected.as_bytes()
        );
    }
}

#[test]
fn find_files_fills_only_an_unambiguous_gap_without_editing_the_sequence() {
    let (fx, _) = Fixture::new();
    let frame = "shot_0002.png";
    let original = fx.root.join("renders/seq").join(frame);
    let search = fx.root.join("recovered");
    fs::create_dir(&search).unwrap();
    fs::rename(&original, search.join(frame)).unwrap();
    let mut options = PackOptions {
        roots: vec![p("/comps/main")],
        include_unused: false,
        search_dirs: vec![search],
        ..Default::default()
    };
    let output = fx.root.join("fixed.baez");
    pack(&fx.source(), &output, &options, Default::default()).unwrap();
    let package = PackageReader::open(output).unwrap();
    assert_eq!(
        package.read_entry("assets/shot/shot_0002.png").unwrap(),
        bytes(11, 2001)
    );
    assert!(!original.exists());
    let other = fx.root.join("different");
    write(&other.join(frame), b"different");
    options.search_dirs.push(other);
    let report = scan(&fx.source(), &options).unwrap();
    assert_eq!(report.stats.missing, 1);
}

#[test]
fn extension_file_links_follow_collect_unpack_and_repack() {
    let mut fx = Fixture::empty();
    let cache = fx.root.join("generated/fill.cache");
    write(&cache, b"generated");
    fx.project.manifest.extra.insert(
        "extension".into(),
        json!({"frames":[{"cache":bae_model::asset::to_slash(&cache)}]}),
    );
    let out = fx.root.join("fill.baez");
    pack(&fx.source(), &out, &Default::default(), Default::default()).unwrap();
    let collected = fx.root.join("copy/collected.bae");
    collect_files(&fx.source(), &collected, &Default::default()).unwrap();
    fs::remove_file(cache).unwrap();
    let moved = fx.root.join("expanded/film.bae");
    unpack(&out, &moved).unwrap();
    for doc in [collected, moved] {
        let project = Project::open(&doc).unwrap();
        let cache = project.manifest.extra["extension"]["frames"][0]["cache"]
            .as_str()
            .unwrap();
        assert_eq!(cache, "../assets/fill.cache");
        let archive = doc.with_extension("baez");
        pack(
            &PackSource::project(&project),
            &archive,
            &Default::default(),
            Default::default(),
        )
        .unwrap();
        let pkg = PackageReader::open(archive).unwrap();
        assert_eq!(pkg.read_entry("assets/fill.cache").unwrap(), b"generated");
    }
}

#[test]
fn combined_cyclic_handoff_keeps_models_reached_only_through_effects() {
    let mut fx = Fixture::empty();
    let dir = fx.root.join("原始");
    fs::create_dir_all(&dir).unwrap();
    let text = |s: &str| json!({"type":"string","value":s});
    for (id, next) in [("A", "B"), ("B", "C"), ("C", "A")] {
        fx.project = Project::new();
        fx.project.save_as(dir.join(format!("{id}.bae"))).unwrap();
        fx.create("/main", "Comp");
        fx.create("/main/ref", "Folder");
        fx.run("prim.set_references",json!({"path":"/main/ref","references":[{"project":format!("../{next}.bae"),"prim":"/main"}]}));
        let clip = dir.join(id).join("乐器.wav");
        write(&clip, id.as_bytes());
        fx.asset("/clip", "footage", Some(&clip));
        fx.layer("/main/sound", "audio", Some(("asset_ref", "/clip")));
        if id == "A" {
            for (p, file) in [
                ("/clip/proxy", "proxy.wav"),
                ("/data", "表格.csv"),
                ("/dynamic", "day.json"),
            ] {
                let input = dir.join(file);
                write(&input, b"1");
                fx.asset(p, "footage", Some(&input));
                fx.set(p, "name", text(file));
            }
            fx.run("attr.set_expression",json!({"path":"/main/sound","attr":"opacity","source":r#"footage("表格.csv").width + footage("day" + ext).height"#}));
            for n in [1, 3] {
                write(&dir.join(format!("fill_{n:04}.png")), b"fill");
            }
            fx.asset("/fill", "sequence", Some(&dir.join("fill_0001.png")));
            fx.set("/fill", "sequence:pattern", text("fill_####.png"));
            fx.layer("/main/fill", "footage", Some(("asset_ref", "/fill")));
            fx.set(
                "/main/fill",
                "roto:path",
                text("//offline.invalid/data/roto.bin"),
            );
        }
        if id == "C" {
            fx.create("/main/sound/fx", "Effect");
            let model = dir.join("scene.gltf");
            write(
                &model,
                br#"{"images":[{"uri":"tex/a.png"}],"buffers":[{"uri":"motion.bin"}]}"#,
            );
            write(&dir.join("tex/a.png"), b"pixels");
            write(&dir.join("motion.bin"), b"cache");
            write(&dir.join("色彩.cube"), b"lut");
            for (attr, file) in [("model_file", model), ("lut_file", dir.join("色彩.cube"))] {
                fx.set(
                    "/main/sound/fx",
                    attr,
                    text(&bae_model::asset::to_slash(&file)),
                );
            }
        }
        fx.project.save().unwrap();
    }
    let project = Project::open(dir.join("A.bae")).unwrap();
    let input = PackSource::project(&project);
    let output = fx.root.join("all.baez");
    let opts = PackOptions {
        fail_on_missing: false,
        ..use_only()
    };
    let report = scan(&input, &opts).unwrap();
    let warnings = serde_json::to_string(&report.warnings).unwrap();
    assert!(
        warnings.contains("fill_0002.png") && warnings.contains("offline.invalid"),
        "{warnings}"
    );
    assert!(pack(&input, &output, &use_only(), Default::default()).is_err());
    pack(&input, &output, &opts, Default::default()).unwrap();
    fs::rename(&dir, fx.root.join("offline")).unwrap();
    let check = |file: &Path| {
        let reader = PackageReader::open(file).unwrap();
        for suffix in [
            "tex/a.png",
            "motion.bin",
            "scene.gltf",
            "色彩.cube",
            "表格.csv",
            "day.json",
            "fill_0001.png",
            "fill_0003.png",
            "proxy.wav",
            "B.bae",
            "C.bae",
        ] {
            assert_eq!(
                reader
                    .entries()
                    .filter(|e| e.name.ends_with(suffix))
                    .count(),
                1,
                "{suffix}"
            );
        }
        assert_eq!(
            reader
                .entries()
                .filter(|e| e.name.ends_with(".wav"))
                .count(),
            4
        );
    };
    check(&output);
    let again = fx.root.join("again.baez");
    let moved = Project::open(&output).unwrap();
    pack(
        &PackSource::project(&moved),
        &again,
        &partial(),
        Default::default(),
    )
    .unwrap();
    check(&again);
}

#[test]
fn opaque_link_targets_survive_unpack_without_originals() {
    let mut fx = Fixture::empty();
    fx.create("/main", "Comp");
    let source = fx.root.join("inputs");
    for id in ["first", "second"] {
        let table = source.join(id).join("table.cube");
        let preset = source.join(format!("{id}.ffx"));
        write(&table, id.as_bytes());
        write(
            &preset,
            format!("\0{}\0", bae_model::asset::to_slash(&table)).as_bytes(),
        );
        fx.asset(&format!("/{id}"), "footage", Some(&preset));
    }
    let one = fx.root.join("one.baez");
    pack(&fx.source(), &one, &partial(), Default::default()).unwrap();
    fs::rename(source, fx.root.join("offline")).unwrap();
    let folder = fx.root.join("folder/copy.bae");
    unpack(&one, &folder).unwrap();
    for file in [one, folder] {
        let project = Project::open(&file).unwrap();
        let out = file.with_extension("delivery.baez");
        let report = pack(
            &PackSource::project(&project),
            &out,
            &partial(),
            Default::default(),
        )
        .unwrap();
        assert!(!report.is_self_contained());
        let pkg = PackageReader::open(out).unwrap();
        let mut contents: Vec<_> = pkg
            .entries()
            .filter(|e| e.name.ends_with(".cube"))
            .map(|e| pkg.read_entry(&e.name).unwrap())
            .collect();
        contents.sort();
        assert_eq!(contents, [b"first".to_vec(), b"second".to_vec()]);
    }
}

#[test]
fn verify_from_child_sees_the_root_once_before_the_cycle_stops() {
    let mut fx = Fixture::empty();
    for (id, other) in [("A", "B"), ("B", "A")] {
        fx.project = Project::new();
        fx.project
            .save_as(fx.root.join(format!("{id}.bae")))
            .unwrap();
        fx.create("/main", "Comp");
        fx.create("/main/ref", "Folder");
        fx.run("prim.set_references",json!({"path":"/main/ref","references":[{"project":format!("../{other}.bae"),"prim":"/main"}]}));
        fx.project.save().unwrap();
    }
    let project = Project::open(fx.root.join("A.bae")).unwrap();
    let out = fx.root.join("ab.baez");
    pack(
        &PackSource::project(&project),
        &out,
        &Default::default(),
        Default::default(),
    )
    .unwrap();
    let child = Project::open_isolated(&out, Some("assets/B.bae")).unwrap();
    let root = child.stage.attached_project(".").expect("root of package");
    assert!(root.attached_project("assets/B.bae").is_none());
    let a = Project::open_isolated(&out, None).unwrap();
    let b = a.stage.attached_project("assets/B.bae").unwrap();
    assert!(b.attached_project(".").is_none());
}
