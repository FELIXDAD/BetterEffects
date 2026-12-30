# the released way of building, three pull requests together against plain next/0.2.9
r(){ echo "### $*"; "$@" 2>&1; local e=$?; echo "### EXIT $e"; return $e; }
git fetch -q --depth 1 origin next/0.2.9:refs/tmp/base; [ -d /tmp/base ] || git worktree add -q -f --detach /tmp/base refs/tmp/base
grep -n 'profile\.' Cargo.toml
for d in . /tmp/base; do ( cd $d; r cargo build -q --release -p bae --bin bae; ls -l target/release/bae | awk '{print "SIZE '$d'",$5, $5/1048576 " MiB"}' ); done
