//! Preserve the whole top-level LIST LRdr. Its LItm lists include output
//! module options that only the plug-in can interpret. Even padding matters.
use super::{Chunk, Fields, Raw, Value, format_error, update::body, write::value};
use crate::{Error, Interchange};
use std::collections::HashSet;

pub(crate) const ATTR: &str = "ae:renderQueue";

pub(super) fn in_body(bytes: &[u8]) -> Result<Option<&[u8]>, Error> {
    let mut found = None;
    for chunk in Raw(bytes) {
        if chunk.tag == b"LIST" && chunk.data.starts_with(b"LRdr") {
            if found.is_some() || !chunk.whole.len().is_multiple_of(2) {
                return Err(format_error("duplicate or truncated render queue"));
            }
            found = Some(chunk.whole);
        }
    }
    Ok(found)
}

pub(super) fn saved(doc: &Interchange) -> Result<Option<&[u8]>, Error> {
    let Some(queue) = doc.root("project").and_then(|p| value(p, ATTR)) else {
        return Ok(None);
    };
    // A project attribute must never be able to append unrelated root chunks.
    if let Value::Bytes(bytes) = queue
        && in_body(bytes)?.is_some_and(|q| q.len() == bytes.len())
    {
        return Ok(Some(bytes));
    }
    Err(format_error("invalid saved render queue"))
}

/// Last check before replacing a project, after paths, views, etc. have
/// been written. Also protects saves from an older BAE model without ATTR.
pub fn check_render_queue(
    original: Option<&[u8]>,
    model: &Interchange,
    written: &[u8],
) -> Result<(), Error> {
    let expected = match original {
        Some(file) => in_body(body(file)?)?.or(saved(model)?),
        None => saved(model)?,
    };
    if expected.is_some() && in_body(body(written)?)? != expected {
        return Err(format_error("the original render queue was not preserved"));
    }
    Ok(())
}

/// AE 26.2.1: two items, first for comp 25 then for comp 13, have those
/// ids at 8 in their 2246-byte records. Never interpret another layout.
pub(super) fn references(root: &[Chunk<'_>]) -> Result<HashSet<u32>, Error> {
    let mut ids = HashSet::new();
    let Some(list) = root
        .iter()
        .find(|c| c.is_list(b"LRdr"))
        .and_then(|q| q.list_child(b"list"))
    else {
        return Ok(ids);
    };
    let Some(header) = list.child(b"lhd3").map(|h| Fields(h.data)) else {
        return Ok(ids);
    };
    if header.u32(16) == Some(2246) {
        let data = list.child(b"ldat").map_or(&[][..], |c| c.data);
        let rows = data.chunks_exact(2246);
        if !rows.remainder().is_empty() || header.u32(8) != Some(rows.len() as u32) {
            return Err(format_error("truncated render queue records"));
        }
        ids.extend(
            rows.filter_map(|row| Fields(row).u32(8))
                .filter(|&id| id != 0),
        );
    }
    Ok(ids)
}

#[test]
fn check_the_final_bytes_even_without_a_model_copy() {
    let doc = Interchange::new(crate::format::Generator {
        name: "test".into(),
        version: "1".into(),
    });
    let source = b"RIFX\0\0\0\x1aEgg!LIST\0\0\0\x0eLRdrxopt\0\0\0\x01\xff\xa5";
    check_render_queue(Some(source), &doc, source).unwrap();
    let mut damaged = *source;
    *damaged.last_mut().unwrap() = 0;
    assert!(check_render_queue(Some(source), &doc, &damaged).is_err());
}
