//! Project display settings. None of these change media sampling or layer times.

use bae_model::{PrimPath, Stage};
use bae_ui::widgets::{TimeDisplay, TimeFormat};

#[derive(Clone, Copy, Debug)]
pub(crate) struct TimeStyle {
    pub frames: bool,
    pub zero_media: bool,
    pub base: u16,
    pub feet: bool,
    pub mm16: bool,
    pub count: usize,
}

impl TimeStyle {
    pub fn read(stage: &Stage) -> Self {
        let path = PrimPath::new(bae_motion::project_settings::PROJECT).unwrap();
        let project = stage.prim(&path);
        let value = |key| project.as_ref()?.value(key);
        let name = |key| value(key)?.as_str();
        Self {
            frames: name("time_display") == Some("frames"),
            zero_media: name("ae:footageTimecodeDisplayStartType") == Some("start_0"),
            base: value("ae:timeDisplayBase")
                .and_then(|v| v.as_f64())
                .unwrap_or(30.)
                .clamp(1., 999.) as u16,
            feet: value("ae:framesUseFeetFrames")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            mm16: name("ae:feetFramesFilmType") == Some("mm16"),
            count: match name("ae:framesCountType") {
                Some("start_0") => 1,
                Some("start_1") => 2,
                _ => 0,
            },
        }
    }

    pub fn origin(self, start: i64) -> i64 {
        match self.count {
            1 => 0,
            2 => 1,
            _ => start,
        }
    }

    pub fn frame_format(self, fps: f64, start: Option<i64>) -> TimeFormat {
        // Start at 1 affects positions only. Durations still start at zero.
        let start = start.map_or(0, |s| self.origin(s));
        let display = if self.feet {
            TimeDisplay::FeetFrames {
                per_foot: if self.mm16 { 40 } else { 16 },
                start,
            }
        } else {
            TimeDisplay::Frames { start }
        };
        TimeFormat {
            fps,
            display,
            drop_frame: false,
        }
    }

    pub fn format(self, fps: f64, frame: i64, start: Option<i64>, drop: bool) -> String {
        if self.frames {
            self.frame_format(fps, start).format(frame)
        } else {
            TimeFormat::timecode_drop(fps, drop).format(frame.saturating_add(start.unwrap_or(0)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_time_style_distinguishes_positions_from_durations() {
        let mut style = TimeStyle::read(&Stage::new());
        style.frames = true;
        let pos = |s: TimeStyle| s.format(25., 25, Some(90000), false);
        assert_eq!(pos(style), "90025");
        style.feet = true;
        assert_eq!(pos(style), "5626+09");
        style.mm16 = true;
        assert_eq!(pos(style), "2250+25");
        style.count = 2;
        style.feet = false;
        assert_eq!(pos(style), "00026");
        assert_eq!(style.format(25., 25, None, false), "00025");
        assert_eq!(
            style.frame_format(25., Some(90000)).parse("00026"),
            Some(25)
        );
    }
}
