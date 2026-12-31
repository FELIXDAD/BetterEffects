#!/bin/bash
set -euo pipefail
export BAE_HOME="$(cygpath -aw "$RUNNER_TEMP/light-home")"
failed=0
for n in 1 3; do
    if [[ $n == 1 ]]; then order="uncached stack"; else order="stack uncached"; fi
    for label in $order; do
        python -u .github/bench-scene.py "measured/counted-$label" "results/test-$label-$n" "$n" 2>&1 | tee "results/test-$label-$n.txt" || failed=1
        python -u .github/play.py "measured/counted-$label" "results/preview-$label-$n" "$n" 2>&1 | tee "results/preview-$label-$n.txt" || failed=1
    done
done
exit "$failed"
