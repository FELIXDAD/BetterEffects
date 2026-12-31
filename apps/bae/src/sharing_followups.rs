//! #1056: what the review of the hub and shared-folder work (#864, #865,
//! #901) left for the app: a reconnect that never catches up, the toolbar's
//! notes, a selection too large to send, and sharing a folder on a NAS that
//! went away.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bae_sync::ClientId;
use bae_ui::Invocation;

use crate::collab::{SyncView, sync_notes, sync_view};
use crate::document::{Document, Outcome};

const LONG: Duration = Duration::from_secs(60);

fn run(doc: &mut Document, id: &str, params: serde_json::Value) {
    let out = doc.run(&Invocation::with_params(id, params));
    assert!(matches!(out, Outcome::Changed), "{id}: {out:?}");
}

fn online(doc: &Document) -> bool {
    doc.sharing()
        .and_then(|s| s.connection())
        .is_some_and(|c| c.is_online())
}

fn pump_until(docs: &mut [&mut Document], done: impl Fn(&[&mut Document]) -> bool) {
    let deadline = Instant::now() + LONG;
    while !done(docs) {
        assert!(
            Instant::now() < deadline,
            "the shared documents never got there"
        );
        for doc in docs.iter_mut() {
            doc.pump_sync();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn stop(doc: &mut Document) {
    doc.stop_sharing();
    let deadline = Instant::now() + Duration::from_secs(10);
    doc.wait_own_link(deadline);
    doc.wait_other_links(deadline);
}

/// A hub that takes and sends at most 256 KiB in one message.
fn small_hub(data: &std::path::Path) -> bae_hub::RunningHub {
    let mut config = bae_hub::HubConfig::new(data);
    config.listen = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
    config.anonymous = bae_hub::Anonymous::Write;
    config.limits.max_message = 256 << 10;
    config.limits.max_incoming = 256 << 10;
    bae_hub::start(config).unwrap()
}

fn join(doc: &mut Document, hub: &bae_hub::RunningHub, client: &str) {
    doc.share_hub(
        &hub.local_addr().to_string(),
        "film",
        None,
        ClientId::new(client).unwrap(),
        Arc::new(|| {}),
    );
}

/// Alice's `root` grew past the hub's message limit in smaller edits, which
/// the hub has: a newcomer never gets it in one message (the hub skips it).
fn alice_with_a_large_root(hub: &bae_hub::RunningHub) -> Document {
    let mut alice = Document::new(None);
    run(
        &mut alice,
        "prim.create",
        serde_json::json!({ "path": "/Notes", "prim_type": "Comp" }),
    );
    join(&mut alice, hub, "alice");
    pump_until(&mut [&mut alice], |d| online(d[0]) && !d[0].is_dirty());
    for i in 0..4 {
        let text: String = (0..100 << 10)
            .map(|n| char::from(b'a' + ((n * 7 + i) % 26) as u8))
            .collect();
        run(
            &mut alice,
            "attr.set",
            serde_json::json!({ "path": "/Notes", "attr": format!("note{i}"),
                "value": { "type": "string", "value": text } }),
        );
        pump_until(&mut [&mut alice], |d| !d[0].is_dirty());
    }
    alice
}

/// #1056 (hub P2-2, nit-5, folder P2-3): the hub cannot send a sublayer
/// to a newcomer. The toolbar says it waits for the hub's changes once that
/// lasted a few seconds, not at once, and not working offline. After a
/// reconnect the link never catches up: the conflict notices resume after
/// the catch-up timeout instead of staying off for good.
#[test]
fn a_reconnect_that_never_catches_up_does_not_keep_the_notices_off() {
    let data = tempfile::tempdir().unwrap();
    let hub = small_hub(data.path());
    let mut alice = alice_with_a_large_root(&hub);
    let mut bob = Document::new(None);
    bob.set_catch_up_timeout(Duration::from_millis(500));
    join(&mut bob, &hub, "bob");
    pump_until(&mut [&mut bob], |d| online(d[0]));
    let behind_from = Instant::now();
    pump_until(&mut [&mut bob], |d| {
        sync_view(d[0]).is_some_and(|v| v.pending_download)
    });
    assert!(
        behind_from.elapsed() >= Duration::from_secs(2),
        "shown at once"
    );
    let view = sync_view(&bob).unwrap();
    assert_eq!(sync_notes(&view)[0], crate::collab::PENDING_DOWNLOAD);

    bob.work_offline();
    let view = sync_view(&bob).unwrap();
    assert!(!view.pending_download && sync_notes(&view).is_empty());
    bob.work_online();
    pump_until(&mut [&mut bob], |d| online(d[0]));
    assert!(bob.catching_up());
    // Never caught up (the hub cannot send `root`): given up after the
    // timeout, so the notices resume.
    pump_until(&mut [&mut bob], |d| !d[0].catching_up());
    stop(&mut alice);
    stop(&mut bob);
}

/// #1056 (hub P2-3): a selection too large to send is told (spec 7.9): the
/// others see our last presence, then not us.
#[test]
fn a_selection_too_large_to_send_is_told() {
    let data = tempfile::tempdir().unwrap();
    let hub = small_hub(data.path());
    let mut bob = Document::new(None);
    join(&mut bob, &hub, "bob");
    pump_until(&mut [&mut bob], |d| online(d[0]));
    let selection: Vec<bae_model::PrimPath> = (0..20_000)
        .map(|i| format!("/comps/Main/layers/Layer_{i:05}").parse().unwrap())
        .collect();
    bob.sharing_mut()
        .and_then(|s| s.connection_mut())
        .unwrap()
        .set_presence(bae_sync::PresenceState {
            name: "Bob".into(),
            selection,
            ..Default::default()
        });
    pump_until(&mut [&mut bob], |d| {
        sync_view(d[0]).is_some_and(|v| v.presence_too_large)
    });
    let view = sync_view(&bob).unwrap();
    assert_eq!(sync_notes(&view), [crate::collab::PRESENCE_TOO_LARGE]);
    stop(&mut bob);
}

/// #1056 (folder nit-4): the toolbar keeps the link's state and adds what
/// needs attention; a version history too large to sync is named apart
/// from sublayers (spec 7.9); online notes are not shown offline.
#[test]
fn the_toolbar_notes_follow_the_state() {
    let view = |too_large, history, pending, presence, status| SyncView {
        place: crate::document::SharedPlace::Folder("Film.bae".into()),
        read_only: false,
        status,
        last_error: None,
        not_written: 0,
        folder_write_failed: false,
        pending_download: pending,
        too_large,
        history_too_large: history,
        presence_too_large: presence,
    };
    use crate::collab::{HISTORY_TOO_LARGE, TOO_LARGE};
    let mut denied = view(false, false, false, false, None);
    denied.read_only = true;
    assert_eq!(
        sync_notes(&denied),
        ["You can only read this shared folder. Others can't see your edits."]
    );
    denied.place = crate::document::SharedPlace::Hub {
        address: "localhost".into(),
        project: "film".into(),
    };
    assert!(sync_notes(&denied).is_empty());
    assert!(sync_notes(&view(false, false, false, false, None)).is_empty());
    assert_eq!(
        sync_notes(&view(true, true, true, true, None)),
        [TOO_LARGE, HISTORY_TOO_LARGE],
        "working offline: only what stays on this computer"
    );
    assert_eq!(
        sync_notes(&view(false, true, false, false, None)),
        [HISTORY_TOO_LARGE]
    );
}

const WRITE_WARNING: &str =
    "Your edits weren't written to the shared folder. Others can't see them.";

#[test]
fn the_folder_write_warning_lasts_until_the_edit_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.bae");
    let log = path.join("updates/root/author.log");
    let mut doc = Document::new(None);
    doc.save_as_folder(&path).unwrap();
    doc.share(ClientId::new("author").unwrap(), Arc::new(|| {}))
        .unwrap();
    let comp = |name| serde_json::json!({"path": name, "prim_type": "Comp"});
    run(&mut doc, "prim.create", comp("/First"));
    let on_disk = |name: &str| {
        Document::load_with_logs(&path)
            .is_ok_and(|opened| opened.project.stage.has_prim(&name.parse().unwrap()))
    };
    pump_until(&mut [&mut doc], |d| {
        online(d[0]) && log.is_file() && on_disk("/First")
    });
    let original = log.metadata().unwrap().permissions();
    let mut denied = original.clone();
    denied.set_readonly(true);
    std::fs::set_permissions(&log, denied).unwrap();
    if std::fs::OpenOptions::new().append(true).open(&log).is_ok() {
        // A privileged account can still write this log.
        std::fs::set_permissions(&log, original).unwrap();
        stop(&mut doc);
        return;
    }
    run(&mut doc, "prim.create", comp("/Next"));
    pump_until(&mut [&mut doc], |d| !online(d[0]));
    let notes = sync_notes(&sync_view(&doc).unwrap());
    std::fs::set_permissions(&log, original).unwrap();
    assert_eq!(notes, [WRITE_WARNING]);
    pump_until(&mut [&mut doc], |d| {
        online(d[0]) && sync_notes(&sync_view(d[0]).unwrap()).is_empty()
    });
    assert!(
        on_disk("/Next"),
        "the warning cleared before the edit was written"
    );
    stop(&mut doc);
}

/// #1056 (folder P2-2): sharing a folder that is no project folder any more
/// (the empty mount point an unmounted share leaves) makes nothing there: a
/// link would take it for a new project. Not with an edit to send either. Once
/// the project is back, what was done meanwhile arrives.
#[test]
fn sharing_an_empty_mount_point_makes_nothing_there() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.bae");
    let away = dir.path().join("Unmounted.bae");
    let empty = || std::fs::read_dir(&path).unwrap().next().is_none();
    let mut doc = Document::new(None);
    doc.save_as_folder(&path).unwrap();
    std::fs::rename(&path, &away).unwrap();
    std::fs::create_dir(&path).unwrap();
    doc.share(ClientId::new("alice").unwrap(), Arc::new(|| {}))
        .unwrap();
    let refused = |docs: &[&mut Document]| {
        assert!(!online(docs[0]));
        let link = docs[0].sharing().unwrap().connection().unwrap();
        matches!(
            link.status().state,
            bae_sync::ConnectionState::Offline { .. }
        )
    };
    pump_until(&mut [&mut doc], refused);
    assert!(empty());
    let comp = serde_json::json!({"path": "/Comp", "prim_type": "Comp"});
    run(&mut doc, "prim.create", comp);
    doc.pump_sync();
    pump_until(&mut [&mut doc], refused);
    assert!(empty());
    assert!(doc.is_dirty(), "the edit is in no file");
    assert!(sync_notes(&sync_view(&doc).unwrap()).is_empty());

    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&away, &path).unwrap();
    pump_until(&mut [&mut doc], |d| online(d[0]) && !d[0].is_dirty());
    assert!(path.join("updates").is_dir());
    stop(&mut doc);
}

