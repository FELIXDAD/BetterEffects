# AE 往剪贴板里放什么（Windows）

量两件事：在 AE 里复制图层以后，别的程序从剪贴板能拿到哪些格式；把这些格式放回剪贴板，一个新开的 AE 又能粘出什么。

```
python tools\ae\clipboard\clipboard.py copy --out 输出文件夹
python tools\ae\clipboard\clipboard.py paste --out 输出文件夹 --front
```

- 每条约 1 分钟。用新目录执行 copy，接着在同一目录执行 paste。已有的采集结果会保留。跑之前要关掉 AE，它自己开一个新工程，做完不保存就关。
- 先等到 3 分钟没人用电脑才开始；中途有人动鼠标键盘就停下，把剪贴板放回去。
- `--front` 会把 AE 和另一个窗口来回切到前面（AE 回到前面时才看别的程序复制了什么）。
- 用户剪贴板里的内容先记下来，跑完放回去。中途断了就运行 `clipboard.py put-back --out 输出文件夹`。
- 复制 12 种图层各一次、全部图层一次、关键帧、效果、项目面板里的合成各一次。每次都再在 AE 里粘贴一遍，证明确实复制到了。
- `report-copy.json`、`report-paste.json` 只有格式名、大小和结构（XML 的标签、二进制的块名），没有内容。内容在 `raw\`，留在那台电脑上，不进仓库。

别的程序复制的东西（例如在 Premiere 里手动复制一段视频）：先复制，再运行

```
python tools\ae\clipboard\clipboard.py look premiere-clip --out 输出文件夹
```

在 `paste` 之前看过的，`paste` 也会拿给 AE 粘贴一次。

## 来回一趟（`round_trip.py`）

在 AE 里按 Ctrl+C 复制 11 层，到 BAE 的窗口里按 Ctrl+V，确认时间轴选中了刚粘贴的 11 层，再用 Alt+Shift+E 送回 AE。对比画面和图层属性，检查在 AE 里按一次 Ctrl+Z 后还剩什么。然后把做不了的情况各试一次（选择变了、没选、开着对话框、正在渲染、没有合成、AE 没开），看 BAE 说的话对不对。

```
python tools\ae\clipboard\round_trip.py 路径\bae.exe 新输出文件夹 --reference 已存基准图文件夹
```

要 `pip install pillow`。每次用新的空目录。基准图目录里要有 `ae-0.png` 到 `ae-3.png`，仅首次采集时省略 `--reference`，原图会存到输出目录旁边的同名 `-ae` 目录。运行时会占用键盘、鼠标和剪贴板。用户的剪贴板先记下来，跑完放回去，遇到图片、文件或保密标记时不开始。

它自己开一个 AE，只认自己开的那个，别的 AE 开着也可以：那时先把自己的 AE 排到别的下面，看 BAE 找的是不是刚才复制的那一个。加 `--which` 还会往上面那个 AE 递一段只写一个小文件的脚本，看 AE 把脚本交给谁；别的 AE 不是自己开的就不要加。
