//! Run in a process of its own: a real startup publishes its readers once.
use std::path::Path;
use std::sync::Arc;

use bae_media::{FrameCache, MediaError, MediaFormat, MediaFormats, MediaLibrary, MediaSource};

struct Reader;

impl MediaFormat for Reader {
    fn id(&self) -> &str {
        "late"
    }

    fn extensions(&self) -> &[&str] {
        &["b3f", "png"]
    }

    fn sniff(&self, _: &[u8]) -> bool {
        panic!("installed readers must only be tried by suffix")
    }

    fn is_image(&self) -> bool {
        false
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        Err(MediaError::decode(path, "bad palette"))
    }
}

#[test]
fn import_and_preview_pick_up_the_scan_without_claiming_builtin_files() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.B3F");
    let other = dir.path().join("other.b4f");
    let png = dir.path().join("image.png");
    for path in [&input, &other, &png] {
        std::fs::write(path, b"bad data").unwrap();
    }
    let formats = MediaFormats::builtin();
    let closed = MediaFormats::from_formats(bae_media::builtin_formats());
    let library = MediaLibrary::new(formats.clone(), Arc::new(FrameCache::new(1 << 20)));
    let generation = library.generation();
    for path in [&input, &other] {
        assert!(library.info(path, &Default::default()).is_err());
        assert!(library.open_error(path, None).is_some());
    }
    let builtin = formats.find(&png).unwrap();
    MediaFormats::install_readers(vec![Arc::new(Reader)]);
    assert!(Arc::ptr_eq(&builtin, &formats.find(&png).unwrap()));
    assert_eq!(formats.find(&input).unwrap().id(), "late");
    assert!(closed.find(&input).is_err());
    assert_eq!(library.generation(), generation);
    let matches = library.installed_readers().unwrap();
    assert!(matches(&input) && !matches(&other));
    assert_eq!(library.unread(&input), None);
    assert_eq!(library.open_error(&input, None), None);
    assert!(library.open_error(&other, None).is_some());
    assert!(library.info(&input, &Default::default()).is_err());
    assert!(
        library
            .open_error(&input, None)
            .unwrap()
            .contains("bad palette")
    );
}
