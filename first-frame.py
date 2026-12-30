"""Time the release app's first presented main frame, using the existing bae_frame log."""
from datetime import datetime
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import time

root = Path(os.environ["RUNNER_TEMP"])
report = root / "sizes" / "selected" / "frames"
report.mkdir(parents=True, exist_ok=True)
programs = root / "for-startup"
windows = os.name == "nt"


def launch(name, turn):
    home = root / "isolated" / name
    user = home / "user"
    (user / "Documents").mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, HOME=str(user), BAE_HOME=str(home), NO_COLOR="1")
    exe = programs / name / ("bae.exe" if windows else "bae")
    log = report / f"{name}-{turn}.txt"
    with log.open("wb") as stream:
        started = time.time_ns() / 1e9
        proc = subprocess.Popen([exe, "--log", "info,bae_frame=debug"], env=env, stdout=stream, stderr=subprocess.STDOUT)
        try:
            end = time.monotonic() + 90
            while time.monotonic() < end:
                content = log.read_text(encoding="utf-8", errors="replace")
                file = next((home / "logs").glob(f"*-{proc.pid}.log"), None)
                if file:
                    content += "\n" + file.read_text(encoding="utf-8", errors="replace")
                def first(target):
                    match = re.search(r"(?m)^(\S+?)Z\s+.*?" + target,content)
                    if match:
                        return (datetime.fromisoformat(match[1]+"+00:00").timestamp() - started)*1000
                frame = first("bae_frame:")
                if frame is not None:
                    boot = first("bae_shell::startup:")
                    plugins = first("plugins loaded")
                    if windows and turn==2:
                        try:
                            from PIL import ImageGrab
                            time.sleep(.5)
                            ImageGrab.grab().save(report / f"{name}.png")
                        except Exception as error:
                            print("screenshot",error)
                    return {"start_to_first_frame_ms":frame, "start_to_log_ms":boot, "start_to_plugins_ms":plugins}
                if proc.poll() is not None:
                    break
                time.sleep(.1)
            raise RuntimeError(f"No main frame for {name}, status {proc.poll()}")
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=30)


def main():
    tags = ["base","selected"]
    data = {n: [] for n in tags}
    for turn in range(3):
        for name in (tags if turn % 2 == 0 else tags[::-1]):
            row = launch(name, turn)
            print(name,turn,row,flush=True)
            data[name].append(row)
            (report / "times.json").write_text(json.dumps(data,indent=2))
    for name in tags:
        print(name,{key: statistics.median(v[key] for v in data[name]) for key in data[name][0] if all(v[key] is not None for v in data[name])})


if __name__ == "__main__":
    main()
