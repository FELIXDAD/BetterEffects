# Lumetri 自带的 LUT 和 Look

在 AE 26.2.1（Mac）里量的：32 位工程，不管理颜色，一张 6144 种颜色的图，逐个套上，和照文件算出来的数比（满格 255）。

## 文件在哪

- Mac：`Adobe After Effects 2026.app/Contents/Lumetri/LUTs`；Windows：`Support Files\Lumetri\LUTs`。下面分 `Technical`、`Creative`、`Legacy` 三个文件夹。
- 工程里只记名字（`ADBE Lumetri-0095` 是输入 LUT，`-0096` 是 Look），不带文件内容。AE 照名字在三个文件夹里找，菜单里没有的 `Legacy` 也找。

## 有哪几种

| 种类 | 菜单里有几个 | BAE |
|---|---|---|
| `.cube` | 输入 LUT 8 个（全部），Look 8 个 | 读。最多差 0.9，平均 0.03 |
| `.look` | Look 3 个（Monochrome 开头的） | 读。先套里面写的那张 `.cube`，再按它写的亮度权重去色（`PostSat` 是 0）。最多差 0.2 |
| `.itx`，没加密 | 0 个，都在 `Legacy` 里 | 读。试了一个，最多差 0.14 |
| `.itx`，加了密 | Look 54 个（SL 开头的和 CineSpace） | 不读。做的人加了密，BAE 不去解，界面上明说 |
| `.ilut`、`.lut` | 0 个 | 不读 |

- 三维表都是三线性插值，红在最前。差的零头来自显卡插值。
- `.look` 末尾那张 8×8×8 的小表只是预览，AE 不用它：照它算会差到 18。
- `.itx`：`ITX3`，然后是小端 u32：每边几个点、每点几个数（3）、有没有加密；再是六个 f32 的范围，后面是数据。
- 加密的 54 个和 `Legacy` 里没加密的都比过，没有一对画面是一样的，所以不能拿旧的顶。

BAE 里的做法见 `crates/bae-color/src/ae_luts.rs`：只在本机读，工程、安装包和日志里都没有这些文件的内容。
