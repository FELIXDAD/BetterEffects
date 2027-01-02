//! Whose pointer is where: other people's mouse pointers on a shared
//! project and, later, agents working in this app, drawn the same way: a
//! small arrow in their color with their name (and what they do) beside it.
//!
//! A source puts its [`Pointer`]s in the [`Pointers`] app resource: the
//! shell those of the collaborators (from their presence), an agent host
//! its agents'. A panel draws those at places it shows ([`PointerAt`]) with
//! a [`Trail`] of its own, which glides each pointer to where it was last
//! seen (updates come a few times a second through a shared folder, many
//! more through a hub) and fades it out once it is gone. The Preferences
//! switch "Show Collaborators' Pointers" empties the collaborators' part.
//!
//! [`PointerAt::Control`] names a control by its accessible name: where an
//! agent will point at, and later click, a control no command reaches.

use bae_model::ColdSort as _;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use bae_model::{PrimPath, Time};
use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};

use crate::theme;
use bae_prefs::plugin::Local;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

static CONFIG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
thread_local! {
    static LOCAL: RefCell<Option<Arc<Local>>> = const { RefCell::new(None) };
    // A docked view and a floating market can have different egui contexts.
    static DRAG: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

/// Only resolve the small settings file on the first Agent or settings view.
pub fn configure(dir: &Path) {
    let _ = CONFIG.set(dir.to_owned());
}

fn open_preferences(id: &str) -> Arc<Local> {
    CONFIG
        .get()
        .map(|dir| Local::open(dir, id))
        .unwrap_or_default()
}

pub(crate) fn preferences() -> Arc<Local> {
    LOCAL.with_borrow_mut(|local| local.get_or_insert_with(actors::preferences).clone())
}

/// Host controls use a namespace which cannot occur in a setting key.
pub const SIZE: &str = ":size";
pub const SHOW_NAME: &str = ":show-name";

#[derive(Clone, Copy)]
struct Display {
    percent: u16,
    name: bool,
    dragging: bool,
}

impl Display {
    fn new(local: &Local) -> Self {
        Self {
            percent: local
                .get(SIZE)
                .as_u64()
                .filter(|v| (50..=200).contains(v))
                .unwrap_or(100) as u16,
            name: local.get(SHOW_NAME).as_bool().unwrap_or(true),
            dragging: DRAG.with_borrow_mut(|drag| {
                if drag
                    .as_ref()
                    .is_some_and(|c| c.input(|i| i.pointer.any_down()))
                {
                    true
                } else {
                    *drag = None;
                    false
                }
            }),
        }
    }

    fn zoom(self) -> f32 {
        f32::from(self.percent) / 100.
    }
}

/// Shared by Appearance and an actor pack's settings.
pub fn size_control(ui: &mut egui::Ui, local: &Arc<Local>, label: &str) {
    let before = Display::new(local).percent;
    let mut value = f64::from(before);
    let (_, rect) = ui.allocate_space(vec2((ui.available_width() - 54.).clamp(72., 144.), 24.));
    let response = crate::widgets::ae_slider(ui, rect, &mut value, 50.0..=200.0, label);
    if response.is_pointer_button_down_on() {
        DRAG.set(Some(ui.ctx().clone()));
    }
    let percent = value.round() as u16;
    if before != percent {
        local.change(&serde_json::json!({(SIZE):percent}), false);
    }
    ui.add_space(8.);
    ui.label(format!("{percent}%"));
}

pub fn preview(ui: &mut egui::Ui, local: &Local, skin: &crate::skin::Skin) {
    let display = Display::new(local);
    let Some(actor) = skin.extension.as_ref().and_then(|e| {
        e.actors
            .iter()
            .find(|a| a.who.starts_with("agent:"))
            .or_else(|| e.actors.first())
    }) else {
        return;
    };
    let side = f32::from(actor.size);
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (side + 10.) * display.zoom() + 12.),
        egui::Sense::hover(),
    );
    if !ui.is_rect_visible(area) {
        return;
    }
    let d = Drawn {
        agent: true,
        pose: None,
        id: String::new(),
        name: "Agent".into(),
        alpha: 1.,
        color: theme::color::ACCENT,
        doing: None,
        pos: area.left_center()
            + vec2(
                ((area.width() - (side + 64.) * display.zoom()) / 2.).max(6.),
                (f32::from(actor.anchor[1]) - 5. - side * 1.5) * display.zoom(),
            ),
    };
    let p = ui.painter_at(area);
    let body = actors::preview(&p, skin, &d, display);
    badge(&p, &d, display, body, &|_| false);
}

