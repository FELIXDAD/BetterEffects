"""Temporary wall/CPU spans. No changes to the protocol, storage or scheduling."""
import re
from pathlib import Path
shell=Path('apps/bae/src')
sync=Path('crates/bae-sync/src')
model=Path('crates/bae-model/src')
loro=Path('vendor/loro-internal/src')
meter='''
#[doc(hidden)]
pub mod measure_join {
    pub fn now()->u128 {std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros()}
    pub fn cpu()->u64 {std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split_whitespace().next().unwrap().parse::<u64>().unwrap()/1000}
    pub struct Span(u128,&'static str,bool);
    pub fn start(label:&'static str,force:bool)->Span {Span(now(),label,force)}
    impl Drop for Span {fn drop(&mut self){
        let end=now();let dt=end.saturating_sub(self.0);
        if dt>=1000||self.2 {
            let t=std::thread::current();
            eprintln!("JOIN {} {} {} {:?} {} {}",self.0,end,dt,t.id(),t.name().unwrap_or("-"),self.1);
        }
    }}
}
'''
for p in [loro/'lib.rs',model/'lib.rs']:
    with p.open('a') as f:f.write(meter)
def replace(p,a,b):
    s=p.read_text()
    assert s.count(a)==1,(p,a,s.count(a))
    p.write_text(s.replace(a,b))
# Identify the holder and waiter by an opaque per-run lock ID. Log from
# the debug guard after the underlying mutex has already been released.
p=loro/'lock.rs'
replace(p, '    last: LockInfo,','''    last: LockInfo,
    #[cfg(debug_assertions)]
    join_timing:(u128,u128),''')
replace(p, '            let guard = self.acquire();\n            self.mark_holder();\n            *v.lock() = this;', '''            let _waiting = crate::measure_join::now();
            let guard = self.acquire();
            let _acquired = crate::measure_join::now();
            self.mark_holder();
            *v.lock() = this;''')
replace(p, '                    last,\n                },','''                    last,
                    join_timing:(_waiting,_acquired),
                },''')
replace(p, '        *cur.lock() = self.last;', '''        *cur.lock() = self.last;
        let done=crate::measure_join::now();
        let (wait,got)=self.join_timing;
        let loc=self.this.caller_location.unwrap();
        if done.saturating_sub(wait)>3000 || (loc.file().ends_with("loro.rs") && (3950..4003).contains(&loc.line()) && done.saturating_sub(got)>100) {
            use std::hash::{Hash as _,Hasher as _};
            let mut opaque=std::collections::hash_map::DefaultHasher::new();
            std::ptr::from_ref(self.inner).hash(&mut opaque);
            let id=opaque.finish();
            let call=self.this.caller_location.unwrap();
            let thread=std::thread::current();
            let site=call.file().rsplit('/').next().unwrap();
            eprintln!("MUTEX {} {} {} {:?} {} {} {} {}:{}",wait,got,done,thread.id(),thread.name().unwrap_or("-"),self.inner.kind,id,site,call.line());
        }''')
