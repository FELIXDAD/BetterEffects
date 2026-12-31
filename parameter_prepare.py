"""Instrument the runner checkout, never the product branch. Reject unfamiliar layouts."""
from pathlib import Path
import re
import sys

model = Path("crates/bae-model/src")
motion = Path("crates/bae-motion/src")
checking = sys.argv[1] == "check"
(model / "parameter_reader.rs").write_text(Path("parameter_reader.rs").read_text(encoding="utf-8"), encoding="utf-8")
with (model / "lib.rs").open("a", encoding="utf-8") as out:
    out.write("\n#[doc(hidden)]\npub mod parameter_reader;\n")
path = model / "command.rs"
source = path.read_text(encoding="utf-8")
needle = "    type Params: DeserializeOwned + JsonSchema;"
assert source.count(needle) == source.count("serde_json::from_value(params).map_err") == 1
source = source.replace(needle, needle + """
    fn read_params(input: serde_json::Value) -> Result<Self::Params, serde_json::Error> {
        serde_json::from_value(input)
    }
""")
path.write_text(source.replace("serde_json::from_value(params).map_err", "C::read_params(params).map_err"), encoding="utf-8")
calls = []
for path, root in [(model / "commands.rs", "crate"), (motion / "comp.rs", "bae_model")]:
    text = path.read_text(encoding="utf-8")
    for m in list(re.finditer(r"impl Command for (\w+) \{\s*type Params = (\w+);", text)):
        cmd, param = m.groups()
        if root == "bae_model" and cmd not in {"SetCompSettings", "SetWorkArea", "CreateFolder"}:
            continue
        decl = re.search(r"#\[derive\(Deserialize, JsonSchema\)\]\s*pub struct "+param+r" \{(.*?)\n\}", text, flags=re.S)
        assert decl, param
        if checking:
            text = text.replace(decl[0], decl[0].replace("derive(", "derive(Debug, "))
        body = re.sub(r"(?m)^\s*//.*\n", "\n", decl[1]).strip()
        names, slots, outputs = [], [], []
        end = 0
        for f in re.finditer(r'(?:#\[serde\(default(?: = "(\w+)")?\)\]\s*)?pub (\w+): ([^\n]+),', body):
            assert not body[end:f.start()].strip(), (param, body)
            default, name, ty = f.groups()
            if f[0].startswith("#"):
                action = "Default"
                value = ".unwrap_or_else(" + (default or "Default::default") + ")"
            elif ty.startswith("Option<"):
                action = "Optional"
                value = ".unwrap_or_default()"
            else:
                action = "Required"
                value = '.expect("checked required field")'
            names.append(name)
            slots.append(f'Slot("{name}", Missing::{action}, &mut {name})')
            outputs.append(f"{name}: {name}{value}")
            end = f.end()
        assert 0 < len(names) <= 64 and not body[end:].strip(), param
        method = """
    fn read_params(input: serde_json::Value) -> Result<Self::Params, serde_json::Error> {
        use %s::parameter_reader::{Missing, Slot, read};
        %s
        read("%s", input, &mut [%s])?;
        Ok(%s { %s })
    }
""" % (root, "\n        ".join("let mut "+n+" = None;" for n in names), param,
       ", ".join(slots), param, ", ".join(outputs))
        text = text.replace(m[0], m[0] + method)
        module = "bae_model::commands" if root == "crate" else "bae_motion::comp"
        calls.append('failures += check::<'+module+'::'+cmd+'>(&['+', '.join('"'+n+'"' for n in names)+']);')
    path.write_text(text, encoding="utf-8")
assert len(calls) == 20
if checking:
    dest = motion.parent / "examples/parameter_compare.rs"
    dest.parent.mkdir(exist_ok=True)
    dest.write_text(Path("parameter_compare.rs").read_text(encoding="utf-8").replace("// COMMANDS", "\n".join(calls)), encoding="utf-8")
