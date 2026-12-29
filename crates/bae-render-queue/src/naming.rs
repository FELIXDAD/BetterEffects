//! The persistent part of a file naming template.

use std::path::{Path, PathBuf};

/// Where a module's naming pattern starts and the pattern itself.
#[derive(Debug, Default, Clone)]
pub struct Naming {
    pub base: Option<PathBuf>,
    pub pattern: Option<String>,
}

impl Naming {
    /// The default naming inside a composition's own folder under `base`.
    pub fn in_comp_folder(base: &Path) -> Self {
        Self {
            base: Some(base.to_owned()),
            pattern: Some("[compName]/[compName].[extension]".into()),
        }
    }
}
