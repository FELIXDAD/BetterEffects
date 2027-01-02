//! OpenFX helper. One loaded bundle per process, one instance per effect Prim.
mod native;
mod pixels;

use bae_aex_host::ipc::{FrameLayout, LayerTime, PreRendered, Rect};
use bae_ipc::{protocol_output, read_message, shm::Mapping, write_message};
use bae_ofx_host::{Reply, Request, Sample};
use native::{Bundle, Module, Plan};
use pixels::Image;
use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};

fn sample(q: &Sample, flag: Option<&AtomicU8>) -> Result<native::Sample, String> {
    let f = &q.frame;
    let [x, y, right, bottom] = f.layer.bounds;
    if q.at.step <= 0 || q.at.scale == 0 || f.scale <= 0. || f.layer.pixel_aspect <= 0. {
        return Err("Invalid frame geometry".into());
    }
    let rate = f64::from(q.at.scale) / f64::from(q.at.step);
    Ok(native::Sample {
        time: f64::from(q.at.time) / f64::from(q.at.step),
        rate,
        duration: (f.layer.duration * rate).max(1.),
        scale: f.scale,
        par: f.layer.pixel_aspect,
        width: if right > x {
            (right - x).round() as i32
        } else {
            (f64::from(f.width) / f.scale).round() as i32
        },
        height: if bottom > y {
            (bottom - y).round() as i32
        } else {
            (f64::from(f.height) / f.scale).round() as i32
        },
        cancel: flag.map_or(std::ptr::null(), |a| a.as_ptr()),
    })
}

fn bounds(module: &mut Module, q: &Sample) -> Result<Reply, String> {
    let s = sample(q, None)?;
    let f = q.frame;
    let [x, y] = f.origin;
    let rect = [x, y, x + f.width as i32, y + f.height as i32];
    let mut plan = Plan {
        rect,
        roi: rect,
        count: 0,
        ports: [0; 256],
        frames: [0.; 256],
    };
    module.prepare(q.instance, &s, &q.values, Some(&mut plan))?;
    let rect = |[left, top, right, bottom]| Rect {
        left,
        top,
        right,
        bottom,
    };
    let times = (0..plan.count as usize)
        .map(|i| {
            (
                plan.ports[i],
                LayerTime {
                    time: (plan.frames[i] * f64::from(q.at.step)).round() as i32,
                    scale: q.at.scale,
                },
            )
        })
        .collect();
    Ok(Reply::Bounds(PreRendered {
        bounds: rect(plan.rect),
        input: Some(rect(plan.roi)),
        times,
        renders: vec![],
        values_at: vec![],
        moments_at: vec![],
        mixed: None,
        varies: Some(true),
        whole: true,
    }))
}

fn render(module: &mut Module, q: &Sample, map: &mut [u8]) -> Result<Reply, String> {
    let f = q.frame;
    let layout = FrameLayout::new(&f, &q.others);
    if map.len() < layout.len {
        return Err("Short frame mapping".into());
    }
    let (end, bytes) = map.split_last_mut().unwrap();
    // SAFETY: outside the pixel regions, kept alive by map until the synchronous render returns.
    let flag = q.cancellable.then(|| unsafe { AtomicU8::from_ptr(end) });
    let s = sample(q, flag)?;
    let id = q.instance;
    module.prepare(id, &s, &q.values, None)?;
    let mut frames = Vec::new();
    let mut add =
        |port, time, origin, size: [u32; 2], range: std::ops::Range<usize>| -> Result<(), String> {
            let channels = module.channels(id, port);
            if channels != 0 && !size.contains(&0) {
                let mut image = Image::new(module.depth(), channels, port, time, origin, size)?;
                image.transfer(&mut bytes[range], f.depth, false);
                frames.push(image);
            }
            Ok(())
        };
    add(0, s.time, f.origin, [f.width, f.height], layout.input)?;
    for (o, range) in q.others.iter().zip(layout.others) {
        add(
            o.param,
            o.at.seconds() * s.rate,
            o.origin,
            [o.width, o.height],
            range,
        )?;
    }
    let r = f.output;
    frames.push(Image::new(
        module.depth(),
        module.channels(id, u32::MAX),
        u32::MAX,
        s.time,
        [r.left, r.top],
        [r.width(), r.height()],
    )?);
    let planes: Vec<_> = frames.iter().map(|f| f.plane).collect();
    let status = module.render(id, &planes);
    if flag.is_some_and(|f| f.load(Ordering::Relaxed) != 0) {
        return Ok(Reply::Cancelled);
    }
    status?;
    frames
        .last_mut()
        .unwrap()
        .transfer(&mut bytes[layout.output], f.depth, true);
    Ok(Reply::Rendered)
}

#[derive(Default)]
struct State {
    module: Option<Module>,
    map: Option<Mapping>,
}
impl State {
    fn serve(&mut self, request: Request) -> Result<Reply, String> {
        let mut module = || {
            self.module
                .as_mut()
                .ok_or("No OpenFX module loaded".to_owned())
        };
        match request {
            Request::Describe { plugin } => {
                let bundle = Rc::new(Bundle::open(&plugin)?);
                Ok(Reply::Described(
                    (0..bundle.count).map(|i| bundle.load(i)?.info()).collect(),
                ))
            }
            Request::Load { plugin, effect } => {
                let m = Rc::new(Bundle::open(&plugin)?).load(effect)?;
                let info = m.info()?;
                self.module = Some(m);
                Ok(Reply::Loaded(Box::new(info)))
            }
            Request::Bounds(q) => bounds(module()?, &q),
            Request::Render(q) => {
                if let Some(spec) = &q.shm {
                    self.map = Some(spec.open().map_err(|e| e.to_string())?)
                }
                render(module()?, &q, self.map.as_mut().ok_or("No frame mapping")?)
            }
            Request::Forget { instance } => {
                module()?.forget(instance);
                Ok(Reply::Done)
            }
            Request::Unmap => {
                self.map = None;
                Ok(Reply::Done)
            }
        }
    }
}

fn main() -> io::Result<()> {
    let mut output = protocol_output()?;
    // A buffered reader would swallow the SCM_RIGHTS marker after the request.
    #[cfg(unix)]
    let mut input = {
        use std::os::fd::AsFd;
        std::fs::File::from(io::stdin().as_fd().try_clone_to_owned()?)
    };
    #[cfg(windows)]
    let mut input = io::stdin().lock();
    let mut state = State::default();
    while let Ok(bytes) = read_message(&mut input) {
        let q = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        let reply = state.serve(q).unwrap_or_else(Reply::Failed);
        write_message(&mut output, &reply)?;
    }
    Ok(())
}
