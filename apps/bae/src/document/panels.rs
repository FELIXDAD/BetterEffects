//! The document side of web panel requests. Only model commands enter the
//! transaction; never dispatch a shell invocation supplied by a panel.

use super::Document;
use bae_model::{CommandError, DynCommand, Stage, Transaction};
use bae_script::panel::{Batch, Host};
use serde_json::Value;
use std::sync::Arc;

impl Host for Document {
    fn command(&self, id: &str) -> Option<Arc<dyn DynCommand>> {
        Document::command(self, id)
    }

    fn stage(&self) -> &Stage {
        Document::stage(self)
    }

    fn prim(&self, params: Value) -> Result<Value, String> {
        let p: bae_agent::describe::PrimGetParams =
            serde_json::from_value(params).map_err(|e| e.to_string())?;
        if p.checkpoint.is_some() {
            return Err("only the open project is available".into());
        }
        bae_agent::describe::prim_json(self.stage(), &p).map_err(|e| e.to_string())
    }

    fn apply(&mut self, label: &str, batch: Batch) -> Result<Value, String> {
        self.panel_edit(label, |tx| batch.run(tx))
    }
}

/// One owner across all panel views. A fresh stage or a user edit invalidates
/// the revision, so a late cancel can never end someone else's preview.
pub(crate) struct Drag {
    pub(crate) owner: u64,
    revision: u64,
    last: Option<Batch>,
}

impl Drag {
    pub(crate) fn current(&self, doc: &Document) -> bool {
        doc.stage().has_preview() && self.revision == doc.stage().revision()
    }
}

impl Document {
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn panel_effect(
        &mut self,
        label: &str,
        plugin: &str,
        spec: Value,
    ) -> Result<Value, bae_plugin::Diagnostic> {
        let invalid = |e: String| bae_plugin::Diagnostic::error("effect.wgsl", e);
        let effects = self
            .project_effects
            .as_ref()
            .ok_or_else(|| invalid("effects unavailable".into()))?;
        let definition = effects.prepare(self.stage(), plugin, spec)?;
        let name = definition.def.match_name.clone();
        self.panel_edit(label, |tx| {
            bae_motion::extension_data::define_effect(
                tx,
                definition.previous.as_deref(),
                &definition.def,
                definition.encoded,
            )
        })
        .map_err(invalid)?;
        Ok(Value::String(name))
    }

