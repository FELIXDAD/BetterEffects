//! Installed pen replacements and guides. The flyout and Preferences share
//! this selection. Only a viewer using the selected pen creates a JS thread.

use super::{Arc, ToolState};
use bae_motion::tool_path::Pen;
use bae_script::{CompiledModule, tool::Mark};

#[derive(Debug)]
pub struct Replacement {
    pub name: String,
    pub command: Arc<Pen>,
    pub code: Arc<CompiledModule>,
}

#[derive(Debug)]
pub struct Guide {
    pub name: String,
    pub draw: Vec<Mark>,
    pub enabled: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Extensions {
    pens: Vec<(String, Arc<Replacement>)>,
    pub guides: Vec<(String, Guide)>,
    pub selected: Option<String>,
    pub active: Option<Arc<Replacement>>,
}

impl ToolState {
    /// Called only on package changes. Remove old modules and unchecked or
    /// revoked contributions before a viewer can receive a new event.
    pub fn install_extensions(
        &mut self,
        owner: &str,
        pens: impl Iterator<Item = Replacement>,
        guides: impl Iterator<Item = Guide>,
        commands: &bae_app::Registry<dyn bae_model::DynCommand>,
    ) {
        let list = &mut self.extensions;
        let was_active = list.active.is_some();
        list.pens.retain(|(id, p)| {
            if id == owner {
                commands.unregister(p.command.id());
                false
            } else {
                true
            }
        });
        list.guides.retain(|(id, _)| id != owner);
        for pen in pens {
            if commands
                .register_arc(
                    bae_app::Owner::plugin(owner),
                    pen.command.id(),
                    pen.command.clone(),
                )
                .is_ok()
            {
                list.pens.push((owner.into(), Arc::new(pen)));
            }
        }
        list.guides.extend(guides.map(|g| (owner.into(), g)));
        self.resolve_pen();
        if was_active && self.extensions.active.is_none() {
            self.extensions.selected = None;
        }
    }

    fn resolve_pen(&mut self) {
        let e = &mut self.extensions;
        e.active = e
            .pens
            .iter()
            .find(|(_, p)| Some(p.command.id()) == e.selected.as_deref())
            .map(|(_, p)| p.clone());
    }

    pub fn pen_choices(&self) -> Vec<(String, String)> {
        self.extensions
            .pens
            .iter()
            .map(|(_, p)| (p.command.id().into(), p.name.clone()))
            .collect()
    }

    pub fn selected_pen(&self) -> Option<&str> {
        self.extensions.active.as_ref().map(|p| p.command.id())
    }

    pub fn choose_pen(&mut self, id: Option<&str>) {
        self.extensions.selected = id.map(str::to_owned);
        self.resolve_pen();
        if self.extensions.active.is_none() {
            self.extensions.selected = None;
        }
    }

    pub(crate) fn restore_pen(&mut self, id: Option<String>) {
        self.extensions.selected = id;
        self.resolve_pen();
    }
}
