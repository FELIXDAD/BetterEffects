//! The compact command reader repeats a struct's field order and missing-field
//! rules. Check that list against the serde declaration, including defaults
//! that would produce a different value without producing an error.
use std::fs;
use std::path::Path;

fn declared_fields(source: &str, name: &str) -> Vec<String> {
    let (before, body) = source
        .split_once(&format!("struct {name} {{"))
        .unwrap_or_else(|| panic!("expected a local named struct for {name}"));
    // Attribute blocks may span lines. A type-level rename, default, etc.
    // must use the ordinary serde reader.
    let attrs = before.rsplit([';', '}', '{']).next().unwrap();
    assert!(!attrs.contains("#[serde"), "{name} has a serde attribute");
    let mut fields = Vec::new();
    let mut default = None;
    for line in body.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if line == "}" {
            assert!(default.is_none());
            return fields;
        }
        let line = line.split("//").next().unwrap().trim();
        if let Some(attr) = line
            .strip_prefix("#[serde(")
            .and_then(|s| s.strip_suffix(")]"))
        {
            assert!(default.is_none());
            default = Some(match attr {
                "default" => "default",
                _ => attr
                    .strip_prefix("default = \"")
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or_else(|| panic!("{name} needs serde for {attr}")),
            });
            continue;
        }
        assert!(
            !line.starts_with("#[serde"),
            "unrecognized attribute on {name}"
        );
        if line.starts_with("#[") {
            continue;
        }
        let (field, ty) = line
            .split_once(':')
            .unwrap_or_else(|| panic!("{name}: {line}"));
        let field = field.split_whitespace().last().unwrap();
        let kind = default
            .take()
            .or_else(|| ty.trim_start().starts_with("Option<").then_some("optional"));
        fields.push(match kind {
            None => field.to_owned(),
            Some(kind) => format!("{field}={kind}"),
        });
    }
    panic!("unterminated struct {name}")
}

fn check_file(path: &Path) -> usize {
    let source = fs::read_to_string(path).unwrap();
    if !source.contains("read_command_params!") {
        return 0;
    }
    let source = source
        .lines()
        .filter(|s| !s.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut checked = 0;
    for call in source.split("::read_command_params!(").skip(1) {
        if call.starts_with('@') {
            continue; // Internal calls in the macro definition.
        }
        let (name, body) = call.split_once('{').unwrap();
        let name = name.trim();
        let (body, _) = body.split_once('}').unwrap();
        let fields = body
            .split(',')
            .map(|s| s.split_whitespace().collect::<String>())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(
            declared_fields(&source, name),
            fields,
            "{}: {name}",
            path.display()
        );
        checked += 1;
    }
    checked
}

fn check_dir(dir: &Path) -> usize {
    let mut checked = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            checked += check_dir(&path);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            checked += check_file(&path);
        }
    }
    checked
}

#[test]
fn command_reader_layouts_match_serde() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut checked = 0;
    for entry in fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            checked += check_dir(&src);
        }
    }
    assert!(checked > 0);
    println!("compared {checked} command layouts");
}
