set -euo pipefail
mkdir -p "$RUNNER_TEMP/cep/src" "$RUNNER_TEMP/cep/tests"
cp crates/bae-cep/tests/{node.test.cjs,names.txt,values.js,values.json} "$RUNNER_TEMP/cep/tests"
printf '%s\n' '#[path="crates/bae-script/build_js.rs"] mod compact;' 'fn main(){ for p in std::env::args().skip(1){ let s=std::fs::read_to_string(&p).unwrap(); let t=compact::compact(&s); assert_eq!(s.matches(char::from(10)).count(),t.matches(char::from(10)).count()); std::fs::write(p,t).unwrap(); } }' > compact.rs
cp crates/bae-cep/src/{node,node_more,bridge,cep}.js "$RUNNER_TEMP/cep/src/"
rustc --edition 2024 --cfg test compact.rs -o "$RUNNER_TEMP/compact"
"$RUNNER_TEMP/compact" "$RUNNER_TEMP"/cep/src/*.js
node --test "$RUNNER_TEMP/cep/tests/node.test.cjs"
