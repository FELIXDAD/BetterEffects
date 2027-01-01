//! Frames of the project's comps a plug-in asks for (AEGP_RenderOptionsSuite and
//! AEGP_RenderAndCheckoutFrame): while the user works with it, in idle time, or for a command
//! in the menus. BAE draws them as it draws one for a script. AE refuses it while it draws a
//! frame itself, and so does BAE.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use after_effects_sys as ae;

use super::render::{Receipt, format_of};
use super::script::item_id;
use super::{STUB_SLOTS, Stub, bad, by_name, draws, fresh, idle, locked, ok, script};
use crate::host::{ARGB32, make_world, store_pixel};

type Options = ae::AEGP_RenderOptionsH;
type E = ae::A_Err;

/// What an options handle holds: AE's at first (26.2.1), and what the plug-in set.
#[derive(Clone, Copy)]
pub(super) struct Asked {
    item: u32,
    time: ae::A_Time,
    step: ae::A_Time,
    field: ae::PF_Field,
    world: ae::AEGP_WorldType,
    down: [ae::A_short; 2],
    /// All of the frame while it is empty.
    region: ae::A_LRect,
    matte: ae::AEGP_MatteMode,
    order: ae::AEGP_ChannelOrder,
    guides: ae::A_Boolean,
    quality: ae::AEGP_ItemQuality,
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        self.item == other.item
            && self.time.value == other.time.value
            && self.time.scale == other.time.scale
            && self.step.value == other.step.value
            && self.step.scale == other.step.scale
            && self.field == other.field
            && self.world == other.world
            && self.down == other.down
            && self.region.left == other.region.left
            && self.region.top == other.region.top
            && self.region.right == other.region.right
            && self.region.bottom == other.region.bottom
            && self.matte == other.matte
            && self.order == other.order
            && self.guides == other.guides
            && self.quality == other.quality
    }
}

/// # Safety
/// `h` is null or from [`give`], not disposed.
unsafe fn asked<'a>(h: Options) -> Option<&'a mut Asked> {
    // SAFETY: as the caller accepts.
    unsafe { h.cast::<Asked>().as_mut() }
}

fn give(asked: Asked, out: &mut Options) -> E {
    *out = Box::into_raw(Box::new(asked)).cast();
    ok()
}

/// AEGP_NewFromItem.
unsafe extern "C" fn new_from_item(
    _: ae::AEGP_PluginID,
    item: ae::AEGP_ItemH,
    out: *mut Options,
) -> E {
    // SAFETY: the plug-in's out value.
    let (Some(out), Some((id, _))) = (unsafe { fresh(out) }, script::item_of(item)) else {
        return bad();
    };
    // (A solid or a still has no frames: AE says 0/1.)
    let footage = || {
        let rate = idle::run(&format!("String({}.frameRate)", idle::comp_expr(id)));
        let rate = rate.ok().and_then(|r| r.trim().parse::<f64>().ok());
        let rate = rate.filter(|r| *r > 0.0).map(idle::ratio);
        rate.map_or([0, 1], |[second, frame]| [frame, second])
    };
    // (The comp of the effect is known.)
    // SAFETY: called from the plug-in, with no frame borrowed.
    let current = unsafe { super::frame_now() }
        .filter(|f| f.comp_info.as_ref().is_some_and(|c| c.id == id))
        .map(|f| [f.when.comp_step() as u32, f.when.at.scale]);
    let step = current.unwrap_or_else(|| {
        idle::comp(id).map_or_else(footage, |c| [c.frame_rate[1], c.frame_rate[0]])
    });
    give(
        Asked {
            item: id,
            time: ae::A_Time { value: 0, scale: 1 },
            step: ae::A_Time {
                value: step[0] as ae::A_long,
                scale: step[1] as ae::A_u_long,
            },
            field: ae::PF_Field_FRAME as ae::PF_Field,
            world: ae::AEGP_WorldType_8 as ae::AEGP_WorldType,
            down: [1, 1],
            region: ae::A_LRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            matte: ae::AEGP_MatteMode_STRAIGHT as ae::AEGP_MatteMode,
            order: ae::AEGP_ChannelOrder_ARGB as ae::AEGP_ChannelOrder,
            guides: 0,
            quality: ae::AEGP_ItemQuality_BEST as ae::AEGP_ItemQuality,
        },
        out,
    )
}

unsafe extern "C" fn duplicate(_: ae::AEGP_PluginID, h: Options, out: *mut Options) -> E {
    // SAFETY: the plug-in's handle and out value.
    match unsafe { (asked(h), fresh(out)) } {
        (Some(asked), Some(out)) => give(*asked, out),
        _ => bad(),
    }
}

unsafe extern "C" fn dispose(h: Options) -> E {
    if h.is_null() {
        return bad();
    }
    // SAFETY: a box from `give`, disposed of once.
    drop(unsafe { Box::from_raw(h.cast::<Asked>()) });
    ok()
}

/// The two functions of a field: set to a value, and written to an out value.
macro_rules! field {
    ($set:ident, $get:ident, $field:ident, $ty:ty) => {
        unsafe extern "C" fn $set(h: Options, to: $ty) -> E {
            // SAFETY: the plug-in's handle.
            match unsafe { asked(h) } {
                Some(asked) => {
                    asked.$field = to;
                    ok()
                }
                None => bad(),
            }
        }
        unsafe extern "C" fn $get(h: Options, out: *mut $ty) -> E {
            // SAFETY: the plug-in's handle and out value.
            match unsafe { (asked(h), out.as_mut()) } {
                (Some(asked), Some(out)) => {
                    *out = asked.$field;
                    ok()
                }
                _ => bad(),
            }
        }
    };
}

