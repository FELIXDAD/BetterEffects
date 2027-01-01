//! Public examples exercise the same manifest and package entry points on either host.
use bae_plugin::{MemorySource, Package, PluginManifest};

const BASE: &str = r#"
schema_version = 1
[plugin]
id = "org.example.studio"
name = "Studio"
api = "1.2"
host = ">=0.2.18"
version = "1.0.0"
"#;

fn row(kind: &str, file: &str) -> String {
    format!("\n[[data]]\nkind = '{kind}'\nid = 'sample'\nname = 'Sample'\nfile = '{file}'\n")
}

#[test]
fn data_files_are_indexed_and_removed_with_their_owner() {
    let source = MemorySource::new("studio")
        .with_file(
            "bae-plugin.toml",
            BASE.to_owned() + &row("composition-preset", "p.json"),
        )
        .with_file(
            "p.json",
            r#"{"width":720,"height":480,"fps":30,"pixel_aspect":1}"#,
        );
    let p = Package::load(&source).expect("a data contribution must be installable");
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    assert_eq!(p.manifest.referenced_files(), ["p.json"]);
    assert_eq!(p.manifest.kinds(), ["composition-preset"]);
    assert_eq!(p.manifest.shelves(), [("composition-preset", None)]);
}

#[test]
fn invalid_data_never_installs() {
    let row = row("composition-preset", "p.json");
    for text in [
        BASE.replace("1.2", "1.1") + &row,
        BASE.replace("0.2.18", "0.2.17") + &row,
        BASE.to_owned() + &row + &row,
        BASE.to_owned() + &row.replace("p.json", "../p.json"),
        BASE.to_owned() + &row.replace("p.json", "p.exe"),
        BASE.to_owned() + &row.replace("composition-preset", "format"),
        BASE.to_owned() + &row.repeat(257),
    ] {
        let manifest = PluginManifest::parse(&text).unwrap();
        assert!(!manifest.validate().is_empty());
    }
    let source = MemorySource::new("broken")
        .with_file("bae-plugin.toml", BASE.to_owned() + &row)
        .with_file("p.json", "{");
    assert!(Package::load(&source).is_err());
}

#[test]
fn skills_separate_read_and_write() {
    let text = format!(
        r#"{BASE}
[script]
entry = "main.js"
[permissions]
project = "read"
[[command]]
id = "check"
name = "Check"
implementation = "script"
entry = "check"
schema = "check.json"
agent = "read"
"#
    );
    let m = PluginManifest::parse(&text).expect("read-only skills must load");
    assert!(m.validate().is_empty(), "{:?}", m.validate());
    assert_eq!(m.kinds(), ["agent-skill"]);
    for bad in [
        text.replace("agent = \"read\"", "agent = \"write\""),
        text.replace("1.2", "1.1"),
        text.replace("agent = \"read\"", "agent = \"none\""),
    ] {
        assert!(!PluginManifest::parse(&bad).unwrap().validate().is_empty());
    }
}

#[test]
fn skills_clamp_queries_inside_write_packages_and_unload_together() {
    use bae_app::AppBuilder;
    use bae_model::{AuthorId, DynCommand, Stage};
    use bae_plugin::{PluginModule, PluginRuntime, Scope};
    use serde_json::json;

    let mut builder = AppBuilder::new();
    builder.add_module(bae_motion::MotionModule);
    builder.add_module(bae_script::ScriptModule);
    builder.add_module(PluginModule);
    let app = builder.build();
    let runtime = app.resource::<PluginRuntime>().unwrap();
    let mut manifest =
        format!("{BASE}\n[script]\nentry = 'main.js'\n[permissions]\nproject = 'write'\n");
    for (name, mode) in [("count", "read"), ("wrong", "read"), ("create", "write")] {
        manifest += &format!(
            "\n[[command]]\nid = '{name}'\nname = '{name}'\nagent = '{mode}'\nimplementation = 'script'\nentry = '{name}'\nschema = 'input.json'\n"
        );
    }
    let pkg = MemorySource::new("tools")
        .with_file("bae-plugin.toml", manifest)
        .with_file("input.json", r#"{"type":"object","properties":{"size":{"type":"number"}},"additionalProperties":false}"#)
        .with_file(
            "main.js",
            r#"
            export function count() { return app.project.numItems; }
            export function create() { app.project.items.addComp("Square", 100,100,1,1,25); }
            export function wrong() { return create(); }
        "#,
        );
    let id = runtime.load(&pkg, Scope::User).unwrap();
    let registry = app.get_registry::<dyn DynCommand>().unwrap();
    let mut stage = Stage::new();
    let author = AuthorId::new("user:artist").unwrap();
    let run = |stage: &mut Stage, name: &str| {
        let cmd = registry
            .get(&format!("plugin.org.example.studio.{name}"))
            .unwrap();
        assert_eq!(cmd.agent_read_only(), Some(name != "create"));
        stage
            .transact(&author, name, |tx| cmd.run_json(tx, json!({})))
            .map(|(out, _)| out)
    };
    let before = run(&mut stage, "count").unwrap();
    let command = registry.get("plugin.org.example.studio.create").unwrap();
    for args in [json!({"size":"large"}), json!({"unexpected":1}), json!([])] {
        assert!(
            stage
                .transact(&author, "bad input", |tx| command.run_json(tx, args))
                .is_err()
        );
    }
    assert!(run(&mut stage, "wrong").is_err());
    assert_eq!(run(&mut stage, "count").unwrap(), before);
    run(&mut stage, "create").unwrap();
    assert_ne!(run(&mut stage, "count").unwrap(), before);
    stage.undo(&author).unwrap();
    assert_eq!(run(&mut stage, "count").unwrap(), before);
    runtime.unload(&id).unwrap();
    assert!(registry.get("plugin.org.example.studio.count").is_none());
}
