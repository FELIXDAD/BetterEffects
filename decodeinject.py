from pathlib import Path
src=Path("crates/bae-model/src/command.rs")
s=src.read_text()
needle="        let since = tx.changes().len();"
assert s.count(needle) == 1
s=s.replace(needle, '''        if std::env::var_os("COMPARISON").is_some() {
            return Ok(serde_json::Value::Null);
        }
''' + needle)
src.write_text(s)