field!(set_time, get_time, time, ae::A_Time);
field!(set_step, get_step, step, ae::A_Time);
field!(set_field, get_field, field, ae::PF_Field);
field!(set_world, get_world, world, ae::AEGP_WorldType);
field!(set_matte, get_matte, matte, ae::AEGP_MatteMode);
field!(set_order, get_order, order, ae::AEGP_ChannelOrder);
field!(set_guides, get_guides, guides, ae::A_Boolean);
field!(set_quality, get_quality, quality, ae::AEGP_ItemQuality);

unsafe extern "C" fn set_down(h: Options, x: ae::A_short, y: ae::A_short) -> E {
    // SAFETY: the plug-in's handle.
    match unsafe { asked(h) } {
        Some(asked) if x > 0 && y > 0 => {
            asked.down = [x, y];
            ok()
        }
        _ => bad(),
    }
}

unsafe extern "C" fn get_down(h: Options, x: *mut ae::A_short, y: *mut ae::A_short) -> E {
    // SAFETY: the plug-in's handle and out values.
    match unsafe { (asked(h), x.as_mut(), y.as_mut()) } {
        (Some(asked), Some(x), Some(y)) => {
            [*x, *y] = asked.down;
            ok()
        }
        _ => bad(),
    }
}

unsafe extern "C" fn set_region(h: Options, to: *const ae::A_LRect) -> E {
    // SAFETY: the plug-in's handle and region.
    match unsafe { (asked(h), to.as_ref()) } {
        (Some(asked), Some(to)) => {
            asked.region = *to;
            ok()
        }
        _ => bad(),
    }
}

unsafe extern "C" fn get_region(h: Options, out: *mut ae::A_LRect) -> E {
    // SAFETY: the plug-in's handle and out value.
    match unsafe { (asked(h), out.as_mut()) } {
        (Some(asked), Some(out)) => {
            *out = asked.region;
            ok()
        }
        _ => bad(),
    }
}

/// A picture BAE drew.
pub(super) struct Drawn {
    size: [i32; 2],
    /// Where a layer's begins, in the layer's pixels at full size.
    corner: [f64; 2],
    /// Editor input is premultiplied ARGB8. Script frames are straight RGBA8 or RGBA32F.
    editor_input: bool,
    bytes: Vec<u8>,
}

/// Frame options belong to items. A layer request specifies its effect limit instead.
pub(super) enum Settings {
    Layer(Option<u32>),
    Item { draft: bool, guides: bool },
}

impl Settings {
    fn arguments(self) -> String {
        match self {
            Settings::Layer(effects) => effects.map_or(String::new(), |n| format!(", {n}")),
            Settings::Item { draft, guides } => {
                format!(", undefined, {{draft:{draft},guides:{guides}}}")
            }
        }
    }
}

/// Has BAE draw `of` (an ExtendScript expression of a comp, of footage, or of a layer, which
/// is drawn in its own space with its masks and its first `effects` effects) at `time`: every
/// `every`th pixel, for a world of `format`.
pub(super) fn drawn(
    of: &str,
    time: f64,
    every: ae::A_short,
    format: u32,
    settings: Settings,
) -> Result<Drawn, E> {
    from_script(format, |bits, path| {
        let options = settings.arguments();
        let source = format!(
            "(function () {{ var o = {of}; if (!o || !o.__frame) return ''; \
         return o.__frame({time}, {}, {bits}, {}{options}).join(' '); }})()",
            every.max(1),
            path
        );
        idle::run(&source)
    })?
    .ok_or_else(|| crate::gaps::refused(ae::A_Err_GENERIC as E))
}

/// The desktop draws square pixels. For a rectangular grid, keep both axes
/// intact until they can be sampled independently.
pub(super) fn factor([x, y]: [ae::A_short; 2]) -> ae::A_short {
    if x == y { x.max(1) } else { 1 }
}

pub(super) fn begin(
    of: &str,
    world: ae::AEGP_WorldType,
    at: ae::A_Time,
    down: [ae::A_short; 2],
    settings: Settings,
) -> Option<u32> {
    let bits = if format_of(world)? == ARGB32 { 8 } else { 32 };
    let time = f64::from(at.value) / f64::from(at.scale.max(1));
    let every = factor(down);
    let options = settings.arguments();
    let source = format!(
        "(function(){{var o={of};return o && o.__beginFrame ? o.__beginFrame({time}, {every}, {bits}{options}) : 0;}})()"
    );
    idle::run(&source).ok()?.parse().ok().filter(|n| *n != 0)
}

pub(super) fn collect(format: u32, id: u32, wait: bool) -> Result<Option<Drawn>, E> {
    let wait = if wait { ", true" } else { "" };
    from_script(format, |_, path| {
        idle::run(&format!("app.__takeFrame({id}, {path}{wait})"))
    })
}

impl Asked {
    fn settings(&self) -> Settings {
        Settings::Item {
            draft: self.quality == ae::AEGP_ItemQuality_DRAFT as ae::AEGP_ItemQuality,
            guides: self.guides != 0,
        }
    }

    pub(super) fn begin(&self) -> Option<u32> {
        // Never re-enter the comp that is showing this editor.
        // SAFETY: the draw callback holds no reference into the frame.
        let current = unsafe { crate::host::running() }.and_then(|call| {
            call.dialog.as_ref()?;
            Some(call.frame.as_ref()?.comp_info.as_ref()?.id)
        });
        if draws() || current == Some(self.item) {
            return None;
        }
        begin(
            &idle::comp_expr(self.item),
            self.world,
            self.time,
            self.down,
            self.settings(),
        )
    }

