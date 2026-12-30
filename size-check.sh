set -u
echo '[profile.dev.package."*"]' > "$RUNNER_TEMP/fast.toml"
echo 'opt-level = 0' >> "$RUNNER_TEMP/fast.toml"
result=0
function check_case() {
  echo "Case $*"
  cargo --config "$RUNNER_TEMP/fast.toml" test --locked -p "$@" || result=1
}
check_case bae-effects --lib each_packed_definition
check_case bae-effects --test registry -- --skip prewarm_compiles_every_pipeline
cp size_snapshot.rs "$RUNNER_TEMP/"
cp size_snapshot.rs crates/bae-effects/examples/
cargo --config "$RUNNER_TEMP/fast.toml" build --locked -p bae-effects --example size_snapshot && HOME="$BAE_HOME" target/debug/examples/size_snapshot > "$RUNNER_TEMP/report/registered.jsonl" && echo 'ac807562e05be303cfdd793ba06c80098b0c40a02484737c249ca0e11fb63c7e  registered.jsonl' | (cd "$RUNNER_TEMP/report" && sha256sum -c -) || result=1
check_case bae-expr-rewrite --lib rewrite::
check_case bae-expr-rewrite --lib depth::
check_case bae-anim --lib editor_reports_the_source_line
check_case bae-interop-ae --test write_aep expression_
check_case bae-aex-host --lib scan::preset_tests
check_case bae-aex --lib menu_order_and_revision
check_case bae-script --test packed_js
check_case bae-script --test scripts original_compatibility_scripts_run_as_files
check_case bae-interop-ae --lib the_script_carries_the_runtime_and_the_document
check_case bae-platform --lib both_logging_apis
check_case bae-motion --test commands stopwatch_set_at_and_keyframe_assistants
check_case bae-motion --test commands shifting_a_layer_moves
check_case bae-interop-ai --test paste a_drawing_of_very_many_objects
check_case bae-interop-ai --test import artboard_becomes_a_comp
mkdir -p "$RUNNER_TEMP/cep/src" "$RUNNER_TEMP/cep/tests"
cp crates/bae-cep/tests/node.test.cjs "$RUNNER_TEMP/cep/tests"
printf '%s\n' '#[path="crates/bae-script/build_js.rs"] mod compact;' 'fn main(){ for p in std::env::args().skip(1){ let s=std::fs::read_to_string(&p).unwrap(); let t=compact::compact(&s); assert_eq!(s.matches(char::from(10)).count(),t.matches(char::from(10)).count()); std::fs::write(p,t).unwrap(); } }' > compact.rs
cp crates/bae-cep/src/{node,node_more,bridge,cep}.js "$RUNNER_TEMP/cep/src/"
rustc --edition 2024 --cfg test compact.rs -o "$RUNNER_TEMP/compact" && "$RUNNER_TEMP/compact" "$RUNNER_TEMP"/cep/src/*.js && node --test "$RUNNER_TEMP/cep/tests/node.test.cjs" || result=1
exit "$result"
