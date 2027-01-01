//! Optional actor artwork is resolved on a skin change. A pointer keeps only
//! indices, two timestamps and its spring state, never decoded pixels.
use crate::motion::{self, Kind, Settings, Step};
use crate::skin::{Extension, Resources, Skin};
use bae_prefs::skin::{Actor, actor_for};
use egui::{Color32, Context, Mesh, Painter, Pos2, Rect, TextureHandle, Vec2, pos2, vec2};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Pointer, PointerKind};

#[derive(Clone)]
pub(crate) struct Atlas {
    image: Arc<egui::ColorImage>,
    tile: usize,
    textures: Arc<Mutex<Vec<(Context, TextureHandle)>>>,
}

impl std::fmt::Debug for Atlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Atlas")
            .field("size", &self.image.size)
            .finish()
    }
}

impl Atlas {
    pub(crate) fn new(image: egui::ColorImage, tile: usize) -> Self {
        Self {
            image: Arc::new(image),
            tile,
            textures: Arc::default(),
        }
    }

    fn mesh(&self, ctx: &Context) -> Mesh {
        let mut textures = self.textures.lock().unwrap();
        if let Some((_, t)) = textures.iter().find(|(owner, _)| owner == ctx) {
            return Mesh::with_texture(t.id());
        }
        let texture = ctx.load_texture(
            "skin.actors",
            self.image.clone(),
            egui::TextureOptions::LINEAR,
        );
        let mesh = Mesh::with_texture(texture.id());
        textures.push((ctx.clone(), texture));
        mesh
    }

    fn quad(&self, mesh: &mut Mesh, slot: u16, rect: Rect, flip: bool, alpha: f32) {
        let index = usize::from(slot);
        let [w, h] = self.image.size;
        let cols = w / self.tile;
        let uv = |x: usize, y: usize| pos2(x as f32 / w as f32, y as f32 / h as f32);
        let left = index % cols * self.tile;
        let top = index / cols * self.tile;
        if top + self.tile > h {
            return;
        }
        let mut a = uv(left, top);
        let mut b = uv(left + self.tile, top + self.tile);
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
            extension: s.extension.clone()?,
            resources: s.resources.clone(),
        })
    });
    ACTIVE.with_borrow_mut(|current| {
        if let (Some(a), Some(b)) = (&current, &next)
            && a.resources == b.resources
            && a.extension == b.extension
        {
            return;
        }
        if current.is_some() || next.is_some() {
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
    let mut mesh = atlas.mesh(p.ctx());
    for (i, actor) in e.actors.iter().take(n).enumerate() {
        let offset = size * (i as f32 - (n - 1) as f32 / 2.);
        let at = Rect::from_center_size(rect.center() + vec2(offset, 0.), Vec2::splat(size));
        atlas.quad(&mut mesh, actor.actions["idle"].slots[0], at, false, 1.);
    }
    p.add(mesh);
    true
}

pub(crate) fn portrait(ui: &mut egui::Ui, name: &str, size: f32) {
    ACTIVE.with_borrow(|active| {
        let profile = active.as_ref()?;
        let i = actor_for(&profile.extension.actors, true, name)?;
        let actor = &profile.extension.actors[i];
        let seq = actor.portrait.as_ref().unwrap_or(&actor.actions["idle"]);
        let atlas = profile.resources.atlas.as_ref()?;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        let mut mesh = atlas.mesh(ui.ctx());
        atlas.quad(&mut mesh, seq.slots[0], rect, false, 1.);
        ui.painter().add(mesh);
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

pub(super) fn paint(
    p: &Painter,
    pose: Pose,
    tip: Pos2,
    alpha: f32,
    limit: f32,
    fallback: Color32,
) -> Option<(Rect, Color32)> {
    ACTIVE.with_borrow(|active| {
        let profile = active.as_ref()?;
        let actor = profile.extension.actors.get(pose.index)?;
        let atlas = profile.resources.atlas.as_ref()?;
        let side = f32::from(actor.size).min(limit);
        let scale = side / f32::from(actor.size);
        let anchor = vec2(f32::from(actor.anchor[0]), f32::from(actor.anchor[1])) * scale;
        let anchor = if pose.flip {
            vec2(side - anchor.x, anchor.y)
        } else {
            anchor
        };
        let pivot = tip + vec2(11. + side / 2., 5. + side) + pose.offset;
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
        if let Some(wait) = pose.wait {
            p.ctx().request_repaint_after(wait);
        }
        Some((rect, color(actor, fallback)))
    })
}
