//! Bindings private to the helper. No OFX handle ever crosses IPC.
mod animation;
mod draw;
mod edit;
use animation::Track;
use bae_aex_host::caps::EffectCaps;
use bae_aex_host::ipc::EffectInfo;
use bae_aex_host::params::{
    DiskId, ParamDescriptor, ParamKind, ParamName, ParamValue, PopupChoice, validate_param_list,
};
use bae_model::{EffectDef, EffectParamDef, PluginRef, Value};
use bae_ofx_host::{disk_id, identity};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicU8, Ordering};

type Handle = *mut c_void;
type Text = *const c_char;
#[derive(Default)]
#[repr(C)]
struct Description {
    id: Text,
    label: Text,
    context: Text,
    group: Text,
    major: u32,
    minor: u32,
    count: u32,
    depth: i32,
    overlay: i32,
    accelerator: u32,
    cpu: i32,
}
#[derive(Default)]
#[repr(C)]
struct Definition {
    name: Text,
    label: Text,
    kind: Text,
    parent: Text,
    text: Text,
    coord: Text,
    length: usize,
    values: [f64; 4],
    lo: f64,
    hi: f64,
    min: f64,
    max: f64,
    enabled: i32,
    hidden: i32,
    animate: i32,
    width: i32,
    height: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Plane {
    pub port: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub stride: i32,
    pub time: f64,
    pub data: *mut u8,
}
#[repr(C)]
pub struct Sample {
    pub time: f64,
    pub rate: f64,
    pub duration: f64,
    pub scale: f64,
    pub par: f64,
    pub width: i32,
    pub height: i32,
    pub linear: i32,
    pub source_depth: i32,
    pub edited: u32,
    pub cancel: *const u8,
}
#[repr(C)]
struct Input {
    numbers: [f64; 4],
    text: Text,
    length: usize,
    present: i32,
    track: *const c_void,
    times: *const f64,
    nkeys: u32,
}
#[repr(C)]
pub struct Plan {
    pub rect: [i32; 4],
    pub roi: [i32; 4],
    pub count: u32,
    pub ports: [u32; 256],
    pub frames: [f64; 256],
}
unsafe extern "C" {
    fn ofx_host(gpu: u32) -> Handle;
    fn ofx_open(plugin: Handle, path: Text, out: *mut Description) -> Handle;
    fn ofx_close(module: Handle);
    fn ofx_forget(module: Handle, id: u64);
    fn ofx_param(module: Handle, i: u32, out: *mut Definition);
    fn ofx_choice(module: Handle, i: u32, j: i32, key: i32) -> Text;
    fn ofx_reason() -> Text;
    fn ofx_prepare(
        module: Handle,
        id: u64,
        sample: *const Sample,
        values: *const Input,
        plan: *mut Plan,
    ) -> i32;
    fn ofx_output_alpha(module: Handle, id: u64) -> i32;
    fn ofx_channels(module: Handle, id: u64, port: u32, depth: *mut i32) -> i32;
    fn ofx_render(
        module: Handle,
        id: u64,
        planes: *const Plane,
        n: u32,
        cancel: *const u8,
        queue: Handle,
    ) -> i32;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ofx_cancelled(flag: *mut u8) -> i32 {
    // SAFETY: the protocol reserves this byte for concurrent atomic access until the reply.
    unsafe { AtomicU8::from_ptr(flag).load(Ordering::Relaxed) as i32 }
}
fn string(s: Text) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: descriptor strings are terminated and live until the module is dropped.
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}
fn bytes(s: Text, length: usize) -> Vec<u8> {
    if length == 0 || s.is_null() {
        return vec![];
    }
    // SAFETY: updates and descriptors borrow a live std::string and its byte count.
    unsafe { std::slice::from_raw_parts(s.cast(), length) }.to_vec()
}

pub struct Bundle {
    _library: Library,
    entry: unsafe extern "C" fn(i32) -> Handle,
    path: CString,
    pub count: u32,
}
impl Bundle {
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: only the isolated runner loads modules. Function signatures are those in
        // ofxCore.h, and the library is kept alive past the last use of the entry point.
        unsafe {
            let library = Library::new(path).map_err(|e| e.to_string())?;
            let host = ofx_host(crate::gpu::supported());
            if let Ok(set) = library.get::<unsafe extern "C" fn(Handle) -> i32>(b"OfxSetHost\0")
                && set(host) == 1
            {
                return Err("OfxSetHost: plugin declined rimfx".into());
            }
            let count = library
                .get::<unsafe extern "C" fn() -> i32>(b"OfxGetNumberOfPlugins\0")
                .map_err(|e| e.to_string())?();
            if !(1..=4096).contains(&count) {
                return Err(format!("OpenFX returned {count} plugins for rimfx"));
            }
            let entry = *library
                .get::<unsafe extern "C" fn(i32) -> Handle>(b"OfxGetPlugin\0")
                .map_err(|e| e.to_string())?;
            Ok(Self {
                _library: library,
                entry,
                path: name,
                count: count as u32,
            })
        }
    }

