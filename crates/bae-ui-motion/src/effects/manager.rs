//! The same installed effects and preferences as the other workspaces.
//! Motion supplies its effect dictionary for display, filtering and sorting.
pub use bae_ui_panels::effects::manager::{EffectManager, Installed, configure};

pub(crate) fn open(cx: &bae_ui::PanelContext<'_>) {
    if let Some(manager) = EffectManager::new(cx.resources, super::effect_name) {
        let dialogs = crate::dialogs::shared(cx.resources);
        dialogs.lock().open = Some(crate::dialogs::Dialog::EffectManager(Box::new(manager)));
    }
}
