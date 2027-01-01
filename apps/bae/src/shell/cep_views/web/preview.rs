//! Only the latest pixel export survives. Queue work once per UI pass,
//! after the composition viewer. No script or pixels cross the UI paint lock.

use super::{RequestAsyncResponder, WebPage, respond};
use crate::cep::PanelSurface;
use bae_script::ProjectAccess;
use bae_ui_motion::panel_preview::{Pace, Picture, Port, Spec, Update};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Pictures {
    stage: Option<u64>,
    pace: Pace,
    native: Option<Box<Lane>>,
    export: Option<Box<Lane>>,
    answer: Option<RequestAsyncResponder>,
}

struct Lane {
    spec: Spec,
    port: Option<Port>,
    picture: Option<Box<Picture>>,
    restart: bool,
    failed: Option<u64>,
}

impl Lane {
    fn update(
        &mut self,
        resources: &bae_app::Resources,
        stage: &bae_model::Stage,
        ctx: &egui::Context,
        pixels: bool,
        pace: &mut Pace,
    ) -> Result<Update, &'static str> {
        if self.failed == Some(stage.revision()) {
            return Ok(Update::Waiting);
        }
        if self.picture.as_ref().is_none_or(|p| !p.valid(resources)) {
            self.picture = Some(Box::new(Picture::new(
                resources,
                self.spec.clone(),
                pixels,
                self.port.clone(),
            )?));
        } else if self.restart
            && let Some(p) = &mut self.picture
        {
            p.restart(self.spec.clone())?;
        }
        self.restart = false;
        self.picture
            .as_mut()
            .unwrap()
            .update(resources, stage, ctx, pace)
    }
}

impl Pictures {
    pub(super) fn bind(&mut self, page: &WebPage, stage: &bae_model::Stage) {
        let id = stage.instance_id();
        if self.stage.replace(id).is_some_and(|old| old != id) {
            self.release(page);
        }
    }

    pub(super) fn showing(&self) -> bool {
        self.native.is_some()
    }

    fn cancel(&mut self) {
        if let Some(answer) = self.answer.take() {
            respond(answer, Err("cancelled".into()));
        }
    }

    pub(super) fn request(
        &mut self,
        page: &WebPage,
        request: &mut Value,
        answer: RequestAsyncResponder,
    ) {
        let grants = &page.permissions;
        if !grants.render || grants.project == Some(ProjectAccess::None) {
            return respond(
                answer,
                Err("render and project read permission required".into()),
            );
        }
        let pixels = request["op"] == "frame";
        if request["op"] == "preview" && request["spec"].is_null() {
            self.native = None;
            *page.surface.lock().unwrap() = None;
            return respond(answer, Ok(Value::Null));
        }
        let geometry = if pixels {
            None
        } else {
            let Some(mut surface) = PanelSurface::parse(&mut request["geometry"]) else {
                return respond(answer, Err("invalid preview geometry".into()));
            };
            if request["op"] == "geometry" {
                let mut slot = page.surface.lock().unwrap();
                if let Some(old) = &mut *slot {
                    surface.image = old.image;
                    surface.transparent = old.transparent;
                    *old = surface;
                }
                return respond(answer, Ok(Value::Null));
            }
            Some(surface)
        };
        let Ok(spec) = serde_json::from_value::<Spec>(request["spec"].take()) else {
            return respond(answer, Err("invalid preview request".into()));
        };
        if let Err(e) = spec.check() {
            return respond(answer, Err(e.into()));
        }
        let slot = if pixels {
            &mut self.export
        } else {
            &mut self.native
        };
        if let Some(old) = slot
            && old.spec.wgsl == spec.wgsl
        {
            old.restart |= pixels || old.spec != spec;
            old.failed = None;
            old.spec = spec;
        } else {
            let port: Option<Port> = match &spec.wgsl {
                None => None,
                Some(_) if !grants.effects => {
                    return respond(answer, Err("effects permission required".into()));
                }
                Some(source) => match bae_plugin::project_effects::port(&page.plugin, source) {
                    Ok(effect) => Some(effect),
                    Err(d) => {
                        let data = json!({"code":"shader","error":d.message,"line":d.line,"column":d.column});
                        return answer.respond(super::super::response(Some((
                            data.to_string().into_bytes(),
                            "application/json",
                        ))));
                    }
                },
            };
            *slot = Some(Box::new(Lane {
                spec,
                port,
                picture: None,
                restart: false,
                failed: None,
            }));
        }
        if let Some(mut surface) = geometry {
            let mut slot = page.surface.lock().unwrap();
            surface.transparent = self.native.as_ref().unwrap().spec.transparent;
            surface.image = slot.as_ref().and_then(|s| s.image);
            *slot = Some(surface);
            respond(answer, Ok(Value::Null));
        } else {
            self.cancel();
            self.answer = Some(answer);
        }
    }

    fn release(&mut self, page: &WebPage) {
        self.cancel();
        self.export = None;
        if let Some(lane) = &mut self.native {
            lane.picture = None;
            lane.failed = None;
            if let Some(s) = &mut *page.surface.lock().unwrap() {
                s.image = None;
            }
        }
    }

    pub(super) fn update(
        &mut self,
        page: &WebPage,
        resources: &bae_app::Resources,
        stage: &bae_model::Stage,
        ctx: &egui::Context,
        visible: bool,
    ) -> bool {
        if !visible {
            self.release(page);
            return false;
        }
        let mut redraw = false;
        if let Some(answer) = self.answer.take()
            && let Some(lane) = &mut self.export
        {
            match lane.update(resources, stage, ctx, true, &mut self.pace) {
                Ok(Update::Bytes(bytes)) => answer.respond(super::super::response(Some((
                    bytes,
                    "application/octet-stream",
                )))),
                Err(e) => {
                    self.export = None;
                    respond(answer, Err(e.into()));
                }
                _ => self.answer = Some(answer),
            }
        }
        if let Some(lane) = &mut self.native {
            match lane.update(resources, stage, ctx, false, &mut self.pace) {
                Ok(Update::Image(id, aspect)) => {
                    if let Some(s) = &mut *page.surface.lock().unwrap()
                        && s.image != Some((id, aspect))
                    {
                        s.image = Some((id, aspect));
                        redraw = true;
                    }
                }
                Err(_) => {
                    lane.failed = Some(stage.revision());
                    lane.picture = None;
                    if let Some(s) = &mut *page.surface.lock().unwrap() {
                        redraw = s.image.take().is_some();
                    }
                }
                _ => {}
            }
        }
        redraw
    }
}

impl Drop for super::Bridge {
    fn drop(&mut self) {
        *self.page.surface.lock().unwrap() = None;
        self.pictures.cancel();
    }
}
