# Create a response motion pack

Import the [blank template](skin.toml) in Preferences ▸ Appearance ▸ Response Motion ▸ Change… and try setting `movement` to `0.24`. Your colors stay in place. Choose Follow Skin to return to the motion settings of your current color skin.

## Add a portrait

Save a transparent, still PNG as `actors/rest.png` next to `skin.toml`. Append the following block to the file. Replace `my-tool` with the agent’s connection name.

```toml
[[actor]]
who = "agent:my-tool"
size = 32
anchor = [16, 32]
idle = { file = "actors/rest.png" }
```

Import `skin.toml` locally. To share the pack, put that file and the `actors/` directory at the root of a ZIP. Draw all frames facing right. The arrow points to the edit, with the character below and to its right. The name tag echoes the arrow’s color. Leave out `color` to keep the usual pointer color. Set `portrait` to the full-length PNG shown on hover, or omit it to use the idle image.

| Field | Default | Range and units |
|---|---|---|
| `movement`, `appear`, `disappear` | 0.18, 0.12, 0.08 | 0.08–0.35 seconds each |
| `bounce`, `tint` | 0, 0.35 | 0–0.25 and 0–1 |
| `lean`, `pose_fade` | 4, 0.08 | 0–10 degrees and 0–0.2 seconds |
| `enabled`, `speed` | true, 1 | Boolean and 0.5–2× |
| `size`, `anchor`, `flip` | 32, bottom center, false | 16–64 points. Use two integers from 0 to size, measured from the top left. The anchor mirrors with the image. |
| `frames`, `fps` | 1, 12 | 1–60 frames, 1–60 frames per second |

**Matching** starts with `agent:name`, using the connection name or author ID in lowercase with spaces removed. Aliases come next, then `agent:*`. Use `person:*` for human collaborators. Unmatched pointers keep their arrow.

| Selector | Also matches |
|---|---|
| `agent:gpt` | Codex, ChatGPT, Chat-GPT |
| `agent:claude` | Claude Code, claude-code |
| `agent:deepseek` | deep-seek |

**Actions** fall back to the required `idle` image. Add any of `move`, `grab`, `drag`, `trim`, `key`, `add`, `delete`, `type`, `think`, and `done`. The sequence `move = { file = "actors/move-{n}.png", frames = 4, fps = 12 }` reads move-0.png through move-3.png. Only the latest edit is tracked. Animation stops after three seconds of inactivity. Reduced motion, Low performance and playback use still frames.

**Before publishing**, check that the pack has at most eight actors, with at most eight visible. PNGs must be at most 1024 × 1024 each and 2 MiB combined. Export small images at twice the display size. Use ASCII letters, digits, hyphens and underscores in file stems. Duplicate selectors, unknown actions, damaged or animated PNGs, links and paths outside the package cause rejection. Use `[[skin]]`, set `category = "motion"` under `[market]` and `host = ">=0.2.18"` under `[plugin]`. Include data only, with no scripts or permissions.
