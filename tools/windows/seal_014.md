# 0.2.14 正式包走查

只在 GitHub 上没人用的临时桌面运行。测试会操作系统的鼠标、键盘、文件对话框和剪贴板。使用 `cargo xtask dist` 产生的 Windows x64 ZIP 或 Mac arm64 DMG，保留原包，测试从临时目录启动。每项单独开程序和用户目录。脚本只造原料、读取结果或做项间清理，受测动作通过窗口执行。切勿在自己的桌面运行。

## 跑法

在仓库根目录运行。需要 Python 3.12 和 Pillow，Windows 另需 comtypes 和 1920 × 1080 桌面。Mac 需要系统事件、辅助功能和截屏可用。把环境变量 `SEAL_REV` 设为打包用的完整提交号。`package` 是只有一份对应平台包的目录，或直接传包的路径。每个结果目录在运行前应当为空。

```sh
# Windows 在三台机器上各用同一个包跑一行。Mac 在一台机器上顺序跑。
python -u tools/windows/seal_package.py package results/win1 --group 1
python -u tools/windows/seal_package.py package results/win2 --group 2
python -u tools/windows/seal_package.py package results/win3 --group 3
python -u tools/windows/seal_package.py package results/mac
```

|组|步骤|主要判断|
|---|---|---|
|1|图标、解开预合成、拖入 SVG、导出 GIF、导入 WebP|进文件夹再切回列表，确认和取消提醒、撤销、无风险解开，形状层和合成尺寸，GIF 解码帧数，WebP 时长和动态标记|
|2|快速搜索、标签、时间轴列宽、小窗口菜单、空对象、分离位置、锚点|每次都先点外部关掉再打开，六处各三次。读回标签号、重开前后列宽、末行位置、纯色设置控件、拖动和撤销前后的键值|
|3|浮动面板、深浅右键菜单、大工程保存、AEP 队列、扩展、跨版本更新|独立窗口边界、菜单亮度、落盘前能否复制图层及两次重开时的图层数、队列引用与输出、错开时间和撤销、升级后工程与设置|

试跑加 `--trial`。需要取到打包提交之前至少 1500 条记录，按合并标题里的 PR 号把未收项目记为“待收”。封口去掉该参数。`--only gif webp` 只复查两项，不能代替整趟。每项的超时互相独立，上一项失败仍会执行下一项。

## 收结果

各组只上传 `result.md`、每项的 `*.png`、`walk.log`、`step.json` 和 `readback.json`。不要上传个人目录、端口文件、临时工程或程序。每组下载到单独子目录后运行下面一行，不开窗口。

```sh
python3 tools/windows/seal_014.py - combined --report --complete
```

`combined/result.md` 按顺序列出判定、实际值、秒数和截图。封口时缺项、同一项重复、版本不一致、缺前后图或仍有待收均返回非零。试跑汇总去掉 `--complete`。单项出错先看对应 `walk.log` 和现场截图，区分定位控件失败、系统对话框没关闭和实际读回不符。

## 范围

- Mac 不验 Windows 单屏浮窗、两种 Win32 菜单主题和原生右键菜单滚动。拖入文件从 Finder 操作。Mac 系统弹窗或辅助功能拒绝访问算环境阻塞，不能算通过。
- 升级从 SHA-256 校验过的 0.2.13 发布包创建工程，关闭后在原安装目录换包，再打开同一工程核对图层和设置。尚未发布的候选版无法从公开更新服务拿到签名包。这一步不证明“重启并更新”、自动下载或回退正常。发布服务提供 0.2.14 后，可用 `--only upgrade --signed-update` 单测真实在线升级，核对“重启并更新”前后的版本、进程、安装路径、工程自动重开和设置。未看到目标版本就报错，不会去安装其他版本。
- 队列用自造的两个合成，按仓库 `bae-interop-ae` 的 `render_queue.rs` 夹具插入两行，不使用客户文件。窗口输入沿用仓库 `bae_window.py`、`use_mouse.py`、`plugin_market.py`、`tools/mac/docked_panel.py`。图标、菜单、输出模块沿用 #3274、#3276、#3328、#3406、#3407 和 #3424 的走查办法。