/// A project folder nobody shares yet that may not be written (on a read-only
/// share): it opens as it is, not as one that may only be read, and what is
/// edited is an unsaved change.
#[cfg(unix)]
#[test]
fn a_folder_nobody_shares_that_cannot_be_written_is_edited_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.bae");
    let may =
        |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    let comp = |name: &str| serde_json::json!({"path": name, "prim_type": "Comp"});
    Document::new(None).save_as_folder(&path).unwrap();
    may(0o555);
    let mut doc = Document::new(None);
    doc.open(&path).unwrap();
    doc.share(ClientId::new("alice").unwrap(), Arc::new(|| {}))
        .unwrap();
    pump_until(&mut [&mut doc], |d| d[0].sharing().is_none());
    assert!(!doc.read_only() && !doc.is_dirty());
    run(&mut doc, "prim.create", comp("/Comp"));
    assert!(doc.is_dirty());

    // Edited before the link knew.
    doc.open(&path).unwrap();
    doc.share(ClientId::new("alice").unwrap(), Arc::new(|| {}))
        .unwrap();
    run(&mut doc, "prim.create", comp("/Comp"));
    pump_until(&mut [&mut doc], |d| d[0].sharing().is_none());
    assert!(doc.is_dirty());
    may(0o755);
    assert!(!path.join("updates").exists());
}

