"""Isolated Windows/macOS desktop checks for the sample panel and real viewer.

The Actions fixture opens the registered panel via the ordinary open-panel
action on selection. No screen input, accessibility permission or file picker.
The effect, preview, pixel and playback checks run in the actual user WebView.
"""
import json
import math
import os
from pathlib import Path
import re
import shutil
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
PLUGIN = "com.example.node-graph"
LOG = "info,bae::pace=debug"
SCENE = """
var c=app.project.items.addComp("PanelPlayback",3840,2160,1,60,24);
var bg=c.layers.addSolid([0,0,1],"Background",3840,2160,1);
var l=c.layers.addSolid([1,0,0],"Center",1920,1080,1);
for (var i=0;i<=60;i++) l.position.setValueAtTime(i,[i%2 ? 2260 : 1580,1080]);
c.openInViewer();bg.selected=false;l.selected=true;"ready";
"""


def check(ok, reason):
    if not ok:
        raise AssertionError(reason)


def p95(log):
    """Frame-to-frame intervals in the viewer, not DOM callbacks."""
    runs = []
    for line in log.splitlines():
        if "frame:ms of the first" not in line:
            continue
        data = line.split("frame:ms of the first")[-1].partition(": ")[2]
        frames = [float(ms) for ms in re.findall(r"-?\d+:([\d.]+)", data)]
        if len(frames) < 10:
            continue
        # Apply the same two-second warm-up to both passes.
        elapsed, samples = 0, []
        for ms in frames:
            if elapsed >= 2000:
                samples.append(ms)
            elapsed += ms
        check(len(samples) >= 20, f"Insufficient intervals: {len(samples)}")
        runs.append({"n": len(samples), "p95_ms": sorted(samples)[math.ceil(.95 * len(samples)) - 1]})
    check(len(runs) == 2, f"Expected two 4K sessions: {runs}")
    off, on = runs
    delta = (on["p95_ms"] / off["p95_ms"] - 1) * 100
    return {"off": off, "on": on, "delta_percent": delta, "within_3_percent": delta <= 3}


def instrument():
    """Only before a test build, in a disposable Actions checkout.

    Queue the same floating-panel invocation as the existing menu contribution.
    No input crosses desktop processes. Record the ordinary viewer's intervals
    with sub-ms precision and count panel work at submission, not at JS callbacks.
    """
    def insert(relative, anchor, replacement):
        source = ROOT / relative
        data = source.read_text(encoding="utf-8")
        check(data.count(anchor) == 1, f"outdated fixture in {source.name}")
        source.write_text(data.replace(anchor, replacement), encoding="utf-8")

    insert("apps/bae/src/shell/mod.rs", "self.run_panel_messages(event_loop, drawn);", """
            self.run_panel_messages(event_loop, drawn);
            static OPEN: std::sync::Once = std::sync::Once::new();
            static TEST_PANEL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *TEST_PANEL.get_or_init(|| std::env::var("BAE_PANEL_PROBE").as_deref() == Ok("1"))
                && !OPEN.is_completed() && self.app.resource::<bae_ui_motion::SharedSession>()
                .is_some_and(|s| !s.lock().selected_layers.is_empty()) {
                OPEN.call_once(|| {
                    let id = format!("extension.{}.node-graph",crate::cep::key_of("com.example.node-graph"));
                    self.pending.push(Invocation::with_params(ids::OPEN_PANEL,
                        serde_json::json!({"id":id,"float":[636,453]})));
                    self.request_redraw();
                });
            }
    """)
    insert("crates/bae-ui-motion/src/pace_log.rs", '"{frame}:{ms:.0}"', '"{frame}:{ms:.4}"')
    # Time each worker through wait_idle. LiveFrame.work only records CPU preparation.
    live = "crates/bae-ui-motion/src/live_preview.rs"
    insert(live, "pub work: Duration,", "pub work: Duration, pub probe_engine: Duration,")
    insert(live, "let frame = LiveFrame {", "let mut frame = LiveFrame { probe_engine: Duration::ZERO,")
    insert(live, "shared.cost.record(job.resolution, started.elapsed());", """
            frame.probe_engine = took.elapsed();
            shared.cost.record(job.resolution, started.elapsed());
    """)
    panel = "crates/bae-ui-motion/src/panel_preview.rs"
    insert(panel, "let session = session(resources);", """
        let probe_prepare = Instant::now();
        let session = session(resources);
    """)
    insert(panel, "self.live.submit(LiveJob {", """
        eprintln!("panel submit playing={plays} pixels={} size={:?} at={:?} prepare={:?}",
            self.screen.is_none(),self.spec.resolution(comp.width, comp.height), Instant::now(),
            probe_prepare.elapsed());
        self.live.submit(LiveJob {
    """)
    insert(panel, "self.started = (!frame.newest).then(Instant::now);", """
        eprintln!("panel ready pixels=false size={:?} work={:?} engine={:?} elapsed={:?}",
            frame.size, frame.work, frame.probe_engine, self.started.map(|s| s.elapsed()));
        self.started = (!frame.newest).then(Instant::now);
    """)
    insert(panel, "self.readback = Some(", """
        eprintln!("panel ready pixels=true size={:?} work={:?} engine={:?} elapsed={:?}",
            frame.size, frame.work, frame.probe_engine, self.started.map(|s| s.elapsed()));
        self.readback = Some(
    """)


