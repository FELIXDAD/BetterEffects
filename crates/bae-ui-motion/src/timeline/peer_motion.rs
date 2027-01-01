//! The document, hit regions and drags use the final geometry throughout.
//! Only peers' and agents' last painted positions and velocities persist.
use super::*;
use bae_model::{Change, EventOrigin};
use bae_ui::motion::{self, Kind, Step};
use bae_ui::pointers::{PointerAt, Pointers};
use bae_ui::presence::Collaborator;
use egui::Vec2;
use std::time::{Duration, Instant};

const TINT_SECONDS: f64 = 0.25;
const LIMIT: usize = 200;

/// Journal ranges, not the presence of a pointer, identify writes made by
/// local agents using the person's author ID. Merge consecutive calls.
#[derive(Debug)]
pub(crate) struct AgentEdits {
    batches: Vec<std::ops::Range<u64>>,
    last: Instant,
}

impl AgentEdits {
    pub(super) fn active(&self) -> bool {
        crate::presence::frame_time().saturating_duration_since(self.last) < Duration::from_secs(3)
    }
}

impl crate::Session {
    /// Record one local agent dispatch on the UI thread, including reads
    /// that precede an edit. A quiet session needs no geometry collection.
    pub fn agent_batch(&mut self, before: u64, after: u64) {
        let now = crate::presence::frame_time();
        let edits = self.agent_edits.get_or_insert_with(|| {
            Box::new(AgentEdits {
                batches: Vec::new(),
                last: now,
            })
        });
        edits.last = now;
        if before < after {
            if let Some(last) = edits.batches.last_mut()
                && last.end == before
            {
                last.end = after;
            } else {
                // Older revisions have fallen outside the bounded stage journal.
                if edits.batches.len() >= 64 {
                    edits.batches.remove(0);
                }
                edits.batches.push(before..after);
            }
        }
    }
}

type View = (PrimPath, Rect, Time, Time, f32, f32, f32);

#[derive(Default)]
pub(super) struct Motion {
    view: Option<View>,
    revision: u64,
    tracks: Vec<Track>,
    previous_keys: Vec<Key>,
    key_track: usize,
    cursor: usize,
    last_time: Option<f64>,
    steps: [Option<Step>; 3],
    fade: Option<(f32, f32)>,
}

struct Key {
    index: usize,
    shown: Pos2,
    target: Pos2,
    velocity: Vec2,
}

struct Track {
    path: PrimPath,
    attr: String,
    bar: Option<Rect>,
    target: Option<Rect>,
    velocity: [Vec2; 2],
    keys: Vec<Key>,
    seen: bool,
    edit: Option<Move>,
}

struct Move {
    start: Option<f64>,
    tint: Color32,
    amount: f32,
    kind: Kind,
    anchor: Option<f32>,
    moving: bool,
}

impl Track {
    fn slide(&mut self, from: Rect, target: Rect, step: &Step) -> Rect {
        let shown = Rect {
            min: step.point(from.min, target.min, &mut self.velocity[0]),
            max: step.point(from.max, target.max, &mut self.velocity[1]),
        };
        self.target = Some(target);
        if let Some(edit) = &mut self.edit {
            edit.moving = shown != target;
        }
        shown
    }
}

fn folded(rect: Rect, y: f32) -> Rect {
    Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y))
}

impl TimelinePanel {
    /// The painted bar's top edge (also during removal) or the nearest key center.
    /// The result already includes the spring's movement.
    pub fn motion_anchor(&self, path: &PrimPath, attr: Option<&str>, target: Pos2) -> Option<Pos2> {
        let tracks = &self.peer_motion.as_ref()?.tracks;
        if let Some(attr) = attr
            && let Some(row) = tracks
                .iter()
                .find(|r| r.path == *path && r.attr == attr && r.edit.is_some())
            && let Some(key) = row.keys.iter().min_by(|a, b| {
                a.target
                    .distance_sq(target)
                    .total_cmp(&b.target.distance_sq(target))
            })
        {
            return Some(key.shown);
        }
        let row = tracks
            .iter()
            .find(|r| r.path == *path && r.attr.is_empty() && r.edit.is_some())?;
        let (bar, goal) = (row.bar?, row.target?);
        let fraction = ((target.x - goal.left()) / goal.width().max(1.)).clamp(0., 1.);
        Some(pos2(bar.left() + fraction * bar.width(), bar.top()))
    }
}

