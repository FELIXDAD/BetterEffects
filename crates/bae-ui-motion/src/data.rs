//! Readers for file contributions. The CLI inspector, installer and UI share the parsed values.
use bae_ui::data::{Entry, Payload, json};
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;

pub fn read(kind: &str, path: &Path, bytes: &[u8]) -> Result<Payload, String> {
    match kind {
        "workspace" => bae_ui::data::workspace(bytes),
        "keymap" => bae_ui::data::keymap(bytes),
        "composition-preset" => {
            let value = bae_ui::data::json_value(bytes)?;
            if !["width", "height", "fps", "pixel_aspect"]
                .iter()
                .all(|&key| value[key].is_number())
            {
                return Err("expected width, height, fps and pixel_aspect".into());
            }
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
            let value = bae_ui::data::json_value(bytes)?;
            // All TextStyleChange fields are value types. Keep unrecognised keys out of a
            // published preset even though the general editing command accepts extra fields.
            const FIELDS: &str = "font font_size leading auto_leading tracking auto_kern kerning \
                first_kerning baseline_shift vertical_scale horizontal_scale tsume fill_color \
                stroke_color stroke stroke_width stroke_over_fill faux_bold faux_italic all_caps \
                small_caps baseline_direction baseline_option ligatures hindi_digits no_break \
                line_join fill swap_fill_and_stroke fill_and_stroke reset_character reset_paragraph \
                hanging_punctuation top_leading every_line right_to_left left_indent right_indent \
                first_line_indent space_before space_after justification box_inset box_align \
                first_baseline first_baseline_min";
            if value.as_object().is_none_or(|o| {
                o.is_empty()
                    || o.iter().any(|(key, v)| {
                        v.is_null() || !FIELDS.split_ascii_whitespace().any(|k| k == key)
                    })
            }) {
                return Err("invalid text style field".into());
            }
            let style: bae_motion::TextStyleChange = json(bytes)?;
            if style.font_size.is_some_and(|s| !(0.1..=1296.).contains(&s))
                || style.justification.as_deref().is_some_and(|j| {
                    !matches!(
                        j,
                        "left"
                            | "center"
                            | "right"
                            | "justify_last_left"
                            | "justify_last_center"
                            | "justify_last_right"
                            | "justify_all"
                    )
                })
                || style.tracking.is_some_and(|t| t.abs() > 10000.)
                || style.tsume.is_some_and(|t| !(0.0..=100.0).contains(&t))
                || [
                    style.leading,
                    style.stroke_width,
                    style.box_inset,
                    style.first_baseline_min,
                ]
                .into_iter()
                .flatten()
                .any(|v| v < 0.)
                || [style.vertical_scale, style.horizontal_scale]
                    .into_iter()
                    .flatten()
                    .any(|v| !(1.0..=10000.).contains(&v))
                || style
                    .font
                    .as_ref()
                    .is_some_and(|f| f.trim().is_empty() || f.len() > 256)
                || [style.fill_color, style.stroke_color]
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|v| !(0.0..=1.0).contains(&v))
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
        _ => {
            crate::footage_data::check(kind, path, bytes)?;
            Ok(Arc::new(()))
        }
    }
}

