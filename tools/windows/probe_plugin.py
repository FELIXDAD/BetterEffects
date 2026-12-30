from pathlib import Path
p=Path("crates/bae-aex-runner/examples/stays.rs")
s=p.read_text().replace("ae::AEGP_MENU_INSERT_SORTED as _,","ae::AEGP_MENU_INSERT_AT_TOP as _,")
s=s.replace("assert_eq!(command as i32,", 'say("entered"); assert_eq!(command as i32,')
s=s.replace('commands.AEGP_EnableCommand.expect', 'say("asked"); if file().with_extension("disabled").exists() { return 0; } commands.AEGP_EnableCommand.expect')
s=s.replace('say("idle");', """
    say("idle");
    for state in ["on", "off"] {
        if std::fs::remove_file(file().with_extension(state)).is_ok() {
            unsafe {
                let commands: &ae::AEGP_CommandSuite1 = suite(c"AEGP Command Suite", 1);
                let command = COMMAND.load(Ordering::Relaxed) as ae::AEGP_Command;
                if state == "on" {
                    let _ = std::fs::remove_file(file().with_extension("disabled"));
                    commands.AEGP_EnableCommand.expect("there")(command);
                } else {
                    std::fs::write(file().with_extension("disabled"), b"off").unwrap();
                    commands.AEGP_DisableCommand.expect("there")(command);
                }
            }
            say(state);
        }
    }
""")
p.write_text(s)
