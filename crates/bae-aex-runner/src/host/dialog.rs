//! Interactive selectors run on the main thread of a dedicated runner.

use super::*;
use bae_aex_host::ipc::{Dialog, DialogAction, DialogResult, ItemView, ParamUi};
use bae_aex_host::ui::Rgba;
use bae_model::Value;

pub type Frames =
    Box<dyn FnMut(LayerTime, u32, Option<ItemView>) -> Option<([u32; 2], Vec<u8>)> + Send>;

/// See `bae_aex_host::ipc::PickColor`.
pub type Pick = Box<dyn FnMut(&str, Rgba) -> Option<Rgba> + Send>;

/// One sample from the BAE window receiving the event.
pub type Sample = Box<dyn FnMut(bae_aex_host::ui::ScreenArea) -> Option<Rgba> + Send>;

/// What a plug-in may ask BAE for while the user does something with it.
pub struct Asks {
    /// The effect's input.
    pub frames: Frames,
    /// A colour.
    pub pick: Pick,
    /// A window pixel.
    pub sample: Sample,
}

impl Asks {
    /// For a question no pixels and no windows belong to.
    pub fn none() -> Self {
        Asks {
            frames: Box::new(|_, _, _| None),
            pick: Box::new(|_, _| None),
            sample: Box::new(|_| None),
        }
    }
}

/// Native editors may request frames on worker threads. Each checkout owns
/// its pixels until check-in, even when multiple images are held at once.
pub(crate) struct Session {
    /// Only DO_DIALOG and USER_CHANGED_PARAM can request layer parameters here.
    pub(super) layer_checkouts: bool,
    pub(super) disabled: bool,
    controls: bae_aex_host::ipc::ParamControls,
    /// Actual, possibly interpolated data before an editor takes control.
    original: std::collections::BTreeMap<usize, Vec<u8>>,
    /// The parameters it set through their streams, not in the list it was given.
    streamed: std::collections::BTreeSet<u32>,
    frames: std::sync::Mutex<Frames>,
    pick: std::sync::Mutex<Pick>,
    sample: std::sync::Mutex<Option<Sample>>,
    origin: Option<[i32; 2]>,
    /// Where the pointer is.
    pointer: ae::PF_Point,
    buffers: std::sync::Mutex<std::collections::HashMap<usize, Vec<u8>>>,
}

impl Session {
    pub(crate) fn new(asks: Asks) -> Self {
        Self {
            disabled: false,
            controls: Default::default(),
            original: Default::default(),
            streamed: Default::default(),
            layer_checkouts: false,
            frames: std::sync::Mutex::new(asks.frames),
            pick: std::sync::Mutex::new(asks.pick),
            sample: std::sync::Mutex::new(Some(asks.sample)),
            origin: None,
            pointer: ae::PF_Point { h: 0, v: 0 },
            buffers: Default::default(),
        }
    }

    pub(crate) fn pixels(&self, time: LayerTime, scale: u32) -> Option<([u32; 2], Vec<u8>)> {
        self.preview(time, scale, None)
    }

    pub(crate) fn preview(
        &self,
        time: LayerTime,
        scale: u32,
        item: Option<ItemView>,
    ) -> Option<([u32; 2], Vec<u8>)> {
        let (size, bytes) = self.frames.lock().ok()?(time, scale, item)?;
        let [w, h] = size;
        let len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        (len > 0 && len == bytes.len()).then_some((size, bytes))
    }

    pub(super) fn checkout(
        &self,
        param: u32,
        layer: LayerInfo,
        at: LayerTime,
    ) -> Option<ae::PF_LayerDef> {
        let comp_time = LayerTime {
            time: ((layer.start + at.seconds() * layer.stretch) * f64::from(at.scale)).round() as _,
            ..at
        };
        let ([width, height], packed) =
            self.preview(comp_time, 1, (param != 0).then_some(ItemView::Layer(param)))?;
        let mut pixels = vec![0; Depth::Eight.world_bytes(width, height)];
        let rows = pixels.chunks_exact_mut(Depth::Eight.row_bytes(width));
        for (to, from) in rows.zip(packed.chunks_exact(width as usize * 4)) {
            to[..from.len()].copy_from_slice(from);
        }
        let world = World {
            width,
            height,
            depth: Depth::Eight,
            origin: [0, 0],
            pixels: &mut pixels,
        }
        .layer();
        self.buffers
            .lock()
            .ok()?
            .insert(world.data as usize, pixels);
        Some(world)
    }

    pub(super) fn checkin(&self, data: usize) {
        if let Ok(mut buffers) = self.buffers.lock() {
            buffers.remove(&data);
        }
    }
}

/// The user picks a colour for the plug-in: `None` if they cancel.
pub(crate) fn pick(title: &str, color: Rgba) -> Option<Rgba> {
    // SAFETY: asked by the plug-in, during its command.
    let session = unsafe { running() }?.dialog.as_deref()?;
    let mut pick = session.pick.lock().ok()?;
    pick(title, color)
}

pub(crate) fn global(at: ae::PF_Point) -> ae::PF_Point {
    // SAFETY: as in `pick`. Keep the old local result for a headless caller.
    let origin = unsafe { running() }
        .and_then(|c| c.dialog.as_ref()?.origin)
        .unwrap_or_default();
    ae::PF_Point {
        h: at.h.saturating_add(origin[0]),
        v: at.v.saturating_add(origin[1]),
    }
}

pub(crate) fn sample(at: [i32; 2], side: u16) -> Option<Rgba> {
    // SAFETY: as in `pick`. Only actual window events have an origin.
    let session = unsafe { running() }?.dialog.as_deref()?;
    session.origin?;
    // A plug-in looping over pixels must not stall the editor queue.
    let mut read = session.sample.lock().ok()?.take()?;
    read(bae_aex_host::ui::ScreenArea { point: at, side })
}

/// Where the pointer is during an event.
pub(crate) fn pointer() -> Option<ae::PF_Point> {
    // SAFETY: as in `pick`.
    Some(unsafe { running() }?.dialog.as_deref()?.pointer)
}

#[cfg(windows)]
pub(crate) static OWNER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
pub(crate) fn owner() -> Option<*mut c_void> {
    let hwnd = OWNER.load(Ordering::Relaxed) as *mut c_void;
    // SAFETY: IsWindow checks an opaque handle even if the editor closed.
    (!hwnd.is_null() && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) } != 0)
        .then_some(hwnd)
}

