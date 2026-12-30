from pathlib import Path
src=Path('crates/bae-aex-runner/examples/examiner/lib.rs')
s=src.read_text().replace('ae::PF_OutFlag_DEEP_COLOR_AWARE as u32 | ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI as u32','ae::PF_OutFlag_DEEP_COLOR_AWARE as u32 | ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI as u32 | ae::PF_OutFlag_WIDE_TIME_INPUT as u32')
start=s.index('        if cmd == ae::PF_Cmd_GLOBAL_SETUP as u32 {\n            register(&a);')
end=s.index('    }\n    0\n}\n\nunsafe fn frame',start)
src.write_text(s[:start]+Path('probe.rs').read_text()+s[end:])
