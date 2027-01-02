//! Whose each part of a sublayer is: which write it is from, and what undo
//! makes of that (`docs/spec/data-model.md`, section 5).
//!
//! Loro numbers every write ([`Write`]) and keeps, for each entry of a map and
//! each node of the tree, the one it is from. An undo step knows the write each
//! of its parts was from before and the one it made ([`Mark`]): it takes a
//! part back only while that is still from the write it made.
//!
//! What undo writes back is not new: it is as good as the write it was from
//! ([`Whose::same`]), here and, by the commit's message, on everybody's
//! computer.

use std::collections::BTreeMap;

use loro::{
    Container, ContainerTrait, IdLp, Lamport, LoroMap, LoroValue, TreeID, ValueOrContainer,
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{
    K_ATTRS, K_EXPR, K_KEYS, K_NAME, K_REFS, K_SPEC, K_TYPE, K_VALUE, META, Revert, Reverted,
    Stays, Sublayer, time_key,
};
use crate::attr::{AttrSpec, Expression, Keyframe};
use crate::error::Result;
use crate::ids::{AuthorId, SublayerId};
use crate::op::Op;
use crate::path::PrimPath;
use crate::prim::Specifier;
use crate::time::Time;
use crate::value::Value;

/// One write: by which client, and its number in the order all see.
pub(crate) type Write = IdLp;

/// How many parts brought back a commit tells the others of (about 45 bytes
/// each). Beyond, they are theirs who undid.
const TOLD: usize = 512;
const K_BACK: &str = "back";
const K_REVIVED: &str = "revived";

/// The writes the parts of something are from.
pub(crate) type Writes = Vec<(Part, Option<Write>)>;

/// What of a prim (or of the sublayer's metadata) is somebody's, each on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Part {
    /// That it is, in what and where among its siblings.
    Place,
    Name,
    Type,
    Specifier,
    References,
    Value,
    Expression,
    Key(Time),
    /// An entry of the metadata, by its key.
    Meta,
}

/// A part a step wrote.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    pub part: Part,
    /// The write it was from before (`None`: it never was).
    pub was: Option<Write>,
    /// The one the step made.
    pub is: Option<Write>,
}

/// No prim: what is in the metadata.
pub(super) const NOWHERE: TreeID = TreeID {
    peer: u64::MAX,
    counter: i32::MAX,
};

/// What a part of an attribute was.
#[derive(Clone, Debug)]
pub(crate) enum Old {
    Value(Option<Value>),
    /// Also how many renames there had been then ([`Whose::names`]): what it names
    /// may be called otherwise when it is put back.
    Expression(Option<Expression>, usize),
    Key(Time, Option<Keyframe>),
}

