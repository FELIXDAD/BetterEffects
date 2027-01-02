from pathlib import Path
import subprocess as sp
def old(path):
    return sp.check_output(['git','show','HEAD^:'+path.as_posix()],text=True)
root=Path('crates/bae-media/src')
f=root/'library.rs'
s=old(f)
sd=s[s.index('    pub fn frame_at('):s.index('    /// Submit all visible')]+s[s.index('    pub fn frame_at_ahead('):s.index('    /// Decodes the frames after')]
import re
sd=re.sub(r'\b(frame_at_ahead|shared_frame_at_ahead|shared_frame_at|decode_playback|frame_playing)\b',r'prior_\1',sd)
sd=sd.replace('pub fn frame_at(','pub fn prior_frame_at(')
sd='#[cfg(test)]\nimpl MediaLibrary {\n'+sd+'}\n#[cfg(test)]\n'+s[s.index('fn shown_at('):s.index('fn clamp_index(')]
test=r"""
    #[test]
    fn timing_a_decoded_frame() {
        let v = TwoSizes::new().unwrap();
        let lib=&v.library;
        let opt=OpenOptions::default();
        let request=FrameRequest::new(0);
        let t=crate::FrameRate::FPS_29_97.frame_to_time(0);
        let frame=lib.frame_at(&v.path,&opt,&request,t,&v.gpu).unwrap();
        let cache=FrameCache::new(64 << 20);
        let key=FrameKey::new(99,&request);
        for mode in ["one","ahead","insert"] {
            let misses=lib.cache.stats().misses;
            let mut ms=[Vec::new(),Vec::new()];
            for pair in 0..132 {
                for which in [pair%2,1-(pair%2)] {
                    let before=which==0;
                    let start=Instant::now();
                    for _ in 0..8192 {
                        if mode=="insert" {
                            if before {cache.prior_insert(key,frame.clone(),true)} else {cache.insert(key,frame.clone(),true)}
                            continue;
                        }
                        let r=match (mode,before) {
                            ("one",true)=>lib.prior_frame_at(&v.path,&opt,&request,t,&v.gpu),
                            ("one",false)=>lib.frame_at(&v.path,&opt,&request,t,&v.gpu),
                            (_,true)=>lib.prior_frame_at_ahead(&v.path,&opt,&request,t,&v.gpu),
                            (_,false)=>lib.frame_at_ahead(&v.path,&opt,&request,t,&v.gpu),
                        };
                        std::hint::black_box(r.unwrap());
                    }
                    let ns=start.elapsed().as_nanos() as f64/8192.;
                    if pair>=4 { ms[which].push(ns); }
                }
            }
            assert_eq!(misses,lib.cache.stats().misses);
            println!("HOT {mode} {ms:?}");
        }
    }
"""
current=f.read_text()
a=current.index('    /// A second goes by.')
a=current.index('    #[test]',a)
# Insert before all tests to keep existing attributes together.
a=current.index('    /// A movie two viewers')
f.write_text(current[:a]+test+current[a:]+'\n'+sd)
f=root/'cache.rs'
s=old(f)
a=s.index('    pub fn insert(&self, key:')
b=s.index('\n    }',a)+6
with f.open('a') as out:
    out.write('\n#[cfg(test)]\nimpl FrameCache {\n'+s[a:b].replace('pub fn insert','pub fn prior_insert')+'\n}\n')
