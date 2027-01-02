                let mark = PRESS.get().map(|_| wgpu::hal::cadence::begin());
                let sent = Instant::now();
                frame.present();
                drew = before.elapsed();
                if let Some(session) = session {
                    let mut s = session.lock();
                    s.frame_presented(Instant::now());
                    if let Some(id) = mark {
                        use wgpu::hal::cadence::{record, us};
                        let n = s.preview_pictures().unwrap_or(0);
                        record(1, id, n, us(frame_start), us(sent), s.playback_deadline().map(us).unwrap_or_default());
                        static EXPECTED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
                        let count = *EXPECTED.get_or_init(|| std::env::var("BAE_COUNT").unwrap().parse().unwrap());
                        if n >= count+4 || PRESS.get().unwrap().elapsed() >= Duration::from_secs(90) {
                            drop(s);
                            std::thread::sleep(Duration::from_millis(150));
                            wgpu::hal::cadence::stop();
                            std::process::exit(if n >= count {0} else {22});
                        }
                    }
                }
