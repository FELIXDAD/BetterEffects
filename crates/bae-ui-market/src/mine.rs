//! What is installed, in the order it is shown: by the kinds of the market, so that hundreds are no
//! long heap. Each is once there, where it mainly belongs; a search finds it by all it is about.

use std::collections::BTreeSet;

use bae_market::catalog::{Group, Shelf};

use crate::shelves::{self, Line, On};

/// What of it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mine {
    On(On),
    /// What there is a newer version of.
    Updates,
    AfterEffects(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Order {
    #[default]
    Name,
    Newest,
    Size,
}

/// As the panel remembers it: `all`, `updates`, `group:picture`, `effect`, `effect/stylize`.
impl std::fmt::Display for Mine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mine::AfterEffects(which) => write!(f, "after-effects-{which}"),
            Mine::Updates => f.write_str("updates"),
            Mine::On(On::All) => f.write_str("all"),
            Mine::On(On::Group(id)) => write!(f, "group:{id}"),
            Mine::On(On::Kind(id)) => f.write_str(id),
            Mine::On(On::Category(shelf)) => write!(f, "{shelf}"),
        }
    }
}

impl Mine {
    /// What [`Self::to_string`] made. `None`: nothing was remembered.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "" => return None,
            "updates" => Mine::Updates,
            s if s.starts_with("after-effects-") => Mine::AfterEffects(s[14..].parse().ok()?),
            "all" => Mine::On(On::All),
            _ => Mine::On(match (text.strip_prefix("group:"), text.split_once('/')) {
                (Some(group), _) => On::Group(group.to_owned()),
                (None, Some((kind, category))) => On::Category(Shelf::new(kind, Some(category))),
                (None, None) => On::Kind(text.to_owned()),
            }),
        })
    }
}

impl Order {
    /// As the panel remembers it.
    pub fn id(self) -> &'static str {
        match self {
            Order::Name => "name",
            Order::Newest => "newest",
            Order::Size => "size",
        }
    }

    pub const ALL: [Order; 3] = [Order::Name, Order::Newest, Order::Size];

    /// In English.
    pub fn title(self) -> &'static str {
        match self {
            Order::Name => "By Name",
            Order::Newest => "Newest First",
            Order::Size => "Largest First",
        }
    }
}

/// One of them.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Localized, folded once when the list or language changes.
    pub sort_name: String,
    /// The first place it is listed at.
    pub place: Shelf,
    /// Catalog order, with unknown kinds at the end.
    pub kind: usize,
    /// All that a search finds it by, in lower case.
    pub words: String,
    /// When it was installed, in seconds since 1970.
    pub at: u64,
    pub size: u64,
    pub has_update: bool,
    pub pinned: bool,
}

/// A line of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// What follows is of this kind: its id, its name, how many, whether they are shown.
    Kind(String, String, usize, bool),
    /// One of the entries, by its place among them.
    One(usize),
}

impl Mine {
    fn has(&self, groups: &[Group], entry: &Entry) -> bool {
        match self {
            Mine::On(on) => on.has(groups, std::slice::from_ref(&entry.place)),
            Mine::Updates => entry.has_update,
            Mine::AfterEffects(_) => false,
        }
    }

    /// Whether they are all of one kind: no heading says it once more.
    fn is_one_kind(&self) -> bool {
        matches!(self, Mine::On(On::Kind(_) | On::Category(_)))
    }
}

/// Where the user is led first: to the kind most of them are of.
pub(crate) fn most(groups: &[Group], entries: &[Entry]) -> Mine {
    let mut counts = vec![0usize; groups.iter().map(|g| g.kinds.len()).sum()];
    for entry in entries {
        if let Some(count) = counts.get_mut(entry.kind) {
            *count += 1;
        }
    }
    let mut best = None;
    for (kind, count) in groups.iter().flat_map(|group| &group.kinds).zip(counts) {
        if count > best.map_or(0, |(_, most)| most) {
            best = Some((kind.id.as_str(), count));
        }
    }
    Mine::On(best.map_or(On::All, |(kind, _)| On::Kind(kind.to_owned())))
}

