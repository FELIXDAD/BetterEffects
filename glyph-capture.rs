fn old_mark(p: &egui::Painter, c: Pos2, k: &bae_model::Keyframe, selected: bool) {
    use bae_ui::theme::color;
    use egui::{Color32, Shape, Stroke};
    let fill = if selected {
        color::ACCENT
    } else {
        color::KEYFRAME
    };
    let stroke = Stroke::new(1.0, Color32::from_gray(20));
    // Roving keyframes: a small dot (AE).
    if k.flags.roving {
        p.circle(c, 2.5, fill, stroke);
        return;
    }
    // AE 26's keyframes are 13 pt tall.
    let r = 6.5;
    let half = |left: bool, interp: Interpolation, auto: bool| -> Vec<Pos2> {
        let s = if left { -1.0 } else { 1.0 };
        match interp {
            Interpolation::Hold => vec![
                c + vec2(0.0, -r),
                c + vec2(s * r * 0.8, -r),
                c + vec2(s * r * 0.8, r),
                c + vec2(0.0, r),
            ],
            Interpolation::Bezier if auto => (0..=8)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 8.0) - std::f32::consts::FRAC_PI_2;
                    c + vec2(s * a.cos() * r, a.sin() * r)
                })
                .collect(),
            Interpolation::Bezier => vec![
                c + vec2(0.0, -r),
                c + vec2(s * r * 0.75, -r),
                c + vec2(s * r * 0.2, 0.0),
                c + vec2(s * r * 0.75, r),
                c + vec2(0.0, r),
            ],
            Interpolation::Linear => {
                vec![c + vec2(0.0, -r), c + vec2(s * r, 0.0), c + vec2(0.0, r)]
            }
        }
    };
    let auto = k.flags.temporal_auto_bezier;
    for (left, interp) in [(true, k.interp_in), (false, k.interp_out)] {
        let pts = half(left, interp, auto);
        p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        p.add(Shape::line(pts, stroke));
    }
}

#[test]
fn gpu_timeline_pixels() {
    use Interpolation::{Bezier as B, Hold as H, Linear as L};
    use bae_gpu::{GpuContext, GpuContextDescriptor, wgpu};
    use egui::Color32;
    let gpu = GpuContext::new_headless(GpuContextDescriptor {
        allow_software_fallback: true,
        panic_on_uncaptured_error: true,
        ..GpuContextDescriptor::default().with_env()
    })
    .unwrap();
    let device = gpu.device();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    for old in [true, false] {
        for scale in [1u32, 2] {
            let ppp = scale as f32;
            let width = 192 * scale;
            let height = 240 * scale;
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            };
            let display = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("UI comparison"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let target = display.create_view(&Default::default());
            let mut renderer = egui_wgpu::Renderer::new(
                device,
                format,
                egui_wgpu::RendererOptions {
                    msaa_samples: 1,
                    depth_stencil_format: None,
                    dithering: true,
                    predictable_texture_filtering: false,
                },
            );
            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [width, height],
                pixels_per_point: ppp,
            };
            let ctx = bae_ui::testing::ctx_with_fonts();
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(192., 240.));
            let mut raw = RawInput {
                screen_rect: Some(bounds),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(ppp);
            let mut out = ctx.run_ui(raw, |ui| {
                let p = ui.painter();
                p.rect_filled(bounds, 0., Color32::from_gray(38));
                for (row, (incoming, outgoing)) in [
                    (L, L),
                    (B, B),
                    (B, L),
                    (L, B),
                    (H, H),
                    (B, B),
                    (L, L),
                    (L, H),
                    (H, L),
                    (L, L),
                    (L, L),
                    (L, L),
                ]
                .into_iter()
                .enumerate()
                {
                    let mut k = bae_model::Keyframe::linear(0.);
                    k.flags.temporal_auto_bezier = row == 5;
                    k.interp_in = incoming;
                    k.interp_out = outgoing;
                    let neighbor = k.clone();
                    let mut marks = crate::timeline::glyphs::Marks::default();
                    for col in 0..6 {
                        let ix = col % 3;
                        let sel = col >= 3;
                        let center = pos2(16.5 + 32. * col as f32, 10.5 + 20. * row as f32);
                        k.flags.roving = row == 6 && ix == 1;
                        if row == 11 {
                            continue;
                        } else if old {
                            if row == 10 {
                                p.circle_filled(center, 2.5, bae_ui::theme::color::TEXT_DIM);
                            } else {
                                old_mark(p, center, &k, sel);
                            }
                        } else if row == 10 {
                            marks.summary(p, center);
                        } else {
                            marks.key(
                                p,
                                center,
                                &k,
                                sel,
                                (row != 9 && ix != 0).then_some(&neighbor),
                                (row != 9 && ix != 2).then_some(&neighbor),
                            );
                        }
                    }
                    marks.paint(p);
                }
            });
            assert_eq!(ppp, out.pixels_per_point);
            for (id, deltas) in &out.textures_delta.set {
                for delta in deltas {
                    renderer.update_texture(device, gpu.queue(), *id, delta);
                }
            }
            out.textures_delta.clear();
            let mut jobs = ctx.tessellate(std::mem::take(&mut out.shapes), ppp);
            bae_ui::theme::apply_appearance(&mut jobs);
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut commands =
                renderer.update_buffers(device, gpu.queue(), &mut encoder, &jobs, &screen);
            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &target,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    })
                    .forget_lifetime();
                renderer.render(&mut pass, &jobs, &screen);
            }
            commands.push(encoder.finish());
            gpu.queue().submit(commands);
            let pixels = bae_gpu::transfer::read_texture(&gpu, &display).unwrap();
            let prefix = std::env::var("GLYPH_OUTPUT").unwrap();
            let phase = if old { "before" } else { "after" };
            std::fs::write(format!("{prefix}-{phase}-{scale}.rgba"), &pixels.data).unwrap();
            let at = |x: u32, y: u32| -> u8 { pixels.data[((y * width + x) * 4) as usize] };
            let span = |cx: u32, cy: u32| {
                let mut left = width;
                let mut right = 0;
                let mut top = height;
                let mut bottom = 0;
                for x in (cx - 9) * scale..(cx + 10) * scale {
                    for y in (cy - 9) * scale..(cy + 10) * scale {
                        if at(x, y).abs_diff(38) > 3 {
                            left = left.min(x);
                            right = right.max(x);
                            top = top.min(y);
                            bottom = bottom.max(y);
                        }
                    }
                }
                (right + 1 - left, bottom + 1 - top)
            };
            println!(
                "UI_PIXELS {phase} {scale} {:?} {:?}",
                span(48, 30),
                span(144, 30)
            );
            let face = (9 * scale, 9 * scale);
            if old {
                assert_ne!(span(48, 30), face, "reproduce the old ease profile");
            } else {
                assert_eq!(span(48, 30), face);
                assert_eq!(span(144, 30), (15 * scale, 15 * scale));
            }
        }
    }
}

