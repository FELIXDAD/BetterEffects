//! Blocking server-picker operations. Called on a worker, never by the painter.
use super::*;
use bae_sync::SyncError;
use bae_ui_collab::{HubPage, HubRequest, HubRow};

const UNAVAILABLE: &str = "Could not connect. Check the address and certificate.";
const CREDENTIALS: &str = "Enter the server password.";
const STORAGE: &str = "Could not save server settings.";

fn error(e: SyncError) -> &'static str {
    match e {
        SyncError::HubRefused { status: 401, .. } => CREDENTIALS,
        SyncError::HubRefused { status: 403, .. } => "You do not have permission.",
        SyncError::HubRefused { status: 409, .. } => "That name is taken. Choose another.",
        SyncError::HubRefused { status: 400, .. } => "Choose another project name.",
        _ => UNAVAILABLE,
    }
}

pub fn run(req: HubRequest) -> Result<HubPage, &'static str> {
    let path = bae_platform::AppDirs::resolve()
        .map_err(|_| STORAGE)?
        .state_file("recent-servers.json");
    let mut recent: Vec<String> = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if matches!(req, HubRequest::Recent) {
        return Ok(HubPage::Recent(recent));
    }
    let HubRequest::Connect {
        address,
        password,
        fingerprint,
        create,
    } = req
    else {
        if let HubRequest::Forget(address) = req {
            let address = authority(&address).map_err(|_| UNAVAILABLE)?;
            forget_trust(&address).map_err(|_| STORAGE)?;
            recent.retain(|a| a != &address);
            save(&path, &recent)?;
        }
        return Ok(HubPage::Forgotten(recent));
    };
    let address = authority(&address).map_err(|_| "Enter a server name or wss:// address.")?;
    install();
    if let Some(new) = probe(&address).map_err(|e| {
        if e.to_string() == "The server certificate changed." {
            "The certificate changed. Check with the server owner before resetting trust in Server Settings."
        } else { UNAVAILABLE }
    })? {
        if fingerprint.is_none() {
            return Ok(HubPage::Confirm(new));
        }
        if fingerprint != Some(new.clone()) {
            return Err("The server certificate changed.");
        }
        confirm(&address, &new).map_err(|_| STORAGE)?;
    } else if fingerprint.is_some() {
        return Err("The server certificate changed.");
    }
    let url = format!("wss://{address}/");
    if let Some(name) = create {
        let saved = TOKENS.lock().unwrap().get(&address).cloned().flatten();
        let p = bae_sync::create_hub_project(&url, saved.as_deref(), name.trim(), TIMEOUT)
            .map_err(error)?;
        return Ok(HubPage::Created(p.id, p.name));
    }
    let typed = (!password.is_empty()).then_some(password.as_str());
    let list = |key: Option<&str>| bae_sync::hub_catalog(&url, key, TIMEOUT);
    let catalog = match list(typed) {
        Err(SyncError::HubRefused { status: 401, .. }) if typed.is_none() => {
            let saved = token(&address)
                .filter(|s| !s.is_empty())
                .ok_or(CREDENTIALS)?;
            list(Some(&saved)).map_err(error)?
        }
        other => other.map_err(error)?,
    };
    let saved = typed.is_none_or(|s| remember_token(&address, s).is_ok());
    recent.retain(|a| a != &address);
    recent.insert(0, address);
    recent.truncate(20);
    save(&path, &recent)?;
    let rows = catalog
        .projects
        .into_iter()
        .map(|p| HubRow {
            id: p.id,
            name: p.name,
            peers: p.peers,
            date: if p.modified == 0 {
                String::new()
            } else {
                bae_ui_collab::local_time(
                    i64::try_from(p.modified)
                        .unwrap_or_default()
                        .saturating_mul(1000),
                )
            },
        })
        .collect();
    Ok(HubPage::List {
        recent,
        rows,
        writable: catalog.writable,
        saved,
    })
}

fn save(path: &std::path::Path, recent: &[String]) -> Result<(), &'static str> {
    bae_platform::settings::write_atomic(path, &serde_json::to_vec(recent).map_err(|_| STORAGE)?)
        .map_err(|_| STORAGE)
}

#[test]
fn the_picker_never_echoes_a_server_message_or_a_password() {
    for status in [400, 401, 403, 409, 500] {
        let message = error(SyncError::HubRefused {
            status,
            message: "private details".into(),
        });
        assert!(!message.contains("private details"));
        if status == 401 {
            assert_eq!(message, CREDENTIALS);
        }
    }
}

#[test]
fn server_history_contains_only_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("servers.json");
    let list = vec![authority("wss://studio.example").unwrap()];
    save(&path, &list).unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        r#"["studio.example:7341"]"#
    );
}
