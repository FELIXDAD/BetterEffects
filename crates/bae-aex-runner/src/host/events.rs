//! `PF_Cmd_EVENT`: the controls a plug-in draws itself in Effect Controls, and
//! its handles in the Composition and the Layer panel.
//!
//! AE has a context for each effect shown in each of them, which lives, with the
//! effect's sequence data, from one event to the next: a plug-in may keep in it what is
//! selected or being dragged. So does an [`Editor`].

use super::dialog::{Asks, ui};
use super::*;
use crate::lens::{self, Matrix, affine, inverse, place, without_camera};
use bae_aex_host::ipc::{Dialog, DialogResult, Kept};
use bae_aex_host::ui::{Info, Over, UiAnswer, UiEvent, UiEventKind, Window};
use std::cell::Cell;

/// AE's context of one effect in Effect Controls.
struct Context {
    record: ae::PF_Context,
    /// A handle is a pointer to this.
    pointer: *mut ae::PF_Context,
    disabled: bool,
}

// Only parked, disabled contexts need remembering. A plug-in can ask about one
// while drawing in another, or while receiving its final CLOSE_CONTEXT.
static OFF: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

pub(super) fn disabled(context: ae::PF_ContextH) -> bool {
    OFF.lock().unwrap().contains(&(context as usize))
}

impl Context {
    fn mark(&mut self, disabled: bool) {
        if self.disabled == disabled {
            return;
        }
        let key = (&raw mut self.pointer) as usize;
        let mut off = OFF.lock().unwrap();
        if disabled {
            off.push(key);
        } else {
            off.retain(|p| *p != key);
        }
        self.disabled = disabled;
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        self.mark(false);
    }
}

struct Editor {
    id: u64,
    instance: Instance,
    context: Box<Context>,
    frames: Option<Box<crate::aegp::later::draw::Cache>>,
    /// The plug-in was told of it.
    begun: bool,
    /// What it wants to have again with the next drag.
    refcon: [ae::A_intptr_t; 4],
    /// What the plug-in kept of the effect before the button went down.
    before: Option<Option<Vec<u8>>>,
}

/// The effects whose own controls are shown, the last used one at the end.
#[derive(Default)]
pub struct Editors {
    all: Vec<Editor>,
    /// The plug-in places its handles with the matrix that knows no camera
    /// ([`crate::lens`]), as it did when it last drew them.
    flat: bool,
}

/// How many of them are kept.
const EDITORS: usize = 8;

// SAFETY: the pointers are the plug-in's own; everything is used on the thread
// that runs it.
unsafe impl Send for Editors {}

impl Editor {
    fn new(id: u64, instance: Instance, over: Option<Window>) -> Self {
        // SAFETY: numbers and pointers, for which all-zero is valid.
        let mut record: ae::PF_Context = unsafe { std::mem::zeroed() };
        record.magic = ae::PF_CONTEXT_MAGIC as _;
        record.w_type = match over {
            Some(Window::Comp) => ae::PF_Window_COMP as _,
            Some(Window::Layer) => ae::PF_Window_LAYER as _,
            Some(Window::Preview) => ae::PF_Window_PREVIEW as _,
            None => ae::PF_Window_EFFECT as _,
        };
        let mut context = Box::new(Context {
            record,
            pointer: std::ptr::null_mut(),
            disabled: false,
        });
        context.pointer = &raw mut context.record;
        Editor {
            id,
            instance,
            context,
            frames: None,
            begun: false,
            refcon: [0; 4],
            before: None,
        }
    }
}

pub(super) static CUSTOM_UI_SUITE: ae::PF_EffectCustomUISuite2 = ae::PF_EffectCustomUISuite2 {
    PF_GetDrawingReference: Some(crate::drawbot::drawing_reference),
    PF_GetContextAsyncManager: Some(crate::aegp::later::manager),
};

// A runner handles one interactive command at a time. A selection made
// by the plug-in is visible to subsequent queries in the same command.
static TOOL: AtomicI32 = AtomicI32::new(ae::PF_ExtendedSuiteTool_ARROW as i32);
const UNCHANGED: i32 = -1;
static CHOSEN_TOOL: AtomicI32 = AtomicI32::new(UNCHANGED);

fn legacy_tool(id: i32) -> ae::PF_SuiteTool {
    let choice = match id {
        1 => ae::PF_SuiteTool_ARROW,
        2 => ae::PF_SuiteTool_ROTATE,
        3..=6 | 30 => ae::PF_SuiteTool_PEN,
        7 | 8 => ae::PF_SuiteTool_SHAPE,
        12 => ae::PF_SuiteTool_PAN,
        13 => ae::PF_SuiteTool_HAND,
        14 => ae::PF_SuiteTool_MAGNIFY,
        21 | 31 | 32 => ae::PF_SuiteTool_PIN,
        22 => ae::PF_SuiteTool_PIN_STARCH,
        23 => ae::PF_SuiteTool_PIN_DEPTH,
        24 => ae::PF_SuiteTool_ROUNDED_RECT,
        25 => ae::PF_SuiteTool_POLYGON,
        26 => ae::PF_SuiteTool_STAR,
        _ => ae::PF_SuiteTool_NONE,
    };
    choice as _
}

fn active_tool() -> i32 {
    if !CAPTURING.load(Ordering::Relaxed)
        && let Some(id) = crate::general::tool(None)
    {
        return id.into();
    }
    TOOL.load(Ordering::Relaxed)
}

unsafe extern "C" fn tool(out: *mut ae::PF_SuiteTool) -> ae::PF_Err {
    // SAFETY: the plug-in's output for this call.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    };
    *out = legacy_tool(active_tool());
    0
}

unsafe extern "C" fn extended_tool(out: *mut ae::PF_ExtendedSuiteTool) -> ae::PF_Err {
    // SAFETY: the plug-in's output for this call.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    };
    *out = active_tool() as _;
    0
}

unsafe extern "C" fn set_tool(id: ae::PF_ExtendedSuiteTool) -> ae::PF_Err {
    let id = id as i32;
    if !matches!(id, 0..=15 | 17..=44) {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    }
    if CAPTURING.load(Ordering::Relaxed) {
        CHOSEN_TOOL.store(id, Ordering::Relaxed);
    } else if crate::general::tool(Some(id as u8)) != Some(id as u8) {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    }
    TOOL.store(id, Ordering::Relaxed);
    0
}

unsafe extern "C" fn parse_clipboard() -> ae::PF_Err {
    crate::gaps::unavailable("PF_ParseClipboard")
}

pub(super) static HELPER_SUITE: ae::PF_HelperSuite1 = ae::PF_HelperSuite1 {
    PF_GetCurrentTool: Some(tool),
};

pub(super) static HELPER_SUITE2: ae::PF_HelperSuite2 = ae::PF_HelperSuite2 {
    PF_ParseClipboard: Some(parse_clipboard),
    PF_SetCurrentExtendedTool: Some(set_tool),
    PF_GetCurrentExtendedTool: Some(extended_tool),
};

impl Module {
    /// A real viewport takes precedence. An explicitly unplaced port
    /// starts at its registered size, independently for each window.
    pub(crate) fn requested_port(&self, window: Window) -> Option<[i32; 2]> {
        let ui = self.ui_registration.as_deref()?;
        let (flag, width, height) = match window {
            Window::Comp => (ae::PF_CustomEFlag_COMP, ui.comp_ui_width, ui.comp_ui_height),
            Window::Layer => (
                ae::PF_CustomEFlag_LAYER,
                ui.layer_ui_width,
                ui.layer_ui_height,
            ),
            Window::Preview => (
                ae::PF_CustomEFlag_PREVIEW,
                ui.preview_ui_width,
                ui.preview_ui_height,
            ),
        };
        (ui.events as i32 & flag as i32 != 0).then_some([width.max(0), height.max(0)])
    }

    fn place_port(&self, event: &mut UiEvent) -> bool {
        let Some(over) = event.over else {
            return true;
        };
        let Some([width, height]) = self.requested_port(over.window) else {
            return false;
        };
        if event.frame == [0; 4] && width > 0 && height > 0 {
            event.frame = [0, 0, width, height];
        }
        true
    }

    /// An event on a control the plug-in draws itself: what it changed, and the
    /// control as it looks after that.
    pub fn event(
        &self,
        editors: &mut Editors,
        dialog: Dialog,
        event: UiEvent,
        asks: Asks,
    ) -> Result<DialogResult, Error> {
        self.event_with_editor(editors, dialog, event, asks, || {})
    }

    /// Let a modeless editor finish before reading its edits or flattening
    /// (and possibly replacing) the sequence it is still working with.
    pub fn event_with_editor(
        &self,
        editors: &mut Editors,
        dialog: Dialog,
        event: UiEvent,
        asks: Asks,
        finish: impl FnOnce(),
    ) -> Result<DialogResult, Error> {
        #[cfg(windows)]
        dialog::OWNER.store(dialog.owner, Ordering::Relaxed);
        let mut event = event;
        if !self.place_port(&mut event) {
            let never = UiAnswer {
                never: true,
                ..UiAnswer::default()
            };
            return Ok(DialogResult {
                ui: Some(never),
                ..DialogResult::default()
            });
        }
        crate::aegp::set_interface(event.interface);
        let (when, size) = Self::when_of(&dialog);
        let Editors { all, flat } = editors;
        let kept = &dialog.context.kept;
        let mut editor = all
            .iter()
            .position(|e| e.id == dialog.instance)
            .map(|i| all.remove(i));
        // Undone, or changed in another panel.
        let dragged = matches!(event.kind, UiEventKind::Drag { .. });
        if let Some(old) = editor.take_if(|e| e.instance.kept != kept.id && !dragged) {
            self.close(old);
        }
        let mut editor = match editor {
            Some(editor) => editor,
            None => {
                let around = Some(Self::around(&dialog));
                let instance = self.instance_in(1, &when, size, kept, around)?;
                Editor::new(dialog.instance, instance, event.over.map(|o| o.window))
            }
        };
        editor.context.mark(dialog.disabled);
        if matches!(event.kind, UiEventKind::Click | UiEventKind::Key(_)) {
            editor.before = self.flattened(&mut editor.instance).ok();
        }
        let mut done = self
            .interactive_call(&editor.instance, when, size, &dialog, asks)
            .and_then(|mut call| {
                let result = self.run_event(&mut call, when, event, &mut editor, flat, finish);
                self.end_frame(&mut call, result)
            });
        if let Ok(DialogResult {
            ui: Some(ui),
            kept,
            values,
            ..
        }) = &mut done
            && event.kind.may_change()
            && !(ui.drag && self.flattens_in_place())
        {
            if let Some(before) = &editor.before
                && let Some(now) = self.changed(&mut editor.instance, before, !values.is_empty())
            {
                let saved = Kept::new(now.0);
                editor.instance.kept = saved.id;
                if ui.drag {
                    editor.before = Some(saved.data.as_ref().map(|d| d.0.clone()));
                }
                *kept = saved.data;
            }
            // Only another drag needs this baseline. It can hold a whole scene.
            if !ui.drag {
                editor.before = None;
            }
        }
        all.push(editor);
        if all.len() > EDITORS {
            let oldest = all.remove(0);
            self.close(oldest);
        }
        done
    }

