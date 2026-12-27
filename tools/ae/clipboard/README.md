# AE 往剪贴板里放什么（Windows）

量两件事：在 AE 里复制图层以后，别的程序从剪贴板能拿到哪些格式；把这些格式放回剪贴板，一个新开的 AE 又能粘出什么。

```
python tools\ae\clipboard\clipboard.py measure --out D:\AITEMP\bae-clip
```

- 约 3 分钟。跑之前要关掉 AE；它自己开一个新工程，做完不保存就关。运行时别用键盘鼠标，窗口会来回切。
- 用户剪贴板里的内容先记下来，跑完放回去。中途断了就运行 `clipboard.py put-back --out D:\AITEMP\bae-clip`。
- 复制 12 种图层各一次、全部图层一次、关键帧、效果、项目面板里的合成各一次。每次都再在 AE 里粘贴一遍，证明确实复制到了。
- `report.json` 只有格式名、大小和结构（XML 的标签、二进制的块名），没有内容。内容在 `raw\`，留在那台电脑上，不进仓库。

别的程序复制的东西（例如在 Premiere 里手动复制一段视频）：先复制，再运行

```
python tools\ae\clipboard\clipboard.py look premiere-clip --out D:\AITEMP\bae-clip
```

在 `measure` 之前看过的，`measure` 也会拿给 AE 粘贴一次。