def main():
    check(os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted",
          "Only for a hosted CI desktop")
    if sys.argv[1:] == ["--instrument"]:
        instrument()
        return
    from seal_ui import Desktop, MAC, wait
    exe, out = (Path(s).resolve() for s in sys.argv[1:])
    out.mkdir(parents=True, exist_ok=False)
    desk = Desktop(exe, out)
    os.environ["HOME"] = str(desk.home)
    os.environ["BAE_PANEL_PROBE"] = "1"
    settings = {"appearance.language": "zh-CN" if desk.zh else "en",
                "updates.check_automatically": False, "updates.install_automatically": False,
                "startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False}
    (desk.home / "config/preferences.json").write_text(json.dumps({
        "kind": "bae-preferences", "version": 1, "data": settings}))
    plugin = desk.home / "plugins" / PLUGIN
    shutil.copytree(ROOT / "plugins/examples/node-graph", plugin)
    with (plugin / "graph.js").open("a", encoding="utf-8") as file:
        file.write("\n;" + (ROOT / "tools/market/panel-probe.js").read_text(encoding="utf-8"))
    report = desk.home / "config/extensions" / (PLUGIN + ".json")
    if MAC:
        from seal_ui import Mac
        desk.app = Mac(exe, out, desk.home, log=LOG)
    else:
        from bae_window import Bae
        desk.app = Bae(str(exe), str(out), log=LOG, home=str(desk.home))
    try:
        wait(desk.app.endpoint, "isolated window", 90)
        time.sleep(2)
        check(desk.js(SCENE) == "ready", "Cannot create the playback scene")
        last = None

        def read():
            nonlocal last
            check(desk.app.process.poll() is None, "Window closed")
            if not report.exists():
                return None
            probe = json.loads(report.read_text(encoding="utf-8")).get("probe", {})
            phase = probe.get("phase")
            if phase != last:
                print("Stage", phase, flush=True)
                last = phase
                (out / "probe.json").write_text(json.dumps(probe, indent=2), encoding="utf-8")
                if phase in ("input", "output", "sample", "on", "failed"):
                    desk.shot(phase)
            if phase == "failed":
                raise AssertionError(probe)
            return probe if phase == "done" else None

        result = wait(read, "graph, readback and playback", 295)
        time.sleep(1)
        log = (out / "bae.txt").read_text(encoding="utf-8", errors="replace")
        result["viewer"] = p95(log)
        result["panel_submissions_during_playback"] = log.count("panel submit playing=true")
        print(json.dumps(result, indent=2))
        (out / "probe.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
        check(result["panel_submissions_during_playback"] > 0, "panel never scheduled during playback")
        check(result["viewer"]["within_3_percent"], result["viewer"])
    except Exception:
        if desk.app.process.poll() is None:
            desk.shot("failure")
        raise
    finally:
        desk.stop()


if __name__ == "__main__":
    main()
