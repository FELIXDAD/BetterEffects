"""Exercise package inspection, actual install lifecycle and MCP on a disposable BAE home."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

sys.path.insert(0, "tools/market")
from check import run
from mcp import Mcp, first


def expect(verb, *args):
    code, info = run(bae, home, verb, *map(str, args))
    if code or info.get("not_here"):
        raise ValueError(f"{verb} {args}: {info}")
    return info


def agent(ident):
    prefix = "plugin_" + ident.replace(".", "_")
    count, create = prefix + "_count", prefix + "_square"
    for opts in [("--permission", "read-only"), ()]:
        client = Mcp(str(bae), home, *opts)
        try:
            before = first(client.tool(count), "items")
            assert isinstance(before, int), (before, client.text(count))
            if opts:
                denied = client.call("tools/call", {"name": create, "arguments": {}})
                assert denied.get("isError"), denied
            else:
                client.tool(create)
                assert first(client.tool(count), "items") == before + 1
                client.tool("history_undo")
                assert first(client.tool(count), "items") == before
            print("Agent permissions and item count", opts, before)
        finally:
            client.close()


def exercise(path):
    manifest = path / "bae-plugin.toml"
    config = tomllib.loads(manifest.read_text("utf-8"))
    ident = config["plugin"]["id"]
    kind = path.name
    info = expect("info", path)
    assert info["id"] == ident, (ident, info)
    print("Inspected", kind, info["level"], info.get("contents"))
    script = kind == "agent-skill"
    assert (info["level"] == "script") == script
    approve = ["--approve", info["approval"]] if "approval" in info else []
    expect("install", path, *approve)
    assert expect("info", ident)["installed"]["enabled"]
    expect("disable", ident)
    assert not expect("info", ident)["installed"]["enabled"]
    expect("enable", ident)
    assert expect("info", ident)["installed"]["enabled"]
    if script:
        agent(ident)
    item = path / (config["command"][0]["schema"] if script else config["data"][0]["file"])
    original = item.read_bytes()
    try:
        # A bad update must fail at the very same entry the market checker calls.
        if kind == "language":
            item.write_bytes(b'{"Page {n}":"Pagina {count}"}')
        else:
            item.write_bytes(b"{")
        result, err = run(bae, home, "info", str(path))
        assert result != 0, (kind, "accepted invalid file", err)
        assert expect("info", ident)["installed"]["enabled"]
    finally:
        item.write_bytes(original)
    expect("remove", ident)
    assert run(bae, home, "info", ident)[0] != 0
    print("LIFECYCLE_OK", kind, flush=True)


bae = Path(sys.argv[1]).resolve()
home = Path(os.environ["BAE_HOME"])
root = home.parent / "data-packages"
subprocess.run([sys.executable, "plugins/examples/data/make.py", root], check=True)
suites = list(sorted(root.glob("*/bae-plugin.toml")))
assert len(suites) == 14, suites
for manifest in sys.argv[2:]:
    suites.extend(sorted(Path(manifest).rglob("bae-plugin.toml")))
failed = {}
for path in suites:
    try:
        exercise(path.parent)
    except Exception as error:
        import traceback
        traceback.print_exc()
        failed[path.parent.name] = str(error)[:450]
        print("FAILED", path.parent.name, failed[path.parent.name], flush=True)
if failed:
    raise SystemExit(json.dumps(failed, ensure_ascii=False))
print("All", len(suites), "accepted and removed")
