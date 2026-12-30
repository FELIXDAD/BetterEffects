#!/bin/bash
# gm.sh: the steps walked in BAE's window on a hosted Mac, which has a desktop of its own and nobody at it. (The pointer's lock is taken as anywhere.)
W=/private/tmp/bae-text-mask; T=~/orca/bae-leader/tools; mkdir -p $W/steps $W/keep $W/shots $W/rel $T; cp -r walk/* $W/; cp walk/mac_guard.py walk/pointer_lock.sh $T/; chmod +x $T/pointer_lock.sh; R=$PWD; cd $W
get() { [ -e rel/$1/bae ] && return; mkdir -p rel/$1; git -C $R fetch -q --depth 1 origin $2 || exit 1; for f in $(git -C $R ls-tree --name-only FETCH_HEAD | grep mac-bae.tgz); do git -C $R show FETCH_HEAD:$f; done | tar -xz -C rel/$1; codesign -s - -f rel/$1/bae; }
get old 50fbf3515944f930d89e243968260d863e790af7; get new $(cat walk/new); [ -e venv ] || { python3 -m venv venv && venv/bin/pip -q install numpy pillow; }
clang -fobjc-arc -O1 -framework AppKit -framework Carbon -framework ApplicationServices hand.m -o hand || exit 1
clang -O1 -framework ApplicationServices -framework Carbon keys_go_to.c -o $T/keys_go_to || clang -O1 -framework ApplicationServices -framework AppKit keys_go_to.c -o $T/keys_go_to
system_profiler SPDisplaysDataType | grep -iE "resolution|chipset|metal"; lsappinfo info -only name "$(lsappinfo front)"; rel/old/bae --version; rel/new/bae --version; $T/pointer_lock.sh --wait 60 --idle 0 --max-hold 2400 -- /bin/bash gmwalk.sh
