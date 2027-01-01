//! Bitrate Encoding ▸ CBR on an encoder without a constant bit rate: the
//! movie is written all the same, and the report says that it is VBR.

#![cfg(feature = "media")]

use std::sync::Arc;

use bae_media::{EncodeSettings, Encoder, EncoderFormat, MediaEncoders, MediaError, VideoCodec};
use bae_model::{FrameRate, Time};
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::fixture::SceneBuilder;
use bae_render::{AnimEvaluator, NO_CONSTANT_BIT_RATE, RenderPurpose, RenderRequest, Renderer};

/// An H.264 encoder as on a computer whose encoder varies the rate
/// whatever it is asked.
struct Variable;

impl EncoderFormat for Variable {
    fn id(&self) -> &str {
        "variable"
    }

    fn supports(&self, settings: &EncodeSettings) -> bool {
        settings.codec == VideoCodec::H264
    }

    fn create(&self, settings: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        // Use the portable QuickTime writer so even the stand-in closes a real movie.
        bae_media::mov_animation::AnimationFormat.create(&EncodeSettings {
            codec: VideoCodec::Animation,
            constant_bit_rate: false,
            ..settings.clone()
        })
    }
}

#[test]
fn a_movie_that_could_not_be_cbr_says_so() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let rate = FrameRate::FPS_24;
    let mut scene = SceneBuilder::new();
    let comp = scene
        .comp("main", 64, 36, rate, Time::from_seconds(1.0))
        .unwrap();
    scene
        .solid_layer(&comp, "grey", [0.5, 0.5, 0.5, 1.0], [64, 36], [0.0, 0.0])
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let times: Vec<_> = (0..2).map(|f| (Some(f), rate.frame_to_time(f))).collect();
    let mut renderer = Renderer::new(gpu);
    let encoders = MediaEncoders::from_formats([Arc::new(Variable) as Arc<dyn EncoderFormat>]);
    for constant in [true, false] {
        let mut settings = ExportSettings::new(ExportFormat::H264, dir.path().join("a.mp4"));
        settings.bit_rate = Some(4_000_000);
        settings.constant_bit_rate = constant;
        let report = export_frames(
            &mut renderer,
            &mut AnimEvaluator::new(None),
            &ExportJob {
                stage: scene.stage(),
                comp: &comp,
                times: &times,
                rate,
                request: &RenderRequest {
                    purpose: RenderPurpose::Final,
                    ..Default::default()
                },
                settings: &settings,
                encoders: Some(&encoders),
                preview: None,
            },
            None,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(report.frames.len(), 2);
        // Asked for and not there: said. VBR asked for: nothing to say.
        assert_eq!(report.no_constant_bit_rate, constant);
        assert_eq!(
            report.warnings.iter().any(|w| w == NO_CONSTANT_BIT_RATE),
            constant,
            "{:?}",
            report.warnings
        );
    }
}
