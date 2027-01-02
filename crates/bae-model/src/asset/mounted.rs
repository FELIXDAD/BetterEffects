//! Background reads from mounted footage. Only complete files reach a renderer.

use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub latency: Duration,
    pub bytes_per_second: u64,
}

impl Sample {
    pub fn local(self, concurrent_bytes_per_second: u64) -> bool {
        self.latency < Duration::from_millis(10)
            && self.bytes_per_second != 0
            && u128::from(self.bytes_per_second) * 2 >= u128::from(concurrent_bytes_per_second) * 3
    }
}

/// Read at most 8 MiB. Never schedule a read after the one second deadline.
/// A read already inside the filesystem can finish later; callers run this
/// on a worker and never wait for it when closing a project.
pub fn measure(path: &Path) -> io::Result<Sample> {
    let start = Instant::now();
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut buf = vec![0; 128 << 10];
    let mut latency = [Duration::MAX; 3];
    let mut budget = 8 << 20;
    for (i, time) in latency.iter_mut().enumerate() {
        if start.elapsed() >= Duration::from_secs(1) {
            break;
        }
        let at = Instant::now();
        file.seek(SeekFrom::Start(len.saturating_sub(4096) / 2 * i as u64))?;
        budget -= file.read(&mut buf[..4096])?;
        *time = at.elapsed();
    }
    latency.sort_unstable();
    let mut n = 0;
    let burst = Instant::now();
    file.seek(SeekFrom::Start(burst_start(len)))?;
    while n < budget && start.elapsed() < Duration::from_secs(1) {
        let take = buf.len().min(budget - n);
        let got = file.read(&mut buf[..take])?;
        if got == 0 {
            break;
        }
        n += got;
    }
    let bytes_per_second = (n as f64 / burst.elapsed().as_secs_f64().max(1e-6)) as u64;
    Ok(Sample {
        latency: latency[1],
        bytes_per_second,
    })
}

fn burst_start(len: u64) -> u64 {
    len / 2
}

/// Fingerprints only address a local cache. No paths enter settings or sync.
pub fn key(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[derive(Clone, Debug)]
pub struct Original {
    pub source: PathBuf,
    pub bytes: u64,
    modified: SystemTime,
}

impl Original {
    pub fn read(path: &Path) -> io::Result<Self> {
        let meta = path.metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            source: path.to_owned(),
            bytes: meta.len(),
            modified: meta.modified()?,
        })
    }

    /// Keep adjacent sequence members together, separate from partial files.
    pub fn destination(&self, dir: &Path) -> PathBuf {
        dir.join("files")
            .join(self.source.file_name().expect("regular file"))
    }

    fn unchanged(&self, meta: &fs::Metadata) -> bool {
        meta.len() == self.bytes && meta.modified().ok() == Some(self.modified)
    }

    /// The directory already identifies the source folder. The offline
    /// resolver has only the local file name and this version marker.
    pub fn stamp(dir: &Path, path: &Path) -> PathBuf {
        dir.join(format!(
            "{}.source",
            key(path.file_name().unwrap_or_default().as_encoded_bytes())
        ))
    }

    pub fn version(&self) -> String {
        key(format!(
            "{}-{}-{:?}",
            key(self.source.as_os_str().as_encoded_bytes()),
            self.bytes,
            self.modified
        )
        .as_bytes())
    }

    /// Existing partial data already occupies disk space. The writer
    /// verifies each block again and checks the reserve before extending it.
    pub fn remaining(&self, dir: &Path) -> u64 {
        let written = dir
            .join(format!("{}.part", self.version()))
            .symlink_metadata()
            .ok()
            .filter(|m| m.is_file())
            .map_or(0, |m| m.len());
        self.bytes.saturating_sub(written)
    }

    pub fn ready(&self, dir: &Path) -> bool {
        // The cache filesystem can round timestamps. Keep the exact source
        // version separately so a same-size edit a moment later invalidates it.
        if !fs::read(Self::stamp(dir, &self.source)).is_ok_and(|s| s == self.version().as_bytes()) {
            return false;
        }
        self.destination(dir).metadata().is_ok_and(|m| {
            m.len() == self.bytes
                && m.modified().is_ok_and(|t| {
                    t.max(self.modified)
                        .duration_since(t.min(self.modified))
                        .is_ok_and(|d| d <= Duration::from_secs(2))
                })
        })
    }

    /// The caller groups a sequence under one cache directory. A transfer
    /// resumes only for exactly the same file, size and modification time.
    /// Returning false from step yields to playback or another project.
    pub fn fetch(&self, dir: &Path, mut step: impl FnMut(u64) -> bool) -> io::Result<bool> {
        const BLOCK: usize = 1 << 20;
        let dst = self.destination(dir);
        fs::create_dir_all(dir.join("files"))?;
        let name = key(self.source.as_os_str().as_encoded_bytes());
        let lock = open(&dir.join(format!("{name}.lock")))?;
        lock.try_lock().map_err(io::Error::from)?;
        if !self.unchanged(&self.source.metadata()?) {
            return Err(io::Error::other("The source changed during transfer."));
        }
        if self.ready(dir) {
            return Ok(true);
        }
        let id = self.version();
        let part = dir.join(format!("{id}.part"));
        let sums = dir.join(format!("{id}.chunks"));
        let mut output = open(&part)?;
        let mut hashes = open(&sums)?;
        let mut buf = vec![0; BLOCK];
        let mut done = 0;
        // A crash can leave a short block or a digest whose data was not
        // flushed. Only reuse verified blocks, without rereading the mount.
        while done < self.bytes {
            let count = (self.bytes - done).min(BLOCK as u64) as usize;
            let block = &mut buf[..count];
            let mut digest = [0; 32];
            if hashes.read_exact(&mut digest).is_err()
                || output.read_exact(block).is_err()
                || blake3::hash(block).as_bytes() != &digest
            {
                break;
            }
            done += count as u64;
        }
        if !step(done) {
            return Ok(false);
        }
        let mut input = File::open(&self.source)?;
        let check = || Err(io::Error::other("The source changed during transfer."));
        if !self.unchanged(&input.metadata()?) {
            return check();
        }
        input.seek(SeekFrom::Start(done))?;
        output.set_len(done)?;
        output.seek(SeekFrom::Start(done))?;
        let offset = done.div_ceil(BLOCK as u64) * 32;
        hashes.set_len(offset)?;
        hashes.seek(SeekFrom::Start(offset))?;
        while done < self.bytes {
            let count = (self.bytes - done).min(BLOCK as u64) as usize;
            let block = &mut buf[..count];
            input.read_exact(block)?;
            output.write_all(block)?;
            hashes.write_all(blake3::hash(block).as_bytes())?;
            done += count as u64;
            if !step(done) {
                return Ok(false);
            }
        }
        if !self.unchanged(&self.source.metadata()?) {
            return check();
        }
        output.set_modified(self.modified)?;
        output.sync_all()?;
        drop(output);
        fs::rename(&part, dst)?;
        let stamp = Self::stamp(dir, &self.source);
        if stamp.symlink_metadata().is_ok() {
            fs::remove_file(&stamp)?;
        }
        File::create_new(stamp)?.write_all(id.as_bytes())?;
        drop(hashes);
        let _ = fs::remove_file(sums);
        Ok(true)
    }
}