mod actors;
pub use actors::actors_active;
pub(crate) use actors::{Atlas, apply_profile, portrait, thumbnail};

/// Where a pointer is.
#[derive(Clone, Debug, PartialEq)]
pub enum PointerAt {
    /// Over `comp` in a viewer, at comp pixels from its top left corner.
    Viewer { comp: PrimPath, pos: [f64; 2] },
    /// In `comp`'s Timeline: on `layer`'s row, or on the row of `prop` (a
    /// prim and an attribute of it) when it shows, at `time`.
    Timeline {
        comp: PrimPath,
        layer: Option<PrimPath>,
        prop: Option<(PrimPath, String)>,
        time: Time,
    },
    /// On the row of a property (a prim and an attribute: a layer's
    /// Position, an effect's parameter) wherever it shows: the Timeline,
    /// Properties, Effect Controls.
    Property { path: PrimPath, attr: String },
    /// On a control of a panel: the panel's kind (`effect_controls`) and the
    /// control's accessible name.
    Control { panel: String, control: String },
}

/// Who a pointer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    /// Someone else on the shared project.
    Collaborator,
    /// An agent (MCP), here or a collaborator's.
    Agent,
}

/// One pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    /// Unique among the pointers: a collaborator's client ID, an agent's.
    pub id: String,
    pub name: String,
    pub color: Color32,
    pub kind: PointerKind,
    pub at: PointerAt,
    /// What its owner does there ("Change Position").
    pub doing: Option<String>,
}

impl Pointer {
    /// A named actor can also point to a timeline bar for a hidden property.
    pub fn has_actor(&self) -> bool {
        actors::matches(self)
    }
}

/// Everyone's pointers (an app resource): each source sets its own.
#[derive(Clone, Default)]
pub struct Pointers(Arc<RwLock<HashMap<String, Vec<Pointer>>>>);

impl Pointers {
    /// Replace the pointers of `source` (e.g. `"collaborators"`).
    pub fn set(&self, source: &str, pointers: Vec<Pointer>) {
        let mut all = self.0.write().unwrap();
        if pointers.is_empty() {
            all.remove(source);
        } else {
            all.insert(source.to_owned(), pointers);
        }
    }

    /// The pointers of one source.
    pub fn of_source(&self, source: &str) -> Vec<Pointer> {
        self.0
            .read()
            .unwrap()
            .get(source)
            .cloned()
            .unwrap_or_default()
    }

    /// Every source's pointers.
    pub fn all(&self) -> Vec<Pointer> {
        let all = self.0.read().unwrap();
        let mut sources: Vec<&String> = all.keys().collect();
        sources.cold_sort();
        sources
            .into_iter()
            .flat_map(|s| all[s].iter().cloned())
            .collect()
    }

    /// The pointers of `resources` (none without the resource).
    pub fn of(resources: &bae_app::Resources) -> Vec<Pointer> {
        resources
            .get::<Pointers>()
            .map(Pointers::all)
            .unwrap_or_default()
    }
}

/// How long a pointer takes to fade out once it is gone.
pub const FADE: Duration = Duration::from_millis(300);

/// Each shown pointer's place on screen, gliding to where it was last seen.
#[derive(Clone, Debug, Default)]
pub struct Trail {
    shown: HashMap<String, Shown>,
    last: Option<Instant>,
}

#[derive(Clone, Debug)]
struct Shown {
    agent: bool,
    actor: actors::State,
    anchored: bool,
    pos: Pos2,
    target: Pos2,
    /// When the target last moved, and the time between its last two moves
    /// (how often the source's updates come).
    moved: Instant,
    every: f32,
    name: String,
    color: Color32,
    doing: Option<String>,
    gone: Option<Instant>,
}

