"""An ephemeral sample shown by an actual BAE desktop window. No shipped source changes."""
from pathlib import Path
src=Path("apps/bae/src/ui/workspace.rs")
s=src.read_text(encoding="utf-8")
needle="        let answered = self.show_alert(ui.ctx(), resources);"
assert s.count(needle)==1
s=s.replace(needle,'''        if let Ok(sample)=std::env::var("INK_SAMPLE") {
            use egui::{Color32, Rect, vec2, pos2};
            use egui::epaint::text::{HintingTarget, SmoothHinting};
            use bae_ui::theme;
            let scale: f32=std::env::var("INK_SCALE").unwrap().parse().unwrap();
            let mode=std::env::var("INK_MODE").unwrap();
            let ctx=ui.ctx();
            static SET: std::sync::Once=std::sync::Once::new();
            SET.call_once(||{
                ctx.set_zoom_factor(scale / ctx.native_pixels_per_point().unwrap_or(1.0));
                if mode!="current" {
                    let mut defs=theme::ui_font_definitions();
                    for (name,data) in &mut defs.font_data {
                        if matches!(name.as_str(),"ui-cjk"|"ui-cjk-bold") {
                            let t=&mut std::sync::Arc::make_mut(data).tweak;
                            let pixels=theme::metrics::FONT_SIZE * scale;
                            t.scale=pixels.round()/pixels;
                            if mode=="fit" {
                                t.hinting_target=HintingTarget::Smooth(SmoothHinting{
                                    light:false, symmetric_rendering:false, preserve_linear_metrics:false
                                });
                            }
                        }
                    }
                    ctx.set_fonts(defs);
                }
                ctx.request_repaint();
            });
            let painter=ui.painter();
            let bg=Color32::WHITE;
            let mid=Color32::from_gray(200);
            let black=Color32::BLACK;
            let dark=Color32::from_gray(29);
            let origin=ui.max_rect().min + vec2(20.0,28.0);
            let face=theme::bold(ctx,theme::metrics::FONT_SIZE).unwrap_or_else(theme::body);
            let w=690.0;
            let size=vec2(w,72.0);
            painter.rect_filled(ui.max_rect(),0.0,Color32::from_gray(49));
            let marker=Color32::from_rgb(28,113,139);
            painter.rect_filled(Rect::from_min_size(origin,vec2(w,8.0)),0.0,marker);
            for (top,background,foreground) in [(8.0,bg,black),(80.0,dark,mid)] {
                painter.rect_filled(Rect::from_min_size(origin+vec2(0.,top),size),0.0,background);
                for (line,font) in [(18.0,theme::body()),(54.0,face.clone())] {
                    let g=painter.layout_no_wrap(sample.clone(),font,foreground);
                    let glyphs=&g.rows[0].glyphs;
                    let starts:Vec<_>=glyphs.iter().map(|glyph|(glyph.pos.x*scale).round() as i32).collect();
                    let distances:Vec<_>=starts.windows(2).map(|p|p[1]-p[0]).collect();
                    let y=origin.y+top+line-g.size().y*0.5;
                    painter.galley(pos2(origin.x+8.,y),g,foreground);
                    if top<10. && (ctx.pixels_per_point()-scale).abs()<0.01 {
                        eprintln!("ADVANCES {mode} {scale} {line} {distances:?}");
                    }
                }
            }
            painter.rect_filled(Rect::from_min_size(origin+vec2(0.,152.),vec2(w,8.0)),0.0,marker);
            return vec![];
        }
'''+needle,1)
src.write_text(s,encoding="utf-8")
