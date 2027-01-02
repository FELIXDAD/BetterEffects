//! Settings have the same scalar representation in the manifest, local file,
//! and JS. Keep one validator for package defaults and saved values.
use super::{Diagnostic, MANIFEST_FILE, ManifestError, PluginManifest, line_col};
use serde_json::Value;
use toml::de::{DeTable, DeValue};

/// Validate a single value against an already checked control.
pub fn valid_setting_value(item: &Value, value: &Value) -> bool {
    match item["type"].as_str() {
        Some("toggle") => value.is_boolean(),
        Some("text") => value.as_str().is_some_and(|s| s.chars().count() <= 256),
        Some("color") => value.as_str().is_some_and(|s| {
            s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
        }),
        Some("choice") => item["options"]
            .as_array()
            .is_some_and(|options| options.iter().any(|o| o["value"] == *value)),
        Some("slider") => {
            let (Some(x), Some(min), Some(max), Some(step)) = (
                value.as_f64(),
                item["min"].as_f64(),
                item["max"].as_f64(),
                item["step"].as_f64(),
            ) else {
                return false;
            };
            let n = (x - min) / step;
            (min..=max).contains(&x) && (n - n.round()).abs() <= 1e-8
        }
        _ => false,
    }
}

fn label(v: &Value) -> bool {
    v.get("en").is_some()
        && v.get("zh").is_some()
        && v.as_object().is_some_and(|m| {
            m.iter().all(|(k, s)| {
                crate::is_tag(k)
                    && s.as_str()
                        .is_some_and(|s| !s.trim().is_empty() && !s.contains(['\n', '\r']))
            })
        })
}

fn invalid<'a>(item: &'a Value, prior: &[Value]) -> Option<&'a str> {
    let kind = item["type"].as_str().unwrap_or_default();
    if !matches!(kind, "slider" | "toggle" | "text" | "color" | "choice") {
        return Some("type");
    }
    let key = item["key"].as_str().unwrap_or_default();
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || prior.iter().any(|p| p["key"] == key)
    {
        return Some("key");
    }
    if !label(&item["name"]) {
        return Some("name");
    }
    for (field, v) in item.as_object()? {
        let ok = match &**field {
            "key" | "type" | "name" | "default" => true,
            "help" => label(v),
            "min" | "max" | "step" => kind == "slider" && v.is_number(),
            "unit" => kind == "slider" && v.is_string(),
            "options" => kind == "choice",
            _ => false,
        };
        if !ok {
            return Some(field);
        }
    }
    if kind == "slider" {
        let Some(min) = item["min"].as_f64() else {
            return Some("min");
        };
        let Some(max) = item["max"]
            .as_f64()
            .filter(|x| *x > min && (*x - min).is_finite())
        else {
            return Some("max");
        };
        if !item["step"]
            .as_f64()
            .is_some_and(|s| s > 0. && s <= max - min && ((max - min) / s).is_finite())
        {
            return Some("step");
        }
    }
    if kind == "choice" {
        let Some(options) = item["options"].as_array().filter(|v| !v.is_empty()) else {
            return Some("options");
        };
        for (i, o) in options.iter().enumerate() {
            if !o["value"].is_string()
                || !label(&o["name"])
                || o.as_object()?.len() != 2
                || options[..i].iter().any(|p| p["value"] == o["value"])
            {
                return Some("options");
            }
        }
    }
    (!valid_setting_value(item, &item["default"])).then_some("default")
}

// Only reparse for source spans on failure. Two tables often have the same
// field, so the normal manifest diagnostic's unique-key search cannot suffice.
fn offset(text: &str, index: usize, field: &str) -> Option<usize> {
    let tree = DeTable::parse(text).ok()?;
    let plugin = matches!(field, "host" | "api");
    let section = if plugin { "plugin" } else { "setting" };
    let (_, root) = tree
        .get_ref()
        .iter()
        .find(|(k, _)| k.get_ref() == section)?;
    let entry = match root.get_ref() {
        DeValue::Array(items) => items.iter().nth(index)?,
        _ => root,
    };
    if let DeValue::Table(t) = entry.get_ref()
        && let Some((key, _)) = t.iter().find(|(k, _)| k.get_ref() == field)
    {
        return Some(key.span().start);
    }
    Some(entry.span().start)
}

pub(super) fn check(m: &PluginManifest, text: &str) -> Result<(), ManifestError> {
    let error = |i, key: &str, message: &str| {
        let (line, column) = line_col(text, offset(text, i, key).unwrap_or_default());
        ManifestError(Diagnostic::error(MANIFEST_FILE, message).at(line, column))
    };
    if m.plugin.api.major == 1 && m.plugin.api.minor >= 3 {
        if m.plugin
            .host
            .as_ref()
            .is_none_or(|req| (0..19).any(|p| req.matches(&semver::Version::new(0, 2, p))))
        {
            return Err(error(0, "host", "API 1.3 requires host >=0.2.19"));
        }
    } else if !m.settings.is_empty() {
        return Err(error(0, "api", "settings require API 1.3"));
    }
    if m.settings.len() > 40 {
        return Err(error(40, "", "at most 40 settings per plug-in"));
    }
    for (i, item) in m.settings.iter().enumerate() {
        if let Some(key) = invalid(item, &m.settings[..i]) {
            return Err(error(
                i,
                key,
                &format!("invalid or duplicate setting field `{key}`"),
            ));
        }
    }
    Ok(())
}
