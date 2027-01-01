use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Default)]
struct Memory {
    values: Mutex<BTreeMap<String, Vec<u8>>>,
    locked: bool,
}

impl Keys for Memory {
    fn insert(&self, id: &str, secret: &[u8]) -> Result<(), Error> {
        if self.locked {
            return Err(Error::Keychain);
        }
        let old = self
            .values
            .lock()
            .unwrap()
            .insert(id.into(), secret.to_vec());
        assert!(old.is_none());
        Ok(())
    }

    fn read(&self, id: &str) -> Result<Vec<u8>, Error> {
        self.values
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or(Error::Keychain)
    }

    fn delete(&self, id: &str) -> Result<(), Error> {
        self.values.lock().unwrap().remove(id);
        Ok(())
    }
}

fn server() -> Place {
    Place::Hub("studio.test:7341".into())
}

#[test]
fn remember_and_reopen_without_leaking_keys() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let key = "private-test-password";
    let id = book.remember("A", server(), "Film", Some(key)).unwrap();
    book.rename(id, "Team A").unwrap();
    book.pin(id, true).unwrap();
    let folder = Place::Folder(dir.path().join("share"));
    book.remember("B", folder, "First.bae", None).unwrap();
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    assert_eq!(book.entries().len(), 2);
    assert_eq!(book.entries()[0].name, "Team A");
    assert!(book.entries()[0].pinned);
    assert_eq!(book.secret(id).unwrap().as_deref(), Some(key));
    let bytes = std::fs::read_to_string(dirs.config_file("teams.json")).unwrap();
    assert!(!bytes.contains(key));
    assert!(!format!("{:?}", book.entries()).contains("studio.test"));
    assert!(
        keys.values
            .lock()
            .unwrap()
            .keys()
            .all(|k| !k.contains("studio.test"))
    );
    let next = book
        .remember("ignored", server(), "Next", Some("next-key"))
        .unwrap();
    assert_eq!(next, id);
    assert_eq!(book.entries()[0].project, "Next");
    assert_eq!(book.entries()[0].name, "Team A");
    assert_eq!(keys.values.lock().unwrap().len(), 1);
    book.remove(id).unwrap();
    assert!(keys.values.lock().unwrap().is_empty());
    assert_eq!(Book::with_keys(&dirs, keys).unwrap().entries().len(), 1);
}

#[test]
fn locked_keychain_never_falls_back_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let mut book = Book::with_keys(
        &dirs,
        Arc::new(Memory {
            locked: true,
            ..Default::default()
        }),
    )
    .unwrap();
    assert_eq!(
        book.remember("Team", server(), "Film", Some("secret")),
        Err(Error::Keychain)
    );
    assert!(book.entries().is_empty());
    assert!(!dirs.config_file("teams.json").exists());
    book.remember("Team", server(), "Film", None).unwrap();
}

#[test]
fn credentials_cannot_be_redirected_by_changing_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let id = book
        .remember("Team", server(), "Film", Some("secret"))
        .unwrap();
    let path = dirs.config_file("teams.json");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("studio.test", "another.test")).unwrap();
    let changed = Book::with_keys(&dirs, keys).unwrap();
    assert_eq!(changed.secret(id), Err(Error::Keychain));
}

#[test]
fn invalid_authorities_and_uncommitted_secrets_are_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    for host in [
        "a:b@host:7341",
        "host:80/?token=test",
        "host:7341#secret",
        "a:0",
        "127.0.0.1:99999",
    ] {
        assert_eq!(
            book.remember("x", Place::Hub(host.into()), "Film", Some("key")),
            Err(Error::Invalid)
        );
    }
    std::fs::create_dir_all(dirs.config_file("teams.json")).unwrap();
    assert_eq!(
        book.remember("x", server(), "Film", Some("key")),
        Err(Error::Settings)
    );
    assert!(book.entries().is_empty());
    assert!(keys.values.lock().unwrap().is_empty());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "uses the isolated CI user's credential store"]
fn system_credential_round_trip() {
    let account = Uuid::new_v4().simple().to_string();
    let value = Uuid::new_v4();
    SystemKeys.insert(&account, value.as_bytes()).unwrap();
    let read = SystemKeys.read(&account);
    SystemKeys.delete(&account).unwrap();
    assert!(read.is_ok_and(|bytes| bytes == value.as_bytes()));
    assert_eq!(SystemKeys.read(&account), Err(Error::Keychain));
}

