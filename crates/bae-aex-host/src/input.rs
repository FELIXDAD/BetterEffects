//! Source planes for effect frame services. Paths never come from the plug-in.
mod worker;
use crate::ipc::{CompLayer, ExrFrame, FrameContext};
use crate::layers::CompList;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
pub use worker::{TrackFrame, TrackPoint, Worker};

/// The source file's native storage, independent of the requested PF data type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sample {
    /// 16-bit floating point.
    Half,
    /// 32-bit floating point.
    Float,
    /// Unsigned 32-bit integer.
    Uint,
}

impl Sample {
    /// Size of one stored sample in bytes.
    pub fn bytes(self) -> usize {
        if self == Self::Half { 2 } else { 4 }
    }
}

/// Name, native samples and dimensions at the requested resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel(pub String, pub Sample, pub [u32; 2]);

/// The input service shares the runner's evaluated layers only during the call.
/// A service never takes a file name, scale, or source-frame index from the guest.
#[derive(Clone, Default)]
pub struct Sources(Arc<Mutex<Active>>);

#[derive(Default)]
struct Active {
    now: CompList,
    other: Vec<(f64, u32, Arc<ExrFrame>)>,
    scale: f64,
}

fn exr(layer: &CompLayer) -> Option<&Arc<ExrFrame>> {
    layer
        .facts
        .as_ref()?
        .source
        .as_ref()?
        .footage
        .as_ref()?
        .exr
        .as_ref()
}

impl Sources {
    pub(crate) fn enter(&self, comp: &CompList, context: &FrameContext, scale: f64) -> Scope {
        let mut active = self.0.lock().unwrap();
        active.now = comp.clone();
        active.scale = scale;
        for moment in &context.moments {
            for layer in &moment.layers {
                if let Some(source) = exr(layer) {
                    active.other.push((moment.time, layer.id, source.clone()));
                }
            }
        }
        Scope {
            state: self.0.clone(),
        }
    }

    /// The caller drops the lock before opening a file or decompressing samples.
    pub fn get(&self, id: u32, at: Option<f64>) -> Option<(Arc<ExrFrame>, f64)> {
        let active = self.0.lock().ok()?;
        let source = match at {
            Some(t) => {
                &active
                    .other
                    .iter()
                    .find(|(when, layer, _)| *layer == id && (*when - t).abs() <= 1e-6)?
                    .2
            }
            None => exr(active.now.iter().find(|layer| layer.id == id)?)?,
        };
        Some((source.clone(), active.scale))
    }
}

pub(crate) struct Scope {
    state: Arc<Mutex<Active>>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        let mut active = self.state.lock().unwrap();
        active.now = CompList::default();
        active.other.clear();
    }
}

#[test]
fn remapped_sources_expire_with_the_frame_and_do_not_cross_runners() {
    use crate::ipc::{Footage, LayerFacts, Moment, SourceItem, layer_of};
    let layer = |index| {
        let mut layer = layer_of(17);
        layer.facts = Some(LayerFacts {
            source: Some(SourceItem {
                footage: Some(Footage {
                    exr: Some(Arc::new(ExrFrame {
                        file: "project.exr".into(),
                        frame: Some(index),
                        range: None,
                        alphabetical: false,
                    })),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        layer
    };
    let now = CompList::new(vec![layer(3)], 0.);
    let context = FrameContext {
        moments: vec![Moment {
            time: 1.25,
            layers: vec![layer(1)],
            masks: vec![],
        }],
        ..Default::default()
    };
    let sources = Sources::default();
    let service = sources.clone();
    {
        let _scope = sources.enter(&now, &context, 0.5);
        assert_eq!(service.get(17, None).unwrap().0.frame, Some(3));
        let (source, scale) = service.get(17, Some(1.25)).unwrap();
        assert_eq!((source.frame, scale), (Some(1), 0.5));
        assert!(service.get(17, Some(2.)).is_none());
        assert!(service.get(17, Some(f64::NAN)).is_none());
        assert!(service.get(18, Some(1.25)).is_none());
        assert!(Sources::default().get(17, None).is_none());
    }
    assert!(service.get(17, None).is_none());
    assert!(service.get(17, Some(1.25)).is_none());
}
