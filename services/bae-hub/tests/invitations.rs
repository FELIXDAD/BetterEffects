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

#[test]
fn shared_counter_survives_restart_and_removal_disconnects_only_one_member() {
    let data = tempfile::tempdir().unwrap();
    let hub = start(config(data.path()));
    let addr = hub.local_addr();
    let pass = issue(addr, 2);
    let code = pass["code"].as_str().unwrap();
    let ticket = pass["ticket"].as_str().unwrap();
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
    let (status, first) = post(addr, None, redeem(code));
    assert_eq!(status, 200);
    let first_key = first["key"].as_str().unwrap();
    let file = std::fs::read_to_string(data.path().join("members.json")).unwrap();
    assert!(
        !file.contains(first_key)
            && !file.contains(ticket)
            && !file.contains(&format!("\"{code}\""))
    );
    hub.shutdown();
    let hub = start(config(data.path()));
    let addr = hub.local_addr();
    let (status, second) = post(addr, None, redeem(ticket));
    assert_eq!(status, 200);
    let second_key = second["key"].as_str().unwrap();
    assert!(first_key != second_key);
    assert_eq!(post(addr, None, redeem(code)).0, 410);
    assert_eq!(post(addr, None, redeem(ticket)).0, 410);
    let mut active = connect(addr, "film", Some(first_key)).unwrap();
    assert!(connect(addr, "unrelated", Some(first_key)).is_err());
    assert_eq!(post(addr, Some(first_key), invite(1)).0, 403);
    let list = json!({"op":"members","project":"film"});
    let (status, members) = post(addr, Some(WRITE), list.clone());
    assert_eq!(status, 200);
    assert_eq!(members["members"].as_array().unwrap().len(), 2);
    assert!(!members.to_string().contains(first_key));
    let remove = json!({"op":"remove","project":"film","id":first["id"]});
    assert_eq!(post(addr, Some(second_key), remove.clone()).0, 403);
    assert_eq!(post(addr, Some(WRITE), remove).0, 200);
    let end = Instant::now() + Duration::from_secs(4);
    while active.recv().is_ok() {
        assert!(Instant::now() < end, "removed member stayed connected");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(connect(addr, "film", Some(first_key)).is_err());
    assert!(connect(addr, "film", Some(second_key)).is_ok());
    assert!(connect(addr, "film", Some(WRITE)).is_ok());
    assert!(connect(addr, "film", Some(READ)).is_ok());
    hub.shutdown();
    let hub = start(config(data.path()));
    assert!(connect(hub.local_addr(), "film", Some(first_key)).is_err());
    assert_eq!(
        post(hub.local_addr(), Some(WRITE), list).1["members"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn single_use_is_atomic_and_pairing_stops_after_five_failures() {
    let data = tempfile::tempdir().unwrap();
    let hub = start(config(data.path()));
    let addr = hub.local_addr();
    let pass = issue(addr, 1);
    let code = pass["code"].as_str().unwrap();
    let ticket = pass["ticket"].as_str().unwrap();
    let mut results = std::thread::scope(|s| {
        let first = s.spawn(|| post(addr, None, redeem(ticket)).0);
        let second = s.spawn(|| post(addr, None, redeem(code)).0);
        [first.join().unwrap(), second.join().unwrap()]
    });
    results.sort();
    assert_eq!(results, [200, 410]);
    let pass = issue(addr, 1);
    let correct = pass["code"].as_str().unwrap();
    let wrong = if correct == "999999" {
        "000000"
    } else {
        "999999"
    };
    // The failed parallel redemption counts too.
    for _ in 0..3 {
        assert_eq!(post(addr, None, redeem(wrong)).0, 410);
    }
    assert_eq!(post(addr, None, redeem(wrong)).0, 429);
    assert_eq!(post(addr, None, redeem(correct)).0, 429);
}

#[test]
fn owner_only_and_bounded_fields() {
    let data = tempfile::tempdir().unwrap();
    let hub = start(config(data.path()));
    let addr = hub.local_addr();
    assert_eq!(post(addr, None, invite(1)).0, 403);
    assert_eq!(post(addr, Some(READ), invite(1)).0, 403);
    assert_eq!(post(addr, Some(WRITE), invite(0)).0, 400);
    for (field, value) in [
        ("hours", json!(0)),
        ("extra", json!(true)),
        ("project", json!("../x")),
        ("access", json!("owner")),
        ("version", json!("1.2.3/invalid")),
        ("version", json!("1".repeat(49))),
    ] {
        let mut bad = invite(1);
        bad[field] = value;
        assert_eq!(post(addr, Some(WRITE), bad).0, 400);
    }
    let mut read = invite(1);
    read["access"] = json!("read");
    read["version"] = json!("0.2.18-rc1");
    let (status, pass) = post(addr, Some(WRITE), read);
    assert_eq!(status, 200);
    let (status, member) = post(addr, None, redeem(pass["ticket"].as_str().unwrap()));
    assert_eq!(status, 200);
    assert_eq!(member["access"], "read");
    assert_eq!(member["version"], "0.2.18-rc1");
    assert!(connect(addr, "film", member["key"].as_str()).is_err());
}

#[test]
fn an_expired_invitation_rejects_both_forms_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let hub = start(config(dir.path()));
    let pass = issue(hub.local_addr(), 3);
    hub.shutdown();

    // Advance only this invitation to expiry. Never change the system clock.
    let path = dir.path().join("members.json");
    let mut records: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    records["invites"][0]["expires"] = json!(0);
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();

    let hub = start(config(dir.path()));
    let addr = hub.local_addr();
    for field in ["ticket", "code"] {
        assert_eq!(
            post(addr, None, redeem(pass[field].as_str().unwrap())).0,
            410
        );
    }
    let list = json!({"op":"members","project":"film"});
    let (status, members) = post(addr, Some(WRITE), list);
    assert_eq!(status, 200);
    assert!(members["members"].as_array().unwrap().is_empty());
    assert_eq!(
        post(
            addr,
            None,
            redeem(issue(addr, 1)["ticket"].as_str().unwrap())
        )
        .0,
        200
    );
}

#[test]
fn moving_a_local_project_retires_grants_and_cannot_restart_the_old_host() {
    use std::net::TcpListener;
    use std::sync::Arc;
    let data = tempfile::tempdir().unwrap();
    let open = || {
        let config = config(data.path());
        let listener = TcpListener::bind(config.listen).unwrap();
        bae_hub::start_secure(config, vec![listener], Arc::new(|s| Some(Box::new(s))))
    };
    let mut hub = open().unwrap();
    let addr = hub.local_addr();
    let pass = issue(addr, 2);
    let (status, data1) = post(addr, None, redeem(pass["code"].as_str().unwrap()));
    assert_eq!(status, 200);
    let current = connect(addr, "film", Some(data1["key"].as_str().unwrap())).unwrap();
    hub.retire_local().unwrap();
    assert!(TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_err());
    drop(current);
    drop(hub);
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("members.json")).unwrap()).unwrap();
    assert_eq!(saved["retired"], true);
    assert_eq!(saved["members"], json!([]));
    assert_eq!(saved["invites"], json!([]));
    assert!(open().is_err());

    let standalone = tempfile::tempdir().unwrap();
    let mut service = start(config(standalone.path()));
    assert!(service.retire_local().is_err());
    assert_eq!(post(service.local_addr(), Some(WRITE), invite(1)).0, 200);
}