    pub(super) fn collect(&self, id: u32) -> Result<Option<ae::AEGP_FrameReceiptH>, E> {
        let format = format_of(self.world).ok_or_else(bad)?;
        Ok(collect(format, id, true)?.map(|p| self.receipt(p, format)))
    }

    fn receipt(&self, picture: Drawn, format: u32) -> ae::AEGP_FrameReceiptH {
        let picture = picture
            .grid(self.down)
            .keep_field(self.field)
            .cut_grid(&self.region, self.down);
        let straight = self.matte as u32 == ae::AEGP_MatteMode_STRAIGHT as u32;
        let turned = self.order as u32 == ae::AEGP_ChannelOrder_BGRA as u32;
        picture.receipt(format, self.down, straight, turned)
    }
}

pub(super) fn from_script(
    format: u32,
    request: impl FnOnce(u32, &str) -> Result<String, E>,
) -> Result<Option<Drawn>, E> {
    let refused = || crate::gaps::refused(ae::A_Err_GENERIC as E);
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let bits = if format == ARGB32 { 8 } else { 32 };
    let file: PathBuf = std::env::temp_dir().join(format!(
        "bae-frame-{}-{}",
        std::process::id(),
        NUMBER.fetch_add(1, Ordering::Relaxed)
    ));
    let said = request(bits, &idle::quoted(&file.to_string_lossy()));
    if said.as_deref() == Ok("") {
        return Ok(None);
    }
    let bytes = std::fs::read(&file);
    let _ = std::fs::remove_file(&file);
    let numbers: Vec<f64> = said?.split(' ').filter_map(|n| n.parse().ok()).collect();
    let [width, height, x, y] = numbers[..] else {
        return Err(refused());
    };
    let size = [width as i32, height as i32];
    let each = if bits == 8 { 4 } else { 16 };
    let bytes = bytes.map_err(|_| refused())?;
    if size.contains(&0) || bytes.len() != size[0] as usize * size[1] as usize * each {
        return Err(refused());
    }
    Ok(Some(Drawn {
        editor_input: false,
        size,
        corner: [x, y],
        bytes,
    }))
}

impl Drawn {
    pub(super) fn editor(size: [u32; 2], bytes: Vec<u8>) -> Self {
        Self {
            size: size.map(|n| n as i32),
            corner: [0.; 2],
            editor_input: true,
            bytes,
        }
    }