impl Old {
    /// What `op`, made when there had been `names` renames, makes of `part`.
    pub fn of(op: &Op, part: Part, names: usize) -> Option<Old> {
        Some(match (op, part) {
            (Op::SetValue { value, .. }, Part::Value) => Old::Value(value.clone()),
            (Op::SetExpression { expression, .. }, Part::Expression) => {
                Old::Expression(expression.clone(), names)
            }
            (Op::SetKeyframe { keyframe, .. }, Part::Key(at)) => {
                Old::Key(at, Some(keyframe.clone()))
            }
            (Op::RemoveKeyframe { .. }, Part::Key(at)) => Old::Key(at, None),
            (Op::SetAttr { spec, .. }, part) => {
                let spec = spec.as_ref();
                match part {
                    Part::Value => Old::Value(spec.and_then(|s| s.value.clone())),
                    Part::Expression => {
                        Old::Expression(spec.and_then(|s| s.expression.clone()), names)
                    }
                    Part::Key(at) => Old::Key(at, spec.and_then(|s| s.keyframes.get(&at).cloned())),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    fn part(&self) -> Part {
        match self {
            Old::Value(_) => Part::Value,
            Old::Expression(..) => Part::Expression,
            Old::Key(at, _) => Part::Key(*at),
        }
    }

    /// That there is nothing.
    fn none(part: Part) -> Option<Self> {
        match part {
            Part::Value => Some(Old::Value(None)),
            Part::Expression => Some(Old::Expression(None, 0)),
            Part::Key(at) => Some(Old::Key(at, None)),
            _ => None,
        }
    }

    /// It says that there is something.
    fn is_there(&self) -> bool {
        match self {
            Old::Value(value) => value.is_some(),
            Old::Expression(expression, _) => expression.is_some(),
            Old::Key(_, key) => key.is_some(),
        }
    }

    pub fn put(self, spec: &mut AttrSpec) {
        match self {
            Old::Value(value) => spec.value = value,
            Old::Expression(expression, _) => spec.expression = expression,
            Old::Key(at, Some(key)) => _ = spec.keyframes.insert(at, key),
            Old::Key(at, None) => _ = spec.keyframes.remove(&at),
        }
    }
}

/// The write another is as good as, and how.
type Same = (Option<Write>, How);

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// An undo put back what was, or a redo did it again.
    Back,
    /// An agent's sublayer has a copy of what is said below it: nobody's, over
    /// that write ([`Sublayer::copy_in`]).
    Copied,
}

/// Where [`Reader::follow`] stops.
#[derive(Clone, Copy, PartialEq)]
enum Until {
    /// At whose it is.
    Whose,
    /// Under what was only copied.
    Under,
    /// Right under the first copy, whatever that is.
    Copy,
}

/// What a sublayer knows about whose what is, beyond the document.
#[derive(Default)]
pub(crate) struct Whose {
    /// Writes of undo and redo (and others that change nothing of whose a part
    /// is), and the ones they are as good as.
    same: FxHashMap<Write, Same>,
    /// Those not yet told the others.
    fresh: BTreeMap<Lamport, Same>,
    /// The moves among them that brought a deleted prim back.
    revived: Vec<Lamport>,
    /// The last write there is; `None`: to be looked up.
    pub until: Option<Lamport>,
    /// Nodes of an empty `over` that is gone, and the ones about the same prim now.
    stands: FxHashMap<TreeID, TreeID>,
    /// The writes of undone steps nobody can do again any more, and what was
    /// there before each: they do not count for good ([`Strand`]).
    dead: FxHashMap<Order, (Option<Write>, Option<Old>)>,
    /// What writes wrote that no step says any more, but that may show again.
    kept: FxHashMap<(TreeID, Part, Order), Wrote>,
    /// How many renames there have been ([`crate::crossed`]).
    pub names: usize,
}

/// What a write wrote, and that or one that is as good.
type Wrote = (Option<Write>, Old);

/// The place of a write in the order they were made; `(0, 0)`: before all.
type Order = (Lamport, u64);

/// What the steps of everybody in this program wrote to one part of one
/// attribute. They are undone and done again in any order, and what there is then
/// is what there would be, had the undone ones never been.
#[derive(Default)]
pub(crate) struct Strand {
    /// In the order they were made: whether they count now. Also what was there
    /// before a step and is of none (of somebody elsewhere, or before all).
    steps: BTreeMap<Order, bool>,
    /// What each wrote, and a write that is as good.
    wrote: FxHashMap<Order, Wrote>,
    before: Vec<Order>,
    /// The last write of the step that is undone or done again now.
    own: Order,
}

/// The strands of what a step wrote, by the prim, the attribute and the part.
pub(crate) type Strands = FxHashMap<TreeID, Vec<(String, FxHashMap<Part, Strand>)>>;

/// How an edit of a step is taken back or done again among those of others.
#[derive(Clone, Copy)]
pub(crate) struct Turn<'a> {
    /// It is done again.
    pub live: bool,
    pub stays: &'a Stays,
    /// `None`: nobody else has a step on any of it, and this is the author's last.
    pub strands: Option<&'a Strands>,
    /// Parts, not said in this sublayer now, of which somebody has said more
    /// since in a weaker one: what is put back is not to hide that. And who.
    pub newer: &'a [Part],
    pub newer_by: Option<&'a AuthorId>,
    /// Parts that were an agent's until the step took them over, and that did not
    /// go back to its sublayer: they stay here.
    pub stay: &'a [Part],
}

impl<'a> Turn<'a> {
    fn strand(&self, id: TreeID, attr: &str, part: Part) -> Option<&'a Strand> {
        let mut attrs = self.strands?.get(&id).into_iter().flatten();
        attrs.find(|(name, _)| name == attr)?.1.get(&part)
    }
}

/// What undo, or redo, does about a part.
enum Aim {
    /// It puts this there, as good as that write.
    Put(Old, Option<Write>),
    /// Something else is there, by whom, or (`None`) nothing to tell about.
    Left(Option<Option<AuthorId>>),
}

fn by_agent(reader: &mut Reader<'_>, write: Option<Write>) -> bool {
    let write = reader.whose(write);
    let by = write.and_then(|write| reader.author(write));
    by.is_some_and(|by| by.is_agent())
}

fn order(write: Option<Write>) -> Order {
    write.map_or((0, 0), |w| (w.lamport, w.peer))
}

impl Strand {
    /// Whether `write` is of one of the steps, or was there before them.
    fn knows(&self, write: Option<Write>) -> bool {
        write.is_none() || self.steps.contains_key(&order(write))
    }

    /// The last that counts.
    fn last(&self) -> Order {
        let last = self.steps.iter().rev().find(|(_, live)| **live);
        last.map_or((0, 0), |(write, _)| *write)
    }
}

impl Whose {
    /// `write` is as good as `old`, here only: nobody else has a step on that.
    pub fn is_as(&mut self, write: Option<Write>, old: Option<Write>) {
        if let Some(write) = write.filter(|w| Some(*w) != old) {
            self.same.insert(write, (old, How::Back));
        }
    }

    /// `write` is as good as `old`.
    pub fn bring(&mut self, write: Option<Write>, old: Option<Write>) {
        if let Some(write) = write.filter(|w| Some(*w) != old) {
            self.same.insert(write, (old, How::Back));
            self.fresh.insert(write.lamport, (old, How::Back));
        }
    }

    /// `write` only copied what is said below, over `was`.
    pub fn copied(&mut self, write: Option<Write>, was: Option<Write>) {
        if let Some(write) = write {
            self.same.insert(write, (was, How::Copied));
            self.fresh.insert(write.lamport, (was, How::Copied));
        }
    }

    /// `message` of a commit without what that brought back.
    pub fn plain(message: &str) -> String {
        let mut message: serde_json::Value = serde_json::from_str(message).unwrap_or_default();
        if let Some(says) = message.as_object_mut() {
            says.remove(K_BACK);
            says.remove(K_REVIVED);
        }
        message.to_string()
    }

    /// `message` of a commit, with what it brings back; `me`: of others' only.
    pub fn told(&mut self, message: &str, me: Option<u64>) -> Option<String> {
        if self.fresh.is_empty() && self.revived.is_empty() {
            return None;
        }
        let mut fresh = std::mem::take(&mut self.fresh);
        let revived = std::mem::take(&mut self.revived);
        if let Some(me) = me {
            fresh.retain(|_, (old, _)| old.is_some_and(|w| w.peer != me));
        }
        if fresh.len() > TOLD {
            fresh.clear();
        }
        if fresh.is_empty() && revived.is_empty() {
            return None;
        }
        // (Into the object `message` is, without reading it.)
        let mut told = message.strip_suffix('}')?.to_owned();
        let back = fresh.into_iter().map(|(at, (old, how))| {
            let old = old.unwrap_or(IdLp::new(0, 0));
            let how = match how {
                How::Back => "",
                How::Copied => ",1",
            };
            format!("[{at},{},{}{how}]", old.peer, old.lamport)
        });
        let back: Vec<String> = back.collect();
        told += &format!(",\"{K_BACK}\":[{}]", back.join(","));
        if !revived.is_empty() {
            let revived: Vec<String> = revived.iter().map(u32::to_string).collect();
            told += &format!(",\"{K_REVIVED}\":[{}]", revived.join(","));
        }
        told.push('}');
        Some(told)
    }

    /// `write` brought back a deleted prim, put there by `old`.
    pub fn revive(&mut self, write: Option<Write>, old: Option<Write>) {
        self.bring(write, old);
        self.revived.extend(write.map(|w| w.lamport));
    }

    pub fn forget(&mut self) {
        self.stands.clear();
        self.dead.clear();
        self.kept.clear();
    }

    /// `other` is about what the deleted `id` was about.
    pub fn stand_for(&mut self, id: TreeID, other: TreeID) {
        self.stands.insert(id, other);
    }

    fn stands_for(&self, id: TreeID) -> Option<TreeID> {
        self.stands.get(&id).copied()
    }

    /// Whether `other` stands for a deleted node.
    pub fn stands(&self, other: TreeID) -> bool {
        self.stands.values().any(|id| *id == other)
    }
}

/// A commit, as far as it tells whose what is.
struct Commit {
    peer: u64,
    lamports: std::ops::Range<Lamport>,
    by: Option<AuthorId>,
    back: FxHashMap<Lamport, Same>,
}

/// Reads whose writes are; mostly many of one commit after another.
pub(crate) struct Reader<'l> {
    layer: &'l Sublayer,
    last: Option<Commit>,
}

impl<'l> Reader<'l> {
    pub fn new(layer: &'l Sublayer) -> Self {
        Reader { layer, last: None }
    }

