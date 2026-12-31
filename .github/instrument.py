"""Only the temporary benchmark runner. Count incoming bytes, including the 4-byte prefix."""
from pathlib import Path
src=Path("crates/bae-aex-runner/src/main.rs")
s=src.read_text()
needle="fn serve() -> u8 {"
insert="""
    let mut counted = std::env::var_os("BAE_COUNT_HISTORY").map(|path| {
        std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap()
    });
"""
assert s.count(needle) == 1
s=s.replace(needle,needle+insert)
needle="        match &mut request {"
assert s.count(needle)==1
insert="""
        if let Some(log) = counted.as_mut() {
            use std::io::Write;
            if let Request::Render { instance, at, context, frame, .. } | Request::Bounds { instance, at, context, frame, .. } = &request {
                let mode = if matches!(&request, Request::Render {..}) { "draw" } else { "bounds" };
                writeln!(log, "{mode} {instance} {} {} {} {} {} {} {} {}", at.time, at.step, at.scale,
                    frame.width, frame.height, bytes.len() + 4, context.moments.len(), context.animation.document).unwrap();
            }
        }
"""
src.write_text(s.replace(needle,insert+needle))
