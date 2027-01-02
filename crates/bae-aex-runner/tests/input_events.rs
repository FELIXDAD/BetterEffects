//! Drive installed measurement effects without synthesizing system input.
mod install;

use bae_aex_host::ipc::{Dialog, DialogAction, FrameTime, LayerInfo, LayerKind, Runner};
use bae_aex_host::params::ParamValue;
use bae_aex_host::ui::{Interface, Modifiers, UiEvent, UiEventKind};
use std::path::{Path, PathBuf};

fn installed(dir: &Path, example: &str) -> PathBuf {
    install::install_as(dir, example, "Ask", "BAE Input Checks");
    let file = dir.join(if cfg!(windows) {
        "Ask.aex"
    } else {
        "Ask.plugin"
    });
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    file
}

#[test]
fn deprecated_platform_queries_return_the_measured_error_and_no_address() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("probe-platform"), []).unwrap();
    let file = installed(dir.path(), "sampling_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    runner.load(&file, 0).unwrap();
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    for field in ["RES_REFNUM", "SP_PLUG_REF"] {
        let line = format!("PF_PlatData\t{field}\tsetup\t516\tempty");
        assert!(log.lines().any(|entry| entry == line), "{log}");
    }
}

#[test]
fn a_control_publishes_text_color_and_a_single_refresh_for_a_click() {
    let dir = tempfile::tempdir().unwrap();
    let file = installed(dir.path(), "port_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    let mut event = |kind| {
        let dialog = Dialog {
            action: DialogAction::Event(UiEvent {
                screen_origin: None,
                param: 1,
                panel: 1,
                over: None,
                kind,
                frame: [0, 0, 160, 40],
                scale: 1.,
                interface: Interface::DARK,
                point: [80, 20],
                clicks: 2,
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }),
            disabled: false,
            instance: 1,
            owner: 0,
            at: FrameTime {
                time: 0,
                scale: 25600,
                step: 1024,
            },
            layer: LayerInfo {
                start: 0.,
                in_point: 0.,
                out_point: 1.,
                duration: 1.,
                stretch: 1.,
                draft: false,
                pixel_aspect: 1.,
                adjustment: false,
                three_d: false,
                solid: true,
                bounds: [0., 0., 160., 40.],
                comp_background: [0.; 3],
                to_world: None,
                kind: LayerKind::Av,
                id: 1,
            },
            values: vec![ParamValue::None],
            controls: Default::default(),
            comp: vec![],
            context: Default::default(),
        };
        runner
            .dialog(
                file.clone(),
                0,
                dialog,
                |_, _| None,
                &mut |_, _| None,
                &mut |_| (Err("no active project".into()), 0),
            )
            .unwrap()
    };
    let click = event(UiEventKind::Click);
    let ui = click.ui.unwrap();
    assert!(ui.handled && ui.drag && click.refresh);
    let info = ui.info.unwrap();
    assert_eq!(info.color, Some([32, 128, 200, 255]));
    assert_eq!(info.lines, ["BAE", "Input"]);
    let release = event(UiEventKind::Drag { last: true });
    assert!(!release.refresh && !release.ui.unwrap().drag);
    let key = event(UiEventKind::Key(81));
    assert!(!key.ui.unwrap().handled && !key.refresh);
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    for token in [
        "comp=37x19@1 layer=41x23@2 preview=43x29@3",
        "info_draw_text\ttwo rows\tclick\t0",
        "info_draw_color\t32 128 200\tclick\t0",
        "count=2",
        "key=81",
    ] {
        assert!(log.contains(token), "{token} not found in {log}");
    }
}

#[test]
fn empty_arbitrary_default_is_created_for_the_installed_column() {
    use bae_aex_host::input::Worker;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("empty-default"), []).unwrap();
    let file = installed(dir.path(), "arbitrary_answers");
    let mut keys = Worker::start_for(Path::new(install::RUNNER), &file).unwrap();
    let labels = ["BAE Arbitrary Answers #1".into(), "A #2".into()];
    let seven = bae_model::Bytes::from(vec![7]);
    let data = serde_json::json!([25, 320, 180, 1, [[6. / 25., seven], [23. / 25., seven]]]);
    let text = keys.key_column(0, 81, &labels, data).unwrap();
    assert!(
        text.as_str()
            .unwrap()
            .contains("\r\n\t6\t#007\r\n\t23\t#007\r\n")
    );
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    assert!(log.contains("add_param\tempty\tsetup\t0"), "{log}");
    assert!(log.contains("PF_Arbitrary\t81\t0\t0\t"), "{log}");
}
