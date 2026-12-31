"""Packaged desktop release walk. Only on disposable GitHub runners.

See seal_014.md. One child process per check, so a modal window, dead UIA
server or hung executable cannot stop the remaining checks.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import traceback

# name, group, last required pull request, test title
STEPS = [
    ("icons", 1, 3274, "图标视图"),
    ("expand", 1, 3276, "解开预合成和画面变化提醒"),
    ("svg", 1, 3350, "拖入 SVG"),
    ("gif", 1, 3328, "导出动态 GIF"),
    ("webp", 1, 3328, "导入动态 WebP"),
    ("quick", 2, 3424, "快速搜索六个位置各三次"),
    ("label", 2, 3408, "项目标签菜单"),
    ("width", 2, 3409, "列宽拖动和重开"),
    ("scroll", 2, 3415, "小窗口右键滚到底"),
    ("solid", 2, 3398, "空对象纯色设置"),
    ("position", 2, 3397, "分离位置路径拖动"),
    ("anchor", 2, 3399, "锚点路径拖动"),
    ("floating", 3, 3407, "浮动面板拖出主窗口"),
    ("dark", 3, 3406, "深色右键菜单"),
    ("light", 3, 3406, "浅色右键菜单"),
    ("saving", 3, 3296, "大工程保存期间继续编辑"),
    ("queue", 3, 3395, "删排队合成后保存并重开 AEP"),
    ("extension", 3, 3320, "扩展安装、执行、撤销、卸载"),
    ("upgrade", 3, 3414, "从正式版 0.2.13 更新"),
    ("clear", 1, 3374, "三种清除样式和撤销"),
    ("marker_dark", 1, 3379, "深色标记文字对比度"),
    ("marker_light", 1, 3379, "浅色标记文字对比度"),
    ("blend1080", 1, 3385, "1080 屏高混合模式的 38 项"),
    ("blend768", 1, 3385, "768 屏高混合模式分栏"),
]
NEXT_RELEASE = {"position", "anchor"}
MAC_GAPS = {
    "scroll": "原生菜单的滚动范围由桌面系统管理",
    "blend1080": "Win32 菜单分栏，Mac 使用系统排版",
    "blend768": "Win32 菜单分栏，Mac 使用系统排版",
    "floating": "此修复仅限 Windows 单屏独立窗口",
    "dark": "此修复针对 Win32 原生菜单",
    "light": "此修复针对 Win32 原生菜单",
}
PLATFORM = "mac" if sys.platform == "darwin" else "win"


def record(path, **fields):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(fields, ensure_ascii=False, indent=2), encoding="utf-8")
    temp.replace(path)


def child(args):
    from seal_cases import Walk
    step = args.step
    walk = Walk(args.exe, args.out)
    ok, detail = False, ""
    try:
        detail = getattr(walk, step)()
        if not walk.started or not detail:
            raise RuntimeError("no before picture or no readback")
        ok = True
    except Exception as error:
        detail = f"{type(error).__name__}: {error}"
        traceback.print_exc()
    finally:
        try:
            walk.shot("after")
        except Exception as error:
            detail += f" | capture: {error}"
            ok = False
        walk.stop()
    record(args.out / (walk.prefix + "readback.json"), ok=ok, detail=detail)


def resolution(width, height):
    subprocess.run(["powershell", "-NoProfile", "-Command",
                    f"Set-DisplayResolution -Width {width} -Height {height} -Force -ErrorAction Stop"],
                   timeout=15, check=True)


BILINGUAL = {"clear", "blend768", "blend1080"}


def run_step(args, folder, step, seconds):
    if PLATFORM != "win" or step not in BILINGUAL:
        return run_language(args, folder, step, seconds, "en")
    states = []
    end = time.monotonic() + seconds
    for language in ("en", "zh"):
        try:
            state, detail = run_language(args, folder, step, max(1, int(end - time.monotonic())), language)
        except Exception as error:
            traceback.print_exc()
            state, detail = "失败", str(error)
        states.append((state, f"{language} {state} {detail}"))
    return ("通过" if all(state == "通过" for state, _ in states) else "失败"), " / ".join(d for _, d in states)


def run_language(args, folder, step, seconds, language):
    from PIL import ImageGrab
    prefix = "" if language == "en" else language + "-"
    with (folder / "walk.log").open("a", encoding="utf-8") as log:
        print("Language", language, file=log, flush=True)
        proc = subprocess.Popen([sys.executable, "-u", __file__, str(args.exe), str(folder), "--step", step],
                                stdout=log, stderr=subprocess.STDOUT, start_new_session=PLATFORM == "mac",
                                env={**os.environ, "SEAL_LANG": language})
        try:
            code = proc.wait(timeout=seconds)
        except subprocess.TimeoutExpired:
            try:
                ImageGrab.grab().save(folder / (prefix + "timeout.png"))
            finally:
                if PLATFORM == "win":
                    subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], timeout=15, check=False)
                else:
                    import signal
                    os.killpg(proc.pid, signal.SIGKILL)
                proc.wait(timeout=15)
            return "失败", f"超过 {seconds} 秒，最后一步见 walk.log"
    if code:
        return "失败", f"测试进程退出 {code}，见 walk.log"
    reply = json.loads((folder / (prefix + "readback.json")).read_text(encoding="utf-8"))
    absent = [name for name in ("before", "after") if not (folder / (prefix + name + ".png")).is_file()]
    if absent:
        return "失败", f"{reply['detail']}，缺图 {absent}"
    return ("通过" if reply["ok"] else "失败"), reply["detail"]


def report(root, complete=False):
    rows = []
    for path in root.rglob("step.json"):
        row = json.loads(path.read_text(encoding="utf-8"))
        row["path"] = path.parent.relative_to(root).as_posix()
        rows.append(row)
    if not rows:
        raise ValueError(f"No results in {root}")
    versions = sorted({r["rev"] for r in rows})
    lines = ["# BAE 0.2.14 正式包走查", "", "版本 " + "、".join(versions), ""]
    invalid = []
    for system in ("win", "mac"):
        part = [r for r in rows if r["platform"] == system]
        if complete:
            for number, (step, _, _, _) in enumerate(STEPS, 1):
                matches = [r for r in part if r["number"] == number]
                if len(matches) != 1:
                    invalid.append(f"{system} {step} 收到 {len(matches)} 份结果")
                    continue
                row = matches[0]
                required = "0.2.15" if step in NEXT_RELEASE else (
                    "不适用" if system == "mac" and step in MAC_GAPS else "通过")
                if row["state"] != required:
                    invalid.append(f"{system} {step} {row['state']}")
                if required == "通过":
                    prefixes = ("", "zh-") if system == "win" and step in BILINGUAL else ("",)
                    for prefix in prefixes:
                        for file in ("before.png", "after.png", "readback.json"):
                            if not (root / row["path"] / (prefix + file)).is_file():
                                invalid.append(f"{system} {step} 缺 {prefix + file}")
        if part:
            counts = "，".join(f"{key} {sum(r['state'] == key for r in part)}"
                               for key in ("通过", "失败", "待收", "0.2.15", "不适用"))
            lines.extend([f"- {system} {counts}"])
    paths = [(n, pr) for n, (step, _, pr, _) in enumerate(STEPS, 1) if step in NEXT_RELEASE]
    for n, pr in paths:
        group = [r for r in rows if r["number"] == n]
        if group:
            lines.append(f"- 下版 #{pr} {group[0]['title']}　" +
                         "，".join(sorted(f"{r['platform']} {r['state']}" for r in group)))
    if complete and len(versions) != 1:
        invalid.append("两个平台或分组的版本不一致")
    if invalid:
        lines.extend(["", "封口检查未通过。", "", *["- " + reason for reason in invalid]])
    lines.extend(["", "|平台|序号|检查|结果|秒|实际读回|证据|", "|---|---:|---|---|---:|---|---|"])
    for row in sorted(rows, key=lambda r: (r["platform"] != "win", r["number"])):
        folder = row["path"]
        links = " ".join(f"[{f.name}]({folder}/{f.name})" for f in sorted((root / folder).iterdir())
                         if f.suffix == ".png" or f.name == "walk.log" or f.name.endswith("readback.json"))
        detail = str(row["detail"]).replace("|", " / ").replace("\n", " ")[:480]
        lines.append("|{platform}|{number}|{title}|{state}|{seconds}|".format(**row) + detail + "|" + links + "|")
    (root / "result.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return len(invalid) if complete else sum(row["state"] == "失败" for row in rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path, help="Packaged executable, or '-' for reporting")
    parser.add_argument("out", type=Path)
    parser.add_argument("--group", choices=[1, 2, 3], type=int)
    parser.add_argument("--step", choices=[s[0] for s in STEPS], help=argparse.SUPPRESS)
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--complete", action="store_true", help="Require both platforms, one result per check and evidence")
    parser.add_argument("--trial", action="store_true", help="Mark unmerged PRs pending")
    parser.add_argument("--only", nargs="+", choices=[s[0] for s in STEPS])
    args = parser.parse_args()
    args.out = args.out.resolve()
    if args.report:
        return bool(report(args.out, args.complete))
    if args.complete:
        parser.error("--complete requires --report")
    if os.getenv("GITHUB_ACTIONS") != "true" or sys.platform not in ("darwin", "win32"):
        parser.error("Use an isolated Windows or macOS GitHub runner")
    args.exe = args.exe.resolve(strict=True)
    if args.step:
        return child(args)
    if args.trial:
        os.environ["SEAL_TRIAL"] = "1"
    start = time.monotonic()
    rev = os.environ.get("SEAL_REV", "HEAD")
    history = subprocess.check_output(["git", "log", "-n", "1500", "--format=%s", rev],
                                      encoding="utf-8", errors="replace") if args.trial else ""
    for number, (step, group, pr, title) in enumerate(STEPS, 1):
        if (args.group and group != args.group) or (args.only and step not in args.only):
            continue
        folder = args.out / f"{number:02}_{step}"
        folder.mkdir(parents=True, exist_ok=False)
        then = time.monotonic()
        try:
            if step in NEXT_RELEASE:
                state, detail = "0.2.15", f"#{pr} 随下版走查"
            elif PLATFORM == "mac" and step in MAC_GAPS:
                state, detail = "不适用", MAC_GAPS[step]
            elif args.trial and not re.search(rf"\(#{pr}[:)]", history):
                state, detail = "待收", f"#{pr}"
            else:
                limit = min(650 if step == "extension" else 480 if step in ("quick", "saving", "upgrade", *BILINGUAL) else 280, int(start + 2100 - then))
                if limit < 25:
                    raise TimeoutError("本组已接近 40 分钟，不再启动新窗口")
                if step == "blend768":
                    try:
                        resolution(1366, 768)
                        state, detail = run_step(args, folder, step, limit)
                    finally:
                        resolution(1920, 1080)
                else:
                    state, detail = run_step(args, folder, step, limit)
        except Exception as error:
            traceback.print_exc()
            state, detail = "失败", str(error)
        took = round(time.monotonic() - then, 1)
        record(folder / "step.json", platform=PLATFORM, number=number, title=title, state=state,
               detail=detail, seconds=took, rev=rev[:12])
        print(f"{number} {title} {state} {detail} ({took}s)", flush=True)
        report(args.out)
    return bool(report(args.out))


if __name__ == "__main__":
    sys.exit(main())
