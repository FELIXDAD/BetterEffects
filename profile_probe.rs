// Append to the fixture in bae-interop-ae/tests/write_aep.rs in CI only.
#[path = "../../bae-sync/tests/common/mod.rs"]
mod common;
use bae_host::aep::{load_ae, save_ae};
use bae_model::{AuthorId, CommandRegistry, Stage, SublayerId};
use bae_sync::{ClientId, SessionConfig, SyncSession};
use std::time::{Duration, Instant};

fn change(commands: &CommandRegistry, stage: &mut Stage, path: &PrimPath, key: &str, value: f64) {
    commands.execute(stage, &AuthorId::new("user:speed").unwrap(), "attr.set",
        serde_json::json!({"path": path, "attr": key, "value": {"type": "float", "value": value}})).unwrap();
}

fn layers_of(stage: &Stage, count: usize) -> Vec<PrimPath> {
    let comps = bae_motion::query::comps(stage);
    assert_eq!(comps.len(), 1);
    let layers = bae_motion::query::comp_layers(stage, &comps[0]);
    assert_eq!(layers.len(), count);
    layers
}

fn files(count: usize) {
    let commands = CommandRegistry::with_builtins();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.aep");
    let output = dir.path().join("output.aep");
    let saved = dir.path().join("test.bae");
    let mut doc = example();
    let layers = &mut doc.prims[1].children[0].children[0].children;
    let layer = layers.remove(0);
    for i in 0..count {
        let mut next = layer.clone();
        next.name = format!("Example{i}");
        layers.push(next);
    }
    let bytes = aep::encode(&doc, &CONTROLS).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let start = Instant::now();
    let (mut opened, (source, _)) = load_ae(&path, &CONTROLS).unwrap();
    let read = start.elapsed();
    let layer = layers_of(&opened.project.stage, count).remove(0);
    change(
        &commands,
        &mut opened.project.stage,
        &layer,
        "transform:rotation",
        42.,
    );
    let start = Instant::now();
    let notes = save_ae(&opened.project, &mut Some(source), &output).unwrap();
    let write = start.elapsed();
    let (again, _) = load_ae(&output, &CONTROLS).unwrap();
    layers_of(&again.project.stage, count);
    opened.project.save_as(&saved).unwrap();
    let start = Instant::now();
    let mut native = bae_host::files::load(&saved).unwrap();
    let native_read = start.elapsed();
    layers_of(&native.project.stage, count);
    change(
        &commands,
        &mut native.project.stage,
        &layer,
        "transform:rotation",
        73.,
    );
    let start = Instant::now();
    native.project.save().unwrap();
    let native_write = start.elapsed();
    let back = bae_host::files::load(&saved).unwrap();
    layers_of(&back.project.stage, count);
    assert_eq!(
        back.project
            .stage
            .prim(&layer)
            .unwrap()
            .value("transform:rotation")
            .unwrap()
            .as_f64(),
        Some(73.)
    );
    println!(
        "files layers={} bytes={} notes={} ae_read_us={} ae_save_us={} native_read_us={} native_save_us={}",
        count,
        bytes.len(),
        notes.len(),
        read.as_micros(),
        write.as_micros(),
        native_read.as_micros(),
        native_write.as_micros()
    );
}

fn exchange(count: usize) {
    let commands = CommandRegistry::with_builtins();
    let base = common::base_snapshots();
    let mut a = common::client_stage(&base);
    let mut b = common::client_stage(&base);
    a.set_edit_target(&SublayerId::root()).unwrap();
    let net = common::SimNet::new(73, common::Conditions::PERFECT);
    let (mut x, mut y) = net.link();
    let make = |name| SyncSession::new(SessionConfig::new(ClientId::new(name).unwrap()));
    let (mut left, mut right) = (make("sender"), make("receiver"));
    let begin = Instant::now();
    for _ in 0..6 {
        assert!(
            left.pump_at(&mut a, &mut x, net.instant(begin))
                .unwrap()
                .errors
                .is_empty()
        );
        net.tick();
        assert!(
            right
                .pump_at(&mut b, &mut y, net.instant(begin))
                .unwrap()
                .errors
                .is_empty()
        );
        net.tick();
    }
    let path = common::p("/comps/main/layers/title");
    let mut send = Duration::ZERO;
    let mut receive = Duration::ZERO;
    for i in 0..count {
        let value = (i % 97) as f64 + 0.25;
        change(&commands, &mut a, &path, "opacity", value);
        let start = Instant::now();
        let out = left.pump_at(&mut a, &mut x, net.instant(begin)).unwrap();
        send += start.elapsed();
        assert!(out.errors.is_empty());
        net.tick();
        let start = Instant::now();
        let got = right.pump_at(&mut b, &mut y, net.instant(begin)).unwrap();
        receive += start.elapsed();
        assert!(got.errors.is_empty());
        net.tick();
        assert_eq!(
            b.prim(&path).unwrap().value("opacity").unwrap().as_f64(),
            Some(value)
        );
    }
    assert_eq!(common::fingerprint(&a), common::fingerprint(&b));
    println!(
        "exchange changes={} sent_us={} received_us={} sum_us={}",
        count,
        send.as_micros(),
        receive.as_micros(),
        (send + receive).as_micros()
    );
}

fn batch() {
    let commands = CommandRegistry::with_builtins();
    let mut stage = Stage::new();
    let author = AuthorId::new("user:speed").unwrap();
    commands
        .execute(
            &mut stage,
            &author,
            "prim.create",
            serde_json::json!({"path":"/a","prim_type":"Layer"}),
        )
        .unwrap();
    let inputs: Vec<_> = (0..10000).map(|i|
        serde_json::json!({"path":"/a", "attr":"opacity", "value":{"type":"float", "value":(i%97) as f64 + 0.25}})).collect();
    let start = Instant::now();
    for input in inputs {
        commands
            .execute(&mut stage, &author, "attr.set", input)
            .unwrap();
    }
    let elapsed = start.elapsed();
    assert_eq!(
        stage
            .prim(&common::p("/a"))
            .unwrap()
            .value("opacity")
            .unwrap()
            .as_f64(),
        Some((9999 % 97) as f64 + 0.25)
    );
    println!("commands count=10000 batch_us={}", elapsed.as_micros());
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("commands") {
        batch();
        return;
    }
    let small = std::env::args().nth(1).as_deref() == Some("smoke");
    files(if small { 5 } else { 1000 });
    exchange(if small { 12 } else { 10000 });
}
