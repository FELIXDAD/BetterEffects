from pathlib import Path
src=Path('crates/bae-aex/src/effect.rs')
anchor="        // (A frame planned before the plug-in failed.)"
s=src.read_text()
assert s.count(anchor)==1
src.write_text(s.replace(anchor,'''        if let Some(log)=std::env::var_os("BAE_TAKES_MEMORY_LOG") {
            let at=std::fs::metadata(&log).unwrap().len();
            let plugin=self.plugin.clone();
            std::thread::spawn(move|| {
                let start=Instant::now();
                while std::fs::metadata(&log).map_or(0,|m|m.len())==at {
                    if start.elapsed().as_secs()>=30 {return;}
                    std::thread::sleep(Duration::from_millis(1));
                }
                bae_render::set_interactive_thread(true);
                let now=Instant::now();
                let busy=plugin.state_for_a_frame().is_err();
                let _=plugin.planned_with_it();
                eprintln!("interactive_ms={:.4} deferred={busy}",now.elapsed().as_secs_f64()*1000.);
                bae_render::set_interactive_thread(false);
            });
        }
'''+anchor))
lib=Path('crates/bae-aex/src/lib.rs')
lib.write_text(lib.read_text()+'\npub static PROBE: std::sync::OnceLock<Vec<bae_render::GpuImage>> = std::sync::OnceLock::new();\n')
s=src.read_text()
# render_effect has no comp. Provide the one requested time from the uploaded sources.
i=s.index(".and_then(|d| ctx.effect_layer(&d).cloned());",s.index("for (param, t) in pre.times"))
i=s.index(";",i)
s=s[:i]+""".or_else(|| {
                    assert!(param==0 && t.time==0);
                    Some(crate::PROBE.get().unwrap()[0].clone())
                })"""+s[i:]
anchor='            steps[1] = Instant::now();'
i=s.index(anchor,s.index('fn render_cpu('))
s=s[:i]+'''            assert_eq!(depth,Depth::Eight);
            for (info,r) in meta.iter().zip(&layout.others) {
                let red=(255.0*(0.2+info.at.time as f64*0.1)).round() as u8;
                for y in 0..info.height as usize {
                    let ix=(y*1531)%info.width as usize;
                    let p=unsafe {frame_memory.ptr.add(r.start+depth.row_bytes(info.width)*y+ix*4)};
                    assert!(unsafe{*p==255 && (*p.add(1)).abs_diff(red)<=1 && *p.add(2)==102 && *p.add(3)==153});
                }
            }
            eprintln!("input_batch_ms={:.4}",steps[0].elapsed().as_secs_f64()*1000.);
'''+s[i:]
src.write_text(s)
anchor='            let mut spans = Vec::new();'
if anchor in s:
    src.write_text(s.replace(anchor,'''            eprintln!("retained={} total={}",times.iter().filter(|k| previous.holds(k)).count(),meta.len());
'''+anchor))
# Convert the throwaway copy fixture to SmartFX. Read frame zero and now at each step.
sample=Path('crates/bae-aex-runner/examples/takes_memory.rs')
s=sample.read_text()
needle='o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as _;'
assert needle in s
s=s.replace(needle,'''o.out_flags = ae::PF_OutFlag_WIDE_TIME_INPUT as _;
            o.out_flags2 = (ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as u32 | ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as u32) as _;''')
start=s.index('        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {')
end=s.index('    }\n    0\n}',start)
s=s[:start]+'''        } else if cmd as u32 == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let x = &*(_extra.cast::<ae::PF_PreRenderExtra>());
            for (id, t) in [(0, i.current_time), (1, 0)] {
                let mut r: ae::PF_CheckoutResult = std::mem::zeroed();
                let err=(*x.cb).checkout_layer.unwrap()(i.effect_ref,0,id,&(*x.input).output_request,
                    t,i.time_step,i.time_scale,&mut r);
                if err!=0 {return err;}
                if id==0 {
                    (*x.output).result_rect=r.result_rect;
                    (*x.output).max_result_rect=r.max_result_rect;
                }
            }
        } else if cmd as u32 == ae::PF_Cmd_SMART_RENDER as u32 {
            let x=&*(_extra.cast::<ae::PF_SmartRenderExtra>());
            let pixels=(*x.cb).checkout_layer_pixels.unwrap();
            let (mut current,mut first,mut dst)=(std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut());
            if pixels(i.effect_ref,0,&mut current)!=0 || pixels(i.effect_ref,1,&mut first)!=0 ||
               (*x.cb).checkout_output.unwrap()(i.effect_ref,&mut dst)!=0 ||
               current.is_null() || first.is_null() || dst.is_null() ||
               (*first).data.is_null() || (*(*first).data).red.abs_diff(51)>1 {return 512;}
            draw(&*current, &*dst, 1);
            (*x.cb).checkin_layer_pixels.unwrap()(i.effect_ref,1);
            (*x.cb).checkin_layer_pixels.unwrap()(i.effect_ref,0);
        }
'''+s[end:]
sample.write_text(s)
