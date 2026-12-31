use bae_interop_psd::{decode, decode_shown, format::PsdFile};
use bae_model::psd::{LayerImage, LayerKey, PixelMask};
use std::path::PathBuf;
#[test]
fn capture_generated_sources() {
    let dir = PathBuf::from(std::env::var("OUTPUT").unwrap());
    for name in ["Gradient", "Shift", "Curve"] {
        let file = PsdFile::from_bytes(
            &std::fs::read(dir.parent().unwrap().join(format!("{name}.psd"))).unwrap(),
        )
        .unwrap();
        for (index, layer) in [
            (12, "Pixels"),
            (13, "Vector"),
            (14, "PlainFill"),
            (15, "LiveVector"),
        ] {
            for (canvas, mode) in [(true, "full"), (false, "crop")] {
                let sel = Some(LayerImage {
                    key: LayerKey::Id(index),
                    mask: PixelMask::AfterEffects,
                    canvas,
                });
                let img = decode(&file, sel).unwrap();
                let (shown, offset) = decode_shown(&file, sel).unwrap();
                println!(
                    "{name} {mode} {layer}: {}x{}, shown {}x{} at {offset:?}",
                    img.width, img.height, shown.width, shown.height
                );
                let mut out = vec![0u8; 256 * 128 * 4];
                let w = img.width as usize;
                let h = img.height as usize;
                for (i, pixel) in img.rgba.iter().enumerate() {
                    let j = 4 * ((i / w + (128 - h) / 2) * 256 + i % w + (256 - w) / 2);
                    out[j..j + 4].copy_from_slice(&pixel.map(|v| (v * 255.).round() as u8));
                }
                std::fs::write(dir.join(format!("{name}-{mode}-{layer}.rgba")), out).unwrap();
            }
        }
    }
}