#[cfg(windows)]
pub(crate) unsafe extern "C" fn main_hwnd(out: *mut c_void) -> ae::A_Err {
    // SAFETY: this suite takes the same HWND out pointer as get_platform_data.
    unsafe { get_platform_data(std::ptr::null_mut(), ae::PF_PlatData_MAIN_WND as _, out) }
}

/// Only UI runners have a host application to activate. Remember the original
/// parent before loading a plug-in, not whoever adopts an orphaned process.
#[cfg(target_os = "macos")]
pub(crate) static HOST_APP: std::sync::OnceLock<i32> = std::sync::OnceLock::new();

/// An application that can show windows, without an icon in the Dock.
#[cfg(target_os = "macos")]
pub(crate) fn application() -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send};
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}
    // SAFETY: serve() runs on the process main thread. AppKit owns the
    // shared application.
    unsafe {
        HOST_APP.get_or_init(|| libc::getppid());
        let app = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy: 1isize];
        app
    }
}

/// Its windows come to the front.
#[cfg(target_os = "macos")]
pub(crate) fn activate() {
    let app = application();
    // SAFETY: as in `application`.
    unsafe {
        let _: () = objc2::msg_send![app, activateIgnoringOtherApps: true];
    }
}

pub(super) fn ui(def: &ae::PF_ParamDef) -> ParamUi {
    // SAFETY: the selector or PF_UpdateParamUI caller owns the strings.
    let (choices, caption) = unsafe {
        match def.param_type {
            ae::PF_Param_POPUP => (
                Some(
                    c_str(def.u.pd.u.namesptr)
                        .split('|')
                        .map(String::from)
                        .collect(),
                ),
                None,
            ),
            ae::PF_Param_BUTTON => (None, Some(c_str(def.u.button_d.u.namesptr))),
            _ => (None, None),
        }
    };
    ParamUi {
        size: (def.ui_flags & (ae::PF_PUI_TOPIC | ae::PF_PUI_CONTROL) as i32 != 0)
            .then_some([def.ui_width, def.ui_height]),
        name: c_text(&def.name_do_not_use_directly),
        disabled: def.ui_flags & ae::PF_PUI_DISABLED as i32 != 0,
        hidden: def.ui_flags & ae::PF_PUI_INVISIBLE as i32 != 0,
        choices,
        keyed_choices: None,
        caption,
    }
}

pub(crate) fn update(call: &mut Call, index: u32, def: &ae::PF_ParamDef) {
    if let Some(session) = &mut call.dialog
        && let Some(frame) = &call.frame
        && frame
            .defs
            .get(index as usize)
            .is_some_and(|d| d.param_type == def.param_type)
    {
        session.controls.insert(index, ui(def));
    }
}

/// Dynamic Stream edits are only allowed on this effect during an interaction.
pub(crate) fn control(call: &mut Call, i: usize) -> Option<&mut ParamUi> {
    let controls = &mut call.dialog.as_mut()?.controls;
    let def = call.frame.as_ref()?.defs.get(i)?;
    Some(controls.entry(i as u32).or_insert_with(|| ui(def)))
}

/// AEGP writes target the same parameter list as USER_CHANGED_PARAM.
pub(crate) fn set_stream(call: &mut Call, i: usize, v: &ae::AEGP_StreamVal2) -> Option<()> {
    call.dialog.as_ref()?;
    let frame = call.frame.as_mut()?;
    if frame.defs.get(i)?.param_type == ae::PF_Param_ARBITRARY_DATA {
        // SAFETY: such a parameter's value.
        if unsafe { v.arbH }.is_null() {
            return None;
        }
        // (A copy: the plug-in may use its own again, or dispose of it.)
        // SAFETY: such a parameter has a handle, and the module that made the frame outlives it.
        let copy = unsafe { frame.module.as_ref()?.copy(i, v.arbH.cast())? };
        frame.arbitrary.push((i, copy));
        let def = &mut frame.defs[i];
        def.u.arb_d.value = copy;
        // SAFETY: after setup the union stores change flags.
        unsafe { def.uu.change_flags |= ae::PF_ChangeFlag_CHANGED_VALUE as i32 };
        call.dialog.as_mut()?.streamed.insert(i as u32);
        return Some(());
    }
    let def = frame.defs.get_mut(i)?;
    // SAFETY: the stream's type selects the union member. Interactive
    // selectors use full resolution, as do AEGP points.
    let value = unsafe {
        match def.param_type {
            ae::PF_Param_SLIDER => ParamValue::Int(v.one_d as _),
            ae::PF_Param_FLOAT_SLIDER | ae::PF_Param_FIX_SLIDER | ae::PF_Param_ANGLE => {
                ParamValue::Float(v.one_d)
            }
            ae::PF_Param_CHECKBOX => ParamValue::Bool(v.one_d != 0.0),
            ae::PF_Param_POPUP => ParamValue::Choice(v.one_d as _),
            ae::PF_Param_COLOR => {
                let c = v.color;
                ParamValue::Color([c.redF, c.greenF, c.blueF, c.alphaF])
            }
            ae::PF_Param_POINT => ParamValue::Point([v.two_d.x, v.two_d.y]),
            ae::PF_Param_POINT_3D => ParamValue::Point3([v.three_d.x, v.three_d.y, v.three_d.z]),
            _ => return None,
        }
    };
    set_value(def, &value);
    // SAFETY: after setup the union stores change flags.
    unsafe { def.uu.change_flags |= ae::PF_ChangeFlag_CHANGED_VALUE as i32 };
    if let Some(session) = &mut call.dialog {
        session.streamed.insert(i as u32);
    }
    Some(())
}

