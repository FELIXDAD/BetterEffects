from pathlib import Path
import sys
def edit(path,old,new):
    p=Path('crates')/path
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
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
edit('bae-aex/src/effect.rs','let values = self.values(params, s);','''let values = self.values(params, s);
        if self.def.match_name=="VIDEOCOPILOT LightSaber" {
            for (p,value) in self.params.iter().zip(values.iter()) {
                if matches!(p.disk_id.0,5..=7) {
                    eprintln!("CORE {} {:?} {:?}",p.disk_id.0,p.kind,value);
                }
            }
        }''')

"""Restrict the standalone test to the one already installed file, with no staging copy."""
from pathlib import Path
p=Path('crates/bae-aex/tests/samples.rs')
s=p.read_text()
s=s[:s.index('let ext = if cfg!')] + '''assert_eq!(sample, "Saber");
        let plugin=PathBuf::from(std::env::var_os("BAE_SABER_FILE")?);
        assert!(plugin.is_absolute() && plugin.is_file());
        assert!(plugin.file_name()?.to_str()?.eq_ignore_ascii_case("Saber.aex"));
        let runner=PathBuf::from(std::env::var_os(bae_aex::RUNNER_ENV)?);
        let gpu = bae_gpu::testing::shared_context()?;
        let adapter=gpu.adapter_info();
        eprintln!("SABER_GPU name={} vendor={:#06x} backend={:?}",adapter.name,adapter.vendor,adapter.backend);
        assert!(adapter.vendor==0x10de && !gpu.is_software() && adapter.name.contains("5090"), "NOT TESTED: requires NVIDIA 5090");
        let folder=PathBuf::from(std::env::var_os("BAE_HOME")?).join("registration");
        std::fs::create_dir(&folder).unwrap();
        let registries=registries();
        let done=register_installed(&registries,&Notices::default(),&runner,
            &bae_aex::catalog::CacheFile::new(folder.join("cache.json")),
            &[plugin],bae_app::PendingRegistrations::start().1,false);
        assert_eq!(done.effects,1,"{:?}",done.problems);
        Some(Installed{folder,registries,runner,gpu})
    }

    ''' +s[s.index('fn effect(&self'):]
s=s[:s.index('impl Drop for Installed')] + s[s.index('fn registries()'):]
s=s[:s.index('fn register(')] + s[s.index('fn instance('):s.index('#[test]')] + s[s.index('#[test]\nfn thin_core_half_resolution'):]
s=s.replace('let real = std::env::var_os("RUN_SABER").is_some();','let real = true;')
s=s.replace('let cancel=std::env::var_os("CANCEL_ONE").is_some();','let cancel=false;')
assert 'std::fs::copy' not in s and 'remove_dir' not in s
p.write_text(s)
p=Path('crates/bae-aex-host/src/scan.rs')
s=p.read_text()
old='let Walked { files, shut, .. } = files_in(folders, &installed);'
assert s.count(old)==1
p.write_text(s.replace(old,'''let single = PathBuf::from(std::env::var_os("BAE_SABER_FILE").unwrap());
    assert_eq!(folders, std::slice::from_ref(&single));
    let files = vec![single];
    let shut = Vec::new();'''))
