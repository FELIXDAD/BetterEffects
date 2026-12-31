use bae_model::{AuthorId, CommandError, CommandRegistry, PrimPath, Stage};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn command_hook_runs_only_after_success_and_can_revert_the_change() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    bae_model::after_each_command(|tx, since| {
        assert_eq!(since, 0);
        assert!(tx.changes().len() > since);
        if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(CommandError::Failed("failed hook".to_owned()))
        } else {
            Ok(())
        }
    });
    let registry = CommandRegistry::with_builtins();
    let mut stage = Stage::new();
    let author = AuthorId::new("user:a").unwrap();
    let make = |s: &mut Stage, input| registry.execute(s, &author, "prim.create", input);
    let params = json!({"path":"/folder","prim_type":"Folder"});
    assert!(matches!(make(&mut stage, json!({})), Err(CommandError::InvalidParams { .. })));
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(make(&mut stage, params.clone()).unwrap_err().to_string(), "failed hook");
    assert!(!stage.has_prim(&PrimPath::new("/folder").unwrap()));
    assert_eq!(make(&mut stage, params.clone()).unwrap().output, json!({"path":"/folder"}));
    assert!(matches!(make(&mut stage, params), Err(CommandError::Model(_))));
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
}
