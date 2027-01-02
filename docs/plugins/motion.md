# 做一套响应动效

在“首选项 ▸ 外观 ▸ 响应动效 ▸ 更换…”里导入[空白模板](skin.toml)，就能在保留当前配色的情况下调整响应速度。将 `movement` 改为 `0.24` 再试一次。选择“跟随皮肤”可以重新使用当前配色附带的动效。

## 加一个形象

把透明静态 PNG 存成 `actors/rest.png`。在同级的 `skin.toml` 末尾加上这四项。把 `my-tool` 换成实际连接的 Agent 名字。

```toml
[[actor]]
who = "agent:my-tool"
size = 32
anchor = [16, 32]
idle = { file = "actors/rest.png" }
```

导入时选 `skin.toml`。分享时把它和 `actors/` 一起压成 ZIP，最外层直接放文件和图片目录。所有图默认脸朝右，箭头尖指向操作位置，形象在右下方。名字牌沿用箭头的颜色。没有声明 `color` 时保留原指针颜色。悬停显示 `portrait` 指定的全身图，省略时显示待机图。

| 字段 | 默认值 | 范围和单位 |
|---|---|---|
| `movement`、`appear`、`disappear` | 0.18、0.12、0.08 | 各 0.08–0.35 秒 |
| `bounce`、`tint` | 0、0.35 | 回弹 0–0.25，染色 0–1 |
| `lean`、`pose_fade` | 4、0.08 | 倾身 0–10 度，姿态淡换 0–0.2 秒 |
| `enabled`、`speed` | true、1 | 布尔值，速度 0.5–2 倍 |
| `size`、`anchor`、`flip` | 32、底边中央、false | 16–64 点。锚点从左上角量，两坐标各为 0 至 size 的整数。翻转时锚点一起镜像 |
| `frames`、`fps` | 1、12 | 1–60 帧，1–60 帧/秒 |

**匹配顺序**　先按连接名或作者编号匹配 `agent:名字`，统一转小写并去掉空格。再查别名。最后尝试 `agent:*`。真人协作者用 `person:*`。没有匹配项就保留小箭头。

| 声明 | 也会匹配 |
|---|---|
| `agent:gpt` | Codex、ChatGPT、Chat-GPT |
| `agent:claude` | Claude Code、claude-code |
| `agent:deepseek` | deep-seek |

**动作**　只必需 `idle`。还可以写 `move`、`grab`、`drag`、`trim`、`key`、`add`、`delete`、`type`、`think`、`done`，缺少的动作用待机图。序列写成 `move = { file = "actors/move-{n}.png", frames = 4, fps = 12 }`，读入 move-0.png 到 move-3.png。连续修改只跟最后一处。静止三秒后停止动画，减弱动效、低性能档和播放时显示静态图。

**上架前**　同一包最多 8 个形象，同屏最多 8 个。单图上限 1024 × 1024，全部 PNG 合计最多 2 MiB，推荐按显示尺寸的两倍准备小图。文件名只用英文字母、数字、短横线和下划线。遇到重名、未知动作、坏图、动画 PNG、链接或越界路径会拒绝整包。只放数据。市场清单采用 `[[skin]]`、`[market]` 下的 `category = "motion"` 和 `host = ">=0.2.18"`（写在 `[plugin]` 里）。不声明权限，不附带脚本。
