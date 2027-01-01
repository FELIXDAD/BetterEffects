"""Unpack and walk a specific Windows ZIP or arm64 Mac DMG on an isolated CI desktop."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import urllib.request
import zipfile

MAC = sys.platform == "darwin"
OLD = ("aarch64-macos.dmg", "9d9fb8ee7c0acdfa372de5c2dd1d4bc3519f5ceae6b0fe57ae35a51e7f1e09b5") if MAC else (
    "x86_64-windows.zip", "42cd8d6b54365643fd9c3b3532e6cef4396d990b363e8c9be1573c63ccf7b298")


def unpack(archive, destination):
    destination.mkdir()
    if MAC:
        mount = destination / "mount"
        mount.mkdir()
        subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, archive], check=True)
        app = destination / "BAE.app"
        try:
            subprocess.run(["ditto", mount / "BAE.app", app], check=True)
        finally:
            subprocess.run(["hdiutil", "detach", mount], check=True)
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
        return app / "Contents/MacOS/bae"
    with zipfile.ZipFile(archive) as package:
        package.extractall(destination)
    exe, = destination.rglob("bae.exe")
    return exe


def earlier(root):
    name = "BAE-0.2.16-" + OLD[0]
    archive = root / name
    urllib.request.urlretrieve("https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.16/" + name, archive)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != OLD[1]:
        raise ValueError(f"{name} did not match the published digest")
    return unpack(archive, root / "old")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--group", type=int, choices=[1, 2, 3])
    parser.add_argument("--menus", choices=["bar", "popup"])
    parser.add_argument("--dialogs", action="store_true")
    parser.add_argument("--trial", action="store_true")
    parser.add_argument("--signed-update", action="store_true",
                        help="After publication, exercise Check for Updates and Restart and Update")
    parser.add_argument("--only", nargs="+")
    args = parser.parse_args()
    if os.getenv("GITHUB_ACTIONS") != "true" or sys.platform not in ("darwin", "win32"):
        parser.error("Use a disposable CI desktop")
    with tempfile.TemporaryDirectory(prefix="release-walk-", dir=Path.cwd(),ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        os.environ.update(HOME=str(root / "user"), BAE_HOME=str(root / "bae"), PYTHONUTF8="1")
        (root / "user/Documents").mkdir(parents=True)
        archive = args.archive.resolve()
        if archive.is_dir():
            archive, = archive.rglob("BAE-*-" + OLD[0])
        print(f"Package {archive.name} sha256={hashlib.sha256(archive.read_bytes()).hexdigest()}", flush=True)
        if MAC:
            helper = root / "seal-ax"
            subprocess.run(["swiftc", Path(__file__).with_name("seal_mac.swift"), "-o", helper], check=True)
            subprocess.run([helper, "resolution", "small" if args.dialogs else "normal"], check=True)
            os.environ["SEAL_AX"] = str(helper)
        exe = unpack(archive, root / "current")
        if args.dialogs:
            if args.group or args.menus or args.only or args.signed_update:
                parser.error("--dialogs needs its own desktop")
            return subprocess.call([sys.executable, "-u", Path(__file__).with_name("seal_dialogs.py"),
                                    exe, args.out])
        if args.menus:
            if MAC or args.group or args.only or args.signed_update:
                parser.error("--menus needs its own Windows desktop")
            return subprocess.call([sys.executable, "-u", Path(__file__).with_name("seal_menus.py"),
                                    exe, args.out, "--lane", args.menus])
        launch = [sys.executable, "-u", Path(__file__).with_name("seal_014.py"), exe, args.out]
        if args.group:
            launch.extend(["--group", str(args.group)])
        if args.trial:
            launch.append("--trial")
        if args.signed_update:
            os.environ["SEAL_SIGNED_UPDATE"] = "1"
        if args.only:
            launch.extend(["--only", *args.only])
        os.environ["SEAL_PACKAGE_ROOT"] = str(root)
        return subprocess.call(launch)


if __name__ == "__main__":
    sys.exit(main())
