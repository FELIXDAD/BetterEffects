use bae_app::AppBuilder;
use bae_media::{FrameCache, MediaFormats, MediaLibrary};
use bae_model::{EffectDef, Stage, Time, Value};
use bae_render::{AnimEvaluator, CompEvaluator, Effect, OutputAlpha, RenderRequest, Renderer};
use std::sync::Arc;
use std::path::PathBuf;
#[test]
fn render_weather() {
    let dir = PathBuf::from(std::env::var("EXAMPLES").unwrap());
    let out = PathBuf::from(std::env::var("OUTPUT").unwrap());
    let mut app=AppBuilder::new();
    app.add_module(bae_effects::EffectsModule);
    let app=app.build();
    let defs=app.get_registry::<EffectDef>().unwrap();
    let effects=app.get_registry::<dyn Effect>().unwrap();
    let gpu=bae_gpu::testing::shared_context().unwrap();
    let library=Arc::new(MediaLibrary::new(MediaFormats::builtin(),Arc::new(FrameCache::new(1<<24))));

    for (group,n,stride,offset) in [("CC Rainfall",116,32,16),("CC Snowfall",158,32,16),("Remove Grain",146,24,24)] {
      for start in (0..n).step_by(stride as usize) {
      let path=dir.join(group).join(format!("part{}/test.aep",start/stride*offset));
      let doc=bae_interop_ae::read_project(&path).unwrap();
      let mut stage=Stage::new();
      let report=bae_interop_ae::open_document_into(&doc,&path,&mut stage,&|s|defs.get(s).map(|d| (*d).clone())).unwrap();
      let comp=report.comps.iter().find(|c|stage.prim(c).and_then(|v|v.value("name").cloned())==Some(Value::String("Cases".into()))).unwrap();
      let mut eval=AnimEvaluator::new(None);
      let mut renderer=Renderer::new(gpu.clone());
      renderer.sync_effects(&effects);
      renderer.set_media_library(library.clone());
      for j in 0..(n-start).min(stride) {
        let rc=eval.evaluate(&stage,comp,Time::from_seconds(j as f64/25.)).unwrap();
        let mut frames=bae_render::eval::EvaluatorFrames { stage:&stage, evaluator:&mut eval };
        let frame=renderer.render_frame_with(&rc,&RenderRequest { purpose: bae_render::RenderPurpose::Final, ..RenderRequest::full() },Some(&mut frames)).unwrap();
        let data=renderer.read_rgba8(&frame,OutputAlpha::Premultiplied).unwrap();
        let mut pixels=Vec::<u8>::new();
        for y in 0..360 {for x in 0..640 { let px=data.pixel(x,y); pixels.extend_from_slice(&px[..4]); }}
        let f=std::fs::File::create(out.join(format!("{group}-{}.png",start+j))).unwrap();
        let mut enc=png::Encoder::new(std::io::BufWriter::new(f),640,360);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&pixels).unwrap();
      }
      }
    }
}
