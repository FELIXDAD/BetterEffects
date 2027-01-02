use bae_plugin_manifest::{PluginManifest, diag::has_errors};

const HEAD: &str = r#"schema_version = 1
[plugin]
id = "org.test.prefs"
name = "Settings"
version = "1.0.0"
api = "1.3"
host = ">=0.2.19"
[[panel]]
id = "panel"
name = "Panel"
page = "index.html"
"#;

fn row(key: &str, kind: &str, rest: &str) -> String {
    format!("[[setting]]\nkey='{key}'\ntype='{kind}'\nname={{zh='甲',en='A'}}\n{rest}\n")
}

fn accepts(text: &str) -> bool {
    PluginManifest::parse(text).is_ok_and(|m| !has_errors(&m.validate()))
}

#[test]
fn settings_accept_each_type_and_require_the_new_host() {
    let text = HEAD.to_owned()
        + &row(
            "a-1",
            "slider",
            "min=0\nmax=1\nstep=0.1\nunit='%'\ndefault=0.3",
        )
        + &row("b", "toggle", "default=false")
        + &row("c", "text", &format!("default='{}'", "汉".repeat(256)))
        + &row("d", "color", "default='#fe4A05'")
        + &row(
            "e",
            "choice",
            "options=[{value='x',name={en='X',zh='乙'}}]\nhelp={zh='说明',en='Help'}\ndefault='x'",
        );
    assert!(accepts(&text));
    assert!(!accepts(&text.replace("1.3", "1.2")));
    assert!(!accepts(&text.replace("0.2.19", "0.2.18")));
    assert!(!accepts(&text.replace("host = \">=0.2.19\"", "")));
    assert!(accepts(
        &HEAD.replace("1.3", "1.2").replace("0.2.19", "0.2.18")
    ));
}

#[test]
fn settings_report_the_bad_field_even_in_a_later_table() {
    let start = HEAD.to_owned() + &row("one", "toggle", "default=true");
    for (key, kind, rest, field) in [
        ("one", "text", "default='a'", "key"),
        ("A_B", "text", "default='x'", "key"),
        ("ok", "list", "default=1", "type"),
        ("ok", "toggle", "default=1", "default"),
        ("ok", "color", "default='#12345g'", "default"),
        ("ok", "text", "options=[]\ndefault='a'", "options"),
        ("ok", "text", "api='1.3'\ndefault='a'", "api"),
        ("ok", "slider", "min=1\nmax=3\nstep=1\ndefault=4", "default"),
        ("ok", "slider", "min=1\nmax=3\nstep=2\ndefault=2", "default"),
        ("ok", "slider", "min=1\nmax=3\nstep=0\ndefault=1", "step"),
        ("ok", "slider", "min=0\nmax=inf\nstep=1\ndefault=1", "max"),
        (
            "ok",
            "slider",
            "min=0\nmax=1\nstep=1\ndefault=nan",
            "default",
        ),
        ("ok", "choice", "options=[]\ndefault='b'", "options"),
        (
            "ok",
            "choice",
            "options=[{value='a',name={zh='甲',en='A'}}]\ndefault='b'",
            "default",
        ),
        (
            "ok",
            "choice",
            "options=[{value='a',name={en='A'}}]\ndefault='a'",
            "options",
        ),
    ] {
        let added = row(key, kind, rest);
        let at = added.lines().position(|s| s.starts_with(field)).unwrap();
        let err = PluginManifest::parse(&format!("{start}{added}")).unwrap_err();
        assert_eq!(
            err.0.line,
            Some((start.lines().count() + at + 1) as u32),
            "{added}{err}"
        );
    }
    assert!(!accepts(
        &(start + &row("long", "text", &format!("default='{}'", "汉".repeat(257))))
    ));
}

#[test]
fn settings_stop_at_forty() {
    let mut text = HEAD.to_owned();
    for i in 0..40 {
        text += &row(&i.to_string(), "toggle", "default=true");
    }
    assert!(accepts(&text));
    assert!(!accepts(&(text + &row("extra", "text", "default=''"))));
}
