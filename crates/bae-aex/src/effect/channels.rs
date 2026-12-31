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
    let mut group = |name: &str, kind: [u8; 4], aliases: &[&[&str]]| {
        if let Some(ids) = aliases
            .iter()
            .map(|names| info.find(names))
            .collect::<Option<Vec<_>>>()
        {
            list.push((
                Channel(
                    name.into(),
                    i32::from_be_bytes(kind),
                    FLOAT,
                    ids.len() as i32,
                    size,
                ),
                ids,
            ));
        }
    };
    group(
        "Normal",
        *b"NRML",
        &[
            &["Normal.X", "N.X", "NX"],
            &["Normal.Y", "N.Y", "NY"],
            &["Normal.Z", "N.Z", "NZ"],
        ],
    );
    group(
        "Motion",
        *b"MTVR",
        &[
            &["Motion.X", "MotionVector.X", "Vector.X", "Velocity.X"],
            &["Motion.Y", "MotionVector.Y", "Vector.Y", "Velocity.Y"],
        ],
    );
    let depth = info.find(&["Depth.Z", "Depth", "ZBack"]).or_else(|| {
        info.channels
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("Z"))
    });
    let object = info.find(&[
        "ObjectID",
        "Object.ID",
        "Object_ID",
        "IndexOB.X",
        "IndexOB",
        "id",
    ]);
    for (id, c) in info.channels.iter().enumerate() {
        let kind = if Some(id) == depth {
            *b"DPTH"
        } else if Some(id) == object {
            *b"OBID"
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
    }
    list
}

struct Cached {
    file: PathBuf,
    reader: Option<ExrChannels>,
    info: Vec<ChannelKind>,
    original: [u32; 2],
    list: Vec<(Channel, Vec<usize>)>,
    planes: Vec<Option<Vec<u8>>>,
}

pub(super) fn read() -> Box<bae_aex_host::ipc::ChannelReader> {
    let mut last = None;
    Box::new(move |layer, at, scale, plane| samples(&mut last, layer, at, scale, plane))
}

fn samples(
    last: &mut Option<Cached>,
    layer: &CompLayer,
    at: f64,
    scale: f64,
    plane: Option<(usize, i32)>,
) -> Option<(Vec<Channel>, Option<Shm>)> {
    let source = layer.facts.as_ref()?.source.as_ref()?;
    let f = source.footage.as_ref()?;
    let mut file = PathBuf::from(&f.file);
    if !file.extension()?.eq_ignore_ascii_case("exr")
        || !at.is_finite()
        || !(0.0..=1.0).contains(&scale)
        || scale == 0.
    {
        return None;
    }
    if source.duration > 0. {
        let rate = if f.rates[1] > 0. {
            f.rates[1]
        } else {
            f.rates[0]
        };
        let offset = ((at - layer.start) / layer.stretch * rate + 1e-7).floor() as i64;
        if offset != 0 {
            let n = bae_media::sequence::parse_numbered_name(file.file_name()?.to_str()?)?;
            let number = n.number.checked_add(offset)?;
            let width = if n.is_padded() { n.digits } else { 0 };
            file.set_file_name(format!("{}{number:0width$}{}", n.prefix, n.suffix));
        }
    }
    if last.as_ref().is_none_or(|c| c.file != file) {
        let exr = ExrChannels::open(&file).ok()?;
        let original = exr.info.size;
        let size = original.map(|v| (f64::from(v) * scale).ceil() as u32);
        *last = Some(Cached {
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
    let Some((index, ty)) = plane else {
        return Some((cached.list.iter().map(|p| p.0.clone()).collect(), None));
    };
    let (mut desc, ids) = cached.list.get(index)?.clone();
    let size = desc.4;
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
                if pass.1 != i32::from_be_bytes(*b"UNKN")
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
                for ((dst, src), kind) in pixel.chunks_exact_mut(4).zip(&raw).zip(&kinds) {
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
    Some((vec![desc], Some(memory)))
}
