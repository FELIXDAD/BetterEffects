set -euo pipefail
dir=crates/bae-ui-motion/src/timeline
cat tools/ci/bench.rs >> "$dir/tests/layer_bars.rs"
for label in before after;do
    if [[ $label == before ]];then ref=HEAD~4;else ref=HEAD;fi
    git restore --source "$ref" --worktree -- "$dir/layer_bar.rs" "$dir/markers.rs" "$dir/tests/markers.rs" crates/bae-ui/src/cursor.rs
    cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.package.bae-track.opt-level=0' \
      test --lib --locked -p bae-ui-motion --no-run --message-format json-render-diagnostics > "$RUNNER_TEMP/exe.json"
    python3 - "$label" <<'PY'
from pathlib import Path
import os,json,shutil,sys
temp=Path(os.environ["RUNNER_TEMP"])
art=[json.loads(line) for line in (temp/'exe.json').read_text().splitlines()]
[exe]=[row["executable"] for row in art if row.get("executable") and row["target"]["name"]=="bae_ui_motion"]
shutil.copy2(exe,temp/sys.argv[1])
PY
done
python3 tools/ci/paired.py