    pub fn load(self: &std::rc::Rc<Self>, index: u32) -> Result<Module, String> {
        if index >= self.count {
            return Err("Invalid OpenFX index".into());
        }
        let mut d = Description::default();
        // SAFETY: bounded index and live library, writable description, NUL-terminated path.
        let handle = unsafe { ofx_open((self.entry)(index as i32), self.path.as_ptr(), &mut d) };
        if handle.is_null() {
            // SAFETY: copied immediately from the helper's diagnostic buffer.
            return Err(string(unsafe { ofx_reason() }));
        }
        let m = Module {
            handle,
            _bundle: self.clone(),
            tracks: Default::default(),
            d,
        };
        if m.d.count > 8192 {
            return Err("Too many OpenFX parameters".into());
        }
        Ok(m)
    }
}
pub struct Module {
    handle: Handle,
    _bundle: std::rc::Rc<Bundle>,
    d: Description,
    tracks: std::collections::BTreeMap<u64, Vec<Track>>,
}
impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: the sole owner unloads before releasing the library.
        unsafe { ofx_close(self.handle) }
    }
}

impl Module {
    pub fn forget(&mut self, id: u64) {
        // SAFETY: lookup is by ID in this module.
        unsafe { ofx_forget(self.handle, id) }
        self.tracks.remove(&id);
    }
    fn parameter(&self, i: u32) -> Result<(ParamDescriptor, EffectParamDef), String> {
        let mut p = Definition::default();
        // SAFETY: called only for the range 0..d.count, with a matching output struct.
        unsafe { ofx_param(self.handle, i, &mut p) }
        let name = string(p.name);
        let label = string(p.label);
        let t = string(p.kind);
        let [a, b, c, d] = p.values;
        let kind = match t.as_str() {
            "Integer" => ParamKind::IntSlider {
                valid: (p.lo as i32, p.hi as i32),
                slider: (p.min as i32, p.max as i32),
                default: a as i32,
            },
            "Double" => ParamKind::FloatSlider {
                valid: (p.lo, p.hi),
                slider: (p.min, p.max),
                default: a,
                precision: 3,
                display: Default::default(),
                want_phase: false,
                curve_tolerance: 0.,
            },
            "Boolean" => ParamKind::Checkbox {
                default: a != 0.,
                label: String::new(),
            },
            "Choice" => {
                let mut choices = Vec::new();
                for j in 0..65536 {
                    // SAFETY: out-of-range options return null.
                    let s = unsafe { ofx_choice(self.handle, i, j, 0) };
                    if s.is_null() {
                        break;
                    }
                    choices.push(PopupChoice::Item(string(s)));
                }
                if choices.is_empty() {
                    return Err(format!("{name}: no choices"));
                }
                ParamKind::Popup {
                    choices,
                    default: (a as u32).saturating_add(1),
                }
            }
            "RGB" | "RGBA" => ParamKind::Color {
                default_rgb8: [0; 3],
            },
            "Double2D" | "Integer2D" => ParamKind::Point {
                default_percent: (a * 100., b * 100.),
                restrict_bounds: false,
            },
            "Double3D" | "Integer3D" => ParamKind::Point3D { default: [a, b, c] },
            "Layer" => ParamKind::Layer {
                default_self: false,
            },
            "Group" | "Page" => ParamKind::GroupStart,
            "GroupEnd" => ParamKind::GroupEnd,
            "PushButton" => ParamKind::Button {
                label: label.clone(),
            },
            "Custom" | "String" | "StrChoice" | "Bytes" | "Parametric" => {
                ParamKind::ArbitraryData {
                    arb_type: 0,
                    default_flat: bytes(p.text, p.length),
                }
            }
            _ => return Err(format!("Unsupported OpenFX parameter {t}")),
        };
        let mut desc = ParamDescriptor {
            index: i + 1,
            disk_id: DiskId(disk_id(&name)),
            former_id: None,
            name: ParamName::new(bae_model::effect::ae_name(&label)).map_err(|e| e.to_string())?,
            kind,
            flags: Default::default(),
            ui: Default::default(),
            custom_ui_size: None,
        };
        desc.flags.cannot_time_vary = p.animate == 0;
        desc.flags.supervise = !matches!(t.as_str(), "Group" | "Page" | "GroupEnd" | "Layer");
        if p.height > 0 {
            desc.ui.control = true;
            desc.custom_ui_size = Some((p.width as u16, p.height as u16));
        }
        desc.ui.invisible = p.hidden != 0;
        desc.ui.disabled = p.enabled == 0;
        let mut def = bae_aex_host::model::param_def(&desc).def;
        def.name = label;
        def.match_name = (t != "GroupEnd").then_some(name);
        def.flags.ae_type = None;
        def.flags.relative_default = string(p.coord) == "OfxParamCoordinatesNormalised";
        match t.as_str() {
            "RGB" | "RGBA" => {
                def.default = Some(Value::Color([a, b, c, if t == "RGB" { 1. } else { d }]))
            }
            "Double2D" | "Integer2D" => {
                def.default = Some(Value::Vec2([
                    a,
                    if def.flags.relative_default {
                        1. - b
                    } else {
                        b
                    },
                ]))
            }
            "Double3D" | "Integer3D" => def.default = Some(Value::Vec3([a, b, c])),
            "String" | "StrChoice" => {
                def.kind = bae_model::ParamKind::Text;
                def.default = Some(Value::String(string(p.text)))
            }
            _ => {}
        }
        Ok((desc, def))
    }