    /// None of the controls is shown any more.
    pub fn close_all(&self, editors: Editors) {
        for editor in editors.all {
            self.close(editor);
        }
    }

    fn close(&self, mut editor: Editor) {
        if editor.begun {
            let mut call = Call {
                sequence: editor.instance.sequence,
                ..Call::default()
            };
            let mut data = self.in_data(&mut call);
            data.sequence_data = editor.instance.sequence;
            // A plug-in may look at its parameters first, whatever the event is.
            let mut params = self.params.clone();
            let mut list: Vec<_> = params
                .iter_mut()
                .map(|d| d as *mut _)
                .chain([std::ptr::null_mut()])
                .collect();
            let kind = ae::PF_Event_CLOSE_CONTEXT as _;
            let _ = self.send(&mut data, &mut list, extra(kind, &mut editor), &mut editor);
        }
        self.forget(editor.instance);
    }

    fn send(
        &self,
        data: &mut ae::PF_InData,
        params: &mut [*mut ae::PF_ParamDef],
        mut extra: ae::PF_EventExtra,
        editor: &mut Editor,
    ) -> Result<(ae::PF_EventExtra, bool), Error> {
        let kind = extra.e_type;
        let refresh = REFRESH.load(Ordering::Relaxed);
        let out = self.run(
            ae::PF_Cmd_EVENT as u32,
            "EVENT",
            data,
            params.as_mut_ptr(),
            std::ptr::null_mut(),
            (&raw mut extra).cast(),
        )?;
        // One that says so whenever it draws, or whenever the pointer moves, would be drawn
        // for ever.
        let quiet = [
            ae::PF_Event_DRAW,
            ae::PF_Event_ADJUST_CURSOR,
            ae::PF_Event_MOUSE_EXITED,
            ae::PF_Event_NEW_CONTEXT,
            ae::PF_Event_CLOSE_CONTEXT,
        ];
        if quiet.map(|e| e as ae::PF_EventType).contains(&kind) {
            REFRESH.store(refresh, Ordering::Relaxed);
        }
        if !out.sequence_data.is_null() {
            editor.instance.sequence = out.sequence_data;
            data.sequence_data = out.sequence_data;
            // SAFETY: the call of this event.
            unsafe { call(data.effect_ref) }.sequence = out.sequence_data;
        }
        Ok((
            extra,
            out.out_flags as u32 & ae::PF_OutFlag_FORCE_RERENDER as u32 != 0,
        ))
    }

    fn run_event(
        &self,
        call: &mut Call,
        when: When,
        event: UiEvent,
        editor: &mut Editor,
        flat: &mut bool,
        finish: impl FnOnce(),
    ) -> Result<DialogResult, Error> {
        let mut data = self.frame_in_data(call, when);
        let frame = call.frame.as_mut().unwrap();
        let revision = frame.document();
        let control = |d: &&ae::PF_ParamDef| d.ui_flags & OWN_CONTROL != 0;
        let def = frame.defs.get(event.param as usize).filter(control);
        let (index, area) = match def.map(|d| d.ui_flags & ae::PF_PUI_CONTROL as i32 != 0) {
            _ if event.over.is_some() => (0, ae::PF_EA_NONE),
            Some(true) => (event.param, ae::PF_EA_CONTROL),
            Some(false) => (event.param, ae::PF_EA_PARAM_TITLE),
            None => return Err(load_error("the parameter has no control of its own")),
        };
        let picture = event.over.map(|over| Picture {
            over,
            took_matrix: Cell::new(false),
            took_points: Cell::new(false),
        });
        let refcon = picture
            .as_ref()
            .map_or(std::ptr::null_mut(), |p| (&raw const *p).cast_mut().cast());
        let lens = event
            .over
            .filter(|o| o.window == Window::Comp)
            .and_then(|o| lens::lens(&o.to_comp, o.middle, &affine(o.to_frame)));
        let pointer = match &lens {
            Some(lens) if *flat => lens::pointer(event.point, lens),
            _ => event.point,
        };
        let before: Vec<_> = frame.defs.iter().map(ui).collect();
        let mut list: Vec<_> = frame
            .defs
            .iter_mut()
            .map(|d| d as *mut _)
            .chain([std::ptr::null_mut()])
            .collect();
        let [left, top, right, bottom] = event.frame;
        let rect = ae::PF_Rect {
            left,
            top,
            right,
            bottom,
        };
        let at = |mut extra: ae::PF_EventExtra| {
            extra.cbs.refcon = refcon;
            if event.interface.dont_draw {
                extra.evt_in_flags = ae::PF_EI_DONT_DRAW as _;
            }
            if event.over.is_some() {
                // In a panel with a picture AE 26.2.1 has a PF_ItemWindowInfo in
                // the same place.
                let port: *mut ae::PF_ItemWindowInfo = (&raw mut extra.effect_win).cast();
                // SAFETY: a rectangle, in the larger one of the SDK's union.
                unsafe { (*port).port_rect = rect };
                return extra;
            }
            extra.effect_win.index = index as _;
            extra.effect_win.area = area as _;
            extra.effect_win.current_frame = rect;
            let [inset, height] = event.interface.title;
            extra.effect_win.horiz_offset = inset;
            extra.effect_win.param_title_frame = ae::PF_Rect {
                left: left.saturating_sub(inset),
                top: if area == ae::PF_EA_PARAM_TITLE {
                    top
                } else {
                    top.saturating_sub(height)
                },
                bottom: if area == ae::PF_EA_PARAM_TITLE {
                    bottom
                } else {
                    top
                },
                ..rect
            };
            extra
        };

        let during = During::begin();
        TOOL.store(i32::from(event.interface.tool), Ordering::Relaxed);
        if !editor.begun {
            editor.begun = true;
            // AE opens the context with an empty port, even when a draw
            // follows immediately. Coordinate callbacks still need the panel.
            let mut new = extra(ae::PF_Event_NEW_CONTEXT as _, editor);
            new.cbs.refcon = refcon;
            // AE 26.2.1 reports this context inactive during NEW_CONTEXT
            // even for an enabled instance. Other open editors keep their state.
            let disabled = editor.context.disabled;
            editor.context.mark(true);
            let _ = self.send(&mut data, &mut list, new, editor);
            editor.context.mark(disabled);
        }
        let mut result = DialogResult::default();
        let mut answer = UiAnswer::default();
        if event.kind.is_quiet() {
            let (kind, about_pointer) = match event.kind {
                UiEventKind::Left => (ae::PF_Event_MOUSE_EXITED, true),
                UiEventKind::Idle => (ae::PF_Event_IDLE, false),
                UiEventKind::Active(true) => (ae::PF_Event_ACTIVATE, false),
                UiEventKind::Active(false) => (ae::PF_Event_DEACTIVATE, false),
                _ => (ae::PF_Event_ADJUST_CURSOR, true),
            };
            let mut hover = at(extra(kind as _, editor));
            if about_pointer {
                hover.u.adjust_cursor = ae::PF_AdjustCursorEventInfo {
                    screen_point: point(pointer),
                    modifiers: modifiers(event.modifiers),
                    set_cursor: ae::PF_Cursor_NONE as _,
                };
            }
            INVALID.store(false, Ordering::Relaxed);
            let (hover, _) = self.send(&mut data, &mut list, hover, editor)?;
            if about_pointer {
                // SAFETY: the member that was set above.
                let cursor = unsafe { hover.u.adjust_cursor }.set_cursor;
                answer.on = cursor != ae::PF_Cursor_NONE as ae::PF_CursorType;
                answer.cursor = cursor as i32;
            }
            answer.same = hover.evt_out_flags & ae::PF_EO_UPDATE_NOW as ae::PF_EventOutFlags == 0
                && !INVALID.load(Ordering::Relaxed);
            if answer.same {
                during.end(&mut answer);
                result.ui = Some(answer);
                return Ok(result);
            }
        }
        let pressed = match event.kind {
            UiEventKind::Click => Some((ae::PF_Event_DO_CLICK, false)),
            UiEventKind::Drag { last } => Some((ae::PF_Event_DRAG, last)),
            _ => None,
        };
        if let Some((kind, last_time)) = pressed {
            let mut press = at(extra(kind as _, editor));
            let click = kind == ae::PF_Event_DO_CLICK;
            press.u.do_click = ae::PF_DoClickEventInfo {
                when: ticks(),
                screen_point: point(pointer),
                num_clicks: event.clicks.max(1) as _,
                modifiers: modifiers(event.modifiers),
                continue_refcon: match click {
                    true => [0; 4],
                    false => editor.refcon,
                },
                send_drag: u8::from(!click) as _,
                last_time: u8::from(last_time) as _,
            };
            let window = click.then(window::Watch::begin);
            let (press, rerender) = self.send(&mut data, &mut list, press, editor)?;
            answer.window = window.is_some_and(window::Watch::end);
            finish();
            let says = |flag| press.evt_out_flags & flag as ae::PF_EventOutFlags != 0;
            answer.handled = says(ae::PF_EO_HANDLED_EVENT);
            answer.holds_picture = says(ae::PF_EO_NEVER_UPDATE) && !last_time;
            // SAFETY: the member that was set above.
            let press = unsafe { press.u.do_click };
            editor.refcon = press.continue_refcon;
            answer.drag = press.send_drag != 0 && !last_time;
            result.values = self.edited(call, rerender)?;
            if !result.values.is_empty() {
                // Older controls can edit on a click without setting HANDLED.
                answer.handled |= click && event.param == bae_aex_host::ui::HANDLES;
                self.update_params_ui(&mut data, &mut list)?;
            }
            result.controls = Self::changed_controls(call, &before);
        }
        if let UiEventKind::Key(keycode) = event.kind {
            let mut key = at(extra(ae::PF_Event_KEYDOWN as _, editor));
            key.u.key_down = ae::PF_KeyDownEvent {
                when: ticks(),
                screen_point: point(pointer),
                keycode: keycode as _,
                modifiers: modifiers(event.modifiers),
            };
            INVALID.store(false, Ordering::Relaxed);
            let window = window::Watch::begin();
            let (key, rerender) = self.send(&mut data, &mut list, key, editor)?;
            answer.window = window.end();
            let says = |flag| key.evt_out_flags & flag as ae::PF_EventOutFlags != 0;
            answer.handled = says(ae::PF_EO_HANDLED_EVENT);
            result.values = self.edited(call, rerender)?;
            if !result.values.is_empty() {
                self.update_params_ui(&mut data, &mut list)?;
            }
            result.controls = Self::changed_controls(call, &before);
            // (AE draws the handles again after every key.)
            answer.same = result.values.is_empty()
                && !answer.handled
                && !says(ae::PF_EO_UPDATE_NOW)
                && !INVALID.load(Ordering::Relaxed);
            if answer.same {
                during.end(&mut answer);
                result.ui = Some(answer);
                return Ok(result);
            }
        }
        if event.interface.dont_draw {
            answer.same = true;
            during.end(&mut answer);
            result.ui = Some(answer);
            return Ok(result);
        }
        let frames =
            (self.out_flags2 & ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER as u32 != 0).then(|| {
                use crate::aegp::later::draw::{Cache, Draw};
                let old = editor.frames.take();
                let cache = if matches!(event.kind, UiEventKind::Draw) {
                    Cache::for_draw(old, revision, when)
                } else {
                    None
                };
                Draw::begin(&raw mut editor.context.pointer, cache)
            });
        let mut paint = || -> Result<(), Error> {
            crate::drawbot::begin(event.frame, event.scale);
            let mut draw = at(extra(ae::PF_Event_DRAW as _, editor));
            draw.u.draw = ae::PF_DrawEventInfo {
                update_rect: rect,
                depth: 32,
            };
            let drawn = self.send(&mut data, &mut list, draw, editor);
            answer.drawing = crate::drawbot::end();
            drawn?;
            Ok(())
        };
        paint()?;
        if frames.as_ref().is_some_and(|scope| scope.redraw()) {
            paint()?;
        }
        if let Some(scope) = frames {
            editor.frames = scope.completed();
        }
        if let Some(picture) = &picture
            && (picture.took_matrix.get() || picture.took_points.get())
        {
            // (What it asked for point by point is where the camera shows it.)
            *flat = !picture.took_points.get();
        }
        if let Some(lens) = lens.filter(|_| *flat) {
            answer.drawing = lens::through(answer.drawing, &lens);
        }
        during.end(&mut answer);
        result.ui = Some(answer);
        Ok(result)
    }
}

