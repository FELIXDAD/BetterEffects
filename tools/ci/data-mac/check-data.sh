#!/bin/bash
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
if [ "$1" = prepare ]; then
    python3 "$dir/capture_data.py"
    exit
fi
root="$PWD/$1"
mkdir -p "$root"
export CAPTURE_DIR="$root/frames"
bash "$dir/guard.sh" --wait 120 --max-hold 240 -- python3 "$dir/verify_window.py"
