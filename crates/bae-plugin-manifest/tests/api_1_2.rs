use bae_plugin_manifest::{PluginManifest, diag::has_errors};

#[test]
fn private_data_and_shader_grants_require_api_1_2_and_a_capable_host() {
    let accepts = |api: &str, host: &str, grants: &str| {
        let text = format!(
            r#"
schema_version = 1
[plugin]
id = "com.example.panel"
name = "Panel"
version = "1.0.0"
license = "Apache-2.0"
api = "{api}"
host = "{host}"
[permissions]
project = "write"
{grants}
[[panel]]
id = "panel"
name = "Panel"
page = "index.html"
"#
        );
        PluginManifest::parse(&text).is_ok_and(|manifest| !has_errors(&manifest.validate()))
    };
    for grant in ["storage = true", "effects = true"] {
        assert!(accepts("1.2", ">=0.2.18", grant));
        assert!(!accepts("1.1", ">=0.2.18", grant));
    }
    assert!(!accepts("1.2", ">=0.2.17", ""));
    assert!(accepts("1.1", ">=0.2.14", ""));
}