#[test]
fn timeline_mixed_shapes_cost() {
    use Interpolation::{Bezier as B, Hold as H, Linear as L};
    let mut keys = Vec::new();
    for i in 0..10_800 {
        let mut k = bae_model::Keyframe::linear(i as f64);
        (k.interp_in, k.interp_out) =
            [(L, L), (B, B), (B, L), (L, B), (H, H), (B, B), (L, L)][i % 7];
        k.flags.temporal_auto_bezier = i % 7 == 5;
        k.flags.roving = i % 7 == 6;
        keys.push(k);
    }
    let ctx = bae_ui::testing::ctx_with_fonts();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(3840., 120.));
    for moving in [false, true] {
        let mut times = [Vec::new(), Vec::new()];
        for frame in 0..60 {
            for j in 0..2 {
                let v = (j + frame) % 2;
                let start = std::time::Instant::now();
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ui| {
                        let p = ui.painter();
                        for row in 0..4 {
                            let mut marks = crate::timeline::glyphs::Marks::default();
                            for (i, key) in keys.iter().enumerate().skip(row * 2700).take(2700) {
                                let shift = if moving {
                                    (frame % 30) as f32 * 0.75
                                } else {
                                    0.
                                };
                                let center = pos2(
                                    32.5 + (i % 2700) as f32 * 1.35 + shift,
                                    10.5 + row as f32 * 20.,
                                );
                                let selected = i % 11 == 0;
                                if v == 0 {
                                    old_mark(p, center, key, selected);
                                } else {
                                    marks.key(
                                        p,
                                        center,
                                        key,
                                        selected,
                                        i.checked_sub(1).map(|k| &keys[k]),
                                        keys.get(i + 1),
                                    );
                                }
                            }
                            marks.paint(p);
                        }
                    },
                );
                out.textures_delta.clear();
                std::hint::black_box(
                    ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point),
                );
                if frame >= 10 {
                    times[v].push(start.elapsed().as_micros());
                }
            }
        }
        for (i, row) in times.iter_mut().enumerate() {
            row.sort_unstable();
            println!(
                "UI_COST moving={moving} version={i} keys=10800 samples=50 p50={} p95={} us",
                row[25], row[47]
            );
        }
    }
}
