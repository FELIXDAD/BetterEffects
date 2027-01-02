"""Small release checks, no compiler, code signing or mount required."""
import hashlib
import json
import plistlib
import tempfile
import unittest
import zipfile
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import local_pack as pack


class LocalChecks(unittest.TestCase):
    def test_selects_installed_release_sdk_without_implicit_fallback(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(pack, "checked", return_value=temp) as cmd:
            settings = Path(temp) / "SDKSettings.plist"
            settings.write_bytes(plistlib.dumps({"Version": "26.5"}))
            self.assertEqual(pack.mac_sdk(), Path(temp))
            cmd.assert_called_once_with("xcrun", "--sdk", "macosx26.5", "--show-sdk-path")
            settings.write_bytes(plistlib.dumps({"Version": "27.2"}))
            with self.assertRaisesRegex(ValueError, "SDK"):
                pack.mac_sdk()

    def test_both_macos_programs_must_link_the_release_sdk(self):
        commands = "  cmd LC_BUILD_VERSION\n platform 1\n minos 12.0\n   sdk 26.5\n ntools 1"
        for binary in ("bae", "bae-aex-runner"):
            self.assertEqual(pack.check_sdk(binary, commands), "26.5")
            for bad in ("", commands.replace("26.5", "27.2"), commands + "\n  sdk 26.5"):
                with self.assertRaisesRegex(ValueError, binary):
                    pack.check_sdk(binary, bad)

    def test_release_link_mode_matches_each_measured_architecture(self):
        self.assertEqual(pack.link_mode(pack.ARM, None), "weak")
        self.assertEqual(pack.link_mode(pack.INTEL, None), "lazy")
        self.assertEqual(pack.link_mode(pack.ARM, "lazy"), "lazy")

    @patch.object(pack, "checked", return_value="rustc 1.100.1 (20ddd0171 2026-11-25)")
    def test_receipt_from_a_stale_sdk_cannot_be_promoted(self, _rustc):
        version, commit = "0.2.18", "b" * 40
        with tempfile.TemporaryDirectory() as temp, patch("builtins.print"):
            path = Path(temp)
            files = [path / n for n in pack.filenames(version)[:4]]
            for f in files:
                f.write_bytes(f.name.encode())
            for target, group in zip((pack.ARM, pack.INTEL, pack.LINUX),
                                     (files[:1], files[1:2], files[2:4])):
                main = {"sdk": "26.5", "bytes": 1, "sha256": "0"*64}
                runner = {"sdk": "27.2" if target == pack.INTEL else "26.5"}
                pack.receipt(path, target, commit, group, {"bae": main, "bae-aex-runner": runner}, 0)
            with self.assertRaisesRegex(ValueError, "bae-aex-runner: wrong SDK"):
                pack.write_manifest(path, commit, version)
            self.assertFalse((path / "packages-mac-m6.json").exists())
            receipt = path / (pack.INTEL + ".json")
            data = json.loads(receipt.read_text())
            data["facts"]["bae-aex-runner"]["sdk"] = "26.5"
            receipt.write_text(json.dumps(data))
            pack.write_manifest(path, commit, version)
            self.assertEqual(len(json.loads((path / "packages-mac-m6.json").read_text())["packages"]), 4)

    def test_delivery_leaves_no_receipts_at_the_top_level(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "0.2.18-test"
            path.mkdir()
            for name in ("commit", "epoch", *(f"{t}.json" for t in (pack.ARM, pack.INTEL, pack.LINUX))):
                (path / name).write_text(name)
            (path / "tool").mkdir()
            (path / "symbols").mkdir()
            (path / "packages-mac-m6.json").touch()
            pack.archive_receipts(path)
            self.assertEqual(sorted(f.name for f in path.iterdir()), ["packages-mac-m6.json", "symbols", "tool"])
            self.assertEqual((path.parent / ".receipts" / path.name / "epoch").read_text(), "epoch")

    def test_candidate_budget_changes_only_apply_to_018_and_019(self):
        for version in ("0.2.17", "0.2.18", "0.2.19", "0.2.20"):
            raised = version in ("0.2.18", "0.2.19")
            apple, intel, tar, image, windows = pack.filenames(version)
            self.assertEqual(pack.app_limit(version, apple), 46137344 if raised else 44040192)
            self.assertEqual(pack.app_limit(version, windows), 55574528 if raised else 54525952)
            self.assertEqual(pack.app_limit(version, intel), 55574528 if raised else 52428800)
            for linux in (tar, image):
                self.assertEqual(pack.app_limit(version, linux), 60 * pack.MIB)

    def test_only_approved_late_lazy_bindings_pass(self):
        reason = "came with macOS 14.2: needed when it is called"
        line = f"bae: AudioHardwareDestroyProcessTap {reason}"
        pack.check_bindings(line, "lazy")
        for mode, text in (("weak", line), ("lazy", line.replace("Destroy", "Create")),
                           ("lazy", line.replace("needed when it is called", "IT DOES NOT START WITHOUT IT"))):
            with self.assertRaises(ValueError):
                pack.check_bindings(text, mode)

    def test_stop_conditions_and_memory_scope(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(pack, "checked") as cmd, \
                patch("shutil.disk_usage") as disk:
            root = Path(temp)
            stop = root / "hold"
            disk.return_value = SimpleNamespace(free=9 * pack.GIB)
            cmd.side_effect = ("1", "12 30\n99 99999999\n12 10")
            self.assertEqual(pack.guard(12, root, [stop]), 40 * 1024)
            cmd.side_effect = ("2", "4")
            with patch("builtins.print") as warning:
                self.assertEqual(pack.guard(None, root, [stop]), 0)
                warning.assert_called_once()
            with self.assertRaisesRegex(ValueError, "memory pressure"):
                pack.guard(None, root, [stop])
            stop.touch()
            with self.assertRaisesRegex(ValueError, "hold"):
                pack.guard(None, root, [stop])
            disk.return_value = SimpleNamespace(free=9 * pack.GIB - 1)
            with self.assertRaisesRegex(ValueError, "9 GiB"):
                pack.guard(None, root, [])

    def test_build_uses_one_link_at_a_time_and_one_linux_binary(self):
        for target in (pack.ARM, pack.INTEL, pack.LINUX):
            prepare, build = pack.build_commands(target)
            self.assertIn("--locked", prepare)
            self.assertIn("-j2", prepare)
            self.assertIn("-j1", build)
            self.assertEqual("bae-aex-runner" in build, target != pack.LINUX)
            if target == pack.LINUX:
                self.assertIn("zigbuild", prepare)
                self.assertEqual(build[:2], ["cargo-zigbuild", "rustc"])
                self.assertTrue(build[-1].endswith("linux-linker.sh"))
                self.assertIn(target + ".2.35", build)
            else:
                self.assertIn(target, build)

    def test_rejects_newer_glibc_and_wrong_architecture(self):
        read = "Arch: x86_64\nNeededLibraries [\n  libc.so.6\n]\nName: hypot@GLIBC_2.35"
        self.assertEqual(pack.linux_facts(read)["glibc"], "2.35")
        for bad in (read + "\nName: GLIBC_2.36", read.replace("x86_64", "arm64"),
                    read.replace("2.35", "PRIVATE"), read.replace("libc.so.6", "libavcodec.so.59")):
            with self.assertRaises(ValueError):
                pack.linux_facts(bad)

    def test_mac_binary_must_match_architecture_and_signature_page(self):
        pack.check_slice("arm64", "Page size=16384", pack.ARM)
        pack.check_slice("x86_64", "Page size=4096", pack.INTEL)
        for arch, page in (("x86_64", "16384"), ("arm64", "4096"), ("x86_64 arm64", "4096")):
            with self.assertRaises(ValueError):
                pack.check_slice(arch, "Page size=" + page, pack.INTEL)

    def test_mac_nested_and_flat_runner(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            direct = folder / "bae-aex-runner"
            nested = folder / "bae-aex-runner.app/Contents/MacOS/bae-aex-runner"
            with self.assertRaises(ValueError):
                pack.find_runner(folder)
            direct.touch()
            self.assertEqual(pack.find_runner(folder), direct)
            nested.parent.mkdir(parents=True)
            nested.touch()
            with self.assertRaises(ValueError):
                pack.find_runner(folder)
            direct.unlink()
            self.assertEqual(pack.find_runner(folder), nested)

    def test_inputs_stay_separate(self):
        self.assertEqual(pack.bundle_number(1700000000), "2023.1114.2213")
        self.assertEqual(len(set(pack.filenames("0.2.18"))), 5)
        self.assertEqual(pack.resolve_modes("linux"), [pack.LINUX])
        self.assertEqual(pack.resolve_modes("all"), [pack.ARM, pack.INTEL, pack.LINUX])

    @patch.object(pack, "checked", return_value="rustc 1.100.1 (20ddd0171 2026-11-25)")
    def test_receipts_reject_swapped_commit_or_tampered_package(self, rustc):
        version = "0.2.18"
        commit = "a" * 40
        with tempfile.TemporaryDirectory() as temp, patch("builtins.print"):
            path = Path(temp)
            files = [path / n for n in pack.filenames(version)[:4]]
            for f in files:
                f.write_bytes(f.name.encode())
            for target, group in zip((pack.ARM, pack.INTEL, pack.LINUX),
                                     (files[:1], files[1:2], files[2:4])):
                app = {"bytes": len(target), "sha256": hashlib.sha256(target.encode()).hexdigest()}
                pack.receipt(path, target, commit, group, {"bae": dict(app, sdk="26.5"),
                                                           "bae-aex-runner": {"sdk": "26.5"}}, 0)
            manifest = path / "packages-mac-m6.json"
            with self.assertRaises(ValueError):
                pack.write_manifest(path, "b" * 40, version)
            with patch.object(pack, "checked", return_value="rustc 1.100.0"):
                with self.assertRaises(ValueError):
                    pack.write_manifest(path, commit, version)
            files[1].write_bytes(b"X" * files[1].stat().st_size)
            with self.assertRaises(ValueError):
                pack.write_manifest(path, commit, version)
            files[1].write_bytes(files[1].name.encode())
            extra = path / "BAE-extra.dmg"
            extra.touch()
            with self.assertRaises(ValueError):
                pack.write_manifest(path, commit, version)
            self.assertFalse(manifest.exists())
            extra.unlink()
            pack.write_manifest(path, commit, version)
            data = json.loads(manifest.read_text())
            self.assertEqual((data["machine"], data["rustc"]), ("mac-m6", rustc.return_value))
            self.assertEqual([p["name"] for p in data["packages"]], [p.name for p in files])
            self.assertEqual(data["packages"][3]["app_sha256"], app["sha256"])
            self.assertEqual(data["packages"][2]["app_bytes"], app["bytes"])

    @patch.object(pack, "checked", return_value="rustc 1.100.1 (20ddd0171 2026-11-25)")
    def test_windows_manifest_uses_the_archived_program(self, rustc):
        version = "0.2.18"
        commit = "c" * 40
        blob = b"MZ" + commit.encode()
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            archive = path / pack.filenames(version)[4]
            with zipfile.ZipFile(archive, "x") as z:
                z.writestr("bae.exe", blob)
                z.writestr("bae-aex-runner.exe", b"MZ")
                z.writestr("files.json", json.dumps({"official": True, "files": {
                    "bae.exe": hashlib.sha256(blob).hexdigest()[:16],
                    "bae-aex-runner.exe": hashlib.sha256(b"MZ").hexdigest()[:16]}}))
            with self.assertRaises(ValueError):
                pack.windows_manifest(path, "b" * 40, version)
            pack.windows_manifest(path, commit, version)
            data = json.loads((path / "packages-win-5090.json").read_text())
            self.assertEqual(data["rustc"], rustc.return_value)
            self.assertEqual(data["machine"], "win-5090")
            self.assertEqual(data["packages"], [dict(name=archive.name, bytes=archive.stat().st_size,
                                                     sha256=pack.sha(archive), app_bytes=len(blob),
                                                     app_sha256=hashlib.sha256(blob).hexdigest())])

    def test_target_pkg_config_does_not_change_the_host(self):
        with tempfile.TemporaryDirectory() as temp, patch("shutil.which", return_value="/tools/found"):
            folder = Path(temp) / "usr/lib/x86_64-linux-gnu/pkgconfig"
            folder.mkdir(parents=True)
            for name in ("alsa", "libudev", "wayland-client", "xkbcommon", "fontconfig"):
                (folder / (name + ".pc")).touch()
            env = {"PATH": "/tools", "PKG_CONFIG_PATH": "/host"}
            pack.linux_env(env, Path(temp))
            self.assertEqual(env["PKG_CONFIG_PATH"], "/host")
            self.assertIn(str(folder), env["PKG_CONFIG_LIBDIR_x86_64_unknown_linux_gnu"])
            self.assertFalse(env["PKG_CONFIG_PATH_x86_64_unknown_linux_gnu"])


if __name__ == "__main__":
    unittest.main()
