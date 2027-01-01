//! Text exchange for arbitrary effect keyframes. Internal paste keeps the
//! original binary data, interpolation and expression.
use crate::session::{Pending, Session, SharedSession};
use bae_aex::effect::dialog::ArbitraryColumn;
use bae_model::{Keyframe, PrimPath, Stage, Time, Value};
use bae_motion::{CopiedKey, KeyRef, PasteKeysItem, query};
use bae_ui::PanelContext;
use std::fmt::Write as _;

const HEADER: &str = "Adobe After Effects 9.0 Keyframe Data";
const END: &str = "End of Keyframe Data";

struct Column {
    labels: [String; 2],
    rows: Vec<(f64, String)>,
}

fn format(info: &query::CompInfo, columns: &[Column]) -> Option<String> {
    let mut text = format!(
        "{HEADER}\n\n\tUnits Per Second\t{}\n\tSource Width\t{}\n\tSource Height\t{}\n\tSource Pixel Aspect Ratio\t{}\n\tComp Pixel Aspect Ratio\t{}\n\nLayer\n",
        info.frame_rate.as_f64(),
        info.width,
        info.height,
        info.pixel_aspect,
        info.pixel_aspect
    );
    for column in columns {
        let [effect, name] = &column.labels;
        if column.labels.iter().any(|s| s.contains(['\t', '\n', '\r'])) {
            return None;
        }
        writeln!(text, "Effects\t{effect}\t{name}\n\tFrame\t\t").ok()?;
        for (frame, value) in &column.rows {
            let value = value.trim_end_matches(['\r', '\n']);
            if value.is_empty() || value.contains(['\r', '\n']) {
                return None;
            }
            writeln!(text, "\t{frame}\t{value}").ok()?;
        }
        text.push('\n');
    }
    writeln!(text, "{END}").ok()?;
    Some(text.replace('\n', "\r\n"))
}

fn parse(text: &str) -> Option<(f64, Vec<Column>)> {
    let mut lines = text.lines();
    let header = lines.next()?.trim();
    if !header.starts_with("Adobe After Effects ") || !header.ends_with(" Keyframe Data") {
        return None;
    }
    let mut rate = None;
    let mut columns: Vec<Column> = Vec::new();
    for line in lines {
        if line.trim().is_empty() || line.trim() == "Layer" {
            continue;
        }
        if line.trim() == END {
            let fps = rate?;
            return (!columns.is_empty() && columns.iter().all(|c| !c.rows.is_empty()))
                .then_some((fps, columns));
        }
        if let Some(labels) = line.strip_prefix("Effects\t") {
            let (fx, name) = labels.split_once('\t')?;
            columns.push(Column {
                labels: [fx.into(), name.into()],
                rows: vec![],
            });
            continue;
        }
        let (key, value) = line.strip_prefix('\t')?.split_once('\t')?;
        if let Some(column) = columns.last_mut() {
            if key.trim() == "Frame" {
                continue;
            }
            let frame = key.trim().parse::<f64>().ok()?;
            if !frame.is_finite() || value.is_empty() {
                return None;
            }
            column.rows.push((frame, value.to_owned()));
        } else if key.trim() == "Units Per Second" {
            let fps = value.trim().parse::<f64>().ok()?;
            if !fps.is_finite() || fps <= 0. {
                return None;
            }
            rate = Some(fps);
        }
    }
    None
}

pub(crate) fn copy(stage: &Stage, info: &query::CompInfo, keys: &[KeyRef]) {
    if keys.first().is_none_or(|k| !k.attr.starts_with("param:")) {
        return;
    }
    let Some(text) = copied(stage, info, keys) else {
        return;
    };
    let _alone = bae_platform::clipboard::alone();
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(text);
    }
}

