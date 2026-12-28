# AE 往剪贴板里放什么（Windows）

量两件事：在 AE 里复制图层以后，别的程序从剪贴板能拿到哪些格式；把这些格式放回剪贴板，一个新开的 AE 又能粘出什么。

```
python tools\ae\clipboard\clipboard.py copy --out D:\AITEMP\bae-clip
python tools\ae\clipboard\clipboard.py paste --out D:\AITEMP\bae-clip --front
```

- 每条约 1 分钟。跑之前要关掉 AE；它自己开一个新工程，做完不保存就关。
- 先等到 3 分钟没人用电脑才开始；中途有人动鼠标键盘就停下，把剪贴板放回去。
- `--front` 会把 AE 和另一个窗口来回切到前面（AE 回到前面时才看别的程序复制了什么）。
- 用户剪贴板里的内容先记下来，跑完放回去。中途断了就运行 `clipboard.py put-back --out D:\AITEMP\bae-clip`。
- 复制 12 种图层各一次、全部图层一次、关键帧、效果、项目面板里的合成各一次。每次都再在 AE 里粘贴一遍，证明确实复制到了。
- `report-copy.json`、`report-paste.json` 只有格式名、大小和结构（XML 的标签、二进制的块名），没有内容。内容在 `raw\`，留在那台电脑上，不进仓库。

别的程序复制的东西（例如在 Premiere 里手动复制一段视频）：先复制，再运行

```
python tools\ae\clipboard\clipboard.py look premiere-clip --out D:\AITEMP\bae-clip
```

在 `paste` 之前看过的，`paste` 也会拿给 AE 粘贴一次。

## 来回一趟（`round_trip.py`）

在 AE 里真的按 Ctrl+C 复制十种图层，到 BAE 的窗口里按 Ctrl+V，再用 Ctrl+Alt+Shift+A 送回 AE。比三样：几个时刻的画面（AE 的、BAE 的、回到 AE 的），脚本读得到的每个属性，在 AE 里按一次 Ctrl+Z 后还剩什么。然后把做不了的情况各试一次（选择变了、没选、开着对话框、正在渲染、没有合成、AE 没开），看 BAE 说的话对不对。

```
python tools\ae\clipboard\round_trip.py 路径\bae.exe 输出文件夹
```

要 `pip install pillow`。会占用键盘、鼠标和剪贴板；用户的剪贴板先记下来，跑完放回去，里面是图片或文件时不开始。

它自己开一个 AE，只认自己开的那个，别的 AE 开着也可以：那时先把自己的 AE 排到别的下面，看 BAE 找的是不是刚才复制的那一个。加 `--which` 还会往上面那个 AE 递一段只写一个小文件的脚本，看 AE 把脚本交给谁；别的 AE 不是自己开的就不要加。
