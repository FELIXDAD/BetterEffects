//! CI-only comparison of simple, non-flattened command parameter structs.
use serde::Deserializer;
use serde::de::{DeserializeOwned, Error as _, Visitor};
use serde_json::{Error, Value};
use std::fmt;

pub trait Read {
    fn assign(&mut self, value: Value) -> Result<(), Error>;
}

impl<T: DeserializeOwned> Read for Option<T> {
    fn assign(&mut self, value: Value) -> Result<(), Error> {
        *self = Some(serde_json::from_value(value)?);
        Ok(())
    }
}

pub enum Missing {
    Required,
    Optional,
    Default,
}

pub struct Slot<'a>(pub &'static str, pub Missing, pub &'a mut dyn Read);

struct Expected(&'static str);

impl Visitor<'_> for Expected {
    type Value = ();

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "struct {}", self.0)
    }
}

// A short positional input has a more specific diagnostic than an invalid scalar.
struct Positional(&'static str, usize);

impl serde::de::Expected for Positional {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.1 == 1 { "" } else { "s" };
        write!(out, "struct {} with {} element{suffix}", self.0, self.1)
    }
}

#[inline(never)]
pub fn read(name: &'static str, input: Value, fields: &mut [Slot<'_>]) -> Result<(), Error> {
    match input {
        Value::Object(object) => {
            // JSON Value has already resolved duplicate keys. Structs with aliases use serde.
            let mut seen = 0u64;
            for (key, value) in object {
                if let Some(i) = fields.iter().position(|f| f.0 == key) {
                    fields[i].2.assign(value)?;
                    seen |= 1 << i;
                }
            }
            for (i, field) in fields.iter().enumerate() {
                if seen & (1 << i) == 0 && matches!(field.1, Missing::Required) {
                    return Err(Error::missing_field(field.0));
                }
            }
        }
        Value::Array(values) => {
            let len = values.len();
            let expected = Positional(name, fields.len());
            let mut values = values.into_iter();
            for (i, field) in fields.iter_mut().enumerate() {
                if let Some(value) = values.next() {
                    field.2.assign(value)?;
                } else if !matches!(field.1, Missing::Default) {
                    return Err(Error::invalid_length(i, &expected));
                }
            }
            if len > fields.len() {
                return Err(Error::invalid_length(len, &"fewer elements in array"));
            }
        }
        other => return other.deserialize_struct(name, &[], Expected(name)),
    }
    Ok(())
}
