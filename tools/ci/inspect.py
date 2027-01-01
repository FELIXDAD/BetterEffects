from pathlib import Path
def edit(path,old,add):
 p=Path(path)
 text=p.read_text()
 assert text.count(old)==1,(path,old)
 p.write_text(text.replace(old,add+old))
edit("crates/bae-ui/src/dock.rs","    #[test]\n    fn tall_titles_keep_the_gap_outside_the_panel_and_its_first_control()", Path("tools/ci/scroll.rs").read_text())
edit("crates/bae-ui-motion/src/timeline/switches.rs","        if read_only {\n            // Nothing changes, and the status bar says why.",'''        if attr=="enabled" {eprintln!("RESULT layer={layer} rect={rect:?} pos={:?} press={} release={} down={} clicked={} readonly={read_only} locked={locked} hover={} cancelled={} enabled={}",input.pos,input.press,input.release,resp.is_pointer_button_down_on(),resp.clicked(),resp.hovered(),input.cancel,resp.enabled());}
''')
edit("apps/bae/src/acceptance/switches_respond.rs",'        assert!(!on(&h, &solid, "enabled"), "just opened, {how:?}");','''        eprintln!("RESULT target={at:?} now={:?} invocations={:?} modal={} ",switch(&h,"A","Video"),h.state().dispatched.iter().map(|inv|&inv.id).collect::<Vec<_>>(),dialog_open(&h));
''')
edit("crates/bae-ui-motion/src/timeline/tests/peer_motion.rs",'    h.resources.insert(bae_gpu::level::Level::High);','''    eprintln!("RESULT automatic={:?}",bae_gpu::level::level());
''')
