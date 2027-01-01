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
        "palette" => bae_ui::data::palette(bytes),
        "text-style" => {
            let value: serde_json::Value = json(bytes)?;
            if value.as_object().is_none_or(|o| {
                o.is_empty()
                    || o.iter().any(|(key, v)| {
                        v.is_null()
                            || !matches!(
                                key.as_str(),
                                "font"
                                    | "font_size"
                                    | "tracking"
                                    | "fill_color"
                                    | "faux_bold"
                                    | "faux_italic"
                            )
                    })
            }) {
                return Err("invalid text style field".into());
            }
            let style: bae_motion::TextStyleChange = json(bytes)?;
            if style.font_size.is_some_and(|s| !(0.1..=1296.).contains(&s))
                || style.tracking.is_some_and(|t| t.abs() > 10000.)
                || style
                    .font
                    .as_ref()
                    .is_some_and(|f| f.trim().is_empty() || f.len() > 256)
                || style
                    .fill_color
                    .is_some_and(|c| c.iter().any(|n| !(0.0..=1.0).contains(n)))
            {
                return Err("invalid text style value".into());
            }
            Ok(Arc::new(value))
        }
        "easing" => {
            let sides: [bae_model::Ease; 2] = json(bytes)?;
            if sides
                .iter()
                .any(|s| !(0.1..=100.0).contains(&s.influence) || s.speed.abs() > 1e9)
            {
                return Err("invalid ease speed or influence".into());
            }
            Ok(Arc::new(sides))
        }
        "expression" => {
            let source = std::str::from_utf8(bytes)
                .map_err(|e| e.to_string())?
                .trim();
            if source.is_empty() || source.contains('\0') {
                return Err("empty or invalid expression".into());
            }
            let module = format!("export function expression() {{\n{source}\n}}");
            bae_script::prepare_module(&module, 64 << 20, std::iter::once("expression"))?;
            Ok(Arc::new(source.to_owned()))
        }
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
