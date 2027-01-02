//! Exchange one selected arbitrary property with the system clipboard.
//! A local paste uses the original keyframes with all their metadata.
use crate::session::{Session, SharedSession};
use bae_aex::effect::dialog::ArbitraryColumn;
use bae_model::Value;
use bae_motion::query;
use bae_ui::{Actions, Invocation, PanelContext};
use parking_lot::Mutex;
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub(crate) const READY: &str = "motion.effect.key_column_ready";

struct ResultColumn {
    sequence: u64,
    value: Option<Json>,
}

// A conversion returns one result at most. Only the current request
// owns its slot, and cancelling it never waits on the plug-in.
type Slot = Mutex<Option<ResultColumn>>;

#[derive(Default)]
pub(crate) struct Exchange(Mutex<Option<Arc<Slot>>>);

impl Exchange {
    pub(crate) fn cancel(&self) {
        self.0.lock().take();
    }

    fn start(
        &self,
        cx: &PanelContext<'_>,
        column: ArbitraryColumn,
        data: Json,
        sequence: u64,
    ) -> bool {
        let Some(actions) = cx.resources.get::<Actions>().cloned() else {
            return false;
        };
        let result = Arc::new(Slot::default());
        let target = Arc::downgrade(&result);
        *self.0.lock() = Some(result);
        let run = move || {
            let value = column.convert(data);
            if let Some(slot) = target.upgrade() {
                *slot.lock() = Some(ResultColumn { sequence, value });
                actions.send(Invocation::new(READY));
            }
        };
        if std::thread::Builder::new()
            .name("effect keys".into())
            .spawn(run)
            .is_err()
        {
            self.cancel();
            return false;
        }
        true
    }

    fn take(&self) -> Option<ResultColumn> {
        let mut locked = self.0.lock();
        let result = locked.as_ref()?.lock().take()?;
        *locked = None;
        Some(result)
    }
}

/// A copy has already succeeded inside the project. Text is optional.
pub(crate) fn copy(cx: &PanelContext<'_>, s: &Session) -> Option<()> {
    let clip = s.clipboard.as_ref()?;
    let [prop] = clip.props.as_slice() else {
        return None;
    };
    if clip.values || !matches!(prop.keys.first()?.keyframe.value, Value::Bytes(_)) {
        return None;
    }
    let first = s.selected_keys.first()?;
    let column = ArbitraryColumn::of(cx.stage, &first.path, &first.attr)?;
    let source = s.artwork.source.as_deref()?;
    let seq = source.glance().0?;
    let info = query::comp_info(cx.stage, s.active_comp.as_ref()?)?;
    let values = query::attr_spec(cx.stage, &first.path, &first.attr)?;
    let mut keys = Vec::new();
    for k in &s.selected_keys {
        if k.path != first.path || k.attr != first.attr {
            return None;
        }
        let Value::Bytes(data) = &values.keyframes.get(&k.time)?.value else {
            return None;
        };
        keys.push((
            query::to_comp_time(cx.stage, &k.path, k.time).as_seconds(),
            data,
        ));
    }
    keys.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let data = json!([
        info.frame_rate.as_f64(),
        info.width,
        info.height,
        info.pixel_aspect,
        keys
    ]);
    s.artwork.columns.start(cx, column, data, seq).then_some(())
}

/// AE 26.2.1 ignores external plain-text keys for arbitrary data, including
/// the two native text flavors together. Do not replay an older internal copy.
pub(crate) fn external_text(cx: &PanelContext<'_>, session: &SharedSession) -> bool {
    let s = session.lock();
    let [(path, attr)] = s.selected_props.as_slice() else {
        return false;
    };
    if !attr.starts_with("param:")
        || !s.artwork.external_copy()
        || ArbitraryColumn::of(cx.stage, path, attr).is_none()
    {
        return false;
    }
    drop(s);
    crate::text_outlines::clipboard_text()
        .is_some_and(|s| s.starts_with("Adobe After Effects 9.0 Keyframe Data"))
}

pub(crate) fn finish(session: &SharedSession) {
    let s = session.lock();
    let Some(out) = s.artwork.columns.take() else {
        return;
    };
    if s.artwork.source.as_deref().and_then(|src| src.sequence()) != Some(out.sequence) {
        return;
    }
    if let Some(Json::String(text)) = out.value {
        let done = {
            let _guard = bae_platform::clipboard::alone();
            arboard::Clipboard::new()
                .and_then(|mut c| c.set_text(text))
                .is_ok()
        };
        if done {
            s.artwork.copied_here();
        }
    }
}

#[test]
fn replacing_a_conversion_discards_the_earlier_result() {
    let exchange = Exchange::default();
    let old = Arc::new(Slot::default());
    *exchange.0.lock() = Some(old.clone());
    exchange.cancel();
    let next = Arc::new(Slot::default());
    *exchange.0.lock() = Some(next.clone());
    *old.lock() = Some(ResultColumn {
        sequence: 1,
        value: None,
    });
    assert!(exchange.take().is_none());
    *next.lock() = Some(ResultColumn {
        sequence: 2,
        value: None,
    });
    assert_eq!(exchange.take().unwrap().sequence, 2);
    assert!(exchange.take().is_none());
}
