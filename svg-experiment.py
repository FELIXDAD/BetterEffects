from pathlib import Path
src=Path("crates/bae-ui-motion/src/import/svg.rs")
text=src.read_text()
parser=Path("crates/bae-svg/src")
parser.mkdir(parents=True)
(parser.parent/"Cargo.toml").write_text("""[package]
name = "bae-svg"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish.workspace = true
[dependencies]
bae-interop-ai.workspace = true
bae-vector.workspace = true
color = "0.3.3"
kurbo.workspace = true
roxmltree = "0.21.2"
[dev-dependencies]
bae-model.workspace = true
""")
top="""use bae_interop_ai::{AiGroup, AiItem, AiLayer, AiPath, Artboard};
#[cfg(test)]
use bae_interop_ai::{AiDocument, ImportOptions, plan_import};
"""
code=top+text[text.index("use bae_vector"):text.index("use std::io")]+text[text.index("const LIMIT"):text.index('const SKIP')]+text[text.index("type Result"):text.index("pub fn import")]+text[text.index("fn number"):]
code=code.replace("const LIMIT","pub const LIMIT").replace("const BAD","pub const BAD").replace("fn parse(","pub fn parse(").replace("vello_cpu::color::","color::")
code=code.replace("    for n in doc.descendants()", "    let (mut classes, mut ids) = (Vec::new(),Vec::new());\n    for n in doc.descendants()")
code=code.replace("r.css.push((k, body));", """match k.as_bytes()[0] {
                                b'#' => ids.push((k,body)),
                                b'.' => classes.push((k,body)),
                                _ => r.css.push((k,body)),
                            }""")
a=code.index("    r.css\n        .sort_by_key")
b=code.index("    Ok(())",a)
code=code[:a]+"    r.css.append(&mut classes);\n    r.css.append(&mut ids);\n"+code[b:]
(parser/"lib.rs").write_text(code)
src.with_suffix("").joinpath("drawing.rs").rename(parser/"drawing.rs")
src.write_text("""use bae_interop_ai::{AiDocument,ImportOptions,plan_import};
use bae_svg::{BAD,LIMIT,parse};
use bae_ui::{PanelContext,tr};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
"""+text[text.index("const SKIP"):text.index("type Result")]+text[text.index("pub fn import"):text.index("fn number")])
def change(path,needle,repl):
    path=Path(path)
    text=path.read_text()
    assert needle in text
    path.write_text(text.replace(needle,repl,1))
change("crates/bae-ui-motion/Cargo.toml","[dependencies]",'[dependencies]\nbae-svg = { path = "../bae-svg" }')
with open("Cargo.toml","a") as out:
    out.write('\n[profile.release.package.bae-svg]\nopt-level = "z"\n')
