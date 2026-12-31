//! Borrow the measured AE 26.2.1 rows. Unknown private settings and even
//! padding stay in the original block for the lossless .aep writer.
use super::{Fields, ROW, Raw, in_body};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueState {
    NeedsOutput,
    Unqueued,
    Queued,
    Done,
    Other(u32),
}

#[derive(Debug)]
pub struct QueueEntry<'a> {
    pub comp_id: u32,
    pub checked: bool,
    pub state: QueueState,
    /// Render Settings record, as in the v70 template list.
    pub settings: &'a [u8],
    pub outputs: Vec<QueueModule<'a>>,
}

#[derive(Debug)]
pub struct QueueModule<'a> {
    /// Output Module record, as in the v28 template list.
    pub settings: &'a [u8],
    pub info: &'a [u8],
    pub options: &'a [u8],
    pub name: &'a str,
    pub folder: Option<String>,
    /// AE stores the filename separately from the directory, and may
    /// retain a literal `[fileExtension]` until the movie is written.
    pub filename: &'a str,
}

fn records<const N: usize>(list: &[u8]) -> Option<&[[u8; N]]> {
    let mut fields = Raw(list.strip_prefix(b"list")?);
    let header = fields.next().filter(|h| h.tag == b"lhd3")?;
    let count = Fields(header.data).u32(8)? as usize;
    if count == 0 && fields.0.is_empty() {
        return Some(&[]);
    }
    let bytes = fields.next().filter(|c| c.tag == b"ldat")?.data;
    if Fields(header.data).u32(16)? as usize != N || !fields.0.is_empty() {
        return None;
    }
    let (rows, rest) = bytes.as_chunks::<N>();
    (rows.len() == count && rest.is_empty()).then_some(rows)
}

#[derive(serde::Deserialize)]
struct Folder {
    target_is_folder: bool,
    fullpath: String,
}

fn folder(bytes: &[u8]) -> Option<String> {
    let mut aliases = Raw(bytes.strip_prefix(b"Als2")?);
    let data = aliases.find(|chunk| chunk.tag == b"alas")?.data;
    let alias = serde_json::from_slice::<Folder>(data).ok()?;
    (alias.target_is_folder && !alias.fullpath.is_empty()).then_some(alias.fullpath)
}

fn modules<'a>(list: &'a [u8], group: &'a [u8]) -> Option<Vec<QueueModule<'a>>> {
    let rows = records::<128>(list)?;
    let mut parts = Raw(group.strip_prefix(b"LOm ")?);
    let mut out = Vec::with_capacity(rows.len());
    for settings in rows {
        let info = parts.next().filter(|c| c.tag == b"Roou")?.data;
        let mut options = &[][..];
        let mut directory = None;
        let mut texts = [""; 2];
        let mut count = 0;
        // The last two strings follow the options, with or without a
        // directory alias. Never search inside the plug-in's payload.
        while !parts.0.is_empty() && !parts.0.starts_with(b"Roou") {
            let part = parts.next()?;
            match part.tag {
                b"Ropt" => options = part.data,
                b"LIST" if part.data.starts_with(b"Als2") => directory = folder(part.data),
                b"Utf8" => {
                    texts[0] = texts[1];
                    texts[1] = std::str::from_utf8(part.data).ok()?;
                    count += 1;
                }
                _ => {}
            }
        }
        if count < 2 {
            return None;
        }
        out.push(QueueModule {
            settings,
            info,
            options,
            name: texts[0],
            folder: directory,
            filename: texts[1],
        });
    }
    parts.0.is_empty().then_some(out)
}

