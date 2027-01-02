//! The stage: sublayers composed by strength, transactions, undo and events.

use std::any::{Any, TypeId};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::attr::{AttrSpec, Expression};
use crate::compose::PrimView;
use crate::crossed::{Called, Crossed, rename_literals};
use crate::error::{ModelError, Result};
use crate::event::{Change, EditNote, EventOrigin, StageEvent};
use crate::ids::{AuthorId, SublayerId};
use crate::kept::{Ids, Kept};
use crate::op::{Edit, Op};
use crate::path::PrimPath;
use crate::prim::{PrimSpec, PrimType, Specifier};
use crate::proposal_meta;
use crate::sublayer::{Left, Part, Revert, Stay, Stays, Strands, Sublayer, Turn, Writes, is_books};
use crate::value::Value;

/// Default maximum of undo steps kept per author ([`Stage::set_undo_limit`]).
pub const DEFAULT_UNDO_LIMIT: usize = 1000;

/// The switches of a locked layer that still change (AE 26.2.1: those that say
/// how it is drawn; not collapse, adjustment, 3D and what makes the layer).
pub fn editable_on_locked_layer(attr: &str) -> bool {
    matches!(
        attr,
        "locked"
            | "enabled"
            | "audio_enabled"
            | "solo"
            | "shy"
            | "label"
            | "quality"
            | "sampling"
            | "effects_enabled"
            | "motion_blur"
            | "frame_blending"
    )
}

/// Sublayer IDs that differ only in case or Unicode normalization form map to
/// the same files on macOS/Windows ([`SublayerId::file_key`]).
fn same_file_name(a: &SublayerId, b: &SublayerId) -> bool {
    a.same_file_as(b)
}

/// Handle returned by [`Stage::subscribe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionId(u64);

// `Sync` so that `&Stage` can be shared across threads for parallel evaluation
// (bae-anim / bae-render); callbacks are only ever called through `&mut Stage`.
type Subscriber = Box<dyn FnMut(&Stage, &StageEvent) + Send + Sync>;

mod paint;
/// Expressions that are there again: in which sublayer, of which prim and attribute, and
/// how many renames there had been when they were ([`crate::crossed`]).
pub(crate) type Said = Vec<(SublayerId, loro::TreeID, String, usize)>;

/// What takes a step back, or does it again, sublayer by sublayer.
type Edits = Vec<(SublayerId, Revert)>;

#[derive(Debug)]
struct UndoEntry {
    stroke: Option<Box<paint::Stroke>>,
    label: String,
    /// Edits that revert the step, in the order they must be applied.
    edits: Vec<(SublayerId, Revert)>,
    /// What undo did not take back (or redo not do again): it was somebody
    /// else's by then.
    left: Vec<(SublayerId, Revert)>,
    /// The group of the transactions that made it ([`Transaction::join_undo_group`]).
    group: Option<UndoGroup>,
    /// When it was made ([`Stage::clock`]): its number, also after it was undone
    /// and done again.
    at: u64,
    /// Since when all `edits` take back is as they expect, but for what others
    /// wrote since. 0: some of it was not when it was tried.
    since: u64,
    /// The last write of each sublayer when it was made, of a project with
    /// several: what is from later stays, however often it was undone since.
    seen: Seen,
    /// It took back this step of somebody else ([`Stage::undo_step`]).
    of: Option<StepOf>,
}

/// How far each sublayer was: what was written later is new.
#[derive(Clone, Debug, Default)]
struct Seen {
    stack: std::sync::Arc<[SublayerId]>,
    until: Box<[loro::Lamport]>,
}

impl Seen {
    fn until(&self, id: &SublayerId) -> loro::Lamport {
        let at = self.stack.iter().position(|s| s == id);
        at.map_or(0, |at| self.until[at])
    }
}

/// A step of an author.
#[derive(Clone, Debug)]
struct StepOf {
    author: AuthorId,
    label: String,
    at: u64,
    group: Option<UndoGroup>,
}

/// What undoing or redoing did.
#[derive(Default)]
struct Reverted {
    /// What takes it back, in the order it was done.
    back: Vec<(SublayerId, Revert)>,
    left: Vec<(SublayerId, Revert)>,
    changes: Vec<Change>,
    touched: Vec<SublayerId>,
    notes: Vec<EditNote>,
    said: Said,
}

/// A step that ends: what [`Stage::finish`] notes of it.
struct Ending<'a> {
    author: &'a AuthorId,
    label: &'a str,
    origin: EventOrigin,
    /// The transaction's undo group and whether it named the step.
    group: Option<(UndoGroup, bool)>,
    /// What undo and redo left before and are to try now.
    rest: Vec<(SublayerId, Revert)>,
    /// The step it undoes or does again (0: it is a new one).
    at: u64,
    of: Option<StepOf>,
    done: Reverted,
    /// [`UndoEntry::seen`] of a step that is undone or done again.
    seen: Option<Seen>,
    /// It left the expressions that name what it renamed
    /// ([`Transaction::leave_expressions`]).
    names_alone: bool,
}

/// What takes a merge back, as it was before it ([`Stage::undo_of_merge`]).
#[derive(Default)]
pub struct MergeUndo {
    /// Each with the writes the parts it is about were from.
    edits: Vec<(Edit, Writes)>,
}

impl From<Vec<Edit>> for MergeUndo {
    fn from(edits: Vec<Edit>) -> Self {
        let edits = edits.into_iter().map(|e| (e, Vec::new()));
        MergeUndo {
            edits: edits.collect(),
        }
    }
}

/// Joins transactions into one undo step: a transaction in a group is merged
/// into its author's last step when that step is of the same group and nothing
/// else was done since. A script that waits for a dialog, a file picker or a
/// render between its parts is one run in several transactions, undone in one.
/// It travels in a command's parameters as a number ([`crate::UNDO_GROUP`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UndoGroup(u64);

impl UndoGroup {
    /// A group no other has the id of.
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        UndoGroup(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for UndoGroup {
    fn default() -> Self {
        Self::new()
    }
}

/// Events and total changes kept for [`Stage::changes_since`].
const JOURNAL_EVENTS: usize = 64;
const JOURNAL_CHANGES: usize = 4096;

/// An open project: a stack of sublayers composed strongest-first.
///
/// For every prim path, each sublayer may hold a spec; for every attribute the
/// strongest sublayer with an opinion wins. A prim exists on the stage when at least
/// one sublayer has a `def` spec for it and its parent exists.
pub struct Stage {
    instance_id: u64,
    revision: u64,
    shared_reader: OnceLock<Arc<Self>>,
    changes: OnceLock<VecDeque<(u64, StageEvent)>>,
    pub(crate) sublayers: FxHashMap<SublayerId, Sublayer>,
    /// Strongest first.
    pub(crate) stack: Vec<SublayerId>,
    /// Whose steps somebody has taken one out of ([`Stage::undo_step`]): they may
    /// be in another order since than they were made in.
    mixed: FxHashSet<AuthorId>,
    /// Agents' proposals the user does not want to see now
    /// ([`Stage::hide_sublayer`]), and the stack without them.
    hidden: FxHashSet<SublayerId>,
    pub(crate) shown: Vec<SublayerId>,
    /// Other projects that cross-project references resolve against, by the
    /// `Reference::project` key.
    pub(crate) externals: FxHashMap<String, Stage>,
    /// Same-project references `(referencing prim, target prim)`, rebuilt lazily
    /// after structural changes; used to report changes at referencing paths.
    pub(crate) ref_index: Option<Vec<(PrimPath, PrimPath)>>,
    /// Steps so far that may have changed which prims there are, what they
    /// are or their AE ids ([`changes_numbers`]).
    pub(crate) settled: u64,
    /// What the step under way changed of that.
    pub(crate) step: Vec<Change>,
    pub(crate) kept: std::sync::Mutex<Kept>,
    pub(crate) stabilization: OnceLock<std::sync::Arc<crate::effect::stabilizer::saved::Cache>>,
    pub(crate) crossed: Crossed,
    /// The revision at which nothing was left to complete ([`Stage::has_parts`]).
    pub(crate) whole_at: AtomicU64,
    /// New layers get their numbers from a look at the whole project, to compare with.
    #[cfg(test)]
    pub(crate) looks_anew: bool,
    edit_target: SublayerId,
    undo: FxHashMap<AuthorId, VecDeque<UndoEntry>>,
    redo: FxHashMap<AuthorId, VecDeque<UndoEntry>>,
    /// Counts the steps made, undone and imported.
    clock: u64,
    /// When each author last made (or undid) one; `None`: whoever is elsewhere.
    wrote: Vec<(Option<AuthorId>, u64)>,
    /// The stack, shared by the steps ([`Seen`]).
    shared_stack: std::sync::Arc<[SublayerId]>,
    /// Undo steps kept per author (AE: Preferences > General > Levels of Undo).
    undo_limit: usize,
    subscribers: Vec<(SubscriptionId, Subscriber)>,
    next_subscription: u64,
    /// A preview is shown ([`Stage::preview`]).
    previewing: bool,
    /// [`Stage::set_names_apart`].
    names_apart: bool,
    /// [`Stage::locks_lifted`].
    locks_lifted: bool,
    /// [`Stage::in_step`].
    in_step: bool,
}

impl std::fmt::Debug for Stage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stage")
            .field("stack", &self.stack)
            .field("edit_target", &self.edit_target)
            .finish_non_exhaustive()
    }
}

impl Default for Stage {
    fn default() -> Self {
        Self::new()
    }
}

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

impl Stage {
    /// Identifies this open stage across edits, including undo and redo.
    /// Even a fresh copy at the same revision has its own identity.
    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// Identifies this exact composed document state, including after project replacement. Two
    /// stages have the same only when one is a copy of the other as it is ([`Self::reading_copy`]).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Inside a step ([`Self::transact`]): what it did so far is on the stage, but not yet in its
    /// [`Self::revision`], and can still be taken back.
    pub fn in_step(&self) -> bool {
        self.in_step
    }

    /// Notes that this stage, built from the mirrors of one that was at `revision` (and with the
    /// same projects attached), is what that one was.
    pub fn is_copy_of(&mut self, revision: u64) {
        self.shared_reader.take();
        self.revision = revision;
    }

    /// Share a read-only mirror between consumers of the same revision.
    /// Dropping or editing the source releases its reference. In-progress
    /// transactions cannot be shared because they still have the old revision.
    pub fn shared_reading_copy(&self) -> Arc<Self> {
        if self.in_step {
            return Arc::new(self.reading_copy());
        }
        self.shared_reader
            .get_or_init(|| Arc::new(self.reading_copy()))
            .clone()
    }

    /// Pin this composed stage, including linked projects. Call the returned
    /// reader on a worker to materialize it without serializing the project on the UI thread.
    /// The stage can be edited on while it does (not by the thread that reads).
    pub fn snapshot_reader(&self) -> Box<dyn FnOnce() -> Result<Self> + Send> {
        self.reader(true)
    }

    /// [`Stage::snapshot_reader`] for after a crash: whoever edited the stage may
    /// have stopped in the middle of it and is not waited for.
    pub fn crash_reader(&self) -> Box<dyn FnOnce() -> Result<Self> + Send> {
        self.reader(false)
    }

    fn reader(&self, aside: bool) -> Box<dyn FnOnce() -> Result<Self> + Send> {
        let layers: Vec<_> = self
            .stack
            .iter()
            .map(|id| self.sublayers[id].snapshot_reader(aside))
            .collect();
        let linked: Vec<_> = self
            .externals
            .iter()
            .map(|(k, v)| (k.clone(), v.reader(aside)))
            .collect();
        let hidden = self.hidden.clone();
        Box::new(move || {
            let mut stage = Self::from_sublayers(
                layers
                    .into_iter()
                    .map(|read| read())
                    .collect::<Result<_>>()?,
            )?;
            for (name, read) in linked {
                stage.externals.insert(name, read()?);
            }
            stage.hidden = hidden;
            stage.restack();
            Ok(stage)
        })
    }

    /// Changes since a previously observed version. A new project or an older
    /// version outside the bounded journal requires rebuilding the consumer.
    /// Tracking starts on the first read, so unopened projects pay no event-copy cost.
    pub fn changes_since(&self, revision: u64) -> Option<impl Iterator<Item = &StageEvent>> {
        Some(
            self.changes_with_revisions_since(revision)?
                .map(|(_, event)| event),
        )
    }

    /// The same journal with each event's preceding revision. A host can
    /// recognize a batch even when an agent writes on a person's undo stack.
    pub fn changes_with_revisions_since(
        &self,
        revision: u64,
    ) -> Option<impl Iterator<Item = (u64, &StageEvent)>> {
        let entries = self.changes.get_or_init(VecDeque::new);
        let from = if revision == self.revision {
            entries.len()
        } else {
            entries
                .iter()
                .position(|(previous, _)| *previous == revision)?
        };
        Some(
            entries
                .iter()
                .skip(from)
                .map(|(prev, event)| (*prev, event)),
        )
    }

    /// Whether what was worked out at `revision` still holds: no change since
    /// then `matters` to it. Kept by this, what looks at every layer of a comp
    /// is not done again on every step of a drag.
    pub fn holds_since(&self, revision: u64, mut matters: impl FnMut(&Change) -> bool) -> bool {
        // (The journal starts here, the first time.)
        self.changes_since(revision)
            .is_some_and(|mut events| !events.any(|e| e.changes.iter().any(&mut matters)))
    }

    /// A stage with one empty `root` sublayer as the edit target.
    pub fn new() -> Self {
        Self::from_sublayers(vec![Sublayer::new(SublayerId::root())]).expect("one sublayer")
    }

    /// The project as it is now, only for reading, for another thread: the
    /// prims are shared ([`Sublayer::mirror`]), nothing is decoded, and edits
    /// here go on meanwhile.
    pub fn reading_copy(&self) -> Self {
        let layers = self.shown_sublayers();
        let layers = layers.map(|l| Sublayer::from_mirror(l.mirror()));
        let mut copy = Self::from_sublayers(layers.collect()).expect("they are a stage's");
        let attached = self.externals.iter();
        if let Some(cache) = self.stabilization.get() {
            let _ = copy.stabilization.set(cache.clone());
        }
        copy.externals = attached
            .map(|(key, stage)| (key.clone(), stage.reading_copy()))
            .collect();
        if !self.in_step {
            copy.is_copy_of(self.revision);
        }
        copy
    }

    /// A stage over loaded sublayers, strongest first. The weakest one becomes the
    /// edit target.
    pub fn from_sublayers(sublayers: Vec<Sublayer>) -> Result<Self> {
        let stack: Vec<SublayerId> = sublayers.iter().map(|s| s.id().clone()).collect();
        let edit_target = stack
            .last()
            .cloned()
            .ok_or(ModelError::NotInStack(SublayerId::root()))?;
        let mut map: FxHashMap<SublayerId, Sublayer> = FxHashMap::default();
        for s in sublayers {
            let id = s.id().clone();
            if let Some(existing) = map.keys().find(|k| same_file_name(k, &id)) {
                return Err(ModelError::SublayerExists(existing.clone()));
            }
            map.insert(id, s);
        }
        let instance_id = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
        Ok(Stage {
            shared_reader: OnceLock::new(),
            changes: OnceLock::new(),
            instance_id,
            revision: instance_id,
            sublayers: map,
            mixed: FxHashSet::default(),
            shown: stack.clone(),
            hidden: FxHashSet::default(),
            stack,
            edit_target,
            undo: FxHashMap::default(),
            redo: FxHashMap::default(),
            clock: 0,
            wrote: Vec::new(),
            shared_stack: Default::default(),
            undo_limit: DEFAULT_UNDO_LIMIT,
            subscribers: Vec::new(),
            next_subscription: 0,
            previewing: false,
            names_apart: false,
            locks_lifted: false,
            in_step: false,
            externals: FxHashMap::default(),
            ref_index: None,
            settled: 0,
            step: Vec::new(),
            kept: Default::default(),
            stabilization: OnceLock::new(),
            crossed: Crossed::default(),
            whole_at: AtomicU64::new(0),
            #[cfg(test)]
            looks_anew: false,
        })
    }

