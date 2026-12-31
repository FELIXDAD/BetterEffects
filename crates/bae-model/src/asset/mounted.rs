#[cfg(test)]
mod tests {
    use std::{fs, io, path::Path};
    // The existing one-shot filesystem copy has no pause or resume support.
    fn copy(src: &Path, dst: &Path, _step: impl FnMut(u64) -> bool) -> io::Result<bool> {
        fs::copy(src, dst).map(|_| true)
    }
    #[test]
    fn interrupted_copies_resume_and_never_publish_a_partial_file() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("original");
        let cache = root.path().join("cache");
        let data = vec![47; (5 << 20) + 77];
        fs::write(&src, &data).unwrap();
        let dst = cache;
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
}
