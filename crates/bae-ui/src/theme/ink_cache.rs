use super::SystemFont;
use fontique::SourceKind;
use std::path::Path;

#[derive(Default)]
pub(super) struct InkCache;

impl InkCache {
    pub(super) fn load(_: Option<&Path>) -> Self {
        Self
    }
    pub(super) fn offset(
        &mut self,
        _: &SystemFont,
        _: &SourceKind,
        measure: impl FnOnce() -> f32,
    ) -> f32 {
        measure()
    }
    pub(super) fn changes(&self) -> Option<&[u8]> {
        Some(&[])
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
