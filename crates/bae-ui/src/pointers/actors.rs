//! Optional actor artwork is resolved on a skin change. A pointer keeps only
//! indices, two timestamps and its spring state, never decoded pixels.
use crate::motion::{self, Kind, Settings, Step};
use crate::skin::{Extension, Resources, Skin};
use bae_prefs::skin::{Actor, actor_for};
use egui::{Color32, Context, Mesh, Painter, Pos2, Rect, TextureHandle, Vec2, pos2, vec2};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use super::{Pointer, PointerKind};

#[derive(Clone)]
pub(crate) struct Atlas {
    image: Arc<egui::ColorImage>,
    tile: usize,
    sizes: Arc<[u16]>,
    percent: u16,
    decoding: bool,
}

// The window owns these handles. A closed window never stays reachable
// through the skin, and replacing an atlas invalidates its textures.
#[derive(Clone)]
struct WindowTexture {
    owner: Weak<egui::ColorImage>,
    name: String,
    handle: TextureHandle,
}

impl std::fmt::Debug for Atlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Atlas")
            .field("size", &self.image.size)
            .finish()
    }
}

impl Atlas {
    pub(crate) fn new(atlas: bae_prefs::skin::ActorAtlas, percent: u16) -> Self {
        let image =
            egui::ColorImage::from_rgba_unmultiplied([atlas.width, atlas.height], &atlas.rgba);
        Self {
            image: Arc::new(image),
            tile: atlas.tile,
            sizes: atlas.sizes.into(),
            percent,
            decoding: false,
        }
    }

    fn texture(
        &self,
        ctx: &Context,
        name: &str,
        load: impl FnOnce() -> Option<Arc<egui::ColorImage>>,
    ) -> Option<TextureHandle> {
        let id = egui::Id::new("bae.actors.textures");
        let owner = Arc::downgrade(&self.image);
        let cached = ctx.data_mut(|d| {
            let cache = d.get_temp_mut_or_insert_with::<Vec<WindowTexture>>(id, Vec::new);
            cache.retain(|entry| entry.owner.strong_count() > 0);
            cache
                .iter()
                .find(|t| t.owner.ptr_eq(&owner) && t.name == name)
                .map(|t| t.handle.clone())
        });
        if cached.is_some() {
            return cached;
        }
        let handle = ctx.load_texture("skin.actors", load()?, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| {
            d.get_temp_mut_or_insert_with::<Vec<WindowTexture>>(id, Vec::new)
                .push(WindowTexture {
                    owner,
                    name: name.into(),
                    handle: handle.clone(),
                })
        });
        Some(handle)
    }

    fn mesh(&self, ctx: &Context) -> Mesh {
        let texture = self
            .texture(ctx, "", || Some(self.image.clone()))
            .expect("atlas is resident");
        Mesh::with_texture(texture.id())
    }

    fn quad(&self, mesh: &mut Mesh, slot: u16, rect: Rect, flip: bool, alpha: f32) {
        let index = usize::from(slot);
        let [w, h] = self.image.size;
        let cols = w / self.tile;
        let uv = |x: usize, y: usize| pos2(x as f32 / w as f32, y as f32 / h as f32);
        let left = index % cols * self.tile;
        let top = index / cols * self.tile;
        if index >= self.sizes.len() || top + self.tile > h {
            return;
        }
        let side = usize::from(self.sizes[index]);
        let pad = (self.tile - side) / 2;
        let mut a = uv(left + pad, top + pad);
        let mut b = uv(left + pad + side, top + pad + side);
        let offset = vec2(0.5 / w as f32, 0.5 / h as f32);
        a += offset;
        b -= offset;
        if flip {
            std::mem::swap(&mut a.x, &mut b.x);
        }
        mesh.add_rect_with_uv(
            rect,
            Rect { min: a, max: b },
            Color32::WHITE.gamma_multiply(alpha),
        );
    }
}

struct Profile {
    id: String,
    extension: Arc<Extension>,
    resources: Arc<Resources>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Profile>> = const { RefCell::new(None) };
    static REVISION: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn apply_profile(skin: Option<&Skin>) {
    let motion = skin
        .map(|s| s.style().motion)
        .unwrap_or(crate::skin::SkinStyle::CLASSIC.motion);
    motion::set_settings(Settings {
        movement: motion.movement,
        appear: motion.appear,
        disappear: motion.disappear,
        bounce: motion.bounce,
        tint: motion.tint,
    });
    let next = skin.and_then(|s| {
        s.resources.atlas.as_ref()?;
        Some(Profile {
            id: s.id.clone(),
            extension: s.extension.clone()?,
            resources: s.resources.clone(),
        })
    });
    ACTIVE.with_borrow_mut(|current| {
        if let (Some(a), Some(b)) = (current.as_ref(), next.as_ref())
            && a.id == b.id
            && a.resources == b.resources
            && a.extension == b.extension
        {
            return;
        }
        if current.is_some() || next.is_some() {
            super::LOCAL.take();
            *current = next;
            REVISION.set(REVISION.get().wrapping_add(1));
        }
    });
}

pub(super) fn matches(pointer: &Pointer) -> bool {
    ACTIVE.with_borrow(|a| {
        a.as_ref().is_some_and(|profile| {
            actor_for(
                &profile.extension.actors,
                pointer.kind == PointerKind::Agent,
                &pointer.name,
            )
            .is_some()
        })
    })
}

pub fn actors_active() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}

