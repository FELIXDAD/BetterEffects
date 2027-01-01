//! One object/array loop for plain command parameters. Only the field
//! assignments depend on the target types. Aliases, flattening and custom
//! deserializers stay with the default command reader.
use serde::Deserializer;
use serde::de::{DeserializeOwned, Error as _, Visitor};
use serde_json::{Error, Value};
use std::fmt;

pub trait Assign {
    fn assign(&mut self, value: Value) -> Result<(), Error>;
}

impl<T: DeserializeOwned> Assign for Option<T> {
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

pub struct Field<'a>(pub &'static str, pub Missing, pub &'a mut dyn Assign);

struct Expected(&'static str);

impl Visitor<'_> for Expected {
    type Value = ();

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "struct {}", self.0)
    }
}

struct Positional(&'static str, usize);

impl serde::de::Expected for Positional {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.1 == 1 { "" } else { "s" };
        write!(out, "struct {} with {} element{suffix}", self.0, self.1)
    }
}

#[inline(never)]
pub fn read(name: &'static str, input: Value, fields: &mut [Field<'_>]) -> Result<(), Error> {
    match input {
        Value::Object(object) => {
            // The input is already a Value, so each key occurs at most once.
            for (key, value) in object {
                if let Some(field) = fields.iter_mut().find(|f| f.0 == key) {
                    field.2.assign(value)?;
                    field.1 = Missing::Default;
                }
            }
            if let Some(field) = fields.iter().find(|f| matches!(f.1, Missing::Required)) {
                return Err(Error::missing_field(field.0));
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

/// List fields in declaration order. A bare Option field ("optional") can
/// be omitted from an object but still occupies a position in an array.
/// A serde default ("default" or a function name) applies to both forms.
#[doc(hidden)]
#[macro_export]
macro_rules! read_command_params {
    ($params:ident { $($field:ident $(= $default:ident)?),+ $(,)? }) => {
        fn read_params(input: serde_json::Value) -> Result<Self::Params, serde_json::Error> {
            use $crate::command_params::{Field, Missing, read};
            $(let mut $field = None;)+
            read(stringify!($params), input, &mut [
                $(Field(stringify!($field), $crate::read_command_params!(@missing $($default)?), &mut $field),)+
            ])?;
            Ok($params {
                $($field: $crate::read_command_params!(@take $field $($default)?),)+
            })
        }
    };
    (@missing) => { Missing::Required };
    (@missing optional) => { Missing::Optional };
    (@missing $default:ident) => { Missing::Default };
    (@take $field:ident) => { $field.expect("required field checked by read") };
    (@take $field:ident default) => { $field.unwrap_or_default() };
    (@take $field:ident optional) => { $field.unwrap_or_default() };
    (@take $field:ident $default:ident) => { $field.unwrap_or_else($default) };
}