    /// Whether others may be making prims in the same places at the same
    /// time: new prims then get names nobody else gives ([`Stage::name_tag`]).
    pub fn set_names_apart(&mut self, apart: bool) {
        self.names_apart = apart;
    }

    /// Whether others may be writing in this project now
    /// ([`Self::set_names_apart`]). What they are writing under a prim that is
    /// deleted at that moment is gone with it.
    pub fn others_may_write(&self) -> bool {
        self.names_apart
    }

    /// What the names of new prims end in while others edit the project too
    /// ([`Stage::set_names_apart`]): of two prims of one name one is moved to
    /// another path when they meet, away from what refers to it by its path.
    /// Not what people see, that is the `name` attribute.
    pub fn name_tag(&self) -> Option<String> {
        const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        if !self.names_apart {
            return None;
        }
        let mut peer = self.sublayers.get(&self.edit_target)?.doc().peer_id();
        let digit = |_| {
            let digit = DIGITS[(peer % 36) as usize];
            peer /= 36;
            char::from(digit)
        };
        Some((0..4).map(digit).collect())
    }

    /// Undo steps kept per author (at least 1); older steps are dropped now and
    /// from then on.
    pub fn set_undo_limit(&mut self, limit: usize) {
        self.undo_limit = limit.max(1);
        for stack in self.undo.values_mut().chain(self.redo.values_mut()) {
            let extra = stack.len().saturating_sub(self.undo_limit);
            stack.drain(..extra);
        }
    }