impl Motion {
    fn track(&mut self, path: &PrimPath, attr: &str) -> usize {
        self.tracks
            .iter()
            .position(|t| t.path == *path && t.attr == attr)
            .unwrap_or_else(|| {
                self.tracks.push(Track {
                    path: path.clone(),
                    attr: attr.to_owned(),
                    bar: None,
                    target: None,
                    velocity: [Vec2::ZERO; 2],
                    keys: Vec::new(),
                    seen: false,
                    edit: None,
                });
                self.tracks.len() - 1
            })
    }

    pub(super) fn bar(&mut self, path: &PrimPath, target: Rect, ink: &mut Color32) -> Rect {
        let i = self.track(path, "");
        let row = &mut self.tracks[i];
        row.seen = true;
        let shown = if let Some(edit) = &row.edit {
            let from = row
                .bar
                .unwrap_or_else(|| folded(target, edit.anchor.unwrap_or(target.center().y)));
            if edit.start.is_some() {
                *ink = theme::lerp(*ink, edit.tint, edit.amount);
                row.slide(
                    from,
                    target,
                    self.steps[edit.kind as usize].as_ref().unwrap(),
                )
            } else {
                from
            }
        } else {
            row.velocity = [Vec2::ZERO; 2];
            target
        };
        eprintln!(
            "TRACE019 bar {} {:.4} {:.4} {:.4} {:.4} {:.4}",
            path.as_str(),
            shown.left(),
            shown.right(),
            target.left(),
            target.right(),
            shown.top()
        );
        row.bar = Some(shown);
        shown
    }

