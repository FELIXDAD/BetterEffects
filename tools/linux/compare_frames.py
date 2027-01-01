"""Report channel differences for three renders of the same Shapes.bae, including alpha."""
import itertools
from pathlib import Path
import sys
from PIL import Image, ImageChops, ImageStat


def compare(dirs):
    for frame in (0, 12, 24):
        images = {name: Image.open(path / f"{frame}.png").convert("RGBA")
                  for name, path in dirs.items()}
        for name, image in images.items():
            assert image.size == (320, 180), (name, image.size)
            assert any(a < b for a, b in image.getextrema()[:3]), f"Empty {name} frame {frame}"
        for a, b in itertools.combinations(images, 2):
            diff = ImageChops.difference(images[a], images[b])
            changed = sum(any(pixel) for pixel in diff.getdata())
            peak = max(band[1] for band in diff.getextrema())
            mean = sum(ImageStat.Stat(diff).mean) / 4
            print(f"{frame:2}  {a:7} {b:7}  changed={changed}  max={peak}/255  mean={mean:.6f}/255")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("compare_frames.py LINUX WINDOWS MAC")
    compare(dict(zip(("Linux", "Windows", "Mac"), map(Path, sys.argv[1:]))))
