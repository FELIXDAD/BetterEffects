//! Streams of AAC, MP3 and FLAC without a container. Symphonia searches every file it does not
//! know for the beginning of one, and finds one in many (DTS, DV, Matroska, a transport
//! stream): by chance, or with the container's own bytes between the packets. Played, that is
//! noise.

use std::io::Read;
use std::path::Path;

/// How far Symphonia searches for the first frame.
const SEARCH: usize = 1 << 20;
/// How much is looked at from there on.
const LOOK: usize = 128 << 10;

/// Whether the file is such a stream of `kind` (Symphonia's name; `true` for all others, which
/// it knows by their containers), whatever its name says: behind its tags, and what else may be
/// in front, hardly anything but frames.
pub(super) fn is_what_it_seems(path: &Path, kind: &str) -> bool {
    if !matches!(kind, "aac" | "mp1" | "mp2" | "mp3" | "flac") {
        return true;
    }
    let file = std::fs::File::open(path).and_then(super::PastTags::open);
    let Ok(mut file) = file else {
        return false;
    };
    let mut bytes = Vec::new();
    for size in [LOOK, SEARCH + LOOK] {
        let more = (size - bytes.len()) as u64;
        if file.by_ref().take(more).read_to_end(&mut bytes).is_err() {
            return false;
        }
        if kind == "flac" {
            return bytes.starts_with(b"fLaC");
        }
        let first = (0..bytes.len()).find(|at| linked(&bytes[*at..]).is_some());
        let whole = bytes.len() < size;
        match first {
            Some(first) if whole || size - first >= LOOK / 2 => {
                let end = bytes.len().min(first + LOOK);
                return mostly_frames(&bytes[first..end]);
            }
            None if whole => return false,
            _ => {}
        }
    }
    false
}

/// Nine bytes of ten are in frames that end where the next one begins, and there are some.
fn mostly_frames(bytes: &[u8]) -> bool {
    let (mut at, mut good, mut frames) = (0, 0, 0);
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"TAG") || rest.starts_with(b"APETAGEX") {
            break;
        }
        let n = linked(rest);
        good += n.unwrap_or(0);
        frames += usize::from(n.is_some());
        at += n.unwrap_or(1);
    }
    frames > 2 && good * 10 >= at.min(bytes.len()) * 9
}

/// The length of the frame that `bytes` begin with, if another one of its kind, a tag or the
/// end comes behind it.
fn linked(bytes: &[u8]) -> Option<usize> {
    let (length, kind) = frame(bytes)?;
    let next = bytes.get(length..).unwrap_or_default();
    let tag = next.starts_with(b"TAG") || next.starts_with(b"APETAGEX");
    let same = || frame(next).is_some_and(|(_, next)| next == kind);
    (next.len() < 8 || tag || same()).then_some(length)
}

/// The length of a frame of MPEG audio or of AAC (ADTS), and what is the same in all of a stream.
fn frame(b: &[u8]) -> Option<(usize, [u8; 2])> {
    let b = b.first_chunk::<8>()?;
    if b[0] != 0xff || b[1] & 0xe0 != 0xe0 {
        return None;
    }
    let layer = b[1] >> 1 & 3;
    if layer == 0 {
        let length = usize::from(b[3] & 3) << 11 | usize::from(b[4]) << 3 | usize::from(b[5]) >> 5;
        let known = b[1] & 0xf0 == 0xf0 && b[2] >> 2 & 15 < 13 && length > 7;
        return known.then_some((length, [b[1] & 0xfe, b[2] & 0xfc]));
    }
    let (version, rate) = (b[1] >> 3 & 3, b[2] >> 2 & 3);
    // Kilobits a second, in steps of 8, by the number in the header (0: any).
    let steps: [u8; 15] = match (version, layer) {
        (3, 3) => [0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56],
        (3, 2) => [0, 4, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48],
        (3, _) => [0, 4, 5, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40],
        (_, 3) => [0, 4, 6, 7, 8, 10, 12, 14, 16, 18, 20, 22, 24, 28, 32],
        _ => [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 18, 20],
    };
    let bits = 8000 * usize::from(*steps.get(usize::from(b[2] >> 4))?);
    if version == 1 || rate == 3 || bits == 0 {
        return None;
    }
    let hertz = [44_100, 48_000, 32_000][usize::from(rate)] >> [2, 0, 1, 0][usize::from(version)];
    let padding = usize::from(b[2] >> 1 & 1);
    let length = match (layer, version) {
        (3, _) => (12 * bits / hertz + padding) * 4,
        (1, 0 | 2) => 72 * bits / hertz + padding,
        _ => 144 * bits / hertz + padding,
    };
    Some((length, [b[1] & 0xfe, b[2] & 0x0c]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp3() -> Vec<u8> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        std::fs::read(fixtures.join("no-length.mp3")).unwrap()
    }

    /// 200 frames of AAC with nothing in them.
    fn aac() -> Vec<u8> {
        let length = |i: usize| 100 + i % 37;
        let one = |i| {
            let n = length(i);
            let head = [
                0xff,
                0xf1,
                0x4c,
                0x80,
                (n >> 3) as u8,
                (n as u8) << 5 | 0x1f,
                0xfc,
            ];
            [&head[..], &vec![i as u8; n - 7]].concat()
        };
        (0..200).flat_map(one).collect()
    }

    /// The frames of `stream`, each behind `head`.
    fn packed(stream: &[u8], head: &[u8]) -> Vec<u8> {
        let (mut out, mut at) = (Vec::new(), 0);
        while let Some((length, _)) = frame(&stream[at..]) {
            out.extend(head);
            out.extend(stream[at..].iter().take(length));
            at = (at + length).min(stream.len());
        }
        out
    }

    #[test]
    fn a_stream_is_known_by_its_frames() {
        let dir = tempfile::tempdir().unwrap();
        let seems = |bytes: &[u8], kind| {
            let path = dir.path().join("sound.bin");
            std::fs::write(&path, bytes).unwrap();
            is_what_it_seems(&path, kind)
        };
        for (kind, stream) in [("mp3", mp3()), ("aac", aac())] {
            assert!(seems(&stream, kind), "{kind}");
            assert!(
                seems(&stream[..stream.len() / 2], kind),
                "{kind}, the first half"
            );
            // Zeros or other junk in front, a tag behind.
            for junk in [100, 5000, 300_000] {
                let front = [vec![0; junk], stream.clone(), b"TAGname".to_vec()].concat();
                assert!(seems(&front, kind), "{kind} behind {junk}");
            }
            // In a container with a few bytes before each packet, and with pictures between.
            assert!(!seems(
                &packed(&stream, &[0xa3, 1, 2, 0x81, 0, 0, 0x80]),
                kind
            ));
            let part = stream.len() / 8;
            let pictures = stream
                .chunks(part)
                .flat_map(|c| [c, &vec![9; part]].concat());
            assert!(!seems(&pictures.collect::<Vec<_>>(), kind));
        }
        assert!(!seems(&[0x7f, 0xfe, 0x80, 0x01].repeat(5000), "mp3"));
        assert!(!seems(b"", "mp3") && !seems(b"OggS and fLaC", "flac"));
        assert!(seems(b"fLaC", "flac") && seems(b"RIFF", "wave"));
    }
}
