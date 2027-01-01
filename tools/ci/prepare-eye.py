from pathlib import Path
src=Path('crates/bae-aex-runner/examples/asks_first.rs')
data=src.read_text()
a=data.index('                        let code = preset::ask(i, false);')
b=data.index('                        e.evt_out_flags |= ae::PF_EO_HANDLED_EVENT',a)
data=data[:a]+'''                        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                        let step = COUNT.fetch_add(1, Ordering::Relaxed);
                        let (side, mode) = [(1,0),(3,1),(5,2),(0,0),(1,0)][step.min(4)];
                        let host = &*i.pica_basicP;
                        let name = ae::kPFAppSuite.as_ptr().cast();
                        let version = ae::kPFAppSuiteVersion4 as i32;
                        let mut p = std::ptr::null();
                        if host.AcquireSuite.unwrap()(name, version, &mut p) != 0 || p.is_null() {
                            say("probe missing");
                            return 1;
                        }
                        let app = &*p.cast::<ae::PFAppSuite4>();
                        let mut pt = ae::PF_Point { h: 0, v: 0 };
                        let to_global = app.PF_ConvertLocalToGlobal.unwrap();
                        let rc = to_global(&e.u.do_click.screen_point, &mut pt);
                        if step == 4 { pt.h = -100000; }
                        let mut sample = ae::PF_PixelFloat { alpha: 1.0, red: 1.0, green: 1.0, blue: 1.0 };
                        let start = std::time::Instant::now();
                        let code = app.PF_GetColorAtGlobalPoint.unwrap()(&pt,side,mode,&mut sample);
                        let micros = start.elapsed().as_micros();
                        let rgba = [sample.red,sample.green,sample.blue,sample.alpha].map(|v| (v*255.0).round() as i32);
                        say(&format!("probe {step} {rc} {code} {} {} {} {} {} {} {micros}",pt.h,pt.v,rgba[0],rgba[1],rgba[2],rgba[3]));
                        host.ReleaseSuite.unwrap()(name, version);
'''+data[b:]
data=data.replace('(values.value, values.dephault) = (10.0, 10.0);','(values.value, values.dephault) = (80.0, 80.0);')
src.write_text(data)
