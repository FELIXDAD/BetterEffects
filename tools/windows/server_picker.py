"""Real server dialog, on a disposable Windows runner. No saved credentials."""
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

from bae_window import Bae, U, until, write
from card_gone import COMP, made_file, open_project
from update_itself import Box


def run(exe, hub, out, chinese):
    out.mkdir(parents=True, exist_ok=True)
    os.environ["BAE_LANG"] = "zh" if chinese else "en"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        address = "127.0.0.1:%d" % sock.getsockname()[1]
    data = out / "hub"
    server = subprocess.Popen(
        [hub, "serve", "--data", data, "--listen", address],
        env={**os.environ, "BAE_HUB_ANONYMOUS": "write"},
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    app = None
    try:
        assert until(lambda: (data / "identity.pem").exists(), 20, "TLS identity")
        projects = data / "projects"
        for name in ["Motion", "Subtitles", "Trailer"]:
            (projects / name).mkdir(parents=True)
        project = str(out / "Film.bae")
        made_file(exe, project)
        app = Bae(exe, str(out), {"startup_repair.enable_home_screen": False})
        assert until(app.endpoint, 90, "endpoint")
        app.prepared()
        app.front()
        open_project(app, project)
        app.tool("script_run", source=COMP % "First")
        box = Box(app)

        def label(en, zh):
            return zh if chinese else en

        def see(en, zh):
            assert until(lambda: box.has(label(en, zh)), 30, en)

        def menu():
            assert box.menu(label("File", "文件"), label("Open Project on Server", "打开服务器上的工程"))

        menu()
        see("Password:", "口令:")
        write(address)
        time.sleep(1)
        app.shot("address")
        assert box.press(label("Connect", "连接"))
        see("First Connection", "第一次连接")
        app.shot("fingerprint")
        assert box.press(label("Continue", "继续"))
        see("Trailer", "Trailer")
        app.shot("list")
        assert box.press(label("Upload Current Project...", "把当前工程放上去..."))
        see("Footage stays", "素材还在")
        see("History and branches", "版本和分支留在原工程")
        app.shot("upload")
        assert box.press(label("Cancel", "取消"))
        see("Trailer", "Trailer")
        assert box.press(label("Cancel", "取消"))
        U.ShowWindow(app.window, 9)
        U.MoveWindow(app.window, 20, 20, 490, 530, True)
        time.sleep(1)
        menu()
        see("Trailer", "Trailer")
        assert not box.has(label("Password:", "口令:"))
        app.shot("recent-narrow")
        assert box.press(label("New Project...", "新建工程..."))
        see("Project Name", "工程名")
        write("Trailer")
        assert box.press(label("Create", "新建"))
        see("That name is taken", "工程名已存在")
        app.shot("duplicate")
    except Exception:
        if app:
            app.shot("failed")
        raise
    finally:
        if app:
            app.process.kill()
        server.kill()
        server.wait()


if __name__ == "__main__":
    exe, hub, out, lang = sys.argv[1:]
    run(os.path.abspath(exe), os.path.abspath(hub), Path(out).absolute(), lang == "zh")
