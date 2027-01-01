//! Remote edits are presentation only. The painters keep the last displayed
//! rectangle or key centers, while hit targets always use the current model.
use super::*;
use bae_model::{Change, EventOrigin};
use bae_ui::pointers::{PointerAt, Pointers};
use bae_ui::presence::Collaborator;

const SLIDE: f64 = 0.18;
const END: f64 = 0.30;
const LIMIT: usize = 200;

#[derive(Default)]
pub(super) struct Motion {
    view: Option<(PrimPath, Rect, Time, Time, f32, f32)>,
    revision: u64,
    tracks: Vec<Track>,
    // Swap a single scratch buffer between tracks, even for a dense waveform.
    previous_keys: Vec<(usize, Pos2)>,
    key_track: usize,
    cursor: usize,
    fade: Option<f64>,
}

// One entry per visible property or bar. A move has no copy of the points.
struct Track {
    path: PrimPath,
    attr: String,
    bar: Option<Rect>,
    keys: Vec<(usize, Pos2)>,
    seen: bool,
    edit: Option<Move>,
}

struct Move {
    start: Option<f64>,
    tint: Color32,
    amount: f32,
    previous: f32,
    step: f32,
    removed: bool,
    anchor: Option<f32>,
}

impl Move {
    // Apply just the fraction of the remaining distance due this frame.
    // Interruptions can then resume at the actual last displayed position.
    fn advance(&mut self, now: f64, held: bool) -> bool {
        if held {
            self.start = None;
            self.previous = 0.;
            self.step = 0.;
            self.amount = 0.;
            return true;
        }
        let age = now - *self.start.get_or_insert(now);
        let t = (age / SLIDE).clamp(0., 1.) as f32;
        let progress = t * t * (3. - 2. * t);
        self.step = if progress >= 1. || self.previous >= 1. {
            1.
        } else {
            (progress - self.previous) / (1. - self.previous)
        };
        self.previous = progress;
        self.amount = 0.35 * ((END - age) / (END - SLIDE)).clamp(0., 1.) as f32;
        age < END
    }
}

fn folded(rect: Rect, y: f32) -> Rect {
    Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y))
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
        let mut shown = target;
        if let Some(edit) = &row.edit {
            let from = row
                .bar
                .unwrap_or_else(|| folded(target, edit.anchor.unwrap_or(target.center().y)));
            shown = from.lerp_towards(&target, edit.step);
            *ink = theme::lerp(*ink, edit.tint, edit.amount);
        }
        row.bar = Some(shown);
        shown
    }

    // Key indices are local to the property, even if a key leaves the viewport.
    // Both sequences are in index order, so only one forward pass is needed.
    pub(super) fn key(
        &mut self,
        key: &KeyRef,
        index: usize,
        first: bool,
        center: &mut Pos2,
        ink: &mut Color32,
    ) {
        if first {
            self.key_track = self.track(&key.path, &key.attr);
            let row = &mut self.tracks[self.key_track];
            row.seen = true;
            self.previous_keys.clear();
            std::mem::swap(&mut self.previous_keys, &mut row.keys);
            self.cursor = 0;
        }
        let row = &mut self.tracks[self.key_track];
        if let Some(edit) = &row.edit {
            while let Some(&(old_index, old)) = self.previous_keys.get(self.cursor) {
                if old_index >= index {
                    if old_index == index {
                        *center = old.lerp(*center, edit.step);
                    }
                    break;
                }
                self.cursor += 1;
            }
            *ink = theme::lerp(*ink, edit.tint, edit.amount);
        }
        row.keys.push((index, *center));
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
        now: f64,
        busy: &[PrimPath],
    ) {
        let stage = cx.stage;
        let view = (comp.clone(), body, axis.start, axis.span, axis.left, offset);
        if self.view.as_ref() != Some(&view) {
            self.tracks.clear();
            self.fade = None;
            self.view = Some(view);
            let _ = stage.changes_since(stage.revision());
        } else if self.revision != stage.revision() {
            self.receive(cx, comp, people, now, busy);
        }
        self.revision = stage.revision();
        for row in &mut self.tracks {
            row.seen = false;
            if let Some(edit) = &mut row.edit {
                let held = busy
                    .iter()
                    .any(|target| target.is_prefix_of(&row.path) || row.path.is_prefix_of(target));
                if !edit.advance(now, held) {
                    row.edit = None;
                }
            }
        }
    }

    pub(super) fn finish(&mut self, ui: &Ui, body: Rect, now: f64) {
        let painter = ui.painter().with_clip_rect(body);
        let mut repaint = false;
        self.tracks.retain_mut(|row| {
            if let Some(edit) = &row.edit {
                if !row.seen
                    && edit.removed
                    && let Some(from) = row.bar
                {
                    let rect = from.lerp_towards(&folded(from, from.center().y), edit.step);
                    painter.rect_filled(rect, 0., edit.tint.gamma_multiply(edit.amount * 2.));
                    row.bar = Some(rect);
                    row.seen = true;
                }
                repaint |= row.seen && edit.start.is_some();
            }
            row.seen
        });
        if let Some(start) = self.fade {
            let left = 1. - ((now - start) / SLIDE) as f32;
            if left > 0. {
                painter.rect_filled(body, 0., color::PANEL.gamma_multiply(0.5 * left));
                repaint = true;
            } else {
                self.fade = None;
            }
        }
        if repaint {
            ui.ctx().request_repaint();
        }
    }

    fn receive(
        &mut self,
        cx: &PanelContext<'_>,
        comp: &PrimPath,
        people: &[Collaborator],
        now: f64,
        busy: &[PrimPath],
    ) {
        let Some(events) = cx.stage.changes_since(self.revision) else {
            self.tracks.clear();
            return;
        };
        let folder = query::layers_folder(comp);
        let mut touched = Vec::<(PrimPath, bool, bool, Option<&bae_model::AuthorId>)>::new();
        let mut local = Vec::new();
        for event in events {
            let remote = event.origin == EventOrigin::Remote
                && event
                    .author
                    .as_ref()
                    .is_none_or(|id| id.is_user() && id != cx.author)
                && !event.sublayers.iter().any(|s| s.is_agent_proposal());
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
            self.fade = (!reduced && busy.is_empty()).then_some(now);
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
                        previous: 0.,
                        step: 0.,
                        removed,
                        anchor,
                    });
                }
            }
        }
    }
}
