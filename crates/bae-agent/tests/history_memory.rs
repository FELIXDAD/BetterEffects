//! An isolated process supplies the same failing memory check to all callers.
use bae_agent::{BaeMcpServer, Content, McpOptions, Permission, Workspace};
use bae_model::{AuthorId, Op, PrimPath, Project};
use bae_sync::{DetachedMerge, Line, Prefer, ProjectVersion, SyncError, activity, history};
use serde_json::json;

const LOW: &str = "Not enough memory to open an older version.";

fn guard<T>(result: Result<T, SyncError>) {
    assert!(matches!(result, Err(SyncError::HistoryMemory(ref msg)) if msg == LOW));
}

#[test]
fn low_memory_prevents_replay_without_blocking_a_current_mirror() {
    let ws = Workspace::new(Project::new()).shared();
    let server = BaeMcpServer::new(
        ws.clone(),
        McpOptions {
            agent_name: Some("review".into()),
            permission: Permission::AnyLayer,
            autosave: false,
            as_user: true,
            ..McpOptions::default()
        },
    );
    let call = |tool: &str, args, fails| {
        let result = server.call(tool, args);
        let text: String = result
            .content
            .iter()
            .filter_map(|c| match c {
                Content::Text(t) => Some(t.as_str()),
                Content::Image { .. } => None,
            })
            .collect();
        assert_eq!(result.is_error, fails, "{tool}: {text}");
        if fails {
            assert!(text.contains(LOW), "{tool}: {text}");
        }
    };
    call(
        "prim_create",
        json!({"path":"/comps","prim_type":"Folder"}),
        false,
    );
    call("history_checkpoint", json!({"name":"One","note":""}), false);
    let cp = ws.lock().history.named_checkpoints(&Line::Main).remove(0);
    history::install_memory_check(|_| Err(LOW.into()));
    let before = history::replays_on_this_thread();
    call("stage_describe", json!({"checkpoint":cp.id.0}), false);
    call(
        "prim_create",
        json!({"path":"/comps/main","prim_type":"Comp"}),
        false,
    );
    call("stage_describe", json!({"checkpoint":cp.id.0}), true);
    call("history_revert", json!({"checkpoint":cp.id.0}), true);
    call(
        "history_revert",
        json!({"checkpoint":cp.id.0,"prim":"/comps/main"}),
        true,
    );

    let mut locked = ws.lock();
    let stage = &mut locked.project.stage;
    let now = ProjectVersion::current(stage);

    let detached = DetachedMerge::new(stage, cp.version.clone());
    guard(
        std::thread::spawn(move || detached.summarize())
            .join()
            .unwrap(),
    );
    guard(bae_sync::fork(stage, &now, stage.layer_stack()));
    let author = AuthorId::new("user:review").unwrap();
    guard(bae_sync::prepare_merge(
        stage,
        &Line::Main,
        stage,
        Prefer::Source,
        &author,
        "merge",
    ));
    let mut log = activity::Activity::new();
    log.update(stage);
    let latest = log.entries().remove(0);
    guard(activity::undo_one(stage, &author, "undo", &latest));
    assert_eq!(history::replays_on_this_thread(), before);
    assert_eq!(ProjectVersion::current(stage), now);
    // Ctrl+Z uses the author's undo stack even if every history read
    // would be refused. Neither undo nor redo may rebuild a checkpoint.
    let path = PrimPath::new("/comps/main").unwrap();
    // MCP authored the prim on its own sublayer, not the UI edit target.
    let layer = stage
        .sublayers()
        .find(|l| l.spec(&path).is_some())
        .unwrap()
        .id()
        .clone();
    stage
        .transact(&author, "remove", |tx| {
            tx.apply_to(&layer, Op::DeletePrim { path: path.clone() })
        })
        .unwrap();
    assert!(!stage.has_prim(&path));
    stage.undo(&author).unwrap();
    assert!(stage.has_prim(&path));
    stage.redo(&author).unwrap();
    assert!(!stage.has_prim(&path));
    assert_eq!(history::replays_on_this_thread(), before);
}