    // Indices are local to the property, even after clipping. Reuse a single
    // scratch buffer for the previous frame and scan each sorted list once.
    pub(super) fn key(
        &mut self,
        key: &KeyRef,
        index: usize,
        first: bool,
        center: &mut Pos2,
        ink: &mut Color32,
    ) -> Option<Color32> {
        if first {
            self.key_track = self.track(&key.path, &key.attr);
            let row = &mut self.tracks[self.key_track];
            row.seen = true;
            self.previous_keys.clear();
            std::mem::swap(&mut self.previous_keys, &mut row.keys);
            self.cursor = 0;
        }
        let row = &mut self.tracks[self.key_track];
        let target = *center;
        let mut velocity = Vec2::ZERO;
        if let Some(edit) = &mut row.edit {
            while let Some(old) = self.previous_keys.get(self.cursor) {
                if old.index >= index {
                    if old.index == index {
                        velocity = old.velocity;
                        *center = if edit.start.is_some() {
                            self.steps[edit.kind as usize].unwrap().point(
                                old.shown,
                                target,
                                &mut velocity,
                            )
                        } else {
                            old.shown
                        };
                        edit.moving |= *center != target;
                    }
                    break;
                }
                self.cursor += 1;
            }
            *ink = theme::lerp(*ink, edit.tint, edit.amount);
        }
        eprintln!(
            "TRACE019 key {} {} {:.4} {:.4} {:.4}",
            key.path.as_str(),
            index,
            center.x,
            target.x,
            center.y
        );
        row.keys.push(Key {
            index,
            shown: *center,
            target,
            velocity,
        });
        row.edit
            .as_ref()
            .filter(|edit| edit.amount > 0.)
            .map(|edit| edit.tint.gamma_multiply(edit.amount))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin(
        &mut self,
        cx: &PanelContext<'_>,
        comp: &PrimPath,
        people: &[Collaborator],
        body: Rect,
        axis: &TimeAxis,
        offset: f32,
        ui: &Ui,
        busy: &[PrimPath],
        agents: Option<&AgentEdits>,
        prior: (u64, &[(Rect, PrimPath)]),
    ) {
        let stage = cx.stage;
        let view = (
            comp.clone(),
            body,
            axis.start,
            axis.span,
            axis.left,
            axis.width,
            offset,
        );
        // Idle time belongs to the old document. Once an edit is in motion,
        // use actual presentation intervals, including missed frames.
        let (now, interval) = ui.input(|i| (i.time, i.predicted_dt));
        let dt = self
            .last_time
            .replace(now)
            .map_or(interval, |prev| (now - prev) as f32);
        let scale = ui.pixels_per_point();
        if self.view.as_ref() != Some(&view) {
            self.tracks.clear();
            self.fade = None;
            let first_call =
                self.view.is_none() && agents.is_some_and(|a| a.active()) && prior.0 != 0;
            self.view = Some(view);
            let _ = stage.changes_since(stage.revision());
            self.revision = stage.revision();
            if first_call && prior.0 != self.revision {
                self.revision = prior.0;
                for (rect, path) in prior.1 {
                    let i = self.track(path, "");
                    self.tracks[i].bar = Some(*rect);
                }
            }
        }
        let fading = self.fade.is_some();
        if self.revision != stage.revision() {
            self.receive(cx, comp, people, agents, busy);
        }
        self.revision = stage.revision();
        self.steps = [None; 3];
        let skip = !(0.0..=motion::MAX_INTERVAL).contains(&dt);
        if skip {
            self.fade = None;
        } else if fading && let Some((opacity, velocity)) = &mut self.fade {
            *opacity = Step::new(Kind::Disappear, dt, 255.).scalar(*opacity, 0., velocity);
        }
        for row in &mut self.tracks {
            row.seen = false;
            let Some(edit) = &mut row.edit else { continue };
            if busy
                .iter()
                .any(|target| target.is_prefix_of(&row.path) || row.path.is_prefix_of(target))
            {
                edit.start = None;
                edit.amount = 0.;
                continue;
            }
            let age = now - *edit.start.get_or_insert(now);
            if skip || (!edit.moving && age >= TINT_SECONDS) {
                row.edit = None;
                continue;
            }
            let t = (age / TINT_SECONDS) as f32;
            edit.amount = motion::settings().tint * (1. - t).clamp(0., 1.);
            edit.moving = false;
            self.steps[edit.kind as usize].get_or_insert_with(|| Step::new(edit.kind, dt, scale));
        }
    }

    pub(super) fn finish(&mut self, ui: &Ui, body: Rect) {
        let painter = ui.painter().with_clip_rect(body);
        let mut repaint = false;
        self.tracks.retain_mut(|row| {
            if let Some(edit) = &row.edit
                && edit.start.is_some()
            {
                if !row.seen
                    && edit.kind == Kind::Disappear
                    && let Some(from) = row.bar
                {
                    let ink = edit.tint.gamma_multiply(edit.amount * 2.);
                    let target = row
                        .target
                        .filter(|t| t.height() == 0.)
                        .unwrap_or_else(|| folded(from, from.center().y));
                    let rect = row.slide(
                        from,
                        target,
                        self.steps[Kind::Disappear as usize].as_ref().unwrap(),
                    );
                    if rect.height() > 0. {
                        painter.rect_filled(rect, 0., ink);
                        row.bar = Some(rect);
                        row.seen = true;
                    }
                }
                if let Some(edit) = &row.edit {
                    repaint |= row.seen && (edit.moving || edit.amount > 0.);
                }
            }
            row.seen
        });
        if let Some((alpha, _)) = self.fade {
            if alpha > 0. {
                painter.rect_filled(body, 0., color::PANEL.gamma_multiply(alpha));
                repaint = true;
            } else {
                self.fade = None;
            }
        }
        if repaint {
            ui.ctx().request_repaint();
        } else {
            self.last_time = None;
        }
    }

    fn receive(
        &mut self,
        cx: &PanelContext<'_>,
        comp: &PrimPath,
        people: &[Collaborator],
        agents: Option<&AgentEdits>,
        busy: &[PrimPath],
    ) {
        let Some(events) = cx.stage.changes_with_revisions_since(self.revision) else {
            self.tracks.clear();
            return;
        };
        let folder = query::layers_folder(comp);
        let mut touched = Vec::<(PrimPath, bool, bool, Option<&bae_model::AuthorId>)>::new();
        let mut local = Vec::new();
        for (before, event) in events {
            let from_agent = event
                .author
                .as_ref()
                .is_some_and(bae_model::AuthorId::is_agent)
                || event.sublayers.iter().any(|s| s.is_agent_proposal());
            let remote = match event.origin {
                EventOrigin::Remote => {
                    from_agent
                        || event
                            .author
                            .as_ref()
                            .is_none_or(|id| id.is_user() && id != cx.author)
                }
                EventOrigin::Local => {
                    from_agent
                        || agents.is_some_and(|a| a.batches.iter().any(|b| b.contains(&before)))
                }
                _ => false,
            };
            for change in &event.changes {
                let Some(path) = change.path().child_of_holding(&folder) else {
                    continue;
                };
                if !remote {
                    if self.tracks.iter().any(|r| path.is_prefix_of(&r.path))
                        && !local.contains(&path)
                    {
                        local.push(path);
                    }
                    continue;
                }
                let created =
                    change.path() == &path && matches!(change, Change::PrimCreated { .. });
                let removed =
                    change.path() == &path && matches!(change, Change::PrimRemoved { .. });
                if let Some((_, add, del, author)) = touched.iter_mut().find(|(p, ..)| *p == path) {
                    *add |= created;
                    *del |= removed;
                    if *author != event.author.as_ref() {
                        *author = None;
                    }
                } else {
                    touched.push((path, created, removed, event.author.as_ref()));
                    if touched.len() > LIMIT {
                        break;
                    }
                }
            }
            if touched.len() > LIMIT {
                break;
            }
        }
        for row in &mut self.tracks {
            if local.iter().any(|p| p.is_prefix_of(&row.path)) {
                row.edit = None;
            }
        }
        if touched.is_empty() {
            return;
        }
        // Headless tests get their preference from egui's animation time.
        let reduced = !cfg!(test) && bae_platform::system::reduced_motion();
        if reduced || touched.len() > LIMIT {
            self.tracks.clear();
            self.fade = (!reduced && busy.is_empty()).then_some((0.5, 0.));
            return;
        }
        for (path, created, removed, author) in touched {
            if local.contains(&path) {
                continue;
            }
            // Anonymous and mixed batches cannot be attributed from presence.
            let peer = author.and_then(|id| people.iter().find(|p| p.author.as_ref() == Some(id)));
            let tint = peer.map_or(color::ACCENT, |p| p.color);
            let mut anchor = None;
            if created {
                self.track(&path, "");
                if let Some(peer) = peer
                    && let Some(pointers) = cx.resources.get::<Pointers>()
                {
                    for p in pointers.of_source("collaborators") {
                        if p.id == peer.id
                            && let PointerAt::Timeline {
                                comp: at,
                                layer: Some(l),
                                ..
                            } = p.at
                            && at == *comp
                        {
                            anchor = self
                                .tracks
                                .iter()
                                .find(|r| r.path == l && r.bar.is_some())
                                .and_then(|r| r.bar)
                                .map(|r| r.center().y);
                            break;
                        }
                    }
                }
            }
            for row in &mut self.tracks {
                if path.is_prefix_of(&row.path) {
                    row.edit = Some(Move {
                        start: None,
                        tint,
                        amount: 0.,
                        kind: if removed {
                            Kind::Disappear
                        } else if created {
                            Kind::Appear
                        } else {
                            Kind::Move
                        },
                        moving: true,
                        anchor,
                    });
                }
            }
        }
    }
}
