//! A tiny, disposable cache for the chosen UI faces. Never bake font paths into it.
use super::SystemFont;
use fontique::SourceKind;
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::Read,
    path::Path,
};

// A four-byte offset and an eight-byte fingerprint per face. Include the
// offset itself in the fingerprint so even a partial write is a cache miss.
// Bump the filename version if the glyphs or alignment formula change.
const RECORD: usize = 12;

#[derive(Default)]
pub(super) struct InkCache {
    enabled: bool,
    previous: Vec<u8>,
    current: Vec<u8>,
}

impl InkCache {
    pub(super) fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let mut previous = Vec::new();
        if let Ok(file) = File::open(path) {
            let _ = file.take((RECORD * 8) as u64).read_to_end(&mut previous);
        }
        Self {
            enabled: true,
            previous,
            current: Vec::new(),
        }
    }

    pub(super) fn offset(
        &mut self,
        face: &SystemFont,
        source: &SourceKind,
        measure: impl FnOnce() -> f32,
    ) -> f32 {
        if !self.enabled || face.name == "ui-symbols" {
            return measure();
        }
        let SourceKind::Path(path) = source else {
            return measure();
        };
        let Ok(file) = path.metadata() else {
            return measure();
        };
        let Ok(time) = file.modified() else {
            return measure();
        };
        let mut key = DefaultHasher::new();
        (
            path,
            file.len(),
            time,
            face.name,
            face.index,
            face.weight.map(f32::to_bits),
        )
            .hash(&mut key);
        let fingerprint = |value: &[u8]| {
            let mut h = key.clone();
            h.write(value);
            h.finish().to_le_bytes()
        };
        for record in self.previous.as_chunks::<RECORD>().0 {
            let (value, check) = record.split_first_chunk::<4>().unwrap();
            if check == fingerprint(value) {
                self.current.extend_from_slice(record);
                return f32::from_le_bytes(*value);
            }
        }
        let value = measure();
        let bytes = value.to_le_bytes();
        self.current.extend_from_slice(&bytes);
        self.current.extend_from_slice(&fingerprint(&bytes));
        value
    }

    pub(super) fn changes(&self) -> Option<&[u8]> {
        (self.current != self.previous).then_some(&self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs, time::Duration};

    #[test]
    fn ink_cache_survives_restart_and_remeasures_only_changed_faces() {
        let dir = std::env::temp_dir().join(format!("bae-ink-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.ttc");
        let b = dir.join("b.ttc");
        fs::write(&a, b"abc").unwrap();
        fs::write(&b, b"abc").unwrap();
        let modified = fs::metadata(&a).unwrap().modified().unwrap();
        let set_time = |path: &Path, time| {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        set_time(&b, modified);
        let path = dir.join("test.bin");
        let calls = Cell::new(0);
        let mut face = SystemFont {
            name: "ui-text",
            family: "Test",
            data: b"abc",
            index: 0,
            weight: None,
            y_offset_factor: 0.0,
        };
        let measure = || {
            calls.set(calls.get() + 1);
            0.053
        };
        let source = |p: &Path| SourceKind::Path(p.into());
        let mut cold = InkCache::load(Some(&path));
        assert_eq!(cold.offset(&face, &source(&a), measure), 0.053);
        fs::write(&path, cold.changes().unwrap()).unwrap();
        let mut warm = InkCache::load(Some(&path));
        assert_eq!(warm.offset(&face, &source(&a), measure), 0.053);
        assert_eq!(calls.get(), 1);
        assert!(warm.changes().is_none());

        // Same attributes, different path. Then change each attribute separately.
        warm.offset(&face, &source(&b), measure);
        face.index = 1;
        warm.offset(&face, &source(&a), measure);
        face.index = 0;
        face.weight = Some(600.0);
        warm.offset(&face, &source(&a), measure);
        face.weight = None;
        face.name = "ui-text-bold";
        warm.offset(&face, &source(&a), measure);
        face.name = "ui-text";
        fs::write(&a, b"abcd").unwrap();
        set_time(&a, modified);
        warm.offset(&face, &source(&a), measure);
        fs::write(&a, b"abc").unwrap();
        set_time(&a, modified + Duration::from_secs(8));
        warm.offset(&face, &source(&a), measure);
        assert_eq!(calls.get(), 7);

        set_time(&a, modified);
        let mut corrupt = fs::read(&path).unwrap();
        corrupt[0] ^= 1;
        fs::write(&path, corrupt).unwrap();
        InkCache::load(Some(&path)).offset(&face, &source(&a), measure);
        InkCache::load(None).offset(&face, &source(&a), measure);
        assert_eq!(calls.get(), 9);
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
