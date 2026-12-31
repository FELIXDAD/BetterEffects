from pathlib import Path
p=Path('crates/bae-ui-motion/src/tests/playback_sequence.rs')
s=p.read_text().replace('length.min(10.0)','length.min(4.0)').replace('300_i64 -','120_i64 -').replace('let (mut playhead, mut started) = (0i64, 0.0);','let anchor=std::env::var("START_AT").unwrap().parse::<i64>().unwrap(); let (mut playhead, mut started) = (anchor,-(anchor as f64)/f64::from(fps));').replace('playhead as f64 / f64::from(fps) / run','(playhead-anchor) as f64 / f64::from(fps) / run')
p.write_text(s)
p=Path('crates/bae-media/src/library.rs')
s=p.read_text()
a=s.index('fn session(')
i=s.index('let closed = if close',a)
s=s[:i]+'''if close && movie {
eprintln!("PICK {} {} {:?} {:?}",index,pick as u8,peer,sessions.iter().map(|s|s.asked.load(Ordering::Relaxed)).collect::<Vec<_>>());
}
'''+s[i:]
s=s.replace('return Ok(shared.as_ref().map(take));','eprintln!("REFUSED {}",index);return Ok(shared.as_ref().map(take));')
s=s.replace('let state = self.queue.state.lock();\n                (\n                    close && state.visible_movies.contains','let state = self.queue.state.lock();\n                if close && movie{eprintln!("VISIBLE {} {:?}",state.playing,state.previous.iter().map(|k|k.index).collect::<Vec<_>>());}\n                (\n                    close && state.visible_movies.contains')
s=s.replace('state.replace(jobs, &library.cache, playback);','eprintln!("INPUT {:?} {:?}",playback.map(|p|p.fps),jobs.iter().map(|j|j.request.index).collect::<Vec<_>>());state.replace(jobs, &library.cache, playback);')
p.write_text(s)
