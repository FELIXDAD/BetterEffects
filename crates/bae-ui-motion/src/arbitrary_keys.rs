//! Exchange one selected arbitrary property with the system clipboard.
//! A local paste uses the original keyframes with all their metadata.
use crate::session::{Pending, Session, SharedSession};
use bae_aex::effect::dialog::ArbitraryColumn;
use bae_model::{Bytes, Keyframe, PrimPath, Time, Value};
use bae_motion::{CopiedKey, KeyRef, PasteKeysItem, query};
use bae_ui::{Actions, Invocation, PanelContext};
use parking_lot::Mutex;
use serde_json::{Value as Json, json};
use std::sync::mpsc::{self, Receiver};

pub(crate) const READY: &str = "motion.effect.key_column_ready";

struct Target {
    path: PrimPath,
    attr: String,
    now: Time,
    revision: u64,
}

struct ResultColumn {
    sequence: u64,
    target: Option<Target>,
    value: Option<Json>,
}

// Only the most recent request may publish a result. Discarding a receiver
// never waits for a plug-in or the teardown of its process.
#[derive(Default)]
pub(crate) struct Exchange(Mutex<Option<Receiver<ResultColumn>>>);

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
        target: Option<Target>,
    ) -> bool {
        let Some(actions) = cx.resources.get::<Actions>().cloned() else {
            return false;
        };
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let value = column.convert(data);
            if tx
                .send(ResultColumn {
                    sequence,
                    target,
                    value,
                })
                .is_ok()
            {
                actions.send(Invocation::new(READY));
            }
        };
        if std::thread::Builder::new()
            .name("effect keys".into())
            .spawn(run)
            .is_err()
        {
            return false;
        }
        *self.0.lock() = Some(rx);
        true
    }

    fn take(&self) -> Option<ResultColumn> {
        let mut locked = self.0.lock();
        let result = locked.as_ref()?.try_recv().ok()?;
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
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let data = json!([
        info.frame_rate.as_f64(),
        info.width,
        info.height,
        info.pixel_aspect,
        keys
    ]);
    s.artwork
        .columns
        .start(cx, column, data, seq, None)
        .then_some(())
}

pub(crate) fn candidate(s: &Session) -> bool {
    matches!(&s.selected_props[..], [(_,attr)] if attr.starts_with("param:"))
        && s.artwork.external_copy()
}

pub(crate) fn paste(cx: &PanelContext<'_>, session: &SharedSession) -> bool {
    let s = session.lock();
    if !candidate(&s) || s.active_comp.is_none() {
        return false;
    }
    let (path, attr) = &s.selected_props[0];
    let Some(column) = ArbitraryColumn::of(cx.stage, path, attr) else {
        return false;
    };
    if query::locked_layer_of(cx.stage, path).is_some() {
        return false;
    }
    let Some(sequence) = s.artwork.source.as_deref().and_then(|src| src.glance().0) else {
        return false;
    };
    let Some(text) =
        crate::text_outlines::clipboard_text().filter(|s| s.starts_with("Adobe After Effects "))
    else {
        return false;
    };
    let target = Target {
        path: path.clone(),
        attr: attr.clone(),
        now: s.active_time(),
        revision: cx.stage.revision(),
    };
    s.artwork
        .columns
        .start(cx, column, Json::String(text), sequence, Some(target))
}

pub(crate) fn finish(cx: &mut PanelContext<'_>, session: &SharedSession) {
    let mut s = session.lock();
    let Some(out) = s.artwork.columns.take() else {
        return;
    };
    if s.artwork.source.as_deref().and_then(|src| src.sequence()) != Some(out.sequence) {
        return;
    }
    let Some(target) = out.target else {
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
        return;
    };
    if target.revision != cx.stage.revision()
        || target.now != s.active_time()
        || !matches!(&s.selected_props[..], [(path,attr)] if path==&target.path && attr==&target.attr)
    {
        return;
    }
    let Some(item) = out.value.and_then(|v| item(cx, target, v)) else {
        drop(s);
        crate::why::say(cx, crate::actions::ids::PASTE, crate::why::DOES_NOT_FIT);
        return;
    };
    let landing: Vec<_> = item
        .keys
        .iter()
        .map(|k| {
            KeyRef::new(
                item.path.clone(),
                &item.attr,
                item.time.saturating_add(k.offset),
            )
        })
        .collect();
    cx.invoke_with(
        "key.paste_many",
        json!({"items":[item],"values":false,"reversed":false}),
    );
    s.selected_keys = landing.clone();
    s.expect(Pending::Keys(landing));
}

fn item(cx: &PanelContext<'_>, target: Target, data: Json) -> Option<PasteKeysItem> {
    let Target {
        path, attr, now, ..
    } = target;
    let rows = serde_json::from_value::<Vec<(f64, Bytes)>>(data).ok()?;
    if rows.is_empty() || query::locked_layer_of(cx.stage, &path).is_some() {
        return None;
    }
    let time = query::to_key_time(cx.stage, &path, now);
    let mut keys = Vec::with_capacity(rows.len());
    for (seconds, bytes) in rows {
        if !(0.0..i64::MAX as f64 / Time::FLICKS_PER_SECOND as f64).contains(&seconds) {
            return None;
        }
        let dest = Time(now.0.checked_add(Time::from_seconds(seconds).0)?);
        let offset = Time(
            query::to_key_time(cx.stage, &path, dest)
                .0
                .checked_sub(time.0)?,
        );
        keys.push(CopiedKey {
            offset,
            keyframe: Keyframe::linear(Value::Bytes(bytes)),
        });
    }
    Some(PasteKeysItem {
        path,
        attr,
        time,
        keys,
        expression: None,
    })
}

#[test]
fn replacing_a_conversion_discards_the_earlier_result() {
    let exchange = Exchange::default();
    let (tx, rx) = mpsc::channel();
    *exchange.0.lock() = Some(rx);
    exchange.cancel();
    assert!(
        tx.send(ResultColumn {
            sequence: 1,
            target: None,
            value: None
        })
        .is_err()
    );
    assert!(exchange.take().is_none());
}
