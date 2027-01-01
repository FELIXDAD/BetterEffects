//! Readers for file contributions. The CLI inspector, installer and UI share the parsed values.
use bae_ui::data::{Entry, Payload, json};
use std::path::Path;
use std::sync::Arc;

pub fn read(kind: &str, path: &Path, bytes: &[u8]) -> Result<Payload, String> {
    match kind {
        "workspace" => bae_ui::data::workspace(bytes),
        "keymap" => bae_ui::data::keymap(bytes),
        "composition-preset" => {
            let p: crate::dialogs::comp_settings::UserPreset = json(bytes)?;
            if !(1..=30000).contains(&p.width)
                || !(1..=30000).contains(&p.height)
                || !(1.0..=999.0).contains(&p.fps)
                || !(0.01..=100.0).contains(&p.pixel_aspect)
            {
                return Err("invalid composition size, pixel aspect or frame rate".into());
            }
            Ok(Arc::new(p))
        }
        "output-preset" => crate::render_queue::templates::Output::read(bytes),
        "brush" => crate::paint_panels::brushes::Tip::read(bytes),
        "lut" => {
            bae_color::lutfile::parse(
                path.to_str().unwrap_or_default(),
                std::str::from_utf8(bytes).map_err(|e| e.to_string())?,
                bae_color::Interpolation::Linear,
            )
            .map_err(|e| e.to_string())?;
            Ok(Arc::new(()))
        }
        "essential-graphics" => {
            check_graphics(path)?;
            Ok(Arc::new(()))
        }
        "language" => bae_ui::data::language(bytes),
        "plugin-names" => crate::effects::dictionary::read_data(bytes),
        _ => Err(format!("unsupported data kind {kind}")),
    }
}

pub fn publish(
    entries: Vec<Entry>,
    spaces: &bae_app::Registry<bae_ui::WorkspacePreset>,
    maps: &bae_app::Registry<bae_ui::Keymap>,
    language: &str,
) {
    if entries.is_empty() && !bae_ui::data::has_entries() {
        return;
    }
    crate::effects::dictionary::use_data(&entries);
    bae_ui::data::install(entries.into(), spaces, maps);
    bae_ui::data::set_language(language);
}

fn check_graphics(path: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut outer = bae_model::project::open_zip(file).map_err(|e| e.to_string())?;
    let Some(name) = outer
        .file_names()
        .flatten()
        .find(|n| n.ends_with(".aegraphic"))
        .map(|n| n.into_owned())
    else {
        return Err("expected an embedded graphics project".into());
    };
    let mut inner = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut stream = outer.by_name(&name).map_err(|e| e.to_string())?;
    if stream.size() > 30_000_000 {
        return Err("graphics archive is too large".into());
    }
    std::io::copy(&mut stream, &mut inner).map_err(|e| e.to_string())?;
    let mut project = bae_model::project::open_zip(inner).map_err(|e| e.to_string())?;
    let mut remaining = 30_000_000u64;
    let mut found = false;
    if project.len() > 4096 {
        return Err("too many graphics files".into());
    }
    for i in 0..project.len() {
        let mut f = project.by_index(i).map_err(|e| e.to_string())?;
        let name = f.enclosed_name().ok_or("invalid graphics path")?;
        remaining = remaining
            .checked_sub(f.size())
            .ok_or("graphics project is too large")?;
        if f.is_symlink() {
            return Err("invalid graphics link".into());
        }
        if name.components().count() == 1
            && name
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("aep"))
        {
            let mut data = Vec::new();
            std::io::copy(&mut f, &mut data).map_err(|e| e.to_string())?;
            bae_interop_ae::read_project_bytes(&name, &data).map_err(|e| e.to_string())?;
            found = true;
        }
    }
    found
        .then_some(())
        .ok_or_else(|| "missing graphics project".into())
}

/// Work in a private copy: the project and its links survive removal of the package.
pub fn open_graphics(cx: &mut bae_ui::PanelContext<'_>, entry: &Entry) {
    let Some(dirs) = cx.resources.get::<bae_platform::AppDirs>() else {
        return;
    };
    let copy = || -> Result<_, String> {
        let dir = tempfile::Builder::new()
            .prefix("Graphics-")
            .tempdir_in(&dirs.data)
            .map_err(|e| e.to_string())?;
        let local = dir.path().join("Template.mogrt");
        std::fs::copy(&entry.path, &local).map_err(|e| e.to_string())?;
        check_graphics(&local)?;
        let project = bae_interop_ae::mogrt::unpack(&local).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(local);
        let _ = dir.keep();
        Ok(project)
    };
    match copy() {
        Ok(path) => cx.invoke_with(
            bae_ui::action::ids::OPEN_PROJECT,
            serde_json::json!({"path":path}),
        ),
        Err(error) => crate::dialogs::alert(cx, &entry.name, error),
    }
}
