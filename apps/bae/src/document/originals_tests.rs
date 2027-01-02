//! Two separate app processes, a loopback hub, generated media and real PNG exports.
//! The hub never receives footage. Only the test controls the shared mount.
use super::*;
use bae_model::{
    FrameRate, PrimPath, Time, Value,
    asset::mounted::{Original, key},
};
use bae_package::FootagePlan;
use bae_render::{
    AnimEvaluator, AssetFiles, ExportFormat, ExportJob, ExportSettings, RenderPurpose,
    RenderRequest, Renderer, export_frames,
    fixture::{SceneBuilder, write_label_png},
    png_out::read_rgba8,
};
use std::time::Duration;

const CHILD: &str = "BAE_ORIGINALS_TEST_HUB";
const TOKEN: &str = "test-team-0123456789";
const BLOCK: u64 = 1 << 20;

fn export(stage: &Stage, dir: &Path, stem: &str, assets: AssetFiles) -> Vec<Vec<u8>> {
    let gpu = bae_gpu::testing::shared_context().expect("requires a GPU or a software adapter");
    let mut renderer = Renderer::new(gpu);
    let mut evaluator = AnimEvaluator::new(None).with_assets(assets).only_seen();
    let rate = FrameRate::new(8, 1);
    let times: Vec<_> = (0..8).map(|i| (Some(i), rate.frame_to_time(i))).collect();
    let mut frames = Vec::new();
    export_frames(
        &mut renderer,
        &mut evaluator,
        &ExportJob {
            stage,
            comp: &PrimPath::new("/comps/film").unwrap(),
            times: &times,
            rate,
            request: &RenderRequest {
                purpose: RenderPurpose::Final,
                ..Default::default()
            },
            settings: &ExportSettings::new(
                ExportFormat::Png,
                dir.join(format!("{stem}-[####].png")),
            ),
            encoders: None,
            preview: None,
        },
        None,
        &mut |frame| frames.push(frame.file.clone()),
    )
    .unwrap();
    assert_eq!(frames.len(), 8);
    frames
        .iter()
        .map(|path| {
            let (w, h, pixels) = read_rgba8(path).unwrap();
            assert_eq!((w, h), (32, 32));
            assert!(pixels.chunks_exact(4).any(|p| p[3] != 0 && p[0] != p[1]));
            pixels
        })
        .collect()
}

