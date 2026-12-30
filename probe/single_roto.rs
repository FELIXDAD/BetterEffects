mod common;

use bae_model::{Time, Value};
use common::{F16, Pixels};

#[test]
fn imported_brush_1080p() {
    let gpu = common::context().expect("GPU required");
    let rect = bae_render::IRect::new(0, 0, 1920, 1080);
    let picture = Pixels::new(rect, |x, y| {
        let subject = (x - 720).pow(2) + (y - 540).pow(2) < 360 * 360;
        let other = (1440..1760).contains(&x) && (400..670).contains(&y);
        if subject || other {
            [0.93, 0.45, 0.12, 1.]
        } else {
            [0.08, 0.22, 0.60, 1.]
        }
    });
    let mut points = Vec::new();
    for dab in [[650., 760.], [780., 775.]] {
        bae_vision::append_stroke(&mut points, Time::ZERO, 27., &[dab]);
    }
    let params = vec![
        (bae_vision::STROKES, Value::FloatList(points)),
        (bae_vision::ae::IMPORTED, Value::Bool(true)),
        (1, Value::Int(1)),
        (13, Value::Bool(true)),
        (15, Value::Float(5.)),
        (16, Value::Float(40.)),
    ];
    let fx = common::builtin(bae_vision::ROTO);
    let now = std::time::Instant::now();
    let mask = common::run(&gpu, F16, fx, params, &picture, rect, 1.);
    let elapsed = now.elapsed().as_secs_f64() * 1000.;
    let alpha = [mask.get(720, 260)[3], mask.get(1580, 512)[3], mask.get(64, 340)[3]];
    eprintln!(
        "adapter={} one_frame_with_upload_readback_ms={elapsed:.3} alpha={alpha:?}",
        gpu.adapter_info().name
    );
    assert!(alpha[0] > 0.95 && alpha[1] < 0.05 && alpha[2] < 0.05);
    assert_eq!(gpu.uncaptured_error_count(), 0);
    std::thread::sleep(std::time::Duration::from_millis(900));
}
