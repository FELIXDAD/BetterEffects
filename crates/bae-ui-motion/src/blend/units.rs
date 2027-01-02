//! A scene has one ruler. Moving or scaling an object never changes it.
use bae_model::{PrimPath, Stage, Value};
use bae_motion::query;

pub(super) const DEFAULT_PPM: f64 = 100.;

#[derive(Clone, Copy)]
pub(super) struct Units {
    pub ppm: f64,
    pub centre: [f64; 3],
}

impl Units {
    pub fn of(stage: &Stage, comp: &PrimPath) -> Self {
        let size = query::comp_info(stage, comp)
            .map(|info| [f64::from(info.width), f64::from(info.height)])
            .unwrap_or([1920., 1080.]);
        let root = stage.prim(comp);
        let ppm = root
            .as_ref()
            .and_then(|v| v.value("scene:pixels_per_metre")?.as_f64());
        let origin = root.as_ref().and_then(|v| v.value("scene:origin"));
        let origin = match origin {
            Some(Value::Vec3(p)) if p.iter().all(|n| n.is_finite()) => Some(*p),
            _ => None,
        };
        // The original studio project predates the scene ruler. Its proxy
        // and full model share a ground origin, even without the component.
        let legacy = query::display_name_of(stage, comp) == "911 影棚";
        Self::new(size, ppm, origin, legacy)
    }

    fn new(size: [f64; 2], ppm: Option<f64>, origin: Option<[f64; 3]>, legacy: bool) -> Self {
        Self {
            ppm: ppm
                .filter(|n| n.is_finite() && *n > 0.)
                .unwrap_or(if legacy { 330. } else { DEFAULT_PPM }),
            centre: origin.unwrap_or(if legacy {
                [960., 780., 0.]
            } else {
                [size[0] * 0.5, size[1] * 0.5, 0.]
            }),
        }
    }

    pub fn display(self, attr: &str, v: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = self.centre;
        match attr {
            "transform:position" => [
                (v[0] - x) / self.ppm,
                (v[2] - z) / self.ppm,
                (y - v[1]) / self.ppm,
            ],
            "transform:scale" => [v[0] / 100., v[2] / 100., v[1] / 100.],
            "transform:orientation" => [v[0], v[2], -v[1]],
            _ => v,
        }
    }

    pub fn stored(self, attr: &str, v: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = self.centre;
        match attr {
            "transform:position" => [
                x + v[0] * self.ppm,
                y - v[2] * self.ppm,
                z + v[1] * self.ppm,
            ],
            "transform:scale" => [v[0] * 100., v[2] * 100., v[1] * 100.],
            "transform:orientation" => [v[0], -v[2], v[1]],
            _ => v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_and_new_scene_have_separate_rulers() {
        let ordinary = Units::new([1920., 1080.], None, None, false);
        let studio = Units::new([1920., 1080.], None, None, true);
        let attr = "transform:position";
        assert_eq!(ordinary.stored(attr, [1., 2., 3.]), [1060., 240., 200.]);
        assert_eq!(studio.stored(attr, [1., 2., 3.]), [1290., -210., 660.]);
        let custom = Units::new([900., 810.], Some(64.), Some([60., 34., 20.]), true);
        assert_eq!(custom.stored(attr, [1., 2., 3.]), [124., -158., 148.]);
        for units in [ordinary, studio, custom] {
            for attr in [attr, "transform:orientation", "transform:scale"] {
                let v = [1., 2., 3.];
                assert_eq!(units.display(attr, units.stored(attr, v)), v);
            }
        }
    }
}
