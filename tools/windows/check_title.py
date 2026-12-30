import ctypes as C
import os
import sys
import time
import tomllib
from bae_window import Bae, U, until

with open("Cargo.toml", "rb") as f:
    version = tomllib.load(f)["workspace"]["package"]["version"]
for lang, name in (("en", "Untitled Project"), ("zh", "未命名项目")):
    os.environ["BAE_LANG"] = lang
    dest = os.path.abspath("shots/" + lang)
    os.makedirs(dest, exist_ok=True)
    b = Bae(os.path.abspath(sys.argv[1]), dest)
    try:
        def title():
            buf = C.create_unicode_buffer(512)
            U.GetWindowTextW(b.window, buf, len(buf))
            print(lang, repr(buf.value), flush=True)
            return buf.value
        first = title()
        until(b.endpoint, 90, "endpoint")
        b.front()
        time.sleep(6)
        b.shot("title")
        expected = f"BAE {version} - {name}"
        assert title() == expected
        assert first == expected
    finally:
        b.process.kill()
        b.process.wait()