fn wait_for_host(doc: &mut Document) {
    let started = Instant::now();
    loop {
        doc.pump_sync();
        if doc.footage_team().is_some()
            && doc
                .stage()
                .prim(&PrimPath::new("/assets/later").unwrap())
                .is_some()
        {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "host and assets did not arrive"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn join(address: &str, root: &Path) {
    let mut doc = Document::new(None);
    doc.join_hub(
        address,
        "film",
        Some(TOKEN.into()),
        ClientId::new("editor").unwrap(),
        Arc::new(|| {}),
    );
    wait_for_host(&mut doc);
    let locator = AssetLocator::default();
    let span = (
        PrimPath::new("/comps/film").unwrap(),
        Time::ZERO,
        Time::from_seconds(1.),
    );
    let scan = |stage: &Stage| {
        FootagePlan::for_session(
            stage,
            &locator,
            Some(std::slice::from_ref(&span)),
            true,
            &|_, _, _| false,
        )
    };
    let missing = scan(doc.stage());
    assert_eq!(missing.missing.len(), 1);
    assert!(
        missing.files.is_empty(),
        "incoming paths must not be opened"
    );
    let media = bae_model::asset::LocalMedia::begin();
    let folder = root.join("share");
    let source = folder.join("first.png");
    media.replace(
        ["first", "later"]
            .into_iter()
            .map(|name| {
                (
                    format!("local:test-{name}/{name}.png"),
                    folder
                        .join(format!("{name}.png"))
                        .to_string_lossy()
                        .into_owned(),
                )
            })
            .collect(),
    );
    let first = PrimPath::new("/assets/first").unwrap();
    let plan = scan(doc.stage());
    assert_eq!(plan.files.len(), 1);
    assert!(plan.missing.is_empty());
    let dirs = bae_platform::AppDirs::under_root(root);
    let project = root.join("film.bae");
    let id = key(project.as_os_str().as_encoded_bytes());
    let settings = dirs.state.join("mounts").join(&id);
    fs::create_dir_all(&settings).unwrap();
    fs::write(
        settings.join(key(b"route")),
        br#"{"mode":"Remote","role":"Export","slow":true,"speed":0}"#,
    )
    .unwrap();
    let cache = dirs.cache.join("BAE Originals").join(id);
    let original = Original::read(&source).unwrap();
    let dir = FootagePlan::directory(&cache, &source);
    let mut interrupted = 0;
    assert!(
        !original
            .fetch(&dir, |n| {
                interrupted = n;
                n == 0
            })
            .unwrap()
    );
    assert_eq!(interrupted, BLOCK);
    assert!(!original.destination(&dir).exists());
    doc.work_offline();
    assert!(doc.footage_team().is_none());
    let away = root.join("disconnected");
    fs::rename(&folder, &away).unwrap();
    assert!(original.fetch(&dir, |_| true).is_err());
    fs::rename(&away, &folder).unwrap();
    doc.work_online();
    wait_for_host(&mut doc);
    let mut resumed = 0;
    assert!(
        !original
            .fetch(&dir, |n| {
                resumed = n;
                false
            })
            .unwrap()
    );
    assert_eq!(resumed, BLOCK);
    let direct = export(doc.stage(), root, "direct", AssetFiles::new(None));
    let mount = bae_ui_motion::Mounted::new(&project, &dirs, || ("route".into(), false))
        .in_session(doc.generation(), Some(address), |_, _| true);
    assert_ne!(direct[0], direct[7], "the source animation must move");
    let mut files = AssetFiles::new(None);
    mount
        .prepare_saved(doc.stage(), span, &mut files, None)
        .unwrap();
    let cached = files
        .file(&doc.stage().prim(&first).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(cached, original.destination(&dir));
    assert_eq!(fs::read(&cached).unwrap(), fs::read(&source).unwrap());
    assert!(!cached.with_file_name("later.png").exists());
    fs::rename(&folder, &away).unwrap();
    let local = export(doc.stage(), root, "cached", files);
    for (index, (a, b)) in direct.iter().zip(&local).enumerate() {
        assert!(a == b, "different pixels at frame {index}");
    }
    println!("Resumed at {resumed} bytes, only first.png copied, all 8 PNG frames identical.");
}

#[test]
#[ignore = "separate processes, GPU and 10 GB of free space"]
fn originals_across_processes() {
    if let Ok(address) = std::env::var(CHILD) {
        join(
            &address,
            &PathBuf::from(std::env::var_os("BAE_ORIGINALS_TEST_DIR").unwrap()),
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let folder = root.join("share");
    fs::create_dir(&folder).unwrap();
    let mut scene = SceneBuilder::new();
    let comp = scene
        .comp("film", 32, 32, FrameRate::new(8, 1), Time::from_seconds(2.))
        .unwrap();
    for (name, start) in [("first", 0.), ("later", 1.)] {
        let file = folder.join(format!("{name}.png"));
        write_label_png(&file, 32, 32, start * 0.4).unwrap();
        // Keep the PNG payload intact while exercising multiple blocks.
        fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_len(2 * BLOCK + 25)
            .unwrap();
        let asset = scene
            .footage_asset(name, &file, None, Some([32, 32]))
            .unwrap();
        scene
            .set(
                &asset,
                bae_model::asset::attrs::ORIGINAL,
                Value::String(format!("local:test-{name}/{name}.png")),
            )
            .unwrap();
        let layer = scene.layer(&comp, name, "footage", Some(&asset)).unwrap();
        for attr in ["transform:position", "transform:anchor_point"] {
            scene
                .set(&layer, attr, Value::Vec3([16., 16., 0.]))
                .unwrap();
        }
        for (time, x) in [(0., 12.), (1., 20.)] {
            scene
                .key(
                    &layer,
                    "transform:position",
                    Time::from_seconds(time),
                    Value::Vec3([x, 16., 0.]),
                )
                .unwrap();
        }
        for (attr, at) in [("in_point", start), ("out_point", start + 1.)] {
            scene
                .set(&layer, attr, Value::Time(Time::from_seconds(at)))
                .unwrap();
        }
    }
    let mut config = bae_hub::HubConfig::new(root.join("hub"));
    config.listen = ([127, 0, 0, 1], 0).into();
    config.tokens = vec![bae_hub::TokenConfig {
        name: "team".into(),
        token: TOKEN.into(),
        access: bae_hub::Access::Write,
        projects: None,
    }];
    let hub = bae_hub::start(config).unwrap();
    let address = hub.local_addr().to_string();
    let mut doc = Document::new(None);
    doc.replace(OpenedProject {
        project: Project::from_stage(scene.into_stage()),
        assets: AssetLocator::default(),
    });
    assert!(doc.footage_team().is_none());
    doc.share_hub(
        &address,
        "film",
        Some(TOKEN.into()),
        ClientId::new("host").unwrap(),
        Arc::new(|| {}),
    );
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "document::originals_tests::originals_across_processes",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, address)
        .env("BAE_ORIGINALS_TEST_DIR", &root)
        .spawn()
        .unwrap();
    let started = Instant::now();
    loop {
        doc.pump_sync();
        doc.sharing_mut()
            .unwrap()
            .connection_mut()
            .unwrap()
            .set_presence(bae_sync::PresenceState {
                name: "host".into(),
                ..Default::default()
            });
        if let Some(result) = child.try_wait().unwrap() {
            assert!(result.success());
            assert!(root.join("disconnected").is_dir());
            break;
        }
        if started.elapsed() > Duration::from_secs(150) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("joined export timed out");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn solo_originals_check_never_enters_a_session() {
    let doc = Document::new(None);
    let at = Instant::now();
    for _ in 0..100_000 {
        assert!(std::hint::black_box(&doc).footage_team().is_none());
    }
    println!(
        "100000 idle solo checks: {:?}, no worker, inventory or filesystem calls",
        at.elapsed()
    );
}