/// The plug-in wants to be drawn again (PF_InvalidateRect).
static INVALID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn invalidate() {
    INVALID.store(true, Ordering::Relaxed);
}

const OWN_CONTROL: i32 = (ae::PF_PUI_CONTROL | ae::PF_PUI_TOPIC) as i32;

fn extra(kind: ae::PF_EventType, editor: &mut Editor) -> ae::PF_EventExtra {
    // SAFETY: numbers, pointers and optional functions: all-zero is valid.
    let mut extra: ae::PF_EventExtra = unsafe { std::mem::zeroed() };
    extra.contextH = &raw mut editor.context.pointer;
    extra.e_type = kind;
    extra.cbs = ae::PF_EventCallbacks {
        refcon: std::ptr::null_mut(),
        layer_to_comp: Some(layer_to_comp),
        comp_to_layer: Some(comp_to_layer),
        get_comp2layer_xform: Some(comp_to_layer_matrix),
        get_layer2comp_xform: Some(layer_to_comp_matrix),
        source_to_frame: Some(source_to_frame),
        frame_to_source: Some(frame_to_source),
        info_draw_color: Some(info_color),
        info_draw_text: Some(info_text),
    };
    extra
}

// Between a point of the effect's input, of the composition and of the panel. In
// Effect Controls there is nothing between them.

/// What the callbacks of an event over a picture go by.
struct Picture {
    over: Over,
    /// The plug-in asked for the way from the layer to the composition (or back)
    /// as a matrix,
    took_matrix: Cell<bool>,
    /// or for points of it.
    took_points: Cell<bool>,
}

/// `None` in Effect Controls.
fn picture<'a>(refcon: *mut c_void) -> Option<&'a Picture> {
    // SAFETY: null, or the one of this event (`run_event`).
    unsafe { refcon.cast::<Picture>().as_ref() }
}

fn point_to_comp(refcon: *mut c_void) -> Option<Matrix> {
    let picture = picture(refcon)?;
    picture.took_points.set(true);
    Some(picture.over.to_comp)
}

fn matrix_to_comp(refcon: *mut c_void) -> Option<Matrix> {
    let picture = picture(refcon)?;
    picture.took_matrix.set(true);
    Some(without_camera(&picture.over.to_comp, picture.over.middle))
}

fn move_point(at: *mut ae::PF_FixedPoint, by: Option<Matrix>) -> ae::PF_Err {
    // SAFETY: the plug-in's point.
    let Some(at) = (unsafe { at.as_mut() }) else {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    };
    if let Some(m) = by {
        let there = place([unfixed(at.x), unfixed(at.y)], &m);
        // (Clamped by the cast.)
        [at.x, at.y] = there.map(|v| (v * 65536.0).round() as ae::PF_Fixed);
    }
    ae::PF_Err_NONE as ae::PF_Err
}

unsafe extern "C" fn layer_to_comp(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    _: ae::A_long,
    _: ae::A_long,
    at: *mut ae::PF_FixedPoint,
) -> ae::PF_Err {
    move_point(at, point_to_comp(refcon))
}

unsafe extern "C" fn comp_to_layer(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    _: ae::A_long,
    _: ae::A_long,
    at: *mut ae::PF_FixedPoint,
) -> ae::PF_Err {
    move_point(at, point_to_comp(refcon).map(|m| inverse(&m)))
}

unsafe extern "C" fn source_to_frame(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    at: *mut ae::PF_FixedPoint,
) -> ae::PF_Err {
    move_point(at, picture(refcon).map(|p| affine(p.over.to_frame)))
}

unsafe extern "C" fn frame_to_source(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    at: *mut ae::PF_FixedPoint,
) -> ae::PF_Err {
    move_point(
        at,
        picture(refcon).map(|p| inverse(&affine(p.over.to_frame))),
    )
}

fn give_matrix(out: *mut ae::PF_FloatMatrix, by: Option<Matrix>) -> ae::PF_Err {
    // SAFETY: the plug-in's out matrix.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
    };
    out.mat = by.unwrap_or(affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
    ae::PF_Err_NONE as ae::PF_Err
}

unsafe extern "C" fn comp_to_layer_matrix(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    _: ae::A_long,
    _: ae::A_long,
    exists: *mut ae::A_long,
    out: *mut ae::PF_FloatMatrix,
) -> ae::PF_Err {
    if !exists.is_null() {
        // SAFETY: the plug-in's out number.
        unsafe { exists.write(1) };
    }
    give_matrix(out, matrix_to_comp(refcon).map(|m| inverse(&m)))
}

unsafe extern "C" fn layer_to_comp_matrix(
    refcon: *mut c_void,
    _: ae::PF_ContextH,
    _: ae::A_long,
    _: ae::A_long,
    out: *mut ae::PF_FloatMatrix,
) -> ae::PF_Err {
    give_matrix(out, matrix_to_comp(refcon))
}

/// What the plug-in wrote during one interaction, including its UI update.
static INFO: std::sync::Mutex<Option<Info>> = std::sync::Mutex::new(None);

/// Writes from the plug-in can come from its own threads.
pub(crate) fn tell(change: impl FnOnce(&mut Info)) -> ae::PF_Err {
    tell_as(false, change)
}

pub(crate) fn tell_as(append: bool, change: impl FnOnce(&mut Info)) -> ae::PF_Err {
    let mut info = INFO.lock().unwrap_or_else(|e| e.into_inner());
    if !CAPTURING.load(Ordering::Relaxed) {
        drop(info);
        use bae_aex_host::windows::Panel;
        let mut value = Info::default();
        change(&mut value);
        let update = if let Some(color) = value.color {
            Panel::Sample(color)
        } else if append {
            Panel::Append(value.lines.pop().unwrap_or_default())
        } else {
            Panel::Lines(value.lines)
        };
        if !crate::general::panel(update) {
            crate::gaps::not_yet("Info panel without a connected host");
        }
        return ae::PF_Err_NONE as ae::PF_Err;
    }
    change(info.get_or_insert_default());
    ae::PF_Err_NONE as ae::PF_Err
}

/// Lines for the Info panel: those that are not empty.
pub(crate) fn tell_lines(lines: &[*const ae::A_char]) -> ae::PF_Err {
    tell(|info| {
        info.lines.clear();
        info.lines
            .extend(lines.iter().filter(|l| !l.is_null()).map(|l| c_str(*l)));
    })
}

pub(crate) fn tell_color(c: ae::PF_Pixel) -> ae::PF_Err {
    tell(|info| info.color = Some([c.red, c.green, c.blue, c.alpha]))
}

unsafe extern "C" fn info_color(_: *mut c_void, color: ae::PF_Pixel) -> ae::PF_Err {
    tell_color(color)
}

unsafe extern "C" fn info_text(
    _: *mut c_void,
    one: *const ae::A_char,
    two: *const ae::A_char,
) -> ae::PF_Err {
    tell_lines(&[one, two])
}

static CAPTURING: AtomicBool = AtomicBool::new(false);

/// The pointer the plug-in set with PF_SetCursor during it (0: none).
static CURSOR: AtomicI32 = AtomicI32::new(0);

pub(crate) fn set_cursor(to: ae::PF_CursorType) {
    CURSOR.store(to as i32, Ordering::Relaxed);
}

