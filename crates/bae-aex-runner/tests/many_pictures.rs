//! A frame that reads many others, as a simulation that starts late: they are drawn some at a
//! time (`bae_aex::gather`), the plug-in gets the same as if they were all there, and nothing
//! of them stays. With a plug-in of BAE's own (`examples/reads_frames.rs`).

mod install;

use std::path::Path;
use std::sync::Arc;

use bae_aex::catalog::{CacheFile, register_installed};
use bae_gpu::GpuContext;
use bae_model::{PrimPath, Time, Value};
use bae_plugin::{AppEffectRegistries, Notices};
use bae_render::graph::CompFrames;
use bae_render::{
    EffectParams, IRect, LayerContent, RenderComp, RenderEffect, RenderError, RenderLayer,
    RenderRequest, Renderer,
};

const PLUGIN: &str = "BAE Reads Frames";
const SIZE: [u32; 2] = [96, 64];

fn time(n: u32) -> Time {
    Time::from_seconds(f64::from(n) / 30.0)
}

fn frame_of(time: Time) -> u32 {
    (time.as_seconds() * 30.0).round() as u32
}

fn path(name: &str) -> PrimPath {
    PrimPath::new(&format!("/comp/layers/{name}")).unwrap()
}

/// What the comp is at every frame.
#[derive(Clone)]
struct Film {
    effect: RenderEffect,
    /// This frame of it is another one.
    changed: Option<u32>,
    /// How large its layer is.
    size: [u32; 2],
}

impl Film {
    fn solid(name: &str, color: [f32; 4], [width, height]: [u32; 2], x: f64) -> RenderLayer {
        let content = LayerContent::Solid {
            color,
            width,
            height,
        };
        let mut layer = RenderLayer::new(path(name), content);
        layer.transform.translation.x = x;
        layer
    }

    /// A block that is somewhere else in every frame, on another colour.
    fn moving(&self, name: &str, n: u32, size: [u32; 2]) -> RenderLayer {
        let v = |k: u32| ((n * k) % 17) as f32 / 16.0;
        let mut comp = RenderComp::new(path(&format!("{name}_in")), size[0], size[1]);
        let back = [v(3), v(5), v(7), 1.0];
        let block = [size[0] / 4, size[1]];
        comp.layers = vec![
            Self::solid("back", back, size, 0.0),
            Self::solid("block", [1.0, 0.4, 0.2, 1.0], block, f64::from(n % 60)),
        ];
        RenderLayer::new(path(name), LayerContent::Comp(Arc::new(comp)))
    }

    fn at(&self, time: Time) -> RenderComp {
        let n = frame_of(time);
        let shown = n + if self.changed == Some(n) { 1 } else { 0 };
        let mut own = self.moving("own", shown, self.size);
        own.effects = vec![self.effect.clone()];
        let mut layers = vec![Self::solid("still", [0.3, 0.6, 0.9, 1.0], [160, 90], 4.0)];
        // It starts later, and is larger than the first ones that are drawn.
        if n >= 4 {
            layers.push(self.moving("late", n, [200, 120]));
        }
        layers.push(own);
        let mut comp = RenderComp::new(PrimPath::new("/comp").unwrap(), SIZE[0], SIZE[1]);
        (comp.layers, comp.time) = (layers, time);
        comp
    }
}

impl CompFrames for Film {
    fn comp_at(&mut self, _: &PrimPath, time: Time) -> Result<Option<RenderComp>, RenderError> {
        Ok(Some(self.at(time)))
    }
}

/// Frame `n`, its pictures drawn `at_once`, and the most memory of its textures.
fn draw(
    gpu: &Arc<GpuContext>,
    registries: &AppEffectRegistries,
    film: &Film,
    n: u32,
    at_once: usize,
) -> (Vec<u8>, u64) {
    bae_aex::set_pictures_at_once(Some(at_once));
    let mut renderer = Renderer::new(gpu.clone());
    renderer.sync_effects(&registries.effects);
    let (comp, request) = (film.at(time(n)), RenderRequest::default());
    let frame = renderer.render_frame_with(&comp, &request, Some(&mut film.clone()));
    let frame = frame.unwrap();
    let said = (&frame.effect_failures, frame.incomplete);
    assert!(said.0.is_empty() && !said.1, "{said:?}");
    let picture = renderer.read_rgba8(&frame, Default::default());
    (picture.unwrap().data, renderer.pool_stats().most)
}