    /// Forgets every undo and redo step (AE Edit ▸ Purge ▸ Undo); the stage
    /// itself does not change.
    pub fn clear_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.mixed.clear();
        for layer in self.sublayers.values_mut() {
            layer.forget_steps();
        }
    }

    /// Undo steps kept per author.
    pub fn undo_limit(&self) -> usize {
        self.undo_limit
    }

    // ---- layer stack ----

    /// Sublayer IDs, strongest first.
    pub fn layer_stack(&self) -> &[SublayerId] {
        &self.stack
    }

    pub fn sublayer(&self, id: &SublayerId) -> Option<&Sublayer> {
        self.sublayers.get(id)
    }

    /// Sublayers, strongest first.
    pub fn sublayers(&self) -> impl Iterator<Item = &Sublayer> {
        self.stack.iter().map(|id| &self.sublayers[id])
    }

    /// [`Self::sublayers`] without those that are hidden: what the project is
    /// composed of.
    pub fn shown_sublayers(&self) -> impl Iterator<Item = &Sublayer> {
        self.shown.iter().map(|id| &self.sublayers[id])
    }

    /// Whether the user has turned the sublayer off ([`Self::hide_sublayer`]).
    pub fn is_hidden(&self, id: &SublayerId) -> bool {
        self.hidden.contains(id)
    }

    /// Composes the project without an agent's proposal, or with it again: what
    /// is seen, rendered and exported. Of this session on this computer; it is
    /// saved and sent as ever. `None`: it is so, or no proposal.
    pub fn hide_sublayer(&mut self, id: &SublayerId, hide: bool) -> Option<StageEvent> {
        if !id.is_agent_proposal() || !self.sublayers.contains_key(id) {
            return None;
        }
        let was = match hide {
            true => !self.hidden.insert(id.clone()),
            false => !self.hidden.remove(id),
        };
        if was {
            return None;
        }
        self.end_preview();
        self.restack();
        Some(self.stack_event(id.clone()))
    }

    /// The stack or what is hidden changed.
    fn restack(&mut self) {
        let (stack, hidden) = (&self.stack, &mut self.hidden);
        hidden.retain(|id| stack.contains(id));
        let shown = stack.iter().filter(|id| !hidden.contains(*id));
        self.shown = shown.cloned().collect();
    }

    pub fn edit_target(&self) -> &SublayerId {
        &self.edit_target
    }

    pub fn set_edit_target(&mut self, id: &SublayerId) -> Result<()> {
        self.check_in_stack(id)?;
        self.edit_target = id.clone();
        Ok(())
    }

    /// Add an empty sublayer at `index` in the stack (0 = strongest). Refused
    /// when it would share its files with one the stage has
    /// ([`ModelError::SublayerExists`], naming that one) or when part of its ID
    /// names a device on Windows ([`ModelError::DeviceName`]); sublayers made
    /// elsewhere ([`Stage::insert_sublayer`]) are only checked for the first.
    pub fn create_sublayer(&mut self, id: SublayerId, index: usize) -> Result<StageEvent> {
        if let Some(part) = id.device_name_part() {
            return Err(ModelError::DeviceName {
                part: part.to_owned(),
                id,
            });
        }
        self.insert_sublayer(Sublayer::new(id), index)
    }

    /// The sublayer of the stage whose files `id`'s would be: `id` itself, or
    /// one whose ID differs only in case or Unicode normalization form
    /// ([`SublayerId::file_key`]).
    pub fn sublayer_sharing_files(&self, id: &SublayerId) -> Option<&SublayerId> {
        if let Some((k, _)) = self.sublayers.get_key_value(id) {
            return Some(k);
        }
        let key = id.file_key();
        self.sublayers.keys().find(|k| k.file_key() == key)
    }

    /// Add a loaded sublayer at `index` in the stack (0 = strongest).
    pub fn insert_sublayer(&mut self, sublayer: Sublayer, index: usize) -> Result<StageEvent> {
        self.end_preview();
        let id = sublayer.id().clone();
        if let Some(existing) = self.sublayer_sharing_files(&id) {
            return Err(ModelError::SublayerExists(existing.clone()));
        }
        self.sublayers.insert(id.clone(), sublayer);
        self.stack.insert(index.min(self.stack.len()), id.clone());
        self.restack();
        Ok(self.stack_event(id))
    }

    /// Remove a sublayer from the stack. The last remaining sublayer cannot be removed.
    pub fn remove_sublayer(&mut self, id: &SublayerId) -> Result<(Sublayer, StageEvent)> {
        self.end_preview();
        self.check_in_stack(id)?;
        if self.stack.len() == 1 {
            return Err(ModelError::NotInStack(id.clone()));
        }
        self.stack.retain(|s| s != id);
        if &self.edit_target == id {
            self.edit_target = self.stack.last().expect("non-empty").clone();
        }
        self.restack();
        let layer = self.sublayers.remove(id).expect("in stack");
        Ok((layer, self.stack_event(id.clone())))
    }

    /// Move a sublayer to `index` in the stack (0 = strongest).
    pub fn move_sublayer(&mut self, id: &SublayerId, index: usize) -> Result<StageEvent> {
        self.end_preview();
        self.check_in_stack(id)?;
        self.stack.retain(|s| s != id);
        self.stack.insert(index.min(self.stack.len()), id.clone());
        self.restack();
        Ok(self.stack_event(id.clone()))
    }

    fn check_in_stack(&self, id: &SublayerId) -> Result<()> {
        if self.sublayers.contains_key(id) {
            Ok(())
        } else {
            Err(ModelError::UnknownSublayer(id.clone()))
        }
    }

    fn stack_event(&mut self, id: SublayerId) -> StageEvent {
        let event = StageEvent {
            origin: EventOrigin::Stack,
            author: None,
            sublayers: vec![id],
            changes: vec![Change::Resynced {
                path: PrimPath::root(),
            }],
            notes: Vec::new(),
            step: None,
        };
        self.publish(event)
    }

    // ---- events ----

    /// Call `f` after every committed change. Callbacks run synchronously on the
    /// thread that changed the stage; keep them cheap (queue work elsewhere).
    pub fn subscribe(
        &mut self,
        mut f: impl FnMut(&StageEvent) + Send + Sync + 'static,
    ) -> SubscriptionId {
        self.subscribe_with_stage(move |_, event| f(event))
    }

    /// Also expose the composed result, for registries derived from current
    /// project data. No snapshot or writable transaction escapes the callback.
    pub fn subscribe_with_stage(
        &mut self,
        f: impl FnMut(&Stage, &StageEvent) + Send + Sync + 'static,
    ) -> SubscriptionId {
        let id = SubscriptionId(self.next_subscription);
        self.next_subscription += 1;
        self.subscribers.push((id, Box::new(f)));
        id
    }

    pub fn unsubscribe(&mut self, id: SubscriptionId) -> bool {
        let before = self.subscribers.len();
        self.subscribers.retain(|(s, _)| *s != id);
        before != self.subscribers.len()
    }

    /// Add changes seen through references, notify subscribers, return the event.
    pub(crate) fn publish(&mut self, mut event: StageEvent) -> StageEvent {
        if event.is_empty() {
            return event;
        }
        if event
            .changes
            .iter()
            .any(|c| !matches!(c, Change::AttrChanged { .. }))
        {
            self.ref_index = None;
        }
        if event.changes.iter().any(changes_numbers) {
            self.keep_up(&event.changes);
        }
        self.expand_through_references(&mut event);
        if let Some(entries) = self.changes.get_mut() {
            // Bounded by events and by changes, so a bulk import or paste is not
            // kept twice; consumers older than the journal rebuild.
            if event.changes.len() > JOURNAL_CHANGES {
                entries.clear();
            } else {
                entries.push_back((self.revision, event.clone()));
                let mut total: usize = entries.iter().map(|(_, e)| e.changes.len()).sum();
                while entries.len() > JOURNAL_EVENTS || total > JOURNAL_CHANGES {
                    let (_, dropped) = entries.pop_front().expect("over the bound");
                    total -= dropped.changes.len();
                }
            }
        }
        self.shared_reader.take();
        self.revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
        let mut subscribers = std::mem::take(&mut self.subscribers);
        for (_, f) in &mut subscribers {
            f(self, &event);
        }
        self.subscribers = subscribers;
        event
    }

    // ---- layer lock ----

    /// The layer `path` belongs to (itself for a layer prim).
    pub fn layer_of(&self, path: &PrimPath) -> Option<PrimPath> {
        std::iter::once(path.clone())
            .chain(path.ancestors())
            .find(|p| !p.is_root() && self.prim(p).is_some_and(|v| v.is_a(&PrimType::LAYER)))
    }

    /// The layer's Lock switch is on.
    pub fn is_layer_locked(&self, layer: &PrimPath) -> bool {
        self.prim(layer)
            .and_then(|v| v.value("locked"))
            .and_then(|v| v.as_bool())
            == Some(true)
    }

    /// Inside [`Transaction::lift_locks`]: commands do not ask for locks.
    pub fn locks_lifted(&self) -> bool {
        self.locks_lifted
    }

    // ---- editing ----

    /// Run `f` as one undoable step by `author`. Edits go to the edit target unless
    /// the transaction targets another sublayer. If `f` fails, everything it applied
    /// is reverted and no event is emitted.
    pub fn transact<R, E>(
        &mut self,
        author: &AuthorId,
        label: &str,
        f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<R, E>,
    ) -> std::result::Result<(R, StageEvent), E>
    where
        E: From<ModelError>,
    {
        self.end_preview();
        self.transact_inner(author, label, None, f)
    }

    /// Shows what `f` would change without changing the project: a dialog's
    /// live preview. The documents stay as they are, so nothing of it is
    /// saved, synced to others or undone, until [`Stage::end_preview`] takes
    /// it back. Another call adds to the preview. A real step, undo, redo or
    /// import takes it back first; whoever previews shows it again.
    pub fn preview<R, E>(
        &mut self,
        author: &AuthorId,
        allow: &dyn Fn(&SublayerId) -> bool,
        f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<R, E>,
    ) -> std::result::Result<(R, StageEvent), E>
    where
        E: From<ModelError>,
    {
        if !self.previewing {
            self.previewing = true;
            for layer in self.sublayers.values_mut() {
                layer.begin_preview();
            }
        }
        self.transact_inner(author, "", Some(allow), f)
    }

    /// Whether a preview is shown.
    pub fn has_preview(&self) -> bool {
        self.previewing
    }

    /// Shows the project itself again; `None` without a preview.
    pub fn end_preview(&mut self) -> Option<StageEvent> {
        if !std::mem::take(&mut self.previewing) {
            return None;
        }
        let mut changes = Vec::new();
        let mut touched = Vec::new();
        for id in &self.stack {
            let layer = self.sublayers.get_mut(id).expect("in stack");
            let back = layer.end_preview();
            if !back.is_empty() {
                touched.push(id.clone());
                changes.extend(back);
            }
        }
        Some(self.publish(StageEvent {
            origin: EventOrigin::Preview,
            author: None,
            sublayers: touched,
            changes,
            notes: Vec::new(),
            step: None,
        }))
    }

    /// The project as it is now in new documents: nothing that was changed or
    /// deleted before, nor who did what when, is in them. `edit` may change
    /// each top-level prim (with everything in it) on its way. For a copy that
    /// goes to somebody else: it no longer syncs with this one.
    pub fn without_history(
        &self,
        author: &AuthorId,
        edit: &mut dyn FnMut(&mut crate::prim::PrimTree),
    ) -> Result<Self> {
        let layers = self.stack.iter().map(|id| Sublayer::new(id.clone()));
        let mut out = Stage::from_sublayers(layers.collect())?;
        for id in &self.stack {
            let layer = &self.sublayers[id];
            out.set_edit_target(id)?;
            out.transact(author, "copy", |tx| {
                for mut tree in layer.to_trees() {
                    edit(&mut tree);
                    let path = PrimPath::root().child(&tree.name)?;
                    tx.apply(Op::RestorePrim {
                        path,
                        tree,
                        index: None,
                    })?;
                }
                for (key, value) in layer.meta_with_prefix("") {
                    tx.apply(Op::SetMeta {
                        key: key.to_owned(),
                        value: Some(value.to_owned()),
                    })?;
                }
                Ok::<_, ModelError>(())
            })?;
        }
        out.set_edit_target(&self.edit_target)?;
        Ok(out)
    }

    /// [`Stage::transact`] with a write guard: every op on, new sublayer named, or
    /// edit-target switch to a sublayer for which `allow` returns false fails with
    /// [`ModelError::WriteDenied`] *before* anything is written, so a refused
    /// transaction leaves no trace in that sublayer's history. Used for agent
    /// permissions (`bae-agent`) and locked sublayers.
    pub fn transact_guarded<R, E>(
        &mut self,
        author: &AuthorId,
        label: &str,
        allow: &dyn Fn(&SublayerId) -> bool,
        f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<R, E>,
    ) -> std::result::Result<(R, StageEvent), E>
    where
        E: From<ModelError>,
    {
        self.end_preview();
        self.transact_inner(author, label, Some(allow), f)
    }

    /// Run a read-only command against the current view, including a live preview.
    /// No copies, commits, events or undo steps. Every write target is denied.
    pub fn query<R>(&mut self, f: impl FnOnce(&mut Transaction<'_>) -> R) -> R {
        f(&mut self.transaction(&AuthorId::system(), Some(&|_| false)))
    }

    fn transaction<'s>(
        &'s mut self,
        author: &'s AuthorId,
        guard: Option<&'s dyn Fn(&SublayerId) -> bool>,
    ) -> Transaction<'s> {
        let target = self.edit_target.clone();
        Transaction {
            stage: self,
            author,
            target,
            takes_over: author.is_user(),
            claimed: FxHashSet::default(),
            notes: Vec::new(),
            inverse: Vec::new(),
            restored_whole: FxHashMap::default(),
            changes: Vec::new(),
            touched: Vec::new(),
            guard,
            locked_at_start: FxHashMap::default(),
            allow_locked: false,
            undo_group: None,
            undo_label: None,
            names_alone: false,
            memo: FxHashMap::default(),
            restored: Vec::new(),
            restoring: false,
            existed: Vec::new(),
            next_ae_id: None,
            transfers: Default::default(),
        }
    }

    fn transact_inner<R, E>(
        &mut self,
        author: &AuthorId,
        label: &str,
        guard: Option<&dyn Fn(&SublayerId) -> bool>,
        f: impl FnOnce(&mut Transaction<'_>) -> std::result::Result<R, E>,
    ) -> std::result::Result<(R, StageEvent), E>
    where
        E: From<ModelError>,
    {
        self.in_step = true;
        let mut tx = self.transaction(author, guard);
        let done = f(&mut tx).and_then(|r| {
            // The step's own work, also on a locked layer it made.
            tx.allow_locked(|tx| {
                std::mem::take(&mut tx.transfers).finish(tx)?;
                tx.number_new()
            })?;
            Ok(r)
        });
        match done {
            Ok(r) => {
                let Transaction {
                    mut inverse,
                    changes,
                    touched,
                    undo_group,
                    undo_label,
                    notes,
                    names_alone,
                    ..
                } = tx;
                // (What it only copied goes and comes with the rest: [`Stage::refit`].)
                inverse.retain(|(_, edit)| !edit.copied);
                self.in_step = false;
                if self.previewing {
                    let event = self.publish(StageEvent {
                        origin: EventOrigin::Preview,
                        author: Some(author.clone()),
                        sublayers: touched,
                        changes,
                        notes: Vec::new(),
                        step: None,
                    });
                    return Ok((r, event));
                }
                let label = undo_label.as_deref().unwrap_or(label);
                let event = self.finish(Ending {
                    author,
                    label,
                    origin: EventOrigin::Local,
                    group: undo_group.map(|g| (g, undo_label.is_some())),
                    rest: Vec::new(),
                    at: 0,
                    seen: None,
                    of: None,
                    names_alone,
                    done: Reverted {
                        back: inverse,
                        changes,
                        touched,
                        notes,
                        ..Reverted::default()
                    },
                });
                Ok((r, event))
            }
            Err(e) => {
                let Transaction {
                    inverse, touched, ..
                } = tx;
                let mut back = std::mem::take(&mut self.step);
                for (sublayer, edit) in inverse.into_iter().rev() {
                    if let Some(layer) = self.sublayers.get_mut(&sublayer)
                        && let Ok(reverted) = layer.revert(&edit, None, None, None)
                    {
                        back.extend(reverted.changes);
                    }
                }
                if !back.is_empty() {
                    self.keep_up(&back);
                }
                self.ref_index = None;
                if !self.previewing {
                    let label = format!("rollback: {label}");
                    self.commit_layers(&touched, author, &label, (None, false), &[]);
                }
                self.in_step = false;
                Err(e)
            }
        }
    }

    /// Apply raw edits as one undoable step (agents, scripts, importers).
    pub fn apply_edits(
        &mut self,
        author: &AuthorId,
        label: &str,
        edits: Vec<Edit>,
    ) -> Result<StageEvent> {
        self.transact(author, label, |tx| {
            for e in edits {
                tx.apply_to(&e.sublayer, e.op)?;
            }
            Ok::<_, ModelError>(())
        })
        .map(|(_, ev)| ev)
    }

    /// `edits`, which take back a merge that is about to be imported, with
    /// whose what they put back is now. For [`Stage::push_undo`] after it.
    pub fn undo_of_merge(&self, edits: Vec<Edit>) -> MergeUndo {
        let writes = |e: &Edit| {
            let layer = self.sublayers.get(&e.sublayer);
            layer.map(|l| l.writes_of(&e.op)).unwrap_or_default()
        };
        let edits = edits.into_iter().map(|e| {
            let writes = writes(&e);
            (e, writes)
        });
        MergeUndo {
            edits: edits.collect(),
        }
    }

    /// An undo step for `author` that this stage did not make as a transaction:
    /// `edits` revert it (in order), e.g. what puts the project back from a
    /// merge imported from another line (`bae-sync`). Undo and redo treat it
    /// like any other step; the redo stack is cleared as by a new step. Without
    /// `edits` (a merge that brought nothing) there is nothing to undo.
    pub fn push_undo(&mut self, author: &AuthorId, label: &str, edits: impl Into<MergeUndo>) {
        self.redo.remove(author);
        let edits = edits.into().edits.into_iter().map(|(e, before)| {
            let revert = match self.sublayers.get(&e.sublayer) {
                Some(layer) => layer.revert_of(e.op, &before),
                None => e.op.into(),
            };
            (e.sublayer, revert)
        });
        let edits: Vec<_> = edits.collect();
        if edits.is_empty() {
            return;
        }
        self.clock += 1;
        let entry = UndoEntry {
            stroke: None,
            label: label.to_owned(),
            edits,
            left: Vec::new(),
            group: None,
            at: self.clock,
            since: self.clock,
            seen: self.seen(),
            of: None,
        };
        self.push_step(author, entry, true);
    }

    fn push_step(&mut self, author: &AuthorId, entry: UndoEntry, undo: bool) {
        let to = if undo { &mut self.undo } else { &mut self.redo };
        let stack = to.entry(author.clone()).or_default();
        stack.push_back(entry);
        if stack.len() > self.undo_limit {
            stack.pop_front();
        }
    }

    fn finish(&mut self, step: Ending<'_>) -> StageEvent {
        let Ending {
            author,
            label,
            origin,
            group,
            rest,
            at,
            of,
            done,
            seen,
            names_alone,
        } = step;
        let (mut changes, touched) = (done.changes, done.touched);
        let again = match origin {
            EventOrigin::Undo => Some("undo"),
            EventOrigin::Redo => Some("redo"),
            _ => None,
        };
        self.commit_layers(&touched, author, label, (again, names_alone), &changes);
        for id in &touched {
            if let Some(layer) = self.sublayers.get_mut(id) {
                changes.extend(layer.settle_names());
            }
        }
        self.note_step(&done.back, names_alone);
        self.note_write(Some(author));
        if !(done.back.is_empty() && done.left.is_empty() && rest.is_empty()) {
            let entry = UndoEntry {
                stroke: paint::remember(self, label, &done.back),
                label: label.to_owned(),
                since: if rest.is_empty() { self.clock } else { 0 },
                seen: seen.unwrap_or_else(|| self.seen()),
                edits: done.back.into_iter().rev().chain(rest).collect(),
                left: done.left,
                group: group.map(|(g, _)| g),
                at: if at == 0 { self.clock } else { at },
                of,
            };
            let undo = origin != EventOrigin::Undo || entry.of.is_some();
            let stack = if undo { &mut self.undo } else { &mut self.redo };
            let last = stack.get_mut(author).and_then(|s| s.back_mut());
            match last {
                // The group's earlier step: revert this transaction's edits
                // first, then the earlier ones. The step keeps its name unless
                // this transaction named it.
                Some(last) if entry.group.is_some() && last.group == entry.group => {
                    // (Since its first part; another may have come between. In place: one
                    // click can be a command for each of hundreds of layers.)
                    last.edits.splice(0..0, entry.edits);
                    last.stroke = None;
                    if group.is_some_and(|(_, named)| named) {
                        last.label = entry.label;
                    }
                }
                _ => self.push_step(author, entry, undo),
            }
            if !matches!(origin, EventOrigin::Undo | EventOrigin::Redo) {
                self.drop_redo(author);
            }
        }
        let step = self.undo.get(author).and_then(|steps| steps.back());
        let step = step.filter(|_| origin != EventOrigin::Undo).map(|s| s.at);
        self.publish(StageEvent {
            origin,
            author: Some(author.clone()),
            sublayers: touched,
            changes,
            notes: done.notes,
            step,
        })
    }

    /// Commit the step's edits in each sublayer it touched. Loro merges a
    /// person's consecutive commits with the same message into one change;
    /// `at` (a hash of what `changes` touched) keeps that to steps on the
    /// same properties (the steps of a drag), so other steps stay commits of
    /// their own in the history (Window ▸ Activity Log lists each).
    fn commit_layers(
        &mut self,
        touched: &[SublayerId],
        author: &AuthorId,
        label: &str,
        (again, names_alone): (Option<&str>, bool),
        changes: &[Change],
    ) {
        if touched.is_empty() {
            return;
        }
        let at = {
            use std::hash::{Hash, Hasher};
            let mut h = rustc_hash::FxHasher::default();
            for c in changes {
                match c {
                    Change::AttrChanged { path, attr, .. } => {
                        (0u8, path, attr.as_str()).hash(&mut h)
                    }
                    Change::PrimMoved { from, to } => (1u8, from, to.as_str()).hash(&mut h),
                    other => (2u8, other.path(), "").hash(&mut h),
                }
            }
            format!("{:x}", h.finish())
        };
        let mut message = serde_json::json!({ "author": author, "label": label, "at": at });
        if paint::brush(label) {
            message["paint"] = true.into();
        }
        // (Undo and Redo have the label of the step, which can be an agent's: this one is the
        // user's own.)
        if let Some(again) = again {
            message["again"] = again.into();
        }
        if names_alone {
            message[Sublayer::NAME_ALONE] = true.into();
        }
        let message = message.to_string();
        let alone = !self.names_apart && self.wrote.iter().all(|(who, _)| who.is_some());
        for id in touched {
            if let Some(layer) = self.sublayers.get_mut(id) {
                layer.commit(&message, alone);
            }
        }
    }

    /// Undo `author`'s most recent step: what of it is still theirs. What
    /// somebody else changed since stays as it is ([`EditNote::Left`]), and so
    /// does what they made of a prim the step made (`docs/spec/data-model.md`,
    /// section 5).
    pub fn undo(&mut self, author: &AuthorId) -> Option<StageEvent> {
        self.replay(author, true)
    }

    pub fn redo(&mut self, author: &AuthorId) -> Option<StageEvent> {
        self.replay(author, false)
    }

    /// The group of the step [`Stage::undo`] would revert.
    pub fn undo_group(&self, author: &AuthorId) -> Option<UndoGroup> {
        self.undo.get(author)?.back()?.group
    }

    /// The step `author` just undid cannot be redone: it was one that was cancelled while it
    /// was still going on (a dialog).
    pub fn forget_undone(&mut self, author: &AuthorId) {
        if let Some(redo) = self.redo.get_mut(author) {
            redo.pop_back();
        }
    }

    /// Whether more than one has made steps here: a person and an agent.
    pub(crate) fn has_several_authors(&self) -> bool {
        self.undo.len() > 1
    }

    pub fn can_undo(&self, author: &AuthorId) -> bool {
        self.undo.get(author).is_some_and(|s| !s.is_empty())
    }

    pub fn can_redo(&self, author: &AuthorId) -> bool {
        self.redo.get(author).is_some_and(|s| !s.is_empty())
    }

    /// Label of the step [`Stage::undo`] would revert.
    pub fn undo_label(&self, author: &AuthorId) -> Option<&str> {
        self.undo.get(author)?.back().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self, author: &AuthorId) -> Option<&str> {
        self.redo.get(author)?.back().map(|e| e.label.as_str())
    }

    fn replay(&mut self, author: &AuthorId, undo: bool) -> Option<StageEvent> {
        self.end_preview();
        let source = if undo { &mut self.undo } else { &mut self.redo };
        let mut entry = source.get_mut(author)?.pop_back()?;
        if undo && let Some(edits) = entry.spare(self) {
            entry.edits = edits;
        }
        match entry.of.clone() {
            // They took back a step of somebody else.
            Some(of) if undo => Some(self.give_back_step(author, entry, of)),
            Some(of) => {
                let by = (author, &*entry.label);
                self.take_step(by, &of.author, of.at, EventOrigin::Redo)
            }
            None => {
                let origin = match undo {
                    true => EventOrigin::Undo,
                    false => EventOrigin::Redo,
                };
                let plain = entry.left.is_empty() && self.nobody_since(author, entry.since);
                let seen = (!plain).then_some(&entry.seen);
                let edits = (entry.edits, entry.left);
                let (done, rest) = self.revert(author, edits, seen, (!undo, true));
                Some(self.finish(Ending {
                    author,
                    label: &entry.label,
                    origin,
                    group: None,
                    rest,
                    at: entry.at,
                    seen: Some(entry.seen),
                    of: None,
                    names_alone: false,
                    done,
                }))
            }
        }
    }

    /// The steps of `author` that can be undone, the oldest first, by the number
    /// [`Stage::undo_step`] takes.
    pub fn undo_steps(&self, author: &AuthorId) -> impl Iterator<Item = u64> {
        self.steps_by(author).map(|(step, _)| step)
    }

    /// [`Self::undo_steps`] with their labels.
    pub fn steps_by(&self, author: &AuthorId) -> impl Iterator<Item = (u64, &str)> {
        let steps = self.undo.get(author).into_iter().flatten();
        steps.map(|step| (step.at, step.label.as_str()))
    }

    /// Who has steps to undo here.
    pub fn with_steps(&self) -> impl Iterator<Item = &AuthorId> {
        let steps = self.undo.iter().filter(|(_, steps)| !steps.is_empty());
        steps.map(|(author, _)| author)
    }

    /// Takes back one step of `author`, not necessarily the last: what of it
    /// nobody, `author` neither, has changed since ([`Stage::undo`]). It is a step
    /// of `by`, who clicked, called `label`: their undo gives it back; `author`
    /// cannot redo it.
    pub fn undo_step(
        &mut self,
        by: &AuthorId,
        label: &str,
        author: &AuthorId,
        step: u64,
    ) -> Option<StageEvent> {
        self.end_preview();
        let event = self.take_step((by, label), author, step, EventOrigin::Undo)?;
        self.drop_redo(by);
        Some(event)
    }

    fn take_step(
        &mut self,
        (by, label): (&AuthorId, &str),
        author: &AuthorId,
        step: u64,
        origin: EventOrigin,
    ) -> Option<StageEvent> {
        let steps = self.undo.get_mut(author)?;
        let at = steps.iter().position(|s| s.at == step)?;
        let entry = steps.remove(at)?;
        self.mixed.insert(author.clone());
        let edits = (entry.edits, entry.left);
        let (done, rest) = self.revert(author, edits, Some(&entry.seen), (false, false));
        let of = StepOf {
            author: author.clone(),
            label: entry.label,
            at: step,
            group: entry.group,
        };
        Some(self.finish(Ending {
            author: by,
            label,
            origin,
            group: None,
            rest,
            at: 0,
            seen: Some(entry.seen),
            of: Some(of),
            names_alone: false,
            done,
        }))
    }

    /// The step `of` that `entry`, a step of `author`, took back is there again.
    fn give_back_step(&mut self, author: &AuthorId, entry: UndoEntry, of: StepOf) -> StageEvent {
        let edits = (entry.edits, entry.left);
        let (mut done, rest) = self.revert(&of.author, edits, Some(&entry.seen), (true, false));
        let back = std::mem::take(&mut done.back).into_iter().rev();
        let step = UndoEntry {
            stroke: None,
            label: of.label.clone(),
            edits: back.chain(rest).collect(),
            left: std::mem::take(&mut done.left),
            group: of.group,
            at: of.at,
            since: 0,
            seen: entry.seen.clone(),
            of: None,
        };
        let steps = self.undo.entry(of.author.clone()).or_default();
        let at = steps.iter().position(|s| s.at > of.at);
        steps.insert(at.unwrap_or(steps.len()), step);
        let event = self.finish(Ending {
            author,
            label: &entry.label,
            origin: EventOrigin::Undo,
            group: None,
            rest: Vec::new(),
            at: 0,
            seen: None,
            of: None,
            names_alone: false,
            done,
        });
        // To be taken back once more.
        let again = UndoEntry {
            edits: Vec::new(),
            left: Vec::new(),
            at: self.clock,
            of: Some(of),
            ..entry
        };
        self.push_step(author, again, false);
        event
    }

    /// Whether undo needs no look at whose what is: nobody but `author` has
    /// written since `at`, or has steps to undo or to do again here.
    fn nobody_since(&self, author: &AuthorId, at: u64) -> bool {
        let others = self
            .wrote
            .iter()
            .filter(|(w, _)| w.as_ref() != Some(author));
        let quiet = others.map(|(_, when)| *when).all(|when| when < at);
        let mut steps = self.undo.iter().chain(&self.redo);
        quiet && steps.all(|(who, steps)| who == author || is_books(who) || steps.is_empty())
    }

    /// `who` wrote (`None`: somebody elsewhere). What BAE notes by itself is
    /// nobody's.
    fn note_write(&mut self, who: Option<&AuthorId>) {
        self.clock += 1;
        match self.wrote.iter_mut().find(|(w, _)| w.as_ref() == who) {
            Some((_, when)) => *when = self.clock,
            None if who.is_some_and(is_books) => {}
            None => self.wrote.push((who.cloned(), self.clock)),
        }
    }

    fn seen(&mut self) -> Seen {
        if self.stack.len() < 2 {
            return Seen::default();
        }
        if *self.shared_stack != self.stack[..] {
            self.shared_stack = self.stack[..].into();
        }
        let until = |id| self.sublayers.get_mut(id).map_or(0, Sublayer::until);
        Seen {
            stack: self.shared_stack.clone(),
            until: self.stack.iter().map(until).collect(),
        }
    }

    /// Whose work, written after `seen`, `edit` of `author` would hide: it puts
    /// an opinion back into `sublayer`, over that of a weaker one. In an agent's
    /// sublayer only parts of the opinion may, these; what else is said below is
    /// copied anew ([`Self::refit`]).
    fn hides(
        &self,
        author: &AuthorId,
        (sublayer, edit): (&SublayerId, &Revert),
        seen: &Seen,
    ) -> Option<(Option<Vec<Part>>, EditNote)> {
        let layer = self.sublayers.get(sublayer)?;
        let agents = sublayer.is_agent_proposal();
        let (path, attr) = match agents {
            true => layer.attr_now(edit)?,
            false => layer.says_again(edit)?,
        };
        let at = self.stack.iter().position(|id| id == sublayer)?;
        let says = |id: &SublayerId| self.sublayers[id].attr(&path, attr).is_some();
        let shown = |id: &&SublayerId| !self.hidden.contains(*id) && says(id);
        let shown = self.stack[at + 1..].iter().find(shown)?;
        let since = seen.until(shown);
        let shown = &self.sublayers[shown];
        let (parts, by) = if agents {
            let mut parts = layer.parts(edit);
            layer.unsaid(&path, attr, &mut parts);
            let mut by = None;
            parts.retain(|part| {
                let theirs = shown.others_opinion(&path, (attr, Some(*part)), author, since);
                by = by.take().or(theirs.clone());
                theirs.is_some()
            });
            (Some(parts), by?)
        } else {
            (
                None,
                shown.others_opinion(&path, (attr, None), author, since)?,
            )
        };
        let attr = Some(attr.to_owned());
        Some((parts, EditNote::Left { path, attr, by }))
    }

    /// Whether the prim `edit` is of is made in `sublayer`.
    fn is_made(&self, sublayer: &SublayerId, edit: &Revert) -> bool {
        let layer = &self.sublayers[sublayer];
        let path = edit.node().and_then(|node| layer.node_path(node));
        let spec = path.and_then(|path| layer.spec(path));
        spec.is_some_and(|spec| spec.specifier == Specifier::Def)
    }

    /// The prim, in another sublayer, that what `edit` takes away of `sublayer`
    /// is about: a prim may move while there is nothing about it here.
    fn about(&self, sublayer: &SublayerId, edit: &Revert) -> Option<(SublayerId, loro::TreeID)> {
        let path = self.sublayers.get(sublayer)?.node_path(edit.unmakes()?)?;
        self.made_elsewhere(sublayer, path)
    }

    fn made_elsewhere(
        &self,
        sublayer: &SublayerId,
        path: &PrimPath,
    ) -> Option<(SublayerId, loro::TreeID)> {
        let made = |l: &Sublayer| l.spec(path).is_some_and(|s| s.specifier == Specifier::Def);
        if made(self.sublayers.get(sublayer)?) {
            return None;
        }
        let other = self.sublayers.iter().find(|(_, l)| made(l))?;
        Some((other.0.clone(), other.1.node_id(path)?))
    }

    /// Makes the `over`s in `sublayer` that lead to `path`.
    fn make_way(&mut self, sublayer: &SublayerId, path: &PrimPath, done: &mut Reverted) {
        let mut way: Vec<PrimPath> = path.ancestors().filter(|p| !p.is_root()).collect();
        way.reverse();
        way.push(path.clone());
        for path in way.into_iter().filter(|p| !p.is_root()) {
            let layer = self.sublayers.get_mut(sublayer).expect("in the stack");
            if layer.has_spec(&path) {
                continue;
            }
            let over = Op::CreatePrim {
                path,
                specifier: Specifier::Over,
                prim_type: None,
                index: None,
            };
            if let Ok((back, changes)) = layer.apply_quietly(&over) {
                done.changes.extend(changes);
                done.back.push((sublayer.clone(), back));
                if !done.touched.contains(sublayer) {
                    done.touched.push(sublayer.clone());
                }
            }
        }
    }

    /// The prim at `from` went to `to` in the sublayer it is made in: what the
    /// others say about it goes along, as in the step that moved it.
    fn go_along(&mut self, from: &PrimPath, to: &PrimPath, done: &mut Reverted) {
        for id in self.stack.clone() {
            let layer = self.sublayers.get_mut(&id).expect("in the stack");
            let made = |s: &PrimSpec| s.specifier == Specifier::Def;
            if layer.spec(from).is_none_or(made) || layer.has_spec(to) {
                continue;
            }
            if let Some(parent) = to.parent() {
                self.make_way(&id, &parent, done);
            }
            let layer = self.sublayers.get_mut(&id).expect("in the stack");
            let mut ops = Vec::new();
            ops.push(Op::MovePrim {
                from: from.clone(),
                to: to.clone(),
                index: None,
            });
            if id.is_agent_proposal() {
                ops.extend(proposal_meta::moved(layer, from, to));
            }
            for op in ops {
                if let Ok((back, changes)) = layer.apply_quietly(&op) {
                    done.changes.extend(changes);
                    done.back.push((id.clone(), back));
                    if !done.touched.contains(&id) {
                        done.touched.push(id.clone());
                    }
                }
            }
        }
    }

    /// What is said below the sublayer at `at` about the attribute.
    fn said_below(&self, at: usize, path: &PrimPath, attr: &str) -> Option<&AttrSpec> {
        let below = self.stack[at + 1..].iter();
        let mut shown = below.filter(|id| !self.hidden.contains(*id));
        shown.find_map(|id| self.sublayers[id].attr(path, attr))
    }

    /// `edit`s of an agent write a part of the attribute again, of which nothing
    /// is said in `proposal` now: it begins with what is shown by now
    /// ([`Transaction::begin_as_shown`]).
    fn begin_again(
        &mut self,
        proposal: &SublayerId,
        path: &PrimPath,
        attr: &str,
        done: &mut Reverted,
    ) {
        let layer = &self.sublayers[proposal];
        if layer.attr(path, attr).is_some() || !layer.has_spec(path) {
            return;
        }
        let at = self.stack.iter().position(|id| id == proposal);
        let Some(spec) = at.and_then(|at| self.said_below(at, path, attr)).cloned() else {
            return;
        };
        self.copy_in(proposal, path, attr, Some(spec), done);
    }

    /// What agents' sublayers say about the attribute follows, as far as it is
    /// only copied, what is said below them now, and goes where nothing else is
    /// said ([`Sublayer::refitted`]): a person who takes back a keyframe sees it
    /// go, whatever else an agent did to the property.
    fn refit(&mut self, path: &PrimPath, attr: &str, done: &mut Reverted) {
        let before = done.changes.len();
        for at in (0..self.stack.len()).rev() {
            let id = &self.stack[at];
            if !id.is_agent_proposal() {
                continue;
            }
            let below = self.said_below(at, path, attr);
            if let Some(fit) = self.sublayers[id].refitted(path, attr, below) {
                let id = id.clone();
                self.copy_in(&id, path, attr, fit, done);
            }
        }
        if done.changes.len() == before || self.crossed.renames() == 0 {
            return;
        }
        // (What is said below may have a name an agent has given another.)
        let says = |id: &&SublayerId| self.sublayers[*id].attr(path, attr).is_some();
        if let Some(id) = self.shown.iter().find(says)
            && let layer = &self.sublayers[id]
            && let (Some(_), Some(node)) = (layer.expression(path, attr), layer.node_id(path))
        {
            let names = self.crossed.renames();
            done.said.push((id.clone(), node, attr.to_owned(), names));
        }
    }

    fn copy_in(
        &mut self,
        proposal: &SublayerId,
        path: &PrimPath,
        attr: &str,
        spec: Option<AttrSpec>,
        done: &mut Reverted,
    ) {
        let layer = self.sublayers.get_mut(proposal).expect("in the stack");
        if let Ok((_, changes)) = layer.copy_in(path, attr, spec) {
            done.changes.extend(changes);
            if !done.touched.contains(proposal) {
                done.touched.push(proposal.clone());
            }
        }
    }

    /// The names a step gave back (`called`: what the things were called before) are
    /// in what goes by them, whoever wrote it: in what the step itself had given the
    /// new ones (`follows`), in what others wrote since, and in the expressions that
    /// are there again ([`crate::crossed`]).
    fn go_by_names(&mut self, follows: Edits, called: &[Called], done: &mut Reverted) {
        let said = std::mem::take(&mut done.said);
        // (Of one thing that went along several times: from what it is to what it was at
        // first. What the step wrote itself is as it was already.)
        let mut firsts: Edits = Vec::new();
        for (sublayer, edit) in follows {
            let Some(layer) = self.sublayers.get(&sublayer) else {
                continue;
            };
            if (said.iter())
                .any(|(s, node, attr, _)| *s == sublayer && layer.is_on(&edit, *node, attr))
            {
                continue;
            }
            let same = |(s, e): &&mut (SublayerId, Revert)| *s == sublayer && e.goes_with(&edit);
            match firsts.iter_mut().find(same) {
                Some((_, first)) => first.goes_on(edit),
                None => firsts.push((sublayer, edit)),
            }
        }
        // (Those of layers first: expressions name them.)
        let is_name =
            |(_, edit): &(SublayerId, Revert)| matches!(edit.op(), Some(Op::SetValue { .. }));
        let (named, follows): (Edits, Edits) = firsts.into_iter().partition(is_name);
        for edits in [named, follows] {
            let names = self.called_otherwise(called);
            for (sublayer, edit) in edits {
                if let Some(op) = self.follows_back(&sublayer, &edit, &names) {
                    self.follow(&sublayer, &op, done);
                    self.refit_for(&sublayer, &op, done);
                }
            }
        }
        let names = self.called_otherwise(called);
        let mut all: Said = Vec::new();
        for one in said.into_iter().chain(std::mem::take(&mut done.said)) {
            let same = |s: &&mut (SublayerId, loro::TreeID, String, usize)| {
                (&s.0, s.1, &s.2) == (&one.0, one.1, &one.2)
            };
            match all.iter_mut().find(same) {
                Some(had) => had.3 = had.3.min(one.3),
                None => all.push(one),
            }
        }
        let said = all;
        if names.is_empty() && said.is_empty() {
            return;
        }
        // (Whether an expression works is asked of the project as it is by now.)
        self.note_change(&done.changes);
        let within = |c: &Change| matches!(c, Change::AttrChanged { .. });
        if !done.changes.iter().all(within) {
            self.ref_index = None;
        }
        for (sublayer, op) in self.after_taking_back(&said, &names) {
            self.follow(&sublayer, &op, done);
            self.refit_for(&sublayer, &op, done);
        }
    }

    /// [`Self::refit`] after `op`, which only follows a name, in an agent's sublayer.
    fn refit_for(&mut self, sublayer: &SublayerId, op: &Op, done: &mut Reverted) {
        if let Some((path, attr)) = edited_attr(op).filter(|_| sublayer.is_agent_proposal()) {
            self.refit(path, attr, done);
        }
    }

    /// `op` gives what `sublayer` says the name something has by now
    /// ([`Transaction::follow_name`]).
    fn follow(&mut self, sublayer: &SublayerId, op: &Op, done: &mut Reverted) {
        let Some(layer) = self.sublayers.get_mut(sublayer) else {
            return;
        };
        if let Ok((back, changes)) = layer.apply_following(op) {
            done.changes.extend(changes);
            done.back.push((sublayer.clone(), back));
            if !done.touched.contains(sublayer) {
                done.touched.push(sublayer.clone());
            }
        }
    }

    /// `author` cannot do again what they undid.
    fn drop_redo(&mut self, author: &AuthorId) {
        let Some(steps) = self.redo.remove(author) else {
            return;
        };
        let mut others = self.undo.iter().chain(&self.redo);
        if !others.any(|(who, steps)| who != author && !steps.is_empty()) {
            return;
        }
        for (id, edit) in steps.iter().flat_map(|s| s.edits.iter().chain(&s.left)) {
            if let Some(layer) = self.sublayers.get_mut(id) {
                layer.bury(edit);
            }
        }
    }

    /// Whether there may be more to an attribute that `edits`, of the last step of
    /// `author`, are of than their steps one after another: somebody else has one
    /// on it, or has had one.
    fn others_on(&self, author: &AuthorId, edits: &[(SublayerId, Revert)]) -> bool {
        if self.mixed.contains(author) {
            return true;
        }
        let mut on: Vec<(&SublayerId, loro::TreeID, &str)> = Vec::new();
        for (id, edit) in edits {
            let Some(layer) = self.sublayers.get(id) else {
                continue;
            };
            match layer.spot(edit) {
                Some((_, _, false)) => return true,
                Some(_) if layer.has_dead() => return true,
                Some((node, attr, true)) => on.push((id, node, attr)),
                None => {}
            }
        }
        let nodes: FxHashSet<loro::TreeID> = on.iter().map(|(_, node, _)| *node).collect();
        let touches = |(id, edit): &(SublayerId, Revert)| {
            let spot = self.sublayers.get(id).and_then(|layer| layer.spot(edit));
            let spot = spot.filter(|(node, ..)| nodes.contains(node));
            spot.is_some_and(|(node, attr, _)| on.contains(&(id, node, attr)))
        };
        let mut steps = self.undo.iter().chain(&self.redo);
        steps.any(|(who, steps)| {
            // (What they took back of somebody's is not theirs.)
            let theirs = |s: &&UndoEntry| who != author || s.of.is_some() || !s.left.is_empty();
            let mut edits = steps.iter().filter(theirs);
            edits.any(|step| step.edits.iter().chain(&step.left).any(touches))
        })
    }

    /// What everybody's steps wrote where `own`, the edits of one that is undone
    /// (or done again: `live`), did.
    fn strands<'e>(
        &self,
        own: impl Iterator<Item = &'e (SublayerId, Revert)> + Clone,
        live: bool,
    ) -> FxHashMap<SublayerId, Strands> {
        let mut all = FxHashMap::<SublayerId, Strands>::default();
        for (id, layer) in &self.sublayers {
            let own = own.clone().filter(|(of, _)| of == id);
            let strands = layer.strands(own.map(|(_, edit)| edit));
            if !strands.is_empty() {
                all.insert(id.clone(), strands);
            }
        }
        let mut onto = |edits: &mut dyn Iterator<Item = &(SublayerId, Revert)>, live, own| {
            for (id, edit) in edits {
                if let (Some(strands), Some(layer)) = (all.get_mut(id), self.sublayers.get(id)) {
                    layer.onto(strands, edit, live, own);
                }
            }
        };
        onto(&mut own.clone(), live, true);
        for (steps, there) in [(&self.undo, true), (&self.redo, false)] {
            for step in steps.values().flatten() {
                // (What took back a step of somebody else has the edits of that.)
                let live = there && step.of.is_none();
                onto(&mut step.edits.iter().chain(&step.left), live, false);
            }
        }
        for (id, strands) in &mut all {
            self.sublayers[id].tie(strands);
        }
        all
    }

    /// Applies `edits` of a step of `author`, which is undone or (`live`) done
    /// again: all of them, or (`seen`: how far all was when it was made) those of
    /// what is still from it. `rest`: what was left the last time; what still is
    /// comes back. `last`: it is the one `author` would undo, or do again, next.
    fn revert(
        &mut self,
        author: &AuthorId,
        (edits, rest): (Edits, Edits),
        seen: Option<&Seen>,
        (live, last): (bool, bool),
    ) -> (Reverted, Edits) {
        let mut done = Reverted::default();
        let called = self.called(edits.iter().chain(&rest));
        // (What only followed a name comes after the names, where others may have
        // written since; else each is as it was at its turn.)
        let after = |(_, edit): &(SublayerId, Revert)| seen.is_some() && edit.follows;
        let (follows, edits): (Edits, Edits) = edits.into_iter().partition(after);
        let own: Vec<(SublayerId, Revert)> = match seen {
            Some(_) => edits.iter().chain(&rest).cloned().collect(),
            None => Vec::new(),
        };
        let alone = last && rest.is_empty() && !self.others_on(author, &own);
        let strands = seen.filter(|_| !alone);
        let mut strands = strands.map(|_| self.strands(own.iter(), live));
        let (no_strands, mut still) = (Strands::default(), Vec::new());
        let stays = seen.map(|_| self.stays(&edits, author));
        // The prims the step moved or renamed, where they are made: what is said
        // about them elsewhere follows them ([`Self::go_along`]).
        let moves = |(id, edit): &(SublayerId, Revert)| {
            let node = self.sublayers.get(id)?.node_path(edit.node()?)?;
            let made = self.sublayers[id].spec(node)?.specifier == Specifier::Def;
            edit.moves().filter(|_| made)
        };
        let moves: FxHashSet<PrimPath> = match seen {
            Some(_) => edits.iter().filter_map(moves).collect(),
            None => FxHashSet::default(),
        };
        let none = Stays::default();
        let mut emptied = FxHashMap::<SublayerId, FxHashSet<PrimPath>>::default();
        // The attribute the last edits were of, whose copies are to follow
        // ([`Self::refit`]).
        let mut of: Option<(PrimPath, String)> = None;
        // What of it did not go back to an agent's sublayer.
        let mut stay: Vec<Part> = Vec::new();
        let agents = self.stack.iter().any(SublayerId::is_agent_proposal);
        let edits = edits.into_iter().map(|edit| (edit, false));
        for ((sublayer, edit), again) in edits.chain(rest.into_iter().map(|edit| (edit, true))) {
            if edit.follows {
                let layer = self.sublayers.get(&sublayer);
                if let Some(op) = layer.and_then(|l| l.goes_back(&edit)) {
                    self.follow(&sublayer, &op, &mut done);
                    self.refit_for(&sublayer, &op, &mut done);
                }
                continue;
            }
            let Some(layer) = self.sublayers.get(&sublayer) else {
                continue;
            };
            // (The way to the prim went with another step of the agent.)
            if let Some((gone, (of, node))) = layer.lost_way(&edit, live)
                && let Some(path) = self.sublayers.get(&of).and_then(|l| l.node_path(node))
            {
                let path = path.clone();
                self.make_way(&sublayer, &path, &mut done);
                let layer = self.sublayers.get_mut(&sublayer).expect("it is there");
                layer.find_way(gone, &path);
            }
            let layer = &self.sublayers[&sublayer];
            if again && layer.attr_now(&edit).is_none() {
                still.push((sublayer, edit));
                continue;
            }
            if agents {
                let next = layer.attr_now(&edit);
                let same = |(path, attr): &(PrimPath, &str)| {
                    (of.as_ref()).is_some_and(|(p, a)| p == path && a == attr)
                };
                if !next.as_ref().is_some_and(same) {
                    let next = next.map(|(path, attr)| (path, attr.to_owned()));
                    stay.clear();
                    if let Some((path, attr)) = std::mem::replace(&mut of, next) {
                        self.refit(&path, &attr, &mut done);
                    }
                }
            }
            if edit.moves().is_some_and(|from| moves.contains(&from))
                && !self.is_made(&sublayer, &edit)
            {
                continue;
            }
            let hides = seen.and_then(|seen| self.hides(author, (&sublayer, &edit), seen));
            let (mut newer, mut newer_by) = (Vec::new(), None);
            match hides {
                Some((Some(parts), EditNote::Left { by, .. })) => (newer, newer_by) = (parts, by),
                Some((_, note)) => {
                    // (Said when it was left the first time.)
                    done.notes.extend((!again).then_some(note));
                    if again { &mut still } else { &mut done.left }.push((sublayer, edit));
                    continue;
                }
                None => {}
            }
            // What it says about a prim goes to where that is by now.
            let goes = edit.about.as_ref().filter(|_| seen.is_some());
            let goes =
                goes.and_then(|(id, node)| self.sublayers.get(id)?.node_path(*node).cloned());
            if let Some(goes) = goes.as_ref().and_then(PrimPath::parent) {
                self.make_way(&sublayer, &goes, &mut done);
            }
            if let Some((path, attr)) = of.as_ref().filter(|_| live)
                && sublayer.is_agent_proposal()
                && author.is_agent()
            {
                let (path, attr) = (path.clone(), attr.clone());
                self.begin_again(&sublayer, &path, &attr, &mut done);
            }
            // (Another prim may stand for one of the step only by now.)
            if let Some(all) = &strands
                && !self.sublayers[&sublayer].on(all.get(&sublayer), &edit)
            {
                strands = Some(self.strands(own.iter(), live));
            }
            let about = self.about(&sublayer, &edit);
            let layer = self.sublayers.get_mut(&sublayer).expect("it is there");
            let emptied = (self.names_apart).then(|| emptied.entry(sublayer.clone()).or_default());
            let turn = stays.as_ref().map(|stays| Turn {
                live,
                stays: stays.get(&sublayer).unwrap_or(&none),
                strands: (strands.as_ref()).map(|all| all.get(&sublayer).unwrap_or(&no_strands)),
                newer: &newer,
                newer_by: newer_by.as_ref(),
                stay: if live || sublayer.is_agent_proposal() {
                    &[]
                } else {
                    &stay
                },
            });
            let Ok(mut reverted) = layer.revert(&edit, turn, emptied, goes.as_ref()) else {
                if again { &mut still } else { &mut done.left }.push((sublayer, edit));
                continue;
            };
            if let Some(Left { revert, shown, by }) = reverted.left {
                if !live && sublayer.is_agent_proposal() {
                    stay.extend(layer.unreturned(&revert));
                }
                if let Some((path, attr)) = shown.filter(|_| !again) {
                    done.notes.push(EditNote::Left { path, attr, by });
                }
                if again { &mut still } else { &mut done.left }.push((sublayer.clone(), revert));
            }
            let said = reverted.expressions.drain(..);
            let said = said.map(|(node, attr, names)| (sublayer.clone(), node, attr, names));
            done.said.extend(said);
            if let Some(mut back) = reverted.back.take() {
                back.about = about.or_else(|| edit.about.clone());
                if !done.touched.contains(&sublayer) {
                    done.touched.push(sublayer.clone());
                }
                let went = reverted.changes.iter().find_map(|c| match c {
                    Change::PrimMoved { from, to } if from != to => Some((from, to)),
                    _ => None,
                });
                let went = went.map(|(from, to)| (from.clone(), to.clone()));
                done.changes.extend(reverted.changes);
                done.back.push((sublayer, back));
                if let Some((from, to)) = went.filter(|_| seen.is_some()) {
                    self.go_along(&from, &to, &mut done);
                }
            }
        }
        if let Some((path, attr)) = of {
            self.refit(&path, &attr, &mut done);
        }
        self.go_by_names(follows, &called, &mut done);
        // Of what is in one of the others that is said there.
        let whole = done.notes.iter().filter_map(|note| match note {
            EditNote::Left {
                path, attr: None, ..
            } => Some(path.clone()),
            _ => None,
        });
        let whole: Vec<PrimPath> = whole.collect();
        let mut said = FxHashSet::default();
        done.notes.retain(|note| match note {
            EditNote::Left { path, attr, .. } => {
                let within = |w: &PrimPath| w.is_ancestor_of(path) || w == path && attr.is_some();
                !whole.iter().any(within) && said.insert((path.clone(), attr.clone()))
            }
            _ => true,
        });
        (done, still)
    }

    /// Which of the prims a step of `author` made stay when `edits` take it back:
    /// those others work in, or that something of theirs goes by, and what goes
    /// with those. Such a prim stays as the step made it, with all the step did
    /// in it. Of the way to a prim (folders, the `over`s of a proposal) only
    /// what somebody has something in stays.
    fn stays(
        &self,
        edits: &[(SublayerId, Revert)],
        author: &AuthorId,
    ) -> FxHashMap<SublayerId, Stays> {
        struct Made<'e> {
            layer: &'e SublayerId,
            node: loro::TreeID,
            path: PrimPath,
            way: bool,
            since: loro::Lamport,
            goes_by: Vec<PrimPath>,
            /// Stays, by whose work, and whether that is in it.
            stays: Option<(Option<AuthorId>, bool)>,
        }
        let mut all = FxHashMap::<SublayerId, Stays>::default();
        let here = |id: &SublayerId, node| self.sublayers.get(id)?.node_path(node);
        let mut made: Vec<Made<'_>> = Vec::new();
        for (layer, edit) in edits {
            let Some((node, path)) = edit.unmakes().and_then(|n| Some((n, here(layer, n)?))) else {
                continue;
            };
            let spec = self.sublayers[layer].spec(path).expect("it is there");
            made.push(Made {
                layer,
                node,
                path: path.clone(),
                way: spec.prim_type == Some(PrimType::FOLDER) || spec.specifier == Specifier::Over,
                since: edit.since(),
                goes_by: Vec::new(),
                stays: None,
            });
        }
        if made.is_empty() {
            return all;
        }
        // What is in another thing the step made goes with that.
        let whole: Vec<PrimPath> = (made.iter().filter(|m| !m.way))
            .map(|m| m.path.clone())
            .collect();
        made.retain(|m| !whole.iter().any(|w| w.is_ancestor_of(&m.path)));
        // What the step moved into them leaves them.
        let mut moved = FxHashMap::<&SublayerId, FxHashSet<loro::TreeID>>::default();
        for (id, edit) in edits {
            let layer = self.sublayers.get(id);
            if let Some(node) = layer.and_then(|l| l.moves_out(edit)) {
                moved.entry(id).or_default().insert(node);
            }
        }
        let since = made.iter().map(|m| m.since).min().unwrap_or(0);
        let paths = made.iter().filter(|m| !m.way);
        let paths = paths.map(|m| (m.path.clone(), (m.layer, m.node)));
        let paths: FxHashMap<PrimPath, (&SublayerId, loro::TreeID)> = paths.collect();
        let mut used = FxHashMap::<PrimPath, Option<AuthorId>>::default();
        if !paths.is_empty() {
            let layers = self.sublayers.values();
            used.extend(layers.flat_map(|l| l.others_use(&paths, author, since)));
        }
        let none = FxHashSet::default();
        for m in &mut made {
            let layer = &self.sublayers[m.layer];
            let except = moved.get(m.layer).unwrap_or(&none);
            let mut work = layer.others_work(m.node, author, m.since, except, !m.way);
            // What others say about it, or about a prim in it that is made here.
            let defined = layer.defined_in(m.node);
            for (id, other) in self.sublayers.iter().filter(|(id, _)| *id != m.layer) {
                let except = moved.get(id).unwrap_or(&none);
                for node in defined.iter().filter_map(|path| other.node_id(path)) {
                    let theirs = || other.others_work(node, author, 0, except, false);
                    work = work.or_else(theirs);
                    if !m.way {
                        m.goes_by.extend(other.refers_to(node));
                    }
                }
            }
            if !m.way {
                m.goes_by.extend(layer.refers_to(m.node));
            }
            let used = used.get(&m.path).map(|by| (by.clone(), false));
            m.stays = work.map(|by| (by, true)).or(used);
        }
        // What stays needs what it goes by (a layer its solid, its comp). And what
        // shows somebody's work (the layer of a comp they work in) stays, too, and
        // what other sublayers have of the same prim.
        loop {
            let goes_by =
                |m: &Made<'_>, of: &Made<'_>| m.goes_by.iter().any(|p| of.path.is_prefix_of(p));
            let next = made.iter().enumerate().find_map(|(i, m)| {
                if m.stays.is_some() {
                    return None;
                }
                let same = |other: &&Made<'_>| other.path == m.path;
                if let Some(other) = made.iter().filter(same).find(|o| o.stays.is_some()) {
                    return Some((i, other.stays.clone()?));
                }
                if m.way {
                    return None;
                }
                let mut things = made.iter().filter(|other| !other.way);
                let why = things.find_map(|other| match &other.stays {
                    Some((by, _)) if goes_by(other, m) => Some((by.clone(), false)),
                    Some((by, true)) if goes_by(m, other) => Some((by.clone(), true)),
                    _ => None,
                });
                Some((i, why?))
            });
            let Some((i, why)) = next else {
                break;
            };
            made[i].stays = Some(why);
        }
        for m in made.iter().filter(|m| m.way) {
            if let Some((by, _)) = &m.stays {
                let (by, whole) = (by.clone(), false);
                let stays = all.entry(m.layer.clone()).or_default();
                stays.insert(m.node, Stay { by, whole });
            }
        }
        for (id, edit) in edits {
            let Some(node) = edit.node() else {
                continue;
            };
            let Some(path) = here(id, node) else {
                continue;
            };
            let within = made.iter().filter(|m| !m.way && m.path.is_prefix_of(path));
            if let Some((by, _)) = within.filter_map(|m| m.stays.as_ref()).next() {
                let (by, whole) = (by.clone(), true);
                let stays = all.entry(id.clone()).or_default();
                stays.insert(node, Stay { by, whole });
            }
        }
        all
    }

    // ---- sync ----

    /// Two people made the way to something at once, and whoever's goes by
    /// another name closed the project before they could join them (see
    /// [`Stage::join_left_twins`]).
    pub fn has_twins(&self) -> bool {
        self.sublayers.values().any(Sublayer::has_twins) || self.has_parts() || self.has_crossed()
    }

    /// Joins folders, and opinions on a prim, that there are twice in a
    /// sublayer: until then what is in one of them is in no comp and on no
    /// layer. Their makers' computers do that when they get the other's; this
    /// is for a while later, by anybody who may edit. Several may do it at once.
    /// Likewise what an older version of BAE left half said ([`Stage::made_whole`]), and
    /// expressions that somebody's rename crossed ([`crate::crossed`]).
    pub fn join_left_twins(&mut self) -> Option<StageEvent> {
        self.end_preview();
        self.note_write(None);
        let mut sublayers = Vec::new();
        let mut changes = self.mend_left(&mut sublayers);
        for id in self.layer_stack().to_vec() {
            let layer = self.sublayers.get_mut(&id).expect("in the stack");
            let joined = layer.join_left_twins();
            if !joined.is_empty() {
                changes.extend(joined);
                if !sublayers.contains(&id) {
                    sublayers.push(id);
                }
            }
        }
        changes.extend(self.fill_parts(&mut sublayers));
        (!changes.is_empty()).then(|| {
            self.publish(StageEvent {
                origin: EventOrigin::Remote,
                author: None,
                sublayers,
                changes,
                notes: Vec::new(),
                step: None,
            })
        })
    }

    /// Install a decoded snapshot only if the live layer still needs its
    /// baseline. Otherwise the caller imports the original normally.
    pub fn import_baseline(&mut self, next: Sublayer) -> Result<Option<StageEvent>> {
        let id = next.id().clone();
        let Some(layer) = self.sublayers.get_mut(&id) else {
            return Ok(None);
        };
        let changes = layer.install(next)?;
        Ok(changes.map(|c| self.imported(&id, None, c)))
    }

    /// Import updates (or a snapshot) for one sublayer from a collaborator.
    /// Import several update blobs for one sublayer in one go: the mirror is rebuilt
    /// once and one event is emitted (use this for bursts of small hub updates).
    pub fn import_updates_batch(
        &mut self,
        sublayer: &SublayerId,
        blobs: &[Vec<u8>],
    ) -> Result<StageEvent> {
        if self.previewing
            && let Some(layer) = self.sublayers.get_mut(sublayer)
            && layer.preview_edition().is_some()
            && let Some(changes) = layer.replace_baseline(blobs)?
        {
            return Ok(self.imported(sublayer, None, changes));
        }
        self.end_preview();
        let before = self.before_import(sublayer);
        let layer = self
            .sublayers
            .get_mut(sublayer)
            .ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        let changes = layer.import_batch(blobs)?;
        Ok(self.imported(sublayer, before, changes))
    }

    /// Moves a stage built from mirrors ([`crate::Sublayer::from_mirror`],
    /// a background reader's) to `mirror`, a later or earlier mirror of the
    /// same sublayer, and publishes what changed.
    pub fn set_mirror(&mut self, mirror: crate::SublayerMirror) -> Result<StageEvent> {
        self.end_preview();
        let sublayer = mirror.id().clone();
        let layer = self
            .sublayers
            .get_mut(&sublayer)
            .ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        let changes = layer.set_mirror(mirror);
        Ok(self.publish(StageEvent {
            origin: EventOrigin::Remote,
            author: None,
            sublayers: vec![sublayer],
            changes,
            notes: Vec::new(),
            step: None,
        }))
    }

    pub fn import_updates(&mut self, sublayer: &SublayerId, bytes: &[u8]) -> Result<StageEvent> {
        if self.previewing
            && let Some(layer) = self.sublayers.get_mut(sublayer)
            && layer.preview_edition().is_some()
            && let Some(changes) = layer.replace_baseline(&[bytes])?
        {
            return Ok(self.imported(sublayer, None, changes));
        }
        self.end_preview();
        let before = self.before_import(sublayer);
        let layer = self
            .sublayers
            .get_mut(sublayer)
            .ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        let changes = layer.import(bytes)?;
        Ok(self.imported(sublayer, before, changes))
    }

    /// `changes` came into `sublayer`, which was at `before` ([`Stage::before_import`]).
    fn imported(
        &mut self,
        sublayer: &SublayerId,
        before: Option<loro::VersionVector>,
        mut changes: Vec<Change>,
    ) -> StageEvent {
        self.note_write(None);
        if let Some(vv) = &before {
            self.mend(sublayer, vv, &mut changes);
        }
        let mut event = self.publish(StageEvent {
            origin: EventOrigin::Remote,
            author: None,
            sublayers: vec![sublayer.clone()],
            changes,
            notes: Vec::new(),
            step: None,
        });
        if let Some(before) = before {
            self.mend_crossed(&before, &mut event);
        }
        event
    }
}

