//! Reference impulses and buffer boundaries, without project or audio fixtures.
use super::{Stack, Step, outside::SoundBlock};
use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, Value, effect::param_attr};
use serde_json::json;

pub(super) fn processor(name: &str, values: &[f64]) -> Stack {
    let mut stage = Stage::new();
    let commands = CommandRegistry::with_builtins();
    let author = AuthorId::new("user:test").unwrap();
    let mut run = |id: &str, params| {
        commands.execute(&mut stage, &author, id, params).unwrap();
    };
    let fx = "/clip/effects/test";
    for (path, kind) in [
        ("/clip", "Layer"),
        ("/clip/effects", "Folder"),
        (fx, "Effect"),
    ] {
        run("prim.create", json!({"path":path,"prim_type":kind}));
    }
    run(
        "attr.set",
        json!({"path":fx,"attr":"match_name","value":Value::String(name.into())}),
    );
    for (i, &value) in values.iter().enumerate() {
        run(
            "attr.set",
            json!({"path":fx,"attr":param_attr(i as u32+1),"value":Value::Float(value)}),
        );
    }
    Stack::read(&stage, &PrimPath::new("/clip").unwrap())
}

pub(super) fn render(mut stack: Stack, input: &[[f32; 2]], block_size: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(input.len());
    let rate = 48000;
    for (i, chunk) in input.chunks(block_size).enumerate() {
        let start = (i * block_size) as i64;
        let count = chunk.len() as i64;
        if let [Step::Theirs { effect, .. }] = stack.steps.as_mut_slice() {
            let block = SoundBlock {
                start,
                count,
                total: input.len() as i64,
                rate,
            };
            let data = effect
                .render(block, &mut |from, n| {
                    input[from as usize..(from + n) as usize]
                        .as_flattened()
                        .to_vec()
                })
                .unwrap();
            out.extend_from_slice(data.as_chunks::<2>().0);
        } else {
            assert!(stack.steps.is_empty());
            stack.rack.begin(
                start,
                start + count,
                rate,
                (start as f64 / f64::from(rate), 1.),
            );
            for (j, &sample) in chunk.iter().enumerate() {
                out.push(stack.rack.process(sample, rate, || {
                    crate::audio::sample_to_time(start + j as i64, rate)
                }));
            }
        }
    }
    out
}

