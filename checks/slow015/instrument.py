from pathlib import Path
src=Path('crates/bae-aex/src/effect.rs')
lib=Path('crates/bae-aex/src/lib.rs')
lib.write_text(lib.read_text()+'\npub static PROBE: std::sync::OnceLock<Vec<bae_render::GpuImage>> = std::sync::OnceLock::new();\n')
s=src.read_text()
a=s.index('        let mut meta: Vec<OtherFrame>',s.index('    fn render_cpu('))
s=s[:a]+'''        let current=(params.comp_time.as_seconds()*30.).round() as i32;
        let times=match &*std::env::var("MODE").unwrap() {
           "read24"|"write24"=>0..0,
           "slice" => current-5..current+5,
           "pair" => current-1..current,
           _ => current+1..current+2,
        };
        for t in times.filter(|t|*t!=current) {
            others.push(other(LayerTime{time:t,scale:30},0,None,crate::PROBE.get().unwrap()[t as usize].clone()));
        }
'''+s[a:]
a=s.index('            flush(ctx).map_err',s.index('    fn render_cpu('))
s=s[:a]+'''            let reused=times.iter().filter(|k|previous.holds(k)).count()+usize::from(kept);
            let dirty:usize=written.clone().map(|r|r.len()).sum();
            let started=Instant::now();
'''+s[a:]
a=s.index('            frames\n                .deliver',a)
s=s[:a]+'            let waited=Instant::now();\n'+s[a:]
a=s.index('            // What its rows held',a)
s=s[:a]+'            let delivered=Instant::now();\n'+s[a:]
a=s.index('            steps[2] = Instant::now();',a)
s=s[:a]+'''            let milli=|t:std::time::Duration|t.as_secs_f64()*1e3;
            eprintln!("PHASE inputs={} reused={reused} bytes={dirty} wait={:.3} delivery={:.3} input={:.3} plugin={:.3}",1+meta.len(),milli(waited-started),milli(delivered-waited),milli(steps[1]-steps[0]),milli(steps[1].elapsed()));
'''+s[a:]
i=s.index(".and_then(|d| ctx.effect_layer(&d).cloned());",s.index("for (param, t) in pre.times"))
i=s.index(";",i)
s=s[:i]+""".or_else(|| {
                    assert_eq!(param,0);
                    let ix=(t.seconds()*30.).round() as usize;
                    Some(crate::PROBE.get().unwrap()[ix].clone())
                })"""+s[i:]
src.write_text(s)
p=Path('crates/bae-aex-runner/src/main.rs')
s=p.read_text()
a=s.index('                    let o = frame.output;',s.index('let mut other_worlds = Vec::with_capacity(others.len());'))
s=s[:a]+'''                    for (_,t,world) in &other_worlds {
                        if std::env::var("MODE").unwrap().ends_with("24"){continue;}
                        assert_eq!(world.depth,Depth::Eight);
                        let red=(255.0*0.04*(1+t.time) as f64).round() as u8;
                        for y in 0..world.height as usize {
                            let ix=(y*1531)%world.width as usize;
                            let off=world.depth.row_bytes(world.width)*y+ix*4;
                            let p=&world.pixels[off..off+4];
                            assert!(p[0]==255 && p[1].abs_diff(red)<=1 && p[2]==102 && p[3]==153);
                        }
                    }
'''+s[a:]
p.write_text(s)
p=Path('crates/bae-aex-runner/examples/takes_memory.rs')
p.write_text(p.read_text().replace('take(megabytes.max(0) as usize * (1 << 20));',''))
s=p.read_text()
needle='o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as _;'
assert needle in s
s=s.replace(needle,needle+'''
            let mode=std::env::var("MODE").unwrap_or_default();
            if mode.ends_with("24") {
                o.out_flags=(ae::PF_OutFlag_WIDE_TIME_INPUT as u32 |
                    if mode=="write24" { ae::PF_OutFlag_I_WRITE_INPUT_BUFFER as u32 } else {0}) as _;
                o.out_flags2=(ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as u32 |
                    ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as u32) as _;
            }''')
start=s.index('        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {')
s=s[:start]+'''        } else if cmd as u32 == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let x = &*(_extra.cast::<ae::PF_PreRenderExtra>());
            for (id, t) in [(0,i.current_time),(1,i.current_time-i.time_step),(2,i.current_time+i.time_step)] {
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
            let (mut current,mut prev,mut next,mut dst)=(std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut());
            if pixels(i.effect_ref,0,&mut current)!=0 || pixels(i.effect_ref,1,&mut prev)!=0 ||
               pixels(i.effect_ref,2,&mut next)!=0 || (*x.cb).checkout_output.unwrap()(i.effect_ref,&mut dst)!=0 ||
               [current,prev,next,dst].iter().any(|&p|p.is_null() || (*p).data.is_null()) ||
               [current,prev,next].iter().any(|&p|(*p).width!=(*dst).width || (*p).height!=(*dst).height) {return 512;}
            draw(&*current, &*dst, 0);
            let mutate=std::env::var("MODE").unwrap()=="write24";
            for y in 0..(*dst).height as usize {
                let row=|p:*mut ae::PF_LayerDef| (*p).data.cast::<u8>().add((*p).rowbytes as usize*y);
                let (a,b,c,d)=(row(prev),row(current),row(next),row(dst));
                for j in 0..(*dst).width as usize {
                    *d.add(j*4+1)=*a.add(j*4+1);
                    *d.add(j*4+3)=*c.add(j*4+3);
                    if mutate {
                        *b.add(j*4+2)^=0x7f;
                        *d.add(j*4+2)=*b.add(j*4+2);
                    }
                }
            }
            for id in 0..3 {(*x.cb).checkin_layer_pixels.unwrap()(i.effect_ref,id);}
'''+s[start:]
p.write_text(s)