/// An open, undoable step. Created by [`Stage::transact`].
pub struct Transaction<'s> {
    pub(crate) transfers: crate::child_order::Transfers,
    stage: &'s mut Stage,
    author: &'s AuthorId,
    target: SublayerId,
    inverse: Vec<(SublayerId, Revert)>,
    /// The attributes `inverse` puts back whole, as they were before the step, and by which of
    /// it: whatever the step does to one of them after that needs no going back of its own. (Only
    /// since prims were last made, moved or taken away: this finds them by where they are.)
    restored_whole: FxHashMap<(SublayerId, PrimPath, String), usize>,
    changes: Vec<Change>,
    touched: Vec<SublayerId>,
    guard: Option<&'s dyn Fn(&SublayerId) -> bool>,
    /// Lock state of each layer when the transaction first touched it.
    locked_at_start: FxHashMap<PrimPath, bool>,
    /// Inside [`Transaction::allow_locked`].
    allow_locked: bool,
    /// [`Transaction::join_undo_group`].
    undo_group: Option<UndoGroup>,
    /// [`Transaction::set_undo_label`].
    undo_label: Option<String>,
    /// [`Transaction::memo`].
    memo: FxHashMap<TypeId, Box<dyn Any>>,
    /// Prims made inside [`Transaction::restoring`].
    restored: Vec<PrimPath>,
    /// Inside [`Transaction::restoring`].
    restoring: bool,
    /// Prims a create op of this step wrote a spec for while the project
    /// already had them: an `over` (the parents a sublayer needs for a new
    /// child), or a sublayer's opinion on another's prim. Not made here, so
    /// not numbered ([`Transaction::number_new`]).
    existed: Vec<PrimPath>,
    /// The AE id the next prim made in this step gets (read from the
    /// project when the step makes its first).
    next_ae_id: Option<i64>,
    /// A person's step: their edits of attributes an agent's proposal
    /// decides take those attributes over ([`Transaction::apply`]).
    takes_over: bool,
    /// Attributes this step already looked at for that.
    claimed: FxHashSet<(PrimPath, String)>,
    /// [`StageEvent::notes`].
    notes: Vec<EditNote>,
    /// [`Transaction::leave_expressions`].
    names_alone: bool,
}

