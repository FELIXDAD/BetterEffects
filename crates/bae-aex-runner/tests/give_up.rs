//! A plug-in that asks whether to go on with a frame nobody wants any more is told, with one
//! of BAE's own (`examples/takes_memory.rs`).

mod takes_memory;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bae_aex_host::ipc::{
    Depth, Frame, FrameContext, FrameTime, IDENTITY, LayerInfo, LayerKind, Rect, Runner,
    RunnerError,
};
use bae_aex_host::params::ParamValue;
use bae_plugin::Notices;
use takes_memory::{Installed, PLUGIN, RUNNER};

fn frame() -> Frame {
    Frame {
        width: 4,
        height: 2,
        depth: Depth::Eight,
        scale: 1.0,
        origin: [0, 0],
        output: Rect::sized(4, 2),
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
            solid: false,
            bounds: [0.0, 0.0, 4.0, 2.0],
            comp_background: [0.0; 3],
            to_world: Some(IDENTITY),
            kind: LayerKind::Av,
            id: 1,
        },
        linear: false,
    }
}

/// It stops within a moment, and the same process draws the next frame; one that somebody
/// wants takes the time it takes.
#[test]
fn a_frame_for_nobody_ends_when_the_plug_in_asks() {
    let installed = Installed::new(&[], &Notices::default());
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    runner.load(&installed.folder.join(PLUGIN), 0).unwrap();
    let mut draw = |milliseconds: i32, dropped: Option<Duration>| {
        let began = Instant::now();
        runner.set_dropped(dropped.map(|after| {
            let dropped = move || began.elapsed() >= after;
            Arc::new(dropped) as Arc<dyn Fn() -> bool + Send + Sync>
        }));
        let at = FrameTime {
            time: 0,
            step: 1,
            scale: 30,
        };
        let drawn = runner.render(
            1,
            at,
            &[ParamValue::Int(-milliseconds)],
            frame(),
            &vec![7; 2 * Depth::Eight.row_bytes(4)],
            &[],
            &Default::default(),
            &FrameContext::default(),
        );
        let drawn = drawn.map(<[u8]>::to_vec);
        assert!(runner.alive(), "{drawn:?}");
        (drawn, began.elapsed())
    };
    let wanted = Some(Duration::from_secs(1000));
    let (drawn, took) = draw(300, wanted);
    assert_eq!(drawn.unwrap()[..16], [7; 16]);
    assert!(took >= Duration::from_millis(300), "{took:?}");
    for _ in 0..3 {
        let (given_up, took) = draw(30_000, Some(Duration::from_millis(100)));
        assert!(
            matches!(given_up, Err(RunnerError::Abandoned)),
            "{given_up:?}"
        );
        assert!(took < Duration::from_secs(5), "{took:?}");
        // (It knows nothing of the one before.)
        let (drawn, took) = draw(100, wanted);
        assert_eq!(drawn.unwrap()[..16], [7; 16]);
        assert!(took >= Duration::from_millis(100), "{took:?}");
    }
}
