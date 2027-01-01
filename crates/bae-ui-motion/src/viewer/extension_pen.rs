//! The selected path.pen replacement owns input only in the active viewer.
//! A change of target retires the entire mailbox, including any late reply.

use super::{
    extension_draw as draw, overlay, pen_tool,
    prefs::ViewerPrefs,
    select_tool,
    shape_tool::{self, Target},
};
use crate::{
    render::View,
    session::SharedSession,
    tools::{self, Tool, cursor, extensions::Replacement},
};
use bae_anim::{
    EvaluatedComp,
    glam::{DMat3, DMat4, DVec2},
};
use bae_model::{BezierPath, PrimPath, Stage, Time};
use bae_motion::{
    path::PATH_ATTR,
    query::{self, CompInfo},
    tool_path::Edit,
};
use bae_script::tool::{Answer, Cursor, Event, Fault, Mark, Runner};
use bae_ui::{PanelContext, tr};
use egui::{Color32, Key, Modifiers, Painter, Pos2, Response, Ui};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, mpsc};

#[derive(PartialEq)]
struct Scope {
    stage: u64,
    revision: u64,
    time: Time,
    comp: PrimPath,
    selection: Vec<PrimPath>,
    path: Option<PrimPath>,
    target: Target,
}

impl Scope {
    fn current(
        stage: &Stage,
        session: &SharedSession,
        info: &CompInfo,
        on: Option<&PrimPath>,
        mask: bool,
    ) -> Self {
        let s = session.lock();
        let selection = on.map_or_else(|| s.selected_layers.clone(), |l| vec![l.clone()]);
        let path = s
            .selected_props
            .iter()
            .filter(|(_, a)| a == PATH_ATTR)
            .map(|(p, _)| p.clone())
            .chain(
                s.selected_groups
                    .iter()
                    .filter_map(|id| crate::session::group_prim(id)),
            )
            .find(|p| {
                query::owning_layer(stage, p).is_some_and(|l| selection.contains(&l))
                    && query::attr_spec(stage, p, PATH_ATTR).is_some()
            });
        let target = on.map_or_else(
            || Target::of(stage, &info.path, &selection, mask),
            |l| Target::Mask(l.clone()),
        );
        Self {
            stage: stage.instance_id(),
            revision: stage.revision(),
            time: s.time(&info.path),
            comp: info.path.clone(),
            selection,
            path,
            target,
        }
    }
}

struct Plane {
    layer: DMat4,
    path: DMat4,
    color: Color32,
    geometry: Option<BezierPath>,
}

impl Plane {
    fn new(
        cx: &PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        comp: &EvaluatedComp,
        view: &View,
        scope: &Scope,
    ) -> Option<Self> {
        let target = &scope.target;
        let layer = target.layer().and_then(|l| comp.layer(l));
        let matrix = layer.map_or_else(
            || shape_tool::target_matrix(info, comp, target, view),
            |l| overlay::mask_matrix(comp, l, Some(view)),
        );
        if let Some(path) = &scope.path {
            let prefs = ViewerPrefs::current(cx.resources);
            let mut item =
                overlay::editable_paths(cx.stage, comp, &scope.selection, Some(prefs), Some(view))
                    .into_iter()
                    .find(|p| &p.prim == path)?;
            let l = comp.layer(&query::owning_layer(cx.stage, path)?)?;
            let projected = overlay::mask_matrix(comp, l, Some(view));
            if l.switches.three_d && cx.stage.prim(path)?.is_a(&bae_model::PrimType::PATH) {
                item.to_comp = projected * l.world_matrix.inverse() * item.to_comp;
            }
            return Some(Self {
                layer: projected,
                path: item.to_comp,
                color: item.color,
                geometry: Some(item.path),
            });
        }
        let pixel = session.lock().info.color;
        Some(Self {
            layer: matrix,
            path: matrix,
            color: shape_tool::preview_color(cx, target, info, pixel),
            geometry: None,
        })
    }
}

struct Input {
    kind: &'static str,
    position: Pos2,
    modifiers: Modifiers,
    key: Option<Key>,
}