pub(crate) fn thumbnail(p: &Painter, skin: &Skin, rect: Rect) -> bool {
    let Some(atlas) = &skin.resources.atlas else {
        return false;
    };
    let Some(e) = &skin.extension else {
        return false;
    };
    let n = e.actors.len().min(3);
    if n == 0 {
        return false;
    }
    let size = rect.height().min(rect.width() / n as f32);
    let atlas = atlas.lock().unwrap().clone();
    let mut mesh = atlas.mesh(p.ctx());
    for (i, actor) in e.actors.iter().take(n).enumerate() {
        let offset = size * (i as f32 - (n - 1) as f32 / 2.);
        let at = Rect::from_center_size(rect.center() + vec2(offset, 0.), Vec2::splat(size));
        atlas.quad(&mut mesh, actor.actions["idle"].slots[0], at, false, 1.);
    }
    p.add(mesh);
    true
}

fn draw_portrait(p: &Painter, profile: &Profile, actor: &Actor, rect: Rect) {
    let Some(atlas) = &profile.resources.atlas else {
        return;
    };
    let atlas = atlas.lock().unwrap().clone();
    let seq = actor.portrait.as_ref().unwrap_or(&actor.actions["idle"]);
    let name = &seq.frames[0];
    let Some(t) = atlas.texture(p.ctx(), name, || {
        profile.resources.portrait(name).map(Arc::new)
    }) else {
        return;
    };
    let size = t.size_vec2();
    let bounds = Rect::from_center_size(
        rect.center(),
        size * (rect.width() / size.x).min(rect.height() / size.y),
    );
    p.image(
        t.id(),
        bounds,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}

pub(crate) fn portrait(ui: &mut egui::Ui, name: &str, size: f32) {
    ACTIVE.with_borrow(|active| {
        let profile = active.as_ref()?;
        let i = actor_for(&profile.extension.actors, true, name)?;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        draw_portrait(ui.painter(), profile, &profile.extension.actors[i], rect);
        Some(())
    });
}

#[derive(Clone, Debug, Default)]
pub(super) struct State {
    revision: u64,
    index: Option<usize>,
    velocity: Vec2,
    dx: f32,
    left: bool,
    started: Option<Instant>,
    last: Option<Instant>,
    slot: u16,
    before: Option<(u16, Instant)>,
    action: &'static str,
    last_clip: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    index: usize,
    slot: u16,
    from: Option<(u16, f32)>,
    flip: bool,
    lean: f32,
    offset: Vec2,
    wait: Option<Duration>,
}

fn action(doing: Option<&str>) -> &'static str {
    let Some(s) = doing else { return "idle" };
    let s = s.to_lowercase();
    for (action, terms) in [
        ("delete", &["delet", "remove", "删除", "移除"][..]),
        ("key", &["keyframe", "关键帧"]),
        (
            "trim",
            &["trim", "in point", "out point", "入点", "出点", "裁切"],
        ),
        ("add", &["create", "add", "new ", "创建", "新建", "添加"]),
        ("drag", &["move", "drag", "shift", "移动", "拖动", "平移"]),
        ("think", &["think", "思考"]),
        ("done", &["done", "完成"]),
    ] {
        if terms.iter().any(|t| s.contains(t)) {
            return action;
        }
    }
    "type"
}

impl State {
    pub(super) fn bind(&mut self, p: &Pointer, changed: bool) {
        if changed || self.revision != REVISION.get() {
            *self = Self {
                revision: REVISION.get(),
                index: ACTIVE.with_borrow(|a| {
                    actor_for(
                        &a.as_ref()?.extension.actors,
                        p.kind == PointerKind::Agent,
                        &p.name,
                    )
                }),
                ..Self::default()
            };
        }
    }

    pub(super) fn matches(&self) -> bool {
        self.index.is_some() && self.revision == REVISION.get()
    }

