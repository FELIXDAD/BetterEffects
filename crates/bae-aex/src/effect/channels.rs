//! Source channels for PF effects. Decode only the planes actually checked out.
use bae_aex_host::{general::Channel, ipc::CompLayer};
use bae_gpu::channels::{ChannelInfo, ChannelKind};
use bae_ipc::shm::Shm;
use bae_media::still::ExrChannels;
use std::path::PathBuf;

const FLOAT: i32 = i32::from_be_bytes(*b"FLT4");
const LONG: i32 = i32::from_be_bytes(*b"LON4");

fn passes(info: &ChannelInfo, size: [u32; 2]) -> Vec<(Channel, Vec<usize>)> {
    let mut list = Vec::new();
    let mut vectors = Vec::new();
    let depth = info.find(&["Depth.Z", "Depth", "ZBack"]).or_else(|| {
        info.channels
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("Z"))
    });
    // AE 26.2.1 lists the file channels before synthetic vectors. Only Z
    // advertised a semantic type in the measured file. A name such as
    // ObjectID is still ordinary integer data, not a typed OBID channel.
    for (id, c) in info.channels.iter().enumerate() {
        let kind = if Some(id) == depth {
            *b"DPTH"
        } else {
            *b"UNKN"
        };
        let ty = if c.kind == ChannelKind::Uint {
            LONG
        } else {
            FLOAT
        };
        list.push((
            Channel(c.name.clone(), i32::from_be_bytes(kind), ty, 1, size),
            vec![id],
        ));
        if ty != FLOAT {
            continue;
        }
        let Some(prefix) = c.name.strip_suffix(".X") else {
            continue;
        };
        let component = |suffix: &str| {
            let name = format!("{prefix}.{suffix}");
            info.channels
                .iter()
                .position(|ch| ch.name == name && ch.kind != ChannelKind::Uint)
        };
        let Some(y) = component("Y") else { continue };
        let mut ids = vec![id, y];
        if let Some(z) = component("Z") {
            ids.push(z);
        }
        let name = format!("{prefix}.{}", if ids.len() == 3 { "XYZ" } else { "XY" });
        vectors.push((
            Channel(
                name,
                i32::from_be_bytes(*b"UNKN"),
                FLOAT,
                ids.len() as i32,
                size,
            ),
            ids,
        ));
    }
    list.extend(vectors);
    list
}

static RETAINED: super::Slots = super::Slots(std::sync::atomic::AtomicU64::new(0));
const LIMIT: u64 = 256 << 20;

struct Cached {
    stamp: (u64, std::time::SystemTime),
    charged: u64,
    file: PathBuf,
    reader: Option<ExrChannels>,
    info: Vec<ChannelKind>,
    original: [u32; 2],
    list: Vec<(Channel, Vec<usize>)>,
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

pub(super) fn read() -> Box<bae_aex_host::ipc::ChannelReader> {
    let (mut last, mut sequence) = (None, Sequence::default());
    Box::new(move |layer, now, scale, plane| {
        samples(&mut last, &mut sequence, layer, now, scale, plane)
    })
}

fn samples(
    last: &mut Option<Cached>,
    sequence: &mut Sequence,
    layer: &CompLayer,
    now: bool,
    scale: f64,
    plane: Option<(usize, i32)>,
) -> Option<(Vec<Channel>, Option<Shm>)> {
    let source = layer
        .facts
        .as_ref()?
        .source
        .as_ref()?
        .footage
        .as_ref()?
        .exr
        .as_ref()?;
    let file = sequence.resolved(source, now)?;
    if !file.extension()?.eq_ignore_ascii_case("exr")
        || !(0.0..=1.0).contains(&scale)
        || scale == 0.
    {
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
        let size = original.map(|v| (f64::from(v) * scale).ceil() as u32);
        *last = Some(Cached {
            stamp,
            charged: 0,
            file,
            info: exr.info.channels.iter().map(|c| c.kind).collect(),
            original,
            list: passes(&exr.info, size),
            planes: vec![None; exr.info.channels.len()],
            reader: Some(exr),
        });
    }
    let cached = last.as_mut()?;
    let original = cached.original;
    let size = original.map(|v| (f64::from(v) * scale).ceil() as u32);
    for (desc, _) in &mut cached.list {
        desc.4 = size;
    }
    let Some((index, ty)) = plane else {
        return Some((cached.list.iter().map(|p| p.0.clone()).collect(), None));
    };
    let (mut desc, ids) = cached.list.get(index)?.clone();
    if ty != FLOAT && ty != LONG {
        return None;
    }
    desc.2 = ty;
    let [w, h] = size.map(|n| n as usize);
    let bytes = w.checked_mul(h)?.checked_mul(4 * ids.len())?;
    if bytes > 512 << 20 {
        return None;
    }
    let mut memory = Shm::create(bytes).ok()?;
    let kinds: Vec<_> = ids.iter().map(|&id| cached.info[id]).collect();
    let mut transient = Vec::new();
    if ids.iter().any(|&i| cached.planes[i].is_none()) {
        // Most plug-ins ask for several planes. Read them together while keeping
        // a hard bound on speculative data for very large multipart files.
        let stride = original[0] as usize * original[1] as usize * 4;
        let all = stride.saturating_mul(cached.info.len()) <= 256 << 20;
        let mut wanted = ids.clone();
        if all {
            wanted = (0..cached.info.len()).collect();
        } else if cached.reader.is_some() {
            for (pass, group) in &cached.list {
                if (pass.1 == i32::from_be_bytes(*b"DPTH") || pass.2 == LONG || group.len() > 1)
                    && (wanted.len() + group.len()) * stride <= 256 << 20
                {
                    wanted.extend(group);
                }
            }
        }
        wanted.sort_unstable();
        wanted.dedup();
        wanted.retain(|&id| cached.planes[id].is_none());
        let reader = cached
            .reader
            .take()
            .or_else(|| ExrChannels::open(&cached.file).ok())?;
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
    let raw: Vec<_> = ids
        .iter()
        .map(|&i| cached.planes[i].as_deref())
        .collect::<Option<_>>()?;
    if scale == 1.
        && ids.len() == 1
        && matches!(
            (kinds[0], ty),
            (ChannelKind::Float, FLOAT) | (ChannelKind::Uint, LONG)
        )
    {
        memory.map.copy_from_slice(raw[0]);
    } else {
        let [sw, sh] = original.map(|v| v as usize);
        for (y, row) in memory.map.chunks_exact_mut(w * ids.len() * 4).enumerate() {
            for (x, pixel) in row.chunks_exact_mut(ids.len() * 4).enumerate() {
                let p = (y * sh / h) * sw + x * sw / w;
                for ((dst, src), kind) in pixel
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&raw)
                    .zip(&kinds)
                {
                    let bits = || u32::from_ne_bytes(src.as_chunks::<4>().0[p]);
                    let v = match kind {
                        ChannelKind::Half => {
                            half::f16::from_ne_bytes(src.as_chunks::<2>().0[p]).to_f32()
                        }
                        ChannelKind::Float => f32::from_bits(bits()),
                        ChannelKind::Uint if ty == LONG => {
                            dst.copy_from_slice(&bits().to_ne_bytes());
                            continue;
                        }
                        ChannelKind::Uint => bits() as f32,
                    };
                    dst.copy_from_slice(&if ty == FLOAT {
                        v.to_ne_bytes()
                    } else {
                        (v as i32).to_ne_bytes()
                    });
                }
            }
        }
    }
    for i in transient {
        cached.planes[i] = None;
    }
    Some((vec![desc], Some(memory)))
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
