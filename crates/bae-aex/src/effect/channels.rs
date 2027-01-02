//! Source channels for PF effects. Decode only the planes actually checked out.
use bae_aex_host::{
    input::{Channel, Sample},
    ipc::{ExrFrame, Runner},
    service::Op,
};
use bae_gpu::channels::ChannelKind;
use bae_ipc::shm::Shm;
use bae_media::still::ExrChannels;
use std::path::PathBuf;

fn storage(kind: ChannelKind) -> Sample {
    match kind {
        ChannelKind::Float => Sample::Float,
        ChannelKind::Half => Sample::Half,
        ChannelKind::Uint => Sample::Uint,
    }
}

static RETAINED: super::Slots = super::Slots(std::sync::atomic::AtomicU64::new(0));
const LIMIT: u64 = 256 << 20;

struct Cached {
    stamp: (u64, std::time::SystemTime),
    charged: u64,
    file: PathBuf,
    reader: Option<ExrChannels>,
    info: Vec<Channel>,
    original: [u32; 2],
    planes: Vec<Option<Vec<u8>>>,
}

impl Drop for Cached {
    fn drop(&mut self) {
        if self.charged != 0 {
            RETAINED.give(self.charged);
            super::AHEAD_SLOTS.give(self.charged);
        }
    }
}

#[derive(Default)]
struct Sequence {
    kept: Option<(bae_aex_host::ipc::ExrFrame, bae_media::ImageSequence)>,
    #[cfg(test)]
    scans: usize,
}

impl Sequence {
    fn resolved(&mut self, source: &bae_aex_host::ipc::ExrFrame, now: bool) -> Option<PathBuf> {
        let Some(index) = source.frame else {
            return Some(source.file.clone());
        };
        if !now {
            return None;
        }
        let member = |seq: &bae_media::ImageSequence| {
            let number = seq.first() + index.clamp(0, seq.len() as i64 - 1);
            seq.contains(number).then(|| seq.path_for(number))
        };
        if let Some((key, seq)) = &self.kept
            && key.file == source.file
            && key.range == source.range
            && key.alphabetical == source.alphabetical
            && let Some(file) = member(seq)
        {
            return Some(file);
        }
        #[cfg(test)]
        {
            self.scans += 1;
        }
        let mut seq = if source.alphabetical {
            bae_media::sequence::alphabetical_sequence(&source.file).ok()?
        } else {
            bae_media::detect_sequence(&source.file).ok()??
        };
        if let Some((first, last)) = source.range {
            seq = seq.within(first, last);
        }
        let file = member(&seq);
        self.kept = Some((source.clone(), seq));
        file
    }
}

pub(super) fn install(runner: &mut Runner) {
    let sources = runner.input_sources();
    let (mut last, mut sequence) = (None, Sequence::default());
    runner.set_service("input", move |call, memory| {
        if call.path != "input/channels" {
            return Err(515);
        }
        if matches!(call.op, Op::Submit(_)) && call.data.is_null() && memory.is_some() {
            drop(memory);
            return Ok((serde_json::Value::Null, None));
        }
        let (id, at, names): (u32, Option<f64>, Vec<String>) =
            serde_json::from_value(call.data).map_err(|_| 515)?;
        if !matches!(
            (call.op, names.is_empty()),
            (Op::Read, true) | (Op::Frame, false)
        ) {
            return Err(515);
        }
        let (source, scale) = sources.get(id, at).ok_or(9985)?;
        let (info, pixels) =
            samples(&mut last, &mut sequence, &source, scale, &names).ok_or(9985)?;
        Ok((serde_json::to_value(info).map_err(|_| 515)?, pixels))
    });
}