    pub fn info(&self) -> Result<EffectInfo, String> {
        let d = &self.d;
        let id = string(d.id);
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid OpenFX identifier".into());
        }
        let name = string(d.label);
        let match_name = identity(&id, d.major, &string(d.context));
        let mut params = Vec::new();
        let mut defs = Vec::new();
        for i in 0..d.count {
            let (desc, def) = self.parameter(i)?;
            params.push(desc);
            defs.push(def);
        }
        validate_param_list(&params).map_err(|e| e.to_string())?;
        let native = EffectDef {
            match_name: match_name.clone(),
            name: name.clone(),
            category: bae_ofx_host::CATEGORY.into(),
            plugin: Some(PluginRef {
                id,
                version: format!("{}.{}", d.major, d.minor),
            }),
            params: defs,
            thread_safe: false,
            gpu: d.accelerator != 0,
        };
        // The viewport and parameter interact callbacks are independent.
        // Parameter UI sizes are carried on individual descriptors.
        let custom_ui = d.overlay != 0;
        Ok(EffectInfo {
            native: Some(Box::new(native)),
            version: None,
            name,
            category: string(d.group),
            match_name,
            params,
            caps: EffectCaps {
                gpu_render_f32: d.accelerator != 0,
                custom_ui,
                smart_render: true,
                deep_color: true,
                float_color: true,
                wide_time_input: true,
                reveals_zero_alpha: true,
                send_update_params_ui: true,
                ..Default::default()
            },
            commands: Vec::new(),
            options_button: None,
            idle: false,
        })
    }

    pub fn asked(&self, id: u64) -> Vec<f64> {
        let mut asked = vec![];
        if let Some(tracks) = self.tracks.get(&id) {
            for track in tracks {
                if let Ok(mut times) = track.asked.lock() {
                    asked.append(&mut times);
                }
            }
        }
        asked.sort_by(f64::total_cmp);
        asked.dedup();
        asked
    }
    pub fn prepare(
        &mut self,
        id: u64,
        sample: &Sample,
        values: &[ParamValue],
        animation: &bae_aex_host::ipc::Animation,
        plan: Option<&mut Plan>,
    ) -> Result<(), String> {
        if values.len() != self.d.count as usize {
            return Err("OpenFX parameter list changed".into());
        }
        let mut args = Vec::with_capacity(values.len());
        for v in values {
            let mut item = Input {
                numbers: [0.; 4],
                text: ptr::null(),
                length: 0,
                present: 1,
                track: ptr::null(),
                times: ptr::null(),
                nkeys: 0,
            };
            match v {
                ParamValue::Int(i) => item.numbers[0] = f64::from(*i),
                ParamValue::Bool(b) => item.numbers[0] = f64::from(*b),
                ParamValue::Float(f) => item.numbers[0] = *f,
                ParamValue::Point(p) => item.numbers[..2].copy_from_slice(p),
                ParamValue::Point3(p) => item.numbers[..3].copy_from_slice(p),
                ParamValue::Color(c) => item.numbers = *c,
                ParamValue::Choice(i) => item.numbers[0] = f64::from(*i),
                ParamValue::Layer(i) => item.present = i32::from(*i != 0),
                ParamValue::Arbitrary(bytes) => {
                    item.text = bytes.as_ptr().cast();
                    item.length = bytes.len();
                }
                _ => item.present = 0,
            }
            args.push(item);
        }
        // Pointers are published only after constructing the immutable per-instance vector.
        let mut tracks = Vec::with_capacity(animation.params.len());
        for q in &animation.params {
            let Some(item) = args.get_mut(q.param as usize) else {
                continue;
            };
            let (desc, _) = self.parameter(q.param)?;
            let track = Track::new(q, sample.rate, desc.kind);
            item.nkeys = track.times.len() as u32;
            item.times = track.times.as_ptr();
            tracks.push(track);
            item.track = ptr::from_ref(tracks.last().unwrap()).cast();
        }
        self.tracks.insert(id, tracks);
        // SAFETY: corresponding C structs, one input per parameter, owned strings pinned through call.
        let result = unsafe {
            ofx_prepare(
                self.handle,
                id,
                sample,
                args.as_ptr(),
                plan.map_or(ptr::null_mut(), ptr::from_mut),
            )
        };
        check(result)
    }
    pub fn output_alpha(&self, id: u64) -> i32 {
        // SAFETY: the instance is live until forget, after the synchronous render.
        unsafe { ofx_output_alpha(self.handle, id) }
    }
    pub fn format(&self, id: u64, port: u32) -> (i32, usize) {
        let mut depth = self.d.depth;
        // SAFETY: called between prepare and render on this instance, with a writable depth.
        let channels = unsafe { ofx_channels(self.handle, id, port, &mut depth) };
        (depth, channels as usize)
    }
    pub fn render(&mut self, id: u64, planes: &[Plane], sample: &Sample) -> Result<(), String> {
        if self.d.cpu == 0 && self.d.accelerator != 0 {
            return Err("OpenFX requires GPU frame memory".into());
        }
        self.render_on(id, planes, sample, ptr::null_mut())
            .map(|_| ())
    }
    pub fn cpu_supported(&self) -> bool {
        self.d.cpu != 0
    }
    pub fn accelerator(&self) -> u32 {
        self.d.accelerator
    }
    pub fn render_on(
        &mut self,
        id: u64,
        planes: &[Plane],
        sample: &Sample,
        queue: Handle,
    ) -> Result<bool, String> {
        // SAFETY: the planes, pixel storage and optional flag live through this call.
        let status = unsafe {
            ofx_render(
                self.handle,
                id,
                planes.as_ptr(),
                planes.len() as u32,
                sample.cancel,
                queue,
            )
        };
        // Only the two GPU-specific status codes invite a CPU retry. A
        // cancellation, ordinary effect error or licence refusal must stand.
        if !queue.is_null() && self.cpu_supported() && matches!(status, 1001 | 1002) {
            return Ok(false);
        }
        check(status).map(|()| true)
    }
}
fn check(status: i32) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        // SAFETY: copy the helper's own string before calling another action.
        let why = string(unsafe { ofx_reason() });
        Err(format!("OpenFX status {status}: {why}"))
    }
}
