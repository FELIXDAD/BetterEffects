//! Shared paint-only motion. Hit testing and the document always use final values.
//! Compute one transition matrix per active response and frame, not per key.
mod controls;
pub(crate) use controls::{Fold, dialog, hover, show_menu, thumb, underline};
pub use controls::{Glide, PaintStart, enabled, finish, install_policy, preview};
use std::cell::Cell;
use std::f32::consts::TAU;

use egui::{Pos2, Vec2, pos2};

/// Spring response periods in seconds, fractional bounce and peer tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub movement: f32,
    pub appear: f32,
    pub disappear: f32,
    pub bounce: f32,
    pub tint: f32,
}

const DEFAULTS: Settings = Settings {
    movement: 0.18,
    appear: 0.12,
    disappear: 0.08,
    bounce: 0.0,
    tint: 0.35,
};

impl Default for Settings {
    fn default() -> Self {
        DEFAULTS
    }
}

thread_local! {
    static SETTINGS: Cell<Settings> = const { Cell::new(DEFAULTS) };
}

/// Apply the resolved skin once on its UI thread. Reset to defaults on unload.
pub fn set_settings(s: Settings) {
    fn bounded(v: f32, low: f32, high: f32, fallback: f32) -> f32 {
        if v.is_finite() {
            v.clamp(low, high)
        } else {
            fallback
        }
    }
    SETTINGS.set(Settings {
        movement: bounded(s.movement, 0.08, 0.35, DEFAULTS.movement),
        appear: bounded(s.appear, 0.08, 0.35, DEFAULTS.appear),
        disappear: bounded(s.disappear, 0.08, 0.35, DEFAULTS.disappear),
        bounce: bounded(s.bounce, 0., 0.25, DEFAULTS.bounce),
        tint: bounded(s.tint, 0., 1., DEFAULTS.tint),
    });
}

#[inline]
pub fn settings() -> Settings {
    SETTINGS.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Appear,
    Disappear,
}

/// A missed frame must never extend an animation.
pub const MAX_INTERVAL: f32 = 0.05;

/// Closed-form evolution of displacement and velocity over one real frame.
/// The default is critically damped. Skins may request slight underdamping.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    xx: f32,
    xv: f32,
    vx: f32,
    vv: f32,
    threshold: f32,
    bounce: bool,
}

impl Step {
    pub fn new(kind: Kind, dt_seconds: f32, pixels_per_point: f32) -> Self {
        let s = settings();
        let response = match kind {
            Kind::Move => s.movement,
            Kind::Appear => s.appear,
            Kind::Disappear => s.disappear,
        };
        let w = TAU / response;
        let damping = 1. - s.bounce;
        let decay = damping * w;
        let t = dt_seconds;
        let (c, v) = if !(0.0..=MAX_INTERVAL).contains(&t) {
            (0., 0.)
        } else {
            let envelope = (-decay * t).exp();
            if damping == 1. {
                (envelope, envelope * t)
            } else {
                let rate = w * (1. - damping * damping).sqrt();
                let (sin, cos) = (rate * t).sin_cos();
                (envelope * cos, envelope * sin / rate)
            }
        };
        Self {
            xx: c + decay * v,
            xv: v,
            vx: -w * w * v,
            vv: c - decay * v,
            threshold: 0.5 / pixels_per_point,
            bounce: s.bounce > 0.,
        }
    }

    /// The caller retains the returned position and updated velocity in points/s.
    /// A target change only changes displacement, never resets velocity.
    #[inline]
    pub fn scalar(&self, old: f32, target: f32, velocity: &mut f32) -> f32 {
        let offset = old - target;
        let next = self.xx * offset + self.xv * *velocity;
        if next.abs() < self.threshold || (!self.bounce && offset * next <= 0.) {
            *velocity = 0.;
            target
        } else {
            *velocity = self.vx * offset + self.vv * *velocity;
            target + next
        }
    }

    pub fn point(&self, old: Pos2, target: Pos2, velocity: &mut Vec2) -> Pos2 {
        pos2(
            self.scalar(old.x, target.x, &mut velocity.x),
            self.scalar(old.y, target.y, &mut velocity.y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_moves_and_refresh_rates_share_the_same_curve() {
        let mut stops = vec![];
        for hz in [60, 120, 240] {
            let step = Step::new(Kind::Move, 1. / hz as f32, 1.);
            let mut x = 0.;
            let mut v = 0.;
            for frame in 1..=hz {
                let prev = x;
                x = step.scalar(x, 100., &mut v);
                assert!(x > prev && x <= 100.);
                if frame == hz / 20 {
                    assert!(x > 45. && (x - 52.07).abs() < 0.1, "{hz} Hz, 50 ms: {x}");
                }
                if x == 100. {
                    assert_eq!(v, 0.);
                    stops.push(frame * 240 / hz);
                    break;
                }
            }
        }
        assert_eq!(stops.len(), 3);
        // Sampling the same physical stop time rounds up to the next display frame.
        assert!(
            stops[0] - stops[2] < 4 && stops[1] - stops[2] < 2,
            "{stops:?}"
        );
    }

    #[test]
    fn reversal_preserves_velocity_and_a_missed_frame_finishes() {
        let mut v = 0.;
        let x = Step::new(Kind::Move, 0.04, 2.).scalar(0., 100., &mut v);
        let speed = v;
        let y = Step::new(Kind::Move, 0., 2.).scalar(x, -100., &mut v);
        assert!((x - y).abs() < 1e-4);
        assert_eq!(v, speed);
        assert!(Step::new(Kind::Move, 0.001, 2.).scalar(y, -100., &mut v) > y);
        assert_eq!(
            Step::new(Kind::Move, 0.051, 2.).scalar(y, -100., &mut v),
            -100.
        );
        assert_eq!(v, 0.);
        assert_eq!(Step::new(Kind::Move, 0., 2.).scalar(0.24, 0., &mut v), 0.);
        assert_eq!(Step::new(Kind::Move, 0., 2.).scalar(0.26, 0., &mut v), 0.26);
    }

    #[test]
    fn skin_values_are_bounded_and_resettable() {
        set_settings(Settings {
            movement: 0.,
            appear: 1.,
            disappear: f32::NAN,
            bounce: 2.,
            tint: -1.,
        });
        let s = settings();
        let step = Step::new(Kind::Appear, 0.025, 1.);
        set_settings(Settings::default());
        assert_eq!(settings(), DEFAULTS);
        assert_eq!(
            s,
            Settings {
                movement: 0.08,
                appear: 0.35,
                disappear: 0.08,
                bounce: 0.25,
                tint: 0.
            }
        );
        let mut x = 0.;
        let mut v = 0.;
        let mut peak = 0_f32;
        for _ in 0..30 {
            x = step.scalar(x, 100., &mut v);
            peak = peak.max(x);
        }
        assert!((100.0..103.0).contains(&peak));
        assert_eq!(x, 100.);
    }
}