    pub(super) fn position(
        &mut self,
        old: Pos2,
        target: Pos2,
        dt: f32,
        ppp: f32,
        instant: bool,
        hold: bool,
    ) -> Pos2 {
        let pos = if instant || hold {
            self.velocity = Vec2::ZERO;
            target
        } else {
            Step::new(Kind::Move, dt, ppp).point(old, target, &mut self.velocity)
        };
        let delta = pos.x - old.x;
        if delta.abs() > 0.15 {
            self.left = delta < 0.;
        }
        self.dx = if instant {
            0.
        } else {
            (delta / (dt * 650.).max(1.)).clamp(-1., 1.)
        };
        pos
    }

    pub(super) fn pose(
        &mut self,
        now: Instant,
        moved: Instant,
        doing: Option<&str>,
        instant: bool,
    ) -> Option<Pose> {
        if !self.matches() {
            return None;
        }
        ACTIVE.with_borrow(|active| {
            let profile = active.as_ref()?;
            let index = self.index?;
            let actor = profile.extension.actors.get(index)?;
            let settings = profile.extension.style.motion;
            let age = now.saturating_duration_since(moved).as_secs_f32();
            let still = instant || !settings.enabled || age >= 3.;
            if self.last != Some(moved) {
                self.last = Some(moved);
                self.action = action(doing);
            }
            let intent = if still {
                "idle"
            } else if self.dx.abs() > 0.01 {
                if self.action == "drag" {
                    "drag"
                } else {
                    "move"
                }
            } else if age < 0.08 && self.action == "drag" {
                "grab"
            } else if age < 0.6 {
                self.action
            } else if age < 0.92 {
                "done"
            } else {
                "idle"
            };
            let clip = actor.actions.get(intent).unwrap_or(&actor.actions["idle"]);
            let first = self.started.is_none();
            if self.last_clip != intent {
                self.started = Some(now);
                self.last_clip = intent;
            }
            let elapsed = now
                .saturating_duration_since(*self.started.get_or_insert(now))
                .as_secs_f32();
            let fps = f32::from(clip.fps) * settings.speed;
            let slot = clip.slots[if still {
                0
            } else {
                (elapsed * fps) as usize % clip.slots.len()
            }];
            if self.slot != slot {
                self.before = (!first).then_some((self.slot, now));
                self.slot = slot;
            }
            let mut wait = if still {
                None
            } else if clip.slots.len() > 1 {
                Some(Duration::from_secs_f32(1. / fps))
            } else {
                [0.08, 0.6, 0.92, 3.]
                    .into_iter()
                    .find(|t| *t > age)
                    .map(|t| Duration::from_secs_f32(t - age))
            };
            let from = self.before.and_then(|(old, since)| {
                let t = now.saturating_duration_since(since).as_secs_f32();
                (!still && t < settings.pose_fade).then(|| (old, t / settings.pose_fade))
            });
            let nod = if !still && (0.6..0.8).contains(&age) {
                ((age - 0.6) * std::f32::consts::PI / 0.2).sin() * 1.8
            } else {
                0.
            };
            if from.is_some() || (!still && (0.6..0.8).contains(&age)) || self.dx != 0. {
                wait = Some(Duration::ZERO);
            }
            let dx = if still { 0. } else { self.dx };
            Some(Pose {
                index,
                slot,
                from,
                flip: actor.flip && self.left,
                lean: settings.lean.to_radians() * dx,
                offset: vec2(-dx * 4., nod),
                wait,
            })
        })
    }
}

fn color(actor: &Actor, fallback: Color32) -> Color32 {
    let Some([r, g, b]) = actor.color else {
        return fallback;
    };
    let c = Color32::from_rgb(r, g, b);
    if crate::theme::is_light() {
        let dark = |v: u8| (f32::from(v) * 0.62).round() as u8;
        Color32::from_rgb(dark(r), dark(g), dark(b))
    } else {
        c
    }
}

impl Profile {
    // At most one background decode per shared atlas, even with multiple
    // windows. Never hold the lock over a decode or a texture upload.
    fn atlas(&self, ctx: &Context, display: super::Display) -> Option<Atlas> {
        let shared = self.resources.atlas.as_ref()?;
        let mut atlas = shared.lock().unwrap();
        if !display.dragging && display.percent != atlas.percent && !atlas.decoding {
            let resources = self.resources.clone();
            let extension = self.extension.clone();
            let shared = shared.clone();
            let ctx = ctx.clone();
            atlas.decoding = std::thread::Builder::new()
                .spawn(move || {
                    let read = &mut |name: &str| {
                        resources.files.get(name).cloned().ok_or_else(String::new)
                    };
                    let result =
                        bae_prefs::skin::decode_actors_at(&extension.actors, display.percent, read);
                    let next = result
                        .ok()
                        .flatten()
                        .map(|a| Atlas::new(a, display.percent));
                    let mut atlas = shared.lock().unwrap();
                    if let Some(next) = next {
                        *atlas = next;
                    } else {
                        atlas.decoding = false;
                    }
                    drop(atlas);
                    ctx.request_repaint();
                })
                .is_ok();
        }
        Some(atlas.clone())
    }
}