fn samples(
    last: &mut Option<Cached>,
    sequence: &mut Sequence,
    source: &ExrFrame,
    scale: f64,
    names: &[String],
) -> Option<(Vec<Channel>, Option<Shm>)> {
    if names.len() > 3 || !(0.0..=1.0).contains(&scale) || scale == 0. {
        return None;
    }
    // A request at another time has already been resolved against that exact Moment.
    let file = sequence.resolved(source, true)?;
    if !file.extension()?.eq_ignore_ascii_case("exr") {
        return None;
    }
    let metadata = file.metadata().ok()?;
    let stamp = (metadata.len(), metadata.modified().ok()?);
    if last
        .as_ref()
        .is_none_or(|c| c.file != file || c.stamp != stamp)
    {
        *last = None;
        let exr = ExrChannels::open(&file).ok()?;
        let original = exr.info.size;
        *last = Some(Cached {
            stamp,
            charged: 0,
            file,
            info: exr
                .info
                .channels
                .iter()
                .map(|c| Channel(c.name.clone(), storage(c.kind), original))
                .collect(),
            original,
            planes: vec![None; exr.info.channels.len()],
            reader: Some(exr),
        });
    }
    let cached = last.as_mut()?;
    let original = cached.original;
    let size = original.map(|v| (f64::from(v) * scale).ceil() as u32);
    if size.contains(&0) {
        return None;
    }
    if names.is_empty() {
        let mut info = cached.info.clone();
        for desc in &mut info {
            desc.2 = size;
        }
        return Some((info, None));
    }
    // A remapped member may store a channel at a different index. Never
    // silently substitute a different pass from that member.
    let mut ids = Vec::new();
    let mut info = Vec::new();
    for name in names {
        let mut matches = cached.info.iter().enumerate().filter(|(_, c)| c.0 == *name);
        let (id, desc) = matches.next()?;
        if matches.next().is_some() || ids.contains(&id) {
            return None;
        }
        ids.push(id);
        info.push(Channel(name.clone(), desc.1, size));
    }
    let [w, h] = size.map(|n| n as usize);
    let len = w.checked_mul(h)?;
    if len.checked_mul(4 * ids.len())? > 512 << 20 {
        return None;
    }
    let mut memory = Shm::create(len * info.iter().map(|c| c.1.bytes()).sum::<usize>()).ok()?;
    let mut transient = Vec::new();
    if ids.iter().any(|&i| cached.planes[i].is_none()) {
        // Decode small multipart files once. Above the retention budget only
        // read the requested planes, without guessing a plug-in's next query.
        let stride = (original[0] as usize)
            .checked_mul(original[1] as usize)?
            .checked_mul(4)?;
        if stride.checked_mul(ids.len())? > 512 << 20 {
            return None;
        }
        let mut wanted = if stride.saturating_mul(cached.info.len()) <= 256 << 20 {
            (0..cached.info.len()).collect()
        } else {
            ids.clone()
        };
        wanted.retain(|&id| cached.planes[id].is_none());
        let reader = if let Some(reader) = cached.reader.take() {
            reader
        } else {
            // A replacement may have the same timestamp and length. Never
            // use old channel offsets or strides against a different header.
            let reader = ExrChannels::open(&cached.file).ok()?;
            if reader.info.size != original
                || !wanted.iter().all(|&i| {
                    reader.info.channels.get(i).is_some_and(|c| {
                        let desc = &cached.info[i];
                        c.name == desc.0 && storage(c.kind) == desc.1
                    })
                })
            {
                *last = None;
                return None;
            }
            reader
        };
        let planes = reader.planes(&wanted).ok()?;
        let bytes = planes.iter().map(|p| p.len() as u64).sum::<u64>();
        if bytes <= LIMIT && RETAINED.take(bytes, LIMIT) {
            cached.charged += bytes;
            super::AHEAD_SLOTS.add(bytes);
        } else {
            transient = wanted.clone();
        }
        for (i, p) in wanted.into_iter().zip(planes) {
            cached.planes[i] = Some(p);
        }
    }
    let mut dst = &mut memory.map[..];
    for (&id, desc) in ids.iter().zip(&info) {
        let bytes = desc.1.bytes();
        let (out, rest) = dst.split_at_mut(len * bytes);
        dst = rest;
        let src = cached.planes[id].as_deref()?;
        if size == original {
            out.copy_from_slice(src);
        } else {
            let [sw, sh] = original.map(|v| v as usize);
            for (y, row) in out.chunks_exact_mut(w * bytes).enumerate() {
                let base = (y * sh / h) * sw;
                for (x, pixel) in row.chunks_exact_mut(bytes).enumerate() {
                    let p = (base + x * sw / w) * bytes;
                    pixel.copy_from_slice(&src[p..p + bytes]);
                }
            }
        }
    }
    for i in transient {
        cached.planes[i] = None;
    }
    Some((info, Some(memory)))
}

#[test]
fn remapped_exr_uses_the_rendered_member_including_loops() {
    let dir = tempfile::tempdir().unwrap();
    let file = |n| dir.path().join(format!("shot.{n}.exr"));
    for n in 1100..=1104 {
        std::fs::write(file(n), [1]).unwrap();
    }
    let mut seq = Sequence::default();
    let mut at = bae_aex_host::ipc::ExrFrame {
        file: file(1100),
        frame: Some(1),
        range: Some((1101, 1103)),
        alphabetical: false,
    };
    assert_eq!(seq.resolved(&at, true), Some(file(1102)));
    at.frame = Some(8);
    assert_eq!(seq.resolved(&at, true), Some(file(1103)));
    at.frame = Some(0);
    assert_eq!(seq.resolved(&at, true), Some(file(1101)));
    assert_eq!(seq.resolved(&at, false), None);
}

#[test]
fn thirty_frames_of_a_thousand_scan_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = |n| dir.path().join(format!("shot.{n:04}.exr"));
    for n in 0..1000 {
        std::fs::write(file(n), [1]).unwrap();
    }
    let mut seq = Sequence::default();
    let mut at = bae_aex_host::ipc::ExrFrame {
        file: file(0),
        frame: None,
        range: None,
        alphabetical: false,
    };
    for i in 0..30 {
        at.frame = Some(i);
        for _ in 0..5 {
            assert_eq!(seq.resolved(&at, true), Some(file(i)));
        }
    }
    eprintln!(
        "1000 members, 30 frames, 5 requests per frame: {} scans",
        seq.scans
    );
    assert_eq!(seq.scans, 1);
}
