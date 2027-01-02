from pathlib import Path
def edit(path, old, new):
    p=Path(path)
    text=p.read_text()
    assert text.count(old)==1, (path, old)
    p.write_text(text.replace(old,new))
web="apps/bae/src/shell/cep_views/web.rs"
doc="apps/bae/src/document/panels.rs"
edit(web, "self.document.cancel_panel_drag(&mut self.cep.panel_drag);", """
            if let Some(d) = &self.cep.panel_drag {
                eprintln!("TRACE_DRAG clear current={} preview={} escape={} drawn={} pass={}",
                    d.current(&self.document), self.document.stage().has_preview(),
                    self.view.as_ref().is_some_and(|v| v.egui_ctx.input(|i|i.key_pressed(egui::Key::Escape))),
                    self.cep.views.values().any(|v|v.drawn && matches!(&v.loaded,Page::Panel(p) if p.id==d.owner && !p.revoked())),
                    self.ui_passes);
            }
            self.document.cancel_panel_drag(&mut self.cep.panel_drag);""")
anchor='if !visible && request["op"] == "drag" && request["phase"] != "cancel" {'
edit(web, anchor, """if request["op"] == "drag" {
                    eprintln!("TRACE_DRAG {} owner={} preview={} held={} visible={} drawn={} shown={} pictures={} pass={}",
                        request["phase"], p.id,self.document.stage().has_preview(),self.cep.panel_drag.is_some(),
                        visible, view.drawn,view.shown.as_ref().is_some_and(|s|s.visible),p.pictures.showing(),self.ui_passes);
                }
                """ +anchor+"""
                    eprintln!("TRACE_DRAG rejected hidden");""")
edit(doc,"if slot.as_ref().is_some_and(|d| !d.current(self)) {","""if slot.as_ref().is_some_and(|d| !d.current(self)) {
            eprintln!("TRACE_DRAG stale preview={} rev={} expected={}",self.stage().has_preview(),self.stage().revision(),slot.as_ref().unwrap().revision);""")
edit(doc,'return Err("cancelled".into());','eprintln!("TRACE_DRAG rejected missing slot"); return Err("cancelled".into());')
edit("crates/bae-model/src/stage.rs","    pub fn end_preview(&mut self)", "    #[track_caller]\n    pub fn end_preview(&mut self)")
edit("crates/bae-model/src/stage.rs","if !std::mem::take(&mut self.previewing) {", """if self.previewing { eprintln!("TRACE_DRAG stage end {:?}",std::panic::Location::caller()); }
        if !std::mem::take(&mut self.previewing) {""")
edit("apps/bae/src/shell/cep_views.rs", "key.VirtualKey(&mut code)?;", """key.VirtualKey(&mut code)?;
                if code == u32::from(b'Z') { eprintln!("TRACE_DRAG shortcut Z down={} ctrl={}",kind==COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,GetKeyState(VK_CONTROL.0.into()) < 0); }""")
edit(web, "if editing.load(Ordering::Acquire) || send.try_send(id).is_err() {", """eprintln!("TRACE_DRAG edit {} text={}", id, editing.load(Ordering::Acquire));
                if editing.load(Ordering::Acquire) || send.try_send(id).is_err() {""")
edit(web, "self.dispatch(event_loop, bae_ui::Invocation::new(id));", """let rev = self.document.stage().revision();
            self.dispatch(event_loop, bae_ui::Invocation::new(id));
            eprintln!("TRACE_DRAG dispatched {} changed={}",id,self.document.stage().revision()!=rev);""")