    /// The commit of `write`; `None` of the one that is being made.
    fn commit(&mut self, write: Write) -> Option<&Commit> {
        let has = |c: &Commit| c.peer == write.peer && c.lamports.contains(&write.lamport);
        if !self.last.as_ref().is_some_and(has) {
            let change = self.layer.doc.inner().get_change_of(write)?;
            let message = change.message.as_deref().unwrap_or_default();
            let message: serde_json::Value = serde_json::from_str(message).unwrap_or_default();
            let back = message[K_BACK].as_array().into_iter().flatten();
            let back = back.filter_map(|one| {
                let number = |i: usize| one[i].as_u64();
                let lamport = |i: usize| u32::try_from(number(i)?).ok();
                let old = IdLp::new(number(1)?, lamport(2)?);
                let old = (old.peer != 0).then_some(old);
                let how = match number(3) {
                    Some(1) => How::Copied,
                    _ => How::Back,
                };
                Some((lamport(0)?, (old, how)))
            });
            self.last = Some(Commit {
                peer: write.peer,
                lamports: change.lamport..change.lamport + change.len as Lamport,
                by: message["author"]
                    .as_str()
                    .and_then(|a| AuthorId::new(a).ok()),
                back: back.collect(),
            });
        }
        self.last.as_ref()
    }

    /// The write `write` is as good as.
    pub fn whose(&mut self, write: Option<Write>) -> Option<Write> {
        self.follow(write, Until::Whose)
    }

    /// [`Self::whose`], also under what was only copied: nobody has said
    /// anything over that.
    pub fn under(&mut self, write: Option<Write>) -> Option<Write> {
        self.follow(write, Until::Under)
    }

    fn follow(&mut self, write: Option<Write>, until: Until) -> Option<Write> {
        let mut write = write?;
        // (Each is as good as an earlier one; the bound is against a damaged file.)
        for _ in 0..1000 {
            let same = match self.layer.whose.same.get(&write) {
                Some(same) => *same,
                None if write.peer == self.layer.doc.peer_id() => break,
                None => match self.commit(write).and_then(|c| c.back.get(&write.lamport)) {
                    Some(same) => *same,
                    None => break,
                },
            };
            match same.1 {
                How::Copied if until == Until::Copy => return same.0,
                How::Copied if until != Until::Under => return None,
                _ => {}
            }
            write = same.0?;
        }
        Some(write)
    }

    /// Who made `write`; `None` if it says nobody.
    pub fn author(&mut self, write: Write) -> Option<AuthorId> {
        self.commit(write)?.by.clone()
    }

    /// [`Self::theirs`] of what was written after `since`. (What was there
    /// before and was put back since is from before.)
    fn theirs_since(
        &mut self,
        write: Option<Write>,
        me: &AuthorId,
        since: Lamport,
    ) -> Option<Option<AuthorId>> {
        let from = self.whose(write.filter(|w| w.lamport > since))?;
        self.theirs(write.filter(|_| from.lamport > since), me)
    }

    /// Whether `write` is somebody's who is not `me`, and whose. What BAE notes
    /// by itself is nobody's.
    pub fn theirs(&mut self, write: Option<Write>, me: &AuthorId) -> Option<Option<AuthorId>> {
        let write = self.whose(write)?;
        // (By one of the same name elsewhere, it is another's.)
        let here = write.peer == self.layer.doc.peer_id();
        let Some(commit) = self.commit(write) else {
            // A received baseline can keep a write but prune its commit.
            // A pending local write still has no commit either.
            return (!here && self.layer.doc.is_shallow()).then_some(None);
        };
        let by = &commit.by;
        let ours = |by: &AuthorId| here && by == me || is_books(by);
        let ours = by.as_ref().is_some_and(ours);
        (!ours).then(|| by.clone())
    }
}

/// Of what BAE notes by itself.
pub(crate) fn is_books(by: &AuthorId) -> bool {
    by.as_str() == AuthorId::system().as_str()
}

fn map_in(map: &LoroMap, key: &str) -> Option<LoroMap> {
    match map.get(key)? {
        ValueOrContainer::Container(Container::Map(map)) => Some(map),
        _ => None,
    }
}

/// Sets the entry of `map` and notes the write that makes.
pub(super) fn marked(
    marks: &mut Vec<Mark>,
    map: &LoroMap,
    (key, part): (&str, Part),
    value: Option<impl Into<LoroValue>>,
) -> Result<()> {
    let wrote = map.to_handler();
    let wrote = wrote.set_marked(key, value.map(Into::into), false)?;
    marks.extend(wrote.map(|(was, is)| Mark {
        part,
        was,
        is: Some(is),
    }));
    Ok(())
}

impl Sublayer {
    /// The map and the key of `part` of the prim `id`; `attr`: which attribute,
    /// or the key of the metadata.
    fn entry(&self, id: TreeID, attr: &str, part: Part) -> Option<(LoroMap, String)> {
        let key = match part {
            Part::Place => return None,
            Part::Meta => return Some((self.doc.get_map(META), attr.to_owned())),
            Part::Name => K_NAME,
            Part::Type => K_TYPE,
            Part::Specifier => K_SPEC,
            Part::References => K_REFS,
            Part::Value => K_VALUE,
            Part::Expression => K_EXPR,
            Part::Key(_) => K_KEYS,
        };
        let meta = self.tree.get_meta(id).ok()?;
        let of_attr = matches!(part, Part::Value | Part::Expression | Part::Key(_));
        if !of_attr {
            return Some((meta, key.to_owned()));
        }
        let attr = map_in(&map_in(&meta, K_ATTRS)?, attr)?;
        match part {
            Part::Key(at) => Some((map_in(&attr, K_KEYS)?, time_key(at))),
            _ => Some((attr, key.to_owned())),
        }
    }

