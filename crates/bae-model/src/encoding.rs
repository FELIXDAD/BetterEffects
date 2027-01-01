//! Portable character encodings shared by project files, data footage and scripts.

/// The byte order mark, in File.encoding's names, and its length.
pub fn bom(bytes: &[u8]) -> Option<(&'static str, usize)> {
    match bytes {
        [0xEF, 0xBB, 0xBF, ..] => Some(("UTF-8", 3)),
        [0xFF, 0xFE, ..] => Some(("UCS-2LE", 2)),
        [0xFE, 0xFF, ..] => Some(("UCS-2BE", 2)),
        _ => None,
    }
}

/// Decode UTF-16 after stripping its byte order mark.
pub fn utf16(rest: &[u8], high_first: bool) -> String {
    let unit = if high_first {
        u16::from_be_bytes
    } else {
        u16::from_le_bytes
    };
    let units = rest.as_chunks::<2>().0.iter().map(|b| unit(*b));
    String::from_utf16_lossy(&units.collect::<Vec<_>>())
}

/// The two-byte characters of GBK from 0x8140 on, 191 for each first byte: their
/// Unicode, two bytes each (0: none).
static GBK: &[u8; 126 * 191 * 2] = include_bytes!("gbk.bin");

fn gbk() -> impl Iterator<Item = ([u8; 2], char)> {
    GBK.as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let c = char::from_u32(u32::from(u16::from_le_bytes(*c))).filter(|c| *c != '\0')?;
            Some(([0x81 + (i / 191) as u8, 0x40 + (i % 191) as u8], c))
        })
}

/// `bytes` as GBK; `None`: they are not.
pub fn from_gbk(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut rest = bytes;
    while let [first, more @ ..] = rest {
        rest = more;
        if first.is_ascii() {
            out.push(char::from(*first));
            continue;
        }
        let two = more.first().and_then(|second| {
            let i = usize::from(first.checked_sub(0x81)?) * 191;
            let i = i + usize::from(second.checked_sub(0x40)?);
            let c = GBK.as_chunks::<2>().0.get(i)?;
            char::from_u32(u32::from(u16::from_le_bytes(*c))).filter(|c| *c != '\0')
        });
        out.push(two?);
        rest = &more[1..];
    }
    Some(out)
}

/// A string as GBK, if every character is representable.
pub fn to_gbk(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for c in text.chars() {
        match u8::try_from(c) {
            Ok(b) if b.is_ascii() => out.push(b),
            _ => out.extend(gbk().find(|(_, known)| *known == c)?.0),
        }
    }
    Some(out)
}
