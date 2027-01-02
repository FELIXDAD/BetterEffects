use super::*;
use bae_aex_host::ipc::{Dialog, DialogAction, DialogResult};
use bae_aex_host::ui::{DrawCmd, HANDLES, Interface, Over, UiEvent, UiEventKind::*, Window};
use bae_model::Value;
fn event() -> UiEvent {
    UiEvent {
        param: HANDLES,
        panel: 117,
        over: Some(Over {
            window: Window::Comp,
            to_comp: [[1., 0., 0.], [0., 1., 0.], [10., 5., 1.]],
            middle: [100., 50.],
            to_frame: [2., 0., 0., 2., 2., 2.],
        }),
        kind: Draw,
        frame: [0, 0, 500, 256],
        scale: 1.,
        interface: Interface::DARK,
        point: [222, 112],
        screen_origin: None,
        clicks: 1,
        modifiers: Default::default(),
    }
}
fn edit(
    r: &mut Runner,
    path: &Path,
    action: DialogAction,
    values: Vec<ParamValue>,
) -> DialogResult {
    let dialog = Dialog {
        action,
        disabled: false,
        instance: 42,
        owner: 0,
        at: FrameTime {
            time: 4,
            step: 1,
            scale: 24,
        },
        layer: fixture().layer,
        values,
        controls: Default::default(),
        comp: vec![],
        context: Default::default(),
    };
    r.dialog(
        path.to_path_buf(),
        0,
        dialog,
        |_, _| None,
        &mut |_, _| None,
        &mut |_| unreachable!(),
    )
    .unwrap()
}
fn plugin(name: &str) -> (Runner, PathBuf) {
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join(format!("{name}.ofx"));
    let exe = test_runner();
    let mut scan = Runner::start_for(exe, &path).unwrap();
    let info = scan.describe(&path).unwrap().remove(0).unwrap();
    if name == "Interact" {
        assert!(!info.caps.custom_ui && info.params[0].custom_ui_size.is_some());
    } else {
        assert!(info.caps.custom_ui);
    }
    (Runner::start_for(exe, &path).unwrap(), path)
}

#[test]
#[ignore = "requires Interact.ofx built from tests/interact.cpp"]
fn curves_survive_a_new_process_and_dialog_waits_for_change_to_end() {
    use DialogAction::*;
    let (mut r, path) = plugin("Interact");
    let values = vec![ParamValue::None; 3];
    let added = edit(&mut r, &path, Added, values.clone());
    assert!(added.values.contains(&(3, Value::Float(0.75))));
    let event = UiEvent {
        param: 1,
        kind: Click,
        frame: [0, 0, 212, 126],
        point: [106, 45],
        over: None,
        ..event()
    };
    let result = edit(&mut r, &path, Event(event), values.clone());
    let ui = result.ui.unwrap();
    assert!(ui.drag && ui.drawing.len() > 6);
    let Value::Bytes(bytes) = &result.values.iter().find(|(i, _)| *i == 1).unwrap().1 else {
        panic!()
    };
    assert_eq!(&bytes[..4], b"OFC1");
    assert!(result.values.contains(&(3, Value::Float(1.))));
    let (mut fresh, _) = plugin("Interact");
    let mut saved = values;
    saved[0] = ParamValue::Arbitrary(bytes.to_vec());
    let restored = edit(&mut fresh, &path, Added, saved.clone());
    assert!(restored.values.contains(&(3, Value::Float(1.))));
    let result = edit(&mut fresh, &path, Button(2), saved);
    assert!(result.values.contains(&(3, Value::Float(42.))));
}

#[test]
#[ignore = "requires the ASWF DrawSuite example"]
fn draw_suite_and_pointer_use_inverse_transforms() {
    check_handles("DrawSuite");
}

#[test]
#[ignore = "requires the ASWF Overlay example and a desktop GL context"]
fn legacy_overlay_uses_a_transparent_surface() {
    check_handles("Overlay");
}

fn check_handles(name: &str) {
    let (mut r, path) = plugin(name);
    let mut send = |kind, point| {
        edit(
            &mut r,
            &path,
            DialogAction::Event(UiEvent {
                kind,
                point,
                ..event()
            }),
            vec![ParamValue::Point([100., 50.])],
        )
    };
    let first = send(Draw, [222, 112]).ui.unwrap();
    if name == "DrawSuite" {
        assert!(
            first
                .drawing
                .iter()
                .any(|d| matches!(d, DrawCmd::Text{text,..} if text=="Click me!"))
        );
        assert!(
            first
                .drawing
                .iter()
                .any(|d| matches!(d, DrawCmd::Stroke{path,..} if path.len()==4))
        );
    } else {
        assert!(
            first
                .drawing
                .iter()
                .any(|d| matches!(d, DrawCmd::Image{rgba8,..}
          if rgba8.as_chunks::<4>().0.iter().any(|p|p[3]!=0) && rgba8.as_chunks::<4>().0.iter().any(|p|p[3]==0)))
        );
    }
    assert!(send(Click, [222, 112]).ui.unwrap().drag);
    let moved = send(Drag { last: false }, [262, 132]);
    assert!(
        moved.values.contains(&(1, Value::Vec2([120., 60.]))),
        "{:?}",
        moved.values
    );
    assert!(send(Draw, [262, 132]).ui.unwrap().drag);
    assert!(!send(Drag { last: true }, [262, 132]).ui.unwrap().drag);
    assert!(send(Hover, [288, 180]).values.is_empty());
    assert!(send(Click, [222, 112]).ui.unwrap().drag);
    assert!(send(Hover, [330, 200]).values.is_empty());
    assert!(!send(Key(35), [262, 132]).ui.unwrap().drag);
}