    /// The write `part` is from now.
    pub(super) fn last_write(&self, id: TreeID, attr: &str, part: Part) -> Option<Write> {
        if part == Part::Place {
            return self.last_move(id);
        }
        let (map, key) = self.entry(id, attr, part)?;
        map.to_handler().get_last_write(&key)
    }

    /// The write that put the prim where it is (or away).
    pub(super) fn last_move(&self, id: TreeID) -> Option<Write> {
        self.tree.to_handler().get_last_move_idlp(&id)
    }

    /// The attribute in an agent's sublayer as it is to be over `below`, what is
    /// said of it in the weaker ones now: an agent that changes a part of it
    /// begins with a copy of all of it, and what is only copied follows that. If
    /// nothing else is said here, nothing is; if an agent has taken all of it
    /// away, that there is nothing ([`AttrSpec::nothing`]). `None`: it is so.
    pub(crate) fn refitted(
        &self,
        path: &PrimPath,
        attr: &str,
        below: Option<&AttrSpec>,
    ) -> Option<Option<AttrSpec>> {
        let id = *self.by_path.get(path)?;
        let is = self.attr(path, attr);
        // (That there is nothing is said anew, if it is so.)
        let mut now = is.cloned().unwrap_or_default();
        if now.has_nothing() {
            now.expression = None;
        }
        let gone = self.removals(id, attr);
        let mut reader = Reader::new(self);
        let mut own = |part: Part, there: bool| match there {
            true => reader.whose(self.last_write(id, attr, part)).is_some(),
            false => gone.contains(&part),
        };
        let below = below.filter(|b| !b.is_nothing());
        let mut fit = below.cloned().unwrap_or_default();
        let mut says = false;
        if own(Part::Value, now.value.is_some()) {
            fit.value = now.value.clone();
            says = true;
        }
        if own(Part::Expression, now.expression.is_some()) {
            fit.expression = now.expression.clone();
            says = true;
        }
        let times = fit.keyframes.keys().chain(now.keyframes.keys());
        let mut times: std::collections::BTreeSet<Time> = times.copied().collect();
        // (Also those taken away here that there are not below, for now.)
        times.extend(gone.iter().filter_map(|part| match part {
            Part::Key(time) => Some(*time),
            _ => None,
        }));
        for time in times {
            let key = now.keyframes.get(&time);
            if own(Part::Key(time), key.is_some()) {
                Old::Key(time, key.cloned()).put(&mut fit);
                says = true;
            }
        }
        if !says {
            return is.map(|_| None);
        }
        if fit.is_empty() {
            fit = AttrSpec::nothing();
        }
        (is != Some(&fit)).then_some(Some(fit))
    }

    /// The parts of the attribute an agent has taken away here.
    fn removals(&self, id: TreeID, attr: &str) -> Vec<Part> {
        let mut parts = Vec::new();
        let keys = self.entry(id, attr, Part::Key(Time(0)));
        let keys = keys.into_iter().flat_map(|(map, _)| {
            let writes = map.to_handler().last_writes().into_iter();
            let gone = writes.filter(|(key, _)| map.get(key).is_none());
            let part = gone.filter_map(|(key, write)| {
                let time = key.parse().ok().map(Time)?;
                Some((Part::Key(time), write))
            });
            part.collect::<Vec<_>>()
        });
        let mut writes: Vec<(Part, Write)> = keys.collect();
        for part in [Part::Value, Part::Expression] {
            let Some((map, key)) = self.entry(id, attr, part) else {
                continue;
            };
            let write = map.to_handler().get_last_write(&key);
            let there = match part {
                // (That there is nothing is said for what was taken away.)
                Part::Expression if self.says_nothing_of(id, attr) => {
                    let write = self.over_what(write);
                    writes.extend(write.map(|w| (part, w)));
                    continue;
                }
                _ => map.get(&key).is_some(),
            };
            writes.extend(write.filter(|_| !there).map(|w| (part, w)));
        }
        let mut reader = Reader::new(self);
        for (part, write) in writes {
            let by = reader.whose(Some(write)).and_then(|w| reader.author(w));
            if by.is_some_and(|by| by.is_agent()) {
                parts.push(part);
            }
        }
        parts
    }

    pub(super) fn says_nothing_of(&self, id: TreeID, attr: &str) -> bool {
        let spec = self.nodes.get(&id).map(|node| &node.spec);
        let attr = spec.and_then(|spec| spec.attrs.get(attr));
        attr.is_some_and(AttrSpec::has_nothing)
    }

    /// What was there before the copy that `write` is, or is as good as.
    pub(super) fn over_what(&self, write: Option<Write>) -> Option<Write> {
        Reader::new(self).follow(write, Until::Copy)
    }

