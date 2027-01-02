//! Team management through the public HTTP and WebSocket protocols.
#![cfg(feature = "team")]
mod common;

use bae_sync::Transport;
use common::{READ, WRITE, config, connect, start};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

fn post(addr: SocketAddr, token: Option<&str>, request: Value) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let auth = token
        .map(|s| format!("Authorization: Bearer {s}\r\n"))
        .unwrap_or_default();
    let body = request.to_string();
    write!(stream,"POST /v1/team HTTP/1.1\r\nHost: localhost\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap())
}

fn invite(uses: u16) -> Value {
    json!({"op":"invite","project":"film","hours":24,"access":"write","uses":uses})
}
fn redeem(ticket: &str) -> Value {
    json!({"op":"redeem","project":"film","ticket":ticket,"name":"Editor"})
}
fn issue(addr: SocketAddr, uses: u16) -> Value {
    let (status, response) = post(addr, Some(WRITE), invite(uses));
    assert_eq!(status, 200);
    response
}

// Run the repository's invitation and revocation assertions with the client
// across a veth pair. Only lifecycle messages pass through the scratch dir.
fn signal(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("RUN_DIR").unwrap()).join(name)
}

fn ready(name: &str) {
    std::fs::write(signal(name), b"1").unwrap();
}

fn wait_for(name: &str) {
    let end = Instant::now() + Duration::from_secs(60);
    while !signal(name).exists() {
        assert!(Instant::now() < end, "peer timed out");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn endpoint() -> SocketAddr {
    SocketAddr::from(([10, 87, 19, 1], 7341))
}

#[test]
fn separate_hub() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(dir.path());
    cfg.listen = endpoint();
    let hub = start(cfg);
    ready("listening");
    wait_for("restart");
    hub.shutdown();
    let mut cfg = config(dir.path());
    cfg.listen = endpoint();
    let hub = start(cfg);
    ready("restarted");
    wait_for("tested");
    hub.shutdown();
}

#[test]
fn separate_client() {
    wait_for("listening");
    let addr = endpoint();
    let source = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
    assert_eq!(source.local_addr().unwrap().ip().to_string(), "10.87.19.2");
    drop(source);
    let pass = issue(addr, 8);
    let spare = issue(addr, 3);
    let mut elsewhere = invite(2);
    elsewhere["project"] = json!("elsewhere");
    let (status, other) = post(addr, Some(WRITE), elsewhere);
    assert_eq!(status, 200);
    let join = || {
        let (status, member) = post(addr, None, redeem(pass["ticket"].as_str().unwrap()));
        assert_eq!(status, 200);
        member
    };
    let a = join();
    let b = join();
    let mut survivor = connect(addr, "film", b["key"].as_str()).unwrap();
    let remove = json!({"op":"remove","project":"film","id":a["id"]});
    for key in [None, Some(READ), b["key"].as_str()] {
        assert_eq!(post(addr, key, remove.clone()).0, 403);
        assert_eq!(
            post(addr, key, json!({"op":"members","project":"film"})).0,
            403
        );
    }
    let mut wrong = remove.clone();
    wrong["project"] = json!("elsewhere");
    assert_eq!(post(addr, Some(WRITE), wrong).0, 400);
    let _ = join();
    let (status, reply) = post(addr, Some(WRITE), remove);
    assert_eq!(status, 200);
    for pass in [&pass, &spare] {
        for field in ["ticket", "code"] {
            assert_eq!(
                post(addr, None, redeem(pass[field].as_str().unwrap())).0,
                410
            );
        }
    }
    assert_eq!(reply["invites_revoked"], true);
    for field in ["ticket", "code"] {
        let mut req = redeem(other[field].as_str().unwrap());
        req["project"] = json!("elsewhere");
        assert_eq!(post(addr, None, req).0, 200);
    }
    // A round trip on the original connection, without reconnecting.
    survivor
        .send(bae_sync::Message::hello(
            bae_sync::ClientId::new("other").unwrap(),
            vec![],
        ))
        .unwrap();
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let (_, list) = post(addr, Some(WRITE), json!({"op":"members","project":"film"}));
        if list["clients"]["other"] == b["id"] {
            break;
        }
        survivor.recv().unwrap();
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(survivor);
    ready("restart");
    wait_for("restarted");
    assert_eq!(
        post(addr, None, redeem(pass["ticket"].as_str().unwrap())).0,
        410
    );
    assert!(connect(addr, "film", a["key"].as_str()).is_err());
    assert!(connect(addr, "film", b["key"].as_str()).is_ok());
    ready("tested");
}