#[test]
fn server_log_survives_an_offline_restart_and_merges_both_authors() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("mirror.bae");
    let remote = dir.path().join("remote");
    let hub = small_hub(&remote);
    let addr = hub.local_addr();
    let mut alice = Document::new(None);
    alice.save_as_folder(&local).unwrap();
    let connect = |doc: &mut Document| {
        doc.join_hub(
            &addr.to_string(),
            "film",
            None,
            ClientId::new("alice").unwrap(),
            Arc::new(|| {}),
        );
        doc.mirror_hub(true, true);
    };
    let has = |doc: &Document, name: &str| doc.stage().prim(&name.parse().unwrap()).is_some();
    let create = |doc: &mut Document, path: &str| {
        run(
            doc,
            "prim.create",
            serde_json::json!({"path": path, "prim_type": "Comp"}),
        );
    };
    connect(&mut alice);
    pump_until(&mut [&mut alice], |d| online(d[0]) && !d[0].is_dirty());
    hub.shutdown();
    pump_until(&mut [&mut alice], |d| !online(d[0]));
    create(&mut alice, "/Offline");
    alice.pump_sync();
    stop(&mut alice);
    drop(alice);

    let mut alice = Document::new(None);
    alice.open_with_logs(&local).unwrap();
    assert!(
        has(&alice, "/Offline"),
        "offline edit missing after restart"
    );
    connect(&mut alice);
    create(&mut alice, "/Tomorrow");
    let mut cfg = bae_hub::HubConfig::new(&remote);
    cfg.listen = addr;
    cfg.anonymous = bae_hub::Anonymous::Write;
    let hub = bae_hub::start(cfg).unwrap();
    let mut bob = Document::new(None);
    join(&mut bob, &hub, "bob");
    create(&mut bob, "/Bob");
    pump_until(&mut [&mut alice, &mut bob], |d| {
        d.iter()
            .all(|doc| has(doc, "/Offline") && has(doc, "/Tomorrow") && has(doc, "/Bob"))
    });
    stop(&mut alice);
    stop(&mut bob);
    let mut again = Document::new(None);
    again.open_with_logs(&local).unwrap();
    assert!(has(&again, "/Bob") && has(&again, "/Tomorrow"));
}