    /// The common square grid was already rendered by the desktop. On an asymmetric grid
    /// average premultiplied samples and include transparent pixels outside the layer.
    pub(super) fn grid(self, [x, y]: [ae::A_short; 2]) -> Self {
        if x == y || self.size.iter().any(|n| *n <= 0) {
            return self;
        }
        let [w, h] = self.size.map(i64::from);
        let [dx, dy] = [x, y].map(|n| i64::from(n.max(1)));
        let [ox, oy] = self.corner.map(|n| i64::from(n.floor() as i32));
        let left = ox.div_euclid(dx) * dx;
        let top = oy.div_euclid(dy) * dy;
        let width = (ox + w - left + dx - 1) / dx;
        let height = (oy + h - top + dy - 1) / dy;
        let wide = self.bytes.len() as i64 == w * h * 16;
        let bytes = if wide { 16 } else { 4 };
        let mut out = Vec::with_capacity((width * height) as usize * bytes);
        for row in 0..height {
            let py = top + row * dy - oy;
            for column in 0..width {
                let px = left + column * dx - ox;
                let mut sum = [0f32; 4];
                for sy in py.max(0)..(py + dy).min(h) {
                    for sx in px.max(0)..(px + dx).min(w) {
                        let at = (sy * w + sx) as usize * bytes;
                        let Some(p) = self.bytes.get(at..at + bytes) else {
                            continue;
                        };
                        let rgba: [f32; 4] = if wide {
                            std::array::from_fn(|i| {
                                f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap())
                            })
                        } else {
                            std::array::from_fn(|i| f32::from(p[i]) / 255.)
                        };
                        let [r, g, b, a] = match (self.editor_input, rgba) {
                            (true, [a, r, g, b]) => [r, g, b, a],
                            (false, [r, g, b, a]) => [r * a, g * a, b * a, a],
                        };
                        for (v, c) in sum.iter_mut().zip([r, g, b, a]) {
                            *v += c;
                        }
                    }
                }
                let [r, g, b, a] = sum;
                let by = if a > 0. { 1. / a } else { 0. };
                for v in [r * by, g * by, b * by, a / (dx * dy) as f32] {
                    if wide {
                        out.extend_from_slice(&v.to_le_bytes());
                    } else {
                        out.push((v * 255.).round() as u8);
                    }
                }
            }
        }
        Self {
            size: [width as i32, height as i32],
            corner: [left as f64, top as f64],
            editor_input: false,
            bytes: out,
        }
    }

    /// Deliver only the requested scan lines, in the coordinates of the
    /// downsampled picture before a region shifts its origin. Keep the
    /// original stride and a transparent background between these lines.
    fn keep_field(mut self, field: ae::PF_Field) -> Self {
        let skip = match field as i64 {
            v if v == ae::PF_Field_UPPER as i64 => 1,
            v if v == ae::PF_Field_LOWER as i64 => 0,
            _ => return self,
        };
        let stride = self.bytes.len() / self.size[1] as usize;
        for row in self.bytes.chunks_exact_mut(stride).skip(skip).step_by(2) {
            row.fill(0);
        }
        self
    }

    /// Only its `part` (in pixels of full size, each `every`th of which is there), as AE (26.2.1)
    /// gives a frame of which a part was asked: all of it while that is empty.
    #[cfg(test)]
    fn cut(self, part: &ae::A_LRect, every: ae::A_short) -> Drawn {
        self.cut_grid(part, [every; 2])
    }

    fn cut_grid(self, part: &ae::A_LRect, down: [ae::A_short; 2]) -> Drawn {
        let [dx, dy] = down.map(|s| i32::from(s.max(1)));
        let [width, height] = self.size;
        let ends = |from: ae::A_long, to: ae::A_long, size: i32, every: i32| {
            let from = (from.max(0) as i32 / every).min(size);
            let to = (to.max(0) as i32).saturating_add(every - 1) / every;
            [from, to.clamp(from, size)]
        };
        let [left, right] = ends(part.left, part.right, width, dx);
        // (Its rows are whole pairs of the frame's.)
        let [top, bottom] = ends(
            part.top & !1,
            part.bottom.saturating_add(1) & !1,
            height,
            dy,
        );
        if left == right || top == bottom {
            return self;
        }
        let each = self.bytes.len() / (width * height) as usize;
        let rows = (top..bottom).flat_map(|y| {
            let row = (y * width) as usize * each;
            &self.bytes[row + left as usize * each..row + right as usize * each]
        });
        Drawn {
            editor_input: self.editor_input,
            size: [right - left, bottom - top],
            corner: [left * dx, top * dy].map(f64::from),
            bytes: rows.copied().collect(),
        }
    }

    /// A receipt with it in a world of `format`, its colours straight or multiplied with its
    /// alpha, their order turned round or not.
    pub(super) fn receipt(
        &self,
        format: u32,
        down: [ae::A_short; 2],
        straight: bool,
        turned: bool,
    ) -> ae::AEGP_FrameReceiptH {
        let [width, height] = self.size;
        // SAFETY: all-zero is a valid PF_EffectWorld.
        let mut world = Box::new(unsafe { std::mem::zeroed::<ae::PF_EffectWorld>() });
        make_world(width, height, format, &mut world);
        let each = self.bytes.len() / (width * height * 4) as usize;
        let mut channels = self.bytes.chunks_exact(each);
        let mut next = || {
            let bytes = channels.next().unwrap_or_default();
            match bytes.try_into() {
                Ok(four) => f32::from_le_bytes(four),
                Err(_) => f32::from(bytes.first().copied().unwrap_or(0)) / 255.0,
            }
        };
        for y in 0..height {
            for x in 0..width {
                let channels = [next(), next(), next(), next()];
                let [a, r, g, b] = if self.editor_input {
                    channels
                } else {
                    let [r, g, b, a] = channels;
                    [a, r, g, b]
                };
                let by = match (self.editor_input, straight) {
                    (true, true) if a > 0.0 => 1.0 / a,
                    (false, false) => a,
                    _ => 1.0,
                };
                let mut v = [a, r * by, g * by, b * by];
                if turned {
                    v.reverse();
                }
                // SAFETY: (x, y) is inside the world.
                unsafe { store_pixel(&world, x, y, v) };
            }
        }
        let [left, top] = std::array::from_fn(|i| {
            (self.corner[i] / f64::from(down[i].max(1))).floor() as ae::A_long
        });
        let at = ae::A_LRect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        Receipt::give(Box::into_raw(world).cast(), at)
    }
}

/// AEGP_RenderAndCheckoutFrame.
pub(super) unsafe extern "C" fn render(
    h: Options,
    cancel: ae::AEGP_RenderSuiteCheckForCancel,
    context: ae::AEGP_CancelRefcon,
    receipt: *mut ae::AEGP_FrameReceiptH,
) -> E {
    // SAFETY: snapshot the options before polling and keep ownership of any
    // receipt until the final poll returns. No callback borrows the handle.
    unsafe {
        if let Some(check) = cancel
            && !h.is_null()
        {
            let mut snapshot = h.cast::<Asked>().read();
            return super::render::cancellable(
                check,
                context,
                receipt,
                |out| item_picture(std::ptr::from_mut(&mut snapshot).cast(), out),
                super::render::checkin,
            );
        }
        item_picture(h, receipt)
    }
}

unsafe fn item_picture(h: Options, receipt: *mut ae::AEGP_FrameReceiptH) -> E {
    // SAFETY: the plug-in's out value and handle.
    let (Some(out), Some(asked)) = (unsafe { (fresh(receipt), asked(h)) }) else {
        return bad();
    };
    if draws() {
        return locked();
    }
    let Some(format) = format_of(asked.world) else {
        return bad();
    };
    let time = f64::from(asked.time.value) / f64::from(asked.time.scale.max(1));
    let every = factor(asked.down);
    // Rendering this comp through the script would wait for the same editor.
    // Use the editor channel for an item render and the normal crop and receipt.
    // SAFETY: the plug-in is in a callback and no call or frame is borrowed.
    let editor = unsafe { crate::host::running() }
        .filter(|c| {
            c.frame
                .as_ref()
                .and_then(|f| f.comp_info.as_ref())
                .is_some_and(|i| i.id == asked.item)
        })
        .and_then(|c| c.dialog.as_ref());
    let picture = if let Some(editor) = editor {
        let at = bae_aex_host::ipc::LayerTime {
            time: asked.time.value,
            scale: asked.time.scale,
        };
        let Settings::Item { draft, guides } = asked.settings() else {
            return bad();
        };
        let view = bae_aex_host::ipc::ItemView { draft, guides };
        let Some((size, bytes)) = editor.preview(at, every.max(1) as u32, Some(view)) else {
            return bad();
        };
        Drawn::editor(size, bytes)
    } else {
        match drawn(
            &idle::comp_expr(asked.item),
            time,
            every,
            format,
            asked.settings(),
        ) {
            Ok(picture) => picture,
            Err(e) => return e,
        }
    };
    *out = asked.receipt(picture, format);
    ok()
}

