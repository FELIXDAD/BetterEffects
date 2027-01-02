//! OpenFX helper. One loaded bundle per process, one instance per effect Prim.
mod catalog;
pub use catalog::catalog;
pub mod gpu;
mod native;
mod pixels;

use bae_aex_host::ipc::{FrameLayout, LayerTime, PreRendered, Rect};
use bae_ipc::shm::Mapping;
use bae_ofx_host::{Reply, Request, Sample};
use native::{Bundle, Module, Plan};
use pixels::Image;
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
        linear: i32::from(f.linear),
        source_depth: match f.depth {
            bae_aex_host::ipc::Depth::Eight => 0,
            bae_aex_host::ipc::Depth::Sixteen => 1,
            bae_aex_host::ipc::Depth::Float => 3,
        },
        edited: 0,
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
    module.prepare(
        q.instance,
        &s,
        &q.values,
        &q.context.animation,
        Some(&mut plan),
    )?;
    let rect = |[left, top, right, bottom]: [i32; 4]| Rect {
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
        values_at: module.asked(q.instance),
        moments_at: vec![],
        mixed: None,
        varies: Some(true),
        whole: true,
    }))
}

fn render(
    module: &mut Module,
    q: &Sample,
    map: &mut [u8],
    mut resident: Option<&mut (dyn gpu::Resident + 'static)>,
) -> Result<Reply, String> {
    let f = q.frame;
    let layout = FrameLayout::new(&f, &q.others).for_transport(q.context.native_rgba);
    if map.len() < layout.len {
        return Err("Short frame mapping".into());
    }
    let (end, bytes) = map.split_last_mut().unwrap();
    // SAFETY: outside the pixel regions, kept alive by map until the synchronous render returns.
    let flag = q.cancellable.then(|| unsafe { AtomicU8::from_ptr(end) });
    let s = sample(q, flag)?;
    let id = q.instance;
    module.prepare(id, &s, &q.values, &q.context.animation, None)?;
    if q.context.native_rgba {
        let status = gpu::render(module, q, &s, &layout, bytes, resident.as_deref_mut());
        if flag.is_some_and(|f| f.load(Ordering::Relaxed) != 0) {
            return Ok(Reply::Cancelled);
        }
        if status? {
            // Matched by FrameHold::native_alpha. Preserve premultiplied and
            // opaque GPU outputs directly in the editor's import pass.
            *bytes.last_mut().unwrap() = module.output_alpha(id) as u8;
            return rendered(module, id);
        }
        // CPU fallback normalizes any output to straight RGBA.
        if let Some(frame) = &resident {
            frame.read(&mut bytes[..layout.output.start])?;
        }
        *bytes.last_mut().unwrap() = 0;
    }
    let mut frames = Vec::new();
    let mut add =
        |port, time, origin, size: [u32; 2], range: std::ops::Range<usize>| -> Result<(), String> {
            let (depth, channels) = module.format(id, port);
            if channels != 0 && !size.contains(&0) {
                let mut image = Image::new(depth, channels, port, time, origin, size)?;
                image.transfer(&mut bytes[range], f.depth, None, q.context.native_rgba);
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
    let (depth, channels) = module.format(id, u32::MAX);
    frames.push(Image::new(
        depth,
        channels,
        u32::MAX,
        s.time,
        [r.left, r.top],
        [r.width(), r.height()],
    )?);
    let planes: Vec<_> = frames.iter().map(|f| f.plane).collect();
    let status = module.render(id, &planes, &s);
    if flag.is_some_and(|f| f.load(Ordering::Relaxed) != 0) {
        return Ok(Reply::Cancelled);
    }
    status?;
    frames.last_mut().unwrap().transfer(
        &mut bytes[layout.output.clone()],
        f.depth,
        Some(module.output_alpha(id)),
        q.context.native_rgba,
    );
    if let Some(frame) = resident {
        frame.write(&bytes[..layout.output.end])?;
    }
    rendered(module, id)
}
fn rendered(module: &Module, id: u64) -> Result<Reply, String> {
    let asked = module.asked(id);
    if asked.is_empty() {
        Ok(Reply::Rendered)
    } else {
        Ok(Reply::RenderedAsking(asked, vec![], vec![]))
    }
}

#[derive(Default)]
pub struct State {
    module: Option<Module>,
    editor: Option<(std::path::PathBuf, u32, Module)>,
    map: Option<Mapping>,
    resident: Option<(u64, Box<dyn gpu::Resident>)>,
}
impl State {
    pub fn serve(&mut self, request: Request) -> Result<Reply, String> {
        let module = self.module.as_mut().ok_or("No OpenFX module loaded");
        match request {
            Request::DeviceFrame(desc) => {
                // SAFETY: the editor duplicates one handle for this request.
                // Consume it even when the device or format is unsupported.
                let file = unsafe { desc.receive() }.map_err(|e| e.to_string())?;
                self.resident = None;
                let frame = gpu::import(module?, desc, file).ok_or("Device import unavailable")?;
                self.resident = Some((desc.bytes, frame));
                Ok(Reply::Done)
            }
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
            Request::Dialog {
                plugin,
                effect,
                dialog,
            } => {
                if self
                    .editor
                    .as_ref()
                    .is_none_or(|(p, i, _)| *p != plugin || *i != effect)
                {
                    let loaded = Rc::new(Bundle::open(&plugin)?).load(effect)?;
                    self.editor = Some((plugin, effect, loaded));
                }
                let result = self.editor.as_mut().unwrap().2.edit(&dialog)?;
                Ok(Reply::Dialog(Box::new(result)))
            }
            Request::Bounds(q) => bounds(module?, &q),
            Request::Render(q) => {
                if let Some(spec) = &q.shm {
                    self.map = Some(spec.open().map_err(|e| e.to_string())?)
                }
                let module = module?;
                let map = self.map.as_mut().ok_or("No frame mapping")?;
                let Some((bytes, frame)) = &mut self.resident else {
                    return render(module, &q, map, None);
                };
                if *bytes != map.len() as u64 || !q.context.native_rgba {
                    return Err("Mismatched device frame".into());
                }
                frame.acquire()?;
                let result = render(module, &q, map, Some(frame.as_mut()));
                frame.release()?;
                result
            }
            Request::Forget { instance } => {
                module?.forget(instance);
                Ok(Reply::Done)
            }
            Request::Unmap => {
                self.resident = None;
                self.map = None;
                Ok(Reply::Done)
            }
        }
    }
}

impl State {
    /// Use the already decoded request in the combined desktop helper.
    pub fn exchange(&mut self, q: bae_aex_host::ipc::Request) -> bae_aex_host::ipc::Reply {
        use bae_aex_host::ipc::{Reply as R, Request as Q};
        let short = match q {
            Q::DeviceFrame(desc) => Request::DeviceFrame(desc),
            Q::Describe { plugin } => Request::Describe { plugin },
            Q::Load { plugin, effect } => Request::Load { plugin, effect },
            Q::Unmap => Request::Unmap,
            Q::Forget { instance } => Request::Forget { instance },
            Q::Dialog {
                plugin,
                effect,
                dialog,
            } => Request::Dialog {
                plugin,
                effect,
                dialog: Box::new(bae_ofx_host::Edit {
                    action: dialog.action,
                    instance: dialog.instance,
                    at: dialog.at,
                    layer: dialog.layer,
                    values: dialog.values,
                    controls: dialog.controls,
                    context: bae_ofx_host::Context {
                        animation: dialog.context.animation,
                        native_rgba: false,
                    },
                }),
            },
            Q::Bounds {
                instance,
                at,
                values,
                frame,
                context,
                ..
            } => Request::Bounds(Sample {
                context: bae_ofx_host::Context {
                    animation: context.animation,
                    native_rgba: context.native_rgba,
                },
                instance,
                at,
                values,
                frame,
                others: vec![],
                shm: None,
                cancellable: false,
            }),
            Q::Render {
                instance,
                at,
                values,
                frame,
                others,
                shm,
                cancellable,
                context,
                ..
            } => Request::Render(Sample {
                context: bae_ofx_host::Context {
                    animation: context.animation,
                    native_rgba: context.native_rgba,
                },
                instance,
                at,
                values,
                frame,
                others,
                shm,
                cancellable,
            }),
            _ => return R::Failed("Unsupported OpenFX request".into()),
        };
        match self.serve(short).unwrap_or_else(Reply::Failed) {
            Reply::Described(infos) => R::Described(infos),
            Reply::Loaded(info) => R::Loaded(*info),
            Reply::Bounds(plan) => R::Bounds(plan),
            Reply::Rendered => R::Rendered,
            Reply::RenderedAsking(a, b, c) => R::RenderedAsking(a, b, c),
            Reply::Done => R::Done,
            Reply::Dialog(result) => R::Dialog(*result),
            Reply::Cancelled => R::Cancelled,
            Reply::Failed(reason) => R::Failed(reason),
        }
    }
}