/// Read one complete LIST LRdr. An unrecognized layout must never be
/// treated as an empty queue, or paired with the next comp's outputs.
pub fn read_render_queue(raw: &[u8]) -> Option<Vec<QueueEntry<'_>>> {
    if in_body(raw)?.len() != raw.len() {
        return None;
    }
    let list = |kind: &[u8; 4]| {
        Raw(&raw[12..])
            .find(|c| c.tag == b"LIST" && c.data.starts_with(kind))
            .map(|c| c.data)
    };
    let rows = records::<ROW>(list(b"list")?)?;
    let mut pairs = Raw(list(b"LItm").map_or(&[][..], |bytes| &bytes[4..]));
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let options = pairs.next().filter(|c| c.tag == b"LIST")?;
        let outputs = pairs.next().filter(|c| c.tag == b"LIST")?;
        let fields = Fields(row);
        let state = match fields.u32(12)? {
            0 => QueueState::NeedsOutput,
            1 => QueueState::Unqueued,
            2 => QueueState::Queued,
            6 => QueueState::Done,
            other => QueueState::Other(other),
        };
        out.push(QueueEntry {
            comp_id: fields.u32(8)?,
            checked: fields.u32(4)? == 1,
            state,
            settings: &row[20..2202],
            outputs: modules(options.data, outputs.data)?,
        });
    }
    pairs.0.is_empty().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = tag.to_vec();
        bytes.extend((data.len() as u32).to_be_bytes());
        bytes.extend(data);
        if !data.len().is_multiple_of(2) {
            bytes.push(0x9b);
        }
        bytes
    }

    fn list(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = name.to_vec();
        bytes.extend(data);
        leaf(b"LIST", &bytes)
    }

    fn records<const N: usize>(rows: &[[u8; N]]) -> Vec<u8> {
        let mut h = [0; 52];
        h[8..12].copy_from_slice(&(rows.len() as u32).to_be_bytes());
        h[16..20].copy_from_slice(&(N as u32).to_be_bytes());
        let mut data = leaf(b"lhd3", &h);
        if !rows.is_empty() {
            data.extend(leaf(b"ldat", rows.as_flattened()));
        }
        list(b"list", &data)
    }

    fn module(name: &str, file: &str) -> Vec<u8> {
        let mut info = [0; 154];
        info[26..30].copy_from_slice(b"MooV");
        let mut bytes = leaf(b"Roou", &info);
        bytes.extend(leaf(b"Ropt", b"MooV\0Roou\0Utf8\0LIST"));
        bytes.extend(leaf(b"hdrm", &[1]));
        bytes.extend(leaf(b"Utf8", b"{}"));
        if !file.is_empty() {
            bytes.extend(list(
                b"Als2",
                &leaf(
                    b"alas",
                    br#"{"fullpath":"/output","target_is_folder":true}"#,
                ),
            ));
        }
        bytes.extend(leaf(b"Utf8", name.as_bytes()));
        bytes.extend(leaf(b"Utf8", file.as_bytes()));
        bytes
    }

    fn row(comp: u32, checked: bool, state: u32) -> [u8; ROW] {
        let mut row = [0; ROW];
        row[4..8].copy_from_slice(&u32::from(checked).to_be_bytes());
        row[8..12].copy_from_slice(&comp.to_be_bytes());
        row[12..16].copy_from_slice(&state.to_be_bytes());
        row[90..94].copy_from_slice(b"Test");
        row
    }

    #[test]
    fn queue_rows_are_paired_by_position_not_by_comp_or_filename() {
        let mut table = records(&[
            row(25, true, 6),
            row(13, false, 1),
            row(25, true, 2),
            row(1, false, 0),
        ]);
        let mut items = records(&[[0; 128]; 2]);
        let mut multi = module("Film", "a.mov");
        multi.extend(module("Copy", "b.[fileExtension]"));
        items.extend(list(b"LOm ", &multi));
        for file in ["c.mov", "d.mov", ""] {
            items.extend(records(&[[0; 128]]));
            items.extend(list(b"LOm ", &module("Movie", file)));
        }
        table.extend(list(b"LItm", &items));
        let raw = list(b"LRdr", &table);
        let q = read_render_queue(&raw).unwrap();
        assert_eq!(q.len(), 4);
        assert_eq!(
            (q[0].comp_id, q[0].checked, q[0].state),
            (25, true, QueueState::Done)
        );
        assert_eq!(&q[0].settings[70..74], b"Test");
        assert_eq!(q[0].outputs.len(), 2);
        let second = &q[0].outputs[1];
        assert_eq!(second.name, "Copy");
        assert_eq!(second.filename, "b.[fileExtension]");
        assert_eq!(second.folder.as_deref(), Some("/output"));
        assert_eq!(second.options, b"MooV\0Roou\0Utf8\0LIST");
        assert_eq!(
            (q[1].comp_id, q[1].checked, q[1].state),
            (13, false, QueueState::Unqueued)
        );
        assert_eq!((q[2].comp_id, q[2].state), (25, QueueState::Queued));
        assert_eq!(q[3].state, QueueState::NeedsOutput);
        assert_eq!(q[3].outputs[0].folder, None);
        assert!(read_render_queue(&raw[..raw.len() - 1]).is_none());
    }

    #[test]
    fn queue_unknown_or_truncated_records_are_not_an_empty_queue() {
        let empty = list(b"LRdr", &records::<ROW>(&[]));
        assert!(read_render_queue(&empty).unwrap().is_empty());
        assert!(read_render_queue(&list(b"LRdr", &records(&[[0; 72]]))).is_none());
        let mut data = records(&[row(4, true, 33)]);
        let mut outputs = records(&[[0; 128]]);
        outputs.extend(list(b"LOm ", &module("Custom", "test")));
        let mut valid = data.clone();
        valid.extend(list(b"LItm", &outputs));
        assert_eq!(
            read_render_queue(&list(b"LRdr", &valid)).unwrap()[0].state,
            QueueState::Other(33)
        );
        outputs.extend(records(&[[0; 128]]));
        data.extend(list(b"LItm", &outputs));
        assert!(read_render_queue(&list(b"LRdr", &data)).is_none());
    }
}
