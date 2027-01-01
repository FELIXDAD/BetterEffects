#!/usr/bin/env python3
"""Dispatch market-follow, wait through ghwait and prepare a read-only release review."""
import argparse
import difflib
import hashlib
import io
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import follow

REPO = "FELIXDAD/BetterEffects"
ROOT = Path(__file__).resolve().parents[2]
LIMIT = 64 << 20


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, stdin=subprocess.DEVNULL, text=True, timeout=900)


def dispatch():
    output = run("gh", "workflow", "run", "market-follow.yml", "--repo", REPO, "--ref", "dev")
    match = re.search(r"/actions/runs/([0-9]+)", output)
    if not match:
        raise ValueError("已请求运行。请核对 GitHub 上的编号，使用 --run 编号继续，避免重复触发。")
    return int(match[1])


def snapshots():
    run("git", "fetch", "--quiet", "--no-tags", "origin", "dev", "market-catalog")
    return tuple(run("git", "rev-parse", f"origin/{b}").strip() for b in ("dev", "market-catalog"))


def entries(commit, folder):
    names = run("git", "ls-tree", "--name-only", f"{commit}:{folder}entries")
    found = {}
    for file in names.splitlines():
        if not file.endswith(".json") or not follow.ID.fullmatch(file[:-5]):
            continue
        entry = json.loads(run("git", "show", f"{commit}:{folder}entries/{file}"))
        if entry["id"] != file[:-5]:
            raise ValueError(f"{file} 编号不一致")
        found[entry["id"]] = entry
    return found


def candidates(ours, served, signed, waiting):
    """Include items awaiting review even if an earlier run discovered them."""
    for name, old in ours.items():
        known = signed.get(name, {}).get("versions", [])
        for v in served.get(name, {}).get("versions", []):
            if v not in known and not any(p["version"] == v["version"] for p in old["versions"]):
                yield name, v, False
        if name in waiting:
            yield name, waiting[name], True


def package(repo, version):
    """Download only the listed repository's release asset, never a package-supplied path."""
    asset = version["package"]
    address = asset["url"]
    if not re.fullmatch(r"[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+", repo) or not re.fullmatch(
        rf"https://github\.com/{re.escape(repo)}/releases/download/[A-Za-z0-9._+-]+/[A-Za-z0-9._+-]+\.baeplugin",
        address, re.I
    ):
        raise ValueError("安装包不在登记仓库的 Release 中")
    if not 0 < asset["size"] <= LIMIT:
        raise ValueError("安装包大小超出限制")
    data = subprocess.check_output([
        "curl", "-q", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
        "--proto-redir", "=https", "--max-time", "180", "--max-filesize", str(asset["size"]), address
    ], stdin=subprocess.DEVNULL, timeout=190)
    if len(data) != asset["size"] or hashlib.sha256(data).hexdigest() != asset["sha256"]:
        raise ValueError("安装包大小或 SHA-256 不符")
    return data


def files(data):
    # Never extract a submitted file or pass its name to a local command.
    result = {}
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        items = archive.infolist()
        if len(items) > 4096 or sum(i.file_size for i in items) > LIMIT:
            raise ValueError("包内文件超出限制")
        for item in items:
            if item.is_dir():
                continue
            if item.filename in result or not item.filename.isprintable():
                raise ValueError("包内文件名重复或含控制字符")
            result[item.filename] = archive.read(item)
    return result


def changes(before, after):
    """Display every changed path. Limit line diffs on binary or minified files."""
    old, new = files(before) if before else {}, files(after)
    for name in sorted(old.keys() | new.keys()):
        a, b = old.get(name), new.get(name)
        if a == b:
            continue
        def describe(blob):
            return "-" if blob is None else f"{len(blob)} bytes sha256={hashlib.sha256(blob).hexdigest()}"
        yield f"\n{name}\n- {describe(a)}\n+ {describe(b)}\n"
        if max(len(a or b""), len(b or b"")) > 256 * 1024:
            continue
        try:
            texts = [(blob or b"").decode("utf-8") for blob in (a, b)]
        except UnicodeDecodeError:
            continue
        if any("\x00" in t or t.count("\n") > 5000 for t in texts):
            continue
        lines = [text.splitlines(keepends=True) for text in texts]
        yield from difflib.unified_diff(*lines, fromfile="old/" + name, tofile="new/" + name)


