        // A single real shortcut through the editor. Its timer expires before playback.
        static START_AT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        static PRESS: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        if std::env::var_os("BAE_CADENCE").is_some() && PRESS.get().is_none()
            && let Some(s) = self.app.resource::<bae_ui_motion::SharedSession>()
        {
            if let Some(deadline) = START_AT.get() {
                if Instant::now() >= *deadline {
                    let _ = PRESS.set(Instant::now());
                    wgpu::hal::cadence::record(6, view.refresh_rate().unwrap_or_default() as u64,0,0,0,0);
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Space,
                        physical_key: Some(egui::Key::Space),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                    tracing::info!("cadence space");
                } else {
                    view.egui_ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
                }
            } else if let Some(path) = bae_motion::query::comps(self.document.stage()).first()
                && let Some(info) = bae_motion::query::comp_info(self.document.stage(), path)
            {
                let mut s = s.lock();
                s.open_comp(&info.path);
                s.set_time(&info, info.work_area.start);
                s.fixed_resolution = true;
                for profile in &mut s.preview.profiles {
                    profile.skip = 0;
                    profile.video = true;
                    profile.audio = false;
                    profile.cache_before = false;
                    profile.play_cached = false;
                    profile.fps = None;
                    profile.resolution = Some(1);
                    profile.repeat = true;
                    profile.from_current = false;
                }
                let delay = Duration::from_secs(5);
                let _ = START_AT.set(Instant::now() + delay);
                view.egui_ctx.request_repaint_after(delay);
                tracing::info!(fps=info.frame_rate.as_f64(), "cadence loaded");
            }
        }
