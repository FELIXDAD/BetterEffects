use bae_model::{AuthorId, CommandRegistry, Stage};
use bae_sync::{ClientId, History, HistoryRetention, ProjectVersion, Retention};
use serde_json::json;
use std::time::Duration;

#[test]
fn older_files_are_unchanged_and_explicit_all_survives_reopen() {
    let mut h = History::new();
    let user = AuthorId::system();
    let old = h.version();
    assert_eq!(h.retention(), None);
    assert_eq!(h.version(), old);
    h.set_retention(&user, HistoryRetention::All).unwrap();
    let saved = History::from_snapshot(&h.export_snapshot().unwrap()).unwrap();
    assert_eq!(saved.retention(), Some(HistoryRetention::All));
    let last = *Retention::default().tiers.last().map(|t| &t.until).unwrap();
    assert_eq!(last, Duration::from_secs(180 * 86400));
}

#[test]
fn missing_peer_limits_the_cut_until_explicitly_excused() {
    let mut h = History::new();
    let user = AuthorId::system();
    let client = ClientId::new("other").unwrap();
    let mut s = Stage::new();
    h.set_retention(&user, HistoryRetention::Hour).unwrap();
    h.note_reader(&user, &client, "Bob").unwrap();
    CommandRegistry::with_builtins()
        .execute(
            &mut s,
            &user,
            "prim.create",
            json!({"path":"/A","prim_type":"Comp"}),
        )
        .unwrap();
    let here = ProjectVersion::current(&s);
    assert_eq!(
        h.blockers(&here),
        vec![("other".to_string(), "Bob".to_string())]
    );
    assert!(h.stop_waiting(&user, "other", &here).unwrap());
    assert!(h.blockers(&here).is_empty());
    assert!(!h.stop_waiting(&user, "other", &here).unwrap());
    h.confirm_read(&user, &client, "Bob", &here).unwrap();
    assert!(h.blockers(&here).is_empty());
    CommandRegistry::with_builtins()
        .execute(
            &mut s,
            &user,
            "prim.create",
            json!({"path":"/B","prim_type":"Comp"}),
        )
        .unwrap();
    assert_eq!(h.blockers(&ProjectVersion::current(&s)).len(), 1);
    let unchanged = h.version();
    h.confirm_read(&user, &client, "Bob", &here).unwrap();
    assert_eq!(h.version(), unchanged);
}