    /// Takes away the attribute in an agent's sublayer for good: also what the
    /// agent had taken away of it does not count any more. By a person
    /// (`person`), whose step that is of then, or because there is nothing below
    /// it to take away.
    pub(super) fn forget_removals(
        &mut self,
        path: &PrimPath,
        attr: &str,
        person: bool,
    ) -> Result<Vec<Mark>> {
        let Some(id) = self.by_path.get(path).copied() else {
            return Ok(Vec::new());
        };
        let mut marks = Vec::new();
        for part in self.removals(id, attr) {
            let was = self.last_write(id, attr, part);
            let was = match part {
                Part::Expression if self.says_nothing_of(id, attr) => self.over_what(was),
                _ => was,
            };
            if let Some(none) = Old::none(part) {
                self.keep(id, was, none);
            }
            let is = self.write_again(id, attr, part)?;
            if !person {
                self.whose.copied(is, was);
            }
            marks.push(Mark { part, was, is });
        }
        Ok(marks)
    }

    /// [`Self::forget_removals`]: there is nothing below any of it.
    pub(crate) fn forget_taken(&mut self, path: &PrimPath, attr: &str) -> Result<()> {
        self.forget_removals(path, attr, false).map(|_| ())
    }

    /// The parts `left` would have put something back of.
    pub(crate) fn unreturned(&self, left: &Revert) -> Vec<Part> {
        let Some((_, _, op, marks)) = self.spots(left).filter(|_| !left.again) else {
            return Vec::new();
        };
        let there = |m: &&Mark| left.old(op, m.part).is_some_and(|old| old.is_there());
        marks.iter().filter(there).map(|m| m.part).collect()
    }

    /// The parts `revert` writes.
    pub(crate) fn parts(&self, revert: &Revert) -> Vec<Part> {
        revert.marks.iter().map(|mark| mark.part).collect()
    }

    /// Those of `parts` of which nothing is said here now but by a copy.
    pub(crate) fn unsaid(&self, path: &PrimPath, attr: &str, parts: &mut Vec<Part>) {
        let Some(id) = self.by_path.get(path) else {
            return;
        };
        let mut reader = Reader::new(self);
        parts.retain(|part| {
            let there = self.entry(*id, attr, *part);
            let there = there.is_some_and(|(map, key)| map.get(&key).is_some());
            !there || reader.whose(self.last_write(*id, attr, *part)).is_none()
        });
    }

    /// Who of others than `me` has said something about the attribute (`part`:
    /// about that part of it) since
    /// `since`.
    pub(crate) fn others_opinion(
        &self,
        path: &PrimPath,
        (attr, part): (&str, Option<Part>),
        me: &AuthorId,
        since: Lamport,
    ) -> Option<Option<AuthorId>> {
        let writes = match (part, self.by_path.get(path)) {
            (Some(part), Some(id)) => vec![(part, self.last_write(*id, attr, part))],
            _ => {
                let (path, attr, spec) = (path.clone(), attr.to_owned(), None);
                self.writes_of(&Op::SetAttr { path, attr, spec })
            }
        };
        let mut reader = Reader::new(self);
        let mut new = writes.into_iter().filter_map(|(_, write)| write);
        new.find_map(|write| reader.theirs_since(Some(write), me, since))
    }

    /// [`Self::latest`] of a sublayer whose steps are all told ([`Self::commit`]).
    pub(crate) fn until(&mut self) -> Lamport {
        match self.whose.until {
            Some(until) => until,
            None => *self.whose.until.insert(self.latest()),
        }
    }

    /// The last write there is.
    pub(crate) fn latest(&self) -> Lamport {
        let ids = self.doc.oplog_frontiers();
        let of = |id: loro::ID| {
            let change = self.doc.get_change(id)?;
            Some(change.lamport + (id.counter - change.id.counter) as Lamport)
        };
        ids.iter().filter_map(of).max().unwrap_or(0)
    }

    /// Writes `part` once more as it is: Loro does nothing for a value that is
    /// there, but whose it is has changed. The write that made.
    pub(super) fn write_again(&self, id: TreeID, attr: &str, part: Part) -> Result<Option<Write>> {
        let Some((map, key)) = self.entry(id, attr, part) else {
            return Ok(None);
        };
        let value = match map.get(&key) {
            Some(ValueOrContainer::Value(value)) => Some(value),
            Some(_) => return Ok(None),
            None => None,
        };
        let wrote = map.to_handler().set_marked(&key, value, true)?;
        Ok(wrote.map(|(_, is)| is))
    }

    /// Siblings Loro gives new positions when something is put at `at`: it
    /// cannot go between two of the same one. That is nobody's move.
    pub(super) fn crowded(
        &self,
        parent: loro::TreeParentId,
        at: usize,
        moving: Option<TreeID>,
    ) -> Vec<(TreeID, Option<Write>)> {
        let others = self
            .child_ids(parent)
            .iter()
            .filter(|id| Some(**id) != moving);
        let mut others = others.skip(at.saturating_sub(1)).copied();
        let position = |id: TreeID| self.tree.fractional_index(id);
        if at == 0 {
            return Vec::new();
        }
        let Some(left) = others.next().and_then(position) else {
            return Vec::new();
        };
        others
            .take_while(|id| position(*id).as_ref() == Some(&left))
            .map(|id| (id, self.last_move(id)))
            .collect()
    }

    /// Those of [`Self::crowded`] that have another position now are where they were.
    pub(super) fn uncrowd(&mut self, before: Vec<(TreeID, Option<Write>)>) {
        for (id, was) in before {
            self.whose.bring(self.last_move(id), was);
        }
    }

