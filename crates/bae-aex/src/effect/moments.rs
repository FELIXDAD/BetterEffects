//! At which other times plug-ins ask what their comp is: a frame that was drawn without an
//! answer is planned again with it, and the next ones come with it.

use std::collections::HashMap;
use std::sync::Arc;

use bae_aex_host::history::Windows;
use bae_aex_host::ipc::MOST_MOMENTS;
use bae_model::{PrimPath, Time};
use bae_render::effect::{LayerDetail, Moment, ReadMoment};
use bae_render::{Effect, EffectParams, RenderError};

use super::AexEffect;

/// How often a frame is planned again for that: one that asks elsewhere every time stays
/// without.
const MOST_ROUNDS: u32 = 2;

/// What an effect asked about.
#[derive(Debug, Default)]
struct Asked {
    /// How far from the frame's time, in seconds of the comp.
    off: Vec<f64>,
    /// The times it asks about in whichever frame.
    at: Vec<f64>,
    /// What it asked about lately: the frame's time, and which.
    lately: Vec<(f64, f64)>,
}

#[derive(Debug, Default)]
pub(super) struct Moments {
    asked: HashMap<PrimPath, Asked>,
    /// Keep a frame's actual reads separate from the predictions for its neighbours.
    again: HashMap<(PrimPath, i64), Retry>,
    /// One recent window per effect path. Never hold the lock across evaluation.
    history: Windows<PrimPath, Arc<Window>>,
}

#[derive(Debug, PartialEq)]
struct Scope {
    document: u64,
    effect: PrimPath,
    scale: u64,
    detail: LayerDetail,
}

#[derive(Debug)]
struct Sample {
    scene: Moment,
    packed: Arc<bae_aex_host::ipc::Moment>,
}

#[derive(Debug)]
struct Window {
    scope: Scope,
    samples: Vec<Arc<Sample>>,
}

impl Window {
    fn bytes(&self) -> usize {
        self.samples
            .iter()
            .map(|s| {
                s.packed.bytes
                    + std::mem::size_of_val(&s.scene.layers[..])
                    + std::mem::size_of_val(&s.scene.masks[..])
            })
            .sum()
    }

    fn at(&self, time: Time) -> Option<&Arc<Sample>> {
        let i = self
            .samples
            .binary_search_by_key(&time, |s| s.scene.time)
            .ok()?;
        self.samples.get(i)
    }

    fn next(
        scope: Scope,
        previous: Option<&Self>,
        times: Vec<Time>,
        read: &mut ReadMoment<'_>,
        encode: impl Fn(&Moment) -> Arc<bae_aex_host::ipc::Moment>,
    ) -> Result<Self, RenderError> {
        let previous = previous.filter(|old| scope.document != 0 && old.scope == scope);
        let mut samples = Vec::with_capacity(times.len());
        for time in times {
            if let Some(known) = previous.and_then(|w| w.at(time)) {
                samples.push(known.clone());
            } else if let Some(scene) = read(time)? {
                samples.push(Arc::new(Sample {
                    packed: encode(&scene),
                    scene,
                }));
            }
        }
        Ok(Self { scope, samples })
    }
}

impl AexEffect {
    pub(super) fn scenes(
        &self,
        p: &EffectParams<'_>,
        read: &mut ReadMoment<'_>,
    ) -> Result<Vec<Moment>, RenderError> {
        let times = self.scene_times(p);
        if times.is_empty() {
            return Ok(Vec::new());
        }
        // Audio sources can change independently of the stage revision.
        let scope = Scope {
            document: if self.listens() { 0 } else { p.document },
            effect: p.effect.path.clone(),
            scale: p.scale.to_bits(),
            detail: self.layer_detail(),
        };
        if scope.document == 0 {
            return times
                .into_iter()
                .filter_map(|t| read(t).transpose())
                .collect();
        }
        let previous = {
            let mut plans = self.moments.lock();
            plans.history.open(scope.document);
            plans.history.get(&scope.effect).cloned()
        };
        let window = Window::next(scope, previous.as_deref(), times, read, |m| {
            self.moment(p, m).measured()
        })?;
        let scenes = window.samples.iter().map(|s| s.scene.clone()).collect();
        let bytes = window.bytes();
        let mut plans = self.moments.lock();
        plans.history.open(window.scope.document);
        plans
            .history
            .put(p.effect.path.clone(), Arc::new(window), bytes);
        Ok(scenes)
    }

