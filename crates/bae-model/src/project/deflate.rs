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

fn encode(input: &[u8], last: bool) -> io::Result<(Vec<u8>, Crc)> {
    let mut crc = Crc::new();
    crc.update(input);
    let mut encoder = Compress::new(Compression::fast(), false);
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
    Ok((out, crc))
}

pub(super) fn write(out: &mut impl Write, mut input: &[u8]) -> io::Result<u32> {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    // Keep at most one block per worker. The caller does the first one.
    let workers = cores.saturating_sub(2).clamp(1, 6);
    let mut total = Crc::new();
    while !input.is_empty() {
        let n = if PLAYING.load(Ordering::Relaxed) {
            1
        } else {
            workers
        };
        let (batch, rest) = input.split_at(input.len().min(n * BLOCK));
        thread::scope(|scope| -> io::Result<()> {
            let count = batch.len().div_ceil(BLOCK);
            let block = |(i, part)| encode(part, rest.is_empty() && i + 1 == count);
            let mut chunks = batch.chunks(BLOCK).enumerate();
            let first = chunks.next().expect("non-empty batch");
            let mut tasks = Vec::with_capacity(count - 1);
            for item in chunks {
                tasks.push(thread::Builder::new().spawn_scoped(scope, move || block(item))?);
            }
            let mut append = |(data, crc): (Vec<u8>, Crc)| {
                total.combine(&crc);
                out.write_all(&data)
            };
            append(block(first)?)?;
            for task in tasks {
                append(
                    task.join()
                        .map_err(|_| io::Error::other("compression worker failed"))??,
                )?;
            }
            Ok(())
        })?;
        input = rest;
    }
    Ok(total.sum())
}
