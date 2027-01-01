//! A temporary test host for the library entry point. No desktop code.
use bae_hub::{Access, HubConfig, TokenConfig};
fn main() {
    let mut cfg = HubConfig::new("bae-hub-data");
    cfg.listen = std::env::var("BAE_HUB_LISTEN").unwrap().parse().unwrap();
    cfg.tokens.push(TokenConfig {
        name: "env".into(),
        token: std::env::var("BAE_HUB_TOKEN").unwrap(),
        access: Access::Write,
        projects: None,
    });
    let server = bae_hub::start(cfg).expect("start");
    let mut end = String::new();
    std::io::stdin().read_line(&mut end).unwrap();
    server.shutdown();
}