#[test]
fn a_frame_gets_its_many_pictures_some_at_a_time() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let plugins = folder.path().join("plugins");
    install::install(&plugins, "reads_frames", false);
    let registries = AppEffectRegistries {
        definitions: Arc::new(bae_app::Registry::default()),
        effects: Arc::new(bae_app::Registry::default()),
    };
    let notices = Notices::default();
    let done = register_installed(
        &registries,
        &notices,
        Path::new(install::RUNNER),
        &CacheFile::new(folder.path().join("cache.json")),
        std::slice::from_ref(&plugins),
        bae_app::PendingRegistrations::start().1,
        false,
    );
    assert_eq!(done.effects, 1, "{:?}", done.problems);
    let id = bae_render::effect::registry_id(PLUGIN);
    let definition = registries.definitions.get(&id).unwrap();
    let film = |layers: [Option<&str>; 2]| {
        let shows = |(n, layer): (usize, Option<&str>)| {
            Some((definition.params[n].id, Value::PrimRef(path(layer?))))
        };
        Film {
            effect: RenderEffect {
                path: path("own/effects/reads"),
                effect: PLUGIN.into(),
                enabled: true,
                params: layers.into_iter().enumerate().filter_map(shows).collect(),
            },
            changed: None,
            size: SIZE,
        }
    };

    let mut seen = Vec::new();
    for layers in [
        [None, None],
        // One layer that stands still is its picture at all times, for both parameters.
        [Some("still"), Some("still")],
        [Some("late"), Some("still")],
        [Some("late"), Some("late")],
    ] {
        let film = film(layers);
        let reads = {
            let effect = registries.effects.get(&id).unwrap();
            let params = EffectParams {
                time: time(20),
                comp_time: time(20),
                layer_bounds: IRect::from_size(SIZE[0], SIZE[1]),
                ..EffectParams::new(&film.effect)
            };
            effect.layer_dependencies(&params).len()
        };
        // (Of a layer it is set to, the frame's own time too.)
        let set = layers.iter().flatten().count();
        assert_eq!(reads, 20 + set * 21, "{layers:?}");
        let (all, most) = draw(&gpu, &registries, &film, 20, 0);
        // (96 x 64 pixels are at least so many bytes: all twenty frames before were there.)
        assert!(most > 20 * 96 * 64 * 8, "{layers:?}: {most} bytes");
        for at_once in [1, 3, 8, 64] {
            let (some, takes) = draw(&gpu, &registries, &film, 20, at_once);
            assert!(some == all, "{layers:?}, {at_once} at a time");
            if at_once <= 3 {
                assert!(takes < most / 2, "{layers:?}: {takes} of {most} bytes");
            }
        }
        // (It is seen if one of them is another picture.)
        let changed = Film {
            changed: Some(7),
            ..film
        };
        assert!(draw(&gpu, &registries, &changed, 20, 3).0 != all);
        seen.push(all);
    }
    assert!((1..seen.len()).all(|i| seen[i] != seen[i - 1]));
    // Once more after others, from the memory the runner has now.
    let film = film([Some("late"), Some("still")]);
    assert!(draw(&gpu, &registries, &film, 20, 0).0 == seen[2]);
    assert!(notices.take().is_empty());

    #[cfg(windows)]
    nothing_stays::after_many(|| {
        let large = Film {
            size: [640, 640],
            ..film.clone()
        };
        draw(&gpu, &registries, &large, 30, 8);
    });
}

/// What the memory of a frame is shared by - BAE, the plug-in's process, the graphics card -
/// lets go of it: or a computer runs out of it that has not used it.
#[cfg(windows)]
mod nothing_stays {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetProcessHandleCount, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// Bytes programs can still ask the system for.
    fn left() -> u64 {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: it says how large it is.
        assert_ne!(unsafe { GlobalMemoryStatusEx(&mut status) }, 0);
        status.ullAvailPageFile
    }

    fn handles(pid: u32) -> u32 {
        let mut count = 0;
        // SAFETY: a handle that is closed here, and a number to write into.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            assert!(!process.is_null());
            assert_ne!(GetProcessHandleCount(process, &mut count), 0);
            CloseHandle(process);
        }
        count
    }

    pub fn after_many(mut draw: impl FnMut()) {
        const TIMES: u32 = 12;
        let mut round = || {
            draw();
            let runners = bae_aex::effect::processes();
            assert_eq!(runners.len(), 1, "{runners:?}");
            (left(), handles(std::process::id()), handles(runners[0]))
        };
        for _ in 0..2 {
            round();
        }
        let before = round();
        for _ in 1..TIMES {
            round();
        }
        let after = round();
        println!("bytes left, BAE's handles, the runner's: {before:?}, then {after:?}");
        // (Each frame has 47 MB of the layer and 3 MB of the others. Other programs take some.)
        let gone = before.0.saturating_sub(after.0);
        assert!(gone < 300 << 20, "{} MB are gone", gone >> 20);
        assert!(after.1 < before.1 + TIMES && after.2 < before.2 + TIMES);
    }
}
