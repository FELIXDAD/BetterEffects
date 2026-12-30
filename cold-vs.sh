set -euo pipefail
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_DEBUG=0
P="$RUNNER_TEMP"
function build_case() {
  local tag="$1" kind="$2" pkg="$3" sha="$4"
  git cat-file -e "$sha^{commit}" 2>/dev/null || git fetch --no-tags --depth=1 origin "$sha"
  git checkout --detach "$sha"
  local path=crates/bae-$pkg/examples
  mkdir -p "$path"
  case "$kind" in
    menus)
      cat "$P/menus_vs.rs" >> crates/bae-aex/src/stay.rs
      echo 'fn main(){bae_aex::stay::probe_menu_update_cost()}' > "$path/menus_vs.rs";;
    trace)
      cp "$P/trace_vs.rs" "$path/";;
    host)
      sed -n '1,12p;26,124p' crates/bae-script/tests/scripts.rs > "$path/host_vs.rs"
      cat "$P/host_vs.rs" >> "$path/host_vs.rs";;
  esac
  cargo build --locked --release -p "bae-$pkg" --example "${kind}_vs"
  cp "target/release/examples/${kind}_vs" "$P/$kind-$tag"
  if [[ "$kind" == menus ]]; then git restore -- crates/bae-aex/src/stay.rs; fi
}
function compare_case() {
  for tag in old new new old old new; do
    echo "$1 $tag"
    HOME="$BAE_HOME" "$P/$1-$tag"
  done
}
build_case old trace platform d739b8b1f94cf56a6e38d6728291174eb8ead903
build_case new trace platform 645802668d80ff2e3c79ad4dc9de8764fa18846e
compare_case trace
build_case old host script d739b8b1f94cf56a6e38d6728291174eb8ead903
build_case new host script fcd8c111d8854437085a14300646e6780d2700d1
compare_case host
build_case old menus aex d739b8b1f94cf56a6e38d6728291174eb8ead903
build_case new menus aex 0df7acd03bac25e327d3d20fdd302e7aeed9a9c1
compare_case menus