pub(super) struct Gesture {
    pen: Arc<Replacement>,
    scope: Scope,
    runner: Runner,
    pub pressed: bool,
    new_path: bool,
    last: Option<(Pos2, Modifiers, DMat3)>,
    serial: u64,
    barrier: Option<u64>,
    deferred: VecDeque<Input>,
    receipt: Option<mpsc::Receiver<PrimPath>>,
    marks: Vec<Mark>,
    preview: Option<BezierPath>,
    cursor: Cursor,
    controls: Option<Value>,
}

impl Gesture {
    pub fn preview(&self) -> Option<(PrimPath, BezierPath)> {
        Some((self.scope.path.clone()?, self.preview.clone()?))
    }

    fn set_scope(&mut self, stage: &Stage, scope: Scope) {
        self.controls = scope
            .path
            .as_ref()
            .and_then(|path| self.pen.command.controls(stage, path, scope.time));
        self.scope = scope;
        self.last = None;
        self.preview = None;
        self.barrier = None;
    }

    fn start(pen: Arc<Replacement>, scope: Scope, stage: &Stage, ui: &Ui) -> Result<Self, Fault> {
        let context = ui.ctx().clone();
        let runner = Runner::start(pen.code.clone(), move || context.request_repaint())?;
        let controls = scope
            .path
            .as_ref()
            .and_then(|path| pen.command.controls(stage, path, scope.time));
        let new_path = scope.path.is_none();
        Ok(Self {
            pen,
            scope,
            runner,
            pressed: false,
            new_path,
            last: None,
            serial: 0,
            barrier: None,
            deferred: VecDeque::new(),
            receipt: None,
            marks: Vec::new(),
            preview: None,
            cursor: Cursor::Default,
            controls,
        })
    }

    fn finish(&self, session: &SharedSession) {
        if let Some(path) = &self.scope.path {
            let mut s = session.lock();
            s.selected_groups
                .retain(|id| crate::session::group_prim(id).as_ref() != Some(path));
            s.selected_props
                .retain(|(prim, attr)| prim != path || attr != PATH_ATTR);
        }
    }

    pub(super) fn cancel(&self, session: &SharedSession) {
        if self.new_path {
            self.finish(session);
        }
    }

    fn collect(&mut self, ui: &Ui, resp: &Response, m: DMat3) {
        ui.input(|i| {
            let p = &i.pointer;
            let position = p.interact_pos().or_else(|| self.last.map(|l| l.0));
            let Some(position) = position else { return };
            let here = resp.hovered() || resp.is_pointer_button_down_on() || resp.clicked();
            let stamp = (position, i.modifiers, m);
            let mut add = |kind, key| {
                self.deferred.push_back(Input {
                    kind,
                    position,
                    modifiers: i.modifiers,
                    key,
                })
            };
            if here && p.primary_pressed() {
                self.pressed = true;
                add("down", None);
            } else if self.last != Some(stamp) && !p.primary_released() && (self.pressed || here) {
                add(if self.pressed { "drag" } else { "move" }, None);
            }
            if self.pressed && p.primary_released() {
                self.pressed = false;
                add(
                    if resp.double_clicked() {
                        "doubleClick"
                    } else {
                        "up"
                    },
                    None,
                );
            }
            if here || self.pressed {
                for event in &i.events {
                    if let egui::Event::Key {
                        key, pressed: true, ..
                    } = event
                        && !i.modifiers.command
                        && *key != Key::Escape
                    {
                        add("key", Some(*key));
                    }
                }
                self.last = Some(stamp);
            }
        });
    }