#[test]
fn invitations_to_two_projects_keep_separate_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let place = Place::Secure(Peer::new(vec!["studio.test:7341".into()], "a".repeat(64)));
    let first = book
        .remember("Team A", place.clone(), "A", Some("first"))
        .unwrap();
    let second = book
        .remember("Team B", place.clone(), "B", Some("second"))
        .unwrap();
    assert_ne!(first, second);
    let before = keys.values.lock().unwrap().clone();
    assert_eq!(book.remember("A", place, "A", Some("first")), Ok(first));
    assert_eq!(*keys.values.lock().unwrap(), before);
    let book = Book::with_keys(&dirs, keys).unwrap();
    assert_eq!(book.secret(first).unwrap().as_deref(), Some("first"));
    assert_eq!(book.secret(second).unwrap().as_deref(), Some("second"));
    assert_eq!(book.entries()[0].name, "Team A");
}

#[test]
fn renewed_invitation_updates_the_setup_version_without_losing_the_team() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let place = |version: Option<&str>| {
        let mut peer = Peer::new(vec!["studio.test:7341".into()], "a".repeat(64));
        peer.version = version.map(str::to_owned);
        Place::Secure(peer)
    };
    let id = book
        .remember("Studio", place(Some("0.2.17")), "film", Some("first"))
        .unwrap();
    book.pin(id, true).unwrap();
    for (version, key) in [
        (Some("0.2.18"), "second"),
        (Some("0.2.19"), "second"),
        (None, "second"),
    ] {
        assert_eq!(
            book.remember("film", place(version), "film", Some(key)),
            Ok(id)
        );
    }
    let book = Book::with_keys(&dirs, keys).unwrap();
    let [team] = book.entries() else {
        panic!("expected one team")
    };
    let Place::Secure(peer) = &team.place else {
        panic!("expected a secure team")
    };
    assert!(team.pinned && team.name == "Studio");
    assert_eq!(peer.version.as_deref(), Some("0.2.19"));
    assert_eq!(book.secret(id).unwrap().as_deref(), Some("second"));
}

#[test]
fn a_local_service_can_move_adapters_without_retargeting_an_invited_team() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let local = |address: &str| {
        let mut peer = Peer::new(vec![address.into()], "b".repeat(64));
        peer.hosted = true;
        peer.host_dir = Some(dirs.data.clone());
        Place::Secure(peer)
    };
    let id = book
        .remember("A", local("192.168.10.2:7341"), "A", Some("first"))
        .unwrap();
    let guest = Place::Secure(Peer::new(vec!["192.168.10.2:7341".into()], "b".repeat(64)));
    let guest_id = book.remember("Guest", guest, "A", Some("second")).unwrap();
    assert_ne!(id, guest_id);
    let next = local("192.168.10.3:7341");
    assert_eq!(book.remember("A", next.clone(), "A", Some("first")), Ok(id));
    let book = Book::with_keys(&dirs, keys).unwrap();
    assert_eq!(book.entries().len(), 2);
    assert!(book.entries()[0].place == next);
    assert_eq!(book.secret(id).unwrap().as_deref(), Some("first"));
    assert_eq!(book.secret(guest_id).unwrap().as_deref(), Some("second"));
    let Place::Secure(peer) = &book.entries()[0].place else {
        unreachable!()
    };
    assert!(peer.hosted && peer.host_dir.is_none());
}

#[test]
fn only_an_owner_server_is_reused_and_the_last_destination_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(dir.path());
    let keys = Arc::new(Memory::default());
    let mut book = Book::with_keys(&dirs, keys.clone()).unwrap();
    let remote = || Peer::new(vec!["studio.test:443".into()], "a".repeat(64));
    let local = || {
        let mut p = Peer::new(vec!["192.168.10.2:7341".into()], "b".repeat(64));
        p.hosted = true;
        p.share_name = Some("Local".into());
        Place::Secure(p)
    };
    book.remember("Incoming", Place::Secure(remote()), "A", Some("invited"))
        .unwrap();
    assert!(book.server().is_none() && book.share_locally());
    let mut owner = remote();
    owner.managed = true;
    owner.share_name = Some("Main".into());
    let id = book
        .remember("Main", Place::Secure(owner.clone()), "A", Some("owner"))
        .unwrap();
    assert_eq!(book.server().unwrap().id, id);
    assert!(!book.share_locally());
    book.remember("Local", local(), "Local", Some("local"))
        .unwrap();
    owner.share_name = None;
    book.remember("Main", Place::Secure(owner.clone()), "A", Some("owner"))
        .unwrap();
    let mut book = Book::with_keys(&dirs, keys).unwrap();
    assert!(book.share_locally());
    assert_eq!(book.server().unwrap().id, id);
    owner.share_name = Some("Main".into());
    book.remember("Main", Place::Secure(owner), "A", Some("owner"))
        .unwrap();
    assert!(!book.share_locally());
    book.remove(id).unwrap();
    assert!(book.share_locally() && book.server().is_none());
}