    /// Who of others than `me` has, after `since`, made, changed or put
    /// something in the prim `top` (`removals`: or removed), not counting the
    /// prims `except`.
    pub(crate) fn others_work(
        &self,
        top: TreeID,
        me: &AuthorId,
        since: Lamport,
        except: &FxHashSet<TreeID>,
        removals: bool,
    ) -> Option<Option<AuthorId>> {
        let mut reader = Reader::new(self);
        let mut within = vec![top];
        while let Some(id) = within.pop() {
            if id != top && except.contains(&id) {
                continue;
            }
            within.extend_from_slice(self.child_ids(loro::TreeParentId::Node(id)));
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let made = node.spec.specifier == Specifier::Def;
            let place = self.last_move(id);
            let place = place.filter(|_| made);
            if let Some(by) = reader.theirs_since(place, me, since) {
                return Some(by);
            }
            let Ok(meta) = self.tree.get_meta(id) else {
                continue;
            };
            let mut theirs = |map: &LoroMap, skip: &str| {
                let mut writes = map.to_handler().last_writes().into_iter();
                writes.find_map(|(key, write)| {
                    let counts = write.lamport > since
                        && *key != *skip
                        && (removals || map.get(&key).is_some());
                    let theirs = || reader.theirs_since(Some(write), me, since);
                    counts.then(theirs).flatten()
                })
            };
            if made && let Some(by) = theirs(&meta, K_ATTRS) {
                return Some(by);
            }
            let Some(attrs) = map_in(&meta, K_ATTRS) else {
                continue;
            };
            for attr in attrs.keys() {
                let Some(attr) = map_in(&attrs, &attr) else {
                    continue;
                };
                let keys = map_in(&attr, K_KEYS);
                let by = theirs(&attr, K_KEYS).or_else(|| theirs(&keys?, ""));
                if by.is_some() {
                    return by;
                }
            }
        }
        None
    }

    /// The prims `top` and what is in it go by (a layer's parent, source, matte ...).
    pub(crate) fn refers_to(&self, top: TreeID) -> Vec<PrimPath> {
        let within = self.subtree_ids(top).into_iter();
        let nodes = within.filter_map(|id| self.nodes.get(&id));
        let mut all = Vec::new();
        for node in nodes {
            for (_, spec) in &node.spec.attrs {
                if let Some(Value::PrimRef(of)) = &spec.value {
                    all.push(of.clone());
                }
            }
            let references = node.spec.references.iter();
            all.extend(
                references
                    .filter(|r| r.project.is_none())
                    .map(|r| r.prim.clone()),
            );
        }
        all
    }

    /// Which of `prims` something of others than `me`, not in it, goes by
    /// ([`Self::refers_to`]) since `since`, and whose that is. One goes by a path:
    /// when two make the same name at once, theirs may be of the other prim.
    pub(crate) fn others_use(
        &self,
        prims: &FxHashMap<PrimPath, (&SublayerId, TreeID)>,
        me: &AuthorId,
        since: Lamport,
    ) -> Vec<(PrimPath, Option<AuthorId>)> {
        let mut reader = Reader::new(self);
        let mut used = Vec::new();
        for (id, node) in &self.nodes {
            let mut uses = |of: &PrimPath, attr: &str, part: Part| {
                let of = of.self_and_ancestors().find_map(|p| prims.get_key_value(p));
                let of = of.filter(|(of, _)| !of.is_prefix_of(&node.path));
                let Some((of, (layer, made))) = of else {
                    return;
                };
                let write = self.last_write(*id, attr, part);
                let Some(by) = reader.theirs_since(write, me, since) else {
                    return;
                };
                let write = reader.whose(write);
                if **layer != self.id || write.is_some_and(|w| self.knew(w, *made)) {
                    used.push((of.clone(), by));
                }
            };
            for (attr, spec) in &node.spec.attrs {
                if let Some(Value::PrimRef(of)) = &spec.value {
                    uses(of, attr, Part::Value);
                }
            }
            for of in node.spec.references.iter().filter(|r| r.project.is_none()) {
                uses(&of.prim, "", Part::References);
            }
        }
        used
    }

    /// Whether who made `write` had the prim `made` in the project then.
    fn knew(&self, write: Write, made: TreeID) -> bool {
        let Some(change) = self.doc.inner().get_change_of(write) else {
            return true;
        };
        let before = self.doc.frontiers_to_vv(&change.deps);
        change.id.peer == made.peer || before.is_none_or(|vv| vv.includes_id(made.id()))
    }

    /// Undo steps are gone: nothing about them needs to be known.
    pub(crate) fn forget_steps(&mut self) {
        self.whose.forget();
    }

    /// The node that says what `id` said: itself, or if it is gone the one that
    /// stands for it.
    pub(super) fn now_at(&self, id: TreeID) -> TreeID {
        let mut now = id;
        for _ in 0..1000 {
            if self.nodes.contains_key(&now) {
                return now;
            }
            match self.whose.stands_for(now) {
                Some(other) => now = other,
                None => break,
            }
        }
        id
    }

    /// The spots `revert` is of, by the prims they are about now. (What only follows
    /// a name is as good as what was there: nothing of a step.)
    fn spots<'r>(&self, revert: &'r Revert) -> Option<(TreeID, &'r str, &'r Op, &'r [Mark])> {
        let op = revert.op().filter(|_| !revert.follows)?;
        let attr = attr_of(op).filter(|_| !matches!(op, Op::SetMeta { .. }))?;
        let node = revert.node?;
        let node = self.now_at(node);
        Some((node, attr, op, &revert.marks))
    }