    fn submit(&mut self, view: &View, plane: &Plane, screen: DMat3, ppp: f32) -> Result<(), Fault> {
        if self.deferred.len() > 32 {
            return Err(Fault::Busy);
        }
        while self.barrier.is_none()
            && let Some(input) = self.deferred.pop_front()
        {
            let kind = input.kind;
            let mouse =
                DVec2::new(input.position.x.into(), input.position.y.into()) * f64::from(ppp);
            let comp = view.to_comp(input.position);
            let layer = draw::project(draw::plane(plane.layer).inverse(), comp);
            let point = draw::project(screen.inverse(), mouse);
            if !point.is_finite() || !layer.is_finite() {
                continue;
            }
            let dx = draw::project(screen, point + DVec2::X) - mouse;
            let mods = input.modifiers;
            let mut data = json!({
                "time":self.scope.time.flicks(), "comp":comp.to_array(), "layer":layer.to_array(), "point":point.to_array(),
                "zoom":dx.length(), "rotation":dx.y.atan2(dx.x).to_degrees(), "to_screen":screen.to_cols_array(),
                "shift":mods.shift, "ctrl":mods.ctrl, "alt":mods.alt, "meta":mods.mac_cmd,
            });
            if let Some(key) = input.key {
                data["key"] = Value::from(key.name());
            }
            if let Some(hit) = draw::hit(&self.marks, screen, mouse, ppp) {
                data["hit"] = Value::from(hit);
            }
            if let Some(path) = &plane.geometry {
                data["path"] = json!({"vertices":path.vertices,"in_tangents":path.in_tangents,"out_tangents":path.out_tangents,"closed":path.closed});
            }
            if let Some(controls) = &self.controls {
                data["controls"] = controls.clone();
            }
            self.serial += 1;
            self.runner.post(Event {
                serial: self.serial,
                kind,
                data,
            })?;
            if matches!(kind, "up" | "doubleClick") || input.key == Some(Key::Enter) {
                self.barrier = Some(self.serial);
            }
        }
        Ok(())
    }

    fn receive(
        &mut self,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        info: &CompInfo,
        plane: &Plane,
    ) -> Result<(), Fault> {
        while let Some(Answer {
            serial,
            kind,
            reply,
        }) = self.runner.poll()?
        {
            self.marks = reply.draw;
            self.cursor = reply.cursor;
            self.preview = reply.path;
            if self.barrier != Some(serial) {
                continue;
            }
            self.barrier = None;
            let Some(mut shape) = self.preview.take() else {
                if kind == "doubleClick" || kind == "key" {
                    self.finish(session);
                    self.marks.clear();
                    self.last = None;
                }
                continue;
            };
            let edit = if let Some(path) = &self.scope.path {
                if let Some(b) = &plane.geometry {
                    shape.feather.clone_from(&b.feather);
                }
                Edit::Replace {
                    path: path.clone(),
                    shape,
                }
            } else {
                let options = tools::shared(cx.resources).lock().options.clone();
                let (_, cmd, params) = shape_tool::prepare(
                    cx,
                    session,
                    info,
                    &self.scope.target,
                    pen_tool::path_geometry(shape),
                    false,
                    &options,
                    plane.color,
                )
                .ok_or(Fault::Invalid)?;
                if cmd == "mask.create" {
                    Edit::CreateMask(params)
                } else {
                    Edit::AddShape(params)
                }
            };
            let (params, receipt) =
                self.pen
                    .command
                    .queue(cx.stage, self.scope.time, edit, reply.controls);
            self.receipt = Some(receipt);
            cx.invoke_with(self.pen.command.id(), params);
            break;
        }
        Ok(())
    }