/// AEGP_IsRenderedFrameSufficient: AE (26.2.1) looks at how large the frames are and how deep,
/// not at when they are.
unsafe extern "C" fn sufficient(
    rendered: Options,
    proposed: Options,
    out: *mut ae::A_Boolean,
) -> E {
    // SAFETY: the plug-in's handles and out value.
    match unsafe { (asked(rendered), asked(proposed), fresh(out)) } {
        (Some(a), Some(b), Some(out)) => {
            *out = ((a.item, a.down, a.world) == (b.item, b.down, b.world)).into();
            ok()
        }
        _ => bad(),
    }
}

/// AEGP_IsItemWorthwhileToRender: BAE keeps no frames that are not.
unsafe extern "C" fn worthwhile(
    _: Options,
    _: *const ae::AEGP_TimeStamp,
    out: *mut ae::A_Boolean,
) -> E {
    // SAFETY: the plug-in's out value.
    match unsafe { fresh(out) } {
        Some(out) => {
            *out = 1;
            ok()
        }
        None => bad(),
    }
}

/// AEGP_HasItemChangedSinceTimestamp: the project did, whichever item it was.
unsafe extern "C" fn has_changed(
    _: ae::AEGP_ItemH,
    _: *const ae::A_Time,
    _: *const ae::A_Time,
    since: *const ae::AEGP_TimeStamp,
    out: *mut ae::A_Boolean,
) -> E {
    // SAFETY: the plug-in's stamp and out value.
    let (Some(since), Some(out)) = (unsafe { (since.as_ref(), fresh(out)) }) else {
        return bad();
    };
    let mut now = *since;
    // SAFETY: a stamp of this function.
    let e = unsafe { script::current_timestamp(&mut now) };
    *out = (e != ok() || now.a != since.a).into();
    ok()
}

/// The items that were asked about a view, each at the place that stands for it.
static VIEWS: Mutex<Vec<&'static u32>> = Mutex::new(Vec::new());

/// AEGP_GetItemMRUView: something that stands for the viewer the item is in.
pub(super) unsafe extern "C" fn view(item: ae::AEGP_ItemH, out: *mut ae::AEGP_ItemViewP) -> E {
    // SAFETY: the plug-in's out value.
    match (item_id(item), unsafe { fresh(out) }) {
        (Some(id), Some(out)) => {
            let mut views = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
            let known = views.iter().find(|v| ***v == id).copied();
            let view = known.unwrap_or_else(|| {
                let new: &'static u32 = Box::leak(Box::new(id));
                views.push(new);
                new
            });
            *out = std::ptr::from_ref(view).cast_mut().cast();
            ok()
        }
        _ => bad(),
    }
}

/// The item of a view of [`view`]'s.
fn viewed(view: ae::AEGP_ItemViewP) -> Option<u32> {
    let views = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
    let known = views
        .iter()
        .find(|v| std::ptr::from_ref(**v).cast_mut().cast() == view)?;
    Some(**known)
}

/// AEGP_GetItemViewPlaybackTime. The session can answer from a running preview.
/// Keep the script executable for hosts that only report the current time.
unsafe extern "C" fn playback_time(
    view: ae::AEGP_ItemViewP,
    plays: *mut ae::A_Boolean,
    out: *mut ae::A_Time,
) -> E {
    // SAFETY: the plug-in's out values, the first of which it may leave out.
    let (plays, Some(out)) = (unsafe { (plays.as_mut(), fresh(out)) }) else {
        return bad();
    };
    let Some(id) = viewed(view) else {
        return bad();
    };
    let mut fallback = 0;
    let plays = plays.unwrap_or(&mut fallback);
    *plays = 0;
    // SAFETY: called while the plug-in runs a command or an idle hook.
    let frame = unsafe { crate::host::running() }.and_then(|c| c.frame.as_ref());
    let frame = frame.filter(|f| f.comp_info.as_ref().is_some_and(|c| c.id == id));
    if let Some(frame) = frame {
        *out = frame.when.time(frame.when.comp_seconds());
        return ok();
    }
    let time = match idle::run(&format!(
        "/*item-view:{id}*/String({}.time || 0)",
        idle::comp_expr(id)
    )) {
        Ok(time) => time,
        Err(e) => return e,
    };
    let time = time.trim();
    let seconds = if let Some(preview) = time.strip_prefix("playing ") {
        *plays = 1;
        preview
    } else {
        time
    };
    let Ok(seconds) = seconds.parse::<f64>() else {
        return bad();
    };
    if !seconds.is_finite() {
        return bad();
    }
    let scale = idle::comp(id).map_or(600, |c| c.frame_rate[0]).max(1);
    *out = ae::A_Time {
        value: (seconds * f64::from(scale)).round() as ae::A_long,
        scale: scale as ae::A_u_long,
    };
    ok()
}

static VIEW_TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

/// The Item View suite at `version`.
pub(super) fn view_suite(version: i32) -> Option<*const std::ffi::c_void> {
    type Time = unsafe extern "C" fn(ae::AEGP_ItemViewP, *mut ae::A_Boolean, *mut ae::A_Time) -> E;
    let given = [("AEGP_GetItemViewPlaybackTime", slot!(playback_time, Time))];
    by_name(ae::kAEGPItemViewSuite, version, &given, &VIEW_TABLES)
}

