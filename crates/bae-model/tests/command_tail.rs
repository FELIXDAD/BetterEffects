//! The command hook is process-wide. Keep this test in its own executable.
use std::sync::atomic::{AtomicUsize, Ordering};

use bae_model::{AuthorId, CommandError, CommandRegistry, PrimPath, Stage, after_each_command};
use serde_json::json;

#[test]
fn only_successful_commands_run_the_hook_and_its_error_rolls_back() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    after_each_command(|tx, since| {
        assert_eq!(since, 0);
        assert!(!tx.changes().is_empty());
        CALLS.fetch_add(1, Ordering::Relaxed);
        if tx.stage().has_prim(&PrimPath::new("/reject").unwrap()) {
            return Err(CommandError::Failed("hook rejected change".into()));
        }
        Ok(())
    });
    let registry = CommandRegistry::with_builtins();
    let author = AuthorId::new("user:test").unwrap();
    let mut stage = Stage::new();
    let create =
        |stage: &mut Stage, params| registry.execute(stage, &author, "prim.create", params);
    assert!(create(&mut stage, json!({})).is_err());
    assert!(create(&mut stage, json!(["/missing/child", "Comp"])).is_err());
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
    let error = create(&mut stage, json!(["/reject", "Comp"])).unwrap_err();
    assert_eq!(error.to_string(), "hook rejected change");
    assert!(!stage.has_prim(&PrimPath::new("/reject").unwrap()));
    let output = create(&mut stage, json!(["/keep", "Comp"])).unwrap();
    assert_eq!(output.output, json!({"path": "/keep"}));
    assert_eq!(CALLS.load(Ordering::Relaxed), 2);
}
