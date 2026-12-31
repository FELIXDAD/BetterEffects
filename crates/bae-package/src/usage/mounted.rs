//! Original files needed on this machine, resolved off the UI thread.
use super::*;
use crate::{AssetLocation, AssetLocator, sequence};
use bae_model::asset::mounted::{Original, key};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// An exclusive end, in composition time.
pub type RenderSpan = (PrimPath, Time, Time);

#[derive(Default)]
pub struct FootagePlan {
    /// Each physical file appears once, including image sequence members.
    pub files: HashMap<PathBuf, Original>,
    /// A sequence is opened through its reference frame.
    pub references: HashMap<PrimPath, PathBuf>,
    pub missing: HashSet<PrimPath>,
    pub peak_bytes_per_second: u64,
}

impl FootagePlan {
    /// None for editing the project, a batch of intervals for rendering.
    pub fn scan(stage: &Stage, locator: &AssetLocator, batch: Option<&[RenderSpan]>) -> Self {
        let mut eval = Evaluator::new();
        let comps = compositions(stage, &mut eval);
        let mut scan = Scan {
            stage,
            locator,
            comps: &comps,
            eval: &mut eval,
            plan: Self::default(),
            rates: HashMap::new(),
            visiting: HashSet::new(),
            peaks: HashMap::new(),
        };
        let mut peak = 0;
        if let Some(batch) = batch {
            for (path, start, end) in batch {
                peak = peak.max(scan.walk(path, (*start, *end)));
            }
        } else {
            for (path, comp) in &comps {
                peak = peak.max(scan.walk(path, (Time::ZERO, comp.duration)));
            }
        }
        scan.plan.peak_bytes_per_second = peak;
        scan.plan
    }

    pub fn bytes(&self) -> u64 {
        self.files
            .values()
            .fold(0u64, |sum, f| sum.saturating_add(f.bytes))
    }

    /// Keep a sequence in its own directory, using only trusted path components.
    pub fn directory(root: &Path, file: &Path) -> PathBuf {
        root.join(key(file
            .parent()
            .unwrap_or(file)
            .as_os_str()
            .as_encoded_bytes()))
    }

    pub fn pending(&self, root: &Path) -> (usize, u64) {
        self.files
            .values()
            .filter(|f| !f.ready(&Self::directory(root, &f.source)))
            .fold((self.missing.len(), 0u64), |(n, bytes), f| {
                (n + 1, bytes.saturating_add(f.bytes))
            })
    }

    /// All original files must be present before any are used for output.
    pub fn available(&self, root: &Path) -> Option<HashMap<PrimPath, PathBuf>> {
        if self.pending(root).0 != 0 {
            return None;
        }
        self.references
            .iter()
            .map(|(item, reference)| {
                Some((
                    item.clone(),
                    self.files
                        .get(reference)?
                        .destination(&Self::directory(root, reference)),
                ))
            })
            .collect()
    }
}

struct Scan<'a> {
    stage: &'a Stage,
    locator: &'a AssetLocator,
    comps: &'a HashMap<PrimPath, Comp>,
    eval: &'a mut Evaluator,
    plan: FootagePlan,
    rates: HashMap<PrimPath, u64>,
    visiting: HashSet<PrimPath>,
    peaks: HashMap<RenderSpan, u64>,
}

impl Scan<'_> {
    /// Sweep layer endpoints instead of adding unrelated shots or comps.
    fn walk(&mut self, path: &PrimPath, window: (Time, Time)) -> u64 {
        let Some(comp) = self.comps.get(path) else {
            return self.rate(path);
        };
        let key = (path.clone(), window.0, window.1);
        if let Some(rate) = self.peaks.get(&key) {
            return *rate;
        }
        if self.visiting.len() >= 64 {
            self.plan.missing.insert(path.clone());
            return 0;
        }
        if !self.visiting.insert(path.clone()) {
            return 0;
        }
        let mut edges = Vec::new();
        for layer in &comp.layers {
            let Some(view) = self.stage.prim(layer) else {
                continue;
            };
            let timing = layer_timing(&view, comp.duration);
            let start = timing.in_point.min(timing.out_point).max(window.0);
            let end = timing.in_point.max(timing.out_point).min(window.1);
            if start >= end {
                continue;
            }
            let sources = source_of(&view).into_iter().chain(
                bae_model::essential::replaced_media(self.stage, layer)
                    .into_iter()
                    .map(|(_, p)| p),
            );
            for source in sources {
                let rate = if let Some(inner) = self.comps.get(&source) {
                    let range = if view.value("time_remap_enabled").and_then(Value::as_bool)
                        == Some(true)
                    {
                        span(self.eval, self.stage, layer, &view, comp, window)
                            .ok()
                            .flatten()
                            .unwrap_or((Time::ZERO, inner.duration))
                    } else {
                        let a = timing.layer_time(start);
                        let b = timing.layer_time(end);
                        (a.min(b), a.max(b))
                    };
                    self.walk(&source, range)
                } else {
                    self.rate(&source)
                };
                let rate = (rate as f64 * 100. / timing.stretch_percent().abs()) as u64;
                edges.push((start, i128::from(rate)));
                edges.push((end, -i128::from(rate)));
            }
        }
        self.visiting.remove(path);
        edges.sort_unstable();
        let mut sum = 0;
        let mut peak = 0;
        for (_, delta) in edges {
            sum += delta;
            peak = peak.max(sum);
        }
        let peak = u64::try_from(peak).unwrap_or(u64::MAX);
        self.peaks.insert(key, peak);
        peak
    }

    fn rate(&mut self, path: &PrimPath) -> u64 {
        if let Some(rate) = self.rates.get(path) {
            return *rate;
        }
        self.rates.insert(path.clone(), 0);
        let Some(view) = self.stage.prim(path) else {
            return 0;
        };
        let asset = AssetEntry::from_prim(&view);
        let Some(file) = asset.file else {
            return 0;
        };
        let reference = match self.locator.locate_recorded(&file) {
            AssetLocation::File { path, .. } => path,
            AssetLocation::Packaged { .. } => return 0,
            AssetLocation::Missing => {
                self.plan.missing.insert(path.clone());
                return 0;
            }
        };
        let frames = if let Some(seq) = asset.sequence {
            sequence::members_on_disk(&reference, seq.pattern.as_deref()).unwrap_or_default()
        } else {
            vec![reference.clone()]
        };
        if !frames.contains(&reference) {
            self.plan.missing.insert(path.clone());
        }
        self.plan.references.insert(path.clone(), reference);
        let mut size = 0u64;
        for frame in frames {
            let Ok(original) = Original::read(&frame) else {
                self.plan.missing.insert(path.clone());
                continue;
            };
            size = size.saturating_add(original.bytes);
            self.plan.files.insert(frame, original);
        }
        let duration = view
            .value("duration")
            .and_then(as_time)
            .map_or(0., Time::as_seconds);
        let rate = if duration > 0. {
            (size as f64 / duration).ceil() as u64
        } else {
            0
        };
        self.rates.insert(path.clone(), rate);
        rate
    }
}
