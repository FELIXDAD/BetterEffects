"""Programs without a window (`bae-commands`) must not get any of the interface through some
crate they need. Asks nobody and compiles nothing: what the crates here name, and Cargo.lock."""
import json, re, subprocess, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WITHOUT = ("bae-import", "bae-host", "bae-commands", "bae-cli")
INTERFACE = re.compile(r"(accesskit|eframe|egui|epaint|muda|rfd|tao|winit|wry|bae-ui)([-_].*)?")


def crates():
    """What each crate needs to run, by name."""
    needs = {}
    for part in (ROOT / "Cargo.lock").read_text("utf-8").split("[[package]]")[1:]:
        listed = re.search(r"\ndependencies = \[(.*?)\]", part, re.S)
        found = needs.setdefault(re.search(r'name = "(.*?)"', part).group(1), set())
        found.update(re.findall(r'"([^ "]+)', listed.group(1)) if listed else [])
    # (Of the crates here the lock file does not say what only their tests need.)
    said = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT, capture_output=True, check=True)
    for package in json.loads(said.stdout)["packages"]:
        needs[package["name"]] = {d["name"] for d in package["dependencies"] if d["kind"] != "dev"}
    return needs


class NoWindow(unittest.TestCase):
    def test_nothing_of_the_interface_comes_in(self):
        needs = crates()
        for start in WITHOUT:
            if start not in needs: continue
            way, waiting = {start: start}, [start]
            while waiting:
                crate = waiting.pop()
                for other in needs.get(crate, ()):
                    if other not in way:
                        way[other] = f"{way[crate]} > {other}"
                        waiting.append(other)
            self.assertGreater(len(way), 100)
            self.assertEqual([w for name, w in way.items() if INTERFACE.fullmatch(name)], [])


if __name__ == "__main__":
    unittest.main()
