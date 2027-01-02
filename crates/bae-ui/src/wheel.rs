//! Wheel and trackpad input shared by panels.
use egui::{MouseWheelUnit, TouchPhase};

/// A precision scroll can continue after lift-off as a separate momentum phase.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum ScrollGesture {
    #[default]
    Idle,
    Touch,
    Released(f64),
    Momentum,
}

impl ScrollGesture {
    /// Advance even while panning so a modifier pressed during momentum
    /// cannot turn a previous scroll into a zoom or a selection change.
    /// Returns false for every event in the momentum phase.
    pub fn advance(&mut self, phase: TouchPhase, now: f64) -> bool {
        use TouchPhase::{Cancel, End, Move, Start};
        match phase {
            Start if matches!(*self, Self::Released(end) if now - end <= 0.080) => {
                *self = Self::Momentum;
            }
            Start => *self = Self::Touch,
            Cancel => {
                *self = Self::Idle;
                return false;
            }
            End if matches!(self, Self::Momentum) => {
                *self = Self::Idle;
                return false;
            }
            End => *self = Self::Released(now),
            Move => {}
        }
        !matches!(self, Self::Momentum)
    }

    /// AppKit accelerates a physical notch, even to less than one line.
    /// winit reports a wheel in lines and precise scrolling in points.
    pub fn notches(
        &mut self,
        unit: MouseWheelUnit,
        delta: f32,
        phase: TouchPhase,
        now: f64,
    ) -> f32 {
        if unit != MouseWheelUnit::Point {
            if cfg!(target_os = "macos") && unit == MouseWheelUnit::Line && delta != 0. {
                return delta.signum();
            }
            return delta;
        }
        if cfg!(target_os = "macos") {
            self.precise(delta, phase, now)
        } else {
            delta / 50.
        }
    }

    fn precise(&mut self, delta: f32, phase: TouchPhase, now: f64) -> f32 {
        if !self.advance(phase, now) {
            return 0.;
        }
        let steps = delta / 50.;
        // Some accelerated mouse drivers send only Move, with no finger phase.
        if phase == TouchPhase::Move && !matches!(self, Self::Touch) {
            steps.clamp(-1., 1.)
        } else {
            steps
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchPhase::{Cancel, End, Move, Start};

    #[test]
    fn precise_zoom_stops_on_lift_and_keeps_fine_motion() {
        let mut scroll = ScrollGesture::default();
        assert_eq!(scroll.precise(600., Move, 0.), 1.);
        assert_eq!(scroll.precise(0.5, Start, 0.1), 0.01);
        assert_eq!(scroll.precise(-0.5, Move, 0.2), -0.01);
        assert_eq!(scroll.precise(600., Move, 0.3), 12.);
        assert_eq!(scroll.precise(0., End, 0.4), 0.);
        assert_eq!(scroll.precise(600., Start, 0.47), 0.);
        assert_eq!(scroll.precise(50., Move, 0.7), 0.);
        assert_eq!(scroll.precise(10., End, 0.8), 0.);
        assert_eq!(scroll.precise(1., Start, 0.81), 0.02);
        assert_eq!(scroll.precise(0., End, 1.), 0.);
        assert_eq!(scroll.precise(-2., Start, 1.09), -0.04);
        assert_eq!(scroll.precise(30., Cancel, 1.1), 0.);
    }
}
