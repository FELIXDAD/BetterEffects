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
src=Path('crates/bae-aex-runner/examples/takes_memory.rs')
s=src.read_text()
anchor='            draw(&(**params).u.ld'
assert s.count(anchor)==1
src.write_text(s.replace(anchor,'''            let utils=&*i.utils;
            #[cfg(windows)]
            {
                let mut hwnd=0usize;
                let err=(utils.get_platform_data.unwrap())(i.effect_ref,ae::PF_PlatData_MAIN_WND as _,(&raw mut hwnd).cast());
                assert!(err==0 && hwnd!=0);
            }
            let h=(utils.host_new_handle.unwrap())(128);
            for _ in 0..100 {
                let data=(utils.host_lock_handle.unwrap())(h);
                assert!(!data.is_null());
                (utils.host_unlock_handle.unwrap())(h);
            }
            (utils.host_dispose_handle.unwrap())(h);
'''+anchor))
