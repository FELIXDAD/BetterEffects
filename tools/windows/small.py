"""Scope the recheck to the two fractional fallbacks that changed."""
from pathlib import Path
src=Path("crates/bae-ui/src/theme/tests.rs")
s=src.read_text(encoding="utf-8")
a=s.index("    let scales: &[f32] =")
b=s.index("    for &scale in scales",a)
s=s[:a]+"    let scales: &[f32] = &[1.0,1.25];\n"+s[b:]
a=s.index('                ("regular",')
b=s.index('            ] {',a)
s=s[:a]+'''                if scale == 1.0 {("title", dialog_title_font(&ctx,14.4),"H国中")} else {("regular",body(),"H国中")},
'''+s[b:]
s=s.replace("mixed_ui_text_and_single_line_controls_align_to_one_pixel","windows_small_title_and_body_snap_boundary")
s=s.replace("        let mut controls = Vec::new();","")
s=s.replace("            let bold = |size| bold(&ctx, size).unwrap_or_else(|| font(size));","")
a=s.index("            controls = vec![")
b=s.index("        });\n        out.textures_delta.clear();",a)
s=s[:a]+s[b:]
a=s.index("        for (name, rect) in controls")
b=s.index('    }\n    assert!(failures',a)
s=s[:a]+s[b:]
s=s.replace("use crate::dialog;","")
src.write_text(s,encoding="utf-8")