fn open(path: &Path) -> io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_storage_latency_and_concurrent_streams_matter() {
        let fast = Sample {
            latency: Duration::from_millis(9),
            bytes_per_second: 15_000,
        };
        assert!(fast.local(10_000));
        assert!(!fast.local(10_001));
        assert!(
            !Sample {
                latency: Duration::from_millis(10),
                ..fast
            }
            .local(1)
        );
    }

    #[test]
    fn interrupted_copies_resume_and_never_publish_a_partial_file() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("original");
        let cache = root.path().join("cache");
        let data = vec![47; (5 << 20) + 77];
        fs::write(&src, &data).unwrap();
        let original = Original::read(&src).unwrap();
        let dst = original.destination(&cache);
        let mut last = 0;
        assert!(
            !original
                .fetch(&cache, |n| {
                    last = n;
                    n == 0
                })
                .unwrap()
        );
        assert!(!dst.exists());
        assert!(last > 0);
        assert_eq!(original.remaining(&cache), original.bytes - last);
        let mut first = None;
        assert!(
            original
                .fetch(&cache, |n| {
                    first.get_or_insert(n);
                    true
                })
                .unwrap()
        );
        assert_eq!(first, Some(last));
        assert_eq!(fs::read(&dst).unwrap(), data);
    }

    #[test]
    fn throughput_skips_the_cached_header() {
        assert_eq!(burst_start(64 << 20), 32 << 20);
        assert_eq!(burst_start(1024), 512);
    }

    #[test]
    fn cached_timestamps_can_be_rounded_by_another_filesystem() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("frame.png");
        fs::write(&src, b"frame").unwrap();
        let original = Original::read(&src).unwrap();
        let cache = root.path().join("cache");
        original.fetch(&cache, |_| true).unwrap();
        let file = File::options()
            .write(true)
            .open(original.destination(&cache))
            .unwrap();
        let delta = Duration::from_secs(2);
        for time in [original.modified - delta, original.modified + delta] {
            file.set_modified(time).unwrap();
            assert!(original.ready(&cache));
        }
        file.set_modified(original.modified + Duration::from_secs(3))
            .unwrap();
        assert!(!original.ready(&cache));
        file.set_modified(original.modified).unwrap();
        file.set_len(1).unwrap();
        assert!(!original.ready(&cache));
    }

    #[test]
    fn a_same_size_edit_inside_the_timestamp_tolerance_invalidates_the_copy() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("clip");
        let dir = root.path().join("cache");
        fs::write(&src, b"old").unwrap();
        let one = Original::read(&src).unwrap();
        one.fetch(&dir, |_| true).unwrap();
        fs::write(&src, b"new").unwrap();
        File::options()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(one.modified + Duration::from_secs(1))
            .unwrap();
        let two = Original::read(&src).unwrap();
        assert!(!two.ready(&dir));
        two.fetch(&dir, |_| true).unwrap();
        assert_eq!(fs::read(two.destination(&dir)).unwrap(), b"new");
    }

    #[test]
    fn a_changed_original_cannot_finish_an_earlier_copy() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("camera.mov");
        fs::write(&src, [10; 1024]).unwrap();
        let original = Original::read(&src).unwrap();
        let cache = root.path().join("cache");
        fs::write(&src, [24; 128]).unwrap();
        assert!(original.fetch(&cache, |_| true).is_err());
        assert!(!original.ready(&cache));
    }
}