/// The left side.
pub(crate) fn lines(groups: &[Group], entries: &[Entry], mine: &Mine) -> Vec<Line> {
    let on = match mine {
        Mine::On(on) => on,
        Mine::Updates | Mine::AfterEffects(_) => &On::All,
    };
    shelves::lines_of(groups, on, &|filter| {
        entries
            .iter()
            .filter(|e| filter.has(groups, std::slice::from_ref(&e.place)))
            .count()
    })
}

/// The rows for `mine`, with what was typed into the search. `closed`: the kinds nobody wants to
/// see now, by their ids.
pub(crate) fn rows(
    groups: &[Group],
    entries: &[Entry],
    mine: &Mine,
    search: &str,
    order: Order,
    closed: &BTreeSet<String>,
) -> Vec<Row> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let found = |entry: &Entry| words.iter().all(|word| entry.words.contains(word));
    let mut shown: Vec<usize> = (0..entries.len())
        .filter(|n| {
            let entry = &entries[*n];
            // (Whoever searches looks for it wherever it is.)
            if words.is_empty() {
                mine.has(groups, entry)
            } else {
                found(entry)
            }
        })
        .collect();
    shown.sort_unstable_by(|&left, &right| {
        let (a, b) = (&entries[left], &entries[right]);
        let by = match order {
            Order::Name => std::cmp::Ordering::Equal,
            Order::Newest => b.at.cmp(&a.at),
            Order::Size => b.size.cmp(&a.size),
        };
        a.kind
            .cmp(&b.kind)
            .then_with(|| b.pinned.cmp(&a.pinned))
            .then(by)
            .then_with(|| a.sort_name.cmp(&b.sort_name))
            .then_with(|| left.cmp(&right))
    });
    let kinds: Vec<_> = groups.iter().flat_map(|g| &g.kinds).collect();
    let mut rows = Vec::with_capacity(shown.len() + kinds.len());
    let one_kind = words.is_empty() && mine.is_one_kind();
    for group in shown.chunk_by(|&a, &b| entries[a].kind == entries[b].kind) {
        if !one_kind && let Some(kind) = kinds.get(entries[group[0]].kind) {
            let open = !words.is_empty() || !closed.contains(&kind.id);
            rows.push(Row::Kind(
                kind.id.clone(),
                kind.name.get().to_owned(),
                group.len(),
                open,
            ));
            if !open {
                continue;
            }
        }
        rows.extend(group.iter().copied().map(Row::One));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_market::catalog::{Catalog, Words};
    use serde_json::json;

    fn groups() -> Vec<Group> {
        let kind = |id: &str| json!({"id": id, "name": {"en": id}, "categories": [{"id": "x", "name": {"en": "X"}}, {"id": "y", "name": {"en": "Y"}}]});
        let json = json!({"format": 1, "number": 1, "published": "", "plugins": [], "groups": [
            {"id": "picture", "name": {"en": "Picture"}, "kinds": [kind("effect"), kind("lut")]},
            {"id": "tools", "name": {"en": "Tools"}, "kinds": [kind("script")]},
        ]});
        Catalog::parse(&json.to_string()).unwrap().groups
    }

    fn entry(name: &str, kind: &str, at: u64, size: u64) -> Entry {
        Entry {
            sort_name: name.to_lowercase(),
            place: Shelf::new(kind, Some("x")),
            kind: groups()
                .iter()
                .flat_map(|g| &g.kinds)
                .position(|k| k.id == kind)
                .unwrap_or(usize::MAX),
            words: name.to_lowercase(),
            at,
            size,
            has_update: false,
            pinned: false,
        }
    }

    /// `Dots`, and a heading as `# effect 2`, `(closed)` where it is.
    fn shown(
        entries: &[Entry],
        mine: &Mine,
        search: &str,
        order: Order,
        closed: &[&str],
    ) -> Vec<String> {
        let closed = closed.iter().map(|id| (*id).to_owned()).collect();
        let rows = rows(&groups(), entries, mine, search, order, &closed);
        let row = |row: &Row| match row {
            Row::Kind(_, name, n, open) => {
                format!("# {name} {n}{}", if *open { "" } else { " (closed)" })
            }
            Row::One(n) => entries[*n].sort_name.clone(),
        };
        rows.iter().map(row).collect()
    }

    #[test]
    fn it_is_no_long_heap() {
        let mut all = [
            entry("Zoom", "effect", 1, 30),
            entry("align", "script", 5, 10),
            entry("Dots", "effect", 3, 20),
            entry("Later", "hologram", 9, 1),
        ];
        let every = Mine::On(On::All);
        let name = Order::Name;
        let sections = ["# effect 2", "dots", "zoom", "# script 1", "align", "later"];
        assert_eq!(shown(&all, &every, "", name, &[]), sections);
        let closed = ["# effect 2 (closed)", "# script 1", "align", "later"];
        assert_eq!(shown(&all, &every, "", name, &["effect"]), closed);
        // One kind needs no heading, and cannot be closed.
        let effects = Mine::On(On::Kind("effect".into()));
        assert_eq!(
            shown(&all, &effects, "", name, &["effect"]),
            ["dots", "zoom"]
        );
        assert_eq!(
            shown(&all, &effects, "", Order::Newest, &[]),
            ["dots", "zoom"]
        );
        assert_eq!(
            shown(&all, &effects, "", Order::Size, &[]),
            ["zoom", "dots"]
        );
        // A search looks everywhere, whatever is closed or chosen.
        let found = ["# script 1", "align"];
        assert_eq!(shown(&all, &effects, "ALIGN", name, &["script"]), found);
        all[0].pinned = true;
        assert_eq!(shown(&all, &effects, "", name, &[]), ["zoom", "dots"]);
        all[1].has_update = true;
        assert_eq!(shown(&all, &Mine::Updates, "", name, &[]), found);
    }

    #[test]
    fn equal_names_keep_input_order_in_each_group_and_unknown_kinds_stay_visible() {
        let all = [
            entry("Same", "script", 1, 1),
            entry("same", "effect", 1, 1),
            entry("Same", "effect", 1, 1),
            entry("Same", "future", 1, 1),
        ];
        let visible = |filter: &Mine| {
            rows(&groups(), &all, filter, "", Order::Name, &BTreeSet::new())
                .into_iter()
                .filter_map(|row| match row {
                    Row::One(n) => Some(n),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(visible(&Mine::On(On::All)), [1, 2, 0, 3]);
        assert_eq!(visible(&Mine::On(On::Group("picture".into()))), [1, 2]);
        let counts = lines(&groups(), &all, &Mine::On(On::All));
        assert_eq!((counts[0].count, counts[1].count), (2, 1));
    }

    #[test]
    fn it_is_remembered() {
        for text in [
            "all",
            "updates",
            "group:picture",
            "effect",
            "effect/stylize",
        ] {
            assert_eq!(Mine::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Mine::parse(""), None);
    }

    #[test]
    fn it_opens_where_the_most_are_and_counts_each_once() {
        let all = [
            entry("a", "script", 0, 0),
            entry("b", "effect", 0, 0),
            entry("c", "script", 0, 0),
        ];
        let groups = groups();
        assert_eq!(most(&groups, &all), Mine::On(On::Kind("script".into())));
        assert_eq!(
            most(&groups, &all[..2]),
            Mine::On(On::Kind("effect".into()))
        );
        assert_eq!(most(&groups, &[]), Mine::On(On::All));
        let lines = lines(&groups, &all, &Mine::On(On::All));
        let lines: Vec<_> = lines.iter().map(|l| (l.title.as_str(), l.count)).collect();
        assert_eq!(lines, [("Picture", 1), ("Tools", 2)]);
        assert_eq!(Words::new("X", []).get(), "X");
    }
}
