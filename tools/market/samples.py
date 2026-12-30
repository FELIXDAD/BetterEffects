#!/usr/bin/env python3
"""Makes docs/plugins/samples.zip, which the submission guide has authors begin with: the samples in docs/plugins/samples,
and three of our own plug-ins as somebody else's. `--check`: whether the archive has what it should."""

import io
import pathlib
import re
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
ARCHIVE = ROOT / "docs/plugins/samples.zip"
OURS = ("signal-dots", "night-harbor", "quick-rename")


def files():
    """Every file by its name in the archive."""
    found = {}
    folders = sorted((ROOT / "docs/plugins/samples").iterdir()) + [ROOT / "plugins/market" / name for name in OURS]
    for folder in folders:
        for path in sorted(folder.rglob("*")) if folder.is_dir() else []:
            if path.is_file() and not path.name.startswith("."):
                found[f"{folder.name}/{path.relative_to(folder).as_posix()}"] = path.read_bytes()
    for name in OURS:
        key = f"{name}/bae-plugin.toml"
        text = found[key].decode("utf-8").replace('id = "org.bae.', 'id = "com.example.')
        text = text.replace('authors = ["BAE"]', 'authors = ["Example Studio"]')
        text = re.sub(r'(?m)^repository = .*$', f'repository = "https://github.com/example/{name}"', text)
        found[key] = text.encode("utf-8")
    return found


def there():
    with zipfile.ZipFile(io.BytesIO(ARCHIVE.read_bytes())) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def main():
    if "--check" in sys.argv[1:]:
        if there() != files():
            sys.exit("docs/plugins/samples.zip is old: run tools/market/samples.py")
        return
    with zipfile.ZipFile(ARCHIVE, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in files().items():
            entry = zipfile.ZipInfo(name, (2026, 12, 30, 0, 0, 0))
            entry.compress_type, entry.external_attr = zipfile.ZIP_DEFLATED, 0o644 << 16
            archive.writestr(entry, data)


if __name__ == "__main__":
    main()