fn copied(stage: &Stage, info: &query::CompInfo, keys: &[KeyRef]) -> Option<String> {
    let mut groups = Vec::<(&PrimPath, &str, Vec<Time>)>::new();
    for k in keys {
        if let Some((_, _, times)) = groups
            .iter_mut()
            .find(|(p, a, _)| **p == k.path && *a == k.attr)
        {
            times.push(k.time);
        } else {
            groups.push((&k.path, &k.attr, vec![k.time]));
        }
    }
    let mut columns = Vec::new();
    for (path, attr, mut times) in groups {
        let values = query::attr_spec(stage, path, attr)?;
        times.sort_unstable();
        let data = times
            .iter()
            .map(|t| match &values.keyframes.get(t)?.value {
                Value::Bytes(data) => Some(data.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let column = ArbitraryColumn::of(stage, path, attr)?;
        let text = column.print(data)?;
        if text.len() != times.len() {
            return None;
        }
        let rows = times
            .into_iter()
            .zip(text)
            .map(|(time, value)| {
                let frame =
                    query::to_comp_time(stage, path, time).as_seconds() * info.frame_rate.as_f64();
                (frame, value)
            })
            .collect();
        columns.push(Column {
            labels: column.labels,
            rows,
        });
    }
    format(info, &columns)
}

/// No system clipboard read on menu updates. A local copy always wins until
/// the clipboard's sequence changes.
pub(crate) fn candidate(s: &Session) -> bool {
    s.selected_props
        .first()
        .is_some_and(|(_, a)| a.starts_with("param:"))
        && s.artwork.external_copy()
}

fn items(
    stage: &Stage,
    now: Time,
    selected: &[(PrimPath, String)],
    fps: f64,
    columns: Vec<Column>,
) -> Option<Vec<PasteKeysItem>> {
    if columns.len() != selected.len() {
        return None;
    }
    let first = columns
        .iter()
        .flat_map(|c| c.rows.iter().map(|r| r.0))
        .reduce(f64::min)?;
    let mut items = Vec::new();
    for ((path, attr), column) in selected.iter().zip(columns) {
        let target = ArbitraryColumn::of(stage, path, attr)?;
        if query::locked_layer_of(stage, path).is_some() || target.labels != column.labels {
            return None;
        }
        let time = query::to_key_time(stage, path, now);
        let (offsets, values): (Vec<_>, Vec<_>) = column.rows.into_iter().unzip();
        let data = target.scan(values)?;
        if data.len() != offsets.len() {
            return None;
        }
        let keys = offsets
            .into_iter()
            .zip(data)
            .map(|(frame, data)| {
                let seconds = (frame - first) / fps;
                if !seconds.is_finite()
                    || seconds >= i64::MAX as f64 / Time::FLICKS_PER_SECOND as f64
                {
                    return None;
                }
                let destination = Time(now.0.checked_add(Time::from_seconds(seconds).0)?);
                let offset = Time(
                    query::to_key_time(stage, path, destination)
                        .0
                        .checked_sub(time.0)?,
                );
                Some(CopiedKey {
                    offset,
                    keyframe: Keyframe::linear(Value::Bytes(data)),
                })
            })
            .collect::<Option<_>>()?;
        items.push(PasteKeysItem {
            path: path.clone(),
            attr: attr.clone(),
            time,
            keys,
            expression: None,
        });
    }
    Some(items)
}

pub(crate) fn paste(cx: &mut PanelContext<'_>, session: &SharedSession) -> bool {
    let (selected, now) = {
        let s = session.lock();
        if !candidate(&s) || s.active_comp.is_none() {
            return false;
        }
        (s.selected_props.clone(), s.active_time())
    };
    if ArbitraryColumn::of(cx.stage, &selected[0].0, &selected[0].1).is_none() {
        return false;
    }
    let Some(text) = crate::text_outlines::clipboard_text() else {
        return false;
    };
    if !text.starts_with("Adobe After Effects ") {
        return false;
    }
    let Some(items) =
        parse(&text).and_then(|(fps, columns)| items(cx.stage, now, &selected, fps, columns))
    else {
        crate::why::say(cx, crate::actions::ids::PASTE, crate::why::DOES_NOT_FIT);
        return true;
    };
    let landing: Vec<_> = items
        .iter()
        .flat_map(|item| {
            item.keys.iter().map(move |k| {
                KeyRef::new(
                    item.path.clone(),
                    &item.attr,
                    item.time.saturating_add(k.offset),
                )
            })
        })
        .collect();
    cx.invoke_with(
        "key.paste_many",
        serde_json::json!({"items":items, "values":false, "reversed":false}),
    );
    let mut s = session.lock();
    s.selected_keys = landing.clone();
    s.expect(Pending::Keys(landing));
    true
}

#[test]
fn arbitrary_key_text_keeps_tabs_subframes_and_multiple_columns() {
    let mut info = query::CompInfo {
        path: PrimPath::root(),
        name: String::new(),
        width: 40,
        height: 20,
        pixel_aspect: 1.,
        frame_rate: bae_model::FrameRate::FPS_24,
        duration: Time::ONE_SECOND,
        work_area: bae_model::TimeRange::new(Time::ZERO, Time::ONE_SECOND),
        bg_color: [0.; 4],
        display_start: Time::ZERO,
    };
    let make = |name: &str| Column {
        labels: ["Demo".into(), name.into()],
        rows: vec![(-1.5, "red\tα".into()), (3.25, "blue".into())],
    };
    let text = format(&info, &[make("One"), make("Two")]).unwrap();
    let (rate, columns) = parse(&text).unwrap();
    assert_eq!(rate, 24.);
    assert_eq!(columns.len(), 2);
    assert_eq!(columns[1].labels, ["Demo", "Two"]);
    assert_eq!(columns[0].rows, make("One").rows);
    assert!(parse(&text.replace("24\r\n", "0\r\n")).is_none());
    assert!(parse(&text.replace("-1.5", "NaN")).is_none());
    assert!(parse(&text.replace(END, "")).is_none());

    // AE 26.2.1, case 100: a native copy of keys six and twenty-three.
    info.width = 320;
    info.height = 180;
    info.frame_rate = bae_model::FrameRate::FPS_25;
    let column = Column {
        labels: ["BAE Arbitrary Answers #1".into(), "A #2".into()],
        rows: vec![(6., "#007".into()), (23., "#007".into())],
    };
    assert_eq!(
        format(&info, &[column]).unwrap(),
        "Adobe After Effects 9.0 Keyframe Data\r\n\r\n\tUnits Per Second\t25\r\n\tSource Width\t320\r\n\tSource Height\t180\r\n\tSource Pixel Aspect Ratio\t1\r\n\tComp Pixel Aspect Ratio\t1\r\n\r\nLayer\r\nEffects\tBAE Arbitrary Answers #1\tA #2\r\n\tFrame\t\t\r\n\t6\t#007\r\n\t23\t#007\r\n\r\nEnd of Keyframe Data\r\n"
    );
}
