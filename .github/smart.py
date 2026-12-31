"""Use the same plug-in drawing code through SmartFX region checkout."""
from pathlib import Path
p=Path('crates/bae-aex-runner/examples/takes_memory.rs')
s=p.read_text()
old='o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as _;'
assert s.count(old)==1
s=s.replace(old,'''o.out_flags2 = (ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING | ae::PF_OutFlag2_SUPPORTS_SMART_RENDER) as _;''')
old='} else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {'
assert s.count(old)==1
p.write_text(s.replace(old,''' } else if cmd as u32 == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let pre = &mut *_extra.cast::<ae::PF_PreRenderExtra>();
            let mut r = std::mem::zeroed();
            let e = (*pre.cb).checkout_layer.unwrap()(i.effect_ref, 0, 0,
                &(*pre.input).output_request, i.current_time, i.time_step, i.time_scale, &mut r);
            if e!=0 {return e as _;}
            (*pre.output).result_rect=r.result_rect;
            (*pre.output).max_result_rect=r.max_result_rect;
        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {
            return ae::PF_Err_BAD_CALLBACK_PARAM as _;
        } else if cmd as u32 == ae::PF_Cmd_SMART_RENDER as u32 {
            let data=&mut *_extra.cast::<ae::PF_SmartRenderExtra>();
            let mut output=std::ptr::null_mut();
            let e=(*data.cb).checkout_output.unwrap()(i.effect_ref,&mut output);
            if e!=0 || output.is_null() {return ae::PF_Err_BAD_CALLBACK_PARAM as _;}
'''))
