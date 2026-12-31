use super::*;
use std::fs;

const RESERVE: u64 = 10 << 30;

fn shortage(_free: Option<u64>, _need: u64) -> u64 {
    0
}
fn clean(_root: &Path, _all: bool) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserve_is_checked_before_copying_and_again_for_each_block() {
        assert_eq!(shortage(Some(RESERVE + 9), 10), 1);
        assert_eq!(shortage(Some(RESERVE + 10), 10), 0);
        assert_eq!(shortage(Some(RESERVE - 1), 0), 1);
        assert_ne!(shortage(None, 1), 0);
    }

    #[test]
    fn cleanup_preserves_unmarked_files_and_only_expires_inactive_projects() {
        let root = tempfile::tempdir().unwrap();
        let make = |name: &str, days| {
            let path = root.path().join(key(name.as_bytes()));
            fs::create_dir(&path).unwrap();
            let marker = fs::File::create(path.join(".bae-originals")).unwrap();
            marker
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(days * 86400))
                .unwrap();
            path
        };
        let old = make("old", 31);
        let current = make("current", 29);
        let other = root.path().join(key(b"unrelated"));
        fs::create_dir(&other).unwrap();
        clean(root.path(), false);
        assert!(!old.exists() && current.exists() && other.exists());
        clean(root.path(), true);
        assert!(!current.exists() && other.exists());
    }
}
