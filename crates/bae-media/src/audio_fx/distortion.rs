use super::Processor;

#[derive(Default)]
pub(super) struct Distortion {
    remaining: u32,
    held: [f32; 2],
    drive: f64,
    wet: f64,
    volume: f64,
    scale: f64,
    step: f64,
    hold: u32,
}
impl Processor for Distortion {
    fn update(&mut self, p: &[f64], _: u32) {
        self.drive = p[1] * p[2] * 0.01;
        self.wet = p[3] * 0.01;
        self.volume = p[4] * 0.033;
        self.scale = p[5].clamp(1., 24.).exp2();
        self.step = self.scale.recip();
        self.hold = p[6].ceil().clamp(1., 48.) as u32;
    }
    fn apply(&mut self, frame: [f32; 2], p: &[f64], _: u32) -> [f32; 2] {
        if self.remaining > 0 {
            self.remaining -= 1;
            return self.held;
        }
        use std::f64::consts::{FRAC_2_PI, PI};
        self.remaining = self.hold - 1;
        if frame == [0.; 2] {
            self.held = frame;
            return frame;
        }
        self.held = frame.map(|sample| {
            let dry = f64::from(sample);
            let x = dry * self.drive;
            let shaped = match p[7] as u32 {
                1 => FRAC_2_PI * x.atan(),
                2 => x,
                3 => x.tanh(),
                4 => x.sin(),
                5 => (1.5 * x).tanh() + 0.2 * (1.5 * PI * x).sin(),
                _ => {
                    x.signum() * (1. - (-2. * x.abs()).exp())
                        + 0.15 * (6. * PI * x).sin()
                        + 0.3 * (4. * PI * x).sin()
                }
            };
            let out = (dry + (shaped.clamp(-1., 1.) - dry) * self.wet) * self.volume;
            // Each bit doubles the number of steps per half-wave. Negative samples
            // also use the lower boundary of their interval.
            ((out * self.scale).floor() * self.step) as f32
        });
        self.held
    }
}

#[test]
fn bitcrusher_holds_the_quantized_stereo_sample() {
    let mut fx = Distortion::default();
    let parameters = [0., 0., 100., 0., 1. / 0.033, 3., 3., 1.];
    fx.update(&parameters, 48000);
    assert_eq!(fx.apply([0.33, -0.6], &parameters, 48000), [0.25, -0.625]);
    for _ in 0..2 {
        assert_eq!(fx.apply([0.9; 2], &parameters, 48000), [0.25, -0.625]);
    }
    assert_eq!(fx.apply([0.9; 2], &parameters, 48000), [0.875; 2]);
}