pub(super) fn preferences() -> Arc<bae_prefs::plugin::Local> {
    ACTIVE.with_borrow(|a| {
        let id = a
            .as_ref()
            .and_then(|p| p.id.strip_prefix(crate::skin::PLUGGED_PREFIX))
            .and_then(|id| id.split_once('/'))
            .map_or("pointer", |(plugin, _)| plugin);
        super::open_preferences(id)
    })
}

pub(super) fn preview(
    p: &Painter,
    skin: &Skin,
    d: &super::Drawn,
    display: super::Display,
) -> Option<(Rect, Color32)> {
    let profile = Profile {
        id: String::new(),
        extension: skin.extension.clone()?,
        resources: skin.resources.clone(),
    };
    let actors = &profile.extension.actors;
    let index = actors
        .iter()
        .position(|a| a.who.starts_with("agent:"))
        .unwrap_or(0);
    let pose = Pose {
        index,
        slot: actors.get(index)?.actions["idle"].slots[0],
        from: None,
        flip: false,
        lean: 0.,
        offset: Vec2::ZERO,
        wait: None,
    };
    paint_actor(p, &profile, pose, d, f32::INFINITY, display, false)
}

pub(super) fn paint(
    p: &Painter,
    pose: Pose,
    d: &super::Drawn,
    limit: f32,
    display: super::Display,
) -> Option<(Rect, Color32)> {
    ACTIVE.with_borrow(|active| paint_actor(p, active.as_ref()?, pose, d, limit, display, true))
}

fn paint_actor(
    p: &Painter,
    profile: &Profile,
    pose: Pose,
    d: &super::Drawn,
    limit: f32,
    display: super::Display,
    hoverable: bool,
) -> Option<(Rect, Color32)> {
    let alpha = d.alpha;
    let actor = profile.extension.actors.get(pose.index)?;
    let zoom = display.zoom();
    let side = f32::from(actor.size).min(limit) * zoom;
    let scale = side / f32::from(actor.size);
    let anchor = vec2(f32::from(actor.anchor[0]), f32::from(actor.anchor[1])) * scale;
    let anchor = if pose.flip {
        vec2(side - anchor.x, anchor.y)
    } else {
        anchor
    };
    let pivot = d.pos + vec2(11. * zoom + side / 2., 5. * zoom + side) + pose.offset * zoom;
    let rect = Rect::from_min_size(pivot - anchor, Vec2::splat(side));
    if !p.clip_rect().intersects(rect) {
        return None;
    }
    let pass = p.ctx().cumulative_pass_nr();
    let quota = egui::Id::new("bae.actors.count");
    let allowed = p.ctx().data_mut(|d| {
        let count = d.get_temp_mut_or_insert_with::<(u64, u8)>(quota, || (pass, 0));
        if count.0 != pass {
            *count = (pass, 0);
        }
        count.1 = count.1.saturating_add(1);
        count.1 <= 8
    });
    if !allowed {
        return None;
    }
    let atlas = profile.atlas(p.ctx(), display)?;
    let mut mesh = atlas.mesh(p.ctx());
    if let Some((old, t)) = pose.from {
        atlas.quad(&mut mesh, old, rect, pose.flip, alpha * (1. - t));
    }
    atlas.quad(
        &mut mesh,
        pose.slot,
        rect,
        pose.flip,
        alpha * pose.from.map_or(1., |(_, t)| t),
    );
    if pose.lean != 0. {
        let rotation = egui::emath::Rot2::from_angle(pose.lean);
        for v in &mut mesh.vertices {
            v.pos = pivot + rotation * (v.pos - pivot)
        }
    }
    p.add(mesh);
    if hoverable
        && let Some(hover) = p.ctx().pointer_hover_pos()
        && rect.contains(hover)
        && p.clip_rect().contains(hover)
    {
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("bae.actor.portrait"));
        let overlay = p.ctx().layer_painter(layer);
        let area = p.ctx().content_rect().shrink(4.);
        let mut slot = Rect::from_min_size(rect.right_top() + vec2(8., 0.), Vec2::splat(192.));
        if slot.right() > area.right() {
            slot = slot.translate(vec2(-208. - rect.width(), 0.));
        }
        if slot.bottom() > area.bottom() {
            slot = slot.translate(vec2(0., area.bottom() - slot.bottom()));
        }
        overlay.rect_filled(slot, 6., p.ctx().global_style().visuals.window_fill());
        draw_portrait(&overlay, profile, actor, slot.shrink(5.));
    }
    if let Some(wait) = pose.wait {
        p.ctx().request_repaint_after(wait);
    }
    Some((rect, color(actor, d.color)))
}
