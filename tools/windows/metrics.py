"""Measure the same outlines with epaint's original, uncorrected line boxes."""
from pathlib import Path
src = Path("crates/bae-ui/src/theme/tests.rs")
s = src.read_text(encoding="utf-8")
needle = "        let mut defs = ui_fonts(&faces);"
assert s.count(needle) == 1
src.write_text(s.replace(needle, """        let mut uncorrected = faces.clone();
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        eprintln!("RESULT {}, em {em} ascent {} descent {} gap {}",original.family,metrics.ascent,metrics.descent,metrics.leading);
        for f in &mut uncorrected { f.y_offset_factor = 0.0; }
        let mut defs = ui_fonts(&uncorrected);"""),encoding="utf-8")