fn restore(def: &mut ae::PF_ParamDef, u: &ParamUi, strings: &mut Vec<CString>) {
    if let Some(size) = u.size
        && def.ui_flags & (ae::PF_PUI_TOPIC | ae::PF_PUI_CONTROL) as i32 != 0
    {
        [def.ui_width, def.ui_height] = size;
    }
    for (flag, set) in [
        (ae::PF_PUI_DISABLED, u.disabled),
        (ae::PF_PUI_INVISIBLE, u.hidden),
    ] {
        if set {
            def.ui_flags |= flag as i32;
        } else {
            def.ui_flags &= !(flag as i32);
        }
    }
    let name = &mut def.name_do_not_use_directly;
    name.fill(0);
    let said = platform_text_in(&u.name, name.len());
    for (dst, b) in name.iter_mut().zip(said) {
        *dst = b as c_char;
    }
    let mut keep = |s: &str| {
        let owned = CString::new(to_platform_text(s)).unwrap_or_default();
        let ptr = owned.as_ptr();
        strings.push(owned);
        ptr
    };
    if def.param_type == ae::PF_Param_POPUP
        && let Some(items) = &u.choices
    {
        def.u.pd.num_choices = items.len() as _;
        def.u.pd.u.namesptr = keep(&items.join("|"));
    }
    if def.param_type == ae::PF_Param_BUTTON
        && let Some(label) = &u.caption
    {
        def.u.button_d.u.namesptr = keep(label);
    }
}

impl Module {
    /// The effect, loaded for one UI command ([`Self::answer`]) in window `owner`: the
    /// parent must be available even during setup.
    pub fn for_dialog(plugin: &Path, effect: usize, owner: usize) -> Result<Self, Error> {
        #[cfg(windows)]
        OWNER.store(owner, Ordering::Relaxed);
        #[cfg(not(windows))]
        let _ = owner;
        #[cfg(target_os = "macos")]
        activate();
        Self::load(plugin, effect)
    }

