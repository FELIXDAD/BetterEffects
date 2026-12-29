"""录“重启并更新”用：开一个本机的发布页，再开旧版 BAE。 python film_go.py [工程文件]"""
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from releases_page import publish, serve  # noqa: E402

serve()
print("新版", publish(os.path.join(HERE, "packages", "BAE-0.2.8-x86_64-windows.zip")), flush=True)
# 设置另放一处，不动这台电脑上自己的 BAE；电脑开着代理时也直接找本机的发布页。
home = os.path.join(HERE, "设置")
os.makedirs(home, exist_ok=True)
subprocess.Popen([os.path.join(HERE, "BAE", "bae.exe"), *map(os.path.abspath, sys.argv[1:2])],
                 env={**os.environ, "BAE_HOME": home, "NO_PROXY": "127.0.0.1"})
print("BAE 开了，约 45 秒后右下角出“BAE 0.2.8 已经准备好”。录完再关这个窗口。", flush=True)
while True:
    time.sleep(3600)