    fn cursor(&self) -> cursor::Cursor {
        match self.cursor {
            Cursor::Crosshair => cursor::Cursor::System(egui::CursorIcon::Crosshair),
            Cursor::Move => cursor::Cursor::System(egui::CursorIcon::Move),
            Cursor::Add => cursor::for_tool(Tool::AddVertex, Default::default()),
            Cursor::Subtract => cursor::for_tool(Tool::DeleteVertex, Default::default()),
            Cursor::Default => cursor::Cursor::System(egui::CursorIcon::Default),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn frame(
    active: &mut Option<Box<Gesture>>,
    pen: Arc<Replacement>,
    ui: &Ui,
    resp: &Response,
    cx: &mut PanelContext<'_>,
    session: &SharedSession,
    info: &CompInfo,
    comp: &EvaluatedComp,
    view: &View,
    painter: &Painter,
    on: Option<&PrimPath>,
) -> Option<pen_tool::PenCursor> {
    if active.is_none() && !resp.hovered() && !resp.is_pointer_button_down_on() && !resp.clicked() {
        return None;
    }
    let tools = tools::shared(cx.resources);
    let mask = tools.lock().options.creates_mask;
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        if let Some(g) = active.take() {
            g.cancel(session);
        }
        return None;
    }
    let mut run = || -> Result<Option<cursor::Cursor>, Fault> {
        if let Some(g) = active.as_mut()
            && Arc::ptr_eq(&pen, &g.pen)
            && let Some(receipt) = g.receipt.take()
        {
            match receipt.try_recv() {
                Ok(path)
                    if g.scope.stage == cx.stage.instance_id()
                        && g.scope.comp == info.path
                        && cx.stage.prim(&path).is_some()
                        && {
                            // Another panel may have changed the target since
                            // the command ran. Never steal the selection back.
                            let s = session.lock();
                            g.scope.time == s.time(&info.path)
                                && match on {
                                    Some(layer) => g.scope.selection == std::slice::from_ref(layer),
                                    None => g.scope.selection == s.selected_layers,
                                }
                        } =>
                {
                    select_tool::target_path(cx.stage, &mut session.lock(), &path);
                    g.set_scope(cx.stage, Scope::current(cx.stage, session, info, on, mask));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    g.receipt = Some(receipt);
                    ui.ctx().request_repaint();
                    return Ok(Some(g.cursor()));
                }
                _ => {
                    if g.scope.stage == cx.stage.instance_id() && g.scope.comp == info.path {
                        g.cancel(session);
                    }
                    *active = None;
                }
            }
        }
        let mut scope = Scope::current(cx.stage, session, info, on, mask);
        if let Some(g) = active.as_ref()
            && (g.scope != scope || !Arc::ptr_eq(&g.pen, &pen))
        {
            if g.scope.stage == scope.stage
                && g.scope.comp == scope.comp
                && (g.scope.time != scope.time
                    || g.scope.selection != scope.selection
                    || !Arc::ptr_eq(&g.pen, &pen))
            {
                g.cancel(session);
                scope = Scope::current(cx.stage, session, info, on, mask);
            }
            *active = None;
        }
        let Some(plane) = Plane::new(cx, session, info, comp, view, &scope) else {
            *active = None;
            return Ok(None);
        };
        let ppp = ui.ctx().pixels_per_point();
        let screen = draw::screen(view, ppp) * draw::plane(plane.path);
        if !screen.is_finite() || screen.determinant().abs() < 1e-14 {
            *active = None;
            return Ok(None);
        }
        if active.is_none() {
            if !resp.hovered() && !resp.is_pointer_button_down_on() && !resp.clicked() {
                return Ok(None);
            }
            *active = Some(Box::new(Gesture::start(pen.clone(), scope, cx.stage, ui)?));
        }
        let g = active.as_mut().unwrap();
        g.receive(cx, session, info, &plane)?;
        g.collect(ui, resp, screen);
        if g.receipt.is_none() {
            g.submit(view, &plane, screen, ppp)?;
        } else {
            ui.ctx().request_repaint();
        }
        if let Some(path) = &g.preview {
            painter.extend(overlay::path_shapes(
                path,
                &plane.path,
                view,
                egui::Stroke::new(1.0, plane.color),
            ));
        }
        draw::paint(painter, &g.marks, screen, plane.color);
        Ok(Some(g.cursor()))
    };
    match run() {
        Ok(cursor) => Some(pen_tool::PenCursor {
            tool: Tool::Pen,
            close: false,
            cursor,
        }),
        Err(fault) => {
            *active = None;
            tools.lock().choose_pen(None);
            let reason = match fault {
                Fault::Slow => {
                    "BAE switched back to its Pen after the tool exceeded 50 ms three times in a row."
                }
                Fault::Busy => "BAE switched back to its Pen because the tool stopped responding.",
                Fault::Invalid => {
                    "BAE switched back to its Pen because the tool returned an invalid drawing."
                }
                Fault::Script => "BAE switched back to its Pen because the tool failed.",
                Fault::Limit => {
                    "BAE kept the last edit and switched back to its Pen because the path exceeds 4096 points or the reply exceeds 1 MiB."
                }
            };
            crate::dialogs::alert(cx, tr("Pen Tool"), tr(reason).into());
            None
        }
    }
}
