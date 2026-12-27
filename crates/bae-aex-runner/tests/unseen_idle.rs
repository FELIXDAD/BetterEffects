//! What a plug-in asks in its idle time: BAE stands still then, so the user cannot say that they
//! want to see it. The plug-in starts again where they are, once, and asks there. With one of
//! BAE's own (`examples/opens_windows.rs`).
#![cfg(windows)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bae_model::PrimPath;
use bae_plugin::{AppEffectRegistries, Notices};
use bae_render::{LayerContent, RenderComp, RenderEffect, RenderLayer, RenderRequest, Renderer};
use windows_sys::Win32::UI::WindowsAndMessaging as win;
use windows_sys::core::w;

const RUNNER: &str = env!("CARGO_BIN_EXE_bae-aex-runner");

/// The message box, where the user is.
fn question() -> windows_sys::Win32::Foundation::HWND {
    // SAFETY: strings that end with 0.
    unsafe { win::FindWindowW(w!("#32770"), w!("BAE asks")) }
}

#[test]
fn what_is_asked_in_idle_time_is_seen_after_one_start() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let folder = std::env::temp_dir().join(format!("bae-aex-unseen-idle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let library = Path::new(RUNNER).with_file_name("examples");
    let library = library.join(libloading::library_filename("opens_windows"));
    std::fs::copy(library, folder.join("opens_windows.aex")).unwrap();
    let (asks, log) = (folder.join("asks"), folder.join("log"));
    // SAFETY: nothing else reads them yet.
    unsafe {
        std::env::set_var("BAE_OPENS_WINDOWS_ASKS", &asks);
        std::env::set_var("BAE_OPENS_WINDOWS_LOG", &log);
    }
    let said = || std::fs::read_to_string(&log).unwrap_or_default();
    let count = |what: &str| said().matches(what).count();
    bae_aex_host::windows::watch(|| {});
    let registries = AppEffectRegistries {
        definitions: Arc::new(bae_app::Registry::default()),
        effects: Arc::new(bae_app::Registry::default()),
    };
    let done = bae_aex::catalog::register_installed(
        &registries,
        &Notices::default(),
        Path::new(RUNNER),
        &bae_aex::catalog::CacheFile::new(folder.join("cache.json")),
        std::slice::from_ref(&folder),
        bae_app::PendingRegistrations::start().1,
        false,
    );
    assert_eq!(done.effects, 1, "{:?}", done.problems);

    // It draws: it has its process, and idle time as it should.
    let mut renderer = Renderer::new(gpu);
    renderer.sync_effects(&registries.effects);
    let content = LayerContent::Solid {
        color: [0.5, 0.5, 0.25, 1.0],
        width: 64,
        height: 32,
    };
    let path = PrimPath::new("/comp/layers/solid").unwrap();
    let mut layer = RenderLayer::new(path.clone(), content);
    layer.effects = vec![RenderEffect {
        path: path.child("effects").unwrap().child("it").unwrap(),
        effect: "BAE Opens Windows".into(),
        enabled: true,
        params: Vec::new(),
    }];
    let mut comp = RenderComp::new(PrimPath::new("/comp").unwrap(), 64, 32);
    comp.layers = vec![layer];
    renderer
        .render_frame(&comp, &RenderRequest::default())
        .unwrap();
    assert_eq!(count("draws"), 1, "{}", said());
    let mut stamp = 0;
    let mut idle = || {
        stamp += 1;
        let began = Instant::now();
        let script = &mut |_: &str, _: &str| (Err("no scripts here".to_owned()), 0);
        bae_aex::effect::idle(None, stamp, script);
        began.elapsed()
    };
    idle();
    assert_eq!(count("idles"), 1, "{}", said());
    let starts = count("starts");
    assert!(question().is_null());

    // It asks something, and once more later: by then it is where the user sees it.
    for time in ["the first", "the second"] {
        let answered = count("idle answered 6");
        std::fs::write(&asks, "idle").unwrap();
        // The user answers what they see, after a while.
        let answers = std::thread::spawn(|| {
            let end = Instant::now() + Duration::from_secs(60);
            while question().is_null() {
                assert!(Instant::now() < end, "the question is not seen");
                std::thread::sleep(Duration::from_millis(20));
            }
            // (Longer than an idle hook without a question may take.)
            std::thread::sleep(Duration::from_secs(12));
            // SAFETY: the box found; "Yes".
            unsafe { win::PostMessageW(question(), win::WM_COMMAND, win::IDYES as usize, 0) };
        });
        let end = Instant::now() + Duration::from_secs(60);
        let mut longest = Duration::ZERO;
        while count("idle answered 6") == answered {
            assert!(Instant::now() < end, "{time}: {}", said());
            longest = longest.max(idle());
            std::thread::sleep(Duration::from_millis(50));
        }
        answers.join().unwrap();
        assert!(longest > Duration::from_secs(12), "{time}: {longest:?}");
        assert_eq!(count("starts"), starts + 1, "{time}: {}", said());
    }

    // From then on it is as before, in the same process.
    let idles = count("idles");
    for _ in 0..5 {
        idle();
    }
    assert_eq!(count("idles"), idles + 5, "{}", said());
    assert_eq!(count("starts"), starts + 1, "{}", said());
    let _ = std::fs::remove_dir_all(&folder);
}
