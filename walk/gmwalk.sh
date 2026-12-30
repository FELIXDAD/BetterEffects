#!/bin/bash
W=/private/tmp/bae-text-mask; cd $W; mkdir -p shots
walk() { P=$1; shift; echo "######## $P"; rm -f steps/*; venv/bin/python -u mac.py $W/rel/$P/bae > mac.out 2>&1 & S=$!; for s in m00.py "$@"; do [ -e steps/ended ] && break; ./one $s & O=$!; ( sleep 600; touch steps/stop; sleep 20; kill $O 2>/dev/null ) & D=$!; wait $O; kill $D 2>/dev/null; echo "##### $s"; cat keep/${s%.py}/said.txt; done; touch steps/stop; echo "# STOP" > steps/run.py; for i in $(seq 1 40); do kill -0 $S 2>/dev/null || break; sleep .25; done; kill $S 2>/dev/null; pkill -x bae; sleep 2; echo "-- mac.py:"; tail -4 mac.out; }
walk new n11.py; mv keep keep-new; walk old n11.py; mv keep keep-old; mkdir keep; mv keep-* keep/; true
