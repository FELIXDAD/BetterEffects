//! An AE effect for tests (`tests/many_pictures.rs`): a simulation of a kind, that reads its
//! layer at every frame from the first to its own, and what its two layer parameters show then,
//! and mixes them so that one picture that is another, or in another one's place, is seen in
//! every pixel after it. No code of Adobe's.

// (The bindings' constants are signed on Windows.)
#![allow(clippy::unnecessary_cast)]

use std::ffi::{c_char, c_void};
use std::ptr::null_mut;

use after_effects_sys as ae;

/// # Safety
/// Called by an AE host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    to: ae::PF_PluginDataPtr,
    has_effect: ae::PF_PluginDataCB2,
    _suites: *mut ae::SPBasicSuite,
    _host: *const c_char,
    _version: *const c_char,
) -> ae::PF_Err {
    let Some(has_effect) = has_effect else {
        return ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err;
    };
    // SAFETY: the host's callback, with texts that stay.
    let err = unsafe {
        has_effect(
            to,
            c"Reads Frames".as_ptr().cast(),
            c"BAE Reads Frames".as_ptr().cast(),
            c"BAE".as_ptr().cast(),
            c"EffectMain".as_ptr().cast(),
            i32::from_be_bytes(*b"eFKT") as ae::A_long,
            13,
            28,
            0,
            c"".as_ptr().cast(),
        )
    };
    err as ae::PF_Err
}

/// Its layer and the two layer parameters.
const LAYERS: i32 = 3;

/// The frames it reads: from the first to one before its own. Its own is number 0 of each layer.
fn before(i: &ae::PF_InData) -> i32 {
    i.current_time / i.time_step.max(1)
}

/// # Safety
/// Called by an AE host, with the structs of command `cmd`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    in_data: *mut ae::PF_InData,
    out_data: *mut ae::PF_OutData,
    _params: ae::PF_ParamList,
    _output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: as the caller says.
    unsafe {
        let (i, o) = (&*in_data, &mut *out_data);
        if cmd as u32 == ae::PF_Cmd_GLOBAL_SETUP as u32 {
            o.my_version = 1 << 19;
            o.out_flags = ae::PF_OutFlag_WIDE_TIME_INPUT as _;
            o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as _;
        } else if cmd as u32 == ae::PF_Cmd_PARAMS_SETUP as u32 {
            for (id, name) in [(1, *b"First"), (2, *b"Other")] {
                let mut layer: ae::PF_ParamDef = std::mem::zeroed();
                layer.uu.id = id;
                layer.param_type = ae::PF_Param_LAYER as _;
                let to = layer.name_do_not_use_directly.iter_mut();
                to.zip(name).for_each(|(to, from)| *to = from as _);
                let add = i.inter.add_param.expect("a host has it");
                add(i.effect_ref, -1, &mut layer);
            }
            o.num_params = LAYERS as _;
        } else if cmd as u32 == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let x = &*extra.cast::<ae::PF_PreRenderExtra>();
            let request = &(*x.input).output_request;
            let checkout = (*x.cb).checkout_layer.expect("a host has it");
            for layer in 0..LAYERS {
                for n in 0..=before(i) {
                    let time = match n {
                        0 => i.current_time,
                        n => (n - 1) * i.time_step,
                    };
                    let mut got = std::mem::zeroed();
                    let id = n * LAYERS + layer;
                    let (step, scale) = (i.time_step, i.time_scale);
                    checkout(
                        i.effect_ref,
                        layer,
                        id,
                        request,
                        time,
                        step,
                        scale,
                        &mut got,
                    );
                    if id == 0 {
                        (*x.output).result_rect = got.result_rect;
                        (*x.output).max_result_rect = got.max_result_rect;
                    }
                }
            }
        } else if cmd as u32 == ae::PF_Cmd_SMART_RENDER as u32 {
            let x = &*extra.cast::<ae::PF_SmartRenderExtra>();
            let output = (*x.cb).checkout_output.expect("a host has it");
            let pixels = (*x.cb).checkout_layer_pixels.expect("a host has it");
            let mut to = null_mut();
            output(i.effect_ref, &mut to);
            let mut mixed = Mixed::new(&*to);
            for id in 0..=before(i) * LAYERS + LAYERS - 1 {
                let mut from = null_mut();
                pixels(i.effect_ref, id, &mut from);
                mixed.add(from.as_ref());
            }
            mixed.write(&*to);
        }
    }
    0
}

struct Mixed {
    size: [i32; 2],
    values: Vec<[u32; 3]>,
}

impl Mixed {
    fn new(to: &ae::PF_LayerDef) -> Mixed {
        let size = [to.width, to.height];
        Mixed {
            size,
            values: vec![[1; 3]; size[0] as usize * size[1] as usize],
        }
    }

    /// Where the picture `of` has pixel `x`, `y`; it has 8 bits a channel.
    fn at(of: &ae::PF_LayerDef, x: i32, y: i32) -> *mut [u8; 4] {
        let offset = y as isize * of.rowbytes as isize + x as isize * 4;
        // SAFETY: as far as the caller stays in it, a pixel of the world.
        unsafe { of.data.cast::<u8>().offset(offset).cast() }
    }

    /// `from`: none where there is no picture.
    fn add(&mut self, from: Option<&ae::PF_LayerDef>) {
        let [width, height] = self.size;
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        for ((x, y), value) in places.zip(&mut self.values) {
            let argb = match from.filter(|f| x < f.width && y < f.height) {
                // SAFETY: inside the world.
                Some(from) => unsafe { *Self::at(from, x, y) },
                None => [9, 7, 5, 3],
            };
            for (value, channel) in value.iter_mut().zip([1, 2, 3]) {
                *value = (value.wrapping_mul(31))
                    .wrapping_add(u32::from(argb[channel]) + 3 * u32::from(argb[0]));
            }
        }
    }

    fn write(&self, to: &ae::PF_LayerDef) {
        let [width, height] = self.size;
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        for ((x, y), value) in places.zip(&self.values) {
            let [r, g, b] = value.map(|v| (v ^ v >> 8 ^ v >> 16 ^ v >> 24) as u8);
            // SAFETY: inside the world.
            unsafe { *Self::at(to, x, y) = [255, r, g, b] };
        }
    }
}
