#[test]
fn cost_of_looking_at_the_decoders_output() {
    // One question on MF samples with the usual cases: unset or set to 0.
    use std::{hint::black_box, time::Instant};
    let platform = Platform::new().unwrap();
    // SAFETY: this test owns a new sample without a device or decoder.
    unsafe {
        let mut sample = None;
        (platform.sample)(&mut sample).ok().unwrap();
        let sample = sample.unwrap();
        for present in [false, true] {
            if present {
                sample
                    .SetUINT32(&MFSampleExtension_FrameCorruption, 0)
                    .unwrap();
            }
            let count = 500000;
            let mut nanos = [0_u128; 2];
            for previous in [true, false, false, true] {
                crate::check_counts::PREVIOUS.store(previous, Ordering::Relaxed);
                let before = Instant::now();
                for _ in 0..count {
                    assert!(!black_box(corrupt(black_box(&sample))));
                }
                nanos[usize::from(!previous)] += before.elapsed().as_nanos();
            }
            println!(
                "MF attribute_present={present} samples={} previous_ns={} current_ns={} delta_ns={}",
                2 * count,
                nanos[0] as f64 / (2 * count) as f64,
                nanos[1] as f64 / (2 * count) as f64,
                (nanos[1] as f64 - nanos[0] as f64) / (2 * count) as f64
            );
        }
    }
}
