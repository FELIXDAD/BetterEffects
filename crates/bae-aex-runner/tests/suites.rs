//! Suites one plug-in offers another, with plug-ins of BAE's own (`examples/offers_suite.rs`,
//! `ends_at_start.rs`, `asks_for_suites.rs`), found, described and run as those of others.
//! And effects that call each other (`talks.rs`).

mod install;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bae_aex::catalog::{CacheFile, NotLoaded, Registered, register_installed};
use bae_aex_host::definitions::Definition;
use bae_aex_host::ipc::{
    BesideEffect, CompLayer, Depth, Frame, FrameContext, FrameTime, LayerDetail, LayerInfo,
    LayerKind, Rect, Runner, RunnerError, StreamGroup, StreamNode,
};
use bae_aex_host::layers::CompList;
use bae_aex_host::params::ParamValue;
use bae_model::{EffectDef, EffectParamDef, ParamKind, Value};
use bae_plugin::{AppEffectRegistries, Notices};
use install::{RUNNER, install};

/// A start of BAE with the plug-ins in `folder`: what it registered.
fn start(folder: &Path) -> (AppEffectRegistries, Registered) {
    let registries = AppEffectRegistries {
        definitions: Arc::new(bae_app::Registry::default()),
        effects: Arc::new(bae_app::Registry::default()),
    };
    let done = register_installed(
        &registries,
        &Notices::default(),
        Path::new(RUNNER),
        &CacheFile::new(folder.join("cache.json")),
        &[folder.join("Plug-ins")],
        bae_app::PendingRegistrations::start().1,
        false,
    );
    (registries, done)
}

/// A frame of 16 x 4 pixels in `runner`: what comes out.
fn draw(runner: &mut Runner, input: &[u8]) -> Result<Vec<u8>, RunnerError> {
    let values = [ParamValue::None, ParamValue::None];
    draw_in(runner, input, &values, &[], &FrameContext::default())
}

fn window_plugin(folder: &Path) -> PathBuf {
    install::install_as(folder, "window_answers", "Windows", "BAE Window Answers");
    folder.join(if cfg!(windows) {
        "Windows.aex"
    } else {
        "Windows.plugin"
    })
}

#[test]
fn unsupported_renderers_and_floaters_do_not_block_progress_or_rendering() {
    let folder = tempfile::tempdir().unwrap();
    let plugin = window_plugin(folder.path());
    let output = std::process::Command::new(install::RUNNER)
        .arg("try")
        .arg(plugin)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    let frames = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{frames}\n{log}");
    assert!(frames.contains("rendered "), "{frames}\n{log}");
    eprintln!("{log}");
    for name in [
        "AEGP_RegisterArtisan",
        "AEGP_RegisterInteractiveArtisan",
        "AEGP_ShowHideAllFloaters",
    ] {
        let error = format!("answer {name} 515");
        assert_eq!(log.matches(&error).count(), 2, "{name}\n{log}");
        let warning = format!("error 515: {name}");
        assert_eq!(log.matches(&warning).count(), 1, "{name}\n{log}");
        if name.starts_with("AEGP_Register") {
            let invalid = format!("answer {name} 3");
            assert_eq!(log.matches(&invalid).count(), 1, "{name}\n{log}");
        }
    }
    for name in [
        "PF_SaveBackgroundState",
        "PF_ForceForeground",
        "PF_RestoreBackgroundState",
        "PF_CreateNewAppProgressDialog",
        "PF_AppProgressDialogUpdate",
        "PF_DisposeAppProgressDialog",
    ] {
        let reply = format!("answer {name} 0");
        assert_eq!(log.matches(&reply).count(), 2, "{name}\n{log}");
        if !name.contains("ProgressDialog") {
            let warning = format!("{name}: no visible host");
            assert_eq!(log.matches(&warning).count(), 1, "{name}\n{log}");
        }
    }
    assert_eq!(log.matches("empty handle false").count(), 2, "{log}");
}

