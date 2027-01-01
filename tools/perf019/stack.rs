//! Timing harness limited to this run. Measure stacked effects without changing export preparation.
mod takes_memory;
use bae_model::{FrameRate, PrimPath, Stage, Time};
use bae_plugin::Notices;
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::fixture::SceneBuilder;
use bae_render::{
    AnimEvaluator, CompEvaluator, RenderComp, RenderEffect, RenderError, RenderPurpose,
    RenderRequest, Renderer,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;
use takes_memory::Installed;
struct Meter {
    eval: AnimEvaluator,
    layer: PrimPath,
    chain: Vec<RenderEffect>,
    work: Arc<[AtomicU64; 4]>,
    index: usize,
}
fn evaluator() -> AnimEvaluator {
    AnimEvaluator::new(None).with_purpose(RenderPurpose::Final)
}
impl CompEvaluator for Meter {
    fn worker(&self) -> Option<Box<dyn CompEvaluator + Send>> {
        Some(Box::new(Self {
            eval: evaluator(),
            layer: self.layer.clone(),
            chain: self.chain.clone(),
            work: self.work.clone(),
            index: 2,
        }))
    }
    fn evaluate(
        &mut self,
        stage: &Stage,
        path: &PrimPath,
        time: Time,
    ) -> Result<RenderComp, RenderError> {
        let start = Instant::now();
        let mut c = self.eval.evaluate(stage, path, time)?;
        let i = c.layers.iter().position(|l| l.path == self.layer).unwrap();
        let mut l = c.layers.remove(i);
        l.adjustment = true;
        l.effects.clone_from(&self.chain);
        c.layers.insert(0, l);
        self.work[self.index].fetch_add(1, Relaxed);
        self.work[self.index + 1].fetch_add(start.elapsed().as_micros() as u64, Relaxed);
        Ok(c)
    }
}
#[test]
fn export_stack() {
    let gpu = bae_gpu::testing::shared_context().expect("a rendering device");
    let rate = FrameRate::FPS_24;
    let notices = Notices::default();
    let profile = std::env::var("PROFILE_3207").unwrap();
    let runners = match profile.as_str() {
        "big" => "5",
        "integrated" => "2",
        _ => "3",
    };
    let installed = Installed::new(
        &[("BAE_AEX_RUNNERS", runners), ("BAE_AEX_FREE", "16000")],
        &notices,
    );
    let mut scene = SceneBuilder::new();
    let comp = scene
        .comp("Stack", 128, 128, rate, Time::from_seconds(5.))
        .unwrap();
    for i in 0..150 {
        let l = scene
            .solid_layer(
                &comp,
                &format!("l{i}"),
                [0.8, 0.5, 0.1, 1.],
                [7, 9],
                [(i % 15) as f64 * 8., (i / 15) as f64 * 12.],
            )
            .unwrap();
        scene
            .expression(&l, "transform:rotation", "time * 301 + 13")
            .unwrap();
        scene
            .expression(&l, "transform:opacity", "25 + time * 10")
            .unwrap();
    }
    let layer = scene
        .solid_layer(&comp, "adjust", [0.1, 0.6, 0.2, 1.], [128, 128], [0., 0.])
        .unwrap();
    let mut chain: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|name| {
            let mut e = installed.taking(1);
            e.path = PrimPath::new(&format!("{}/effects/{name}", layer.as_str())).unwrap();
            e
        })
        .collect();
    if profile == "plain" {
        chain.clear();
    }
    let work = Arc::new(std::array::from_fn(|_| AtomicU64::new(0)));
    let mut meter = Meter {
        eval: evaluator(),
        layer,
        chain,
        work: work.clone(),
        index: 0,
    };
    let times: Vec<_> = (0..120).map(|i| (Some(i), rate.frame_to_time(i))).collect();
    let mut renderer = Renderer::new(gpu.clone());
    renderer.sync_effects(&installed.registries.effects);
    let dir = tempfile::tempdir().unwrap();
    let mut settings = ExportSettings::new(ExportFormat::Png, dir.path().join("stack-####.png"));
    settings.frames_in_flight = 3;
    let job = ExportJob {
        stage: scene.stage(),
        comp: &comp,
        times: &times,
        rate,
        request: &RenderRequest {
            purpose: RenderPurpose::Final,
            ..Default::default()
        },
        settings: &settings,
        encoders: None,
        preview: None,
    };
    let mut frames = Vec::new();
    let start = Instant::now();
    let report = export_frames(&mut renderer, &mut meter, &job, None, &mut |f| {
        frames.push((
            f.index,
            start.elapsed().as_micros(),
            f.eval.as_micros(),
            f.render.as_micros(),
            work[0].load(Relaxed),
            work[1].load(Relaxed),
        ));
    })
    .unwrap();
    let end = start.elapsed().as_micros();
    let log = installed.drew();
    println!(
        "SUMMARY {end} {:?} {} {} {:?}",
        work,
        log.len(),
        log.iter().collect::<std::collections::BTreeSet<_>>().len(),
        std::thread::available_parallelism()
    );
    for (n, t, e, r, c, h) in frames {
        println!("FRAME {n} {t} {e} {r} {c} {h}");
    }
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let mut paths = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    paths.sort();
    assert_eq!(paths.len(), times.len());
    let mut first = None;
    let tag = std::env::var("BAE_CHECK_BUILD").unwrap();
    for (i, p) in paths.iter().enumerate() {
        let rgba = bae_render::png_out::read_rgba8(p).unwrap().2;
        if i == 0 {
            first = Some(rgba.clone());
        }
        if i == 100 {
            assert_ne!(first.as_ref() == Some(&rgba), true);
        }
        let orig = std::env::temp_dir().join(format!("stack-ref-{profile}-{i}.raw"));
        if tag == "base" {
            std::fs::write(orig, &rgba).unwrap();
        } else {
            assert!(std::fs::read(orig).unwrap() == rgba, "frame {i}");
        }
    }
    if profile == "plain" {
        assert!(log.is_empty());
    } else {
        assert!(log.len() >= 240, "missing draws");
    }
}
