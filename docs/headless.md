# 无头版（`bae-cli`）

没有窗口的 BAE，只给 agent 用。在 `headless` 分支上长期维护，不进 `dev`。`dev` 每发一版，就把它并进来一次。

## 里面有什么

- MCP（标准输入输出），和 `bae mcp` 一样，`--attach` 也在。
- 命令行 `render`、`pack`、`export-json`、`plugin`、`gpu-info`，参数和 `bae` 完全一样。
- 打开和存 `.bae`、`.baez`、`.aep`，所有能读的素材，表达式、脚本、文字、形状、三维、全部效果，AE 插件（插件助手 `bae-aex-runner` 一起带着）。

没有窗口、面板、菜单、快捷键、CEP 面板、版本历史和协作的界面。

包里带的那一页说明是 [headless/README.md](headless/README.md)，里面的每条命令都要真的跑过。

## 和 `dev` 不一样的地方

这张表要一直短。每次并 `dev` 都照它检查一遍。

| 哪里 | 是什么 | 为什么不进 `dev` |
| --- | --- | --- |
| `apps/bae-cli/`、`Cargo.toml` 里它的一段编译设置 | 程序本身，只列出有哪些部分。做事的代码都在 `dev` 的 `bae-commands` 和 `bae-host` 里，完整版也用它们 | 完整版用不着这个程序 |
| `vendor/serde`、`vendor/serde_derive`、`Cargo.toml` 的两行 | 结构体读写改成一张表加一份循环。程序小 1.8%，插件助手小 8.8%；打开大工程、连着一百次命令、渲染都量不出差别 | 要自己维护两个第三方库，完整版不值得 |
| `.github/workflows/headless.yml`、`headless-try.yml`、`tools/headless/` | 在 GitHub 上按发布的编法编两个程序，打包、比较 | 只有这条分支用 |
| `tools/tiny/`、`docs/experiments/tiny/` | 体积实验留下的对比工具和记录 | 同上 |

## 体积，每一步

Mac（arm64），GitHub 机器，发布编法。1 MB 是一百万字节，“下载”是两个程序各自压成 zip 后相加。

| 做了什么 | 程序 | 机器码 | 插件助手 | 下载 | 代价 |
| --- | ---: | ---: | ---: | ---: | --- |
| 完整版 | 43.5 | 37.2 | 2.6 | 23.6 | |
| 去掉界面 | 30.9 | 26.0 | 2.6 | 17.0 | 没有窗口 |
| 热函数留最快，其余按最小体积编 | 21.4 | 16.4 | 1.7 | 13.5 | 热函数清单（`tools/tiny/hot.txt`）要跟着版本重新取样，漏了的会变慢 |
| 改过的 serde，自己编标准库 | 20.9 | 15.8 | 1.5 | 12.9 | 多维护两个库；标准库这半步约 0.5%，要开 Rust 的非正式开关 |

## 发布前的检查

- **没有界面的代码**：`python3 tools/ci/test_no_window.py`，不用编译，不到一秒。egui、winit、wry、muda、rfd、accesskit 和 `bae-ui*` 从哪条路进来都会报出那条路。`dev` 上每个 PR 也跑它。
- **和完整版做得一样**：`python3 tools/tiny/compare.py --live <bae> <bae-cli>`，没有差别就返回 0。比命令行、MCP 工具、脚本接口、效果，再让两边各做 172 件 agent 常做的事（`tools/tiny/same.py`）。
- **不变慢**：`python3 tools/headless/speed.py <没瘦的 bae-cli> <瘦过的 bae-cli>`，每样三遍，轮流跑，只看最好的一遍。没瘦的每轮多跑一份当对照；慢了超过 3%，又超过它自己和自己的差别，就算不过，返回 1。先确认机器空着。
- **热函数清单没过时**：`tools/headless/hot.txt` 列出要保持最快的函数，其余按最小体积编。编的时候逐个核对名字，哪样活儿有 1% 以上的时间落在已经不存在的函数上，就停下来报错。重新做一份：`build.sh std,hot,fresh`，它先编一份没瘦的、一份全按最小体积编的，各取样一次，再用新清单编。两份都要取：小函数在没瘦的程序里已经并进调用它的地方，看不见。手头有程序时也可以直接取样，约三分钟，机器要空着：`python3 tools/headless/sample.py <bae-cli> <它的 symbols.tsv.gz> --write`（没瘦的）或 `--add`（瘦过的）。

## 发一版

`dev` 发布以后一条命令：

```sh
tools/headless/release.sh v0.2.6          # 编好、查好，等人看
tools/headless/release.sh v0.2.6 upload   # 查过就传到同一个发布页
```

它把那一版并进 `headless`，剩下的由 GitHub 做（`headless-release.yml`）：两个系统各编一次，在另一台没装过 BAE 的机器上解开包，跑 `tools/headless/checks.py`。查的是：文件和许可证齐全、不缺系统库、Mac 签名、从零启动、效果参数的表达式、`.aep` 来回、中文字体、三种视频，再和发布页上的完整版比一遍。完整版改了而这里没跟上的，比较时会一条条列出来，包就不会传上去。结果在分支 `tmp/headless-release-<版本>`。

传上去以后还要签名，不然 `bae-cli update` 不肯装。私钥只在发布的人手里，所以在他的电脑上做，把 `.sig` 和差分包传到同一个发布页：

```sh
gh release download v0.2.8 -p 'BAE-CLI-*.zip' -D now
gh release download v0.2.7 -p 'BAE-CLI-*.zip' -D earlier
cargo xtask sign now/BAE-CLI-*.zip --from earlier
gh release upload v0.2.8 now/*.sig now/*-from-*.zip
```

真的 AE 插件和“不比完整版慢”要在自己的机器上查，GitHub 上没有插件，快慢也不准：

```sh
python3 tools/headless/checks.py BAE-CLI-….zip --full <完整版的 bae> --plugin "<插件的 match name>"
```

## 量体积

改一下 `tools/headless/measure.txt` 再推上去，GitHub 就在 Mac 和 Windows 上各编一次完整版和无头版，结果放到分支 `tmp/headless-<提交>`。改 `tools/headless/tries.txt` 则按里面写的编法各编一次无头版，结果在 `tmp/headless-try-<提交>`。脚本改过以后先在本机跑 `tools/headless/selftest.sh hot`，几秒钟就知道通不通。

源代码行数用 `python3 tools/headless/lines.py`（0.2.5：完整版 54.0 万行，无头版 37.2 万行，测试不算）。
