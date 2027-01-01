//! Shared only by the command crates' tests. Use the public serde type as
//! oracle. Each caller supplies a valid input in declaration order.
use super::Command;
use serde_json::{Value, json};

macro_rules! case {
    ($command:path { $($name:ident: $sample:tt),+ $(,)? }) => {
        reader::check::<$command>(&[$((stringify!($name), serde_json::json!($sample))),+]);
    };
}
pub(super) use case;

pub(super) fn check<C: Command>(fields: &[(&str, Value)]) {
    let seq: Vec<_> = fields.iter().map(|(_, v)| v.clone()).collect();
    let mut object = json!({});
    for (name, value) in fields {
        object[*name] = value.clone();
    }
    if let Err(error) = serde_json::from_value::<C::Params>(object.clone()) {
        panic!("invalid {} fixture: {error}", C::ID);
    }
    let mut accepted = 0;
    let mut cases = 0;
    let mut compare = |input: Value| {
        let expected = serde_json::from_value::<C::Params>(input.clone());
        let actual = C::read_params(input.clone());
        accepted += usize::from(expected.is_ok());
        cases += 1;
        assert_eq!(
            expected.err().map(|e| e.to_string()),
            actual.err().map(|e| e.to_string()),
            "{}: {input}",
            C::ID
        );
    };
    for scalar in [json!(false), json!(""), json!(-1), json!(1.5), Value::Null] {
        compare(scalar);
    }
    for incomplete in [
        json!([]),
        json!({}),
        json!([null]),
        json!({"extra":[4]}),
        json!({"alias":[]}),
    ] {
        compare(incomplete);
    }
    compare(object.clone());
    compare(json!(seq));
    let mut extra = object.clone();
    extra["unknown_field"] = json!(["extra", {}]);
    compare(extra);
    let mut long = seq.clone();
    long.push(json!("extra"));
    compare(json!(long));
    for (i, (name, _)) in fields.iter().enumerate() {
        let mut missing = object.clone();
        missing.as_object_mut().unwrap().remove(*name);
        compare(missing.clone());
        missing[format!("alias_{name}")] = seq[i].clone();
        compare(missing);
        compare(json!(seq[..i]));
        for v in [
            json!(null),
            json!(-3),
            json!(7),
            json!("foo"),
            json!(""),
            json!([]),
            json!({}),
            json!(false),
        ] {
            let mut other = object.clone();
            other[*name] = v.clone();
            compare(other);
            let mut list = seq.clone();
            list[i] = v.clone();
            compare(Value::Array(list));
            compare(json!({(*name):v}));
        }
    }
    assert!(accepted >= 3, "{} needs a valid fixture", C::ID);
    println!("{} cases={cases} accepted={accepted}", C::ID);
}
