```diff
diff --git a/apps/bae/src/headless.rs b/apps/bae/src/headless.rs
index 4e12e3f016f..7e8fe64ad49 100644
--- a/apps/bae/src/headless.rs
+++ b/apps/bae/src/headless.rs
@@ -18,6 +18,10 @@ use bae_platform::crash;
 use crate::document::Document;
 use crate::ui::{self, PlaceholderViewer, StatusInfo, UiOutput, UiRenderer, Workspace};
@context@
+mod preview_measure;
+
+pub(crate) static PROCESS_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
+
 /// Offscreen size of the headless smoke test.
 const SMOKE_SIZE: [u32; 2] = [1280, 720];
 /// When set, the headless smoke test writes its last frame to this path (BMP), for
@@ -68,6 +72,19 @@ pub fn run(app: &mut App, global: &GlobalOptions) -> ExitCode {
         tracing::warn!("only the first project is opened");
     }
     if let Some(frames) = global.smoke_test {
+        if std::env::var_os("BAE_MEASURE_PREVIEW").is_some() {
+            let Some(path) = project.filter(|_| global.open.len() == 1) else {
+                eprintln!("preview measurement needs exactly one project");
+                return ExitCode::FAILURE;
+            };
+            return match preview_measure::measure(app, &gpu, path) {
+                Ok(()) => ExitCode::SUCCESS,
+                Err(error) => {
+                    eprintln!("preview measurement failed: {error:#}");
+                    ExitCode::FAILURE
+                }
+            };
+        }
         return smoke_test(app, &gpu, frames, project);
     }
     if let Some(path) = project {
diff --git a/apps/bae/src/headless/preview_measure.rs b/apps/bae/src/headless/preview_measure.rs
new file mode 100644
index 00000000000..d13486ff752
--- /dev/null
+++ b/apps/bae/src/headless/preview_measure.rs
@@ -0,0 +1,376 @@
+//! Applied to test builds only. Drive the viewer with its own clock and collect
+//! host observations of whole UI submissions completing on the GPU.
+use super::*;
+use anyhow::{Context, ensure};
+use bae_ui::Invocation;
+use bae_ui_motion::SharedSession;
+use serde_json::json;
+use std::collections::VecDeque;
+use std::path::Path;
+use std::sync::mpsc::{self, Receiver};
+use std::time::Duration;
+
+const SIZE: [u32; 2] = [1920, 1080];
+const REFRESH: Duration = Duration::from_nanos(16_666_667);
+const LIMIT: Duration = Duration::from_secs(180);
+const IDLE: Duration = Duration::from_millis(200);
+
+fn ms(duration: Duration) -> f64 {
+    duration.as_secs_f64() * 1000.
+}
+
+fn check(gpu: &GpuContext, start: Instant) -> anyhow::Result<()> {
+    ensure!(start.elapsed() < LIMIT, "preview timed out");
+    ensure!(
+        !gpu.is_lost() && gpu.uncaptured_error_count() == 0,
+        "GPU failed"
+    );
+    Ok(())
+}
+
+fn wait(gpu: &GpuContext, start: Instant, until: Instant) -> anyhow::Result<()> {
+    while Instant::now() < until {
+        gpu.poll();
+        check(gpu, start)?;
+        let left = until.saturating_duration_since(Instant::now());
+        std::thread::sleep(left.min(Duration::from_micros(400)));
+    }
+    Ok(())
+}
+
+struct Pending {
+    drawn: Instant,
+    sent: Instant,
+    ready: Receiver<Instant>,
+    source: Option<u64>,
+}
+
+impl Pending {
+    fn finish(self, gpu: &GpuContext, start: Instant) -> anyhow::Result<Instant> {
+        loop {
+            check(gpu, start)?;
+            gpu.poll();
+            match self.ready.recv_timeout(Duration::from_micros(400)) {
+                Ok(at) => return Ok(at),
+                Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("GPU callback lost"),
+                Err(mpsc::RecvTimeoutError::Timeout) => (),
+            }
+        }
+    }
+}
+
+// Inspect the mesh actually painted, not just textures that exist in the cache.
+fn picture(output: &egui::FullOutput, registry: &ViewportTextureRegistry) -> Option<[u32; 2]> {
+    fn gather(shape: &egui::Shape, ids: &mut Vec<u64>) {
+        let texture = match shape {
+            egui::Shape::Vec(shapes) => return shapes.iter().for_each(|s| gather(s, ids)),
+            egui::Shape::Mesh(mesh) if !mesh.indices.is_empty() => mesh.texture_id,
+            egui::Shape::Rect(rect) => rect.fill_texture_id(),
+            _ => return,
+        };
+        if let egui::TextureId::User(id) = texture {
+            ids.push(id);
+        }
+    }
+    let mut ids = Vec::new();
+    for shape in &output.shapes {
+        gather(&shape.shape, &mut ids);
+    }
+    if ids.is_empty() {
+        return None;
+    }
+    registry.snapshot().into_iter().find_map(|entry| {
+        if !matches!(
+            &*entry.label,
+            "motion composition viewer" | "playback frame" | "RAM preview frame"
+        ) || !ids.contains(&entry.display_handle?)
+        {
+            return None;
+        }
+        Some(entry.texture?.size)
+    })
+}
+
+fn sample(gpu: &GpuContext, texture: &wgpu::Texture) -> anyhow::Result<Vec<u8>> {
+    let image = transfer::read_texture(gpu, texture)?;
+    let mut result = Vec::new();
+    for y in (0..SIZE[1]).step_by(19) {
+        for x in (0..SIZE[0]).step_by(17) {
+            result.extend_from_slice(image.pixel(x, y));
+        }
+    }
+    ensure!(
+        result.chunks_exact(4).any(|p| p != &result[..4]),
+        "blank UI"
+    );
+    Ok(result)
+}
+
+struct Completed {
+    pressed: Instant,
+    cached_before: i64,
+    previous: Option<Instant>,
+    rows: Vec<[f64; 5]>,
+    redraws: usize,
+}
+
+impl Completed {
+    fn accept(&mut self, frame: Pending, gpu: &GpuContext, start: Instant) -> anyhow::Result<()> {
+        let Pending {
+            drawn,
+            sent,
+            source,
+            ..
+        } = frame;
+        let done = frame.finish(gpu, start)?;
+        self.redraws += 1;
+        if let Some(serial) = source {
+            ensure!(
+                serial == self.rows.len() as u64 + 1,
+                "missed source frame {serial}"
+            );
+            let previous = self.previous.replace(done).unwrap_or(self.pressed);
+            ensure!(done >= previous, "out-of-order completion");
+            self.rows.push([
+                serial as f64,
+                ms(drawn - self.pressed),
+                ms(sent - self.pressed),
+                ms(done - self.pressed),
+                ms(done - previous),
+            ]);
+        }
+        Ok(())
+    }
+}
+
+pub(super) fn measure(app: &mut App, gpu: &Arc<GpuContext>, path: &Path) -> anyhow::Result<()> {
+    let start = *super::PROCESS_START.get().context("missing entry time")?;
+    let registry = app
+        .resource::<Arc<ViewportTextureRegistry>>()
+        .cloned()
+        .context("no registry")?;
+    let session = app
+        .resource::<SharedSession>()
+        .cloned()
+        .context("no session")?;
+    let ctx = egui::Context::default();
+    bae_ui::theme::apply(&ctx);
+    let mut renderer = UiRenderer::new(gpu, wgpu::TextureFormat::Rgba8Unorm);
+    let target = renderer.offscreen(gpu, SIZE);
+    let view = target.create_view(&Default::default());
+    let mut workspace = Workspace::new(app, bae_ui::WorkbenchState::default());
+    let mut doc = Document::new(app.resource::<Arc<bae_ui::history::HistoryLog>>().cloned());
+    doc.add_module_commands(app);
+    doc.open_with_logs(path)
+        .map_err(|e| anyhow::anyhow!(crate::file_error::describe_open(path, &e)))?;
+    crate::view_state::restore(app, &doc);
+    let compositions = bae_motion::query::comps(doc.stage());
+    ensure!(compositions.len() == 1, "expected one composition");
+    let info =
+        bae_motion::query::comp_info(doc.stage(), &compositions[0]).context("no composition")?;
+    let rate = info.frame_rate.as_f64();
+    let expected = match info.name.as_str() {
+        "Plain" if (info.width, info.height, rate) == (960, 540, 30.) => 180_u64,
+        "Heavy" if (info.width, info.height, rate) == (3840, 2160, 60.) => 360_u64,
+        _ => anyhow::bail!("unexpected project"),
+    };
+    ensure!(
+        info.frame_rate.time_to_frame(info.work_area.duration()) == expected as i64,
+        "work area"
+    );
+    {
+        let mut s = session.lock();
+        s.open_comp(&info.path);
+        s.set_time(&info, info.work_area.start);
+        s.set_window_seen(true);
+        s.fixed_resolution = true;
+        for profile in &mut s.preview.profiles {
+            profile.skip = 0;
+            profile.video = true;
+            profile.audio = false;
+            profile.cache_before = false;
+            profile.play_cached = false;
+            profile.fps = None;
+            profile.resolution = Some(1);
+            profile.repeat = true;
+            profile.from_current = false;
+        }
+    }
+    let mut status = StatusInfo {
+        size_px: SIZE,
+        pixels_per_point: 1.,
+        ..Default::default()
+    };
+    let mut first = None;
+    let mut settled = None;
+    let mut initial = Vec::new();
+    let mut started: Option<Completed> = None;
+    let mut pending = VecDeque::<Pending>::new();
+    let mut count = 0;
+    let mut sizes = std::collections::BTreeSet::new();
+    let mut next = Instant::now();
+    loop {
+        check(gpu, start)?;
+        wait(gpu, start, next)?;
+        if let Some(deadline) = settled
+            && Instant::now() >= deadline
+            && started.is_none()
+        {
+            let cached_before = session
+                .lock()
+                .cached_frames(&info.path, doc.stage().revision())
+                .iter()
+                .map(|span| info.frame_rate.time_to_frame(span.duration()))
+                .sum::<i64>();
+            let (first_ms, _) = first.as_ref().context("missing initial frame")?;
+            eprintln!(
+                "preview-start first_ms={first_ms} cached_before={cached_before} cap_mib=2048"
+            );
+            let pressed = Instant::now();
+            let play = workspace.handle(Invocation::new("motion.play"), &doc, app.resources());
+            ensure!(
+                play.is_none() && session.lock().is_playing(),
+                "play was not handled"
+            );
+            started = Some(Completed {
+                pressed,
+                cached_before,
+                previous: None,
+                rows: Vec::new(),
+                redraws: 0,
+            });
+        }
+        let drawn = Instant::now();
+        {
+            let mut s = session.lock();
+            let ordered = s.ordered_preview();
+            s.set_preview_refresh(ordered.then_some(60_000));
+        }
+        renderer.sync_viewports(gpu, &registry);
+        let input = egui::RawInput {
+            screen_rect: Some(egui::Rect::from_min_size(
+                egui::Pos2::ZERO,
+                egui::vec2(SIZE[0] as f32, SIZE[1] as f32),
+            )),
+            viewports: std::iter::once((
+                egui::ViewportId::ROOT,
+                egui::ViewportInfo {
+                    native_pixels_per_point: Some(1.),
+                    ..Default::default()
+                },
+            ))
+            .collect(),
+            time: Some(start.elapsed().as_secs_f64()),
+            max_texture_side: Some(gpu.limits().max_texture_dimension_2d as usize),
+            ..Default::default()
+        };
+        let mut actions = Vec::new();
+        let output = ctx.run_ui(input, |ui| {
+            actions = workspace.ui(ui, &status, &doc, app.resources());
+        });
+        renderer.sync_viewports(gpu, &registry);
+        let shown = picture(&output, &registry);
+        renderer.render(
+            gpu,
+            &ctx,
+            UiOutput {
+                shapes: output.shapes,
+                textures_delta: output.textures_delta,
+                pixels_per_point: output.pixels_per_point,
+            },
+            &view,
+            SIZE,
+            ctx.global_style().visuals.panel_fill,
+        );
+        let sent = Instant::now();
+        let (tx, ready) = mpsc::channel();
+        gpu.queue().on_submitted_work_done(move || {
+            let _ = tx.send(Instant::now());
+        });
+        let mut frame = Pending {
+            drawn,
+            sent,
+            ready,
+            source: None,
+        };
+        let serial = {
+            let mut s = session.lock();
+            s.frame_presented(sent);
+            s.preview_pictures()
+        };
+        if let Some(results) = &mut started {
+            let serial = serial.context("preview stopped before the end")?;
+            if serial != count {
+                ensure!(
+                    serial == count + 1,
+                    "skipped source after {count}, now {serial}"
+                );
+                let size = shown.with_context(|| format!("missing comp frame {serial}"))?;
+                sizes.insert(size);
+                frame.source = Some(serial);
+                count = serial;
+            }
+            pending.push_back(frame);
+            if pending.len() == 2 {
+                results.accept(pending.pop_front().unwrap(), gpu, start)?;
+            }
+            if count == expected {
+                while let Some(last) = pending.pop_front() {
+                    results.accept(last, gpu, start)?;
+                }
+                break;
+            }
+        } else {
+            // No other startup submission may overwrite the first validated image.
+            let done = frame.finish(gpu, start)?;
+            if first.is_none()
+                && let Some(size) = shown
+            {
+                first = Some((ms(done - start), size));
+                initial = sample(gpu, &target)?;
+                settled = Some(Instant::now() + Duration::from_secs(5));
+            }
+        }
+        for action in actions {
+            if let Some(inv) = workspace.handle(action, &doc, app.resources()) {
+                let _ = doc.run(&inv);
+            }
+        }
+        status.frames += 1;
+        status.frame_ms = ms(sent - drawn) as f32;
+        // The native window wakes at the source deadline. For 30 fps,
+        // observing it only at fixed 60 Hz aliases a small timing error
+        // into one extra refresh followed by a short refresh.
+        next = if settled.is_some() && started.is_none() {
+            (next + IDLE).max(Instant::now())
+        } else if started.is_some() && rate != 60. {
+            // While waiting for a texture the session has no timer.
+            // Keep the display-paced retry only in that case.
+            session
+                .lock()
+                .playback_deadline()
+                .unwrap_or_else(|| Instant::now() + REFRESH)
+        } else {
+            // For a matching 60 Hz source, the window uses FIFO as its
+            // clock. The offscreen target has no swap chain to pace it.
+            (next + REFRESH).max(Instant::now())
+        };
+    }
+    session.lock().stop();
+    check(gpu, start)?;
+    let r = started.context("missing results")?;
+    ensure!(r.rows.len() == expected as usize, "missing GPU completions");
+    ensure!(sample(gpu, &target)? != initial, "no visible change");
+    let (first_ms, first_texture) = first.context("missing first frame")?;
+    println!(
+        "{}",
+        json!({
+            "kind":"preview-v1","comp":info.name,"rate":rate,"expected":expected,
+            "size":[info.width,info.height],"ui":SIZE,"source_textures":sizes,"first_texture":first_texture,
+            "cached_before":r.cached_before,
+            "first_ms":first_ms,"gpu":gpu.summary(),"redraws":r.redraws,
+            "columns":["frame","draw_ms","submit_ms","complete_ms","gap_ms"],"frames":r.rows
+        })
+    );
+    Ok(())
+}
diff --git a/apps/bae/src/main.rs b/apps/bae/src/main.rs
index 8c51e2e9055..c800e7fe96e 100644
--- a/apps/bae/src/main.rs
+++ b/apps/bae/src/main.rs
@@ -69,6 +69,7 @@ use bae_app::AppBuilder;
 use bae_host::file_error;
@context@
 pub fn main() -> ExitCode {
+    let _ = headless::PROCESS_START.set(std::time::Instant::now());
     bae_ui_collab::install_history_budget();
     #[cfg(windows)]
     if let [flag, directory] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice()
diff --git a/apps/bae/src/shell/play_report.rs b/apps/bae/src/shell/play_report.rs
index b8b14c23521..3b80accdd7d 100644
--- a/apps/bae/src/shell/play_report.rs
+++ b/apps/bae/src/shell/play_report.rs
@@ -131,6 +131,12 @@ impl PlayReport {
 impl Playing {
     fn report(&self, seconds: f64, fps: f64, decoders: usize) -> String {
         let mut out = String::new();
+        // Save the samples the report already collected, after playback.
+        // Do not rely on a debug subscriber or a destructor during exit.
+        if let Some(path) = std::env::var_os("BAE_PLAY_TIMES") {
+            let bytes = serde_json::to_vec(&self.shown).expect("serialize playback samples");
+            std::fs::write(path, bytes).expect("save playback samples");
+        }
         let last = self.shown.last().map_or(0, |s| s.1);
         let gap = |from: f64| {
             let shown = self.shown.iter().filter(|s| s.0 >= from);
diff --git a/crates/bae-ui-motion/src/playback.rs b/crates/bae-ui-motion/src/playback.rs
index accf3a0e56e..4b2825f292e 100644
--- a/crates/bae-ui-motion/src/playback.rs
+++ b/crates/bae-ui-motion/src/playback.rs
@@ -3660,6 +3660,10 @@ fn ram_budget_now(shared: &Shared, reserved_gb: i64, explicit: bool) -> u64 {
         held: sample.cached,
         floor: preview_floor(installed),
     });
+    // Keep room for Metal allocations in the isolated preview measurement.
+    static MEASURING: std::sync::LazyLock<bool> =
+        std::sync::LazyLock::new(|| std::env::var_os("BAE_MEASURE_PREVIEW").is_some());
+    let budget = if *MEASURING { budget.min(2 << 30) } else { budget };
     behind.map_or(budget, |behind| behind.allows(budget))
 }
@context@
```