/// The AE ids of layers and project items by path ([`Stage::ae_ids`]).
pub type AeIds = std::sync::Arc<FxHashMap<PrimPath, i64>>;

/// The attribute holding the AE id of a layer or a project item (comp,
/// folder, footage): `Layer.id`, `Item.id`, AEGP's layer and item ids, one
/// count over the project as in AE. Only what BAE shows outside (scripts,
/// plug-ins, .aep files) uses it; BAE itself refers to prims by path.
pub const AE_ID: &str = "ae_id";

/// Whether `change` may change which prims get AE ids, or an id
/// ([`Stage::ae_ids`]): not that some other attribute was set, as by every
/// step of a drag.
pub(crate) fn changes_numbers(change: &Change) -> bool {
    !matches!(change, Change::AttrChanged { attr, .. } if attr != AE_ID)
}

impl Stage {
    /// The AE id of layer or project item `path` as scripts and plug-ins see
    /// it ([`Stage::ae_ids`]).
    pub fn ae_id(&self, path: &PrimPath) -> Option<i64> {
        self.ae_ids().get(path).copied()
    }

    /// The id scripts and plug-ins know prim `path` by: its AE id
    /// ([`Stage::ae_id`]), or for a prim without one (made before BAE
    /// numbered them, composed in from a reference, or not a layer or
    /// item) a hash of its node (its path without one) in AE's 31 bits,
    /// the same through renames and moves.
    pub fn persistent_id(&self, path: &PrimPath) -> i64 {
        if let Some(id) = self.ae_id(path) {
            return id;
        }
        fn mix(mut z: u64) -> u64 {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        let seed = match self.sublayers().find_map(|s| s.node_id(path)) {
            Some(node) => node.peer ^ mix(u64::from(node.counter as u32)),
            None => path.as_str().bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3)
            }),
        };
        ((mix(seed) >> 33) as i64).max(1)
    }

    /// Whether `path` gets an AE id: a layer, or a project item (a comp,
    /// folder or footage not inside a comp or layer, and not one of the
    /// model's top-level containers `/comps` and `/assets`).
    pub(crate) fn numbered(&self, path: &PrimPath, view: &PrimView<'_>) -> bool {
        if view.is_a(&PrimType::LAYER) {
            return true;
        }
        let item = view.is_a(&PrimType::COMP)
            || view.is_a(&PrimType::FOLDER)
            || view.is_a(&PrimType::ASSET);
        let container =
            path.parent().is_some_and(|p| p.is_root()) && matches!(path.name(), "comps" | "assets");
        if !item || container {
            return false;
        }
        let mut up = path.parent();
        while let Some(p) = up {
            if self
                .prim(&p)
                .is_some_and(|a| a.is_a(&PrimType::COMP) || a.is_a(&PrimType::LAYER))
            {
                return false;
            }
            up = p.parent();
        }
        true
    }

    /// The largest id of the prims not at or below `created` and which of `new`, those that are,
    /// have one of theirs, from a look at the whole project.
    #[cfg(test)]
    fn others_anew(&self, created: &[PrimPath], new: &[PrimPath]) -> (i64, Vec<bool>) {
        let numbered = (self.traverse().into_iter())
            .filter(|p| self.prim(p).is_some_and(|v| self.numbered(p, &v)));
        let (found, old): (Vec<_>, Vec<_>) =
            numbered.partition(|p| created.iter().any(|c| c.is_prefix_of(p)));
        assert_eq!(found, new);
        let id = |p: &PrimPath| match self.prim(p)?.value(AE_ID) {
            Some(Value::Int(id)) if *id > 0 => Some(*id),
            _ => None,
        };
        // (With one that two have, the second shows the next after the largest.)
        let own = |p: &&PrimPath| self.sublayers().any(|s| s.node_id(p).is_some());
        let ids: Vec<i64> = old.iter().filter(own).filter_map(id).collect();
        let used: FxHashSet<i64> = ids.iter().copied().collect();
        let last = used
            .iter()
            .max()
            .map_or(0, |last| last + (ids.len() - used.len()) as i64);
        let taken = |p: &PrimPath| id(p).is_some_and(|id| used.contains(&id));
        let taken = new.iter().map(taken).collect();
        (last, taken)
    }

    /// What gets a number of prim `top` and what is in it, in [`Stage::traverse`]'s order.
    pub(crate) fn numbered_in(&self, top: &PrimPath) -> Vec<PrimPath> {
        let mut out = Vec::new();
        // The layer or comp looked at last. In one of them only layers have a number; most of
        // what there is is the contents of layers.
        let mut holder: Option<PrimPath> = None;
        for path in self.subtree(top) {
            let layer = match self.type_of(&path) {
                Some(t) if *t == PrimType::LAYER => true,
                Some(t) if [PrimType::COMP, PrimType::FOLDER, PrimType::ASSET].contains(t) => false,
                _ => continue,
            };
            let held = holder.as_ref().is_some_and(|h| h.is_ancestor_of(&path));
            if layer || !held && self.prim(&path).is_some_and(|v| self.numbered(&path, &v)) {
                out.push(path.clone());
            }
            if !held && (layer || self.type_of(&path) == Some(&PrimType::COMP)) {
                holder = Some(path);
            }
        }
        out
    }
}

