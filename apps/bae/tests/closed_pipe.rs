//! `bae … | head`: whoever reads the output may stop at any time. The command does its work all
//! the same.

use std::path::Path;
use std::process::{Command, Stdio};

use bae_model::Project;

fn bae(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bae"));
    command.env("BAE_HOME", home).env("BAE_LOG", "debug");
    command
}

/// Runs `command` with nobody at the other end of its output, `errors` too.
fn unheard(command: &mut Command, errors: bool) -> std::process::ExitStatus {
    command.stdout(Stdio::piped()).stderr(if errors {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = command.spawn().unwrap();
    drop((child.stdout.take(), child.stderr.take()));
    child.wait().unwrap()
}

#[test]
fn a_command_whose_output_is_not_read_to_the_end_does_its_work() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("a.bae");
    Project::new().save_as(&project).unwrap();
    for errors in [false, true] {
        assert!(unheard(bae(&home).args(["plugin", "list"]), errors).success());
        assert!(unheard(bae(&home).arg("export-json").arg(&project), errors).success());
        let package = dir.path().join(format!("{errors}.baez"));
        let pack = [Path::new("pack"), &project, Path::new("-o"), &package];
        assert!(unheard(bae(&home).args(pack), errors).success());
        assert!(package.is_file());
        // What fails still says so with its code.
        let missing = dir.path().join("missing.bae");
        let failed = unheard(bae(&home).arg("export-json").arg(missing), errors);
        assert_eq!(failed.code(), Some(1));
    }
    let crashes = std::fs::read_dir(home.join("logs/crashes"));
    assert_eq!(crashes.map_or(0, |c| c.count()), 0, "no crash reports");
}