def check(bae, old, release, data):
    """Let BAE rebuild the entry in an empty home. Do not install or open the plug-in."""
    with tempfile.TemporaryDirectory() as work:
        market = Path(work) / "market"
        file = Path(work) / "release.baeplugin"
        file.write_bytes(data)
        follow.write_json(market / "entries" / (old["id"] + ".json"), old)
        code, result = follow.checks.run(bae, Path(work) / "home", "release-entry", str(file),
                                         "--url", release["package"]["url"], "--market", str(market))
        if code:
            raise ValueError("本机清单检查失败")
        made = result["entry"]
        version = next((v for v in made["versions"] if v["version"] == release["version"]), None)
        if made["id"] != old["id"] or not version or any(version.get(k) != release.get(k) for k in
                ("level", "fingerprint", "permissions", "package", "bae", "platforms")):
            raise ValueError("本机复核与远程检查结果不一致")
        code = version["level"] != "content" or bool(version.get("permissions"))
        review = any(old.get(k) != made.get(k) for k in follow.FIXED) or any(
            s.split("/")[0] == "skin" for s in made.get("shelves", []))
        return code, review


def review(options, number):
    dest = options.out / str(number)
    dest.mkdir(parents=True, exist_ok=False)
    publish = [str(options.xtask), "market", "--publish", "--bae", str(options.bae)]
    dev, live = snapshots()
    # The publisher checks that the signed catalog matches this computer's last publication.
    report = run(*publish, "--look")
    (dest / "check.txt").write_text(report, encoding="utf-8")
    if (dev, live) != snapshots():
        raise ValueError("复核期间目录发生变化，请用本次编号重新核对")
    ours = entries(dev, "market/")
    served = entries(live, "")
    signed = json.loads(run("git", "show", f"{live}:catalog.signed").split("\n", 7)[7])
    previous = {e["id"]: e for e in signed["plugins"]}
    waiting = json.loads(run("git", "show", f"{live}:waiting.json"))
    state = json.loads(run("git", "show", f"{live}:state.json"))
    lines = [f"https://github.com/{REPO}/actions/runs/{number}", f"dev {dev}", f"market-catalog {live}"]
    failed = "is not taken:" in report
    count = 0
    for name, version, pending in candidates(ours, served, previous, waiting):
        if not re.fullmatch(r"[0-9A-Za-z.+-]+", version["version"]):
            raise ValueError("版本号不合法")
        item = name + "-" + version["version"]
        old = ours[name]
        try:
            repo = old["follow"]
            data = package(repo, version)
            code, needs_review = check(options.bae, old, version, data)
            if code or needs_review or pending:
                prior = previous.get(name, old)["versions"]
                before = package(repo, prior[0]) if prior else None
                path = dest / (item + ".diff")
                path.write_text("".join(changes(before, data)), encoding="utf-8")
                lines.append(("带代码，逐行复审 " if code else "纯数据，需复审 ") + item + "  " + str(path))
                failed |= not pending
            else:
                count += 1
                lines.append("纯数据，已复核 " + item)
        except (ValueError, KeyError, OSError, subprocess.SubprocessError, zipfile.BadZipFile) as error:
            failed = True
            lines.append(f"未通过 {item}  {error!r}")
    for name in sorted(ours):
        if state.get(name, {}).get("why"):
            lines.append(f"远程未通过 {name}  {state[name]['why']!r}")
        if not ours[name].get("follow") and ours[name].get("repository"):
            lines.append(f"未跟踪 {name}")
    if count and not failed and "there is something to publish" in report:
        lines.extend(["请签名负责人复核以上清单后执行", shlex.join(publish)])
    elif failed:
        lines.append("复核未通过，不生成签名命令。详见 check.txt。")
    else:
        lines.append("本次没有可直接签名的纯数据更新。")
    text = "\n".join(lines) + "\n"
    (dest / "review.txt").write_text(text, encoding="utf-8")
    print(text)
    return int(failed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--xtask", type=Path, required=True, help="Prebuilt trusted xtask executable")
    parser.add_argument("--bae", type=Path, required=True, help="Installed BAE executable")
    parser.add_argument("--ghwait", default="ghwait")
    parser.add_argument("--run", type=int, help="Resume an existing workflow run")
    options = parser.parse_args()
    for key in ("bae", "xtask"):
        path = getattr(options, key).resolve(strict=True)
        setattr(options, key, path)
    options.out = options.out.resolve()
    number = options.run or dispatch()
    print(f"GitHub Actions {number}", flush=True)
    subprocess.run([options.ghwait, str(number)], check=True)
    meta = json.loads(run("gh", "api", f"repos/{REPO}/actions/runs/{number}"))
    if (meta["path"] != ".github/workflows/market-follow.yml" or meta["conclusion"] != "success"
            or meta["head_branch"] != "dev" or meta["head_repository"]["full_name"] != REPO):
        raise ValueError("运行记录不属于本仓库 dev 的市场更新检查")
    return review(options, number)


if __name__ == "__main__":
    sys.exit(main())
