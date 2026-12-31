use bae_cep::signature::{Signature,check,sign};
fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let path=std::path::Path::new("out/panel");
    sign(path).unwrap();
    assert_eq!(check(path),Signature::Matches);
}
