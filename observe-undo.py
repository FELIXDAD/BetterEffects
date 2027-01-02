from pathlib import Path

# Only this temporary runner opens History docked by default. Keep the actual
# panels, event loop, input dispatch, rendering, agent service and history code.
preset=Path("crates/bae-ui/src/presets.rs")
s=preset.read_text()
a=s.index("                316.0,",s.index("pub fn motion()"))
b=s.index("\n            ),",a)
preset.write_text(s[:a]+'                650.0,\n                Node::tabs(&["history"]),'+s[b:])

# Observe what is painted, in physical pixels. No inputs are injected in Rust.
rows=Path("crates/bae-ui-motion/src/timeline/rows.rs")
s=rows.read_text()
at=s.index('                    let hidden = attr == "enabled"')
s=s[:at]+'''                    if attr == "enabled" {
                        let pos = av(i).center() * ui.ctx().pixels_per_point();
                        let opacity = stage.prim(layer).and_then(|p| p.value("transform:opacity").and_then(|v| v.as_f64())).unwrap_or(100.);
                        eprintln!("TRACE_EYE {} {} {} {} {} {}",row.layer_index,layer.as_str(),on,opacity,pos.x,pos.y);
                    }
'''+s[at:]
rows.write_text(s)
panel=Path('crates/bae-ui/src/history.rs')
s=panel.read_text()
s=s.replace('let rows = self.rows(&entries, stage, &me);','''let rows = self.rows(&entries, stage, &me);
                eprintln!("TRACE_HIST {} {} {} {}",rows.len(),stage.can_undo(&me),stage.can_redo(&me),entries.iter().filter(|e| e.author.as_ref()==Some(&me) && e.origin == EventOrigin::Undo).count());
                for (idx,r) in rows.iter().enumerate() {
                    let who=r.author.map_or("none", |w| if w==&me {"user"} else {w.as_str()});
                    eprintln!("TRACE_ROW {} {} {} {}", idx, who, r.step.unwrap_or_default(), r.label);
                }''')
s=s.replace('if button.on_hover_text(tip).clicked() {','''let pos = button.rect.center() * ui.ctx().pixels_per_point();
                eprintln!("TRACE_BUTTON {} {} {}", step, pos.x,pos.y);
                if button.on_hover_text(tip).clicked() {''')
panel.write_text(s)
