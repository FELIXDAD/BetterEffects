//! JSON in bytes.

use serde::de::{DeserializeOwned, Error as _};
use serde_json::Value;

/// `serde_json::from_slice`, by way of the text. Reading a type from bytes and reading it
/// from text are two programs in the executable, and most types are read from both: this
/// way there is one.
pub fn read_json<T: DeserializeOwned>(bytes: &[u8]) -> serde_json::Result<T> {
    serde_json::from_str(text(bytes)?)
}

fn text(bytes: &[u8]) -> serde_json::Result<&str> {
    std::str::from_utf8(bytes).map_err(serde_json::Error::custom)
}

/// Read an untyped document, sharing one concrete parser across crates.
pub fn read_json_value(bytes: &[u8]) -> serde_json::Result<Value> {
    parse_json_value(text(bytes)?)
}

/// As in [`read_json_value`], for callers with validated UTF-8.
#[inline(never)]
pub fn parse_json_value(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text)
}

/// Indented JSON for CLI output, without a trailing newline.
#[inline(never)]
pub fn pretty_json_value(value: &Value) -> serde_json::Result<String> {
    serde_json::to_string_pretty(value)
}

// A keyframe can contain a whole text document. Keep these parsers with
// the storage code so sync clients do not instantiate the same readers.
impl crate::Value {
    /// Decode an attribute value from its stored JSON.
    #[inline(never)]
    pub fn from_stored_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

impl crate::Keyframe {
    /// Decode a keyframe from its stored JSON.
    #[inline(never)]
    pub fn from_stored_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Keyframe, Value};

    #[test]
    fn stored_json_matches_sync_readers() {
        let v = Value::TextDocument(Box::new(crate::TextDocument::new("a中", "Test", 24.0)));
        let value = serde_json::to_string(&v).unwrap();
        let k = Keyframe::linear(v.clone());
        let key = serde_json::to_string(&k).unwrap();
        assert_eq!(Value::from_stored_json(&value), Some(v));
        assert_eq!(Keyframe::from_stored_json(&key), Some(k));
        for text in [
            value.as_str(),
            key.as_str(),
            "",
            "null",
            "[]",
            "{",
            r#"{"type":"bad"}"#,
            r#"{"value":4,"type":"int"}"#,
            r#"{"type":"int","value":4}!"#,
        ] {
            assert_eq!(
                Value::from_stored_json(text),
                serde_json::from_str::<Value>(text).ok()
            );
            assert_eq!(
                Keyframe::from_stored_json(text),
                serde_json::from_str::<Keyframe>(text).ok()
            );
        }
    }
}
