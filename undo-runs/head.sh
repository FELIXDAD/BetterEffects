r(){ echo "### $*"; "$@" 2>&1; local e=$?; echo "### EXIT $e"; return $e; }
T='^test result|^test .*FAILED|^error|panicked at|^failures|left:|right:|^---- '
t(){ echo "### test $*"; cargo test -q --no-fail-fast "$@" > $HOME/o.txt 2>&1; local e=$?; grep -E "$T" -A7 $HOME/o.txt | grep -v '^--$' | cut -c1-600 | head -200; echo "### EXIT $e"; }
