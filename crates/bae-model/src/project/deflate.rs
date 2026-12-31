//! Independent, byte-aligned chunks of one raw DEFLATE stream (RFC 1951).
//! A sync flush emits an empty stored block; only the last chunk sets BFINAL.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use flate2::{Compress, Compression, Crc, FlushCompress, Status};

const BLOCK: usize = 2 << 20;
static PLAYING: AtomicBool = AtomicBool::new(false);

/// While preview is playing, compress on the save thread alone.
pub fn set_preview_playing(playing: bool) {
    PLAYING.store(playing, Ordering::Relaxed);
}

pub(super) fn spare_core() -> bool {
    !PLAYING.load(Ordering::Relaxed) && thread::available_parallelism().is_ok_and(|n| n.get() >= 4)
}

fn encode(input: &[u8], last: bool) -> io::Result<Vec<u8>> {
    let mut encoder = Compress::new(Compression::new(2), false);
    let mut out = Vec::with_capacity(input.len() + input.len() / 4 + 4096);
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    let status = encoder.compress_vec(input, &mut out, flush)?;
    if encoder.total_in() != input.len() as u64
        || out.len() == out.capacity()
        || if last {
            status != Status::StreamEnd
        } else {
            !out.ends_with(&[0, 0, 255, 255])
        }
    {
        return Err(io::Error::other("incomplete DEFLATE block"));
    }
    Ok(out)
}

/// Only the last saved root's offsets and fingerprints, never its contents.
/// An external edit, a different file or a read error simply costs compression.
#[derive(Clone, Debug)]
pub(super) struct Index(std::sync::Arc<[Piece]>);

#[derive(Debug)]
struct Piece {
    start: usize,
    anchor: [u8; 16],
    raw: blake3::Hash,
    packed: blake3::Hash,
    offset: u64,
    len: usize,
}

pub(super) struct Cache {
    prior: Option<(std::path::PathBuf, Index)>,
    pub next: Option<Index>,
}

impl Cache {
    pub fn new(origin: Option<&super::Origin>) -> Self {
        Self {
            prior: origin.and_then(|o| Some((o.path.clone(), o.blocks.clone()?))),
            next: None,
        }
    }
}

struct Source {
    file: std::sync::Mutex<std::fs::File>,
    blocks: Index,
}

impl Source {
    fn read(&self, i: usize, hash: blake3::Hash) -> Option<(Vec<u8>, blake3::Hash)> {
        use std::io::{Read, Seek, SeekFrom};
        // The last block owns BFINAL and is never reused.
        let piece = self.blocks.0.get(i)?;
        if piece.raw != hash || i + 1 == self.blocks.0.len() {
            return None;
        }
        let mut bytes = vec![0; piece.len];
        {
            let mut file = self.file.lock().ok()?;
            file.seek(SeekFrom::Start(piece.offset)).ok()?;
            file.read_exact(&mut bytes).ok()?;
        }
        (blake3::hash(&bytes) == piece.packed).then_some((bytes, piece.packed))
    }

    // A small edit can shift everything that follows. A short anchor only
    // suggests where to cut; both complete hashes must still match.
    fn boundary(&self, data: &[u8], i: usize) -> Option<usize> {
        let p = self.blocks.0.get(i)?;
        const RADIUS: usize = 64 << 10;
        let lo = p.start.saturating_sub(RADIUS);
        let hi = (p.start + RADIUS).min(data.len());
        let search = data.get(lo..hi)?;
        if data.get(p.start..p.start + 16) == Some(&p.anchor[..]) {
            return Some(p.start);
        }
        search
            .windows(16)
            .position(|x| x == p.anchor)
            .map(|pos| pos + lo)
    }
}

