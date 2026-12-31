//! Two instances of one installed plugin, from two independent renderers.
mod takes_memory;
use RenderPurpose::{Final, Preview};
use bae_gpu::GpuContext;
use bae_model::{FrameRate, PrimPath, Stage, Time};
use bae_plugin::Notices;
use bae_render::export::{ExportFormat, ExportJob, ExportSettings, export_frames};
use bae_render::fixture::SceneBuilder;
use bae_render::graph::CompFrames;
use bae_render::{
    CompEvaluator, LayerCache, LayerContent, RenderComp, RenderEffect, RenderError, RenderLayer,
    RenderPurpose, RenderRequest, Renderer, RendererConfig,
};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};
use takes_memory::Installed;
type Color = [f32; 4];
const COLORS: [Color; 6] = [
    [1., 0., 0., 1.],
    [0., 1., 0., 1.],
    [0., 0., 1., 1.],
    [1., 1., 0., 1.],
    [0., 1., 1., 1.],
    [1., 0., 1., 1.],
];
const RATE: FrameRate = FrameRate::FPS_24;
const N: usize = 24;
fn path(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}
#[derive(Clone)]
struct Track {
    root: PrimPath,
    template: RenderEffect,
    offset: usize,
    next: Vec<Time>,
}
impl Track {
    fn at(&self, time: Time) -> RenderComp {
        let mut c = RenderComp::new(self.root.clone(), 64, 64);
        c.time = time;
        c.frame_rate = RATE;
        let i = (time.as_seconds() * 24.).round() as usize;
        let color = COLORS[(i + self.offset) % 6];
        let key = format!("{}/layers/test", self.root.as_str());
        let mut l = RenderLayer::new(
            path(&key),
            LayerContent::Solid {
                color,
                width: 64,
                height: 64,
            },
        );
        // The source advances with the composition. Every six frames
        // change the slider too, so no complete input repeats in the run.
        l.time = time;
        l.duration = Time::from_seconds(2.);
        l.out_point = l.duration;
        for name in ["a", "b"] {
            let mut effect = self.template.clone();
            effect.params[0].1 = bae_model::Value::Int(1 + (i / 6) as i64);
            effect.path = path(&format!("{key}/effects/{name}"));
            l.effects.push(effect);
        }
        c.layers.push(l);
        c
    }
}
impl CompEvaluator for Track {
    fn evaluate(
        &mut self,
        _: &Stage,
        comp: &PrimPath,
        time: Time,
    ) -> Result<RenderComp, RenderError> {
        assert_eq!(&self.root, comp);
        Ok(self.at(time))
    }
}
impl CompFrames for Track {
    fn comp_at(&mut self, comp: &PrimPath, time: Time) -> Result<Option<RenderComp>, RenderError> {
        assert_eq!(comp, &self.root);
        Ok(Some(self.at(time)))
    }
    fn next_times(&self) -> &[Time] {
        &self.next
    }
}
fn raw(
    gpu: &Arc<GpuContext>,
    r: &mut Renderer,
    t: &mut Track,
    p: RenderPurpose,
    i: usize,
) -> usize {
    let c = t.at(RATE.frame_to_time(i as i64));
    let frame = r
        .render_frame_with(
            &c,
            &RenderRequest {
                purpose: p,
                ..Default::default()
            },
            Some(t),
        )
        .unwrap();
    assert!(
        frame.effect_failures.is_empty() && !frame.incomplete,
        "{p:?} frame {i} {:?}",
        frame.effect_failures
    );
    let pixels = bae_render::testing::read_pixels(gpu, &frame.image).unwrap();
    assert_eq!(pixels.len(), 4096);
    let want = COLORS[(t.offset + i) % 6];
    let wrong = pixels.iter().filter(|&&px| px != want).count();
    if wrong > 0 {
        eprintln!(
            "MISMATCH {p:?} {i} expected={want:?} actual={:?} count={wrong}",
            pixels[0]
        );
    }
    wrong
}
fn render(
    gpu: &Arc<GpuContext>,
    plugin: &Installed,
    p: RenderPurpose,
    cache: LayerCache,
) -> Renderer {
    let mut r = Renderer::with_config(
        gpu.clone(),
        RendererConfig {
            frame_cache_bytes: 0,
            batch: p == Final,
            ..Default::default()
        },
    );
    r.set_layer_cache(Some(cache));
    r.sync_effects(&plugin.registries.effects);
    r
}
fn handoff(gpu: &Arc<GpuContext>, plugin: &Installed) {
    let gate = std::path::PathBuf::from(std::env::var_os("GATE_DIR").unwrap());
    let mut total = 0;
    for (n, (p, q)) in [(Final, Preview), (Preview, Final), (Preview, Preview)]
        .into_iter()
        .cycle()
        .take(6)
        .enumerate()
    {
        let offset = if n < 3 { 0 } else { (n - 3) * 2 };
        let cache = LayerCache::private(4 << 20);
        for f in ["ready", "written"] {
            let _ = std::fs::remove_file(gate.join(f));
        }
        let make = |purpose, offset| {
            let mut t = Track {
                root: path("/comps/Main"),
                template: plugin.taking(1),
                offset,
                next: vec![],
            };
            let mut r = render(gpu, plugin, purpose, cache.clone());
            raw(gpu, &mut r, &mut t, purpose, 0)
        };
        let calls = plugin.drew().len();
        let (a, b) = std::thread::scope(|s| {
            let first = std::thread::Builder::new()
                .name("first".into())
                .spawn_scoped(s, || make(p, offset))
                .unwrap();
            let start = Instant::now();
            while !gate.join("ready").exists() {
                assert!(
                    start.elapsed() < Duration::from_secs(15) && !first.is_finished(),
                    "did not reach first handoff"
                );
                std::thread::sleep(Duration::from_micros(100));
            }
            let second = std::thread::Builder::new()
                .name("second".into())
                .spawn_scoped(s, || make(q, offset + 1))
                .unwrap();
            (first.join().unwrap(), second.join().unwrap())
        });
        assert!(gate.join("written").exists());
        let count = plugin.drew().len() - calls;
        eprintln!(
            "PAIR {n} {p:?} {q:?} colors={offset}/{} wrong={a}/{b} calls={count}",
            offset + 1
        );
        assert_eq!(count, 4);
        total += a + b;
    }
    let draws = plugin.drew();
    let ids = draws.iter().collect::<std::collections::BTreeSet<_>>();
    println!(
        "HANDOFF wrong={total} images=12 pixels=49152 calls={} pids={ids:?}",
        draws.len()
    );
    assert_eq!(ids.len(), 1);
    assert_eq!(total, 0, "output changed before readback");
}
fn overlap(gpu: &Arc<GpuContext>, plugin: &Installed) {
    let mut scene = SceneBuilder::new();
    let comp = scene
        .comp("Export", 64, 64, RATE, Time::from_seconds(2.))
        .unwrap();
    let mut t = Track {
        root: comp.clone(),
        template: plugin.taking(1),
        offset: 0,
        next: vec![],
    };
    let mut view = Track {
        root: path("/comps/Preview"),
        offset: 3,
        ..t.clone()
    };
    let times: Vec<_> = (0..N as i64)
        .map(|i| (Some(i), RATE.frame_to_time(i)))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let mut settings = ExportSettings::new(ExportFormat::Png, dir.path().join("stack-####.png"));
    settings.frames_in_flight = 3;
    let job = ExportJob {
        stage: scene.stage(),
        comp: &comp,
        times: &times,
        rate: RATE,
        request: &RenderRequest {
            purpose: Final,
            ..Default::default()
        },
        settings: &settings,
        encoders: None,
        preview: None,
    };
    let cache = LayerCache::private(4 << 20);
    let mut r = render(gpu, plugin, Final, cache.clone());
    let ready = Barrier::new(2);
    let mut export = vec![];
    let begin = Instant::now();
    let (screen, wrong) = std::thread::scope(|s| {
        let v = std::thread::Builder::new()
            .name("viewer".into())
            .spawn_scoped(s, || {
                let mut preview = render(gpu, plugin, Preview, cache.clone());
                preview.set_continuous_preview(true);
                let mut wrong = 0;
                let mut screen = vec![];
                ready.wait();
                for i in 0..N {
                    view.next = ((i + 1)..N.min(i + 4))
                        .map(|j| RATE.frame_to_time(j as i64))
                        .collect();
                    wrong += raw(gpu, &mut preview, &mut view, Preview, i);
                    screen.push(begin.elapsed().as_millis());
                }
                (screen, wrong)
            })
            .unwrap();
        ready.wait();
        let report = export_frames(&mut r, &mut t, &job, None, &mut |_| {
            export.push(begin.elapsed().as_millis())
        })
        .unwrap();
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        v.join().unwrap()
    });
    let mut paths = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    paths.sort();
    assert_eq!(paths.len(), N);
    assert_eq!(export.len(), N);
    let mut diff = 0;
    for (i, p) in paths.iter().enumerate() {
        let data = bae_render::png_out::read_rgba8(p).unwrap().2;
        assert_eq!(data.len(), 4096 * 4);
        let expected = COLORS[i % 6].map(|x| (255. * x) as u8);
        let d = data.chunks_exact(4).filter(|px| **px != expected).count();
        if d > 0 {
            eprintln!(
                "BAD PNG {i} expected={expected:?} actual={:?} wrong={d}",
                &data[0..4]
            );
        }
        diff += d;
    }
    let draws = plugin.drew();
    let ids = draws.iter().collect::<std::collections::BTreeSet<_>>();
    let concurrent = screen
        .iter()
        .filter(|&&ms| ms > export[0] && ms < export[N - 1])
        .count();
    println!(
        "OVERLAP preview_wrong={wrong} png_wrong={diff} images={} pixels={} preview_during_export={concurrent} calls={} pids={ids:?} preview_ms={screen:?} export_ms={export:?}",
        2 * N,
        2 * N * 4096,
        draws.len()
    );
    assert!(concurrent > 0 && ids.len() >= 3 && draws.len() >= 4 * N);
    assert_eq!(wrong + diff, 0);
}
#[test]
fn same_plugin_twice() {
    let single = std::env::var_os("GATE_DIR").is_some();
    let notices = Notices::default();
    let plugin = Installed::new(
        &[
            ("BAE_AEX_RUNNERS", if single { "1" } else { "3" }),
            ("BAE_AEX_FREE", "16000"),
        ],
        &notices,
    );
    let gpu = bae_gpu::testing::shared_context().unwrap();
    if single {
        handoff(&gpu, &plugin)
    } else {
        overlap(&gpu, &plugin)
    }
}
