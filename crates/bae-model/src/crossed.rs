//! A rename, and an edit of an expression that names the same thing, made by two people at once.
//!
//! A rename rewrites the expressions that name the thing ([`RenameFollower`]), those this program
//! knows. If somebody else is writing one at that moment, there are two edits of one expression and
//! only one stays: either it names what is not there any more, or what the other one wrote is gone,
//! for a rename they hardly noticed. So whoever wrote it puts it right as soon as the rename comes:
//! their expression, with the new name. If they are gone by then somebody else does, a while later
//! ([`Stage::join_left_twins`]).
//!
//! The same with undo: a rename taken back leaves what others wrote into the expressions since, and
//! an expression put back as it was names what it names as that is called by now.
//!
//! To give an expression the new name of something is no work of its own: it stays whose it was
//! ([`Transaction::follow_name`](crate::Transaction::follow_name)), so their undo still takes it
//! back, and the undo of the rename only the name in it.
//!
//! What this program wrote is remembered since the project was opened, while others may write too
//! ([`Stage::others_may_write`]).

use std::collections::VecDeque;

use loro::{
    ContainerID, ID, IdLp, IdSpan, JsonMapOp, JsonOpContent, LoroValue, TreeID, VersionVector,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::ColdSort as _;
use crate::attr::Expression;
use crate::commands::rename_follower;
use crate::event::{Change, EventOrigin, StageEvent};
use crate::ids::SublayerId;
use crate::op::Op;
use crate::path::PrimPath;
use crate::stage::{Said, Stage};
use crate::sublayer::{Revert, Sublayer};
use crate::value::Value;

/// `name` as a string literal of an expression, in either quotes.
pub fn name_literals(name: &str) -> [String; 2] {
    ['"', '\''].map(|quote| {
        let mut s = String::with_capacity(name.len() + 2);
        s.push(quote);
        for c in name.chars() {
            match c {
                '\\' => s.push_str("\\\\"),
                '\n' => s.push_str("\\n"),
                '\r' => s.push_str("\\r"),
                c if c == quote => {
                    s.push('\\');
                    s.push(c);
                }
                c => s.push(c),
            }
        }
        s.push(quote);
        s
    })
}

/// `source` with every string literal that is exactly `old` made `new`, in its quotes.
pub fn rename_literals(source: &str, old: &str, new: &str) -> String {
    let mut out = source.to_owned();
    for (old, new) in name_literals(old).iter().zip(name_literals(new)) {
        if out.contains(old) {
            out = out.replace(old, &new);
        }
    }
    out
}

/// Old names and new ones, in the order things were renamed.
type Names = Vec<Name>;
type Name = (String, String);

fn with_names(expression: &Option<Expression>, names: &[Name]) -> Option<Expression> {
    let mut expression = expression.clone()?;
    for (old, new) in names {
        expression.source = rename_literals(&expression.source, old, new);
    }
    Some(expression)
}

/// The old ones as expressions write them.
fn old_literals(names: &[Name]) -> FxHashSet<String> {
    let old = names.iter().flat_map(|(old, _)| name_literals(old));
    old.collect()
}

/// Whether an expression that is on has one of `literals`.
fn says_any(expression: &Expression, literals: &FxHashSet<String>) -> bool {
    /// Quotes a name may have in it.
    const WITHIN: usize = 8;
    let source = &expression.source;
    let says = |quote: char| {
        let quotes: Vec<usize> = source.match_indices(quote).map(|(at, _)| at).collect();
        quotes.iter().enumerate().any(|(i, from)| {
            let mut ends = quotes[i + 1..].iter().take(WITHIN);
            ends.any(|to| literals.contains(&source[*from..=*to]))
        })
    };
    expression.enabled && !literals.is_empty() && (says('"') || says('\''))
}

/// The expression of an attribute, whatever the prim's path is by now.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Place {
    sublayer: SublayerId,
    node: TreeID,
    attr: String,
}

struct Renamed {
    sublayer: SublayerId,
    /// An op not before the rename, of whoever made it.
    at: ID,
    old: String,
    new: String,
    /// The expressions were left on purpose.
    alone: bool,
    /// Something else was called `old` since.
    again: bool,
}

/// What this program wrote into one expression.
struct Written {
    place: Place,
    /// Each time: up to which of our ops, and what was there before.
    steps: Vec<(i32, Option<Expression>)>,
    now: Option<Expression>,
    /// The last time, as whose it is goes by.
    write: Option<IdLp>,
}

