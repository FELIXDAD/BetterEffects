"""Use the packaged CLI and MCP server with an isolated home, including on CI."""
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "market"))
from mcp import Mcp  # noqa: E402


def script(bae, project, source):
    agent = Mcp(bae, os.environ["BAE_HOME"], project, "--create", "--permission", "any-layer")
    try:
        tools = agent.call("tools/list", {})["tools"]
        assert any(t["name"] == "script_run" for t in tools)
        assert all(isinstance(p, dict) for t in tools
                   for p in t["inputSchema"].get("properties", {}).values())
        answer = agent.text("script_run", source=source)
        if "saved project" not in answer:
            raise RuntimeError(answer[:1200])
    finally:
        agent.close()
    assert project.stat().st_size


def render(bae, project, comp, frames, fmt, output):
    subprocess.run([bae, "render", project, "--comp", comp, *frames, "--format", fmt,
                    "-o", output], check=True, timeout=180)
    assert output.stat().st_size


def frames(bae, project, out):
    """Render the exact same saved shape animation on all three platforms."""
    out.mkdir(exist_ok=True, parents=True)
    for frame in (0, 12, 24):
        render(bae, project, "Shapes", ["--frame", str(frame)], "png", out / f"{frame}.png")
    assert len({(out / f"{f}.png").read_bytes() for f in (0, 12, 24)}) == 3


def check(bae, out):
    project = out / "Shapes.bae"
    script(bae, project, """
var c = app.project.items.addComp("Shapes", 320, 180, 1, 2, 24);
c.layers.addSolid([0.1, 0.1, 0.2], "Background", 320, 180, 1);
var l = c.layers.addShape();
var g = l.property("Contents").addProperty("ADBE Vector Group").property("Contents");
g.addProperty("ADBE Vector Shape - Ellipse").property("Size").setValue([72, 72]);
g.addProperty("ADBE Vector Graphic - Fill").property("Color").setValue([0.1, 0.8, 0.6]);
var pos = l.property("Transform").property("Position");
pos.setValueAtTime(0, [48, 90]);
pos.setValueAtTime(1, [272, 90]);
c.openInViewer();
app.project.save(new File(%s)); "saved project";
""" % json.dumps(str(project)))
    frames(bae, project, out / "frames")
    movie = out / "shapes.mp4"
    render(bae, project, "Shapes", ["--frames", "0-47"], "h264", movie)
    clip = out / "Movie.bae"
    script(bae, clip, """
var f = app.project.importFile(new ImportOptions(new File(%s)));
if (f.footageMissing) throw new Error("Missing MP4");
var c = app.project.items.addComp("Movie", 320, 180, 1, 2, 24);
c.layers.add(f);
var t = c.layers.addText("你好，世界");
t.name = "中文";
var p = t.property("ADBE Text Properties").property("ADBE Text Document");
var v = p.value;
v.fontSize = 24;
v.fillColor = [1, 1, 1];
p.setValue(v);
t.position.setValue([20, 42]);
c.openInViewer();
app.project.save(new File(%s)); "saved project";
""" % (json.dumps(str(movie)), json.dumps(str(clip))))
    render(bae, clip, "Movie", ["--frame", "12"], "png", out / "chinese.png")
    aep = out / "Movie.aep"
    subprocess.run([bae, "export-aep", clip, "-o", aep], check=True, timeout=90)
    assert aep.stat().st_size
    render(bae, aep, "Movie", ["--frame", "12"], "png", out / "reopened.png")


if __name__ == "__main__":
    if len(sys.argv) == 4:
        frames(sys.argv[1], Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve())
    else:
        check(sys.argv[1], Path(sys.argv[2]).resolve())
