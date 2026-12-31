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
# 另两台 Windows 用相同的包检查菜单
python -u tools/windows/seal_package.py package results/bar --menus bar
python -u tools/windows/seal_package.py package results/popup --menus popup
# Windows 和 Mac 各自另用一台空闲桌面，仍用同一候选包
python -u tools/windows/seal_package.py package results/dialogs-win --dialogs
python -u tools/windows/seal_package.py package results/dialogs-mac --dialogs
```

|组|步骤|主要判断|
|---|---|---|
|1|图标、解开预合成、拖入 SVG、导出 GIF、导入 WebP|进文件夹再切回列表，确认和取消提醒、撤销、无风险解开，形状层和合成尺寸，GIF 解码帧数，WebP 时长和动态标记|
|1 追加|图层样式、标记文字、混合模式|三种清除各撤销一次、两组防误删，16 种标签 × 两种选中状态 × 两种主题的对比度不低于 4.5，768 和 1080 屏高下两个菜单的 38 项与末项实际值|
|2|快速搜索、标签、时间轴列宽、小窗口菜单、空对象|每次都先点外部关掉再打开，六处各三次。读回标签号、重开前后列宽、末行位置、纯色设置控件。第 11、12 项分离位置和锚点改到 0.2.15，两个平台保留行号，不开窗口|
|3|浮动面板、深浅右键菜单、大工程保存、AEP 队列、扩展、跨版本更新|独立窗口边界、菜单亮度、落盘前能否复制图层及两次重开时的图层数、队列引用与输出、错开时间和撤销、升级后工程与设置|

试跑加 `--trial`。需要取到打包提交之前至少 1500 条记录，按合并标题里的 PR 号把未收项目记为“待收”。封口去掉该参数。`--only gif webp` 只复查两项，不能代替整趟。每项的超时互相独立，上一项失败仍会执行下一项。Windows 的图层样式和混合模式分别走英文、中文两次，中文证据带 `zh-` 前缀。

## 逐级展开菜单

两台 Windows 各走 1920×1080 100%、1920×1080 150%、1366×768 100%。核对实际屏幕和窗口 DPI，缩放切换失败直接记录该配置失败。只点入口，菜单项只悬停，按 Esc 收起。菜单栏按系统返回的子菜单逐级展开，读回实际高亮的行号和名称。项目、图层、关键帧、查看器、效果控件和文字用不同的右键入口。下拉按当前工作区可见的组合框、标签、时间轴模式和查看器按钮枚举。自绘菜单按无障碍名称定位，检查首尾可用项所在矩形内的画面变化。禁用项单列，不能算作亮起。

菜单证据仅上传各组的 `menus.md`、每个配置目录的 `menus.jsonl`、`lines.md`、`walk.log` 和 `*.png`。汇总报告会检查六组是否齐全，并逐项列出菜单路径、实际值和截图。它不覆盖对话框内部或需要额外插件才出现的下拉。Mac 的系统菜单没有 Win32 高亮状态接口，不在这两组中。

## 对话框

独立的 `--dialogs` 进程会在 Windows 依次设为 1024×768 100% 和 1920×1080 150%，每次重开程序读取真实 DPI，结束时还原。Mac 选择 1024×768 并核对实际屏幕尺寸。每个尺寸限时 16 分 30 秒。系统不支持指定模式会报错。

用实际菜单、快捷键和鼠标打开各对话框，对比前后的辅助功能树，检查新增按钮的四边及有效尺寸。Windows 用系统工作区和客户区的交集，Mac 用扣除菜单栏和 Dock 后的可见区域和主窗口的交集。系统选文件框单独按系统工作区检查。记录实际坐标后按 Esc 关闭，单个入口失败仍继续。输出模块的九个格式选项逐个从父窗口重新打开，父窗口的确定按钮不能代替子窗口的确定按钮。

输出模块沿用界面组的队列拖高和 Mac 实点确定、取消。视频和音频两处格式选项要完整露在按钮行上方。需要滚动时保留 `*-unscrolled.png` 和滚前坐标，再滚动、重新量两行并检查底部按钮没有移动。Mac 在实点前拍 `*-visible.png`。TIFF 选中即弹出子框，WAV 则先滚到音频行再实点。Mac 系统选文件框仅跳过滚动条的内部零件，无名按钮仍检查。

上传 `dialogs.md`、每个尺寸下的 `dialogs.jsonl`、`walk.log` 和 `*.png`。缺少任一配置或入口都会失败。依赖特定素材、异常或其他工具的窗口列在报告尾部，未测项不算通过。

## 收结果

各组只上传 `result.md`、每项的 `*.png`、`walk.log`、`step.json` 和 `*readback.json`。不要上传个人目录、端口文件、临时工程或程序。每组下载到单独子目录后运行下面一行，不开窗口。

```sh
python3 tools/windows/seal_014.py - combined --report --complete
python3 tools/windows/seal_menus.py - combined --report
```

`combined/result.md` 按顺序列出判定、实际值、秒数和截图。封口时缺项、同一项重复、版本不一致、缺前后图或仍有待收均返回非零。试跑汇总去掉 `--complete`。单项出错先看对应 `walk.log` 和现场截图，区分定位控件失败、系统对话框没关闭和实际读回不符。

## 范围

- Mac 不验 Windows 单屏浮窗、两种 Win32 菜单主题、原生右键菜单滚动和两种屏高下 Win32 混合模式菜单分栏。拖入文件从 Finder 操作。Mac 系统弹窗或辅助功能拒绝访问算环境阻塞，不能算通过。
- 升级从 SHA-256 校验过的 0.2.13 发布包创建工程，关闭后在原安装目录换包，再打开同一工程核对图层和设置。尚未发布的候选版无法从公开更新服务拿到签名包。这一步不证明“重启并更新”、自动下载或回退正常。发布服务提供 0.2.14 后，可用 `--only upgrade --signed-update` 单测真实在线升级，核对“重启并更新”前后的版本、进程、安装路径、工程自动重开和设置。未看到目标版本就报错，不会去安装其他版本。
- 队列用自造的两个合成，按仓库 `bae-interop-ae` 的 `render_queue.rs` 夹具插入两行，不使用客户文件。窗口输入沿用仓库 `bae_window.py`、`use_mouse.py`、`plugin_market.py`、`tools/mac/docked_panel.py`。图标、菜单、输出模块沿用 #3274、#3276、#3328、#3406、#3407 和 #3424 的走查办法。图层样式、标记、混合模式分别改自界面组的 #3374、#3379、#3385 脚本。