/// A runner handles one interaction at a time, including on early return.
pub(super) struct During {
    #[cfg(test)]
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl During {
    pub(super) fn begin() -> Self {
        // Only tests run several plug-ins in the same process concurrently.
        #[cfg(test)]
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let during = Self {
            #[cfg(test)]
            _guard: ONE.lock().unwrap_or_else(|e| e.into_inner()),
        };
        CHOSEN_TOOL.store(UNCHANGED, Ordering::Relaxed);
        CURSOR.store(0, Ordering::Relaxed);
        CAPTURING.store(true, Ordering::Relaxed);
        during
    }

    pub(super) fn take_info(self) -> Option<Info> {
        let mut info = INFO.lock().unwrap_or_else(|e| e.into_inner());
        CAPTURING.store(false, Ordering::Relaxed);
        info.take()
    }

    /// What the plug-in wants of the panel and the pointer.
    fn end(self, answer: &mut UiAnswer) {
        let set = CURSOR.load(Ordering::Relaxed);
        if set != 0 {
            answer.cursor = set;
        }
        let selection = CHOSEN_TOOL.swap(UNCHANGED, Ordering::Relaxed);
        if selection != UNCHANGED {
            answer.tool = Some(selection as u8);
        }
        answer.info = self.take_info();
    }
}

impl Drop for During {
    fn drop(&mut self) {
        if CAPTURING.load(Ordering::Relaxed) {
            let mut info = INFO.lock().unwrap_or_else(|e| e.into_inner());
            CAPTURING.store(false, Ordering::Relaxed);
            *info = None;
        }
    }
}

pub(super) fn point([h, v]: [i32; 2]) -> ae::PF_Point {
    ae::PF_Point { h, v }
}

fn modifiers(held: bae_aex_host::ui::Modifiers) -> ae::PF_Modifiers {
    [
        (held.command, ae::PF_Mod_CMD_CTRL_KEY),
        (held.shift, ae::PF_Mod_SHIFT_KEY),
        (held.option, ae::PF_Mod_OPT_ALT_KEY),
        (held.control, ae::PF_Mod_MAC_CONTROL_KEY),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(0, |all, (_, key)| all | key as ae::PF_Modifiers)
}

/// Milliseconds since the runner's first event.
fn ticks() -> ae::A_u_long {
    static FIRST: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let first = FIRST.get_or_init(std::time::Instant::now);
    first.elapsed().as_millis() as ae::A_u_long
}

/// A window a plug-in opens during a click, and waits for (a number to type).
mod window {
    #[cfg(target_os = "macos")]
    use std::{
        ffi::c_void,
        sync::atomic::{AtomicBool, Ordering},
    };

    /// On macOS the runner is an application of its own, behind BAE: it comes
    /// to the front once a window waits for the user, not with every click.
    /// (Windows puts a window in front of the one it belongs to.)
    pub struct Watch {
        #[cfg(target_os = "macos")]
        timer: *mut c_void,
    }

    #[cfg(target_os = "macos")]
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRunLoopGetMain() -> *mut c_void;
        fn CFRunLoopTimerCreate(
            allocator: *const c_void,
            fires: f64,
            interval: f64,
            flags: usize,
            order: isize,
            callout: extern "C" fn(*mut c_void, *mut c_void),
            context: *mut c_void,
        ) -> *mut c_void;
        fn CFRunLoopAddTimer(run_loop: *mut c_void, timer: *mut c_void, mode: *const c_void);
        fn CFRunLoopTimerInvalidate(timer: *mut c_void);
        fn CFRelease(object: *const c_void);
    }

    #[cfg(target_os = "macos")]
    static OPEN: AtomicBool = AtomicBool::new(false);

    /// Only a window that waits runs the run loop meanwhile.
    #[cfg(target_os = "macos")]
    extern "C" fn open(_: *mut c_void, _: *mut c_void) {
        OPEN.store(true, Ordering::Relaxed);
        super::super::dialog::activate();
    }

    #[cfg(target_os = "macos")]
    impl Watch {
        pub fn begin() -> Self {
            OPEN.store(false, Ordering::Relaxed);
            // SAFETY: no arguments.
            let main: bool = unsafe { objc2::msg_send![objc2::class!(NSThread), isMainThread] };
            if !main {
                // No window can open there (a test; the runner's is the main one).
                let timer = std::ptr::null_mut();
                return Watch { timer };
            }
            super::super::dialog::application();
            // SAFETY: a timer that is due at once, on the main run loop; `end`
            // removes it.
            let timer = unsafe {
                let null: *mut c_void = std::ptr::null_mut();
                let timer = CFRunLoopTimerCreate(null, 0.0, 0.0, 0, 0, open, null);
                CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
                timer
            };
            Watch { timer }
        }

        /// Whether there was one.
        pub fn end(self) -> bool {
            if self.timer.is_null() {
                return false;
            }
            // SAFETY: the timer `begin` made.
            unsafe {
                CFRunLoopTimerInvalidate(self.timer);
                CFRelease(self.timer);
            }
            OPEN.load(Ordering::Relaxed)
        }
    }

    #[cfg(not(target_os = "macos"))]
    impl Watch {
        pub fn begin() -> Self {
            Watch {}
        }

        pub fn end(self) -> bool {
            false
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::dialog::tests::{dialog, set_up};
    use super::*;
    use bae_aex_host::ipc::DialogAction;
    use bae_aex_host::ui::{Align, DrawCmd, Interface, PathEl};
    use bae_model::Value;

    /// For a test that draws: a runner has one canvas, and one thread that uses
    /// it.
    pub(in crate::host) fn canvas() -> std::sync::MutexGuard<'static, ()> {
        static CANVAS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        CANVAS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn helper_tools_match_ae_26_and_none_is_an_explicit_choice() {
        let interaction = During::begin();
        let initial = TOOL.load(Ordering::Relaxed);
        for (long, short) in [(13, 7), (14, 8), (4, 5), (19, 0), (2, 2), (28, 0), (1, 1)] {
            assert_eq!(legacy_tool(long) as i32, short);
        }
        let mut answer = UiAnswer::default();
        for (id, legacy) in [(13, 7), (28, 0), (0, 0)] {
            let (mut current, mut old) = (99, 99);
            // SAFETY: the suite writes only to the two live locals.
            unsafe {
                assert_eq!(set_tool(id), 0);
                assert_eq!(extended_tool(&mut current), 0);
                assert_eq!(tool(&mut old), 0);
            }
            assert_eq!((current, old), (id, legacy));
        }
        TOOL.store(initial, Ordering::Relaxed);
        interaction.end(&mut answer);
        assert_eq!(answer.tool, Some(0));
    }

    #[test]
    fn tool_selection_is_observable_and_returned_only_once() {
        let interaction = During::begin();
        let initial = TOOL.swap(ae::PF_ExtendedSuiteTool_HAND as i32, Ordering::Relaxed);
        let mut answer = UiAnswer::default();
        // SAFETY: these are live output values and the test holds the
        // interaction guard for both suite calls.
        unsafe {
            let mut short = 0;
            let mut long = 0;
            assert_eq!(HELPER_SUITE.PF_GetCurrentTool.unwrap()(&mut short), 0);
            assert_eq!(short, ae::PF_SuiteTool_HAND as ae::PF_SuiteTool);
            assert_eq!(
                HELPER_SUITE2.PF_SetCurrentExtendedTool.unwrap()(
                    ae::PF_ExtendedSuiteTool_PEN_ADD_POINT as _
                ),
                0
            );
            assert_eq!(
                HELPER_SUITE2.PF_GetCurrentExtendedTool.unwrap()(&mut long),
                0
            );
            assert_eq!(
                long,
                ae::PF_ExtendedSuiteTool_PEN_ADD_POINT as ae::PF_ExtendedSuiteTool
            );
            assert_eq!(HELPER_SUITE.PF_GetCurrentTool.unwrap()(&mut short), 0);
            assert_eq!(short, ae::PF_SuiteTool_PEN as ae::PF_SuiteTool);
            assert_ne!(set_tool(100), 0);
        }
        TOOL.store(initial, Ordering::Relaxed);
        interaction.end(&mut answer);
        assert_eq!(answer.tool, Some(4));
        let mut next = UiAnswer::default();
        During::begin().end(&mut next);
        assert_eq!(next.tool, None);
    }

    // Checked outside the C callback so a mismatch cannot unwind across the ABI.
    thread_local! {
        static EMPTY_AT_OPEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    fn empty(rect: ae::PF_Rect) -> bool {
        [rect.left, rect.top, rect.right, rect.bottom] == [0; 4]
    }

    /// How many contexts are open.
    static OPEN: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

    #[test]
    fn disabled_context_survives_another_panel_but_not_its_close() {
        let _canvas = canvas();
        let module = set_up("State", bar);
        let mut editors = Editors::default();
        for (instance, disabled) in [(12, true), (15, false)] {
            let event = event(UiEventKind::Click, 2, 1);
            let mut question = dialog(DialogAction::Event(event), vec![ParamValue::Float(0.0)]);
            question.instance = instance;
            question.disabled = disabled;
            module
                .event(&mut editors, question, event, Asks::none())
                .unwrap();
        }
        let enabled = |handle| {
            let mut value = 2;
            // SAFETY: this suite compares handle identities and never reads the context.
            unsafe {
                assert_eq!(effect_is_active(handle, &mut value), 0);
            }
            value
        };
        let first = &raw mut editors.all[0].context.pointer;
        let second = &raw mut editors.all[1].context.pointer;
        assert_eq!((enabled(first), enabled(second)), (0, 1));
        module.close_all(editors);
        assert_eq!(enabled(first), 1);
    }

    /// AE 26.2.1: USER_CHANGED_PARAM receives no event, but asking about
    /// the editor's last live context still returns 0 and enabled = 1.
    #[test]
    fn a_changed_parameter_can_ask_about_a_context_from_the_last_draw() {
        thread_local! {
            static LIVE: Cell<ae::PF_ContextH> = const { Cell::new(std::ptr::null_mut()) };
            static ANSWER: Cell<Option<(ae::PF_Err, ae::PF_Boolean)>> = const { Cell::new(None) };
        }
        unsafe extern "C" fn probe(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            out: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            output: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: save the handle only for the lifetime of the custom UI
            // context. The callback never receives the address of a copy.
            unsafe {
                if cmd as u32 == ae::PF_Cmd_PARAMS_SETUP as u32 {
                    let i = &*input;
                    let mut value: ae::PF_ParamDef = std::mem::zeroed();
                    value.param_type = ae::PF_Param_FLOAT_SLIDER;
                    value.flags = ae::PF_ParamFlag_SUPERVISE as _;
                    value.ui_flags = ae::PF_PUI_CONTROL as _;
                    (value.ui_width, value.ui_height) = (200, 40);
                    (*out).num_params = 2;
                    return i.inter.add_param.unwrap()(i.effect_ref, -1, &mut value);
                }
                if cmd as u32 == ae::PF_Cmd_EVENT as u32 {
                    let event = &*extra.cast::<ae::PF_EventExtra>();
                    match event.e_type {
                        ae::PF_Event_DRAW => LIVE.set(event.contextH),
                        ae::PF_Event_CLOSE_CONTEXT => LIVE.set(std::ptr::null_mut()),
                        _ => {}
                    }
                }
                if cmd as u32 == ae::PF_Cmd_USER_CHANGED_PARAM as u32 {
                    let adv: &ae::PF_AdvItemSuite1 = suite(&*input, ae::kPFAdvItemSuite, 1);
                    let mut enabled = 7;
                    let rc = adv.PF_EffectIsActiveOrEnabled.unwrap()(LIVE.get(), &mut enabled);
                    ANSWER.set(Some((rc, enabled)));
                }
                bar(cmd, input, out, params, output, extra)
            }
        }
        let _canvas = canvas();
        let module = set_up("Parked", probe);
        let mut editors = Editors::default();
        let event = event(UiEventKind::Click, 2, 1);
        let ask = |action| dialog(action, vec![ParamValue::Float(0.0)]);
        module
            .event(
                &mut editors,
                ask(DialogAction::Event(event)),
                event,
                Asks::none(),
            )
            .unwrap();
        assert!(!LIVE.get().is_null());
        ANSWER.set(None);
        module
            .answer(ask(DialogAction::Changed(1)), Asks::none())
            .unwrap();
        assert_eq!(ANSWER.take(), Some((0, 1)));
        module.close_all(editors);
        assert!(LIVE.get().is_null());
    }

    // AE 26.2.1: the new context is not active yet. DRAW and CLOSE
    // both reflect its last switch, including a change after the first draw.
    #[test]
    fn effect_activity_from_open_to_close_is_local_to_the_live_context() {
        static ANSWERS: std::sync::Mutex<Vec<[i32; 5]>> = std::sync::Mutex::new(Vec::new());
        unsafe extern "C" fn probe(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            out: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            output: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the command gives the event and the suite, out values are locals.
            unsafe {
                if cmd as u32 == ae::PF_Cmd_EVENT as u32 {
                    let event = &*extra.cast::<ae::PF_EventExtra>();
                    if matches!(
                        event.e_type,
                        ae::PF_Event_NEW_CONTEXT
                            | ae::PF_Event_DRAW
                            | ae::PF_Event_CLOSE_CONTEXT
                            | ae::PF_Event_DO_CLICK
                    ) {
                        let adv: &ae::PF_AdvItemSuite1 = suite(&*input, ae::kPFAdvItemSuite, 1);
                        let enabled = adv.PF_EffectIsActiveOrEnabled.unwrap();
                        let (mut current, mut other) = (7, 7);
                        let a = enabled(event.contextH, &mut current);
                        let mut foreign = std::ptr::null_mut();
                        let b = enabled(&mut foreign, &mut other);
                        ANSWERS.lock().unwrap().push([
                            event.e_type,
                            a,
                            current.into(),
                            b,
                            other.into(),
                        ]);
                    }
                }
                bar(cmd, input, out, params, output, extra)
            }
        }
        let _canvas = canvas();
        let module = set_up("State", probe);
        let mut editors = Editors::default();
        for (instance, disabled) in [(12, false), (12, true), (15, false)] {
            let event = event(UiEventKind::Click, 2, 1);
            let mut question = dialog(DialogAction::Event(event), vec![ParamValue::Float(0.0)]);
            question.disabled = disabled;
            question.instance = instance;
            module
                .event(&mut editors, question, event, Asks::none())
                .unwrap();
        }
        module.close_all(editors);
        let got = std::mem::take(&mut *ANSWERS.lock().unwrap());
        let values = |kind: i32| {
            got.iter()
                .filter(|row| row[0] == kind)
                .map(|row| {
                    assert_eq!([row[1], row[3], row[4]], [0, 0, 1]);
                    row[2]
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(values(ae::PF_Event_NEW_CONTEXT), [0, 0]);
        assert_eq!(values(ae::PF_Event_DO_CLICK), [1, 0, 1]);
        assert_eq!(values(ae::PF_Event_DRAW), [1, 0, 1]);
        assert_eq!(values(ae::PF_Event_CLOSE_CONTEXT), [0, 1]);
    }

    /// An effect with a bar it draws itself: as wide as its value, which a
    /// click and the drag after it set; a double-click asks for a colour, and
    /// its red is the value.
    unsafe extern "C" fn bar(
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
                    o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
                }
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    let mut value: ae::PF_ParamDef = std::mem::zeroed();
                    value.param_type = ae::PF_Param_FLOAT_SLIDER;
                    value.ui_flags = ae::PF_PUI_CONTROL as _;
                    (value.ui_width, value.ui_height) = (200, 40);
                    i.inter.add_param.unwrap()(i.effect_ref, -1, &mut value);
                    o.num_params = 2;
                }
                c if c == ae::PF_Cmd_EVENT as u32 => {
                    let e = &mut *extra.cast::<ae::PF_EventExtra>();
                    let context = &mut **e.contextH;
                    let value = &mut **params.add(1);
                    let mut set = |v: f64| {
                        value.u.fs_d.value = v;
                        value.uu.change_flags = ae::PF_ChangeFlag_CHANGED_VALUE as _;
                    };
                    match e.e_type as i64 {
                        k if k == ae::PF_Event_NEW_CONTEXT as i64 => {
                            EMPTY_AT_OPEN.set(Some(
                                e.evt_in_flags == 0
                                    && e.effect_win.horiz_offset == 0
                                    && empty(e.effect_win.current_frame)
                                    && empty(e.effect_win.param_title_frame),
                            ));
                            context.plugin_state[0] = 7;
                            OPEN.fetch_add(1, Ordering::Relaxed);
                        }
                        k if k == ae::PF_Event_CLOSE_CONTEXT as i64 => {
                            assert_eq!(context.plugin_state[0], 7);
                            OPEN.fetch_sub(1, Ordering::Relaxed);
                        }
                        k if k == ae::PF_Event_DO_CLICK as i64 => {
                            assert_eq!(context.plugin_state[0], 7);
                            let click = &mut e.u.do_click;
                            if (3..=6).contains(&click.num_clicks) {
                                let (side, mode) = SAMPLES[click.num_clicks as usize - 3];
                                let app: &ae::PFAppSuite4 =
                                    suite(i, ae::kPFAppSuite, ae::kPFAppSuiteVersion4 as i32);
                                let mut global = ae::PF_Point { h: 0, v: 0 };
                                let mut pixel: ae::PF_PixelFloat = std::mem::zeroed();
                                let convert = app.PF_ConvertLocalToGlobal.unwrap();
                                let sample = app.PF_GetColorAtGlobalPoint.unwrap();
                                if convert(&click.screen_point, &mut global) == 0
                                    && sample(&global, side, mode, &mut pixel) == 0
                                    && pixel.alpha == 1.0
                                {
                                    set(f64::from(pixel.green));
                                }
                                return 0;
                            }
                            if click.num_clicks == 2 {
                                let app: &ae::PFAppSuite4 =
                                    suite(i, ae::kPFAppSuite, ae::kPFAppSuiteVersion4 as i32);
                                let mut color = ae::PF_PixelFloat {
                                    alpha: 1.0,
                                    red: 0.5,
                                    green: 0.0,
                                    blue: 0.0,
                                };
                                let pick = app.PF_AppColorPickerDialog.unwrap();
                                let color = &raw mut color;
                                if pick(c"Bar".as_ptr(), color, 1, color) == 0 {
                                    set(f64::from((*color).red));
                                }
                                return 0;
                            }
                            set(f64::from(click.screen_point.h));
                            e.cbs.info_draw_text.unwrap()(
                                e.cbs.refcon,
                                c"Bar".as_ptr(),
                                std::ptr::null(),
                            );
                            e.cbs.info_draw_color.unwrap()(
                                e.cbs.refcon,
                                ae::PF_Pixel {
                                    red: 255,
                                    green: 127,
                                    blue: 0,
                                    alpha: 255,
                                },
                            );
                            click.continue_refcon[0] = 42;
                            click.send_drag = 1;
                        }
                        k if k == ae::PF_Event_DRAG as i64 => {
                            assert_eq!(e.u.do_click.continue_refcon[0], 42);
                            set(f64::from(e.u.do_click.screen_point.h));
                        }
                        k if k == ae::PF_Event_MOUSE_EXITED as i64 => {
                            e.evt_out_flags = ae::PF_EO_UPDATE_NOW as _;
                        }
                        k if k == ae::PF_Event_DRAW as i64 => draw(i, e, value.u.fs_d.value),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        0
    }

    // Examiner on AE 26.2.1, PF AE App Suite. Only status and alpha were recorded.
    const SAMPLES: [(ae::A_short, ae::PF_EyeDropperSampleMode); 4] =
        [(1, 0), (3, 1), (5, 2), (0, 0)];

    #[test]
    fn a_control_samples_a_pixel_at_its_global_position() {
        let _canvas = canvas();
        let module = set_up("Sample", bar);
        let mut editors = Editors::default();
        for (index, (size, _)) in SAMPLES.into_iter().enumerate() {
            let mut click = event(UiEventKind::Click, 12, 3 + index as u32);
            click.screen_origin = Some([-250, 18]);
            let request = dialog(DialogAction::Event(click), vec![ParamValue::Float(3.)]);
            let asks = Asks {
                sample: Box::new(move |at| {
                    (at.point == [-238, 28] && at.side == size.max(1) as u16)
                        .then_some([0., 0.75, 0., 1.])
                }),
                ..Asks::none()
            };
            let done = module.event(&mut editors, request, click, asks).unwrap();
            assert_eq!(done.values, [(1, Value::Float(0.75))], "side {size}");
        }
        module.close_all(editors);
    }

    pub(in crate::host) unsafe fn suite<'a, T>(
        i: &ae::PF_InData,
        name: &[u8],
        version: i32,
    ) -> &'a T {
        let mut suite = std::ptr::null();
        // SAFETY: the runner's own suites.
        unsafe {
            let acquire = (*i.pica_basicP).AcquireSuite.unwrap();
            assert_eq!(acquire(name.as_ptr().cast(), version, &mut suite), 0);
            &*suite.cast()
        }
    }

    unsafe fn draw(i: &ae::PF_InData, e: &ae::PF_EventExtra, value: f64) {
        let null: *mut c_void = std::ptr::null_mut();
        // SAFETY: Drawbot as a plug-in uses it.
        unsafe {
            let ui: &ae::PF_EffectCustomUISuite1 = suite(i, ae::kPFEffectCustomUISuite, 1);
            let bot: &ae::DRAWBOT_DrawbotSuite1 = suite(i, ae::kDRAWBOT_DrawSuite, 1);
            let tools: &ae::DRAWBOT_SupplierSuite1 = suite(i, ae::kDRAWBOT_SupplierSuite, 1);
            let surface: &ae::DRAWBOT_SurfaceSuite1 = suite(i, ae::kDRAWBOT_SurfaceSuite, 2);
            let paths: &ae::DRAWBOT_PathSuite1 = suite(i, ae::kDRAWBOT_PathSuite, 1);
            let (mut drawing, mut canvas, mut supplier) = (null.cast(), null.cast(), null.cast());
            let app: &ae::PFAppSuite4 = suite(i, ae::kPFAppSuite, ae::kPFAppSuiteVersion4 as i32);
            // As the event says BAE looks.
            let mut color: ae::PF_App_Color = std::mem::zeroed();
            let text = ae::PF_App_Color_TEXT as _;
            assert_eq!(app.PF_AppGetColor.unwrap()(text, &mut color), 0);
            assert_eq!(
                [color.red, color.green, color.blue],
                [0x1414, 0x1e1e, 0x2828]
            );
            assert_eq!(app.PF_AppGetBgColor.unwrap()(&mut color), 0);
            assert_eq!(color.blue, 0xc8c8);
            let theme: &ae::PF_EffectCustomUIOverlayThemeSuite1 =
                suite(i, ae::kPFEffectCustomUIOverlayThemeSuite, 1);
            let context = e.contextH;
            assert_eq!(ui.PF_GetDrawingReference.unwrap()(context, &mut drawing), 0);
            assert_eq!(bot.GetSurface.unwrap()(drawing, &mut canvas), 0);
            assert_eq!(bot.GetSupplier.unwrap()(drawing, &mut supplier), 0);
            let color = ae::DRAWBOT_ColorRGBA {
                red: 1.0,
                green: 0.5,
                blue: 0.0,
                alpha: 1.0,
            };
            let frame = e.effect_win.current_frame;
            let bar = ae::DRAWBOT_RectF32 {
                left: frame.left as f32,
                top: frame.top as f32,
                width: value as f32,
                height: (frame.bottom - frame.top) as f32,
            };
            assert_eq!(surface.PaintRect.unwrap()(canvas, &color, &bar), 0);
            let (mut brush, mut font, mut path) = (null.cast(), null.cast(), null.cast());
            assert_eq!(tools.NewBrush.unwrap()(supplier, &color, &mut brush), 0);
            assert_eq!(tools.NewDefaultFont.unwrap()(supplier, 11.0, &mut font), 0);
            assert_eq!(tools.NewPath.unwrap()(supplier, &mut path), 0);
            assert_eq!(paths.MoveTo.unwrap()(path, 1.0, 2.0), 0);
            assert_eq!(paths.LineTo.unwrap()(path, 3.0, 4.0), 0);
            assert_eq!(surface.FillPath.unwrap()(canvas, brush, path, 0), 0);
            // What is drawn with is not what is drawn on.
            assert_ne!(surface.FillPath.unwrap()(canvas, path.cast(), path, 0), 0);
            let text: Vec<u16> = "宽度\0".encode_utf16().collect();
            let at = ae::DRAWBOT_PointF32 { x: 5.0, y: 12.0 };
            let write = surface.DrawString.unwrap();
            assert_eq!(
                write(canvas, brush, font, text.as_ptr(), &at, 2, 1, 50.0),
                0
            );
            let vertex = ae::A_FloatPoint { x: 9.0, y: 9.0 };
            assert_eq!(theme.PF_FillVertex.unwrap()(drawing, &vertex, 1), 0);
            let release = tools.ReleaseObject.unwrap();
            for object in [
                brush.cast(),
                font.cast(),
                path.cast::<ae::_DRAWBOT_ObjectRef>(),
            ] {
                assert_eq!(release(object), 0);
            }
            assert_ne!(release(brush.cast()), 0, "it is gone");
        }
    }

    /// An effect with a handle at 10, 20 of its layer, in the panels with a
    /// picture: it multiplies by the matrix it gets and divides by nothing, as
    /// Sapphire does. A click sets its value to where the pointer is.
    unsafe extern "C" fn mark(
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
            if cmd as u32 == ae::PF_Cmd_GLOBAL_SETUP as u32 {
                o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
            } else if cmd as u32 == ae::PF_Cmd_PARAMS_SETUP as u32 {
                let mut value: ae::PF_ParamDef = std::mem::zeroed();
                value.param_type = ae::PF_Param_FLOAT_SLIDER;
                i.inter.add_param.unwrap()(i.effect_ref, -1, &mut value);
                let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
                (ui.comp_ui_width, ui.comp_ui_height) = (37, 19);
                (ui.layer_ui_width, ui.layer_ui_height) = (41, 23);
                (ui.preview_ui_width, ui.preview_ui_height) = (43, 29);
                ui.events = (ae::PF_CustomEFlag_COMP
                    | ae::PF_CustomEFlag_LAYER
                    | ae::PF_CustomEFlag_PREVIEW) as _;
                i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
                o.num_params = 2;
            } else if cmd as u32 == ae::PF_Cmd_EVENT as u32 {
                let e = &mut *extra.cast::<ae::PF_EventExtra>();
                let window = (**e.contextH).w_type;
                if e.e_type as i64 == ae::PF_Event_NEW_CONTEXT as i64 {
                    let port: *const ae::PF_ItemWindowInfo = (&raw const e.effect_win).cast();
                    EMPTY_AT_OPEN.set(Some(e.evt_in_flags == 0 && empty((*port).port_rect)));
                }
                if e.e_type as i64 == ae::PF_Event_DO_CLICK as i64 {
                    let value = &mut **params.add(1);
                    value.u.fs_d.value = f64::from(e.u.do_click.screen_point.h);
                    value.uu.change_flags = ae::PF_ChangeFlag_CHANGED_VALUE as _;
                } else if e.e_type as i64 == ae::PF_Event_DRAW as i64 {
                    let (cbs, context) = (e.cbs, e.contextH);
                    let fixed = |v: f64| (v * 65536.0) as ae::PF_Fixed;
                    let (mut x, mut y) = (10.0, 20.0);
                    if window == ae::PF_Window_COMP as ae::PF_WindowType {
                        let mut m: ae::PF_FloatMatrix = std::mem::zeroed();
                        let get = cbs.get_layer2comp_xform.unwrap();
                        assert_eq!(get(cbs.refcon, context, 0, 30, &mut m), 0);
                        let m = m.mat;
                        let to = |i: usize| x * m[0][i] + y * m[1][i] + m[2][i];
                        (x, y) = (to(0), to(1));
                    } else {
                        assert_eq!(window, ae::PF_Window_LAYER as ae::PF_WindowType);
                    }
                    let (x, y) = (fixed(x), fixed(y));
                    let mut at = ae::PF_FixedPoint { x, y };
                    let to_frame = cbs.source_to_frame.unwrap();
                    assert_eq!(to_frame(cbs.refcon, context, &mut at), 0);
                    // The panel is where AE has it.
                    let port: *const ae::PF_ItemWindowInfo = (&raw const e.effect_win).cast();
                    let port = (*port).port_rect;
                    assert_eq!([port.left, port.top, port.right], [-30, -20, 610]);

                    let null: *mut c_void = std::ptr::null_mut();
                    let ui: &ae::PF_EffectCustomUISuite1 = suite(i, ae::kPFEffectCustomUISuite, 1);
                    let bot: &ae::DRAWBOT_DrawbotSuite1 = suite(i, ae::kDRAWBOT_DrawSuite, 1);
                    let on: &ae::DRAWBOT_SurfaceSuite1 = suite(i, ae::kDRAWBOT_SurfaceSuite, 2);
                    let (mut drawing, mut canvas) = (null.cast(), null.cast());
                    assert_eq!(ui.PF_GetDrawingReference.unwrap()(context, &mut drawing), 0);
                    assert_eq!(bot.GetSurface.unwrap()(drawing, &mut canvas), 0);
                    let color: ae::DRAWBOT_ColorRGBA = std::mem::zeroed();
                    let spot = ae::DRAWBOT_RectF32 {
                        left: unfixed(at.x) as f32,
                        top: unfixed(at.y) as f32,
                        width: 1.0,
                        height: 1.0,
                    };
                    assert_eq!(on.PaintRect.unwrap()(canvas, &color, &spot), 0);
                }
            }
        }
        0
    }

    #[test]
    fn clipped_controls_finish_input_with_a_title_and_without_painting() {
        type Record = (i64, i64, i32, i32, i32);
        static SEEN: std::sync::Mutex<Vec<Record>> = std::sync::Mutex::new(Vec::new());
        unsafe extern "C" fn examine(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            layer: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the event data is live for this callback. The bar owns its context.
            unsafe {
                if cmd as u32 == ae::PF_Cmd_EVENT as u32 {
                    let e = &*extra.cast::<ae::PF_EventExtra>();
                    let t = &e.effect_win;
                    SEEN.lock().unwrap().push((
                        e.e_type as i64,
                        e.evt_in_flags as i64,
                        t.horiz_offset,
                        t.param_title_frame.left,
                        t.param_title_frame.top,
                    ));
                }
                bar(cmd, input, output, params, layer, extra)
            }
        }
        let _canvas = canvas();
        let plugin = set_up("Scrolled", examine);
        let mut editors = Editors::default();
        let mut press = event(UiEventKind::Click, 15, 1);
        press.interface.title = [47, 16];
        press.interface.dont_draw = true;
        let request = dialog(DialogAction::Event(press), vec![ParamValue::Float(1.)]);
        let result = plugin
            .event(&mut editors, request, press, Asks::none())
            .unwrap();
        plugin.close_all(editors);
        assert!(result.ui.unwrap().same);
        let events = std::mem::take(&mut *SEEN.lock().unwrap());
        assert!(events.contains(&(
            ae::PF_Event_DO_CLICK as i64,
            ae::PF_EI_DONT_DRAW as i64,
            47,
            -47,
            -16
        )));
        assert!(!events.iter().any(|e| e.0 == ae::PF_Event_DRAW as i64));
    }

    #[test]
    fn only_a_control_requesting_async_frames_gets_a_second_draw() {
        static STEPS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
        unsafe extern "C" fn histogram(
            cmd: ae::PF_Cmd,
            input: *mut ae::PF_InData,
            output: *mut ae::PF_OutData,
            params: ae::PF_ParamList,
            layer: *mut ae::PF_LayerDef,
            extra: *mut c_void,
        ) -> ae::PF_Err {
            // SAFETY: the bar handles setup and context lifetime. On DRAW
            // these are the host's suites, the current effect and its event.
            unsafe {
                if cmd as u32 != ae::PF_Cmd_EVENT as u32
                    || (*extra.cast::<ae::PF_EventExtra>()).e_type as i64
                        != ae::PF_Event_DRAW as i64
                {
                    return bar(cmd, input, output, params, layer, extra);
                }
                STEPS.lock().unwrap().push("draw");
                let ui: &ae::PF_EffectCustomUISuite2 =
                    suite(&*input, ae::kPFEffectCustomUISuite, 2);
                let options: &ae::AEGP_LayerRenderOptionsSuite2 =
                    suite(&*input, ae::kAEGPLayerRenderOptionsSuite, 2);
                let frames: &ae::AEGP_RenderAsyncManagerSuite1 =
                    suite(&*input, ae::kAEGPRenderAsyncManagerSuite, 1);
                let render: &ae::AEGP_RenderSuite5 = suite(&*input, ae::kAEGPRenderSuite, 8);
                let mut manager = std::ptr::null_mut();
                let mut source = std::ptr::null_mut();
                let mut receipt = std::ptr::null_mut();
                let mut world = std::ptr::null_mut();
                if ui.PF_GetContextAsyncManager.unwrap()(input, extra.cast(), &mut manager) != 0
                    || options.AEGP_NewFromUpstreamOfEffect.unwrap()(
                        0,
                        (*input).effect_ref.cast(),
                        &mut source,
                    ) != 0
                {
                    return 3;
                }
                let ask = frames
                    .AEGP_CheckoutOrRender_LayerFrame_AsyncManager
                    .unwrap();
                let mut status = 0;
                for purpose in [41, 41, 42, 43, 44, 45] {
                    status = ask(manager, purpose, source, &mut receipt);
                    if status != 0 {
                        break;
                    }
                    if receipt.is_null() {
                        STEPS.lock().unwrap().push("empty");
                        continue;
                    }
                    status = render.AEGP_GetReceiptWorld.unwrap()(receipt, &mut world);
                    STEPS
                        .lock()
                        .unwrap()
                        .push(if world.is_null() { "missing" } else { "ready" });
                    if render.AEGP_CheckinFrame.unwrap()(receipt) != 0 {
                        status = 3;
                    }
                    if status != 0 {
                        break;
                    }
                }
                options.AEGP_Dispose.unwrap()(source);
                status
            }
        }
        let _canvas = canvas();
        let mut plugin = set_up("Histogram", histogram);
        for deferred in [true, false] {
            plugin.out_flags2 = if deferred {
                ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER as u32
            } else {
                0
            };
            let mut editors = Editors::default();
            let draw = event(UiEventKind::Draw, 0, 0);
            for revision in [51, 51, 52] {
                let mut request = dialog(DialogAction::Event(draw), vec![ParamValue::Float(1.0)]);
                request.context.animation.document = revision;
                let asks = Asks {
                    frames: Box::new(|_, _, _| {
                        STEPS.lock().unwrap().push("pixels");
                        Some(([1, 1], vec![255; 4]))
                    }),
                    ..Asks::none()
                };
                plugin.event(&mut editors, request, draw, asks).unwrap();
            }
            plugin.close_all(editors);
            let steps = std::mem::take(&mut *STEPS.lock().unwrap());
            let mut expected = Vec::new();
            for changed in [true, false, true] {
                expected.push("draw");
                if deferred {
                    if changed {
                        expected.extend(["empty"; 6]);
                        expected.extend(["pixels"; 5]);
                        expected.push("draw");
                    }
                    expected.extend(["ready"; 6]);
                } else {
                    expected.extend(["pixels", "ready"].repeat(6));
                }
            }
            assert_eq!(steps, expected);
        }
    }

    #[test]
    fn only_a_port_without_a_view_uses_its_registered_dimensions() {
        let _canvas = canvas();
        let module = set_up("Mark", mark);
        for (window, expected) in [
            (Window::Comp, [37, 19]),
            (Window::Layer, [41, 23]),
            (Window::Preview, [43, 29]),
        ] {
            let mut request = event(UiEventKind::Draw, 0, 0);
            request.frame = [0; 4];
            request.over = Some(Over {
                window,
                to_comp: affine([1., 0., 0., 1., 0., 0.]),
                middle: [0.; 2],
                to_frame: [1., 0., 0., 1., 0., 0.],
            });
            assert!(module.place_port(&mut request));
            assert_eq!(request.frame, [0, 0, expected[0], expected[1]]);
            request.frame = [-12, 7, 1260, 487];
            assert!(module.place_port(&mut request));
            assert_eq!(request.frame, [-12, 7, 1260, 487]);
        }
    }

    /// A handle is where the picture shows its point of the layer, in the
    /// Composition panel also far from the middle of a layer that is turned away
    /// from the camera, and a press there is one on it.
    #[test]
    fn a_handle_is_where_the_layer_is_seen() {
        let _canvas = canvas();
        let module = set_up("Mark", mark);
        let mut editors = Editors::default();
        let turned = [[0.92, 0.155, 0.0017], [0.0, 1.0, 0.0], [13.0, -24.8, 0.724]];
        let to_frame = [2.0, 0.0, 0.0, 2.0, 0.5, 0.25];
        let mut ask = |window, kind, at: [f64; 2]| {
            let to_comp = match window {
                Window::Comp => turned,
                Window::Layer | Window::Preview => affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            };
            let over = Over {
                window,
                to_comp,
                middle: [160.0, 90.0],
                to_frame,
            };
            let event = UiEvent {
                over: Some(over),
                panel: u64::from(window == Window::Layer),
                frame: [-30, -20, 610, 340],
                point: at.map(|v| v.round() as i32),
                ..event(kind, 0, 1)
            };
            let question = dialog(DialogAction::Event(event), vec![ParamValue::Float(0.0)]);
            let question = Dialog {
                instance: 1 + event.panel,
                ..question
            };
            let done = module.event(&mut editors, question, event, Asks::none());
            let done = done.unwrap();
            let Some(DrawCmd::Fill { path, .. }) = done.ui.unwrap().drawing.pop() else {
                panic!("nothing drawn");
            };
            let (PathEl::Move(drawn) | PathEl::Line(drawn)) = path[0] else {
                panic!("{path:?}");
            };
            (drawn.map(f64::from), done.values)
        };
        let [x, y, w] = [0, 1, 2].map(|i| 10.0 * turned[0][i] + 20.0 * turned[1][i] + turned[2][i]);
        let there = [x / w * 2.0 + 0.5, y / w * 2.0 + 0.25];
        for (window, there) in [(Window::Comp, there), (Window::Layer, [20.5, 40.25])] {
            EMPTY_AT_OPEN.set(None);
            let (drawn, _) = ask(window, UiEventKind::Draw, [0.0; 2]);
            assert_eq!(EMPTY_AT_OPEN.take(), Some(true));
            let off = (drawn[0] - there[0]).hypot(drawn[1] - there[1]);
            assert!(off < 0.05, "{window:?}: {drawn:?}, not {there:?}");
        }
        // The plug-in hears that the pointer is on what it drew.
        ask(Window::Comp, UiEventKind::Draw, [0.0; 2]);
        let flat = lens::without_camera(&turned, [160.0, 90.0]);
        let own = place([10.0, 20.0], &flat)[0] * 2.0 + 0.5;
        let (_, values) = ask(Window::Comp, UiEventKind::Click, there);
        let [(1, Value::Float(at))] = values[..] else {
            panic!("{values:?}");
        };
        assert!(
            (at - own).abs() < 2.0 && (own - there[0]).abs() > 4.0,
            "{at} {own} {there:?}"
        );
        module.close_all(editors);
    }

    pub(in crate::host) fn event(kind: UiEventKind, x: i32, clicks: u32) -> UiEvent {
        UiEvent {
            screen_origin: None,
            param: 1,
            panel: 1,
            over: None,
            kind,
            frame: [0, 0, 180, 40],
            scale: 2.0,
            interface: Interface {
                panel: [200; 3],
                text: [20, 30, 40],
                ..Interface::DARK
            },
            point: [x, 10],
            clicks,
            modifiers: Default::default(),
        }
    }

    /// The part that shows, in what a plug-in draws in, as AE 26.2.1 says it: a comp
    /// panel's and a control's, then twice as large and moved by 5, 3; and back.
    #[test]
    fn clip_bounds_are_of_what_is_drawn_in() {
        let _canvas = canvas();
        let on = &crate::drawbot::SURFACE_SUITE;
        let none = std::ptr::null_mut::<ae::_DRAWBOT_SurfaceRef>;
        let twice = ae::DRAWBOT_MatrixF32 {
            mat: [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [5.0, 3.0, 1.0]],
        };
        // SAFETY: the runner's own suite, values and out pointers of our own.
        unsafe {
            let shows = || {
                let mut r: ae::DRAWBOT_Rect32 = std::mem::zeroed();
                let mut scale = 0.0;
                assert_eq!(on.GetClipBounds.unwrap()(none(), &mut r), 0);
                let of = on.GetTransformToScreenScale.unwrap();
                assert_eq!(of(none(), &mut scale), 0);
                ([r.left, r.top, r.width, r.height], scale)
            };
            let transform = || assert_eq!(on.Transform.unwrap()(none(), &twice), 0);
            for (frame, first, then) in [
                (
                    [-279, -150, 600, 330],
                    [-279, -150, 879, 480],
                    [-142, -77, 440, 241],
                ),
                ([52, 324, 289, 366], [52, 324, 237, 42], [23, 160, 119, 22]),
            ] {
                crate::drawbot::begin(frame, 1.0);
                assert_eq!(shows(), (first, 1.0));
                assert_eq!(on.PushStateStack.unwrap()(none()), 0);
                transform();
                assert_eq!(shows(), (then, 2.0));
                assert_eq!(on.PopStateStack.unwrap()(none()), 0);
                assert_eq!(shows(), (first, 1.0));
            }
            // What is clipped while it is twice as large is as large as it says.
            crate::drawbot::begin([0, 0, 100, 100], 1.0);
            transform();
            let part = ae::DRAWBOT_Rect32 {
                left: 4,
                top: 0,
                width: 10,
                height: 10,
            };
            let clip = on.Clip.unwrap();
            assert_eq!(clip(none(), std::ptr::null_mut(), &part), 0);
            assert_eq!(shows().0, [4, 0, 10, 10]);
            crate::drawbot::end();
        }
    }

    /// A control that counts with the A key, asks to be drawn at every other idle event and
    /// says in its colour whether its panel is the active one. It wants everything drawn again
    /// whatever it hears, but for keys that are not its own and clicks.
    unsafe extern "C" fn keys(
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
                    o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
                }
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    let mut slider: ae::PF_ParamDef = std::mem::zeroed();
                    slider.param_type = ae::PF_Param_FLOAT_SLIDER;
                    slider.ui_flags = ae::PF_PUI_CONTROL as _;
                    (slider.ui_width, slider.ui_height) = (100, 20);
                    i.inter.add_param.unwrap()(i.effect_ref, -1, &mut slider);
                    let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
                    ui.events = (ae::PF_CustomEFlag_COMP | ae::PF_CustomEFlag_EFFECT) as _;
                    i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
                    o.num_params = 2;
                }
                c if c == ae::PF_Cmd_EVENT as u32 => {
                    let e = &mut *extra.cast::<ae::PF_EventExtra>();
                    let state = &mut (**e.contextH).plugin_state;
                    let says = [ae::PF_Event_KEYDOWN, ae::PF_Event_DO_CLICK];
                    if !says.map(|e| e as ae::PF_EventType).contains(&e.e_type) {
                        o.out_flags |= ae::PF_OutFlag_REFRESH_UI as i32;
                    }
                    match e.e_type {
                        t if t == ae::PF_Event_KEYDOWN as ae::PF_EventType => {
                            let key = e.u.key_down;
                            assert_eq!((key.screen_point.h, key.screen_point.v), (7, 10));
                            if key.keycode == 0x8000_0043u32 as ae::PF_KeyCode {
                                let item: &ae::PF_AdvItemSuite1 = suite(i, ae::kPFAdvItemSuite, 1);
                                assert_eq!(item.PF_TouchActiveItem.unwrap()(), 0);
                            }
                            if key.keycode == 0x8000_0042u32 as ae::PF_KeyCode {
                                let v1: &ae::PF_AdvAppSuite1 = suite(i, ae::kPFAdvAppSuite, 1);
                                let v2: &ae::PF_AdvAppSuite2 = suite(i, ae::kPFAdvAppSuite, 2);
                                assert_eq!(v1.PF_RefreshAllWindows.unwrap()(), 0);
                                assert_eq!(v2.PF_RefreshAllWindows.unwrap()(), 0);
                            }
                            if key.keycode == 0x8000_0041u32 as ae::PF_KeyCode {
                                assert!(key.modifiers & ae::PF_Mod_SHIFT_KEY as i32 != 0);
                                let slider = &mut **params.add(1);
                                slider.u.fs_d.value += 1.0;
                                slider.uu.change_flags |= ae::PF_ChangeFlag_CHANGED_VALUE as i32;
                                e.evt_out_flags |= ae::PF_EO_HANDLED_EVENT as i32;
                                o.out_flags |= ae::PF_OutFlag_REFRESH_UI as i32;
                            }
                        }
                        t if t == ae::PF_Event_IDLE as ae::PF_EventType => {
                            state[0] += 1;
                            if state[0] % 2 == 0 {
                                e.evt_out_flags |= ae::PF_EO_UPDATE_NOW as i32;
                            }
                        }
                        t if t == ae::PF_Event_ACTIVATE as ae::PF_EventType => state[1] = 1,
                        t if t == ae::PF_Event_DEACTIVATE as ae::PF_EventType => state[1] = 0,
                        t if t == ae::PF_Event_DO_CLICK as ae::PF_EventType => {
                            e.u.do_click.send_drag = 1;
                            e.evt_out_flags |= ae::PF_EO_NEVER_UPDATE as i32;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        0
    }

    #[test]
    fn both_app_suites_refresh_once_without_a_parameter_change() {
        let _canvas = canvas();
        let module = set_up("Keys", keys);
        let mut editors = Editors::default();
        for kind in [
            UiEventKind::Draw,
            UiEventKind::Key(0x8000_0042),
            UiEventKind::Draw,
            UiEventKind::Key(0x8000_0043),
            UiEventKind::Draw,
        ] {
            let _ = wants_panels_again();
            let input = event(kind, 7, 1);
            let question = dialog(DialogAction::Event(input), vec![ParamValue::Float(4.0)]);
            let done = module
                .event(&mut editors, question, input, Asks::none())
                .unwrap();
            assert!(done.values.is_empty());
            assert_eq!(wants_panels_again(), matches!(kind, UiEventKind::Key(_)));
            assert!(!wants_panels_again());
        }
    }

    /// Keys go to the plug-in, which says whether they were for it; idle events and those
    /// about the panel only draw what it asks for (AE 26.2.1).
    #[test]
    fn a_plugin_gets_keys_and_idle_time() {
        let _canvas = canvas();
        let module = set_up("Keys", keys);
        let mut editors = Editors::default();
        let mut ask = |kind| {
            let mut event = event(kind, 7, 1);
            event.modifiers.shift = true;
            let question = dialog(DialogAction::Event(event), vec![ParamValue::Float(4.0)]);
            let done = module
                .event(&mut editors, question, event, Asks::none())
                .unwrap();
            (done.values, done.ui.unwrap())
        };
        let _ = wants_panels_again();
        // Drawn once, that is all: it says so every time.
        assert!(!ask(UiEventKind::Draw).1.same && !wants_panels_again());
        assert!(ask(UiEventKind::Hover).1.same && !wants_panels_again());
        assert!(ask(UiEventKind::Left).1.same && !wants_panels_again());
        let (values, ui) = ask(UiEventKind::Key(0x8000_0041));
        assert_eq!(values, [(1, Value::Float(5.0))]);
        assert!(ui.handled && !ui.same && wants_panels_again());
        // Left: BAE's own.
        let (values, ui) = ask(UiEventKind::Key(42));
        assert!(values.is_empty() && !ui.handled && ui.same && !wants_panels_again());
        assert!(ask(UiEventKind::Active(true)).1.same);
        assert!(ask(UiEventKind::Idle).1.same && wants_panels_again());
        assert!(!ask(UiEventKind::Idle).1.same);
        assert!(ask(UiEventKind::Idle).1.same);
        let (_, ui) = ask(UiEventKind::Click);
        assert!(ui.holds_picture && ui.drag && !ui.handled);
        module.close_all(editors);
    }

    #[test]
    fn a_plugin_draws_its_control_and_follows_the_pointer() {
        let _canvas = canvas();
        let module = set_up("Bar", bar);
        let mut editors = Editors::default();
        let mut ask = |instance, kind, x, clicks, value| {
            let event = event(kind, x, clicks);
            let question = dialog(DialogAction::Event(event), vec![ParamValue::Float(value)]);
            let question = Dialog {
                instance,
                ..question
            };
            let asks = Asks {
                pick: Box::new(|title, color| {
                    assert_eq!((title, color), ("Bar", [0.5, 0.0, 0.0, 1.0]));
                    Some([0.25, 0.0, 0.0, 1.0])
                }),
                ..Asks::none()
            };
            let result = module.event(&mut editors, question, event, asks).unwrap();
            (result.values, result.ui.unwrap())
        };
        let wide = |ui: &UiAnswer| match &ui.drawing[0] {
            DrawCmd::Fill { path, color, .. } => {
                assert_eq!(*color, [1.0, 0.5, 0.0, 1.0]);
                match path[1] {
                    PathEl::Line([x, _]) => x,
                    _ => panic!("{path:?}"),
                }
            }
            other => panic!("{other:?}"),
        };
        EMPTY_AT_OPEN.set(None);
        let (values, ui) = ask(1, UiEventKind::Draw, 0, 0, 30.0);
        assert_eq!(EMPTY_AT_OPEN.take(), Some(true));
        assert!(values.is_empty() && !ui.drag);
        assert_eq!(wide(&ui), 30.0);
        let DrawCmd::Fill { path, even_odd, .. } = &ui.drawing[1] else {
            panic!("{:?}", ui.drawing[1]);
        };
        let line = [PathEl::Move([1.0, 2.0]), PathEl::Line([3.0, 4.0])];
        assert_eq!((path.as_slice(), *even_odd), (line.as_slice(), true));
        assert_eq!(
            ui.drawing[2],
            DrawCmd::Text {
                origin: [5.0, 12.0],
                text: "宽度".into(),
                size: 11.0,
                color: [1.0, 0.5, 0.0, 1.0],
                align: Align::Right,
                width: Some(50.0),
                ellipsis: false,
            }
        );
        // A handle as AE draws its own: its shadow first.
        let [
            DrawCmd::Save,
            DrawCmd::Transform(_),
            shadow,
            DrawCmd::Restore,
            handle,
        ] = &ui.drawing[3..]
        else {
            panic!("{:?}", &ui.drawing[3..]);
        };
        assert!(matches!(shadow, DrawCmd::Fill { color, .. } if *color == [0.3, 0.3, 0.3, 0.75]));
        assert!(matches!(handle, DrawCmd::Fill { color, path, .. }
            if color[0] > 0.5 && path[0] == PathEl::Move([6.5, 6.5])));
        // It is drawn with what the click changed.
        let (values, ui) = ask(1, UiEventKind::Click, 70, 1, 30.0);
        assert_eq!(values, [(1, Value::Float(70.0))]);
        assert!(ui.drag && wide(&ui) == 70.0);
        let info = ui.info.unwrap();
        assert_eq!(info.lines, ["Bar"]);
        assert_eq!(info.color, Some([255, 127, 0, 255]));
        let (values, ui) = ask(1, UiEventKind::Drag { last: false }, 80, 1, 70.0);
        assert!(ui.info.is_none());
        assert_eq!(values, [(1, Value::Float(80.0))]);
        assert!(ui.drag);
        let (values, ui) = ask(1, UiEventKind::Drag { last: true }, 90, 1, 80.0);
        assert_eq!(values, [(1, Value::Float(90.0))]);
        assert!(!ui.drag);
        let (values, _) = ask(1, UiEventKind::Click, 90, 2, 90.0);
        assert_eq!(values, [(1, Value::Float(0.25))]);
        // It is drawn again when the pointer leaves, as it asks then.
        let (_, ui) = ask(1, UiEventKind::Hover, 90, 0, 90.0);
        assert!(ui.same && ui.drawing.is_empty());
        let (_, ui) = ask(1, UiEventKind::Left, 90, 0, 90.0);
        assert!(!ui.same && wide(&ui) == 90.0);
        // Another effect has a context of its own; the oldest is closed.
        for instance in 2..=10 {
            ask(instance, UiEventKind::Draw, 0, 0, 1.0);
        }
        assert_eq!(OPEN.load(Ordering::Relaxed), EDITORS as i32);
        module.close_all(editors);
        assert_eq!(OPEN.load(Ordering::Relaxed), 0);
    }

    /// The callbacks of an event in the Composition panel go from the layer to
    /// the composition to the panel, and back; in Effect Controls nowhere.
    #[test]
    fn points_go_between_the_layer_and_the_panel() {
        let over = Over {
            window: Window::Comp,
            // A quarter turn, twice as large, moved.
            to_comp: affine([0.0, 2.0, -2.0, 0.0, 100.0, 50.0]),
            middle: [100.0, 50.0],
            to_frame: [0.5, 0.0, 0.0, 0.5, 10.0, 20.0],
        };
        let mut picture = Picture {
            over,
            took_matrix: Cell::new(false),
            took_points: Cell::new(false),
        };
        let refcon: *mut c_void = (&raw mut picture).cast();
        let fixed = |v: f64| (v * 65536.0) as ae::PF_Fixed;
        let mut at = ae::PF_FixedPoint {
            x: fixed(10.0),
            y: fixed(5.0),
        };
        let place = |at: &ae::PF_FixedPoint| [unfixed(at.x), unfixed(at.y)];
        let context = std::ptr::null_mut();
        // SAFETY: this event's view, and a point.
        unsafe {
            assert_eq!(layer_to_comp(refcon, context, 0, 30, &mut at), 0);
            assert_eq!(place(&at), [90.0, 70.0]);
            assert_eq!(source_to_frame(refcon, context, &mut at), 0);
            assert_eq!(place(&at), [55.0, 55.0]);
            assert_eq!(frame_to_source(refcon, context, &mut at), 0);
            assert_eq!(comp_to_layer(refcon, context, 0, 30, &mut at), 0);
            assert_eq!(place(&at), [10.0, 5.0]);
            let null = std::ptr::null_mut();
            assert_eq!(layer_to_comp(null, context, 0, 30, &mut at), 0);
            assert_eq!(place(&at), [10.0, 5.0]);
            let (mut exists, mut matrix) = (0, std::mem::zeroed::<ae::PF_FloatMatrix>());
            let done = comp_to_layer_matrix(refcon, context, 0, 30, &mut exists, &mut matrix);
            assert_eq!((done, exists), (0, 1));
            // (90, 70) as a row before it is (10, 5).
            let m = matrix.mat;
            let to = |i: usize| 90.0 * m[0][i] + 70.0 * m[1][i] + m[2][i];
            assert_eq!([to(0), to(1), to(2)], [10.0, 5.0, 1.0]);
            // Further right is further away, seen by a camera.
            picture.over.to_comp = [[2.0, 1.0, 0.01], [0.0, 2.0, 0.0], [0.0, 0.0, 1.0]];
            let refcon: *mut c_void = (&raw mut picture).cast();
            (at.x, at.y) = (fixed(100.0), fixed(50.0));
            assert_eq!(layer_to_comp(refcon, context, 0, 30, &mut at), 0);
            assert_eq!(place(&at), [100.0, 100.0]);
            assert_eq!(comp_to_layer(refcon, context, 0, 30, &mut at), 0);
            assert_eq!(place(&at), [100.0, 50.0]);
            // The matrix is right there, and nearly right next to it.
            assert_eq!(layer_to_comp_matrix(refcon, context, 0, 30, &mut matrix), 0);
            let m = matrix.mat;
            assert_eq!([m[0][2], m[1][2], m[2][2]], [0.0, 0.0, 1.0]);
            for (x, off) in [(100.0, 1e-9), (102.0, 0.03), (98.0, 0.03)] {
                let near = |i: usize| x * m[0][i] + 50.0 * m[1][i] + m[2][i];
                let w = 1.0 + 0.01 * x;
                let exact = [2.0 * x / w, (x + 100.0) / w];
                assert!((near(0) - exact[0]).abs() < off, "{x}");
                assert!((near(1) - exact[1]).abs() < off, "{x}");
            }
        }
    }

    /// Without `PF_CustomEFlag_COMP` there are no handles, and BAE asks once.
    #[test]
    fn a_plugin_without_handles_says_so() {
        let module = set_up("Bar", bar);
        let mut handles = event(UiEventKind::Draw, 0, 0);
        let same = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        handles.over = Some(Over {
            window: Window::Comp,
            to_comp: affine(same),
            middle: [0.0; 2],
            to_frame: same,
        });
        let question = dialog(DialogAction::Event(handles), vec![ParamValue::Float(1.0)]);
        let mut editors = Editors::default();
        let done = module.event(&mut editors, question, handles, Asks::none());
        assert!(done.unwrap().ui.unwrap().never);
        assert!(editors.all.is_empty());
    }

    #[test]
    fn only_a_control_of_its_own_gets_events() {
        let module = set_up("Bar", bar);
        let mut elsewhere = event(UiEventKind::Draw, 0, 0);
        elsewhere.param = 0;
        let question = dialog(DialogAction::Event(elsewhere), vec![ParamValue::Float(1.0)]);
        let mut editors = Editors::default();
        let done = module.event(&mut editors, question, elsewhere, Asks::none());
        assert!(done.is_err());
        module.close_all(editors);
    }
}