    /// What BAE sent of the comp and the effect's parameters with `dialog`.
    pub(super) fn around(dialog: &Dialog) -> Around<'_> {
        Around {
            values: &dialog.values,
            comp: &dialog.comp,
            context: &dialog.context,
            depth: Depth::Eight,
        }
    }

    /// Runs a UI command of the effect.
    pub fn answer(&self, dialog: Dialog, asks: Asks) -> Result<DialogResult, Error> {
        // What it opens belongs to BAE's window, which has the keys again when that closes.
        #[cfg(windows)]
        OWNER.store(dialog.owner, Ordering::Relaxed);
        if dialog.action == DialogAction::About {
            let out = self.command(ae::PF_Cmd_ABOUT as u32, "ABOUT", &mut Call::default())?;
            return Ok(DialogResult {
                message: c_text(&out.return_msg),
                ..Default::default()
            });
        }
        let (when, size) = Self::when_of(&dialog);
        let around = Some(Self::around(&dialog));
        let mut instance = self.instance_in(1, &when, size, &dialog.context.kept, around)?;
        if dialog.action == DialogAction::New {
            let kept = self.flattened(&mut instance);
            self.forget(instance);
            return Ok(DialogResult {
                kept: kept?.map(bae_aex_host::ipc::KeptData),
                ..Default::default()
            });
        }
        if dialog.action == DialogAction::Files {
            let said = self
                .interactive_call(&instance, when, size, &dialog, asks)
                .and_then(|mut call| {
                    let said = self.files_needed(&mut call, when);
                    self.end_frame(&mut call, said)
                });
            self.forget(instance);
            return Ok(DialogResult {
                message: said?,
                ..Default::default()
            });
        }
        let first = dialog.action == DialogAction::First;
        if first && !instance.asks_dialog.get() {
            self.forget(instance);
            return Ok(DialogResult::default());
        }
        // Which controls to show is no change.
        let watched = !matches!(dialog.action, DialogAction::Update | DialogAction::Added);
        let before = (watched && !first).then(|| self.flattened(&mut instance));
        let mut result = self
            .interactive_call(&instance, when, size, &dialog, asks)
            .and_then(|mut call| {
                let result = self.run_dialog(&mut call, when, dialog.action);
                instance.sequence = call.sequence;
                self.end_frame(&mut call, result)
            });
        if let (Some(Ok(before)), Ok(result)) = (before, &mut result) {
            let edited = !result.values.is_empty();
            result.kept = self.changed(&mut instance, &before, edited);
        }
        match &mut result {
            Ok(result) if dialog.action == DialogAction::Added => {
                result.asks_dialog = instance.asks_dialog.get();
            }
            Ok(result) if first && !result.refused => {
                let kept = self.flattened(&mut instance).ok().flatten();
                result.kept = kept.map(bae_aex_host::ipc::KeptData);
            }
            _ => {}
        }
        self.forget(instance);
        result
    }

    /// When it happens, and the size of the effect's input.
    pub(super) fn when_of(dialog: &Dialog) -> (When, [i32; 2]) {
        let when = When {
            at: dialog.at,
            layer: dialog.layer,
            scale: 1.0,
            linear: false,
            asked: None,
        };
        (when, layer_size(when.layer.bounds, false, [1, 1], 1.0))
    }

    /// The call of a command that is not about a frame.
    pub(super) fn interactive_call(
        &self,
        instance: &Instance,
        when: When,
        [w, h]: [i32; 2],
        dialog: &Dialog,
        asks: Asks,
    ) -> Result<Call, Error> {
        if dialog.values.len() + 1 != self.params.len() {
            return Err(load_error("effect parameters changed since registration"));
        }
        let world = |pixels| World {
            width: w as u32,
            height: h as u32,
            depth: Depth::Eight,
            origin: [0, 0],
            pixels,
        };
        let mut call = self.frame_call(
            instance,
            when,
            &dialog.values,
            &mut world(&mut []),
            &mut [],
            &mut [],
            &dialog.comp,
            &dialog.context,
            &mut world(&mut []),
        )?;
        let frame = call.frame.as_mut().unwrap();
        // Interactive selectors carry geometry, not a render buffer.
        frame.input.data = std::ptr::null_mut();
        frame.output.data = std::ptr::null_mut();
        let mut session = Session::new(asks);
        session.disabled = dialog.disabled;
        for (i, def) in frame.defs.iter_mut().enumerate() {
            // The same union holds the disk id during PARAMS_SETUP only.
            def.uu.change_flags = 0;
            if i == 0 || def.param_type == ae::PF_Param_LAYER {
                def.u.ld.data = std::ptr::null_mut();
            }
            if def.param_type == ae::PF_Param_ARBITRARY_DATA
                && let Some(handle) = self.for_edit(i, def)
            {
                frame.arbitrary.push((i, handle));
            }
            if let Some(u) = dialog.controls.get(&(i as u32)) {
                restore(def, u, &mut call.strings);
            }
            if def.param_type == ae::PF_Param_ARBITRARY_DATA
                && dialog.action.may_take_long()
                && dialog.action != DialogAction::First
            {
                // SAFETY: the plugin owns this arbitrary handle until end_frame.
                let handle = unsafe { def.u.arb_d.value };
                if !handle.is_null()
                    && let Ok(bytes) = self.flatten(i, handle)
                {
                    session.original.insert(i, bytes);
                }
            }
        }
        if let DialogAction::Event(event) = dialog.action {
            session.pointer = events::point(event.point);
            session.origin = event.screen_origin;
        }
        call.dialog = Some(Box::new(session));
        Ok(call)
    }

    fn run_dialog(
        &self,
        call: &mut Call,
        when: When,
        action: DialogAction,
    ) -> Result<DialogResult, Error> {
        let mut data = self.frame_in_data(call, when);
        let frame = call.frame.as_mut().unwrap();
        let changed = |i: u32| {
            (
                ae::PF_Cmd_USER_CHANGED_PARAM,
                "USER_CHANGED_PARAM",
                ae::PF_UserChangedParamExtra {
                    param_index: i as _,
                },
            )
        };
        let command = match action {
            DialogAction::Button(i)
                if frame.defs.get(i as usize).is_some_and(|d| {
                    d.param_type == ae::PF_Param_BUTTON
                        && d.flags & ae::PF_ParamFlag_SUPERVISE as i32 != 0
                        && d.ui_flags & (ae::PF_PUI_DISABLED | ae::PF_PUI_INVISIBLE) as i32 == 0
                }) =>
            {
                Some(changed(i))
            }
            DialogAction::Changed(i)
                if frame
                    .defs
                    .get(i as usize)
                    .is_some_and(|d| d.flags & ae::PF_ParamFlag_SUPERVISE as i32 != 0) =>
            {
                Some(changed(i))
            }
            DialogAction::Update | DialogAction::Added | DialogAction::New => None,
            DialogAction::First => Some((
                ae::PF_Cmd_DO_DIALOG,
                "DO_DIALOG",
                ae::PF_UserChangedParamExtra { param_index: 0 },
            )),
            DialogAction::Options if self.caps().has_dialog => Some((
                ae::PF_Cmd_DO_DIALOG,
                "DO_DIALOG",
                ae::PF_UserChangedParamExtra { param_index: 0 },
            )),
            _ => return Err(load_error("unavailable effect control")),
        };
        let before: Vec<_> = frame.defs.iter().map(ui).collect();
        let mut list: Vec<_> = frame
            .defs
            .iter_mut()
            .map(|d| d as *mut _)
            .chain([std::ptr::null_mut()])
            .collect();
        let mut result = DialogResult::default();
        let mut rerender = false;
        let interaction = events::During::begin();
        if let Some((cmd, name, mut extra)) = command {
            call.dialog.as_mut().unwrap().layer_checkouts = true;
            let extra = match cmd {
                ae::PF_Cmd_DO_DIALOG => std::ptr::null_mut(),
                _ => (&raw mut extra).cast(),
            };
            let out = match self.run(
                cmd as u32,
                name,
                &mut data,
                list.as_mut_ptr(),
                std::ptr::null_mut(),
                extra,
            ) {
                Err(Error::Plugin { code, message, .. })
                    if code == ae::PF_Interrupt_CANCEL as i32 && message.is_empty() =>
                {
                    return Ok(DialogResult {
                        refused: action == DialogAction::First,
                        ..Default::default()
                    });
                }
                Err(Error::Plugin { message, .. }) if action == DialogAction::First => {
                    return Ok(DialogResult {
                        refused: true,
                        message,
                        is_error: true,
                        ..Default::default()
                    });
                }
                // (AE shows it, and what the plug-in was at is not done.)
                Err(Error::Plugin { message, .. }) if !message.is_empty() => {
                    return Ok(DialogResult {
                        message,
                        is_error: true,
                        ..Default::default()
                    });
                }
                result => result?,
            };
            call.dialog.as_mut().unwrap().layer_checkouts = false;
            rerender = out.out_flags as u32 & ae::PF_OutFlag_FORCE_RERENDER as u32 != 0;
            result.message = c_text(&out.return_msg);
            result.is_error = out.out_flags as u32 & ae::PF_OutFlag_DISPLAY_ERROR_MESSAGE as u32
                != 0
                && !result.message.is_empty();
            if !out.sequence_data.is_null() {
                call.sequence = out.sequence_data;
                data.sequence_data = out.sequence_data;
            }
        }
        // UPDATE_PARAMS_UI may only update cosmetics. Capture authored data first.
        result.values = self.edited(call, rerender)?;
        if action == DialogAction::First {
            let streamed = &call.dialog.as_ref().unwrap().streamed;
            result.values.retain(|(i, _)| streamed.contains(i));
        }
        self.update_params_ui(&mut data, &mut list)?;
        result.info = interaction.take_info();
        result.controls = Self::changed_controls(call, &before);
        Ok(result)
    }

    /// The files it needs besides the project's, as it says them (one to a line).
    fn files_needed(&self, call: &mut Call, when: When) -> Result<String, Error> {
        let mut data = self.frame_in_data(call, when);
        let defs = &mut call.frame.as_mut().unwrap().defs;
        let mut list: Vec<_> = defs
            .iter_mut()
            .map(|d| d as *mut _)
            .chain([std::ptr::null_mut()])
            .collect();
        let mut extra = ae::PF_ExtDependenciesExtra {
            check_type: ae::PF_DepCheckType_ALL_DEPENDENCIES as _,
            dependencies_strH: std::ptr::null_mut(),
        };
        self.run(
            ae::PF_Cmd_GET_EXTERNAL_DEPENDENCIES as u32,
            "GET_EXTERNAL_DEPENDENCIES",
            &mut data,
            list.as_mut_ptr(),
            std::ptr::null_mut(),
            (&raw mut extra).cast(),
        )?;
        let handle = extra.dependencies_strH;
        // SAFETY: none, or a handle of the runner's.
        let Some(block) = (unsafe { block(handle) }) else {
            return Ok(String::new());
        };
        // (Its end may be missing.)
        let mut text = block.bytes().to_vec();
        text.push(0);
        let said = c_str(text.as_ptr().cast());
        // SAFETY: made for the host, which has it now.
        unsafe { host_dispose_handle(handle) };
        Ok(said)
    }

    /// The values the plug-in changed.
    pub(super) fn edited(&self, call: &Call, rerender: bool) -> Result<Vec<(u32, Value)>, Error> {
        let mut values = Vec::new();
        let frame = call.frame.as_ref().unwrap();
        for (i, def) in frame.defs.iter().enumerate().skip(1) {
            // SAFETY: after setup this union holds the change flags.
            if unsafe { def.uu.change_flags } & ae::PF_ChangeFlag_CHANGED_VALUE as i32 != 0
                && let Some(value) = self.edited_value(i, def)?
            {
                if def.param_type == ae::PF_Param_ARBITRARY_DATA
                    && let Value::Bytes(bytes) = &value
                    && self.unchanged_arbitrary(frame, i, bytes)
                {
                    continue;
                }
                values.push((i as u32, value));
            } else if rerender
                && def.param_type == ae::PF_Param_ARBITRARY_DATA
                && let Some(old) = call.dialog.as_ref().unwrap().original.get(&i)
            {
                // Some editors mutate the handle and only ask for a rerender.
                // SAFETY: the type selects this member, still live here.
                let handle = unsafe { def.u.arb_d.value };
                if !handle.is_null()
                    && let Ok(bytes) = self.flatten(i, handle)
                    && bytes != *old
                {
                    values.push((i as u32, Value::Bytes(bytes.into())));
                }
            }
        }
        Ok(values)
    }

    /// Asks which controls to show, if the plug-in wants to say.
    pub(super) fn update_params_ui(
        &self,
        data: &mut ae::PF_InData,
        params: &mut [*mut ae::PF_ParamDef],
    ) -> Result<(), Error> {
        if self.caps().send_update_params_ui {
            self.run(
                ae::PF_Cmd_UPDATE_PARAMS_UI as u32,
                "UPDATE_PARAMS_UI",
                data,
                params.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )?;
        }
        Ok(())
    }

    /// The controls that are not as `before`.
    pub(super) fn changed_controls(
        call: &mut Call,
        before: &[ParamUi],
    ) -> bae_aex_host::ipc::ParamControls {
        let mut controls = bae_aex_host::ipc::ParamControls::new();
        for (i, def) in call.frame.as_ref().unwrap().defs.iter().enumerate().skip(1) {
            let index = i as u32;
            let after = call
                .dialog
                .as_mut()
                .unwrap()
                .controls
                .remove(&index)
                .unwrap_or_else(|| ui(def));
            if after != before[i] {
                controls.insert(index, after);
            }
        }
        controls
    }

    fn edited_value(&self, i: usize, def: &ae::PF_ParamDef) -> Result<Option<Value>, Error> {
        let u = &def.u;
        // SAFETY: read the member selected by the parameter type, flatten
        // arbitrary values before the frame's handles are disposed.
        unsafe {
            Ok(Some(match def.param_type {
                ae::PF_Param_SLIDER => Value::Int(i64::from(u.sd.value)),
                ae::PF_Param_FIX_SLIDER => Value::Float(unfixed(u.fd.value)),
                ae::PF_Param_FLOAT_SLIDER => Value::Float(u.fs_d.value),
                ae::PF_Param_ANGLE => Value::Float(unfixed(u.ad.value)),
                ae::PF_Param_CHECKBOX => Value::Bool(u.bd.value != 0),
                ae::PF_Param_POPUP => Value::Int(i64::from(u.pd.value)),
                ae::PF_Param_COLOR => {
                    let c = float_color(def);
                    Value::Color([c.red, c.green, c.blue, c.alpha].map(f64::from))
                }
                ae::PF_Param_POINT => Value::Vec2([unfixed(u.td.x_value), unfixed(u.td.y_value)]),
                ae::PF_Param_POINT_3D => Value::Vec3([
                    u.point3d_d.x_value,
                    u.point3d_d.y_value,
                    u.point3d_d.z_value,
                ]),
                ae::PF_Param_ARBITRARY_DATA => Value::Bytes(self.flatten(i, u.arb_d.value)?.into()),
                _ => return Ok(None),
            }))
        }
    }
}
#[cfg(test)]
pub(super) mod tests {
    use super::super::kept::packed;
    use super::*;
    use bae_aex_host::ipc::Kept;
    use std::sync::atomic::AtomicUsize;

