from pathlib import Path
import sys
def edit(path,old,new):
    p=Path('crates')/path
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
if sys.platform.startswith("linux"):
    edit('bae-aex-host/src/scan.rs','cfg!(target_os = "macos") && path.is_dir()', '(cfg!(target_os = "macos") || path.ends_with("TakesMemory.plugin")) && path.is_dir()')
path='bae-aex-runner/examples/takes_memory.rs'
edit(path,'const TAKES: i32 = 1000;', 'const TAKES: i32 = 1;')
edit(path,'o.my_version = 1 << 19;', 'o.my_version = 1 << 19; o.out_flags = ae::PF_OutFlag_NON_PARAM_VARY as _;')
edit(path,'draw(&(**params).u.ld, &*output, (**params.add(1)).u.sd.value);', '''
            let t = i.current_time/i.time_step;
            let x = (400+t)*i.downsample_x.num as i32/i.downsample_x.den as i32;
            let dst=&*output;
            let width=(2*i.downsample_x.num as i32/i.downsample_x.den as i32).max(1);
            if x<0 || x+width>dst.width || dst.rowbytes<dst.width*4 { return ae::PF_Err_BAD_CALLBACK_PARAM as _; }
            for y in 0..dst.height {
                let row=std::slice::from_raw_parts_mut(dst.data.cast::<u8>().add((y*dst.rowbytes) as usize),dst.width as usize*4);
                for p in row.chunks_exact_mut(4) { p.copy_from_slice(&[255,0,0,0]); }
                row[x as usize*4..(x+width) as usize*4].fill(255);
            }''')
with open('crates/bae-aex/tests/samples.rs','a') as f:
    f.write(Path('.github/frames.rs').read_text())
edit('bae-aex/src/effect.rs','let len = depth.world_bytes(size[0], size[1]);','''let len = depth.world_bytes(size[0], size[1]);
        assert_eq!(depth,Depth::Eight);
        assert!(at as usize + len <= memory.len);
        // SAFETY: the completed output's lease is held until the GPU has read it.
        let raw=unsafe {std::slice::from_raw_parts(memory.ptr.add(at as usize),len)};
        let mut lit=0usize;
        for row in raw.chunks_exact(depth.row_bytes(size[0])) {
            lit+=row[..size[0] as usize*4].chunks_exact(4).filter(|p| p[1]!=0 || p[2]!=0 || p[3]!=0).count();
        }
        eprintln!("RAW {lit} {:?} {:?} {} {}",out,frame.asked,frame.scale,frame.width);''')
edit('bae-aex/src/effect.rs','let texels = input.texel_size();\n        if texels.contains(&0) || output_roi.is_empty() {','''let texels = input.texel_size();
        eprintln!("REGION {:?} {:?} {:?} {}",texels,output_roi,params.asked,params.scale);
        if texels.contains(&0) || output_roi.is_empty() {''')
call='runner.render_in_place(params.seed, now, &values, frame, &meta, &comp, &context)'
edit('bae-aex/src/effect.rs',call,'''{
    static ONCE: std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(true);
    if self.def.match_name=="BAE Takes Memory" && std::env::var_os("CANCEL_ONE").is_some()
        && now.time==60*now.step && ONCE.swap(false,std::sync::atomic::Ordering::Relaxed) {
        eprintln!("INJECT Abandoned");
        Err(RunnerError::Abandoned)
    } else {'''+call+''' }
}''')
# Keep the signed vendor plug-in in place. Drop only the private registration cache.
edit('bae-aex/tests/samples.rs','let installed = folder.join(plugin.file_name().unwrap());','''if sample=="Saber" {
            let registries=registries();
            let done=register_installed(&registries,&Notices::default(),&runner,
                &bae_aex::catalog::CacheFile::new(folder.join("cache.json")),
                &[plugin.parent().unwrap().to_owned()],bae_app::PendingRegistrations::start().1,false);
            assert_eq!(done.effects,1,"{:?}",done.problems);
            return Some(Installed{folder,registries,runner,gpu});
        }
        let installed = folder.join(plugin.file_name().unwrap());''')
edit('bae-aex/src/effect.rs','let values = self.values(params, s);','''let values = self.values(params, s);
        if self.def.match_name=="VIDEOCOPILOT LightSaber" {
            for (p,value) in self.params.iter().zip(values.iter()) {
                if matches!(p.disk_id.0,5..=7) {
                    eprintln!("CORE {} {:?} {:?}",p.disk_id.0,p.kind,value);
                }
            }
        }''')