pub fn publish(
    entries: Vec<Entry>,
    spaces: &bae_app::Registry<bae_ui::WorkspacePreset>,
    maps: &bae_app::Registry<bae_ui::Keymap>,
    prefs: &bae_prefs::PrefsStore,
) {
    if entries.is_empty() && !bae_ui::data::has_entries() {
        return;
    }
    crate::effects::dictionary::use_data(&entries);
    bae_ui::data::install(entries.into(), spaces, maps);
    // A live language preview also refreshes the market's localized names.
    // Keep the draft until OK or Cancel, even on a plug-in refresh.
    bae_ui::data::set_language(prefs.display().str(bae_prefs::keys::LANGUAGE));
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
    let stream = outer.by_name(&name).map_err(|e| e.to_string())?;
    let size = stream.size();
    if size > 30_000_000 || stream.is_symlink() {
        return Err("graphics archive is too large".into());
    }
    if std::io::copy(&mut stream.take(size + 1), &mut inner).map_err(|e| e.to_string())? != size {
        return Err("invalid graphics archive size".into());
    }
    let mut project = bae_model::project::open_zip(inner).map_err(|e| e.to_string())?;
    let mut remaining = 30_000_000u64;
    let mut found = false;
    let mut names = std::collections::HashSet::new();
    if project.len() > 4096 {
        return Err("too many graphics files".into());
    }
    for i in 0..project.len() {
        let f = project.by_index(i).map_err(|e| e.to_string())?;
        let name = f.enclosed_name().ok_or("invalid graphics path")?;
        let size = f.size();
        remaining = remaining
            .checked_sub(size)
            .ok_or("graphics project is too large")?;
        if f.is_symlink() || !names.insert(name.clone()) {
            return Err("invalid or duplicate graphics entry".into());
        }
        let mut f = f.take(size + 1);
        let copied = if name.components().count() == 1
            && name
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("aep"))
        {
            let mut data = Vec::new();
            let len = std::io::copy(&mut f, &mut data).map_err(|e| e.to_string())?;
            bae_interop_ae::read_project_bytes(&name, &data).map_err(|e| e.to_string())?;
            found = true;
            len
        } else {
            std::io::copy(&mut f, &mut std::io::sink()).map_err(|e| e.to_string())?
        };
        if copied != size {
            return Err("invalid graphics file size".into());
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
        Ok(path) => crate::dialogs::ae_import::import_path(cx, &path),
        Err(error) => crate::dialogs::alert(cx, &entry.name, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_style_fields_apply_and_reject_invalid_values() {
        let file = Path::new("style.json");
        let fields = serde_json::json!({
            "stroke_color": [0.2,0.3,1,1], "stroke": true, "stroke_width": 2,
            "leading": 48, "baseline_shift": -4, "all_caps": true,
            "baseline_option": "superscript", "horizontal_scale": 80,
            "vertical_scale": 110, "space_before": 6, "first_line_indent": 3
        });
        let payload = read("text-style", file, fields.to_string().as_bytes()).unwrap();
        let style: bae_motion::TextStyleChange =
            serde_json::from_value(payload.downcast_ref::<serde_json::Value>().unwrap().clone())
                .unwrap();
        let mut doc = bae_model::TextDocument::new("Studio", "ArialMT", 24.);
        style.apply(&mut doc, 0..usize::MAX);
        assert!(doc.style.all_caps);
        assert_eq!(doc.style.stroke_width, 2.);
        assert_eq!(
            doc.style.baseline_option,
            bae_model::BaselineOption::Superscript
        );
        assert_eq!(doc.style.horizontal_scale, 80.);
        for bad in [
            r#"{"stroke_color":[2,0,0,1]}"#,
            r#"{"leading":-1}"#,
            r#"{"vertical_scale":0}"#,
            r#"{"stroke_width":-2}"#,
            r#"{"baseline_option":"up"}"#,
            r#"{"resource":"file"}"#,
        ] {
            assert!(read("text-style", file, bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn market_data_readers_validate_the_same_payload_the_menus_use() {
        let settings = Path::new("settings.json");
        for (kind, good, bad) in [
            (
                "composition-preset",
                r#"{"width":720,"height":480,"fps":25,"pixel_aspect":1}"#,
                r#"{"width":0}"#,
            ),
            (
                "output-preset",
                r#"{"format":"png","alpha":true,"mbps":8}"#,
                r#"{"format":"no-such-format","alpha":false,"mbps":1}"#,
            ),
            (
                "language",
                r#"{"Page {n}":"Pagina {n}"}"#,
                r#"{"Page {n}":"Pagina {m}"}"#,
            ),
            (
                "brush",
                r#"{"diameter":10,"hardness":80,"roundness":100,"spacing":20,"angle":0,"minimum_size":0,"dynamics":[0,0,0,0,0]}"#,
                "{}",
            ),
            (
                "plugin-names",
                r#"{"kind":"bae-personal-effect-labels","schemaVersion":1,"locale":"zh-CN","entries":[{"matchName":"Example","id":9,"kind":2,"source":"Size","value":"大小","note":"尺寸"}]}"#,
                r#"{"plugin":"Wrong"}"#,
            ),
            (
                "palette",
                r#"{"stops":[[0,0,0,0],[1,1,1,1]]}"#,
                r#"{"stops":[[1,1,1,1],[0,0,0,0]]}"#,
            ),
            (
                "easing",
                r#"[{"speed":0,"influence":33},{"speed":25,"influence":20}]"#,
                r#"[{"speed":0,"influence":0},{"speed":1,"influence":20}]"#,
            ),
            ("expression", "valueAtTime(time - 1)", "valueAtTime("),
            ("text-style", r#"{"font_size":70}"#, r#"{"font_size":-4}"#),
        ] {
            read(kind, settings, good.as_bytes()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert!(read(kind, settings, bad.as_bytes()).is_err(), "{kind}");
        }
        let lut = Path::new("sample.cube");
        read("lut", lut, b"LUT_1D_SIZE 3\n0 0 0\n0.5 0.6 0.5\n1 1 1\n").unwrap();
        assert!(read("lut", lut, b"invalid").is_err());
        assert!(read("essential-graphics", settings, b"bad").is_err());
    }
}
