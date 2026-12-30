use bae_media::{pcm::Pcm,wav::SoundWriter};
#[test]
fn mp3_attributes() {
    let dir=tempfile::tempdir().unwrap();
    let mode=std::env::var("MF_MODE").unwrap();
    for ch in [1,2] {
        for (rate,k) in [(48000,"320"),(44100,"128")] {
            let path=dir.path().join(format!("{rate}-{ch}.mp3"));
            let result=SoundWriter::create(&path,"mp3",rate,ch,Pcm::Int16,Some(k)).and_then(|mut w| {
                w.write_interleaved(&[0.125,-0.125].repeat(4608))?;
                w.finish()
            });
            eprintln!("MP3 {mode} {rate} {k} {ch}ch {result:?}");
        }
    }
}