    unsafe extern "C" fn texture_editor(
        cmd: ae::PF_Cmd,
        input: *mut ae::PF_InData,
        output: *mut ae::PF_OutData,
        _: ae::PF_ParamList,
        _: *mut ae::PF_LayerDef,
        _: *mut c_void,
    ) -> ae::PF_Err {
        // SAFETY: the test host supplies each command's arguments. Both worlds
        // must stay readable until their respective check-ins.
        unsafe {
            let (i, o) = (&mut *input, &mut *output);
            match cmd as u32 {
                c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                    o.out_flags = ae::PF_OutFlag_I_DO_DIALOG as _;
                }
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    for id in [17, 93] {
                        let mut def: ae::PF_ParamDef = std::mem::zeroed();
                        def.uu.id = id;
                        def.param_type = ae::PF_Param_LAYER;
                        def.flags = ae::PF_ParamFlag_SUPERVISE as _;
                        i.inter.add_param.unwrap()(i.effect_ref, -1, &mut def);
                    }
                    o.num_params = 3;
                }
                c if c == ae::PF_Cmd_DO_DIALOG as u32
                    || c == ae::PF_Cmd_USER_CHANGED_PARAM as u32 =>
                {
                    let mut defs: [ae::PF_ParamDef; 3] = std::mem::zeroed();
                    for (n, def) in defs.iter_mut().enumerate() {
                        let err =
                            i.inter.checkout_param.unwrap()(i.effect_ref, n as _, 3, 1, 30, def);
                        if err != 0 {
                            return err;
                        }
                    }
                    let [own, empty, texture] = defs.map(|d| d.u.ld);
                    let correct = empty.data.is_null()
                        && !own.data.is_null()
                        && !texture.data.is_null()
                        && (own.width, texture.width) == (1, 2)
                        && *own.data.cast::<u8>().add(1) == 11
                        && *texture.data.cast::<u8>().add(5) == 72;
                    o.return_msg[0] = if correct { b'Y' } else { b'N' } as _;
                    for def in &mut defs {
                        i.inter.checkin_param.unwrap()(i.effect_ref, def);
                    }
                }
                _ => {}
            }
        }
        0
    }

    #[test]
    fn an_editor_can_hold_the_input_and_a_selected_texture_at_the_same_time() {
        let module = set_up("TextureEditor", texture_editor);
        for action in [DialogAction::Options, DialogAction::Changed(2)] {
            let mut question = dialog(action, vec![ParamValue::Layer(0), ParamValue::Layer(7)]);
            question.layer.start = 1.0;
            question.layer.stretch = 2.0;
            let asks = Asks {
                frames: Box::new(|at, scale, view| match (view, at.time, at.scale, scale) {
                    (None, 36, 30, 1) => Some(([1, 1], vec![255, 11, 0, 0])),
                    (Some(ItemView::Layer(2)), 36, 30, 1) => {
                        Some(([2, 1], vec![255, 0, 0, 0, 255, 72, 0, 0]))
                    }
                    _ => None,
                }),
                ..Asks::none()
            };
            let done = module.answer(question, asks).unwrap();
            assert_eq!(done.message, "Y");
        }
    }

    // AGAIN belongs to the whole runner. Keep each mock's request and the
    // matching read together even when the test harness runs dialogs in parallel.
    pub(in crate::host) fn rerender_requests() -> std::sync::MutexGuard<'static, ()> {
        static REQUESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        REQUESTS.lock().unwrap()
    }

    /// The effect `entry` as if it were a plug-in's.
    pub(in crate::host) fn set_up(name: &str, entry: EntryPoint) -> Module {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let process = std::process::id();
        let dir = std::env::temp_dir().join(format!("bae-aex-{name}-{process}-{number}"));
        let path = dir.join(format!("{name}.plugin"));
        bae_aex_host::testing::effect_bundle(&path, name, name, 1);
        let descriptor = read_plugin(&path).unwrap().effects[0].clone();
        std::fs::remove_dir_all(dir).unwrap();
        #[cfg(unix)]
        let this = libloading::os::unix::Library::this();
        #[cfg(windows)]
        let this = libloading::os::windows::Library::this().unwrap();
        Module::set_up(entry, descriptor, this.into()).unwrap()
    }

    /// `action` on a small layer, with the parameters at `values`.
    pub(in crate::host) fn dialog(action: DialogAction, values: Vec<ParamValue>) -> Dialog {
        Dialog {
            disabled: false,
            action,
            instance: 1,
            owner: 0,
            at: FrameTime {
                time: 0,
                step: 1,
                scale: 30,
            },
            layer: LayerInfo {
                start: 0.0,
                in_point: 0.0,
                out_point: 5.0,
                stretch: 1.0,
                draft: false,
                pixel_aspect: 1.0,
                duration: 5.0,
                adjustment: false,
                three_d: false,
                solid: false,
                bounds: [0.0, 0.0, 64.0, 32.0],
                comp_background: [0.0; 3],
                to_world: None,
                kind: LayerKind::Av,
                id: 1,
            },
            values,
            controls: Default::default(),
            comp: Vec::new(),
            context: FrameContext::default(),
        }
    }

    #[test]
    fn global_setup_reports_the_running_effect_version() {
        unsafe extern "C" fn report(
            cmd: ae::PF_Cmd,
            _: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            _: ae::PF_ParamList,
            _: *mut ae::PF_LayerDef,
            _: *mut c_void,
        ) -> ae::PF_Err {
            if cmd as u32 == ae::PF_Cmd_GLOBAL_SETUP as u32 {
                // SAFETY: the host supplies the output for this command.
                unsafe { (*output).my_version = (2 << 26) | (3 << 19) | (4 << 15) | 9 };
            }
            0
        }
        let module = set_up("Reported", report);
        let v = module.descriptor.version;
        assert_eq!((v.major, v.minor, v.build), (19, 4, 9));
        let silent = set_up("Silent", presets);
        assert_eq!(silent.descriptor.version.major, 1);
    }

    /// An effect with a preset menu (1, watched) that sets slider 2 to ten times
    /// its choice, and shows slider 3 only with the second preset.
    unsafe extern "C" fn presets(
        cmd: ae::PF_Cmd,
        in_data: *mut ae::PF_InData,
        out_data: *mut ae::PF_OutData,
        params: ae::PF_ParamList,
        _: *mut ae::PF_LayerDef,
        extra: *mut c_void,
    ) -> ae::PF_Err {
        // SAFETY: the host's structs of each command.
        unsafe {
            let (i, o) = (&mut *in_data, &mut *out_data);
            match cmd as u32 {
                c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                    o.out_flags = ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI as _;
                }
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    let add = i.inter.add_param.unwrap();
                    let mut menu: ae::PF_ParamDef = std::mem::zeroed();
                    menu.param_type = ae::PF_Param_POPUP;
                    menu.flags = ae::PF_ParamFlag_SUPERVISE as _;
                    menu.u.pd.num_choices = 2;
                    menu.u.pd.u.namesptr = c"One|Two".as_ptr();
                    add(i.effect_ref, -1, &mut menu);
                    let mut slider: ae::PF_ParamDef = std::mem::zeroed();
                    slider.param_type = ae::PF_Param_FLOAT_SLIDER;
                    add(i.effect_ref, -1, &mut slider);
                    add(i.effect_ref, -1, &mut slider);
                    o.num_params = 4;
                }
                c if c == ae::PF_Cmd_USER_CHANGED_PARAM as u32 => {
                    let changed = (*extra.cast::<ae::PF_UserChangedParamExtra>()).param_index;
                    assert_eq!(changed, 1);
                    let choice = (**params.add(1)).u.pd.value;
                    let slider = &mut **params.add(2);
                    slider.u.fs_d.value = f64::from(choice) * 10.0;
                    if choice == 2 {
                        o.out_flags = ae::PF_OutFlag_FORCE_RERENDER as _;
                    }
                    slider.uu.change_flags = ae::PF_ChangeFlag_CHANGED_VALUE as _;
                }
                c if c == ae::PF_Cmd_UPDATE_PARAMS_UI as u32 => {
                    let mut suite = std::ptr::null();
                    let basic = &*i.pica_basicP;
                    let name = ae::kPFParamUtilsSuite.as_ptr().cast();
                    let version = ae::kPFParamUtilsSuiteVersion3 as _;
                    assert_eq!(basic.AcquireSuite.unwrap()(name, version, &mut suite), 0);
                    let suite = &*suite.cast::<ae::PF_ParamUtilsSuite3>();
                    let mut shown = **params.add(3);
                    shown.ui_flags = match (**params.add(1)).u.pd.value {
                        2 => 0,
                        _ => ae::PF_PUI_INVISIBLE as _,
                    };
                    suite.PF_UpdateParamUI.unwrap()(i.effect_ref, 3, &shown);
                }
                _ => {}
            }
        }
        0
    }

    #[test]
    fn an_effect_writes_info_during_a_preset_change_and_update() {
        unsafe extern "C" fn entry(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            layer: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the command supplies the list and the host's suite table.
            unsafe {
                let result = presets(cmd, input, output, params, layer, extra);
                let changed = cmd as u32 == ae::PF_Cmd_USER_CHANGED_PARAM as u32;
                let update = cmd as u32 == ae::PF_Cmd_UPDATE_PARAMS_UI as u32;
                if changed || update {
                    let app: &ae::PF_AdvAppSuite2 =
                        events::tests::suite(&*input, ae::kPFAdvAppSuite, 2);
                    let choice = (**params.add(1)).u.pd.value;
                    let (a, b, c) = (c"One".as_ptr(), c"Two".as_ptr(), c"Three".as_ptr());
                    if changed {
                        app.PF_InfoDrawColor.unwrap()(ae::PF_Pixel {
                            red: 12,
                            green: 24,
                            blue: 36,
                            alpha: 255,
                        });
                        app.PF_InfoDrawText.unwrap()(a, b);
                    } else if choice == 2 {
                        app.PF_InfoDrawText3Plus.unwrap()(a, b, a, c, b);
                        app.PF_AppendInfoText.unwrap()(c"!".as_ptr());
                    } else if (**params.add(2)).u.fs_d.value == 1.0 {
                        app.PF_InfoDrawText3.unwrap()(a, b, c);
                    }
                }
                result
            }
        }
        let module = set_up("Info", entry);
        let ask = |action, choice, slider| {
            let values = vec![
                ParamValue::Choice(choice),
                ParamValue::Float(slider),
                ParamValue::Float(0.0),
            ];
            module
                .answer(dialog(action, values), Asks::none())
                .unwrap()
                .info
        };
        let _requests = rerender_requests();
        let one = ask(DialogAction::Changed(1), 1, 0.0).unwrap();
        assert_eq!(one.lines, ["One", "Two"]);
        assert_eq!(one.color, Some([12, 24, 36, 255]));
        let two = ask(DialogAction::Changed(1), 2, 0.0).unwrap();
        assert!(wants_frames_again());
        assert_eq!(two.lines, ["One", "One Two", "Two Three!"]);
        assert_eq!(two.color, one.color);
        let updated = ask(DialogAction::Update, 1, 1.0).unwrap();
        assert_eq!(updated.lines, ["One", "Two", "Three"]);
        assert_eq!(updated.color, None);
        assert_eq!(ask(DialogAction::Update, 1, 0.0), None);
    }

    /// The plug-in hears that its menu changed, and answers with the slider the
    /// preset sets and what it shows now; asked only for that, it says nothing
    /// about values. A parameter it does not watch is no question.
    #[test]
    fn a_plugin_answers_a_changed_parameter() {
        let module = set_up("Presets", presets);
        let ask = |action, choice, controls| {
            let values = vec![
                ParamValue::Choice(choice),
                ParamValue::Float(1.0),
                ParamValue::Float(2.0),
            ];
            let dialog = Dialog {
                controls,
                ..dialog(action, values)
            };
            module.answer(dialog, Asks::none())
        };
        let hidden = |r: &DialogResult| {
            let controls = r.controls.iter();
            controls.map(|(i, u)| (*i, u.hidden)).collect::<Vec<_>>()
        };
        let _requests = rerender_requests();
        let first = ask(DialogAction::Changed(1), 1, Default::default()).unwrap();
        assert_eq!(first.values, [(2, Value::Float(10.0))]);
        assert_eq!(hidden(&first), [(3, true)]);
        assert!(!wants_frames_again());
        let second = ask(DialogAction::Changed(1), 2, first.controls).unwrap();
        assert!(wants_frames_again());
        assert_eq!(second.values, [(2, Value::Float(20.0))]);
        assert_eq!(hidden(&second), [(3, false)]);
        let only = ask(DialogAction::Update, 1, Default::default()).unwrap();
        assert!(only.values.is_empty());
        assert_eq!(hidden(&only), [(3, true)]);
        assert!(ask(DialogAction::Changed(2), 1, Default::default()).is_err());
    }

    /// An effect that needs its options dialog. What it does there: a slider's worth.
    unsafe extern "C" fn needs_its_dialog(
        cmd: ae::PF_Cmd,
        in_data: *mut ae::PF_InData,
        out_data: *mut ae::PF_OutData,
        params: ae::PF_ParamList,
        _: *mut ae::PF_LayerDef,
        extra: *mut c_void,
    ) -> ae::PF_Err {
        // SAFETY: the host's structs of each command.
        unsafe {
            let (i, o) = (&mut *in_data, &mut *out_data);
            match cmd as u32 {
                c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                    o.out_flags = ae::PF_OutFlag_I_DO_DIALOG as _;
                }
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    let mut slider: ae::PF_ParamDef = std::mem::zeroed();
                    slider.param_type = ae::PF_Param_FLOAT_SLIDER;
                    i.inter.add_param.unwrap()(i.effect_ref, -1, &mut slider);
                    o.num_params = 2;
                }
                c if c == ae::PF_Cmd_SEQUENCE_SETUP as u32 => {
                    o.sequence_data = packed(&[1]);
                    o.out_flags = ae::PF_OutFlag_SEND_DO_DIALOG as _;
                }
                c if c == ae::PF_Cmd_SEQUENCE_RESETUP as u32 => {
                    // (Nobody looks at it here.)
                    o.out_flags = ae::PF_OutFlag_SEND_DO_DIALOG as _;
                }
                c if c == ae::PF_Cmd_GET_EXTERNAL_DEPENDENCIES as u32 => {
                    let extra = &mut *extra.cast::<ae::PF_ExtDependenciesExtra>();
                    let all = ae::PF_DepCheckType_ALL_DEPENDENCIES as ae::PF_DepCheckType;
                    assert_eq!(extra.check_type, all);
                    extra.dependencies_strH = packed(b"/tables/a.lut\r/b.obj\0");
                }
                c if c == ae::PF_Cmd_DO_DIALOG as u32 => {
                    let slider = &mut **params.add(1);
                    match slider.u.fs_d.value as i32 {
                        1 => return ae::PF_Interrupt_CANCEL as _,
                        2 => {
                            for (to, from) in o.return_msg.iter_mut().zip(b"no licence") {
                                *to = *from as _;
                            }
                            return ae::PF_Err_INTERNAL_STRUCT_DAMAGED as _;
                        }
                        _ => {}
                    }
                    block(i.sequence_data).unwrap().bytes_mut()[0] = 2;
                    slider.u.fs_d.value = 33.0;
                    slider.uu.change_flags |= ae::PF_ChangeFlag_CHANGED_VALUE as i32;
                }
                _ => {}
            }
        }
        0
    }

    /// Asked in SEQUENCE_SETUP, the dialog comes once, when the effect is added. What it keeps
    /// is kept, what it sets in the list it got is not, and without it there is no effect
    /// (AE 26.2.1).
    #[test]
    fn a_new_effect_gets_the_dialog_it_asks_for() {
        let module = set_up("Needs", needs_its_dialog);
        let ask = |action, value| {
            module.answer(dialog(action, vec![ParamValue::Float(value)]), Asks::none())
        };
        let added = ask(DialogAction::Added, 0.0).unwrap();
        assert!(added.asks_dialog && !added.refused && added.kept.is_none());
        assert!(!ask(DialogAction::Update, 0.0).unwrap().asks_dialog);
        let done = ask(DialogAction::First, 0.0).unwrap();
        assert!(!done.refused && done.values.is_empty());
        assert_eq!(done.kept.unwrap().0, [2]);
        let cancelled = ask(DialogAction::First, 1.0).unwrap();
        assert!(cancelled.refused && cancelled.message.is_empty() && cancelled.kept.is_none());
        let failed = ask(DialogAction::First, 2.0).unwrap();
        assert!(failed.refused && failed.message.contains("no licence"));
        // Before a project is packed it says which files it needs.
        let files = ask(DialogAction::Files, 0.0).unwrap();
        assert_eq!(files.message, "/tables/a.lut\r/b.obj");
        // One of a project is only unpacked.
        let mut old = dialog(DialogAction::Added, vec![ParamValue::Float(0.0)]);
        old.context.kept = Kept::new(vec![7]);
        assert!(!module.answer(old, Asks::none()).unwrap().asks_dialog);
    }

    #[test]
    fn a_group_can_request_its_drawing_area_during_the_first_update() {
        unsafe extern "C" fn entry(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            _: *mut ae::PF_LayerDef,
            _: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the test host supplies a definition for each command.
            unsafe {
                let (i, o) = (&*input, &mut *output);
                match cmd as u32 {
                    c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                        o.out_flags =
                            (ae::PF_OutFlag_CUSTOM_UI | ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI) as _;
                    }
                    c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                        let add = i.inter.add_param.unwrap();
                        let mut group: ae::PF_ParamDef = std::mem::zeroed();
                        group.param_type = ae::PF_Param_GROUP_START;
                        group.ui_flags = ae::PF_PUI_TOPIC as _;
                        add(i.effect_ref, -1, &mut group);
                        let mut end: ae::PF_ParamDef = std::mem::zeroed();
                        end.param_type = ae::PF_Param_GROUP_END;
                        add(i.effect_ref, -1, &mut end);
                        o.num_params = 3;
                    }
                    c if c == ae::PF_Cmd_UPDATE_PARAMS_UI as u32 => {
                        let suite: &ae::PF_ParamUtilsSuite3 = events::tests::suite(
                            i,
                            ae::kPFParamUtilsSuite,
                            ae::kPFParamUtilsSuiteVersion3 as _,
                        );
                        let mut group = **params.add(1);
                        if group.ui_height == 0 {
                            (group.ui_width, group.ui_height) = (160, 40);
                            return suite.PF_UpdateParamUI.unwrap()(i.effect_ref, 1, &group);
                        }
                        assert_eq!((group.ui_width, group.ui_height), (160, 40));
                    }
                    _ => {}
                }
            }
            0
        }
        let module = set_up("PresetGroup", entry);
        let mut ask = dialog(
            DialogAction::Update,
            vec![ParamValue::None, ParamValue::None],
        );
        let first = module.answer(ask.clone(), Asks::none()).unwrap();
        assert_eq!(first.controls.len(), 1);
        let bytes = serde_json::to_vec(&first.controls).unwrap();
        ask.controls = serde_json::from_slice(&bytes).unwrap();
        assert!(
            module
                .answer(ask, Asks::none())
                .unwrap()
                .controls
                .is_empty()
        );
    }

    #[test]
    fn dialog_owns_menu_text_and_restores_ui_flags() {
        // SAFETY: zeroed definition, initialized as a popup below.
        let mut param: ae::PF_ParamDef = unsafe { std::mem::zeroed() };
        param.param_type = ae::PF_Param_POPUP;
        let original = ParamUi {
            size: None,
            name: "Style".into(),
            disabled: true,
            hidden: false,
            choices: Some(vec!["First".into(), "(-".into(), "Last".into()]),
            keyed_choices: None,
            caption: None,
        };
        let mut strings = Vec::new();
        restore(&mut param, &original, &mut strings);
        let captured = ui(&param);
        drop(strings);
        assert_eq!(captured, original);
        let mut updated = captured;
        updated.disabled = false;
        updated.hidden = true;
        updated.name = "New".into();
        let mut strings = Vec::new();
        restore(&mut param, &updated, &mut strings);
        assert_eq!(ui(&param), updated);
        // SAFETY: the definition is a popup.
        let num_choices = unsafe { param.u.pd.num_choices };
        assert_eq!(num_choices, 3);
    }
}