pub(super) fn write(
    out: &mut impl Write,
    input: &[u8],
    cache: Option<(&mut Cache, u64)>,
) -> io::Result<u32> {
    let source = cache.as_ref().and_then(|(c, _)| {
        let (path, blocks) = c.prior.as_ref()?;
        Some(Source {
            file: std::sync::Mutex::new(std::fs::File::open(path).ok()?),
            blocks: blocks.clone(),
        })
    });
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let workers = cores.saturating_sub(2).clamp(1, 6);
    let mut total = Crc::new();
    let mut blocks = Vec::new();
    let mut packed_at = cache.as_ref().map_or(0, |(_, n)| *n);
    let mut start = 0;
    let mut i = 0;
    let remember = cache.is_some();
    let compress = |(index, from, end): (usize, usize, usize)| -> io::Result<_> {
        let data = &input[from..end];
        let last = end == input.len();
        let raw = remember.then(|| blake3::hash(data));
        let cached = raw.and_then(|hash| {
            if last {
                None
            } else {
                source.as_ref()?.read(index, hash)
            }
        });
        let mut crc = Crc::new();
        crc.update(data);
        let (bytes, verified) = match cached {
            Some((bytes, packed)) => (bytes, Some(packed)),
            None => (encode(data, last)?, None),
        };
        let piece = raw.map(|hash| Piece {
            start: from,
            anchor: data
                .get(..16)
                .and_then(|s| s.try_into().ok())
                .unwrap_or_default(),
            raw: hash,
            packed: verified.unwrap_or_else(|| blake3::hash(&bytes)),
            offset: 0,
            len: bytes.len(),
        });
        Ok((bytes, crc, piece))
    };
    // Only one block per worker. The save thread compresses the first one.
    while start < input.len() {
        let n = if PLAYING.load(Ordering::Relaxed) {
            1
        } else {
            workers
        };
        let mut batch = Vec::with_capacity(n);
        while batch.len() < n && start < input.len() {
            let end = source
                .as_ref()
                .and_then(|s| s.boundary(input, i + 1))
                .filter(|&pos| (BLOCK / 2..=BLOCK + BLOCK / 2).contains(&pos.saturating_sub(start)))
                .unwrap_or_else(|| (start + BLOCK).min(input.len()));
            batch.push((i, start, end));
            i += 1;
            start = end;
        }
        thread::scope(|scope| -> io::Result<()> {
            let mut tasks = Vec::with_capacity(batch.len() - 1);
            for &item in &batch[1..] {
                tasks.push(thread::Builder::new().spawn_scoped(scope, move || compress(item))?);
            }
            let mut append = |(bytes, crc, piece): (Vec<u8>, Crc, Option<Piece>)| {
                if let Some(mut piece) = piece {
                    piece.offset = packed_at;
                    packed_at += bytes.len() as u64;
                    blocks.push(piece);
                }
                total.combine(&crc);
                out.write_all(&bytes)
            };
            append(compress(batch[0])?)?;
            for task in tasks {
                append(
                    task.join()
                        .map_err(|_| io::Error::other("compression worker failed"))??,
                )?;
            }
            Ok(())
        })?;
    }
    if let Some((cache, _)) = cache {
        cache.next = Some(Index(blocks.into()));
    }
    Ok(total.sum())
}

#[test]
fn large_layer_rechecks_source_and_packed_bytes_after_a_shift() {
    use std::io::Read;
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut before = Cache::new(None);
    let mut raw = vec![17; BLOCK * 4 + 33];
    for i in 1..5 {
        raw[i * BLOCK..i * BLOCK + 16].fill(i as u8);
    }
    let mut packed = Vec::new();
    write(&mut packed, &raw, Some((&mut before, 0))).unwrap();
    let index = before.next.unwrap();
    packed[index.0[2].offset as usize] ^= 1;
    std::fs::write(file.path(), &packed).unwrap();
    let mut after = Cache {
        prior: Some((file.path().into(), index.clone())),
        next: None,
    };
    raw.insert(10, 9);
    raw[BLOCK + 42] ^= 1;
    packed.clear();
    write(&mut packed, &raw, Some((&mut after, 0))).unwrap();
    let next = after.next.unwrap();
    assert_eq!(next.0[3].start, BLOCK * 3 + 1);
    assert_eq!(next.0[3].packed, index.0[3].packed);
    let mut back = Vec::new();
    flate2::read::DeflateDecoder::new(&packed[..])
        .read_to_end(&mut back)
        .unwrap();
    assert!(back == raw);
}