/// A pointer to draw: where, how opaque.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    agent: bool,
    pose: Option<actors::Pose>,
    pub id: String,
    pub pos: Pos2,
    pub alpha: f32,
    pub name: String,
    pub color: Color32,
    pub doing: Option<String>,
}

impl Trail {
    /// Where to draw the pointers now: `targets` are the pointers this panel
    /// shows and where they are in the panel's own space (comp pixels for a
    /// viewer: its zoom and pan then move them at once, only their owner's
    /// moves glide). Returns them in that space and whether any still moves
    /// or fades (repaint then).
    pub fn update(&mut self, now: Instant, targets: &[(Pos2, &Pointer)]) -> (Vec<Drawn>, bool) {
        self.update_with(now, targets, 1., false, |_, _| None)
    }

    /// The caller can supply a grip already painted by the shared motion step.
    /// Following that sample directly avoids a second delay on moving bars.
    pub fn update_with(
        &mut self,
        now: Instant,
        targets: &[(Pos2, &Pointer)],
        ppp: f32,
        static_only: bool,
        grip: impl Fn(&Pointer, Pos2) -> Option<Pos2>,
    ) -> (Vec<Drawn>, bool) {
        let dt = self
            .last
            .map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32());
        self.last = Some(now);
        for (pos, p) in targets {
            match self.shown.get_mut(&p.id) {
                Some(s) => {
                    let agent = p.kind == PointerKind::Agent;
                    s.actor.bind(p, s.name != p.name || s.agent != agent);
                    s.agent = agent;
                    let pinned = if s.actor.matches() {
                        grip(p, *pos)
                    } else {
                        None
                    };
                    let target = pinned.unwrap_or(*pos);
                    s.anchored = pinned.is_some();
                    if s.target != target || s.doing != p.doing {
                        let since = now.saturating_duration_since(s.moved).as_secs_f32();
                        s.every = since.clamp(0.016, 1.0);
                        s.moved = now;
                        s.target = target;
                    }
                    if s.gone.take().is_some() {
                        s.pos = *pos;
                    }
                    s.name.clone_from(&p.name);
                    s.color = p.color;
                    s.doing.clone_from(&p.doing);
                }
                None => {
                    let mut actor = actors::State::default();
                    actor.bind(p, true);
                    let pinned = if actor.matches() { grip(p, *pos) } else { None };
                    let target = pinned.unwrap_or(*pos);
                    self.shown.insert(
                        p.id.clone(),
                        Shown {
                            agent: p.kind == PointerKind::Agent,
                            actor,
                            anchored: pinned.is_some(),
                            pos: target,
                            target,
                            moved: now,
                            every: 0.05,
                            name: p.name.clone(),
                            color: p.color,
                            doing: p.doing.clone(),
                            gone: None,
                        },
                    );
                }
            }
        }
        for (id, s) in &mut self.shown {
            if s.gone.is_none() && !targets.iter().any(|(_, p)| p.id == *id) {
                s.gone = Some(now);
            }
        }
        self.shown.retain(|_, s| {
            s.gone
                .is_none_or(|g| now.saturating_duration_since(g) < FADE)
        });
        let mut busy = false;
        let mut out: Vec<Drawn> = self
            .shown
            .iter_mut()
            .map(|(id, s)| {
                // Glide over about the time between two updates, so a
                // pointer seen a few times a second still moves smoothly.
                if s.actor.matches() {
                    let dt = if s.moved == now && dt > crate::motion::MAX_INTERVAL {
                        1. / 60.
                    } else {
                        dt
                    };
                    s.pos = s
                        .actor
                        .position(s.pos, s.target, dt, ppp, static_only, s.anchored);
                } else {
                    let tau = (s.every * 0.5).clamp(0.03, 0.25);
                    let k = 1.0 - (-dt / tau).exp();
                    s.pos += (s.target - s.pos) * k;
                }
                if (s.target - s.pos).length() < 0.25 {
                    s.pos = s.target;
                } else {
                    busy = true;
                }
                let alpha = s.gone.map_or(1.0, |g| {
                    busy = true;
                    1.0 - now.saturating_duration_since(g).as_secs_f32() / FADE.as_secs_f32()
                });
                Drawn {
                    agent: s.agent,
                    pose: s.actor.pose(now, s.moved, s.doing.as_deref(), static_only),
                    id: id.clone(),
                    pos: s.pos,
                    alpha: alpha.clamp(0.0, 1.0),
                    name: s.name.clone(),
                    color: s.color,
                    doing: s.doing.clone(),
                }
            })
            .collect();
        out.cold_sort_by(|a, b| a.id.cmp(&b.id));
        (out, busy)
    }
}

