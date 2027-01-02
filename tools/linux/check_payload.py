"""Only BAE's own payload belongs in either Linux package, including nested packages."""
import io
from pathlib import Path
import sys
import zipfile


def check(name, data):
    base = Path(name).name.lower()
    if base.startswith("._") or base == ".ds_store":
        raise SystemExit(f"Unexpected desktop metadata: {name}")
    if (base.endswith((".ttf", ".ttc", ".otf", ".otc", ".woff", ".woff2", ".dfont"))
            or base in ("ffmpeg", "ffprobe", "ffplay", "ffmpeg.exe")
            or base.startswith(("libavcodec.", "libavformat.", "libavutil.", "libswresample.",
                                "libswscale.", "libavfilter.", "avcodec-", "avformat-"))):
        raise SystemExit(f"Unexpected font or codec: {name}")
    if data.startswith(b"PK\x03\x04") and zipfile.is_zipfile(io.BytesIO(data)):
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            for file in archive.namelist():
                check(file, archive.read(file))


for arg in sys.argv[1:]:
    root = Path(arg)
    assert (root / "bae").is_file() and (root / "files.json").is_file()
    for path in root.rglob("*"):
        if path.is_file():
            check(str(path), path.read_bytes())