/// An expression to be put right by whoever is still there.
struct Left {
    place: Place,
    /// As long as it says this.
    is: Option<Expression>,
    should: Option<Expression>,
    /// It is only wrong if it does not work.
    if_it_fails: bool,
    /// The write that is put right (`None`: the last there is).
    write: Option<IdLp>,
}

/// An expression that is put right.
struct Mend {
    place: Place,
    should: Option<Expression>,
    /// The write it is of: it stays theirs who made that (`None`: the last there is).
    write: Option<IdLp>,
}

/// See the module.
#[derive(Default)]
pub(crate) struct Crossed {
    renames: VecDeque<Renamed>,
    /// Renames that were forgotten ([`Self::KEEP`]).
    forgotten: usize,
    /// By the map that holds the attribute.
    written: FxHashMap<ContainerID, Written>,
    left: Vec<Left>,
}

/// What something a step may rename was called before.
pub(crate) struct Called {
    sublayer: SublayerId,
    node: TreeID,
    path: PrimPath,
    name: String,
}

impl Crossed {
    const KEEP: usize = 4096;

    /// How many renames there were so far.
    pub(crate) fn renames(&self) -> usize {
        self.forgotten + self.renames.len()
    }

    /// Those since there were `seen`, for what is said in `sublayer`: also those agents made in
    /// others before, who do not change it there ([`Transaction::follow_name`]), unless the old
    /// name may be that of something else by then.
    ///
    /// [`Transaction::follow_name`]: crate::Transaction::follow_name
    fn names_since(&self, seen: usize, sublayer: &SublayerId) -> Names {
        let known = seen.saturating_sub(self.forgotten);
        let new = self.renames.iter().enumerate();
        let elsewhere =
            |r: &Renamed| r.sublayer.is_agent_proposal() && r.sublayer != *sublayer && !r.again;
        let new = new.filter(|(i, r)| *i >= known || elsewhere(r));
        new.map(|(_, r)| (r.old.clone(), r.new.clone())).collect()
    }

    /// Whether [`Self::called`] needs to know what things are called.
    fn asks_names(&self) -> bool {
        self.renames.iter().any(|r| !r.again)
    }

    /// Something is called `name` now.
    fn called(&mut self, name: &str) {
        for renamed in self.renames.iter_mut().filter(|r| r.old == name) {
            renamed.again = true;
        }
    }

    fn renamed(&mut self, renamed: Renamed) {
        self.called(&renamed.new);
        self.renames.push_back(renamed);
        if self.renames.len() > Self::KEEP {
            self.renames.pop_front();
            self.forgotten += 1;
        }
    }

    fn wrote(
        &mut self,
        at: ContainerID,
        place: Place,
        until: i32,
        before: Option<Expression>,
        now: (Option<Expression>, Option<IdLp>),
    ) {
        /// Of one expression.
        const STEPS: usize = 32;
        if self.written.len() >= Self::KEEP && !self.written.contains_key(&at) {
            self.written.clear();
        }
        let written = self.written.entry(at).or_insert_with(|| Written {
            place,
            steps: Vec::new(),
            now: None,
            write: None,
        });
        if written.steps.len() == STEPS {
            written.steps.remove(0);
        }
        written.steps.push((until, before));
        (written.now, written.write) = now;
    }
}

/// What the author of the first of the ops that came in `span` knew by then.
fn knew(layer: &Sublayer, span: IdSpan) -> VersionVector {
    let doc = layer.doc();
    let first = doc.get_change(ID::new(span.peer, span.counter.start));
    first
        .and_then(|c| doc.frontiers_to_vv(&c.deps))
        .unwrap_or_default()
}

/// The last thing that was written in `span` into the expressions of the attributes in `maps`.
fn expressions_in(
    layer: &Sublayer,
    span: IdSpan,
    maps: &FxHashMap<ContainerID, Written>,
    found: &mut FxHashMap<ContainerID, (IdLp, Option<Expression>)>,
) {
    /// Read as they are; more are halved as long as only one half says something.
    const FEW: i32 = 64;
    let (doc, start, end) = (layer.doc(), span.counter.start, span.counter.end);
    let long = usize::try_from(end - start).unwrap_or(0);
    let id = ID::new(span.peer, start);
    if long == 0
        || !doc
            .get_changed_containers_in(id, long)
            .iter()
            .any(|c| maps.contains_key(c))
    {
        return;
    }
    if end - start > FEW {
        let middle = start + (end - start) / 2;
        expressions_in(layer, IdSpan::new(span.peer, start, middle), maps, found);
        expressions_in(layer, IdSpan::new(span.peer, middle, end), maps, found);
        return;
    }
    for change in doc.export_json_in_id_span(span) {
        for op in &change.ops {
            let JsonOpContent::Map(said) = &op.content else {
                continue;
            };
            let (key, value) = match said {
                JsonMapOp::Insert { key, value } => (key, Some(value)),
                JsonMapOp::Delete { key } => (key, None),
            };
            let expression = match value {
                Some(LoroValue::String(s)) => serde_json::from_str(s).ok(),
                _ => None,
            };
            if key == Sublayer::EXPRESSION && maps.contains_key(&op.container) {
                let since = u32::try_from(op.counter - change.id.counter).unwrap_or(0);
                let write = IdLp::new(change.id.peer, change.lamport + since);
                found.insert(op.container.clone(), (write, expression));
            }
        }
    }
}