impl Transaction<'_> {
    /// AE's ids: each layer or project item this step made without an
    /// [`AE_ID`], or with one another has (a copy), gets the next one,
    /// counted over the project's layers and items as AE counts them. An id
    /// stays with its prim.
    fn number_new(&mut self) -> Result<()> {
        let restored = |p: &PrimPath| self.restored.iter().any(|r| r == p || r.is_ancestor_of(p));
        // What came into the project in this step: a spec for a prim it
        // already had (an `over` for a new child's parents, in an agent's
        // proposal say) is not new, and neither is anything under it (#1249).
        let created: Vec<PrimPath> = self
            .changes
            .iter()
            .filter_map(|c| match c {
                Change::PrimCreated { path } if !restored(path) && !self.existed.contains(path) => {
                    Some(path.clone())
                }
                _ => None,
            })
            .collect();
        let stage = &*self.stage;
        let made: FxHashMap<&str, &PrimPath> = created.iter().map(|p| (p.as_str(), p)).collect();
        // Those not in another of them. Most of what steps make has no number, like the contents
        // of a layer.
        let tops = made.values().copied().filter(|p| {
            let mut above = p.self_and_ancestors().skip(1);
            !above.any(|a| made.contains_key(a)) && !stage.numbered_in(p).is_empty()
        });
        let tops: Vec<&PrimPath> = tops.collect();
        if tops.is_empty() {
            return Ok(());
        }
        let id_of = |p: &PrimPath| {
            stage
                .prim(p)
                .and_then(|v| match v.value(AE_ID) {
                    Some(Value::Int(id)) => Some(*id),
                    _ => None,
                })
                .filter(|id| *id > 0)
        };
        // Only prims made where this step writes (not ones it composes in
        // from another sublayer or a reference).
        let here = |p: &PrimPath| {
            stage
                .sublayers
                .get(&self.target)
                .is_some_and(|s| s.node_id(p).is_some())
        };
        // The new ones, the largest id of the others and which of the new ones have one of theirs:
        // a copy, whichever of the two Loro takes for the older. Only at what this step changed:
        // of many steps that add layers each costs what it adds, however many there are.
        let new = stage.numbered_under(&tops);
        let others = |ids: &Ids| {
            let is_new: FxHashSet<&PrimPath> = new.iter().collect();
            let taken = |p: &PrimPath| id_of(p).is_some_and(|id| ids.others_have(id, &is_new));
            let taken: Vec<bool> = new.iter().map(taken).collect();
            (ids.last_without(&is_new), taken)
        };
        let others = stage.ask_ids(others);
        #[cfg(test)]
        let others = match stage.looks_anew {
            true => stage.others_anew(&created, &new),
            false => others,
        };
        let (mut next, taken) = others;
        let mut used = FxHashSet::default();
        let mut assign = Vec::new();
        for (path, taken) in new.into_iter().zip(taken) {
            match id_of(&path) {
                Some(id) if !taken && used.insert(id) => next = next.max(id),
                _ if here(&path) => assign.push(path),
                _ => {}
            }
        }
        self.number(assign.into_iter().zip(next + 1..).collect())
    }

    fn number(&mut self, assign: Vec<(PrimPath, i64)>) -> Result<()> {
        for (path, id) in assign {
            self.apply(Op::SetValue {
                path,
                attr: AE_ID.into(),
                value: Some(Value::Int(id)),
            })?;
        }
        Ok(())
    }
}

