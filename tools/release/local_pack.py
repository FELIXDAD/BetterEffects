#!/usr/bin/env python3
"""Build a pinned Mac/Linux candidate and record packages on each build host."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import signal
import subprocess as sp
import sys
import tarfile
import tempfile
import time
import zipfile

ARM = "aarch64-apple-darwin"
INTEL = "x86_64-apple-darwin"
LINUX = "x86_64-unknown-linux-gnu"
MIB = 1 << 20
GIB = 1 << 30
MAC_SDK = "26.5"


def require(test, message):
    if not test:
        raise ValueError(message)


def resolve_modes(mode):
    return {"arm": [ARM], "intel": [INTEL], "mac": [ARM, INTEL], "linux": [LINUX],
            "all": [ARM, INTEL, LINUX]}[mode]


def filenames(version):
    return [f"BAE-{version}-{suffix}" for suffix in (
        "aarch64-macos.dmg", "x86_64-macos.dmg", "x86_64-linux.tar.gz",
        "x86_64-linux.AppImage", "x86_64-windows.zip")]


def app_limit(version, name):
    # The larger Mac and Windows budgets are specific to these two releases.
    limits = (44, 53, 60, 60, 53) if version in ("0.2.18", "0.2.19") else (42, 50, 60, 60, 52)
    return limits[filenames(version).index(name)] * MIB


def build_commands(target):
    linux = target == LINUX
    base = ["cargo", "zigbuild" if linux else "build", "--locked", "--release",
            "--target", target + (".2.35" if linux else "")]
    libraries = base + ["-j2", "--lib", "-p", "bae-shell"]
    binaries = base + ["-j1", "-p", "bae"]
    if linux:
        # Only the final Rust program needs the ICF option from apps/bae/build.rs.
        linker = Path(__file__).resolve().with_name("linux-linker.sh")
        binaries = ["cargo-zigbuild", "rustc", *binaries[2:], "--bin", "bae", "--", f"-Clinker={linker}"]
    else:
        libraries += ["-p", "bae-aex-host"]
        binaries += ["-p", "bae-aex-runner"]
    return libraries, binaries


def checked(*cmd, env=None):
    return sp.check_output(cmd, text=True, stderr=sp.STDOUT, env=env).strip()


def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(MIB), b""):
            h.update(chunk)
    return h.hexdigest()


def bundle_number(epoch):
    t = time.gmtime(epoch)
    return f"{t.tm_year}.{100*t.tm_mon+t.tm_mday}.{100*t.tm_hour+t.tm_min}"


def find_runner(folder):
    choices = [folder / "bae-aex-runner", folder / "bae-aex-runner.app/Contents/MacOS/bae-aex-runner"]
    matches = [p for p in choices if p.is_file()]
    require(len(matches) == 1, "expected exactly one Mac runner")
    return matches[0]


def check_slice(arch, signature, target):
    expected, page = ("arm64", 16384) if target == ARM else ("x86_64", 4096)
    require(arch == expected, f"expected {expected}, got {arch}")
    require(f"Page size={page}" in signature.splitlines(), f"expected a {page}-byte signing page")


def mac_sdk():
    # AppKit uses the linked SDK, even when the deployment target stays the same.
    sdk = Path(checked("xcrun", "--sdk", "macosx" + MAC_SDK, "--show-sdk-path"))
    settings = plistlib.loads((sdk / "SDKSettings.plist").read_bytes())
    require(sdk.is_absolute() and settings.get("Version") == MAC_SDK, f"need macOS SDK {MAC_SDK}")
    return sdk


def check_sdk(binary, commands):
    versions = re.findall(r"(?m)^[ \t]*sdk[ \t]+(\S+)[ \t]*$", commands)
    require("LC_BUILD_VERSION" in commands and versions == [MAC_SDK],
            f"{binary}: expected SDK {MAC_SDK}, found {versions}")
    return versions[0]


def link_mode(target, override):
    return override or ("weak" if target == ARM else "lazy")


def linux_facts(report):
    require("Arch: x86_64" in report.splitlines(), "wrong ELF architecture")
    versions = re.findall(r"\bGLIBC_(\d+(?:\.\d+)+)", report)
    require(versions and "GLIBC_PRIVATE" not in report, "missing or private glibc ABI")
    version = max(tuple(map(int, v.split("."))) for v in versions)
    require(version <= (2, 35), f"glibc version above 2.35: {version}")
    match = re.search(r"NeededLibraries \[(.*?)\]", report, re.S)
    libs = sorted(match[1].split()) if match else []
    require("libc.so.6" in libs and not any(lib.startswith(("libav", "libsw")) for lib in libs),
            f"unexpected Linux dependencies: {libs}")
    return {"glibc": ".".join(map(str, version)), "needed": libs}


def guard(group, root, stop_files):
    require(shutil.disk_usage(root).free >= 9 * GIB, "less than 9 GiB free")
    require(not any(f.exists() for f in stop_files), "another job has requested a hold")
    pressure = int(checked("sysctl", "-n", "kern.memorystatus_vm_pressure_level"))
    if pressure == 2:
        print(time.strftime("%FT%TZ", time.gmtime()), "macOS memory pressure warning", flush=True)
    require(pressure in (1, 2), f"macOS memory pressure critical or unknown: {pressure}")
    if group is None:
        return 0
    rows = checked("ps", "-axo", "pgid=,rss=").splitlines()
    rss = sum(int(size) * 1024 for pgid, size in map(str.split, rows) if pgid == str(group))
    return rss


def on_termination(signum, _frame):
    # Unwind run() so its process group cannot be left linking in the background.
    raise SystemExit(128 + signum)


def check_space(target, cold_free):
    base = Path("target") / target / "release"
    warm = (base / "bae").is_file() or any(base.glob("libbae_*.rlib"))
    need = 12 if warm else cold_free
    require(shutil.disk_usage(".").free >= need * GIB, f"need {need} GiB free before {target}")


def run(cmd, env, stops):
    print("+", *cmd, flush=True)
    guard(None, Path.cwd(), stops)
    start, peak, minimum = time.monotonic(), 0, shutil.disk_usage(".").free
    p = sp.Popen(cmd, start_new_session=True, env=env, stdin=sp.DEVNULL)
    try:
        while p.poll() is None:
            minimum = min(minimum, shutil.disk_usage(".").free)
            peak = max(peak, guard(p.pid, Path.cwd(), stops))
            try:
                p.wait(timeout=1)
            except sp.TimeoutExpired:
                continue
        if p.returncode:
            raise sp.CalledProcessError(p.returncode, cmd)
    finally:
        if p.poll() is None:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(p.pid, signal.SIGKILL)
            p.wait()
        print(f"elapsed={time.monotonic()-start:.1f}s peak_rss_bytes={peak} min_free_bytes={minimum}", flush=True)


def check_bindings(report, mode):
    late = [line for line in report.splitlines() if " came with macOS " in line]
    for line in late:
        require(mode == "lazy" and re.fullmatch(
            r"(?:bae|bae-aex-runner): AudioHardwareDestroyProcessTap came with macOS 14\.2: needed when it is called",
            line), f"unexpected late macOS import: {line}")


def inspect_mac(dmg, target, version, epoch, symbols, commit, mode, env):
    checked("hdiutil", "verify", "-quiet", dmg)
    with tempfile.TemporaryDirectory() as temp:
        mount = Path(temp) / "volume"
        mount.mkdir()
        checked("hdiutil", "attach", "-readonly", "-quiet", "-nobrowse", "-noautoopen",
                "-mountpoint", mount, dmg)
        try:
            app = Path(temp) / "BAE.app"
            checked("ditto", mount / "BAE.app", app)
        finally:
            checked("hdiutil", "detach", "-quiet", mount)
        checked("codesign", "--verify", "--deep", "--strict", app)
        folder = app / "Contents/MacOS"
        bins = [folder / "bae", find_runner(folder)]
        metrics = {}
        for binary in bins:
            if binary == bins[0] or binary.parent != folder:
                info = plistlib.loads((binary.parent.parent / "Info.plist").read_bytes())
                require(info["LSMinimumSystemVersion"] == "12.0" and
                        info["CFBundleShortVersionString"] == re.split("[-+]", version)[0] and
                        info["CFBundleVersion"] == bundle_number(epoch), f"wrong plist for {binary.name}")
            check_slice(checked("lipo", "-archs", binary), checked("codesign", "-dvvvv", binary), target)
            binary_id = checked("dwarfdump", "--uuid", binary).split()[1]
            dsym = symbols / (binary.name + ".dSYM")
            require(binary_id == checked("dwarfdump", "--uuid", dsym).split()[1], f"wrong {dsym}")
            metrics[binary.name] = {"bytes": binary.stat().st_size, "uuid": binary_id, "sha256": sha(binary)}
            commands = checked("otool", "-l", binary)
            metrics[binary.name]["sdk"] = check_sdk(binary.name, commands)
            expected = "LC_DYLD_INFO_ONLY" if mode == "lazy" else "LC_DYLD_CHAINED_FIXUPS"
            require(expected in commands, f"wrong fixup format in {binary.name}")
            fixups = checked("dyld_info", "-fixups", binary)
            taps = [line.strip() for line in fixups.splitlines() if "/_AudioHardwareDestroyProcessTap" in line]
            for tap in taps:
                require("[weak-import]" in tap or (mode == "lazy" and "lazy-bind" in tap),
                        f"strong CoreAudio import in {binary.name}: {tap}")
            metrics[binary.name].update(fixup_format=expected, process_tap=taps)
        for binary in bins:
            data = binary.read_bytes()
            require(str(Path.home()).encode() not in data, "local user path in a Mac program")
            if binary == bins[0]:
                require(commit.encode() in data, "Mac commit missing")
        report = checked(sys.executable, "-B", "tools/ci/oldest_macos.py", app, env=env)
        print(report, flush=True)
        check_bindings(report, mode)
        print(checked(sys.executable, "-B", "tools/ci/system_libraries.py", *bins), flush=True)
        require(metrics["bae"]["bytes"] <= app_limit(version, dmg.name), "Mac executable over budget")
        metrics["app_bytes"] = sum(f.stat().st_size for f in app.rglob("*") if f.is_file() and not f.is_symlink())
        metrics["app_budget_bytes"] = (44 if target == ARM else 52) * MIB
        return metrics


def check_linux_packages(files, original):
    with tarfile.open(files[0], "r:gz") as archive:
        programs = [p for p in archive if p.name == files[0].name.removesuffix(".tar.gz") + "/bae"]
        require(len(programs) == 1 and programs[0].isfile(), "wrong Linux tar layout")
        with archive.extractfile(programs[0]) as f:
            require(hashlib.sha256(f.read()).hexdigest() == sha(original), "different tar binary")
    # Read the SquashFS data only after xtask has checked the pinned AppImage runtime.
    with tempfile.TemporaryDirectory() as temp:
        appdir = Path(temp) / "AppDir"
        checked("unsquashfs", "-processors", "2", "-offset", "944632", "-d", appdir, files[1], "bae")
        require(sha(appdir / "bae") == sha(original), "different AppImage binary")


def linux_env(env, sysroot, rust_sysroot=None):
    require(sysroot and sysroot.is_dir(), "provide an extracted Jammy amd64 sysroot")
    libs = [sysroot / p for p in ("usr/lib/x86_64-linux-gnu", "lib/x86_64-linux-gnu")]
    search = [p / "pkgconfig" for p in libs] + [sysroot / "usr/share/pkgconfig"]
    # Set only target-specific variables; build scripts for the Mac still see the host.
    suffix = "_" + LINUX.replace("-", "_")
    for var, value in {"ALLOW_CROSS": "1", "PATH": "", "LIBDIR": os.pathsep.join(map(str, search)),
                       "SYSROOT_DIR": str(sysroot)}.items():
        env["PKG_CONFIG_" + var + suffix] = value
    for name in ("alsa", "libudev", "wayland-client", "xkbcommon", "fontconfig"):
        require(any((folder / f"{name}.pc").is_file() for folder in search), f"missing {name}.pc")
    env["CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"] = " ".join(
        ["-Lnative=" + str(p) for p in libs] + [f"--remap-path-prefix={Path.cwd()}=/bae",
                                              f"--remap-path-prefix={Path.home()}=/home"])
    if rust_sysroot:
        libdir = rust_sysroot / "lib/rustlib" / LINUX / "lib"
        require(any(libdir.glob("libstd-*.rlib")), "no Linux std in the supplied Rust sysroot")
        env["CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"] += f" --sysroot={rust_sysroot}"
    env["COPYFILE_DISABLE"] = "1"
    env["ZIG_GLOBAL_CACHE_DIR"] = str(Path.cwd() / "target/zig-cache")
    env["ZIG_LOCAL_CACHE_DIR"] = str(Path.cwd() / "target/zig-local")
    for command in ("zig", "cargo-zigbuild", "gtar", "pkg-config", "mksquashfs", "unsquashfs"):
        require(shutil.which(command, path=env["PATH"]), f"missing {command}")


def pack_target(args, target, tool, version, epoch):
    out, env = args.out, os.environ.copy()
    base = Path("target") / target / "release"
    guard(None, Path.cwd(), args.stop_file)
    linux = target == LINUX
    if linux:
        linux_env(env, args.sysroot, args.rust_sysroot)
        lld = Path(checked("rustc", "--print", "sysroot")) / f"lib/rustlib/{ARM}/bin/gcc-ld/ld.lld"
        require(lld.is_file(), "Rust LLD is missing")
        require((args.sysroot / "usr/lib/x86_64-linux-gnu/Scrt1.o").is_file(), "missing Jammy libc6-dev")
        env.update(BAE_LINUX_SYSROOT=str(args.sysroot), BAE_LINUX_LLD=str(lld))
    else:
        # Pin the SDK in the flags as well, so switching SDKs invalidates Cargo's cache.
        sdk = mac_sdk()
        env["SDKROOT"] = str(sdk)
        mode = link_mode(target, args.mac_link)
        env["MACOSX_DEPLOYMENT_TARGET"] = "11.0" if mode == "lazy" else "12.0"
        env["RUSTFLAGS"] = (f"--remap-path-prefix={Path.home()}/.cargo=/cargo "
                            f"--remap-path-prefix={Path.cwd()}=/bae --remap-path-prefix={Path.home()}=/home "
                            f"-Clink-arg=-isysroot{sdk}")
        if mode == "weak":
            env["RUSTFLAGS"] += " -Clink-arg=-Wl,-weak_framework,CoreAudio"
    symbols = out / "symbols" / target
    require(not symbols.exists(), f"refusing to overwrite {symbols}")
    begin = time.monotonic()
    for cmd in build_commands(target):
        run(cmd, env, args.stop_file)
    original = base / "bae"
    require(args.sha.encode() in original.read_bytes(), "binary commit mismatch")
    if not linux:
        for binary in (original, base / "bae-aex-runner"):
            check_sdk(binary.name, checked("otool", "-l", binary))
    symbols.mkdir(parents=True, exist_ok=False)
    run([tool, "size", "--target", target, "--no-build", "--no-breakdown", "--json",
         symbols / "size.json"], env, args.stop_file)
    package_files(args, target, tool, version, epoch, env, begin)


def package_files(args, target, tool, version, epoch, env, begin):
    out = args.out
    symbols = out / "symbols" / target
    base = Path("target") / target / "release"
    original = base / "bae"
    linux = target == LINUX
    run([tool, "dist", "--target", target, "--no-build", "--official"], env, args.stop_file)
    names = filenames(version)
    dist = Path(env["CARGO_TARGET_DIR"]) / "dist"
    if linux:
        files = [dist / n for n in names[2:4]]
        stage = dist / names[2].removesuffix(".tar.gz")
        require(sha(stage / "bae") == sha(original), "staged Linux binary differs")
        readobj = Path(checked("rustc", "--print", "sysroot")) / f"lib/rustlib/{ARM}/bin/llvm-readobj"
        report = checked(readobj, "--file-headers", "--needed-libs", "--version-info", original)
        facts = linux_facts(report)
        facts["bae"] = {"bytes": original.stat().st_size, "sha256": sha(original)}
        require(original.stat().st_size <= app_limit(version, files[0].name), "Linux executable over budget")
        dwp = base / "bae.dwp"
        require(dwp.is_file() and dwp.stat().st_size, "missing Linux debug information")
        shutil.copy2(dwp, symbols / dwp.name)
        facts["dwp_sha256"] = sha(dwp)
        require(sha(symbols / dwp.name) == facts["dwp_sha256"], "Linux symbols changed during copy")
        run([sys.executable, "-B", "tools/linux/check_payload.py", stage], env, args.stop_file)
        run(["bash", "tools/linux/appimage.sh", stage], env, args.stop_file)
    else:
        files = [dist / names[0 if target == ARM else 1]]
        for name in ("bae", "bae-aex-runner"):
            shutil.copytree(base / (name + ".dSYM"), symbols / (name + ".dSYM"))
        facts = inspect_mac(files[0], target, version, epoch, symbols, args.sha,
                            link_mode(target, args.mac_link), env)
    run([tool, "list", "--check", *files], env, args.stop_file)
    if linux:
        check_linux_packages(files, original)
    for file in files:
        dest = out / file.name
        with file.open("rb") as src, dest.open("xb") as dst:
            shutil.copyfileobj(src, dst)
        shutil.copymode(file, dest)
        require(sha(dest) == sha(file), f"copy changed {file.name}")
    receipt(out, target, args.sha, [out / f.name for f in files], facts, time.monotonic()-begin)


def receipt(folder, target, commit, files, facts, seconds):
    packages = {p.name: {"bytes": p.stat().st_size, "sha256": sha(p)} for p in files}
    data = dict(commit=commit, target=target, packages=packages, facts=facts, seconds=round(seconds, 2),
                rustc=checked("rustc", "-V"))
    with (folder / f"{target}.json").open("x") as f:
        json.dump(data, f, indent=2)
    print(json.dumps(data), flush=True)


def check_packages(folder, expected):
    packages = [f for f in folder.iterdir() if f.name.endswith((".dmg", ".zip", ".AppImage", ".tar.gz"))]
    require(all(p.is_file() and not p.is_symlink() for p in packages), "non-file package")
    require(sorted(p.name for p in packages) == sorted(expected), "unexpected package names")


def save_manifest(folder, commit, version, machine, rustc, entries):
    require(re.fullmatch(r"[a-f0-9]{40}", commit) and re.fullmatch(r"\d+\.\d+\.\d+", version),
            "release version and full commit required")
    require(rustc.startswith("rustc 1.100.1 "), "wrong release compiler")
    for entry in entries:
        require(0 < entry["app_bytes"] <= app_limit(version, entry["name"]),
                f"executable over budget or empty in {entry['name']}")
    manifest = dict(version=version, commit=commit, machine=machine, rustc=rustc, packages=entries)
    with (folder / f"packages-{machine}.json").open("x", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")


def windows_manifest(folder, commit, version):
    """Run on the build host after the supervised dist and xtask list checks."""
    name = filenames(version)[4]
    check_packages(folder, [name])
    path = folder / name
    with zipfile.ZipFile(path) as z:
        files = [member.filename for member in z.infolist() if not member.is_dir()]
        listing = json.loads(z.read("files.json"))
        require(listing["official"] is True and len(files) == len(set(files)) and
                set(files) == set(listing["files"]) | {"files.json"} and
                {"bae.exe", "bae-aex-runner.exe"} <= set(files), "wrong Windows ZIP contents")
        for entry, digest in listing["files"].items():
            contents = z.read(entry)
            require(hashlib.sha256(contents).hexdigest()[:16] == digest, f"ZIP mismatch: {entry}")
        main = z.read("bae.exe")
        require(len(main) <= app_limit(version, name) and commit.encode() in main, "wrong Windows executable")
    info = dict(name=name, bytes=path.stat().st_size, sha256=sha(path), app_bytes=len(main),
                app_sha256=hashlib.sha256(main).hexdigest())
    save_manifest(folder, commit, version, "win-5090", checked("rustc", "-V"), [info])


def write_manifest(folder, commit, version):
    entries = []
    rustc = checked("rustc", "-V")
    names = filenames(version)
    check_packages(folder, names if (folder / names[4]).exists() else names[:4])
    for target, expected in ((ARM, names[:1]), (INTEL, names[1:2]), (LINUX, names[2:4])):
        data = json.loads((folder / f"{target}.json").read_text())
        require(data["commit"] == commit and data["target"] == target and data["rustc"] == rustc,
                f"wrong receipt for {target}")
        require(sorted(data["packages"]) == sorted(expected), f"wrong packages for {target}")
        if target != LINUX:
            for name in ("bae", "bae-aex-runner"):
                require(data["facts"][name].get("sdk") == MAC_SDK, f"{target} {name}: wrong SDK")
        for name in expected:
            file = folder / name
            info = data["packages"][name]
            require(file.stat().st_size == info["bytes"] and sha(file) == info["sha256"],
                    f"package changed: {name}")
            app = data["facts"]["bae"]
            entries.append(dict(name=name, bytes=info["bytes"], sha256=info["sha256"],
                                app_bytes=app["bytes"], app_sha256=app["sha256"]))
    save_manifest(folder, commit, version, "mac-m6", rustc, entries)


def archive_receipts(folder):
    """Keep local timing and symbol reports out of the release team's input."""
    state = folder.parent / ".receipts" / folder.name
    inputs = [folder / n for n in ("commit", "epoch", *(f"{t}.json" for t in (ARM, INTEL, LINUX)))]
    require(all(p.is_file() and not p.is_symlink() for p in inputs), "missing local receipts")
    require(not state.parent.is_symlink(), "invalid receipt directory")
    state.mkdir(parents=True, exist_ok=False)
    for path in inputs:
        path.rename(state / path.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=["plan", "arm", "intel", "mac", "linux", "all",
                                          "manifest", "windows-manifest"])
    parser.add_argument("--tree", required=True, type=Path, help="dedicated detached worktree")
    parser.add_argument("--sha", required=True, help="full local commit ID")
    parser.add_argument("--out", required=True, type=Path, help="private candidate directory")
    parser.add_argument("--sysroot", type=Path, help="unpacked Ubuntu 22.04 amd64 development packages")
    parser.add_argument("--rust-sysroot", type=Path, help="optional unpacked Rust Linux std component")
    parser.add_argument("--mac-link", choices=("lazy", "weak"), help="override Mac link mode for comparisons")
    parser.add_argument("--cold-free-gib", type=int, choices=(15, 16), default=16)
    parser.add_argument("--stop-file", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.stop_file = [p.resolve() for p in args.stop_file]
    for key in ("tree", "out", "sysroot", "rust_sysroot"):
        if getattr(args, key):
            setattr(args, key, getattr(args, key).resolve())
    require(re.fullmatch("[0-9a-f]{40}", args.sha), "a full commit ID is required")
    os.chdir(args.tree)
    require(Path(checked("git", "rev-parse", "--show-toplevel")).resolve() == args.tree,
            "not a worktree root")
    require(checked("git", "rev-parse", args.sha+"^{commit}") == args.sha, "unknown commit")
    manifest = checked("git", "show", args.sha+":Cargo.toml")
    version = re.search(r'(?m)^version\s*=\s*"([^"]+)"', manifest)[1]
    require(re.fullmatch(r"\d+\.\d+\.\d+", version), "expected a release version")
    if args.phase == "plan":
        print(version, args.sha, *filenames(version), sep="\n")
        for target in resolve_modes("all"):
            for cmd in build_commands(target):
                print(" ".join(cmd))
        return
    if args.phase == "windows-manifest":
        require(sys.platform == "win32" and checked("git", "rev-parse", "HEAD") == args.sha and
                not checked("git", "status", "--porcelain"),
                "use the pinned Windows build tree")
        windows_manifest(args.out, args.sha, version)
        return
    require(sys.platform == "darwin" and os.uname().machine == "arm64", "Apple Silicon host required")
    import fcntl
    require(not checked("git", "branch", "--show-current") and not checked("git", "status", "--porcelain"),
            "use an idle, clean detached worktree")
    require(not set(os.environ).intersection(("BAE_UPDATE_KEY", "BAE_UPDATE_RELEASES", "GITHUB_ACTIONS")),
            "local release environment required")
    signal.signal(signal.SIGTERM, on_termination)
    require(not Path("target").is_symlink(), "private target directory required")
    Path("target").mkdir(exist_ok=True)
    with Path("target/local-pack.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        for key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_TARGET", "RUSTC_WRAPPER",
                    "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_BUILD_DIR", "RUSTC"):
            os.environ.pop(key, None)
        os.environ.update(CARGO_TARGET_DIR=str(args.tree / "target"), CARGO_INCREMENTAL="0",
                          RUSTUP_AUTO_INSTALL="0", BAE_BUILD_SHA=args.sha, CARGO_BUILD_JOBS="2")
        build = args.phase != "manifest"
        if build:
            targets = resolve_modes(args.phase)
            check_space(targets[0], args.cold_free_gib)
            guard(None, args.tree, args.stop_file)
            if checked("git", "rev-parse", "HEAD") != args.sha:
                checked("git", "switch", "--detach", args.sha)
        require(checked("git", "rev-parse", "HEAD") == args.sha, "wrong local checkout")
        local = Path("target/debug/xtask")
        tool = args.out / "tool/xtask"
        if build:
            require(checked("rustc", "-V").startswith("rustc 1.100.1 "), "wrong Rust patch")
            run(["cargo", "build", "--locked", "-p", "xtask", "-j2"], os.environ.copy(), args.stop_file)
            if not tool.exists():
                args.out.mkdir(exist_ok=True, parents=True)
                if (args.out / "commit").exists():
                    require((args.out / "commit").read_text().strip() == args.sha, "candidate commit mismatch")
                else:
                    (args.out / "commit").write_text(args.sha+"\n")
                tool.parent.mkdir()
                shutil.copy2(local, tool)
                (tool.parent / "commit").write_text(args.sha+"\n")
                (args.out / "epoch").write_text(str(int(time.time())))
        require((args.out / "commit").read_text().strip() == args.sha and
                (tool.parent / "commit").read_text().strip() == args.sha and sha(tool) == sha(local),
                "candidate/tool mismatch")
        keys = re.findall(rb"[0-9a-f]{64}", Path("crates/bae-update/src/keys.rs").read_bytes())
        binary = tool.read_bytes()
        require(keys and all(k in binary for k in keys), "wrong signing tool public keys")
        checked(tool, "help")
        epoch = int((args.out / "epoch").read_text())
        os.environ["SOURCE_DATE_EPOCH"] = str(epoch)
        if build:
            for i, target in enumerate(targets):
                if i:
                    check_space(target, args.cold_free_gib)
                pack_target(args, target, tool, version, epoch)
        if args.phase in ("all", "manifest"):
            write_manifest(args.out, args.sha, version)
            archive_receipts(args.out)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, zipfile.BadZipFile, sp.CalledProcessError) as err:
        if isinstance(err, sp.CalledProcessError) and err.output:
            print(err.output, file=sys.stderr)
        sys.exit(str(err))
