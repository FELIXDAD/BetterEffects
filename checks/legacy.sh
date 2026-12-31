set -eu -o pipefail
mkdir -p crates/bae-model/examples
cat > crates/bae-model/examples/read_previous.rs <<'RS'
use bae_model::*;
fn main(){
 let p=Project::open(std::env::args_os().nth(1).unwrap()).unwrap();
 let count=p.stage.traverse().into_iter().filter(|path|p.stage.prim(path).is_some_and(|v|v.is_a(&PrimType::COMP))).count();
 assert_eq!(count,550);
 println!("previous reader opened {count} comps");
}
RS
# Only in the disposable worker checkout, after all current-code measurements.
mv vendor/loro-internal/src "$RUNNER_TEMP/new-loro"
cp -R checks/loro vendor/loro-internal/src
find vendor/loro-internal/src -type f -exec touch {} +
for tag in v0.2.13 v0.2.14 v0.2.15 rc16;do
 mv crates/bae-model/src "$RUNNER_TEMP/new-$tag"
 cp -R "checks/$tag" crates/bae-model/src
 find crates/bae-model/src -type f -exec touch {} +
 echo "$tag"
 cargo run --locked -p bae-model --example read_previous -- "$RUNNER_TEMP/read.bae"
done
