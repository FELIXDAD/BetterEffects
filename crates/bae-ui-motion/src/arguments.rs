//! Flat command arguments. Keep key allocation, serialization checks and map
//! insertion out of the dozens of branches that build the same fields.
use serde::Serialize;
use serde_json::{Map, Value};

#[inline(never)]
pub(crate) fn field<T: Serialize + ?Sized>(map: &mut Map<String, Value>, key: &str, value: &T) {
    insert(map, key, serde_json::to_value(value));
}

#[inline(never)]
fn insert(map: &mut Map<String, Value>, key: &str, value: serde_json::Result<Value>) {
    map.insert(
        key.to_owned(),
        value.expect("serializable command argument"),
    );
}

// As in json!, the expressions are borrowed and evaluated once, in order.
// Keep json! for nested object and array literals.
macro_rules! args {
    ({ $($key:literal : $value:expr),+ $(,)? }) => {{
        let mut fields = serde_json::Map::new();
        $($crate::arguments::field(&mut fields, $key, &$value);)+
        serde_json::Value::Object(fields)
    }};
}

pub(crate) use args;

#[cfg(test)]
mod tests {
    #[test]
    fn command_arguments_keep_json_values_and_ownership() {
        let path = bae_model::PrimPath::new("/comp/layer").unwrap();
        let layers = vec![path.clone()];
        let at = bae_model::Time::from_seconds(1.0 / 24.0);
        let color = bae_model::Value::Float(0.375);
        let absent = None::<f64>;
        let nested = serde_json::json!({"mask":true});
        let mut calls = 0;
        let mut next = || {
            calls += 1;
            calls
        };
        let request = crate::args!({
            "path":path,"layers":layers,"time":at,"value":color,"other":absent,
            "data":nested,"first":next(),"second":next(),"enabled":false,
        });
        assert_eq!(calls, 2);
        assert_eq!(
            request,
            serde_json::json!({
                "path":path,"layers":layers,"time":at,"value":color,"other":absent,
                "data":nested,"first":1,"second":2,"enabled":false
            })
        );
    }
}