#[test]
fn cancelling_an_analysis_leaves_no_window_and_the_next_frame_works() {
    use bae_aex_host::windows;
    use std::time::{Duration, Instant};
    let folder = tempfile::tempdir().unwrap();
    let plugin = window_plugin(folder.path());
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    let pid = runner.pid();
    let input: Vec<u8> = (0..=255).collect();
    let draw = |runner: &mut Runner| draw_in(runner, &input, &[], &[], &FrameContext::default());
    // Updates at the same percentage keep a long-running analysis alive.
    runner.set_patience(bae_aex_host::ipc::Patience {
        min: Duration::from_millis(50),
        every: Duration::from_millis(50),
        limit: Duration::from_secs(1),
        ..bae_aex_host::ipc::Patience::FRAME
    });
    let click = std::thread::spawn(|| {
        let start = Instant::now();
        loop {
            if let Some(task) = windows::work()
                && task.title == "Analysis"
                && task.percent == Some(50)
            {
                std::thread::sleep(Duration::from_millis(1250));
                windows::cancel(task.id);
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    assert_eq!(draw(&mut runner).unwrap(), input);
    click.join().unwrap();
    assert!(windows::work().is_none());
    assert_eq!(draw(&mut runner).unwrap(), input);
    assert_eq!(runner.pid(), pid);
}

/// [`draw`] with `values`, in a comp of `layers`.
fn draw_in(
    runner: &mut Runner,
    input: &[u8],
    values: &[ParamValue],
    layers: &[CompLayer],
    context: &FrameContext,
) -> Result<Vec<u8>, RunnerError> {
    let layers = CompList::new(layers.to_vec(), 0.0);
    draw_list(runner, input, values, &layers, context)
}

/// [`draw_in`] with a list of layers that others may have, too.
fn draw_list(
    runner: &mut Runner,
    input: &[u8],
    values: &[ParamValue],
    layers: &CompList,
    context: &FrameContext,
) -> Result<Vec<u8>, RunnerError> {
    let (width, height) = (16, 4);
    let frame = sample_frame(width, height);
    let at = FrameTime {
        time: 0,
        step: 1,
        scale: 30,
    };
    let drawn = runner.render(1, at, values, frame, input, &[], layers, context)?;
    Ok(drawn.to_vec())
}

fn sample_frame(width: u32, height: u32) -> Frame {
    Frame {
        width,
        height,
        origin: [0, 0],
        depth: Depth::Eight,
        scale: 1.0,
        output: Rect::sized(width, height),
        asked: None,
        layer: LayerInfo {
            start: 0.0,
            in_point: 0.0,
            out_point: 1.0,
            stretch: 1.0,
            draft: false,
            pixel_aspect: 1.0,
            duration: 1.0,
            adjustment: false,
            three_d: false,
            solid: true,
            bounds: [0.0, 0.0, 16.0, 4.0],
            comp_background: [0.0; 3],
            to_world: None,
            kind: LayerKind::Av,
            id: 1,
        },
        linear: false,
    }
}

/// A plug-in polling abort can stop a stale preview without losing its process.
/// The next frame reuses the same mapping with a fresh cancellation state.
#[test]
fn a_cancelled_effect_can_release_its_handle_and_draw_the_next_frame() {
    let folder = tempfile::tempdir().unwrap();
    install::install_as(folder.path(), "polls_abort", "Poll", "BAE Poll");
    let file = if cfg!(windows) {
        "Poll.aex"
    } else {
        "Poll.plugin"
    };
    let plugin = folder.path().join(file);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    let pid = runner.pid();
    let input: Vec<u8> = (0..=255).collect();
    let draw = |runner: &mut Runner| draw_in(runner, &input, &[], &[], &FrameContext::default());
    runner.set_wanted(Some(Arc::new(|| false)));
    let cancelled = draw(&mut runner);
    assert_eq!(
        cancelled.unwrap_err().to_string(),
        "the preview has moved on"
    );
    assert!(runner.alive());
    runner.set_wanted(Some(Arc::new(|| true)));
    assert_eq!(draw(&mut runner).unwrap(), input);
    runner.set_wanted(None);
    assert_eq!(draw(&mut runner).unwrap(), input);
    assert_eq!(runner.pid(), pid);
}

/// An effect that needs the suite of a general plug-in starts once that is installed, with
/// it in the same process; it is told of every effect there is. A general plug-in that falls
/// over takes only the process that asked for its suite, once.
#[test]
fn a_plugin_gets_the_suite_another_offers() {
    let folder = std::env::temp_dir().join(format!("bae-aex-suites-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let plugins = folder.join("Plug-ins");
    let asks = install(&plugins.join("Vendor"), "asks_for_suites", false);

    // Nobody offers it: that is said.
    let (_, done) = start(&folder);
    assert_eq!(
        (done.effects, done.problems.len()),
        (0, 1),
        "{:?}",
        done.problems
    );
    assert_eq!(
        NotLoaded::of(&done.problems[0]),
        Some(NotLoaded::Lacks("BAE Doubling Suite 1 v1"))
    );

    // Its maker's general plug-in is installed, too, somewhere else. It is not called as an
    // effect, whoever asks what is in its file.
    let general = install(&plugins.join("General"), "offers_suite", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &general).unwrap();
    let inside = runner.describe(&general).unwrap();
    assert!(matches!(&inside[..], [Err(why)] if why.contains("no effect")));
    let falls = install(&plugins.join("Vendor"), "ends_at_start", true);
    let (registries, done) = start(&folder);
    assert_eq!(
        (done.effects, done.problems.len()),
        (1, 0),
        "{:?}",
        done.problems
    );
    let id = bae_render::effect::registry_id("BAE Asks for Suites");
    let params = &registries.definitions.get(&id).unwrap().params;
    let defaults: Vec<&Value> = params.iter().flat_map(|p| &p.default).collect();
    // (The one effect there is.)
    assert_eq!(defaults, [&Value::Int(41), &Value::Int(1)]);

    // It draws; one of them asked for the suite of the one that falls over, and its process
    // is gone. The other's is not, and the next does without.
    let runner = || {
        let mut runner = Runner::start_for(Path::new(RUNNER), &asks).unwrap();
        runner.load(&asks, 0).unwrap();
        runner
    };
    let input: Vec<u8> = (0..=255).collect();
    let (mut one, mut other) = (runner(), runner());
    match draw(&mut one, &input) {
        Err(RunnerError::Crashed(_)) => {}
        drawn => panic!("{drawn:?}, with {}", falls.display()),
    }
    assert!(!one.alive() && other.alive());
    assert_eq!(draw(&mut other, &input).unwrap(), input);
    assert_eq!(draw(&mut runner(), &input).unwrap(), input);
    drop(other);
    let _ = std::fs::remove_dir_all(&folder);
}

/// What `talks.rs` has, 0 and 1 of the file.
fn asks_and_tells() -> [Definition; 2] {
    ["BAE Asks", "BAE Tells"].map(|name| {
        Definition::of(Arc::new(EffectDef {
            match_name: name.into(),
            name: name.into(),
            category: String::new(),
            plugin: None,
            params: vec![EffectParamDef {
                id: 1,
                name: "S".into(),
                match_name: None,
                kind: ParamKind::Slider {
                    valid_min: 0.0,
                    valid_max: 255.0,
                    slider_min: 0.0,
                    slider_max: 255.0,
                    precision: 0,
                    integer: true,
                    display: String::new(),
                },
                default: Some(Value::Int(0)),
                flags: Default::default(),
            }],
            thread_safe: false,
            gpu: false,
        }))
    })
}

/// An effect finds its place among its layer's effects and calls the others, as Stardust's
/// asks its nodes: in AE all plug-ins are in one process. BAE sends what they are set to once
/// one is called, and the plug-in that is called runs in the caller's process.
#[test]
fn a_plugin_calls_the_other_effects_on_its_layer() {
    let folder = std::env::temp_dir().join(format!("bae-aex-talks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let talks = install(&folder, "talks", false);
    // (The file's effects: 0 asks, 1 tells.)
    let stack = [
        ("BAE Tells", 1, 30),
        ("BAE Asks", 0, 0),
        ("BAE Tells", 1, 12),
    ];
    let definitions = asks_and_tells();
    let group = |name: &str, group, children| StreamNode {
        match_name: name.into(),
        group,
        children,
        ..StreamNode::default()
    };
    let effects = stack.map(|(name, effect, _)| StreamNode {
        definition: Some(definitions[effect].id),
        ..group(name, StreamGroup::Named, Vec::new())
    });
    let parade = group("ADBE Effect Parade", StreamGroup::Indexed, effects.into());
    let tree = Arc::new(group("", StreamGroup::Named, vec![parade]));
    let layer = |tree: Option<&Arc<StreamNode>>| CompLayer {
        id: 1,
        start: 0.0,
        in_point: 0.0,
        out_point: 1.0,
        stretch: 1.0,
        adjustment: false,
        three_d: false,
        kind: LayerKind::Av,
        to_world: None,
        effects: stack.map(|(name, ..)| name.into()).into(),
        streams: Vec::new(),
        facts: None,
        tree: tree.cloned(),
        definitions: tree.map_or(Vec::new(), |_| definitions.to_vec()),
        text_outlines: Vec::new(),
        nested: None,
        keys: None,
    };
    let beside: Vec<_> = std::iter::zip(100.., stack)
        .map(|(instance, (_, effect, value))| BesideEffect {
            plugin: Some((talks.clone(), effect as u32)),
            instance,
            values: vec![ParamValue::Int(value)],
            ..BesideEffect::default()
        })
        .collect();

    let mut runner = Runner::start_for(Path::new(RUNNER), &talks).unwrap();
    runner.load(&talks, 0).unwrap();
    let mut draw = |tree, beside: &[BesideEffect]| {
        let context = FrameContext {
            place: Some(1),
            beside: beside.to_vec(),
            ..FrameContext::default()
        };
        let values = [ParamValue::Int(0)];
        draw_in(&mut runner, &[0; 256], &values, &[layer(tree)], &context)
    };
    let missing = |drawn: Result<Vec<u8>, RunnerError>| match drawn {
        Err(RunnerError::NeedsLayers(what)) => what,
        drawn => panic!("{drawn:?}"),
    };
    assert_eq!(missing(draw(None, &[])), LayerDetail::Trees);
    assert_eq!(missing(draw(Some(&tree), &[])), LayerDetail::Effects);
    // (ARGB.) Red: what both say together; green: its place.
    assert_eq!(draw(Some(&tree), &beside).unwrap()[1..3], [42, 1]);
    // Set to something else, they say that.
    let mut other = beside.clone();
    other[2].values = vec![ParamValue::Int(70)];
    assert_eq!(draw(Some(&tree), &other).unwrap()[1..3], [100, 1]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A frame's list of layers goes to a plug-in's process once, and its number after that. What
/// plug-ins draw is what they draw of lists that are sent with every frame: with two of them in
/// turn, lists of other layers, effects, orders and times, one process ended in between, and
/// one that has not what BAE thinks.
#[test]
fn layers_told_once_are_the_ones_told_whole() {
    let folder = std::env::temp_dir().join(format!("bae-aex-lists-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let plugins = ["one", "two"].map(|name| install(&folder.join(name), "talks", false));
    let definitions = asks_and_tells();
    let group = |name: &str, group, children| StreamNode {
        match_name: name.into(),
        group,
        children,
        ..StreamNode::default()
    };
    // The effects of the layer, 0 the one that asks, the others with what they tell.
    let stacks: [&[i32]; 4] = [&[30, 0, 12], &[0, 5], &[1, 2, 3, 0], &[0]];
    let scene = |stack: &[i32], above: usize| {
        let name = |told: &i32| ["BAE Asks", "BAE Tells"][usize::from(*told != 0)];
        let effects = stack.iter().map(|told| StreamNode {
            definition: Some(definitions[usize::from(*told != 0)].id),
            ..group(name(told), StreamGroup::Named, Vec::new())
        });
        let parade = group(
            "ADBE Effect Parade",
            StreamGroup::Indexed,
            effects.collect(),
        );
        let tree = Arc::new(group("", StreamGroup::Named, vec![parade]));
        let layer = |id: u32, own: bool| CompLayer {
            id,
            start: 0.0,
            in_point: 0.0,
            out_point: 1.0,
            stretch: 1.0,
            adjustment: false,
            three_d: false,
            kind: LayerKind::Av,
            to_world: None,
            effects: match own {
                true => stack.iter().map(|told| name(told).into()).collect(),
                false => Vec::new(),
            },
            streams: Vec::new(),
            facts: None,
            tree: Some(match own {
                true => tree.clone(),
                false => Arc::new(group("", StreamGroup::Named, Vec::new())),
            }),
            definitions: definitions.to_vec(),
            text_outlines: Vec::new(),
            nested: None,
            keys: None,
        };
        // (The effect's layer is number 1, wherever it is.)
        let mut layers = vec![layer(2, false), layer(3, false)];
        layers.insert(above, layer(1, true));
        layers
    };
    let start = |plugin: &Path| {
        let mut runner = Runner::start_for(Path::new(RUNNER), plugin).unwrap();
        runner.load(plugin, 0).unwrap();
        runner
    };
    let mut told = plugins.each_ref().map(|plugin| start(plugin));
    let mut whole = plugins.each_ref().map(|plugin| start(plugin));
    let draw = |runner: &mut Runner, stack: &[i32], list: &CompList| {
        let beside = std::iter::zip(100.., stack).map(|(instance, told)| BesideEffect {
            plugin: Some((plugins[0].clone(), u32::from(*told != 0))),
            instance,
            values: vec![ParamValue::Int(*told)],
            ..BesideEffect::default()
        });
        let context = FrameContext {
            place: stack.iter().position(|told| *told == 0).map(|at| at as u32),
            beside: beside.collect(),
            ..FrameContext::default()
        };
        draw_list(runner, &[0; 256], &[ParamValue::Int(0)], list, &context)
    };
    let mut seen = std::collections::HashSet::new();
    for step in 0..120usize {
        let (stack, above) = (stacks[step * 7 % 4], step / 5 % 3);
        let turn = step % 2;
        let layers = scene(stack, above);
        if step == 41 || step == 90 {
            // It is stopped from outside: that frame fails, and the next process is told of
            // everything.
            end_process(told[turn].pid());
            let list = CompList::new(layers.clone(), 0.0);
            assert!(draw(&mut told[turn], stack, &list).is_err());
            told[turn] = start(&plugins[turn]);
        }
        // Now and then another time: that is another list, too.
        let once = CompList::new(layers.clone(), (step / 30) as f64);
        if step % 37 == 36 {
            // It has not what BAE counts on: it says so, and gets it.
            told[turn] = start(&plugins[turn]);
            told[turn].assume_told(&once);
        }
        let drawn = draw(&mut told[turn], stack, &once).unwrap();
        let always = CompList::new(layers, 1000.0 + step as f64);
        let want = draw(&mut whole[turn], stack, &always).unwrap();
        assert_eq!(drawn, want, "step {step}: {stack:?} below {above}");
        // (ARGB: what they say together, and its place among them.)
        assert_eq!(i32::from(want[1]), stack.iter().sum::<i32>(), "step {step}");
        seen.insert(want[1..3].to_vec());
    }
    assert_eq!(seen.len(), stacks.len());
    let _ = std::fs::remove_dir_all(&folder);
}

fn end_process(pid: u32) {
    let pid = pid.to_string();
    let mut end = match cfg!(windows) {
        true => std::process::Command::new("taskkill"),
        false => std::process::Command::new("kill"),
    };
    match cfg!(windows) {
        true => end.args(["/F", "/PID", &pid]),
        false => end.args(["-9", &pid]),
    };
    assert!(end.output().unwrap().status.success());
}

/// What suites nobody has cost when BAE starts: eight plug-ins at once ask for fifteen each,
/// with the general plug-ins of the After Effects installed here. (`--ignored --nocapture`;
/// `bae-aex-host` built with optimizations.)
#[test]
#[ignore = "a measurement; needs After Effects"]
fn what_suites_nobody_has_cost() {
    use bae_aex_host::general::General;
    use bae_aex_host::scan::{ae_folders, scan};

    let folder = std::env::temp_dir().join(format!("bae-aex-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let asks = install(&folder, "asks_for_suites", false);
    let files = scan(&ae_folders()).general;
    let names: Vec<String> = (1..=15).map(|i| format!("Vendor {i} Suite")).collect();
    let time = |asked: bool, general: &Arc<General>| {
        general.install();
        let asked = if asked {
            names.join("|")
        } else {
            String::new()
        };
        // SAFETY: nothing else reads it now.
        unsafe { std::env::set_var("BAE_ASKS_FOR", asked) };
        let began = std::time::Instant::now();
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    let mut runner = Runner::start_for(Path::new(RUNNER), &asks).unwrap();
                    runner.describe(&asks).unwrap()
                });
            }
        });
        began.elapsed()
    };
    let new = |files: Vec<(PathBuf, Option<Vec<String>>)>| {
        Arc::new(General::new(files, Box::new(|_| Vec::new())))
    };
    let none = new(Vec::new());
    time(false, &none);
    let unread = new(files.iter().map(|f| (f.clone(), None)).collect());
    let first = time(true, &unread);
    let known = unread
        .names()
        .map(|(f, n)| (f.to_owned(), Some(n.to_vec())));
    let known = new(known.collect());
    let count: usize = known.names().map(|(_, n)| n.len()).sum();
    for _ in 0..3 {
        let nothing = time(false, &none);
        let again = new(files.iter().map(|f| (f.clone(), None)).collect());
        println!(
            "without {nothing:.0?}, read {:.0?}, known {:.0?}",
            time(true, &again),
            time(true, &known)
        );
    }
    println!(
        "{} general plug-ins, {count} names; the first time {first:.0?}",
        files.len()
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// PF_GetLayerChannelCount, PF_GetLayerChannelIndexedRefAndDesc and
/// PF_GetLayerChannelTypedRefAndDesc followed by PF_CheckoutLayerChannel and
/// PF_CheckinLayerChannel. Verify both PF_ChannelDesc and all PF_ChannelChunk fields.
#[test]
fn examiner_reads_exr_channels_like_ae_26_2_1() {
    use bae_aex_host::ipc::{Footage, LayerFacts, SourceItem};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let generate =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/aex-examiner/auxiliary.py");
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert!(
        std::process::Command::new(python)
            .arg(generate)
            .arg(dir)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    std::fs::write(dir.join("focused"), []).unwrap();
    let plugin = install(dir, "examiner", false);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    bae_aex::effect::enable_channels(&mut runner);
    runner.load(&plugin, 0).unwrap();
    let mut layer = CompLayer {
        id: 1,
        start: 0.,
        in_point: 0.,
        out_point: 1.,
        stretch: 1.,
        adjustment: false,
        three_d: false,
        kind: LayerKind::Av,
        to_world: None,
        effects: vec!["BAE Examiner".into()],
        streams: vec![],
        tree: None,
        definitions: vec![],
        text_outlines: vec![],
        nested: None,
        keys: None,
        facts: Some(LayerFacts {
            source: Some(SourceItem {
                kind: "footage".into(),
                size: [16, 4],
                footage: Some(Footage {
                    exr: Some(Box::new(bae_aex_host::ipc::ExrFrame {
                        file: dir.join("channels.exr"),
                        frame: None,
                        range: None,
                        alphabetical: false,
                    })),
                    file: dir.join("channels.exr").to_string_lossy().into_owned(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
    };
    let values = [
        ParamValue::Int(81),
        ParamValue::Int(0),
        ParamValue::None,
        ParamValue::None,
    ];
    draw_in(
        &mut runner,
        &[0; 256],
        &values,
        std::slice::from_ref(&layer),
        &FrameContext::default(),
    )
    .unwrap();
    // The second AE trace used a 17 x 5 source at half resolution, three
    // frames into a 24 fps comp. Distinguish frame rounding from truncation.
    let mut odd = layer.clone();
    let item = odd.facts.as_mut().unwrap().source.as_mut().unwrap();
    item.size = [17, 5];
    let footage = item.footage.as_mut().unwrap();
    let file = dir.join("channels-odd.exr");
    footage.file = file.to_string_lossy().into_owned();
    footage.exr.as_mut().unwrap().file = file;
    let mut frame = sample_frame(9, 3);
    frame.scale = 0.5;
    frame.layer.bounds = [0., 0., 17., 5.];
    let at = FrameTime {
        time: 3,
        step: 1,
        scale: 24,
    };
    // PF input rows have world padding, unlike the packed channel plane.
    let odd_input = vec![0; frame.input_len()];
    runner
        .render(
            1,
            at,
            &values,
            frame,
            &odd_input,
            &[],
            &CompList::new(vec![odd], 0.125),
            &FrameContext::default(),
        )
        .unwrap();

    // Blank out values on check-in have no trailing tab in the text fixture.
    // Escape the unset fourcc fields for the one-past-end index.
    let log = std::fs::read_to_string(dir.join("answers.tsv")).unwrap();
    let ae = include_str!("examiner/exr-26.2.1.tsv");
    let got: Vec<_> = log
        .lines()
        .filter(|s| s.starts_with("PF AE Channel Suite\t"))
        .map(|s| s.trim_end().replace('\0', r"\0"))
        .collect();
    assert_eq!(got.len(), ae.lines().count(), "{log}");
    for (row, want) in got.iter().zip(ae.lines()) {
        assert_eq!(row, want);
    }
    // A remapped sequence for which the renderer supplied no resolved frame.
    // Handing out its first member here silently pairs a different depth with RGB.
    std::fs::write(dir.join("answers.tsv"), []).unwrap();
    let facts = layer.facts.as_mut().unwrap();
    facts.time_remap = true;
    let source = facts.source.as_mut().unwrap();
    source.duration = 1.;
    source.footage.as_mut().unwrap().exr = None;
    draw_in(
        &mut runner,
        &[0; 256],
        &values,
        &[layer],
        &FrameContext::default(),
    )
    .unwrap();
    let log = std::fs::read_to_string(dir.join("answers.tsv")).unwrap();
    assert!(
        log.contains("PF_GetLayerChannelCount\tSMART_RENDER 81 0.000\t0\t0"),
        "{log}"
    );
}

#[test]
fn examiner_receives_item_sound_while_rendering() {
    // AEGP_RenderNewItemSoundData: a request in comp time followed by its actual samples.
    use bae_aex_host::ipc::{CompInfo, Pcm, Sound};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    std::fs::write(dir.join("focused"), []).unwrap();
    let plugin = install(dir, "examiner", false);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    let mut context = FrameContext {
        comp: Some(CompInfo {
            id: 42,
            name: "Mix".into(),
            width: 16,
            height: 4,
            frame_rate: [30, 1],
            duration: 1.,
            ..Default::default()
        }),
        ..Default::default()
    };
    let values = [
        ParamValue::Int(82),
        ParamValue::Int(0),
        ParamValue::None,
        ParamValue::None,
    ];
    let mut draw = |ctx: &FrameContext| draw_in(&mut runner, &[0; 256], &values, &[], ctx);
    let first = draw(&context);
    let Err(RunnerError::NeedsSounds(asks)) = first else {
        panic!("no mix requested: {first:?}")
    };
    assert_eq!(asks.len(), 1);
    let ask = asks[0];
    assert_eq!((ask.start, ask.samples(), ask.rate), (0, 480, 48000));
    context.sounds.push(Sound {
        ask,
        samples: 480,
        pcm: Pcm([0.25, -0.125].repeat(480)),
    });
    draw(&context).unwrap();
    let log = std::fs::read_to_string(dir.join("answers.tsv")).unwrap();
    assert!(
        log.contains("AEGP_RenderNewItemSoundData\tSMART_RENDER 82 0.000\t0\t480 0.25"),
        "{log}"
    );
}