    pub(crate) fn panel_edit<T>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<T, CommandError>,
    ) -> Result<T, String> {
        if self.viewing.is_some() || self.read_only() {
            return Err("read-only project".into());
        }
        if self.project.stage.has_preview() {
            return Err("busy".into());
        }
        if let Some(log) = &self.history {
            log.label_next(super::shown_label(label));
        }
        let (output, event) = self
            .project
            .stage
            .transact_guarded(&self.author, label, &|_| true, f)
            .map_err(|e| e.to_string())?;
        self.edit_notes = event.notes;
        Ok(output)
    }

    pub(crate) fn cancel_panel_drag(&mut self, slot: &mut Option<Drag>) {
        if slot.take().is_some_and(|drag| drag.current(self)) {
            self.project.stage.end_preview();
        }
    }

    pub(crate) fn panel_drag(
        &mut self,
        slot: &mut Option<Drag>,
        owner: u64,
        label: &str,
        phase: &str,
        batch: Option<Batch>,
    ) -> Result<Value, String> {
        if slot.as_ref().is_some_and(|d| !d.current(self)) {
            *slot = None;
        }
        if slot.as_ref().is_some_and(|d| d.owner != owner)
            || (phase == "begin" && self.stage().has_preview())
        {
            return Err("busy".into());
        }
        if phase == "cancel" {
            self.cancel_panel_drag(slot);
            return Ok(Value::Null);
        }
        if self.viewing.is_some() || self.read_only() {
            self.cancel_panel_drag(slot);
            return Err("read-only project".into());
        }
        if phase != "begin" && slot.is_none() {
            return Err("cancelled".into());
        }
        if phase == "end" {
            let last = slot.take().and_then(|d| d.last);
            self.project.stage.end_preview();
            return match batch.or(last) {
                Some(steps) => self.apply(label, steps),
                None => Ok(Value::Array(Vec::new())),
            };
        }
        if phase != "begin" && (phase != "update" || batch.is_none()) {
            return Err("invalid drag phase or steps".into());
        }
        self.cancel_panel_drag(slot);
        let stage = &mut self.project.stage;
        // Every update is absolute against the same base. Retain the checked
        // commands, not the preview document, for the one undoable commit.
        match stage.preview(&self.author, &|_| true, |tx| match batch.clone() {
            Some(steps) => steps.run(tx),
            None => Ok(Value::Array(Vec::new())),
        }) {
            Ok((output, _)) => {
                *slot = Some(Drag {
                    owner,
                    revision: stage.revision(),
                    last: batch,
                });
                Ok(output)
            }
            Err(error) => {
                stage.end_preview();
                Err(error.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_script::ProjectAccess;
    use serde_json::json;

    #[test]
    fn panel_drag_has_one_owner_one_undo_and_no_late_cancel() {
        let mut doc = Document::new(None);
        doc.add_module_commands(&crate::app_builder().build());
        let batch = |doc: &Document, name: &str| {
            Some(
                bae_script::panel::drag_batch(
                    doc,
                    ProjectAccess::Write,
                    json!([{"id":"comp.create","params":{"name":name}}]),
                )
                .unwrap(),
            )
        };
        let mut held = None;
        doc.panel_drag(&mut held, 1, "Move", "begin", batch(&doc, "A"))
            .unwrap();
        assert_eq!(
            doc.panel_drag(&mut held, 2, "Other", "begin", None)
                .unwrap_err(),
            "busy"
        );
        doc.panel_drag(&mut held, 1, "Move", "update", batch(&doc, "B"))
            .unwrap();
        assert_eq!(bae_motion::query::comps(doc.stage()).len(), 1);
        doc.panel_drag(&mut held, 1, "Move", "end", None).unwrap();
        doc.project.stage.undo(&doc.author).unwrap();
        assert!(bae_motion::query::comps(doc.stage()).is_empty());
        doc.panel_drag(&mut held, 1, "Move", "begin", batch(&doc, "C"))
            .unwrap();
        doc.cancel_panel_drag(&mut held);
        assert!(bae_motion::query::comps(doc.stage()).is_empty());
        doc.project
            .stage
            .preview(&doc.author, &|_| true, |_| Ok::<_, CommandError>(()))
            .unwrap();
        assert_eq!(
            doc.panel_drag(&mut held, 1, "Move", "begin", None)
                .unwrap_err(),
            "busy"
        );
        doc.cancel_panel_drag(&mut held);
        assert!(doc.stage().has_preview());
    }

    #[test]
    fn a_panel_sees_the_current_stage_and_undo_step() {
        let app = crate::app_builder().build();
        let mut doc = Document::new(None);
        doc.add_module_commands(&app);
        for (id, _) in doc.command_titles() {
            if doc.command(&id).unwrap().info().owner.is_none() {
                assert!(bae_script::panel::classify(&id).is_some(), "{id}");
            }
        }
        let call = |doc: &mut Document, request| {
            bae_script::panel::dispatch(
                doc,
                ProjectAccess::Write,
                false,
                "Stagger",
                request,
                || Value::Null,
            )
            .unwrap()
        };
        let step = json!({"id":"comp.create","params":{}});
        call(&mut doc, json!({"op":"run","steps":[step,step]}));
        let list = call(&mut doc, json!({"op":"query","name":"comp.list"}));
        assert_eq!(list.as_array().unwrap().len(), 2);
        let prim = call(
            &mut doc,
            json!({"op":"query","name":"prim.get","params":{"path":list[0]}}),
        );
        assert!(prim["attributes"].is_object());
        assert_eq!(doc.stage().undo_label(&doc.author), Some("Stagger"));
        doc.project.stage.undo(&doc.author).unwrap();
        assert!(bae_motion::query::comps(doc.stage()).is_empty());
    }
}