#[test]
fn five_minute_offline_sync() {
    let dir = tempfile::tempdir().unwrap();
    let remote = dir.path().join("remote");
    let hub = small_hub(&remote);
    let addr = hub.local_addr();
    let mut a = Document::new(None);
    let mut b = Document::new(None);
    join(&mut a, &hub, "a");
    join(&mut b, &hub, "b");
    pump_until(&mut [&mut a, &mut b], |d| d.iter().all(|doc| online(doc)));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        a.pump_sync();
        b.pump_sync();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(online(&a) && online(&b));
    hub.shutdown();
    pump_until(&mut [&mut a, &mut b], |d| d.iter().all(|doc| !online(doc)));
    for (doc, path) in [(&mut a, "/Alice"), (&mut b, "/Bob")] {
        run(
            doc,
            "prim.create",
            serde_json::json!({"path": path, "prim_type": "Comp"}),
        );
        doc.pump_sync();
    }
    let mut cfg = bae_hub::HubConfig::new(&remote);
    cfg.listen = addr;
    cfg.anonymous = bae_hub::Anonymous::Write;
    let resume = Instant::now();
    let hub = bae_hub::start(cfg).unwrap();
    pump_until(&mut [&mut a, &mut b], |d| {
        d.iter().all(|doc| {
            ["/Alice", "/Bob"]
                .iter()
                .all(|p| doc.stage().prim(&p.parse().unwrap()).is_some())
        })
    });
    eprintln!(
        "after 300 s, both offline edits recovered in {:?}",
        resume.elapsed()
    );
    stop(&mut a);
    stop(&mut b);
    hub.shutdown();
}
