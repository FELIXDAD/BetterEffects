//! (Only for looking: not in the pull request.)
use bae_model::TextDocument;
use bae_text::{FontSystem, layout_text, render::preview_image};
#[test]
fn picture() {
    let mut fonts = FontSystem::new();
    for font in ["Skia-Regular", "Skia_2.700wght_1.000wdth", "Skia_0.500wght_1.000wdth", "PingFangSC-Regular"] {
        let mut doc = TextDocument::new("Variable 字体", "Skia-Regular", 80.);
        doc.edit_styles(0..11, |s| s.font = font.into());
        let (_, image) = preview_image(&layout_text(&mut fonts, &doc), 1.).unwrap();
        let mut out = format!("P5\n{} {}\n255\n", image.width(), image.height()).into_bytes();
        out.extend(image.data_as_u8_slice().chunks(4).map(|p| p[3]));
        std::fs::write(format!("{}/{font}.pgm", std::env::var("OUT").unwrap()), out).unwrap();
    }
}