    /// The strands of what `edits`, of one step, wrote, without anything on them.
    pub(crate) fn strands<'r>(&self, edits: impl Iterator<Item = &'r Revert>) -> Strands {
        let mut strands = Strands::default();
        for edit in edits {
            if let Some((node, attr, _, marks)) = self.spots(edit) {
                let attrs = strands.entry(node).or_default();
                let at = attrs.iter().position(|(name, _)| name == attr);
                let at = at.unwrap_or_else(|| {
                    attrs.push((attr.to_owned(), FxHashMap::default()));
                    attrs.len() - 1
                });
                let parts = marks.iter().map(|m| (m.part, Strand::default()));
                attrs[at].1.extend(parts);
            }
        }
        strands
    }

    /// The prim and the attribute `edit` is of, if it is of one; and whether that
    /// is there, and not only another that stands for it.
    pub(crate) fn spot<'r>(&self, edit: &'r Revert) -> Option<(TreeID, &'r str, bool)> {
        let (node, attr, ..) = self.spots(edit)?;
        let there = edit.node == Some(node) && self.nodes.contains_key(&node);
        Some((node, attr, there))
    }

    /// Some steps are undone for good, under others' ([`Whose::dead`]).
    pub(crate) fn has_dead(&self) -> bool {
        !self.whose.dead.is_empty()
    }

    /// Whether `strands` are of the prim `edit` is about now, too.
    pub(crate) fn on(&self, strands: Option<&Strands>, edit: &Revert) -> bool {
        let at = self.spots(edit).map(|(node, ..)| node);
        at.is_none_or(|node| strands.is_some_and(|s| s.contains_key(&node)))
    }

    /// Adds what `edit`, of a step that counts or not (`live`), wrote to the
    /// strands it is on; `own`: it is of the step itself.
    pub(crate) fn onto(&self, strands: &mut Strands, edit: &Revert, live: bool, own: bool) {
        let Some((node, attr, op, marks)) = self.spots(edit) else {
            return;
        };
        let attrs = strands.get_mut(&node).into_iter().flatten();
        let Some((_, parts)) = attrs.into_iter().find(|(name, _)| name == attr) else {
            return;
        };
        let mut reader = Reader::new(self);
        for mark in marks {
            let Some(strand) = parts.get_mut(&mark.part) else {
                continue;
            };
            let was = order(reader.whose(mark.was));
            if let Some(old) = edit.old(op, mark.part) {
                strand.wrote.entry(was).or_insert((mark.was, old));
            }
            let (step, before) = match edit.again {
                true => (was, order(reader.whose(mark.is))),
                false => (order(reader.whose(mark.is)), was),
            };
            if let Some(old) = edit.held(mark.part) {
                let is = order(reader.whose(mark.is));
                strand.wrote.entry(is).or_insert((mark.is, old));
            }
            strand.steps.insert(step, live);
            strand.before.push(before);
            if own {
                strand.own = strand.own.max(step);
            }
        }
    }

    /// What is on `strands` and of no step in this program counts, but for what
    /// is undone for good.
    pub(crate) fn tie(&self, strands: &mut Strands) {
        let mut reader = Reader::new(self);
        let attrs = (strands.iter_mut()).flat_map(|(id, attrs)| attrs.iter_mut().map(|a| (*id, a)));
        let parts = attrs.flat_map(|(id, (_, parts))| parts.iter_mut().map(move |p| (id, p)));
        for (id, (part, strand)) in parts {
            for mut before in std::mem::take(&mut strand.before) {
                for _ in 0..1000 {
                    let Some((under, old)) = self.whose.dead.get(&before) else {
                        break;
                    };
                    before = order(reader.whose(*under));
                    if let Some(old) = old {
                        let old = (*under, old.clone());
                        strand.wrote.entry(before).or_insert(old);
                    }
                }
                strand.steps.entry(before).or_insert(true);
            }
            for step in strand.steps.keys() {
                if let Some(kept) = self.whose.kept.get(&(id, *part, *step)) {
                    strand.wrote.entry(*step).or_insert_with(|| kept.clone());
                }
            }
        }
    }

    /// Nobody can do the step of `edit`, which is undone, again.
    pub(crate) fn bury(&mut self, edit: &Revert) {
        let Some((_, _, op, marks)) = self.spots(edit) else {
            return;
        };
        let mut reader = Reader::new(self);
        let of = |mark: &Mark| {
            let (step, before) = match edit.again {
                true => (mark.was, (mark.is, edit.held(mark.part))),
                false => (mark.is, (mark.was, edit.old(op, mark.part))),
            };
            (order(reader.whose(step)), before)
        };
        let dead: Vec<_> = marks.iter().map(of).collect();
        self.whose.dead.extend(dead);
    }

    /// The prim that `edit` is about, if the `over` that says it is gone; not if
    /// there is nothing to put back.
    pub(crate) fn lost_way(
        &self,
        edit: &Revert,
        live: bool,
    ) -> Option<(TreeID, (SublayerId, TreeID))> {
        let (node, _, op, marks) = self.spots(edit)?;
        let about = edit.about.as_ref()?;
        let old = |m: &Mark| edit.old(op, m.part).is_some_and(|old| old.is_there());
        let puts = live || edit.again || marks.iter().any(old);
        (puts && !self.nodes.contains_key(&node)).then(|| (node, about.clone()))
    }

    /// The `over` of `path` stands for the one that is gone.
    pub(crate) fn find_way(&mut self, gone: TreeID, path: &PrimPath) {
        if let Some(id) = self.by_path.get(path).copied() {
            self.whose.stand_for(gone, id);
        }
    }

    /// What is to be done about the part `mark` of `revert`.
    fn aim(
        &self,
        (revert, op): (&Revert, &Op),
        (id, attr): (TreeID, &str),
        mark: &Mark,
        turn: Turn<'_>,
    ) -> Aim {
        let step = if revert.again { mark.was } else { mark.is };
        let mut reader = Reader::new(self);
        let own = order(reader.whose(step));
        // (What is only copied there is nobody's: it is still as under that.)
        let now = reader.under(self.last_write(id, attr, mark.part));
        let strand = turn.strand(id, attr, mark.part);
        // (Without: the step wrote it again itself, or there is no telling.)
        if turn.strands.is_some() && strand.is_none_or(|strand| own != strand.own) {
            return Aim::Left(None);
        }
        let by = now.and_then(|write| reader.author(write));
        // Never said by a node that stands for another, or noted by BAE itself.
        let free = now.is_none() && self.whose.stands(id) || by.as_ref().is_some_and(is_books);
        let last = strand.map_or(own, Strand::last);
        let there = match (turn.live, strand) {
            (true, Some(strand)) => last == own && (free || strand.knows(now)),
            (true, None) => free || now == reader.under(mark.is),
            (false, _) => free || order(now) == own,
        };
        if !there {
            return Aim::Left(Some(by));
        }
        if turn.stay.contains(&mark.part) {
            return Aim::Left(None);
        }
        let known = match strand {
            Some(strand) => strand.wrote.get(&last).cloned(),
            None => revert.old(op, mark.part).map(|old| (mark.was, old)),
        };
        let none = Old::none(mark.part).filter(|_| last == order(None));
        let known = known.or(none.map(|none| (None, none)));
        let Some((write, old)) = known else {
            return Aim::Left(None);
        };
        // (A copy is made anew.)
        let copy = write.is_some() && reader.whose(write).is_none();
        let says = old.is_there() && !copy || turn.live && by_agent(&mut reader, step);
        if says && turn.newer.contains(&mark.part) {
            return Aim::Left(Some(turn.newer_by.cloned()));
        }
        Aim::Put(old, write)
    }

    /// Notes what `write` wrote, that nothing else may know from now on.
    pub(super) fn keep(&mut self, id: TreeID, write: Option<Write>, old: Old) {
        if let Some(whose) = Reader::new(self).whose(write) {
            let at = (id, old.part(), order(Some(whose)));
            self.whose.kept.entry(at).or_insert((write, old));
        }
    }

    /// What the step of `mark`, which is undone, wrote.
    fn wrote(
        &self,
        mark: &Mark,
        (id, attr): (TreeID, &str),
        turn: Turn<'_>,
    ) -> Option<(Part, Old)> {
        let step = order(Reader::new(self).whose(mark.is));
        let strand = turn.strand(id, attr, mark.part)?;
        let (_, old) = strand.wrote.get(&step)?;
        Some((mark.part, old.clone()))
    }

    /// Puts what is to be there of an attribute after the step of `revert` is
    /// undone, or done again.
    pub(super) fn put_attr(
        &mut self,
        revert: &Revert,
        op: &Op,
        turn: Turn<'_>,
    ) -> Result<Reverted> {
        let id = revert.node.unwrap_or(NOWHERE);
        let attr = attr_of(op).unwrap_or_default().to_owned();
        let Some(path) = self.node_path(id).cloned() else {
            return Ok(Reverted::default());
        };
        let now = self.attr(&path, &attr);
        let mut spec = now.cloned().unwrap_or_default();
        let (mut left, mut told) = (Vec::new(), None);
        let (mut held, mut under, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        let (mut from, mut back, mut last) = (Vec::new(), Vec::new(), None);
        let mut expressions = Vec::new();
        for mark in &revert.marks {
            match self.aim((revert, op), (id, &attr), mark, turn) {
                Aim::Left(by) => {
                    left.push(mark.part);
                    told = told.or(by);
                    if !turn.live && !revert.again {
                        held.extend(self.wrote(mark, (id, &attr), turn));
                    }
                }
                Aim::Put(old, write) => {
                    let part = mark.part;
                    // (What the step does not say any more, if that is not there now.)
                    let whose = |write| Reader::new(self).whose(write);
                    let now = self.last_write(id, &attr, part);
                    match turn.live {
                        true if revert.again && whose(mark.is) != whose(now) => {
                            kept.push((mark.is, revert.held(part)));
                        }
                        false if !revert.again && whose(mark.was) != whose(write) => {
                            kept.push((mark.was, revert.old(op, part)));
                        }
                        _ => {}
                    }
                    let step = if revert.again { mark.was } else { mark.is };
                    from.push(Mark {
                        part,
                        was: write,
                        is: None,
                    });
                    back.push(match turn.live {
                        true => Mark {
                            part,
                            was: self.last_write(id, &attr, part),
                            is: step,
                        },
                        false => {
                            under.push((part, old.clone()));
                            Mark {
                                part,
                                was: step,
                                is: write,
                            }
                        }
                    });
                    if let Old::Expression(Some(_), names) = &old {
                        expressions.push((id, attr.clone(), *names));
                    }
                    old.clone().put(&mut spec);
                    last = Some(old);
                }
            }
        }
        let left = (!left.is_empty()).then(|| {
            let shown = told.is_some().then(|| (path.clone(), Some(attr.clone())));
            let mut left = Self::left(revert, Some(&left), shown, told.flatten());
            left.revert.held.extend(held);
            left
        });
        for (write, old) in kept {
            if let Some(old) = old {
                self.keep(id, write, old);
            }
        }
        let Some(last) = last else {
            return Ok(Reverted {
                left,
                ..Reverted::default()
            });
        };
        let named = (path.clone(), attr.clone());
        let op = match (from.len(), last) {
            (1, Old::Value(value)) => Op::SetValue {
                path,
                attr: named.1,
                value,
            },
            (1, Old::Expression(expression, _)) => Op::SetExpression {
                path,
                attr: named.1,
                expression,
            },
            (1, Old::Key(time, Some(keyframe))) => Op::SetKeyframe {
                path,
                attr: named.1,
                time,
                keyframe,
            },
            _ => Op::SetAttr {
                path,
                attr: named.1,
                spec: (!spec.is_empty()).then_some(spec),
            },
        };
        let (made, changes) = self.apply_edit(&op, None)?;
        self.settle_marks((id, &attr), &from, &made.marks)?;
        self.whose.until = None;
        let back = Revert {
            marks: back,
            again: !turn.live,
            held: under,
            ..made
        };
        Ok(Reverted {
            back: Some(back),
            left,
            changes,
            expressions,
        })
    }

    /// The parts of `marks` are as they were before their step again, by the
    /// writes of `wrote`, and as good as those they were from then.
    pub(super) fn settle_marks(
        &mut self,
        (id, attr): (TreeID, &str),
        marks: &[Mark],
        wrote: &[Mark],
    ) -> Result<()> {
        for mark in marks {
            let write = match wrote.iter().find(|w| w.part == mark.part) {
                Some(wrote) => wrote.is,
                // (Where it is already, nothing moves it.)
                None if mark.part == Part::Place => None,
                None => {
                    self.whose.until = None;
                    self.write_again(id, attr, mark.part)?
                }
            };
            self.whose.bring(write, mark.was);
        }
        Ok(())
    }
}

/// The attribute (or the entry of the metadata) `op` writes.
pub(super) fn attr_of(op: &Op) -> Option<&str> {
    match op {
        Op::SetValue { attr, .. }
        | Op::SetKeyframe { attr, .. }
        | Op::RemoveKeyframe { attr, .. }
        | Op::SetExpression { attr, .. }
        | Op::SetAttr { attr, .. } => Some(attr),
        Op::SetMeta { key, .. } => Some(key),
        _ => None,
    }
}