    pub(super) fn packed_moments(
        &self,
        p: &EffectParams<'_>,
    ) -> Vec<Arc<bae_aex_host::ipc::Moment>> {
        if p.moments.is_empty() {
            return Vec::new();
        }
        let window = self.moments.lock().history.get(&p.effect.path).cloned();
        p.moments
            .iter()
            .map(|m| {
                // A different frame may have been planned since this one. Only
                // share the encoding of the exact snapshots this graph retained.
                let sample = window
                    .as_ref()
                    .filter(|w| w.scope.scale == p.scale.to_bits())
                    .and_then(|w| w.at(m.time))
                    .filter(|s| {
                        Arc::ptr_eq(&s.scene.layers, &m.layers)
                            && Arc::ptr_eq(&s.scene.masks, &m.masks)
                    });
                match sample {
                    Some(s) => s.packed.clone(),
                    None => self.moment(p, m).measured(),
                }
            })
            .collect()
    }
}

#[derive(Debug, Default)]
struct Retry {
    rounds: u32,
    times: Vec<f64>,
}

fn frame(effect: &PrimPath, now: f64) -> (PrimPath, i64) {
    (effect.clone(), (now * 1e6).round() as i64)
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn ordered(mut times: Vec<f64>, now: f64) -> Vec<f64> {
    times.retain(|t| t.is_finite() && !same(*t, now));
    times.sort_unstable_by(f64::total_cmp);
    times.dedup_by(|a, b| same(*a, *b));
    times.truncate(MOST_MOMENTS);
    times
}

impl Asked {
    fn note(&mut self, now: f64, times: &[f64]) {
        for &t in times {
            if self.at.iter().any(|a| same(*a, t)) {
                continue;
            }
            let before = self
                .lately
                .iter()
                .find(|(n, a)| !same(*n, now) && same(*a, t));
            if let Some(&(then, _)) = before {
                // Another frame asked about the same time: it is not as far from each.
                self.off.retain(|o| !same(*o, t - then));
                self.at.push(t);
            } else if !self.off.iter().any(|o| same(*o, t - now)) {
                self.off.push(t - now);
            }
            self.lately.push((now, t));
        }
        // What it asked about with other settings goes in time.
        for all in [&mut self.off, &mut self.at] {
            let old = all.len().saturating_sub(MOST_MOMENTS);
            all.drain(..old);
        }
        let old = self.lately.len().saturating_sub(4 * MOST_MOMENTS);
        self.lately.drain(..old);
    }
}

impl Moments {
    /// Also discard the old project when the new frame does not ask for
    /// historical samples at all.
    pub(super) fn document(&mut self, document: u64) {
        self.history.open(document);
    }

    /// The times `effect` is to be told of in its frame at `now`.
    pub(super) fn of(&self, effect: &PrimPath, now: f64) -> Vec<f64> {
        let Some(asked) = self.asked.get(effect) else {
            return Vec::new();
        };
        if !self.again.is_empty()
            && let Some(retry) = self.again.get(&frame(effect, now))
            && !retry.times.is_empty()
        {
            return retry.times.clone();
        }
        let off = asked.off.iter().map(|o| now + o);
        ordered(off.chain(asked.at.iter().copied()).collect(), now)
    }

    /// Whether `effect` asks about others at all.
    pub(super) fn any(&self, effect: &PrimPath) -> bool {
        self.asked.contains_key(effect)
    }

    /// `effect` asked about `times` in its frame at `now`, and missed at least one.
    pub(super) fn note(&mut self, effect: &PrimPath, now: f64, times: &[f64]) {
        let asked = self.asked.entry(effect.clone()).or_default();
        asked.note(now, times);
    }

    /// [`Self::note`]: whether the frame is to be planned again. `None`: it was, and asks
    /// elsewhere each time.
    pub(super) fn again(&mut self, effect: &PrimPath, now: f64, times: &[f64]) -> Option<bool> {
        let frame = frame(effect, now);
        if times.is_empty() {
            self.again.remove(&frame);
            return Some(false);
        }
        self.note(effect, now, times);
        // (Only those that never came are left in it.)
        if self.again.len() > 1000 {
            self.again.clear();
        }
        let retry = self.again.entry(frame).or_default();
        if retry.rounds == MOST_ROUNDS {
            retry.times = Vec::new();
            return None;
        }
        retry.rounds += 1;
        retry.times = ordered(times.to_vec(), now);
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_frames_evaluate_one_new_scene_until_an_edit() {
        let scope = |document, detail| Scope {
            document,
            effect: PrimPath::new("/comps/main/layers/a/effects/b").unwrap(),
            scale: 1.0_f64.to_bits(),
            detail,
        };
        let calls = std::cell::Cell::new(0);
        let mut read = |time| {
            calls.set(calls.get() + 1);
            Ok(Some(Moment {
                time,
                layers: Arc::default(),
                masks: Arc::default(),
            }))
        };
        let times = |n| {
            (n..n + 200)
                .map(|i| Time::from_seconds(f64::from(i) / 25.0))
                .collect()
        };
        let encode = |scene: &Moment| {
            bae_aex_host::ipc::Moment {
                time: scene.time.as_seconds(),
                bytes: 0,
                layers: Vec::new(),
                masks: Vec::new(),
            }
            .measured()
        };
        let mut windows: Windows<PrimPath, Window> = Windows::default();
        for i in 0..60 {
            for id in ["a", "b", "c"] {
                let mut key = scope(1, LayerDetail::Keys);
                key.effect = PrimPath::new(&format!("/comps/main/layers/{id}/effects/b")).unwrap();
                windows.open(key.document);
                let path = key.effect.clone();
                let before = calls.get();
                let window =
                    Window::next(key, windows.get(&path), times(i), &mut read, encode).unwrap();
                let bytes = window.bytes();
                windows.put(path, window, bytes);
                assert_eq!(calls.get() - before, if i == 0 { 200 } else { 1 });
            }
        }
        assert_eq!(calls.get(), 3 * 259);
        for key in [
            scope(2, LayerDetail::Keys),
            scope(2, LayerDetail::Trees),
            scope(0, LayerDetail::Trees),
            scope(0, LayerDetail::Trees),
        ] {
            windows.open(key.document);
            let path = key.effect.clone();
            let before = calls.get();
            let window =
                Window::next(key, windows.get(&path), times(59), &mut read, encode).unwrap();
            let bytes = window.bytes();
            windows.put(path, window, bytes);
            assert_eq!(calls.get() - before, 200);
        }
    }

    #[test]
    fn one_frame_can_ask_for_two_hundred_past_light_positions() {
        let effect = PrimPath::new("/comps/main/layers/a/effects/b").unwrap();
        let mut moments = Moments::default();
        let expected: Vec<f64> = (0..200).map(|i| f64::from(i) / 25.0).collect();
        let past: Vec<f64> = expected.iter().rev().copied().collect();
        assert_eq!(moments.again(&effect, 8.0, &past), Some(true));
        let next = moments.of(&effect, 8.0);
        assert_eq!(next.len(), expected.len());
        assert!(next.into_iter().zip(expected).all(|(a, b)| same(a, b)));
        assert_eq!(moments.again(&effect, 8.0, &[]), Some(false));
    }

    #[test]
    fn a_seek_cannot_crowd_out_the_times_the_lights_just_asked_for() {
        let effect = PrimPath::new("/comps/main/layers/a/effects/b").unwrap();
        let mut moments = Moments::default();
        let old: Vec<f64> = (0..200).map(|i| f64::from(i) / 25.0).collect();
        moments.note(&effect, 8.0, &old);
        moments.note(&effect, 8.04, &old);
        let past: Vec<f64> = (300..500).map(|i| f64::from(i) / 25.0).collect();
        assert_eq!(moments.again(&effect, 20.0, &past), Some(true));
        let next = moments.of(&effect, 20.0);
        assert!(next.len() <= MOST_MOMENTS);
        for t in past {
            assert!(
                next.iter().any(|a| same(*a, t)),
                "missing requested time {t}"
            );
        }
    }

    #[test]
    fn frames_come_with_what_the_ones_before_asked_about() {
        let effect = PrimPath::new("/comps/main/layers/a/effects/b").unwrap();
        let mut all = Moments::default();
        assert_eq!(all.of(&effect, 2.0), [0.0; 0]);
        // A frame before and after each, and where the comp starts.
        assert_eq!(all.again(&effect, 2.0, &[1.5, 2.5, 0.0]), Some(true));
        assert_eq!(all.of(&effect, 2.0), [0.0, 1.5, 2.5]);
        assert_eq!(all.again(&effect, 2.0, &[]), Some(false));
        assert_eq!(all.of(&effect, 3.0), [1.0, 2.5, 3.5]);
        assert_eq!(all.again(&effect, 3.0, &[0.0]), Some(true));
        assert_eq!(all.of(&effect, 4.0), [0.0, 3.5, 4.5]);
        // Elsewhere in every try.
        assert_eq!(all.again(&effect, 5.0, &[1.1]), Some(true));
        assert_eq!(all.again(&effect, 5.0, &[1.2]), Some(true));
        assert_eq!(all.again(&effect, 5.0, &[1.3]), None);
        // Never more than are told.
        let many: Vec<f64> = (0..500).map(|i| 10.0 + f64::from(i) / 7.0).collect();
        all.again(&effect, 9.0, &many);
        assert_eq!(all.of(&effect, 9.0).len(), MOST_MOMENTS);
    }
}