/// Draws a pointer: an arrow with its tip at `d.pos`, the name (and what
/// its owner does) on a tag in its color below right of it.
pub fn paint(p: &Painter, d: &Drawn) {
    paint_in_row(p, d, f32::INFINITY, |_| false);
}

pub fn paint_in_row(
    p: &Painter,
    d: &Drawn,
    row_height: f32,
    obstacle: impl Fn(egui::Rect) -> bool,
) {
    let display = if d.agent {
        Display::new(&preferences())
    } else {
        // A collaborator may share the same atlas but never changes its resolution.
        Display {
            percent: 100,
            name: true,
            dragging: true,
        }
    };
    let body = d
        .pose
        .and_then(|pose| actors::paint(p, pose, d, row_height * 1.5, display));
    badge(p, d, display, body, &obstacle);
}

fn badge(
    p: &Painter,
    d: &Drawn,
    display: Display,
    body: Option<(egui::Rect, Color32)>,
    obstacle: &dyn Fn(egui::Rect) -> bool,
) {
    let a = |c: Color32| c.gamma_multiply(d.alpha);
    let tip = d.pos;
    let zoom = display.zoom();
    let arrow = vec![
        tip,
        tip + vec2(0.0, 15.0) * zoom,
        tip + vec2(4.0, 11.5) * zoom,
        tip + vec2(7.5, 18.0) * zoom,
        tip + vec2(10.0, 16.8) * zoom,
        tip + vec2(6.6, 10.5) * zoom,
        tip + vec2(11.5, 10.5) * zoom,
    ];
    p.add(Shape::convex_polygon(
        arrow,
        a(body.map_or(d.color, |(_, c)| c)),
        Stroke::new(zoom, a(Color32::WHITE)),
    ));
    if !display.name {
        return;
    }
    let text = match (&d.doing, body) {
        (Some(doing), None) => format!("{} · {doing}", d.name),
        _ => d.name.clone(),
    };
    if let Some((rect, accent)) = body {
        let light = theme::is_light();
        let ink = if light {
            Color32::from_rgb(35, 35, 39)
        } else {
            Color32::WHITE
        };
        let bg = if light {
            Color32::from_rgb(250, 250, 253)
        } else {
            Color32::from_rgb(56, 57, 62)
        };
        let galley = p.layout_no_wrap(text, egui::FontId::proportional(11. * zoom), a(ink));
        let size = galley.size() + vec2(13., 5.) * zoom;
        let at = rect.right_center() + vec2(4. * zoom, -size.y / 2.);
        let bounds = p.clip_rect();
        let tag = [
            at,
            at + vec2(0., size.y),
            at - vec2(0., size.y),
            rect.left_center() - vec2(size.x + 16. * zoom, size.y / 2.),
        ]
        .into_iter()
        .map(|pos| egui::Rect::from_min_size(pos, size))
        .find(|r| bounds.contains_rect(*r) && !obstacle(*r));
        if let Some(tag) = tag {
            p.rect_filled(tag, 4. * zoom, a(bg));
            p.rect_filled(
                egui::Rect::from_min_size(
                    tag.min + vec2(3., 3.) * zoom,
                    vec2(2. * zoom, size.y - 6. * zoom),
                ),
                zoom,
                a(accent),
            );
            p.galley(tag.min + vec2(8., 2.) * zoom, galley, a(ink));
        }
        return;
    }
    let ink = if d.color.r() as u32 + d.color.g() as u32 + d.color.b() as u32 > 3 * 160 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let mut font = theme::small();
    font.size *= zoom;
    let galley = p.layout_no_wrap(text, font, a(ink));
    let at = tip + vec2(12.0, 16.0) * zoom;
    let tag = egui::Rect::from_min_size(at, galley.size() + vec2(8.0, 4.0) * zoom);
    p.rect_filled(tag, 3.0 * zoom, a(d.color));
    p.galley(
        pos2(tag.left() + 4.0 * zoom, tag.top() + 2.0 * zoom),
        galley,
        a(ink),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(id: &str) -> Pointer {
        Pointer {
            id: id.into(),
            name: "Alex".into(),
            color: Color32::from_rgb(0x40, 0x96, 0xf3),
            kind: PointerKind::Collaborator,
            at: PointerAt::Viewer {
                comp: "/comps/A".parse().unwrap(),
                pos: [0.0, 0.0],
            },
            doing: None,
        }
    }

    /// A pointer shows where it is first seen, glides to where it is seen
    /// next, and fades out once gone.
    #[test]
    fn a_pointer_glides_and_fades_out() {
        let mut trail = Trail::default();
        let p = pointer("c-1");
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let (shown, _) = trail.update(t0, &[(pos2(10.0, 10.0), &p)]);
        assert_eq!(shown[0].pos, pos2(10.0, 10.0));
        // Seen 300 ms later 100 pt to the right (a shared folder's pace):
        // on its way, then there.
        let (shown, busy) = trail.update(ms(300), &[(pos2(110.0, 10.0), &p)]);
        assert!(busy);
        assert!(
            shown[0].pos.x > 10.0 && shown[0].pos.x < 110.0,
            "{:?}",
            shown[0].pos
        );
        let (shown, _) = trail.update(ms(350), &[(pos2(110.0, 10.0), &p)]);
        assert!(
            shown[0].pos.x > 10.0 && shown[0].pos.x < 110.0,
            "{:?}",
            shown[0].pos
        );
        let (shown, busy) = trail.update(ms(2000), &[(pos2(110.0, 10.0), &p)]);
        assert_eq!(shown[0].pos, pos2(110.0, 10.0));
        assert!(!busy);
        // Gone: fading out where it was, then not drawn.
        let (_, busy) = trail.update(ms(2100), &[]);
        assert!(busy);
        let (shown, _) = trail.update(ms(2250), &[]);
        assert_eq!(shown[0].pos, pos2(110.0, 10.0));
        assert!(shown[0].alpha > 0.0 && shown[0].alpha < 1.0);
        let (shown, _) = trail.update(ms(2500), &[]);
        assert!(shown.is_empty());
    }

    #[test]
    fn settings_scale_only_agents_around_the_exact_tip() {
        let local = Arc::new(Local::default());
        LOCAL.set(Some(local.clone()));
        let tip = pos2(31.5, 65.25);
        let ctx = crate::testing::ctx_with_fonts();
        for percent in [50, 100, 200] {
            local.change(
                &serde_json::json!({(SIZE):percent, (SHOW_NAME):false}),
                false,
            );
            for agent in [true, false] {
                let mut target = pointer("a");
                if agent {
                    target.kind = PointerKind::Agent;
                }
                let (drawn, _) = Trail::default().update(Instant::now(), &[(tip, &target)]);
                let mut out = ctx.run_ui(Default::default(), |ui| paint(ui.painter(), &drawn[0]));
                out.textures_delta.clear();
                let arrow = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Path(p) => Some(p),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(arrow.points[0], tip);
                let zoom = if agent { percent as f32 / 100. } else { 1. };
                assert_eq!(arrow.points[3], tip + vec2(7.5, 18.) * zoom);
                assert_eq!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Text(_))),
                    !agent
                );
            }
        }
        LOCAL.take();
    }

    #[test]
    fn sources_set_their_own_pointers() {
        let all = Pointers::default();
        all.set("collaborators", vec![pointer("c-1")]);
        all.set("agents", vec![pointer("agent:claude")]);
        assert_eq!(all.all().len(), 2);
        all.set("collaborators", Vec::new());
        assert_eq!(
            all.all().into_iter().map(|p| p.id).collect::<Vec<_>>(),
            ["agent:claude"]
        );
    }
}