impl Stage {
    /// What a prim that is there says in `place`.
    fn expression_at(&self, place: &Place) -> Option<Option<&Expression>> {
        let layer = self.sublayers.get(&place.sublayer)?;
        let path = layer.node_path(place.node)?;
        Some(layer.expression(path, &place.attr))
    }

    /// What people and expressions call the prim that `node` of `sublayer` is about: by all
    /// that is said of it (an agent's sublayer may say no name). `path`: where it was, if the
    /// sublayer does not say anything of it any more.
    fn name_now(&self, sublayer: &SublayerId, node: TreeID, path: &PrimPath) -> Option<String> {
        let layer = self.sublayers.get(sublayer)?;
        let path = layer.node_path(node).unwrap_or(path);
        let view = self.prim(path)?;
        let named = view.value("name").and_then(Value::as_str);
        let named = named.filter(|n| !n.is_empty());
        let named = named.map(str::to_owned);
        named.or_else(|| match layer.node_path(node) {
            Some(_) => layer.shown_name(node).map(str::to_owned),
            None => Some(path.name().to_owned()),
        })
    }

    /// The expression says something that is not there, or fails otherwise.
    fn fails(&self, place: &Place) -> bool {
        let layer = self.sublayers.get(&place.sublayer);
        let path = layer.and_then(|l| l.node_path(place.node));
        let (Some(path), Some(follower)) = (path, rename_follower()) else {
            return false;
        };
        follower.fails(self, path, &place.attr)
    }

    /// Notes what a step did that somebody else's may cross: `inverse` takes it back; `alone`: it
    /// left the expressions that name what it renamed.
    pub(crate) fn note_step(&mut self, inverse: &[(SublayerId, Revert)], alone: bool) {
        let shared = self.others_may_write();
        let mut made: Vec<(SublayerId, TreeID, PrimPath)> = Vec::new();
        let mut new = FxHashSet::default();
        let mut names: Vec<Called> = Vec::new();
        let mut before: Vec<(Place, Option<Expression>)> = Vec::new();
        let mut seen = FxHashSet::default();
        for (sublayer, revert) in inverse {
            let Some(layer) = self.sublayers.get(sublayer) else {
                continue;
            };
            let Some(node) = layer.reverts(revert) else {
                continue;
            };
            let place = |attr: &str| Place {
                sublayer: sublayer.clone(),
                node,
                attr: attr.to_owned(),
            };
            let called = |path: &PrimPath, name: &str| Called {
                sublayer: sublayer.clone(),
                node,
                path: path.clone(),
                name: name.to_owned(),
            };
            let Some(op) = revert.op() else {
                continue;
            };
            let (attr, name, expression) = match op {
                Op::DeletePrim { path } => {
                    new.insert(node);
                    made.push((sublayer.clone(), node, path.clone()));
                    continue;
                }
                Op::MovePrim { from, to, .. } if from.name() != to.name() => {
                    if layer.own_name(node).is_none() {
                        names.push(called(from, to.name()));
                    }
                    continue;
                }
                Op::SetValue { attr, value, .. } if attr == "name" => (attr, value.as_ref(), None),
                Op::SetExpression {
                    attr, expression, ..
                } => (attr, None, expression.as_ref()),
                Op::SetAttr { attr, spec, .. } => {
                    let spec = spec.as_ref();
                    let value = spec.and_then(|s| s.value.as_ref());
                    (attr, value, spec.and_then(|s| s.expression.as_ref()))
                }
                _ => continue,
            };
            if new.contains(&node) {
                continue;
            }
            if attr == "name" {
                let named = name.and_then(Value::as_str).filter(|n| !n.is_empty());
                let old = named.unwrap_or_else(|| op.path().name());
                names.push(called(op.path(), old));
            } else {
                let is = layer
                    .node_path(node)
                    .and_then(|p| layer.expression(p, attr));
                if is != expression && seen.insert((node, attr.as_str())) {
                    before.push((place(attr), expression.cloned()));
                }
            }
        }
        // (Of one renamed twice in the step, the first is what it was.)
        let mut ends = FxHashMap::<SublayerId, ID>::default();
        let mut once = FxHashSet::default();
        for was in names {
            let Called {
                sublayer,
                node,
                path,
                name: old,
            } = was;
            let new = self.name_now(&sublayer, node, &path).unwrap_or_default();
            if once.insert(node) && old != new && !new.is_empty() {
                let at = *ends
                    .entry(sublayer.clone())
                    .or_insert_with(|| self.sublayers[&sublayer].last_own_op());
                self.crossed.renamed(Renamed {
                    sublayer,
                    at,
                    old,
                    new,
                    alone,
                    again: false,
                });
            }
        }
        if !once.is_empty() {
            self.tell_renames();
        }
        if !made.is_empty() && self.crossed.asks_names() {
            let made = made
                .iter()
                .map(|(sublayer, node, path)| (sublayer, *node, path));
            let names = made.filter_map(|(id, node, path)| self.name_now(id, node, path));
            let names: Vec<String> = names.collect();
            for name in names {
                self.crossed.called(&name);
            }
        }
        for (place, was) in before.into_iter().filter(|_| shared) {
            let now = self.expression_at(&place).flatten().cloned();
            let layer = &self.sublayers[&place.sublayer];
            if let Some(map) = layer.attr_map(place.node, &place.attr) {
                let end = layer.last_own_op().counter + 1;
                let write = layer.expression_write(place.node, &place.attr);
                self.crossed.wrote(map, place, end, was, (now, write));
            }
        }
    }

