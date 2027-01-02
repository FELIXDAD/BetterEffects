//! Render Queue > Output To. Keep the directory, optional subfolder and
//! file name separate while the native panel is open.
use super::{Path, QueueOutput, filenames, format_label, sanitize, tr};
use bae_ui::files::SaveRequest;

impl QueueOutput {
    pub(super) fn output_request(&self, comp: &str) -> (SaveRequest, String, bool) {
        let path = Path::new(&self.output);
        // Reopening a template or a previous choice must not nest it again.
        let existing = path.parent().and_then(|dir| {
            let base = self.naming.base.as_deref()?;
            (dir.parent()? == base).then_some((base, dir.file_name()?.to_str()?))
        });
        let (directory, name) = match existing {
            Some((base, name)) => (Some(base), name.to_owned()),
            None => (path.parent(), sanitize(comp)),
        };
        let save = SaveRequest {
            title: tr("Output Movie To").to_owned(),
            filters: vec![(
                tr(format_label(self.format)).to_owned(),
                vec![self.format.extension().to_owned()],
            )],
            directory: directory
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(Path::to_owned),
            file_name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        (save, name, existing.is_some())
    }

    pub(super) fn pick_output(&mut self, path: &Path, folder: Option<&str>) -> bool {
        if let Some(name) = folder {
            let (Some(base), Some(file)) = (path.parent(), path.file_name()) else {
                return false;
            };
            // A folder name is not a relative path, drive or sequence pattern.
            if name.is_empty() || sanitize(name) != name {
                return false;
            }
            self.output = base.join(name).join(file).to_string_lossy().into_owned();
            // The save panel checked the file in the parent directory only.
            // Let the queue ask about the actual target before rendering.
            self.replace_agreed = None;
            self.naming = filenames::Naming {
                base: Some(base.to_owned()),
                pattern: None,
            };
        } else {
            self.set_picked(path);
            self.naming = Default::default();
        }
        true
    }
}
