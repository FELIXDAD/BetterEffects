//! This process owns its startup registry. A private sound stream should
//! neither alter built-in formats nor affect an unrelated open failure.
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bae_media::audio::{AudioReader, AudioWindow};
use bae_media::{
    AudioInfo, AudioSource, FileAudio, MediaError, MediaFormat, MediaFormats, MediaSource,
};

struct Pulse(AudioInfo);

impl AudioWindow for Pulse {
    fn info(&self) -> &AudioInfo {
        &self.0
    }

    fn read_window(&mut self, start: u64, count: u64) -> Result<&[f32], MediaError> {
        const STEREO: &[f32] = &[0.25, 0., 0., -0.5, 0.75, 0.];
        let first = start.min(3) as usize;
        let end = start.saturating_add(count).min(3) as usize;
        Ok(&STEREO[first * 2..end * 2])
    }
}

struct Reader(AtomicUsize);

impl MediaFormat for Reader {
    fn id(&self) -> &str {
        "pulse"
    }

    fn extensions(&self) -> &[&str] {
        &["b3a", "wav"]
    }

    fn sniff(&self, _: &[u8]) -> bool {
        false
    }

    fn is_image(&self) -> bool {
        false
    }

    fn open(&self, _: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        panic!("no video decoder is needed for audio")
    }

    fn open_audio(&self, path: &Path) -> Result<Option<AudioReader>, MediaError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        match path.file_stem().unwrap().to_str().unwrap() {
            "pulse" => Ok(Some(Box::new(Pulse(AudioInfo {
                sample_rate: 48_000,
                channels: 2,
                frame_count: Some(3),
                codec: self.id().into(),
            })))),
            "broken" => Err(MediaError::decode(path, "broken pulse")),
            "silent" => Ok(None),
            _ => panic!("unexpected plug-in open"),
        }
    }
}

#[test]
fn registered_sound_is_last_and_keeps_its_own_seek_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name| dir.path().join(name);
    let sound = path("pulse.B3A");
    for name in ["pulse.B3A", "other.b4a", "broken.b3a", "silent.b3a"] {
        std::fs::write(path(name), b"BAE3............").unwrap();
    }
    assert!(FileAudio::open(&sound).is_err());
    let reader = Arc::new(Reader(AtomicUsize::new(0)));
    MediaFormats::install_readers(vec![reader.clone()]);

    let wav = path("built-in.wav");
    // Mono 8 kHz, two signed 16-bit samples.
    std::fs::write(
        &wav,
        b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\
          \x02\0\x10\0data\x04\0\0\0\0\x40\0\xc0",
    )
    .unwrap();
    assert_eq!(FileAudio::open(&wav).unwrap().info().sample_rate, 8_000);
    assert!(FileAudio::open(&path("other.b4a")).is_err());
    assert!(FileAudio::open(&path("missing.b3a")).is_err());
    assert_eq!(reader.0.load(Ordering::Relaxed), 0);
    let mut audio = FileAudio::open(&sound).unwrap();
    assert_eq!(audio.info().sample_rate, 48_000);
    assert_eq!(audio.read(2, 5).unwrap().samples, [0.75, 0.]);
    assert_eq!(audio.read(0, 2).unwrap().samples, [0.25, 0., 0., -0.5]);
    assert!(audio.read(3, 5).unwrap().samples.is_empty());
    assert_eq!(reader.0.load(Ordering::Relaxed), 1);
    assert!(FileAudio::open(&path("silent.b3a")).is_err());
    let err = FileAudio::open(&path("broken.b3a")).unwrap_err();
    assert!(err.to_string().contains("broken pulse"));
    assert_eq!(reader.0.load(Ordering::Relaxed), 3);
}