impl Transaction<'_> {
    /// Read access to the stage, including this transaction's edits so far.
    pub fn stage(&self) -> &Stage {
        self.stage
    }

    /// Make this transaction part of `group`: when it commits right after
    /// another of the group by the same author (nothing else done in between),
    /// both are one undo step ([`UndoGroup`]).
    pub fn join_undo_group(&mut self, group: UndoGroup) {
        self.undo_group = Some(group);
    }

    /// The group it is part of ([`Transaction::join_undo_group`]).
    pub fn undo_group(&self) -> Option<UndoGroup> {
        self.undo_group
    }

    /// Name the undo step (instead of the label the transaction started
    /// with); in a group, the name of the whole step.
    pub fn set_undo_label(&mut self, label: impl Into<String>) {
        self.undo_label = Some(label.into());
    }

    /// This transaction's changes so far, oldest first.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// [`Transaction::changes`] from `from` on as the event it publishes will
    /// list them: with the changes prims that reference them see. Evaluators
    /// that draw the transaction's stage invalidate with them.
    pub fn changes_through_references(&mut self, from: usize) -> Vec<Change> {
        let mut event = StageEvent {
            origin: EventOrigin::Local,
            author: None,
            sublayers: Vec::new(),
            changes: self.changes[from..].to_vec(),
            notes: Vec::new(),
            step: None,
        };
        if event
            .changes
            .iter()
            .any(|c| !matches!(c, Change::AttrChanged { .. }))
        {
            self.stage.ref_index = None;
        }
        self.stage.expand_through_references(&mut event);
        event.changes
    }

    /// A value commands keep for later commands of this transaction, one per
    /// type: an index they bring up to date from [`Transaction::changes`].
    /// Layer stack edits change composition without changes and drop them all.
    pub fn memo<T: Default + 'static>(&mut self) -> &mut T {
        self.memo
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::<T>::default())
            .downcast_mut()
            .expect("stored by its type")
    }

    /// Whether the project had the prim already when this step made an entry for it: a
    /// [`Change::PrimCreated`] of what was there, in another sublayer.
    pub fn was_there(&self, path: &PrimPath) -> bool {
        self.existed.contains(path)
    }

    /// Sublayer that [`Transaction::apply`] writes to.
    pub fn target(&self) -> &SublayerId {
        &self.target
    }

    /// Apply an op to the target sublayer.
    ///
    /// A person's edit of an attribute (its value, keyframes or expression)
    /// that an agent's proposal decides takes the attribute over first
    /// ([`Transaction::take_over`]): what they edit is what they see.
    ///
    /// The first edit of an attribute in an agent's proposal records what
    /// the proposal covers there ([`crate::proposal_meta`]), for accepting it
    /// later.
    pub fn apply(&mut self, op: Op) -> Result<()> {
        let target = self.target.clone();
        self.apply_edit_to(&target, op)
    }

    /// [`Transaction::apply`] into `target` instead of the edit target: an
    /// edit made there, so it takes over what agents' proposals above
    /// `target` decide (and records fingerprints when `target` is one).
    pub fn apply_edit_to(&mut self, target: &SublayerId, op: Op) -> Result<()> {
        let target = target.clone();
        let op = self.within_limits(&target, op);
        // (An agent that takes all of it away says so in its sublayer.)
        let of = match &op {
            Op::SetAttr { path, attr, .. } if target.is_agent_proposal() => Some((path, &**attr)),
            op => edited_attr(op),
        };
        if let Some((path, attr)) = of
            && (self.takes_over || target.is_agent_proposal())
            && self.claimed.insert((path.clone(), attr.to_owned()))
        {
            let (path, attr) = (path.clone(), attr.to_owned());
            if self.takes_over {
                self.take_over(&target, &path, &attr)?;
            }
            if target.is_agent_proposal() {
                self.record_cover(&target, &path, &attr)?;
            }
        }
        // (A whole attribute, given or taken back by a person, needs nothing of what is below.)
        let agents = target.is_agent_proposal();
        let of = of.filter(|_| agents || !matches!(op, Op::SetAttr { .. }));
        let Some((path, attr)) = of.map(|(p, a)| (p.clone(), a.to_owned())) else {
            return self.apply_to(&target, op);
        };
        let new_value = matches!(op, Op::SetValue { value: Some(_), .. });
        let below = self.begin_as_shown(&target, &path, &attr, new_value)?;
        if matches!(op, Op::SetAttr { spec: None, .. }) && !self.has_attr(&target, &path, &attr) {
            // (Nobody says anything about it.)
            return Ok(());
        }
        self.apply_to(&target, op)?;
        // The last of it was taken away: that there is nothing.
        if !self.has_attr(&target, &path, &attr) {
            if agents {
                self.say_nothing(&target, &path, &attr)?;
            } else if below {
                let spec = Some(AttrSpec::nothing());
                self.apply_to(&target, Op::SetAttr { path, attr, spec })?;
            }
        }
        Ok(())
    }

    fn has_attr(&self, sublayer: &SublayerId, path: &PrimPath, attr: &str) -> bool {
        let layer = self.stage.sublayers.get(sublayer);
        layer.is_some_and(|l| l.attr(path, attr).is_some())
    }

    /// An agent took away the last of what is said about the attribute: its
    /// `proposal` says that there is nothing, if the prim is not its alone.
    fn say_nothing(&mut self, proposal: &SublayerId, path: &PrimPath, attr: &str) -> Result<()> {
        // (Or may be again: what somebody undid can be done again.)
        let mut below = self.stage.stack.iter().skip_while(|id| *id != proposal);
        let below = below.any(|id| id != proposal && self.stage.sublayers[id].has_spec(path));
        if below {
            return self.copy_in(proposal, path, attr, Some(AttrSpec::nothing()));
        }
        if let Some(layer) = self.stage.sublayers.get_mut(proposal) {
            layer.forget_taken(path, attr)?;
        }
        self.forget_cover(proposal, path, attr)
    }

    /// [`Sublayer::copy_in`], as something the step did, but not of its own.
    fn copy_in(
        &mut self,
        proposal: &SublayerId,
        path: &PrimPath,
        attr: &str,
        spec: Option<AttrSpec>,
    ) -> Result<()> {
        self.check_write(proposal)?;
        self.ensure_spec_in(proposal, path)?;
        let layer = self.stage.sublayers.get_mut(proposal);
        let layer = layer.ok_or_else(|| ModelError::UnknownSublayer(proposal.clone()))?;
        let done = layer.copy_in(path, attr, spec)?;
        self.note_edit(proposal, done);
        Ok(())
    }

    /// What was done to `sublayer`, and what takes it back.
    fn note_edit(&mut self, sublayer: &SublayerId, (revert, changes): (Revert, Vec<Change>)) {
        self.stage.note_change(&changes);
        self.inverse.push((sublayer.clone(), revert));
        self.changes.extend(changes);
        if !self.touched.contains(sublayer) {
            self.touched.push(sublayer.clone());
        }
    }

    /// Something is called `new` by now and was called `old`: what goes by that
    /// follows, `attr` of `path`, an expression that names it or the `name` of a layer
    /// that has its source's. It is changed where it is said, in an agent's sublayer
    /// too, and stays whose it is: their undo takes it back, that of this step only
    /// the name. (An agent changes no sublayer but its own: of what is said in a weaker
    /// one that has a copy.) Whether anything was changed.
    pub fn follow_name(
        &mut self,
        path: &PrimPath,
        attr: &str,
        old: &str,
        new: &str,
    ) -> Result<bool> {
        let stage = &*self.stage;
        let Some(at) = stage.stack.iter().position(|id| *id == self.target) else {
            return Ok(false);
        };
        let within = |id: &&SublayerId| {
            (!self.author.is_agent() || **id == self.target) && self.may_write(id)
        };
        let within: Vec<&SublayerId> = stage.stack[..=at].iter().filter(within).collect();
        let says = |id: &SublayerId| stage.sublayers[id].attr(path, attr);
        let made = |id: &SublayerId| {
            let spec = stage.sublayers[id].spec(path);
            attr == "name" && spec.is_some_and(|s| s.specifier == Specifier::Def)
        };
        // (A layer that says no name goes by that of its path.)
        let decides = stage.shown.iter().find(|id| says(id).is_some());
        let Some(decides) = decides.or_else(|| stage.shown.iter().find(|id| made(id))) else {
            return Ok(false);
        };
        let none = AttrSpec::default();
        if !within.contains(&decides) {
            let weaker = stage.stack[at + 1..].contains(decides);
            let op = gone_by(says(decides).unwrap_or(&none), path, attr, (old, new));
            let Some(op) = op.filter(|_| weaker) else {
                return Ok(false);
            };
            self.ensure_spec(path)?;
            if !self.author.is_agent() {
                self.apply(op)?;
                return Ok(true);
            }
            // (A copy of what is below that only has the new name: it goes when that does.)
            let target = self.target.clone();
            if self.claimed.insert((path.clone(), attr.to_owned())) {
                self.record_cover(&target, path, attr)?;
            }
            self.begin_as_shown(&target, path, attr, false)?;
            self.follow_in(&target, op)?;
            return Ok(true);
        }
        let mut ops: Vec<(SublayerId, Op)> = Vec::new();
        for id in within {
            let said = says(id).or((id == decides).then_some(&none));
            let op = said.and_then(|said| gone_by(said, path, attr, (old, new)));
            ops.extend(op.map(|op| (id.clone(), op)));
        }
        // An agent that has changed the property since it was as below has seen that.
        let key = proposal_meta::key(proposal_meta::COVER, path, attr);
        let knows = |id: &&SublayerId| {
            let cover = stage.sublayers[*id]
                .meta(&key)
                .filter(|_| self.may_write(id));
            let covered = || proposal_meta::covered(stage, id, path, attr);
            cover.is_some_and(|cover| cover == proposal_meta::fingerprint(covered()))
        };
        let proposals = stage.stack.iter().filter(|id| id.is_agent_proposal());
        let knowing: Vec<SublayerId> = proposals.filter(knows).cloned().collect();
        let follows = !ops.is_empty();
        for (id, op) in ops {
            self.follow_in(&id, op)?;
        }
        for id in knowing {
            let covered = proposal_meta::covered(self.stage, &id, path, attr);
            let value = Some(proposal_meta::fingerprint(covered));
            if self.stage.sublayers[&id].meta(&key) != value.as_deref() {
                let key = key.clone();
                self.follow_in(&id, Op::SetMeta { key, value })?;
            }
        }
        Ok(follows)
    }

    /// [`Sublayer::apply_following`].
    fn follow_in(&mut self, sublayer: &SublayerId, op: Op) -> Result<()> {
        self.check_locks(&op)?;
        let layer = self.stage.sublayers.get_mut(sublayer);
        let layer = layer.ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        let done = layer.apply_following(&op)?;
        self.note_edit(sublayer, done);
        Ok(())
    }

    /// This step renames something and leaves the expressions that name it, as a
    /// script's `layer.name = …` does: those of others are left, too.
    pub fn leave_expressions(&mut self) {
        self.names_alone = true;
    }

    /// What is said below `sublayer` about the attribute, if anything.
    fn said_below(&self, sublayer: &SublayerId, path: &PrimPath, attr: &str) -> Option<&AttrSpec> {
        let at = self.stage.stack.iter().position(|id| id == sublayer)?;
        self.stage.said_below(at, path, attr)
    }

    /// An edit of a part of what a weaker sublayer says about the attribute (one
    /// keyframe, the expression over a value) is an edit of all of it: what
    /// `target` says takes its place as a whole. So it begins with that, less the value when
    /// that is what is set (`new_value`): a long text or a mesh would be in the document's
    /// history once more for nothing. Whether something is said below.
    fn begin_as_shown(
        &mut self,
        target: &SublayerId,
        path: &PrimPath,
        attr: &str,
        new_value: bool,
    ) -> Result<bool> {
        let below = self.said_below(target, path, attr);
        let layer = self.stage.sublayers.get(target);
        let begin = match layer.and_then(|l| l.attr(path, attr)) {
            Some(own) if own.is_nothing() => Some(None),
            Some(_) => self.stage.made_whole(target, path, attr).map(Some),
            None => below.filter(|b| !b.is_nothing()).cloned().map(Some),
        };
        let below = below.is_some();
        if let Some(mut spec) = begin {
            if let Some(shown) = spec.as_mut().filter(|_| new_value) {
                shown.value = None;
            }
            // (Of what has only a value, nothing is left to begin with.)
            if spec.as_ref().is_none_or(|shown| !shown.is_empty()) {
                if target.is_agent_proposal() {
                    self.copy_in(target, path, attr, spec)?;
                    return Ok(below);
                }
                self.ensure_spec_in(target, path)?;
                let (path, attr) = (path.clone(), attr.to_owned());
                self.apply_to(target, Op::SetAttr { path, attr, spec })?;
            }
        }
        Ok(below)
    }

    /// When `proposal` has no opinion on `path`.`attr` yet: the fingerprint
    /// of what it is about to cover. Covering nothing (a prim the agent made)
    /// needs none: accept then counts any value there as changed anyway.
    fn record_cover(&mut self, proposal: &SublayerId, path: &PrimPath, attr: &str) -> Result<()> {
        if self
            .stage
            .sublayer(proposal)
            .is_none_or(|l| l.attr(path, attr).is_some())
        {
            return Ok(());
        }
        let Some(covered) = proposal_meta::covered(self.stage, proposal, path, attr) else {
            return self.forget_cover(proposal, path, attr);
        };
        let fingerprint = proposal_meta::fingerprint(Some(covered));
        self.apply_to(
            proposal,
            Op::SetMeta {
                key: proposal_meta::key(proposal_meta::COVER, path, attr),
                value: Some(fingerprint),
            },
        )
    }

    /// Removes `proposal`'s fingerprint of `path`.`attr`, if it has one.
    pub fn forget_cover(
        &mut self,
        proposal: &SublayerId,
        path: &PrimPath,
        attr: &str,
    ) -> Result<()> {
        let key = proposal_meta::key(proposal_meta::COVER, path, attr);
        if self
            .stage
            .sublayer(proposal)
            .is_some_and(|l| l.meta(&key).is_some())
        {
            self.apply_to(proposal, Op::SetMeta { key, value: None })?;
        }
        Ok(())
    }

    /// Something to tell the step's author ([`StageEvent::notes`]).
    pub fn note(&mut self, note: EditNote) {
        self.notes.push(note);
    }

    /// [`Self::note`], if it was not said yet.
    pub(crate) fn note_once(&mut self, note: EditNote) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Before a person edits `attr` of `path` in `target`: when sublayers
    /// stronger than `target` decide it and all of them are agents'
    /// proposals, the strongest proposal's opinion (what the person sees)
    /// moves into `target`, the proposals' opinions about it go, and the
    /// edit then applies on it, all in this step (undo puts both back). A
    /// stronger sublayer that is not a proposal (a colleague's) is left
    /// alone: the edit stays hidden under it, and the step says so.
    fn take_over(&mut self, target: &SublayerId, path: &PrimPath, attr: &str) -> Result<()> {
        let stack = self.stage.layer_stack();
        let Some(at) = stack.iter().position(|s| s == target) else {
            return Ok(());
        };
        let (hidden, deciding): (Vec<SublayerId>, _) = stack[..at]
            .iter()
            .filter(|id| {
                self.stage
                    .sublayers
                    .get(*id)
                    .and_then(|l| l.spec(path))
                    .is_some_and(|spec| spec.attrs.contains_key(attr))
            })
            .cloned()
            .partition(|id| self.stage.is_hidden(id));
        let deciding: Vec<SublayerId> = deciding;
        // What nobody sees now is not to come back over this.
        for proposal in &hidden {
            if self.may_write(proposal) {
                self.take_out(proposal, path, attr)?;
            }
        }
        let Some(strongest) = deciding.first().cloned() else {
            return Ok(());
        };
        if let Some(by) = deciding
            .iter()
            .find(|id| !id.is_agent_proposal() || !self.may_write(id))
        {
            self.notes.push(EditNote::Hidden {
                path: path.clone(),
                attr: attr.to_owned(),
                by: by.clone(),
            });
            return Ok(());
        }
        let spec = self
            .stage
            .sublayers
            .get(&strongest)
            .and_then(|l| l.spec(path))
            .and_then(|spec| spec.attrs.get(attr))
            .filter(|spec| !spec.is_nothing())
            .cloned();
        let spec = self.stage.made_whole(&strongest, path, attr).or(spec);
        self.ensure_spec_in(target, path)?;
        self.apply_to(
            target,
            Op::SetAttr {
                path: path.clone(),
                attr: attr.to_owned(),
                spec,
            },
        )?;
        for proposal in &deciding {
            self.take_out(proposal, path, attr)?;
        }
        self.notes.push(EditNote::TakenOver {
            path: path.clone(),
            attr: attr.to_owned(),
            proposal: strongest,
        });
        Ok(())
    }

    /// The edit target says nothing about `attr` of `path` any more: what weaker
    /// sublayers say shows again. (Not that there is nothing: [`Self::clear_attr`].)
    pub fn withdraw_attr(&mut self, path: &PrimPath, attr: &str) -> Result<()> {
        let target = self.target.clone();
        let clear = Op::SetAttr {
            path: path.clone(),
            attr: attr.to_owned(),
            spec: None,
        };
        if !target.is_agent_proposal() {
            return self.apply(clear);
        }
        self.apply_to(&target, clear)?;
        if let Some(layer) = self.stage.sublayers.get_mut(&target) {
            layer.forget_taken(path, attr)?;
        }
        self.forget_cover(&target, path, attr)
    }

    /// `proposal` says nothing about `path`.`attr` any more.
    fn take_out(&mut self, proposal: &SublayerId, path: &PrimPath, attr: &str) -> Result<()> {
        let (at, name, spec) = (path.clone(), attr.to_owned(), None);
        let clear = Op::SetAttr {
            path: at,
            attr: name,
            spec,
        };
        self.apply_to(proposal, clear)?;
        self.prune_empty_specs(proposal, path)?;
        self.forget_cover(proposal, path, attr)
    }

    /// Clears `attr` of `path` in the edit target. For a person also what agents
    /// propose there, when nothing else decides it: turned off, it is off. An
    /// agent's sublayer says then that there is nothing.
    pub fn clear_attr(&mut self, path: &PrimPath, attr: &str) -> Result<()> {
        if self.target.is_agent_proposal() {
            let (path, attr, spec) = (path.clone(), attr.to_owned(), None);
            return self.apply(Op::SetAttr { path, attr, spec });
        }
        let mut holders = Vec::new();
        if self.takes_over {
            let above = self.stage.layer_stack().iter();
            holders = above
                .take_while(|id| **id != self.target)
                .filter(|id| self.has_attr(id, path, attr))
                .cloned()
                .collect();
            let may = |id: &SublayerId| id.is_agent_proposal() && self.may_write(id);
            if !holders.iter().all(may) {
                holders.clear();
            }
        }
        for proposal in &holders {
            self.forget_cover(proposal, path, attr)?;
            self.notes.push(EditNote::TakenOver {
                path: path.clone(),
                attr: attr.to_owned(),
                proposal: proposal.clone(),
            });
        }
        let target = self.target.clone();
        holders.extend(self.has_attr(&target, path, attr).then_some(target));
        for id in &holders {
            let (path, attr) = (path.clone(), attr.to_owned());
            let spec = None;
            self.apply_to(id, Op::SetAttr { path, attr, spec })?;
        }
        for id in &holders {
            if *id != self.target {
                self.prune_empty_specs(id, path)?;
            }
        }
        Ok(())
    }

    /// Delete `path` and then its ancestors from `sublayer` while they are
    /// empty `over` specs without children. Not while others may be writing
    /// under them ([`Stage::others_may_write`]): empty ones do no harm.
    pub fn prune_empty_specs(&mut self, sublayer: &SublayerId, path: &PrimPath) -> Result<()> {
        if self.stage.others_may_write() {
            return Ok(());
        }
        let mut cur = Some(path.clone());
        while let Some(p) = cur {
            if !self.prune_empty_spec(sublayer, &p)? {
                break;
            }
            cur = p.parent();
        }
        Ok(())
    }

    /// Delete `path` from `sublayer` if it is an empty `over` spec without
    /// children, and say whether it was.
    pub fn prune_empty_spec(&mut self, sublayer: &SublayerId, path: &PrimPath) -> Result<bool> {
        let empty = !path.is_root()
            && self.stage.sublayer(sublayer).is_some_and(|s| {
                s.spec(path).is_some_and(PrimSpec::says_nothing) && s.children(path).is_empty()
            });
        if empty {
            self.apply_to(sublayer, Op::DeletePrim { path: path.clone() })?;
        }
        Ok(empty)
    }

    /// Whether the transaction's write guard (if any) allows writing `sublayer`.
    pub fn may_write(&self, sublayer: &SublayerId) -> bool {
        self.guard.is_none_or(|allow| allow(sublayer))
    }

    fn check_write(&self, sublayer: &SublayerId) -> Result<()> {
        if self.may_write(sublayer) {
            Ok(())
        } else {
            Err(ModelError::WriteDenied(sublayer.clone()))
        }
    }

    /// Run `f` with the layer lock check off: for consequences of an edit
    /// elsewhere that AE also applies to locked layers (deleting a parent
    /// unparents its locked children and keeps them in place). Never for
    /// edits the caller asked for on the locked layer itself.
    pub fn allow_locked<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.allow_locked, true);
        let r = f(self);
        self.allow_locked = before;
        r
    }

    /// Run `f` as a user's script edits: a locked layer takes the edits of
    /// it too, also those a command refuses by itself ([`Stage::locks_lifted`]).
    /// After Effects' scripts change locked layers (AE 26.2.1).
    pub fn lift_locks<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.stage.locks_lifted, true);
        let r = self.allow_locked(f);
        self.stage.locks_lifted = before;
        r
    }

    /// The edits are a user's, not an assistant's.
    pub fn by_user(&self) -> bool {
        self.takes_over
    }

    /// Run `f` to bring back content as it was at an earlier version: the
    /// layers it makes keep the AE ids they had then, even one another layer
    /// has taken since ([`Stage::ae_ids`] tells them apart), so the result is
    /// that version again.
    pub fn restoring<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let from = self.changes.len();
        let before = std::mem::replace(&mut self.restoring, true);
        let r = f(self);
        self.restoring = before;
        let made = self.changes[from..].iter().filter_map(|c| match c {
            Change::PrimCreated { path } => Some(path.clone()),
            _ => None,
        });
        self.restored.extend(made);
        r
    }

    /// Inside [`Transaction::allow_locked`].
    pub fn locks_allowed(&self) -> bool {
        self.allow_locked
    }

    /// Every transaction (commands, agents, scripts) refuses ops on a layer
    /// that was locked when the transaction first touched it and still is:
    /// the layer itself, its properties, keyframes and children. Allowed: the
    /// layer's lock and its static timeline switches, and pure reorders (another layer moved
    /// past it). Undo / redo replay history directly and are not checked.
    fn check_locks(&mut self, op: &Op) -> Result<()> {
        if self.allow_locked {
            return Ok(());
        }
        let paths: Vec<&PrimPath> = match op {
            Op::MovePrim { from, to, .. } if from == to => return Ok(()),
            Op::MovePrim { from, to, .. } => vec![from, to],
            // An `over` with no type changes nothing by itself; it only makes
            // room for the edits that follow (which are checked).
            Op::CreatePrim {
                specifier: Specifier::Over,
                prim_type: None,
                ..
            } => return Ok(()),
            other => vec![other.path()],
        };
        for path in paths {
            let Some(layer) = self.stage.layer_of(path) else {
                continue;
            };
            let locked_now = self.stage.is_layer_locked(&layer);
            let locked_at_start = *self
                .locked_at_start
                .entry(layer.clone())
                .or_insert(locked_now);
            if !(locked_at_start && locked_now) {
                continue;
            }
            let switch_edit = path == &layer
                && match op {
                    Op::SetValue {
                        attr,
                        value:
                            Some(
                                crate::Value::Bool(_)
                                | crate::Value::Enum(_)
                                | crate::Value::Int(_),
                            ),
                        ..
                    } => editable_on_locked_layer(attr),
                    Op::SetValue { attr, .. }
                    | Op::SetAttr { attr, .. }
                    | Op::SetKeyframe { attr, .. }
                    | Op::RemoveKeyframe { attr, .. }
                    | Op::SetExpression { attr, .. } => attr == "locked",
                    _ => false,
                };
            if !switch_edit {
                let name = self
                    .stage
                    .prim(&layer)
                    .and_then(|v| v.value("name").and_then(|n| n.as_str().map(str::to_owned)))
                    .unwrap_or_else(|| layer.name().to_owned());
                return Err(ModelError::LayerLocked { layer, name });
            }
        }
        // A layer made in this transaction (new, pasted, duplicated, undone
        // delete) was not locked when it started, even if it arrives locked.
        if let Op::CreatePrim { path, .. } | Op::RestorePrim { path, .. } = op {
            self.locked_at_start.insert(path.clone(), false);
        }
        Ok(())
    }

    /// Apply an op to a specific sublayer.
    pub fn apply_to(&mut self, sublayer: &SublayerId, mut op: Op) -> Result<()> {
        self.check_write(sublayer)?;
        // (That there is nothing is said over what is below: elsewhere there is none.)
        if let Op::SetAttr { path, attr, spec } = &mut op
            && spec.as_ref().is_some_and(AttrSpec::is_nothing)
            && !sublayer.is_agent_proposal()
            && self.said_below(sublayer, path, attr).is_none()
        {
            *spec = None;
        }
        self.check_locks(&op)?;
        if let Op::CreatePrim { path, .. } | Op::RestorePrim { path, .. } = &op
            && self.stage.has_prim(path)
        {
            self.existed.push(path.clone());
        }
        let of = match &op {
            Op::DeletePrim { path } => Some(path),
            Op::SetAttr { path, .. } => Some(path),
            op => edited_attr(op).map(|(path, _)| path),
        };
        let of = of.filter(|_| self.stage.stack.len() > 1);
        let about = of.and_then(|path| self.stage.made_elsewhere(sublayer, path));
        let layer = self
            .stage
            .sublayers
            .get_mut(sublayer)
            .ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        let (mut revert, changes) = layer.apply_edit(&op, Some(self.author))?;
        revert.about = about;
        self.stage.note_change(&changes);
        let whole = match &op {
            Op::SetValue { path, attr, .. }
            | Op::SetExpression { path, attr, .. }
            | Op::SetKeyframe { path, attr, .. }
            | Op::RemoveKeyframe { path, attr, .. }
            | Op::SetAttr { path, attr, .. } => {
                Some((sublayer.clone(), path.clone(), attr.clone()))
            }
            _ => {
                self.restored_whole.clear();
                None
            }
        };
        // (A script that sets 400 keyframes had the 399 states between them, each with all
        // keyframes, in its undo step.)
        match whole.as_ref().and_then(|w| self.restored_whole.get(w)) {
            Some(at) => self.inverse[*at].1.takes_in(revert),
            None => {
                if let Some(whole) = whole.filter(|_| matches!(op, Op::SetAttr { .. })) {
                    self.restored_whole.insert(whole, self.inverse.len());
                }
                self.inverse.push((sublayer.clone(), revert));
            }
        }
        self.changes.extend(changes);
        if !self.touched.contains(sublayer) {
            self.touched.push(sublayer.clone());
        }
        if let Op::CreatePrim { path, .. } = &op
            && sublayer == &self.target
            && !self.restoring
            && !self.existed.contains(path)
        {
            self.number_made(path)?;
        }
        Ok(())
    }

    /// A layer or project item just made here gets its AE id at once, as in
    /// AE: what a script reads of it in the same step stays its id.
    /// ([`Transaction::number_new`] still settles copies when the step ends.)
    fn number_made(&mut self, path: &PrimPath) -> Result<()> {
        let stage = &*self.stage;
        let Some(view) = stage.prim(path) else {
            return Ok(());
        };
        if !stage.numbered(path, &view) || view.value(AE_ID).is_some() {
            return Ok(());
        }
        let id = match self.next_ae_id {
            Some(id) => id,
            None => stage.ask_ids(Ids::last) + 1,
        };
        self.next_ae_id = Some(id + 1);
        self.apply(Op::SetValue {
            path: path.clone(),
            attr: AE_ID.into(),
            value: Some(Value::Int(id)),
        })
    }

    /// A transfer may also change the weakest occurrence of a name when
    /// both sides already have a spec (for example after taking over an attr).
    pub(crate) fn preserve_position(&mut self, sublayer: &SublayerId, path: &PrimPath) {
        self.transfers.remember(self.stage, sublayer, path);
    }

    /// Make sure `sublayer` has a spec at `path`, creating `over` specs for it and any
    /// missing ancestors (USD `CreatePrimInLayer`).
    pub fn ensure_spec_in(&mut self, sublayer: &SublayerId, path: &PrimPath) -> Result<()> {
        if path.is_root() {
            return Ok(());
        }
        let layer = self
            .stage
            .sublayer(sublayer)
            .ok_or_else(|| ModelError::UnknownSublayer(sublayer.clone()))?;
        if layer.has_spec(path) {
            return Ok(());
        }
        let mut missing: Vec<PrimPath> = std::iter::once(path.clone())
            .chain(path.ancestors().filter(|p| !p.is_root()))
            .take_while(|p| !layer.has_spec(p))
            .collect();
        missing.reverse();
        for p in missing {
            if self.stage.has_prim(&p) {
                self.preserve_position(sublayer, &p);
            }
            self.apply_to(
                sublayer,
                Op::CreatePrim {
                    path: p,
                    specifier: Specifier::Over,
                    prim_type: None,
                    index: None,
                },
            )?;
        }
        Ok(())
    }

    /// [`Transaction::ensure_spec_in`] for the target sublayer.
    pub fn ensure_spec(&mut self, path: &PrimPath) -> Result<()> {
        let target = self.target.clone();
        self.ensure_spec_in(&target, path)
    }

    /// Add a sublayer to the stack. Not undoable (layer stack edits are not part of
    /// any sublayer); the stack change is emitted as a separate event.
    pub fn create_sublayer(&mut self, id: SublayerId, index: usize) -> Result<()> {
        self.check_write(&id)?;
        if self.stage.previewing {
            // A sublayer is a document: a preview makes none.
            return Err(ModelError::WriteDenied(id));
        }
        self.memo.clear();
        self.stage.create_sublayer(id, index).map(|_| ())
    }

    /// Change the stage's edit target (session state, not undoable).
    pub fn set_edit_target(&mut self, id: &SublayerId) -> Result<()> {
        self.check_write(id)?;
        self.memo.clear();
        self.stage.set_edit_target(id)?;
        self.target = id.clone();
        Ok(())
    }
}

