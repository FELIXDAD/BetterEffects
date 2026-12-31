"""Focused Windows walk based on Suite team one's Names and tools/windows/use_mouse.py.
The only files it can select are created beneath this run's fresh test directory.
"""
import json
import os
from pathlib import Path
import sys
import time

root = Path.cwd()
sys.path.insert(0, str(root / "tools/windows"))
from bae_window import start, click, press, write, until
from plugin_windows import Names
from comtypes import COMError


def main():
    directory = root / "results/writer-window"
    directory.mkdir(parents=True)
    kit = directory / "kit"
    kit.mkdir()
    target = kit / "cells.b3o"
    os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH="1",
                      BAE_AEX_PLUGIN_PATH=str(root / "writer-plugin"),
                      BAE_AEX_RUNNER=str(root / "target/release/bae-aex-runner.exe"),
                      BAE_EXAMINER=str(kit),
                      HOME=str(directory / "user"))
    Path(os.environ["HOME"]).mkdir()
    bae = start(root / "target/release/bae.exe", str(directory))
    labels = Names(bae.window)
    history = []

    def node(choices, suffix=False):
        try:
            view = labels.a.ElementFromHandle(bae.window)
            found = view.FindAll(4, labels.a.CreateTrueCondition())
            names = []
            matches = []
            for index in range(found.Length):
                try:
                    e = found.GetElement(index)
                    name = e.CurrentName or ""
                    r = e.CurrentBoundingRectangle
                    if not name or r.right <= r.left or r.bottom <= r.top:
                        continue
                    names.append(name)
                    if any(name == c or (suffix and name.endswith(" · " + c)) for c in choices):
                        matches.append((r.top, r.left, r.right, r.bottom, name))
                except COMError:
                    pass
            if matches:
                top, left, right, bottom, name = min(matches)
                return (name, ((left+right)/2, (top+bottom)/2))
            if not history or history[-1] != names:
                history.append(names)
        except COMError:
            pass
        return None

    def choose(*names, suffix=False):
        found = until(lambda: node(names, suffix), 25, names)
        assert found, names
        print("choose", found[0], flush=True)
        click(*found[1])
        time.sleep(1.7)

    def evaluate(program, want):
        answer = bae.tool("script_run", source=program)
        print(answer[:450], flush=True)
        assert want in answer, answer[:450]
        return answer

    try:
        if node(["New project", "新建项目"]):
            choose("New project", "新建项目")
        evaluate("""
var c=app.project.items.addComp("Cells",64,34,1,3/24,24);
var colors=[[1,0,0],[0,0,1],[0,1,0]];
for(var i=0;i<3;i++){var l=c.layers.addSolid(colors[i],"Cell "+i,64,34,1);l.inPoint=i/24;l.outPoint=(i+1)/24;}
c.openInViewer(); "fixture ready";
""", "fixture ready")
        time.sleep(3)
        bae.front()
        press(0x11, ord("M"))
        time.sleep(3)
        bae.shot("queue")
        choose("Output Module", "输出模块", suffix=True)
        bae.shot("output")
        choose("H.264", "QuickTime", "PNG Sequence", "PNG 序列", "AVI")
        write("BAE Cells")
        time.sleep(2)
        bae.shot("choice")
        press(0x0d)
        assert until(lambda: node(["BAE Cells"]), 20, "selected format")
        bae.shot("cells")
        if "--options" in sys.argv:
            choose("Format Options...", "格式选项...", "格式选项…")
            assert until(lambda: (kit/"answers.tsv").exists() and "UserOptionsDialog" in (kit/"answers.tsv").read_text(), 20, "format options")
            bae.shot("options")
        choose("OK", "确定")
        evaluate("""
var q=app.project.renderQueue;
if(q.numItems!=1)throw Error("unexpected queue");
var m=q.item(1).outputModule(1);
m.file=new File(""" + json.dumps(target.as_posix()) + """);
m.file.fsName;
""", "cells.b3o")
        bae.shot("confirmed")
        if "--render" in sys.argv:
            assert not target.exists()
            choose("Render", "渲染")
            assert until(lambda: target.exists() and target.stat().st_size == 26164, 75, "complete movie")
            bae.shot("finished")
    except Exception:
        bae.shot("failure")
        (directory/"labels.json").write_text(json.dumps(history[-3:], ensure_ascii=False), encoding="utf-8")
        raise
    finally:
        if bae.process.poll() is None:
            bae.process.kill()
        bae.process.wait(timeout=20)
        bae.log.close()


if __name__ == "__main__":
    main()
