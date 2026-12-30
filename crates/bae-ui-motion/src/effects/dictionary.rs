//! Optional local parameter captions. Only the JSON file is read, once per session.
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Default)]
struct Titles {
    exact: HashMap<String, String>,
    folded: HashMap<String, Option<String>>,
}

impl Titles {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let data: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        if !data.get("enabled")?.as_bool()? {
            return None;
        }
        let mut out = Self::default();
        for (key, value) in data.get("titles")?.as_object()? {
            let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if key.trim().is_empty() {
                continue;
            }
            out.exact.insert(key.clone(), text.to_owned());
            out.folded
                .entry(key.to_ascii_lowercase())
                .and_modify(|v| {
                    if v.as_deref() != Some(text) {
                        *v = None;
                    }
                })
                .or_insert_with(|| Some(text.to_owned()));
        }
        Some(out)
    }

    fn title(&self, name: &str) -> Option<&str> {
        self.exact
            .get(name)
            .map(String::as_str)
            .or_else(|| self.folded.get(&name.to_ascii_lowercase())?.as_deref())
    }

    fn caption(&self, name: &str) -> Option<String> {
        if let Some(text) = self.title(name) {
            return Some(text.to_owned());
        }
        // Some controls repeat with a numbered group prefix, e.g. "1. Enable".
        let (number, title) = name.split_once(". ")?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(format!("{number}. {}", self.title(title)?))
    }
}

pub(super) fn lookup(name: &str) -> Option<String> {
    static TITLES: OnceLock<Option<Titles>> = OnceLock::new();
    TITLES
        .get_or_init(|| {
            let path = std::env::var_os("BAE_AEX_PARAMETER_DICTIONARY")?;
            Titles::parse(&std::fs::read(path).ok()?)
        })
        .as_ref()?
        .caption(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_keep_numbers_and_prefer_explicit_entries() {
        let data =
            "\u{feff}{\"enabled\":true,\"titles\":{\"color\":\"颜色\",\"2. Color\":\"第二色\"}}";
        let titles = Titles::parse(data.as_bytes()).unwrap();
        assert_eq!(titles.caption("Color").as_deref(), Some("颜色"));
        assert_eq!(titles.caption("1. Color").as_deref(), Some("1. 颜色"));
        assert_eq!(titles.caption("2. Color").as_deref(), Some("第二色"));
        assert_eq!(titles.caption("A. Color"), None);
        assert_eq!(titles.caption("Unknown"), None);
    }

    #[test]
    fn disabled_invalid_and_ambiguous_titles_fall_back() {
        assert!(Titles::parse(br#"{"enabled":false,"titles":{"x":"z"}}"#).is_none());
        assert!(Titles::parse(b"bad").is_none());
        let data = br#"{"enabled":true,"titles":{"xY":"a","Xy":"b","z":""}}"#;
        let titles = Titles::parse(data).unwrap();
        assert_eq!(titles.caption("XY"), None);
        assert_eq!(titles.caption("xY").as_deref(), Some("a"));
        assert_eq!(titles.caption("z"), None);
    }
}