    /// The sublayers know how many renames there have been.
    fn tell_renames(&mut self) {
        let renames = self.crossed.renames();
        for layer in self.sublayers.values_mut() {
            layer.note_names(renames);
        }
    }

    /// What the things are called now that `edits`, of a step that is to be taken back or done
    /// again, may rename.
    pub(crate) fn called<'e>(
        &self,
        edits: impl Iterator<Item = &'e (SublayerId, Revert)>,
    ) -> Vec<Called> {
        let mut all: Vec<Called> = Vec::new();
        for (sublayer, revert) in edits {
            match revert.op() {
                Some(Op::SetValue { attr, .. } | Op::SetAttr { attr, .. }) if attr == "name" => {}
                Some(Op::MovePrim { from, to, .. }) if from.name() != to.name() => {}
                _ => continue,
            }
            let layer = self.sublayers.get(sublayer);
            let Some((layer, node)) = layer.and_then(|l| Some((l, l.reverts(revert)?))) else {
                continue;
            };
            let Some(path) = layer.node_path(node).or(revert.op().map(Op::path)) else {
                continue;
            };
            let known = |c: &Called| c.sublayer == *sublayer && c.node == node;
            if !all.iter().any(known)
                && let Some(name) = self.name_now(sublayer, node, path)
            {
                all.push(Called {
                    sublayer: sublayer.clone(),
                    node,
                    path: path.clone(),
                    name,
                });
            }
        }
        all
    }

    /// The names that changed since `before`: what those things were called, and what they are.
    pub(crate) fn called_otherwise(&self, before: &[Called]) -> Names {
        let now = |was: &Called| {
            let new = self.name_now(&was.sublayer, was.node, &was.path)?;
            (new != was.name).then(|| (was.name.clone(), new))
        };
        before.iter().filter_map(now).collect()
    }

    /// What takes back `revert`, of an edit that only gave something the new name of something
    /// else ([`Transaction::follow_name`](crate::Transaction::follow_name)): what was there, or
    /// with `names`, those the step gives back, in it if somebody has written there since.
    pub(crate) fn follows_back(
        &self,
        sublayer: &SublayerId,
        revert: &Revert,
        names: &[Name],
    ) -> Option<Op> {
        let layer = self.sublayers.get(sublayer)?;
        // (What an agent knew of what it covers: [`crate::proposal_meta`].)
        if let Some(op @ Op::SetMeta { key, .. }) = revert.op() {
            return layer.is_meta_untouched(key, revert).then(|| op.clone());
        }
        let node = layer.reverts(revert)?;
        let path = layer.node_path(node)?.clone();
        match revert.op()? {
            Op::SetExpression {
                attr, expression, ..
            } => {
                let is = layer.expression(&path, attr).cloned();
                let forth: Names = names.iter().map(|(n, o)| (o.clone(), n.clone())).collect();
                let as_it_was =
                    layer.is_untouched(node, attr, revert) || is == with_names(expression, &forth);
                let expression = match as_it_was {
                    true => expression.clone(),
                    false => with_names(&is, names),
                };
                (expression != is).then(|| Op::SetExpression {
                    path,
                    attr: attr.clone(),
                    expression,
                })
            }
            // The name of a layer that goes by that of its source.
            Op::SetValue { attr, value, .. } => {
                let is = layer.attr(&path, attr).and_then(|a| a.value.clone());
                let old = value.as_ref().and_then(Value::as_str);
                let old = old.filter(|n| !n.is_empty()).unwrap_or(path.name());
                let now = is.as_ref().and_then(Value::as_str);
                let went_along = || names.iter().any(|(n, o)| Some(&**n) == now && *o == old);
                let back = layer.is_untouched(node, attr, revert) || went_along();
                (back && is != *value).then(|| Op::SetValue {
                    path,
                    attr: attr.clone(),
                    value: value.clone(),
                })
            }
            _ => None,
        }
    }

    /// What else is to be written after a step was taken back: `names` are those it gave back,
    /// `said` the expressions that are there again, and how many renames there had been when they
    /// were.
    pub(crate) fn after_taking_back(&self, said: &[Said], names: &[Name]) -> Vec<(SublayerId, Op)> {
        let mut out = Vec::new();
        let mut put_right = |place: &Place, names: &[Name], literals: &FxHashSet<String>| {
            let Some(Some(is)) = self.expression_at(place) else {
                return;
            };
            if !says_any(is, literals) || self.is_locked_at(place) || !self.fails(place) {
                return;
            }
            let should = with_names(&Some(is.clone()), names);
            let path = self.sublayers[&place.sublayer].node_path(place.node);
            if let Some(path) = path.filter(|_| should.as_ref() != Some(is)) {
                let op = Op::SetExpression {
                    path: path.clone(),
                    attr: place.attr.clone(),
                    expression: should,
                };
                out.push((place.sublayer.clone(), op));
            }
        };
        // Expressions that came back, about something that has another name since.
        let mut since: Option<((usize, &SublayerId), Names, FxHashSet<String>)> = None;
        for (sublayer, node, attr, seen) in said {
            if since
                .as_ref()
                .is_none_or(|(of, ..)| *of != (*seen, sublayer))
            {
                // (Then those that are given back now.)
                let mut all = self.crossed.names_since(*seen, sublayer);
                all.extend(names.iter().cloned());
                let literals = old_literals(&all);
                since = Some(((*seen, sublayer), all, literals));
            }
            let (_, names, literals) = since.as_ref().expect("just looked for");
            if !names.is_empty() {
                let place = Place {
                    sublayer: sublayer.clone(),
                    node: *node,
                    attr: attr.clone(),
                };
                put_right(&place, names, literals);
            }
        }
        // Expressions others wrote since, with the name that is gone again.
        if !names.is_empty() && (self.others_may_write() || self.has_several_authors()) {
            let literals = old_literals(names);
            let there_again = |place: &Place| {
                (said.iter()).any(|(s, node, attr, _)| {
                    (s, node, attr) == (&place.sublayer, &place.node, &place.attr)
                })
            };
            for id in self.layer_stack() {
                for place in self.places_that_say(id, &literals) {
                    if !there_again(&place) {
                        put_right(&place, names, &literals);
                    }
                }
            }
        }
        out
    }

    fn is_locked_at(&self, place: &Place) -> bool {
        let layer = self.sublayers.get(&place.sublayer);
        let path = layer.and_then(|l| l.node_path(place.node));
        path.and_then(|p| self.layer_of(p))
            .is_some_and(|l| self.is_layer_locked(&l))
    }

    /// The expressions of a sublayer that have one of `literals`, by their paths.
    fn places_that_say(&self, sublayer: &SublayerId, literals: &FxHashSet<String>) -> Vec<Place> {
        let Some(layer) = self.sublayers.get(sublayer) else {
            return Vec::new();
        };
        let mut found: Vec<(PrimPath, Place)> = Vec::new();
        for (path, node, attr, expression) in layer.expressions() {
            if says_any(expression, literals) {
                let place = Place {
                    sublayer: sublayer.clone(),
                    node,
                    attr: attr.to_owned(),
                };
                found.push((path.clone(), place));
            }
        }
        found.cold_sort_by(|a, b| (&a.0, &a.1.attr).cmp(&(&b.0, &b.1.attr)));
        found.into_iter().map(|(_, place)| place).collect()
    }

    /// What this program needs to know of a sublayer before somebody's edits come into it.
    pub(crate) fn before_import(&self, sublayer: &SublayerId) -> Option<VersionVector> {
        let layer = self.sublayers.get(sublayer)?;
        // (While a project is opened there is nothing of ours.)
        let ours = !layer.is_empty() || !self.crossed.renames.is_empty();
        (self.others_may_write() && ours).then(|| layer.version())
    }

    /// Puts expressions right that somebody's rename crossed, after an import into `sublayer`:
    /// `event` is what it changed, `before` the version it had.
    pub(crate) fn mend_crossed(&mut self, before: &VersionVector, event: &mut StageEvent) {
        let Some(sublayer) = event.sublayers.first().cloned() else {
            return;
        };
        let layer = self.sublayers.get_mut(&sublayer).expect("imported into");
        let came = layer.take_renamed();
        let me = layer.doc().peer_id();
        let nothing_known = self.crossed.written.is_empty() && self.crossed.renames.is_empty();
        if nothing_known && came.is_empty() {
            return;
        }
        let layer = &self.sublayers[&sublayer];
        let after = layer.version();
        let spans: Vec<IdSpan> = after.sub_iter(before).collect();
        let span_of = |peer: u64| spans.iter().find(|s| s.peer == peer).copied();
        // The renames that came, and what whoever made them knew of our edits.
        let mut names = Names::new();
        let mut known: Option<VersionVector> = None;
        let mut renames = Vec::new();
        for (node, old) in came {
            let (Some(new), Some(by)) = (layer.shown_name(node), layer.who_named(node)) else {
                continue;
            };
            let Some(span) = span_of(by) else {
                continue;
            };
            let knew = knew(layer, span);
            known = Some(known.map_or(knew.clone(), |all| all.intersection(&knew)));
            names.push((old.clone(), new.to_owned()));
            renames.push(Renamed {
                sublayer: sublayer.clone(),
                at: ID::new(by, span.counter.end - 1),
                old,
                new: new.to_owned(),
                alone: layer.named_alone(node),
                again: false,
            });
        }
        let mut mend: Vec<Mend> = Vec::new();
        let mut left: Vec<Left> = Vec::new();

        // What we wrote is gone, for an expression that was only rewritten because of the rename.
        let mut gone = Vec::new();
        for (map, w) in &self.crossed.written {
            if w.place.sublayer != sublayer {
                continue;
            }
            let Some(is) = self.expression_at(&w.place) else {
                gone.push(map.clone());
                continue;
            };
            if is == w.now.as_ref() {
                continue;
            }
            gone.push(map.clone());
            let only_renamed = |(_, was): &(i32, Option<Expression>)| {
                was.as_ref() != is && with_names(was, &names).as_ref() == is
            };
            if w.steps.iter().any(only_renamed) {
                let should = with_names(&w.now, &names);
                if should.as_ref() != is {
                    let (place, write) = (w.place.clone(), w.write);
                    mend.push(Mend {
                        place,
                        should,
                        write,
                    });
                }
            }
        }

        // What somebody wrote is gone, for one we rewrote only because of our rename.
        let mut found = FxHashMap::default();
        for span in spans.iter().filter(|_| !self.crossed.renames.is_empty()) {
            let mut wrote = FxHashMap::default();
            expressions_in(layer, *span, &self.crossed.written, &mut wrote);
            if wrote.is_empty() {
                continue;
            }
            let knew = knew(layer, *span);
            let ours = self.crossed.renames.iter();
            let ours = ours.filter(|r| r.sublayer == sublayer && r.at.peer == me);
            let ours = ours.filter(|r| !knew.includes_id(r.at));
            let ours: Names = ours.map(|r| (r.old.clone(), r.new.clone())).collect();
            for (map, (write, theirs)) in wrote {
                let w = &self.crossed.written[&map];
                let is = self.expression_at(&w.place).flatten().cloned();
                let only_renamed = |(_, was): &(i32, Option<Expression>)| {
                    *was != w.now && with_names(was, &ours) == w.now
                };
                if is == w.now && theirs != is && w.steps.iter().any(only_renamed) {
                    let should = with_names(&theirs, &ours);
                    if should != is {
                        found.insert(w.place.clone(), (is, should, write));
                    }
                }
            }
        }
        left.extend(found.into_iter().map(|(place, (is, should, write))| Left {
            place,
            is,
            should,
            if_it_fails: false,
            write: Some(write),
        }));

        // Expressions that name what somebody just renamed, not knowing of them.
        if let Some(known) = &known {
            for place in self.places_that_say(&sublayer, &old_literals(&names)) {
                if mend.iter().any(|m| m.place == place) || self.is_locked_at(&place) {
                    continue;
                }
                let Some(map) = layer.attr_map(place.node, &place.attr) else {
                    continue;
                };
                let last = match self.crossed.written.get(&map) {
                    Some(w) => w.steps.last().map(|(end, _)| ID::new(me, end - 1)),
                    None if place.node.peer == me => Some(place.node.id()),
                    None => None,
                };
                let by = layer.who_wrote(&map);
                // (Those who renamed it knew what they wrote themselves.)
                let theirs = |by: u64| renames.iter().any(|r| r.at.peer == by);
                let unknown = match (last, by) {
                    (Some(id), _) => !known.includes_id(id),
                    (None, Some(by)) if theirs(by) => false,
                    (None, Some(by)) => after
                        .get(&by)
                        .is_some_and(|end| !known.includes_id(ID::new(by, end - 1))),
                    (None, None) => false,
                };
                if !unknown || !self.fails(&place) {
                    continue;
                }
                let is = self.expression_at(&place).flatten().cloned();
                let should = with_names(&is, &names);
                let write = None;
                match (last, by) {
                    (Some(_), _) => mend.push(Mend {
                        place,
                        should,
                        write,
                    }),
                    (None, Some(_)) => left.push(Left {
                        place,
                        is,
                        should,
                        if_it_fails: true,
                        write,
                    }),
                    (None, None) => {}
                }
            }
        }

        // Those in the other sublayers, an agent's or a person's: whether whoever renamed it knew
        // of one is not to be told from here, but it has an error, and was not left on purpose.
        let not_alone = renames.iter().filter(|r| !r.alone);
        let names: Names = not_alone.map(|r| (r.old.clone(), r.new.clone())).collect();
        let others = self.stack.iter().filter(|id| **id != sublayer);
        for id in others.filter(|_| !names.is_empty()) {
            let layer = &self.sublayers[id];
            for place in self.places_that_say(id, &old_literals(&names)) {
                if self.is_locked_at(&place) || !self.fails(&place) {
                    continue;
                }
                let is = self.expression_at(&place).flatten().cloned();
                let should = with_names(&is, &names);
                let write = layer.expression_write(place.node, &place.attr);
                let ours = write.is_some_and(|w| w.peer == layer.doc().peer_id());
                match ours {
                    true => mend.push(Mend {
                        place,
                        should,
                        write,
                    }),
                    false => left.push(Left {
                        place,
                        is,
                        should,
                        if_it_fails: true,
                        write,
                    }),
                }
            }
        }

        // Expressions that came, naming what was renamed and not knowing of that.
        let mut unknown = FxHashMap::<u64, (Names, FxHashSet<String>)>::default();
        for place in self.expressions_that_came(&sublayer, event) {
            let map = layer.attr_map(place.node, &place.attr);
            let by = map.and_then(|map| layer.who_wrote(&map));
            let Some(span) = by.filter(|by| *by != me).and_then(span_of) else {
                continue;
            };
            let (names, literals) = unknown.entry(span.peer).or_insert_with(|| {
                let knew = knew(layer, span);
                let renames = self.crossed.renames.iter();
                // (In another sublayer: as above.)
                let renames = renames.filter(|r| match r.sublayer == sublayer {
                    true => r.at.peer != span.peer && !knew.includes_id(r.at),
                    false => !r.alone && !r.again,
                });
                let names: Names = renames.map(|r| (r.old.clone(), r.new.clone())).collect();
                let literals = old_literals(&names);
                (names, literals)
            });
            let Some(Some(is)) = self.expression_at(&place) else {
                continue;
            };
            if says_any(is, literals)
                && !left.iter().any(|l| l.place == place)
                && self.fails(&place)
            {
                let is = Some(is.clone());
                left.push(Left {
                    should: with_names(&is, names),
                    place,
                    is,
                    if_it_fails: true,
                    write: None,
                });
            }
        }

        if !renames.is_empty() {
            for renamed in renames {
                self.crossed.renamed(renamed);
            }
            self.tell_renames();
        }
        if self.crossed.asks_names() {
            let made = event.changes.iter().filter_map(|c| match c {
                Change::PrimCreated { path } => self.prim(path)?.value("name")?.as_str(),
                _ => None,
            });
            let made: Vec<String> = made.map(str::to_owned).collect();
            for name in made {
                self.crossed.called(&name);
            }
        }
        for map in gone {
            self.crossed.written.remove(&map);
        }
        let still: Vec<Left> = std::mem::take(&mut self.crossed.left);
        let still = still.into_iter().filter(|l| self.is_left(l));
        let still = still.filter(|l| !left.iter().any(|n| n.place == l.place));
        let mut all: Vec<Left> = still.collect();
        all.extend(left);
        self.crossed.left = all;
        let mut sublayers = Vec::new();
        let changes = self.write_expressions(mend, &mut sublayers);
        if !changes.is_empty() {
            let mended = self.publish(StageEvent {
                origin: EventOrigin::Remote,
                author: None,
                sublayers,
                changes,
                notes: Vec::new(),
                step: None,
            });
            for id in mended.sublayers {
                if !event.sublayers.contains(&id) {
                    event.sublayers.push(id);
                }
            }
            event.changes.extend(mended.changes);
        }
    }

    /// Those an import changed or brought.
    fn expressions_that_came(&self, sublayer: &SublayerId, event: &StageEvent) -> Vec<Place> {
        let layer = &self.sublayers[sublayer];
        let mut places = Vec::new();
        if self.crossed.renames.is_empty() {
            return places;
        }
        let place = |node: TreeID, attr: &str| Place {
            sublayer: sublayer.clone(),
            node,
            attr: attr.to_owned(),
        };
        for change in &event.changes {
            match change {
                Change::AttrChanged { path, attr, .. } => {
                    if layer.expression(path, attr).is_some()
                        && let Some(node) = layer.node_id(path)
                    {
                        places.push(place(node, attr));
                    }
                }
                Change::PrimCreated { path } => {
                    for (node, attr) in layer.expressions_below(path) {
                        places.push(place(node, &attr));
                    }
                }
                _ => {}
            }
        }
        places
    }

    fn is_left(&self, left: &Left) -> bool {
        self.expression_at(&left.place)
            .is_some_and(|is| is == left.is.as_ref())
    }

    /// Expressions somebody should have put right by now ([`Stage::join_left_twins`]).
    pub(crate) fn has_crossed(&self) -> bool {
        self.crossed.left.iter().any(|l| self.is_left(l))
    }

    /// Puts them right: what that changed, in which sublayers.
    pub(crate) fn mend_left(&mut self, sublayers: &mut Vec<SublayerId>) -> Vec<Change> {
        let left = std::mem::take(&mut self.crossed.left);
        let left = left.into_iter().filter(|l| self.is_left(l));
        let left = left.filter(|l| !l.if_it_fails || self.fails(&l.place));
        let left = left.map(|l| Mend {
            place: l.place,
            should: l.should,
            write: l.write,
        });
        self.write_expressions(left.collect(), sublayers)
    }

    /// Writes expressions as part of the edits they belong to: they are theirs who made those.
    fn write_expressions(
        &mut self,
        edits: Vec<Mend>,
        sublayers: &mut Vec<SublayerId>,
    ) -> Vec<Change> {
        let mut all = Vec::new();
        for edit in edits {
            let Mend {
                place,
                should,
                write,
            } = edit;
            let was = self.expression_at(&place).flatten().cloned();
            let Some(layer) = self.sublayers.get_mut(&place.sublayer) else {
                continue;
            };
            let Some(path) = layer.node_path(place.node).cloned() else {
                continue;
            };
            let write = write.or_else(|| layer.expression_write(place.node, &place.attr));
            let op = Op::SetExpression {
                path,
                attr: place.attr.clone(),
                expression: should.clone(),
            };
            match layer.mend(&op, write) {
                Ok(changes) => all.extend(changes),
                Err(error) => {
                    tracing::warn!("an expression two people changed at once: {error}");
                    continue;
                }
            }
            let end = layer.last_own_op().counter + 1;
            let write = layer.expression_write(place.node, &place.attr);
            if let Some(map) = layer.attr_map(place.node, &place.attr) {
                let at = place.clone();
                self.crossed.wrote(map, at, end, was, (should, write));
            }
            if !sublayers.contains(&place.sublayer) {
                sublayers.push(place.sublayer);
            }
        }
        all
    }
}