/// What `says`, about `attr` of `path`, is when what it goes by is called `new`
/// instead of `old`; `None`: it does not go by that.
fn gone_by(says: &AttrSpec, path: &PrimPath, attr: &str, (old, new): (&str, &str)) -> Option<Op> {
    let (path, attr) = (path.clone(), attr.to_owned());
    if attr == "name" {
        let named = says.value.as_ref().and_then(Value::as_str);
        let others = named.is_some_and(|n| !n.is_empty() && n != old);
        let value = Some(Value::String(new.to_owned()));
        return (!others).then_some(Op::SetValue { path, attr, value });
    }
    let was = says.expression.as_ref().filter(|e| e.enabled)?;
    let source = rename_literals(&was.source, old, new);
    (source != was.source).then_some(Op::SetExpression {
        path,
        attr,
        expression: Some(Expression {
            source,
            enabled: true,
        }),
    })
}

/// The attribute an op edits (value, keyframes, expression, or the whole
/// opinion). Clearing an opinion (`SetAttr` without a spec) is not editing
/// one: it shows what is below.
fn edited_attr(op: &Op) -> Option<(&PrimPath, &str)> {
    match op {
        Op::SetValue { path, attr, .. }
        | Op::SetKeyframe { path, attr, .. }
        | Op::RemoveKeyframe { path, attr, .. }
        | Op::SetExpression { path, attr, .. }
        | Op::SetAttr {
            path,
            attr,
            spec: Some(_),
        } => Some((path, attr)),
        _ => None,
    }
}