/// AEGP_XformWorkingToViewColorSpace.
pub(super) unsafe extern "C" fn to_view_colors(
    view: ae::AEGP_ItemViewP,
    from: ae::AEGP_WorldH,
    to: ae::AEGP_WorldH,
) -> E {
    // SAFETY: worlds of the World suite are these.
    let worlds = unsafe {
        (
            from.cast::<ae::PF_EffectWorld>().as_ref(),
            to.cast::<ae::PF_EffectWorld>().as_ref(),
        )
    };
    let (Some(_), (Some(from), Some(to))) = (viewed(view), worlds) else {
        return bad();
    };
    if (from.width, from.height) != (to.width, to.height)
        || crate::host::world_format(from) != crate::host::world_format(to)
    {
        return bad();
    }
    // SAFETY: two live worlds of equal format and dimensions.
    unsafe { display_pixels(from, to, crate::general::view) }
}

/// # Safety
/// Both worlds have the same valid extent. In-place conversion is allowed.
unsafe fn display_pixels(
    from: &ae::PF_EffectWorld,
    to: &ae::PF_EffectWorld,
    mut convert: impl FnMut(Vec<[u32; 4]>) -> Option<(u64, Vec<[u32; 4]>)>,
) -> E {
    let Some((key, _)) = convert(Vec::new()) else {
        for y in 0..from.height {
            for x in 0..from.width {
                // SAFETY: (x, y) is inside both worlds.
                unsafe { store_pixel(to, x, y, crate::host::load_pixel(from, x, y)) };
            }
        }
        return ok();
    };
    let width = from.width.max(0) as usize;
    let count = width * from.height.max(0) as usize;
    let at = |i: usize| ((i % width) as i32, (i / width) as i32);
    for start in (0..count).step_by(8192) {
        let end = (start + 8192).min(count);
        let batch = (start..end)
            .map(|i| {
                let (x, y) = at(i);
                // SAFETY: in bounds, before any write to this batch.
                let [a, r, g, b] = unsafe { crate::host::load_pixel(from, x, y) };
                [r, g, b, a].map(f32::to_bits)
            })
            .collect();
        let Some((revision, converted)) = convert(batch) else {
            return bad();
        };
        if revision != key || converted.len() != end - start {
            // Never report a mix of two different view transforms as a frame.
            return bad();
        }
        for (i, pixel) in (start..end).zip(converted) {
            let (x, y) = at(i);
            let [r, g, b, a] = pixel.map(f32::from_bits);
            // SAFETY: also in bounds in the destination.
            unsafe { store_pixel(to, x, y, [a, r, g, b]) };
        }
    }
    ok()
}

/// AEGP_GetBlendingTables: only a renderer of whole comps (an artisan) has what it is asked
/// with; AE (26.2.1) refuses any other so.
pub(super) unsafe extern "C" fn blending_tables(
    _: ae::PR_RenderContextH,
    out: *mut ae::PF_EffectBlendingTables,
) -> E {
    // SAFETY: the plug-in's out value.
    if let Some(out) = unsafe { out.as_mut() } {
        *out = std::ptr::null_mut();
    }
    crate::gaps::refused(ae::A_Err_STRUCT as E)
}

/// AEGP_DoesViewHaveColorSpaceXform.
pub(super) unsafe extern "C" fn view_changes_colors(
    _: ae::AEGP_ItemViewP,
    out: *mut ae::A_Boolean,
) -> E {
    // SAFETY: the plug-in's out value.
    match unsafe { fresh(out) } {
        Some(out) => {
            *out = u8::from(crate::general::view(Vec::new()).is_some()) as _;
            ok()
        }
        None => bad(),
    }
}

/// The Render suite's functions about these: a whole frame, whether one is enough for another,
/// whether something changed, and whether it is worthwhile.
pub(super) fn render_slots() -> [Stub; 4] {
    type Enough = unsafe extern "C" fn(Options, Options, *mut ae::A_Boolean) -> E;
    type Render = unsafe extern "C" fn(
        Options,
        ae::AEGP_RenderSuiteCheckForCancel,
        ae::AEGP_CancelRefcon,
        *mut ae::AEGP_FrameReceiptH,
    ) -> E;
    type Worth = unsafe extern "C" fn(Options, *const ae::AEGP_TimeStamp, *mut ae::A_Boolean) -> E;
    type Changed = unsafe extern "C" fn(
        ae::AEGP_ItemH,
        *const ae::A_Time,
        *const ae::A_Time,
        *const ae::AEGP_TimeStamp,
        *mut ae::A_Boolean,
    ) -> E;
    [
        slot!(render, Render),
        slot!(sufficient, Enough),
        slot!(has_changed, Changed),
        slot!(worthwhile, Worth),
    ]
}

static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

/// The Render Options suite at `version`.
pub(super) fn options_suite(version: i32) -> Option<*const std::ffi::c_void> {
    macro_rules! f {
        ($name:literal, $f:expr $(, $t:ty)*) => {
            ($name, slot!($f, unsafe extern "C" fn($($t),*) -> E))
        };
    }
    type Id = ae::AEGP_PluginID;
    type Short = ae::A_short;
    #[rustfmt::skip]
    let given = [
        f!("AEGP_NewFromItem", new_from_item, Id, ae::AEGP_ItemH, *mut Options),
        f!("AEGP_Duplicate", duplicate, Id, Options, *mut Options),
        f!("AEGP_Dispose", dispose, Options),
        f!("AEGP_SetTime", set_time, Options, ae::A_Time),
        f!("AEGP_GetTime", get_time, Options, *mut ae::A_Time),
        f!("AEGP_SetTimeStep", set_step, Options, ae::A_Time),
        f!("AEGP_GetTimeStep", get_step, Options, *mut ae::A_Time),
        f!("AEGP_SetFieldRender", set_field, Options, ae::PF_Field),
        f!("AEGP_GetFieldRender", get_field, Options, *mut ae::PF_Field),
        f!("AEGP_SetWorldType", set_world, Options, ae::AEGP_WorldType),
        f!("AEGP_GetWorldType", get_world, Options, *mut ae::AEGP_WorldType),
        f!("AEGP_SetDownsampleFactor", set_down, Options, Short, Short),
        f!("AEGP_GetDownsampleFactor", get_down, Options, *mut Short, *mut Short),
        f!("AEGP_SetRegionOfInterest", set_region, Options, *const ae::A_LRect),
        f!("AEGP_GetRegionOfInterest", get_region, Options, *mut ae::A_LRect),
        f!("AEGP_SetMatteMode", set_matte, Options, ae::AEGP_MatteMode),
        f!("AEGP_GetMatteMode", get_matte, Options, *mut ae::AEGP_MatteMode),
        f!("AEGP_SetChannelOrder", set_order, Options, ae::AEGP_ChannelOrder),
        f!("AEGP_GetChannelOrder", get_order, Options, *mut ae::AEGP_ChannelOrder),
        f!("AEGP_GetRenderGuideLayers", get_guides, Options, *mut ae::A_Boolean),
        f!("AEGP_SetRenderGuideLayers", set_guides, Options, ae::A_Boolean),
        f!("AEGP_GetRenderQuality", get_quality, Options, *mut ae::AEGP_ItemQuality),
        f!("AEGP_SetRenderQuality", set_quality, Options, ae::AEGP_ItemQuality),
    ];
    by_name(ae::kAEGPRenderOptionsSuite, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_transform_preserves_alpha_and_rejects_a_profile_change_between_rows() {
        use crate::host::{ARGB128, free_world, load_pixel};
        // SAFETY: make_world creates a buffer for the full extent. Each
        // sampled coordinate is inside it and it is released exactly once.
        unsafe {
            let mut w: ae::PF_EffectWorld = std::mem::zeroed();
            make_world(4097, 2, ARGB128, &mut w);
            for (x, y) in [(0, 0), (4096, 1)] {
                store_pixel(&w, x, y, [0.25, 0.125, 0.0625, 0.]);
            }
            let change = |mut batch: Vec<[u32; 4]>| {
                for p in &mut batch {
                    p.swap(0, 2);
                }
                Some((7, batch))
            };
            assert_eq!(display_pixels(&w, &w, change), ok());
            for (x, y) in [(0, 0), (4096, 1)] {
                assert_eq!(load_pixel(&w, x, y), [0.25, 0., 0.0625, 0.125]);
            }
            assert_ne!(
                display_pixels(&w, &w, |b| Some((u64::from(b.len() == 2), b))),
                ok()
            );
            assert_eq!(display_pixels(&w, &w, |_| None), ok());
            free_world(&mut w);
        }
    }

    #[test]
    fn playback_reports_the_preview_frame_only_for_the_view_that_plays() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut service = |source: &str| {
            Ok(if source.starts_with("/*BAE*//*item-view:214*/") {
                "playing 1.25"
            } else if source.contains("item-view:") {
                "0.5"
            } else {
                ""
            }
            .to_owned())
        };
        script::with_idle(None, 91310, &mut service, || {
            for (id, running, seconds) in [(214, 1, 1.25), (215, 0, 0.5)] {
                let mut handle = std::ptr::null_mut();
                let mut plays = 9;
                let mut at = ae::A_Time { value: 0, scale: 0 };
                // SAFETY: both items belong to this runner and the outputs stay live.
                unsafe {
                    assert_eq!(view(script::item_handle(id), &mut handle), ok());
                    assert_eq!(playback_time(handle, &mut plays, &mut at), ok());
                    assert_eq!(plays, running);
                    assert_eq!(f64::from(at.value) / f64::from(at.scale), seconds);
                    assert_eq!(playback_time(handle, std::ptr::null_mut(), &mut at), ok());
                }
            }
        });
    }

    #[test]
    fn asymmetric_item_grids_preserve_the_other_axis_and_alpha() {
        let picture = || {
            Drawn::editor(
                [2, 2],
                vec![255, 255, 0, 0, 0, 0, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0],
            )
        };
        let x = picture().grid([2, 1]);
        assert_eq!(x.size, [1, 2]);
        assert_eq!(x.bytes, [255, 0, 0, 128, 0, 255, 0, 255]);
        let y = picture().grid([1, 2]);
        assert_eq!(y.size, [2, 1]);
        assert_eq!(y.bytes, [128, 128, 0, 255, 0, 255, 0, 128]);
        let mut signed = picture();
        signed.corner = [-1., 1.];
        let split = signed.grid([2, 1]);
        assert_eq!((split.size, split.corner), ([2, 2], [-2., 1.]));
        let wide = Drawn {
            editor_input: false,
            corner: [0.; 2],
            size: [2, 1],
            bytes: [4f32, 0., 0., 1., 0., 0., 0., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect(),
        }
        .grid([2, 1]);
        assert_eq!(
            wide.bytes,
            [4f32, 0., 0., 0.5]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn requested_fields_keep_their_phase_when_the_region_moves() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut host = |_: &str| Ok(String::new());
        script::with_idle(None, 56, &mut host, || {
            let mut handle = std::ptr::null_mut();
            // SAFETY: the examiner owns the options handle, uses real suite
            // callbacks and does not retain the borrowed settings across calls.
            unsafe {
                assert_eq!(
                    new_from_item(0, script::item_handle(919), &mut handle),
                    ok()
                );
                for (field, rows) in [
                    (ae::PF_Field_FRAME, [1, 2, 3, 4, 5]),
                    (ae::PF_Field_UPPER, [1, 0, 3, 0, 5]),
                    (ae::PF_Field_LOWER, [0, 2, 0, 4, 0]),
                ] {
                    assert_eq!(set_field(handle, field as ae::PF_Field), ok());
                    let mut answer = 0;
                    assert_eq!(get_field(handle, &mut answer), ok());
                    assert_eq!(answer, field as ae::PF_Field);
                    for (editor_input, stride) in [(true, 12), (false, 12), (false, 48)] {
                        let delivered = Drawn {
                            size: [3, 5],
                            corner: [0.; 2],
                            editor_input,
                            bytes: (1..=5)
                                .flat_map(|v| std::iter::repeat_n(v, stride))
                                .collect(),
                        }
                        .keep_field(asked(handle).unwrap().field);
                        let actual = delivered
                            .bytes
                            .chunks_exact(stride)
                            .map(|row| {
                                assert!(row.iter().all(|&b| b == row[0]));
                                row[0]
                            })
                            .collect::<Vec<_>>();
                        assert_eq!(actual, rows);
                        let part = delivered.cut(
                            &ae::A_LRect {
                                left: 0,
                                top: 3,
                                right: 6,
                                bottom: 9,
                            },
                            2,
                        );
                        assert_eq!(part.corner, [0., 2.]);
                        assert_eq!(part.bytes[0], rows[1]);
                    }
                }
                assert_eq!(dispose(handle), ok());
            }
        });
    }

    #[test]
    fn background_items_preserve_both_switches_without_limiting_effects() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut jobs = Vec::new();
        let mut host = |source: &str| {
            if source.contains("o.__beginFrame(") {
                jobs.push(source.to_string());
                return Ok("119".into());
            }
            Ok(String::new())
        };
        script::with_idle(None, 56, &mut host, || {
            let mut h = std::ptr::null_mut();
            // SAFETY: this test owns the options until dispose.
            unsafe {
                assert_eq!(new_from_item(0, script::item_handle(919), &mut h), ok());
                for (quality, guides) in [(0, 1), (1, 0)] {
                    assert_eq!(set_quality(h, quality), ok());
                    assert_eq!(set_guides(h, guides), ok());
                    assert_eq!(asked(h).unwrap().begin(), Some(119));
                }
                assert_eq!(dispose(h), ok());
            }
        });
        assert_eq!(jobs.len(), 2);
        assert!(jobs[0].contains("undefined, {draft:true,guides:true}"));
        assert!(jobs[1].contains("undefined, {draft:false,guides:false}"));
        assert_eq!(Settings::Layer(Some(2)).arguments(), ", 2");
    }

    /// Act as an idle plug-in. Stop at the boundary with the script host instead
    /// of requiring a GPU and a project. No file is written, so no receipt is due.
    #[test]
    fn requested_item_switches_reach_the_draw() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut draws = Vec::new();
        let mut host = |source: &str| {
            if source.contains("o.__frame(") {
                draws.push(source.to_string());
            }
            Ok(String::new())
        };
        script::with_idle(None, 56, &mut host, || {
            let mut h = std::ptr::null_mut();
            let mut out = std::ptr::null_mut();
            // SAFETY: this test plug-in uses the handle before returning it and
            // supplies writable, properly typed slots for every out parameter.
            unsafe {
                assert_eq!(new_from_item(0, script::item_handle(919), &mut h), ok());
                for (quality, guides) in [(0, 1), (1, 0)] {
                    assert_eq!(set_quality(h, quality), ok());
                    assert_eq!(set_guides(h, guides), ok());
                    assert_ne!(render(h, None, std::ptr::null_mut(), &mut out), ok());
                    assert!(out.is_null());
                }
                assert_eq!(dispose(h), ok());
            }
        });
        assert_eq!(draws.len(), 2);
        assert!(
            draws[0].contains("{draft:true,guides:true}"),
            "{}",
            draws[0]
        );
        assert!(
            draws[1].contains("{draft:false,guides:false}"),
            "{}",
            draws[1]
        );
    }

    /// A part of a frame is as large as it is, and begins where it does (AE 26.2.1); one that
    /// ends beyond the frame ends with it.
    #[test]
    fn a_part_of_a_frame_is_cut_out() {
        let whole = || Drawn {
            editor_input: false,
            size: [160, 90],
            corner: [0.0; 2],
            bytes: (0..160 * 90).flat_map(|i: u32| i.to_le_bytes()).collect(),
        };
        let part = |left, top, right, bottom| ae::A_LRect {
            left,
            top,
            right,
            bottom,
        };
        let first = |of: &Drawn| u32::from_le_bytes(of.bytes[..4].try_into().unwrap());
        let cut = whole().cut(&part(41, 20, 100, 61), 1);
        assert_eq!((cut.size, cut.corner), ([59, 42], [41.0, 20.0]));
        let cut = whole().cut(&part(41, 20, 200, 121), 2);
        assert_eq!((cut.size, cut.corner), ([80, 51], [40.0, 20.0]));
        assert_eq!((first(&cut), cut.bytes.len()), (10 * 160 + 20, 80 * 51 * 4));
        assert_eq!(whole().cut(&part(300, 170, 400, 200), 2).size, [10, 5]);
        assert_eq!(whole().cut(&part(0, 0, 0, 0), 2).size, [160, 90]);
    }
}
