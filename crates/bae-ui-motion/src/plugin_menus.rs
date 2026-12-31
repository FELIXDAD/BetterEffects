//! The commands AE's general plug-ins put into the menus (AEGP_InsertMenuCommand), where AE has
//! them: in the menu the plug-in named, at its top or bottom, by its name among the others, or
//! below one of AE's own commands. Chosen, a command runs in the plug-in's process
//! ([`bae_aex::stay`]).

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use bae_app::{Owner, Registry};
use bae_catalog::{self as catalog, Node};
use bae_ui::menu::{MenuItemSpec, MenuPos};
use bae_ui::{ActionHandler, Invocation, PanelContext};
use serde_json::json;

pub(crate) const CHOOSE: &str = "motion.plugin.command";
/// How the ids of the menu items begin.
const ITEM: &str = "motion.plugin.command.";

// Outside the static catalog (u32). These numbers go through JavaScript
// Number and the same u64 Waits as the other commands. Never recycle them.
const FIRST: u64 = 1 << 32;
static NEXT: AtomicU64 = AtomicU64::new(FIRST);

type Items = bae_app::RegistrySnapshot<MenuItemSpec>;

/// The first registered namesake wins, even while greyed.
pub(crate) fn script_number(items: &Items, name: &str) -> Option<u64> {
    items.iter().find_map(|e| {
        let spec = e.item();
        if spec.action != CHOOSE || (spec.title != name && spec.display_title() != name) {
            return None;
        }
        e.id().strip_prefix(ITEM)?.parse().ok()
    })
}

pub(crate) fn script_item(items: &Items, id: u64) -> Option<&MenuItemSpec> {
    if id < FIRST {
        return None;
    }
    let spec = items.get(&format!("{ITEM}{id}"))?;
    (spec.action == CHOOSE).then_some(spec.as_ref())
}

/// Where AE's menu `menu` (AEGP_MenuID) is.
fn path_of(menu: i32) -> &'static [&'static str] {
    match menu {
        1 => &["Help"],
        2 => &["File"],
        3 => &["Edit"],
        4 => &["Composition"],
        5 => &["Layer"],
        6 => &["Effect"],
        9 => &["Animation", "Keyframe Assistant"],
        10 => &["File", "Import"],
        11 => &["Composition", "Save Frame As"],
        // (On a Mac AE's settings are elsewhere, and nobody looks for a plug-in there.)
        12 if cfg!(windows) => &["Edit", "Preferences"],
        12 => &["Edit"],
        13 => &["File", "Export"],
        14 => &["Animation"],
        15 => &["Edit", "Purge"],
        16 => &["File", "New"],
        // Window and its floating ones, and what is none.
        _ => &["Window"],
    }
}

/// The entries of the menu at `path`, and the places of the submenus on the way.
fn menu_at(path: &[&str]) -> Option<(&'static [Node], Vec<MenuPos>)> {
    let (top, below) = path.split_first()?;
    let mut nodes = catalog::menus().iter().find(|(t, _)| t == top)?.1;
    let mut places = Vec::new();
    for title in below {
        let (sub, place) = places_in(nodes).find_map(|(node, place)| match node {
            Node::Submenu(sub) if sub.title == *title && sub.platform.current() => {
                Some((sub, place))
            }
            _ => None,
        })?;
        nodes = sub.children;
        places.push(place);
    }
    Some((nodes, places))
}

/// `nodes` with their places, as [`crate::menus`] counts them.
fn places_in(nodes: &'static [Node]) -> impl Iterator<Item = (&'static Node, MenuPos)> {
    let mut group = 0;
    nodes.iter().zip(1..).map(move |(node, order)| {
        let place = MenuPos::new(group, order);
        group += i32::from(matches!(node, Node::Separator));
        (node, place)
    })
}

/// Where a command goes in a menu with `nodes`: `after` as AE has it, the `nth` of the
/// plug-ins'.
fn place(nodes: &'static [Node], after: i32, nth: i32) -> MenuPos {
    let last = places_in(nodes).last().map_or(0, |(_, p)| p.group);
    let bottom = MenuPos::new(last, 10_000 + nth);
    match after {
        0 => MenuPos::new(0, nth - 10_000),
        -1 => bottom,
        // By its name, where the menu goes by names.
        -2 => {
            let sorted = |(node, place): (&Node, MenuPos)| {
                matches!(node, Node::Item(it) if it.sorted).then_some(place.group)
            };
            let group = places_in(nodes).find_map(sorted);
            group.map_or(bottom, |g| MenuPos::new(g, nth).sorted())
        }
        // (Of the same place, what comes later is below.)
        number => {
            let below = |(node, place): (&Node, MenuPos)| {
                matches!(node, Node::Item(it) if it.ae as i64 == i64::from(number)).then_some(place)
            };
            places_in(nodes).find_map(below).unwrap_or(bottom)
        }
    }
}

/// The entry of `nodes` that stands for a command of a plug-in AE comes with (Mocha's), greyed
/// while nobody runs it: called `name`, and where it is.
fn stands_for(nodes: &'static [Node], name: &str) -> Option<MenuPos> {
    places_in(nodes).find_map(|(node, place)| match node {
        Node::Item(it) if it.title == name && it.status == catalog::Status::Adobe => {
            Some(if it.sorted { place.sorted() } else { place })
        }
        _ => None,
    })
}

/// The commands of `menus`, and the ids of the entries that stood for them.
fn items(
    menus: &[bae_aex::stay::Menu],
    previous: &Items,
) -> (Vec<(String, MenuItemSpec)>, Vec<String>) {
    let (mut out, mut taken) = (Vec::new(), Vec::new());
    let mut existing: Vec<_> = previous
        .iter()
        .filter(|e| e.id().starts_with(ITEM))
        .collect();
    for menu in menus {
        for (nth, c) in menu.commands.iter().enumerate() {
            let path = path_of(c.menu);
            let Some((nodes, mut at)) = menu_at(path) else {
                continue;
            };
            let name = c.name.trim();
            let own = stands_for(nodes, name);
            at.push(own.unwrap_or_else(|| place(nodes, c.after, nth as i32)));
            if own.is_some() {
                taken.push(crate::menus::item_id(path, name));
            }
            let (plugin, effect, id) = (menu.plugin.clone(), menu.effect, c.id);
            let checked = plugin.clone();
            let mut params = json!({ "plugin": menu.plugin, "id": id });
            if let Some(index) = effect {
                params["effect"] = index.into();
            }
            let spec = MenuItemSpec::new(path, name, CHOOSE)
                .params(params)
                .workspace(crate::menus::WORKSPACE)
                .at(at)
                .beside_its_namesakes()
                .enabled_when(move |_| bae_aex::stay::command_state(&plugin, effect, id).0)
                .checked_when(move |_| bae_aex::stay::command_state(&checked, effect, id).1);
            // Refreshes can rename or move an item. Its identity is the
            // file, optional effect index and command, never the title or position.
            let id = match existing.iter().position(|e| e.item().params == spec.params) {
                Some(i) => existing.remove(i).id().to_string(),
                None => format!("{ITEM}{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            };
            out.push((id, spec));
        }
    }
    (out, taken)
}

pub fn check_usage(stage: &bae_model::Stage) {
    bae_aex::stay::menu_usage(|| crate::effects_in_use::used_effects(stage));
}

/// Has `menu` show the commands plug-ins have now, if they are others than last time.
pub fn refresh(menu: &Registry<MenuItemSpec>, owner: &Owner) {
    static SHOWN: AtomicU64 = AtomicU64::new(0);
    if bae_aex::stay::menus_number() == SHOWN.load(Ordering::Relaxed) {
        return;
    }
    let (number, menus) = bae_aex::stay::menus();
    SHOWN.store(number, Ordering::Relaxed);
    put(menu, owner, &menus);
}

/// Has `menu` show the commands of `menus`, and no others of plug-ins.
fn put(menu: &Registry<MenuItemSpec>, owner: &Owner, menus: &[bae_aex::stay::Menu]) {
    /// The entries that are not there while a plug-in has them.
    static TAKEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let old = menu.snapshot();
    let (new, taken) = items(menus, &old);
    let old = old.iter().map(|e| e.id().to_string());
    let old: Vec<String> = old.filter(|id| id.starts_with(ITEM)).collect();
    let before = std::mem::replace(&mut *TAKEN.lock().unwrap(), taken.clone());
    // (Those whose plug-in is gone come back.)
    let mut back = Vec::new();
    if before.iter().any(|id| !taken.contains(id)) {
        back = crate::menus::items();
        back.retain(|(id, _)| before.contains(id) && !taken.contains(id));
    }
    menu.batch(|tx| {
        for id in old.iter().chain(&taken) {
            tx.unregister(id);
        }
        for (id, spec) in back.into_iter().chain(new) {
            let _ = tx.register(owner.clone(), id, spec);
        }
    });
}

/// Runs the commands.
pub(crate) struct PluginCommands;

impl ActionHandler for PluginCommands {
    fn actions(&self) -> Vec<String> {
        vec![CHOOSE.to_owned()]
    }

    fn workspace(&self) -> Option<&str> {
        Some(crate::menus::WORKSPACE)
    }

    fn handle(&self, inv: &Invocation, cx: &mut PanelContext<'_>) -> bool {
        // A non-waiting script posts just the number. Resolve it here, after
        // the run, so an unload or a change to the selection takes effect.
        let resolved;
        let inv = if let Some(number) = inv.params["script_menu"].as_u64() {
            let Some(menus) = cx.resources.get::<crate::script_services::Menus>() else {
                return true;
            };
            let Some(command) = menus.plugin_command(cx.stage, cx.resources, number) else {
                return true;
            };
            resolved = command;
            &resolved
        } else {
            inv
        };
        let plugin = inv.params.get("plugin").and_then(|p| p.as_str());
        let id = inv.params.get("id").and_then(serde_json::Value::as_i64);
        let (Some(plugin), Some(id)) = (plugin, id) else {
            return false;
        };
        let effect = match inv.params.get("effect") {
            None => None,
            Some(v) => {
                let Some(index) = v.as_u64().and_then(|n| u32::try_from(n).ok()) else {
                    return false;
                };
                Some(index)
            }
        };
        bae_aex::stay::choose_command(Path::new(plugin), effect, id as i32);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use bae_aex::stay::MenuCommand;

    /// A command is where AE puts it: in the menu and at the place the plug-in named.
    #[test]
    fn commands_are_where_ae_has_them() {
        let command = |id, name: &str, menu, after| MenuCommand {
            id,
            name: name.into(),
            menu,
            after,
            enabled: true,
            checked: false,
        };
        // Below Info (524298), at the bottom of the Edit menu, at the top of the Layer menu.
        let menus = [bae_aex::stay::Menu {
            plugin: PathBuf::from("/x/One.plugin"),
            effect: None,
            commands: vec![
                command(1, "One", 7, -2),
                command(2, "Two", 7, 524_298),
                command(3, "Three", 3, -1),
                command(4, "Four", 5, 0),
                command(5, "Five", 10, -1),
                command(6, "Six", 99, -1),
            ],
        }];
        let (all, taken) = items(&menus, &Registry::default().snapshot());
        assert!(taken.is_empty(), "{taken:?}");
        let of = |nth: usize| &all[nth].1;
        assert_eq!(all.len(), 6);
        assert_eq!(of(0).path, ["Window"]);
        assert!(of(0).levels[0].sorted);
        let (nodes, _) = menu_at(&["Window"]).unwrap();
        let info = places_in(nodes)
            .find(|(n, _)| matches!(n, Node::Item(it) if it.title == "Info"))
            .unwrap()
            .1;
        assert_eq!((of(1).group, of(1).order), (info.group, info.order));
        assert_eq!(of(2).path, ["Edit"]);
        assert!(of(2).order > 1000 && of(3).order < 0);
        assert_eq!(of(4).path, ["File", "Import"]);
        assert_eq!(of(4).levels.len(), 2);
        assert_eq!(of(5).path, ["Window"]);
        let path = menus[0].plugin.to_str();
        assert_eq!(of(0).params["plugin"].as_str(), path);
    }

    /// Real script session through its menu wait. No native plug-in is run.
    #[test]
    fn scripts_resolve_live_commands_and_never_redirect_an_old_number() {
        use crate::script_services::Menus;
        use bae_model::{AuthorId, CommandRegistry, DynCommand, Stage, UndoGroup};
        let mut builder = bae_app::AppBuilder::new();
        builder.insert_resource(crate::SharedRenderQueue::default());
        builder.add_module(bae_script::ScriptModule);
        crate::script_services::install(&mut builder);
        let mut app = builder.build();
        let registry = app.registry::<MenuItemSpec>();
        let mut commands = CommandRegistry::with_builtins();
        commands
            .register_dyn(
                app.registry::<dyn DynCommand>()
                    .get(bae_script::RUN_SCRIPT)
                    .unwrap(),
            )
            .unwrap();

        // Simulate the resident's enabled flag while using the real menu entries.
        let enabled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let one = |file: &str, name: &str| bae_aex::stay::Menu {
            plugin: PathBuf::from(file),
            effect: None,
            commands: vec![MenuCommand {
                id: 8,
                name: name.into(),
                menu: 5,
                after: -1,
                ..Default::default()
            }],
        };
        let refresh = |menus: &[bae_aex::stay::Menu]| {
            let previous = registry.snapshot();
            let (entries, _) = items(menus, &previous);
            for e in previous.iter() {
                registry.unregister(e.id());
            }
            for (id, spec) in entries {
                let flag = enabled.clone();
                registry
                    .register(
                        Owner::plugin("test"),
                        id,
                        spec.enabled_when(move |_| flag.load(Ordering::Relaxed)),
                    )
                    .unwrap();
            }
        };
        let a = one("one.plugin", "Test Size");
        let b = one("two.plugin", "Test Size");
        refresh(&[a.clone(), b.clone(), one("copy.plugin", "Copy")]);
        let mut stage = Stage::new();
        let author = AuthorId::new("user:test").unwrap();
        let run = |stage: &mut Stage, args| {
            let report = commands
                .execute(stage, &author, bae_script::RUN_SCRIPT, args)
                .unwrap()
                .output;
            assert!(report["error"].is_null(), "{report}");
            report
        };
        let mut params = json!({"waits":true,"session":"menu","source":r#"
            var chosen = app.findMenuCommandId("Test Size");
            app.executeCommand(chosen);
            [chosen,app.findMenuCommandId("Copy")].join(",")
        "#});
        let report = run(&mut stage, params.clone());
        let wait: bae_script::Waits = serde_json::from_value(report["waits"].clone()).unwrap();
        let id = wait.menu;
        let menus = app.resource::<Menus>().unwrap();
        let chosen =
            |stage: &Stage, number| menus.chosen(stage, app.resources(), number, UndoGroup::new());
        let inv = chosen(&stage, id).unwrap();
        assert_eq!(inv.id, CHOOSE);
        assert_eq!(inv.params["plugin"], "one.plugin");
        assert_eq!(inv.params["id"], 8);
        wait.goes_on(&mut params);
        let copy = bae_catalog::script::menu_item(&|i| i.title == "Copy").unwrap();
        assert_eq!(
            run(&mut stage, params)["result"],
            format!("{id},{}", bae_catalog::script::script_id(&copy))
        );

        enabled.store(false, Ordering::Relaxed);
        assert!(chosen(&stage, id).is_none());
        enabled.store(true, Ordering::Relaxed);
        refresh(&[b.clone(), one("one.plugin", "Renamed")]);
        assert_eq!(chosen(&stage, id).unwrap().params["plugin"], "one.plugin");
        let other = script_number(&registry.snapshot(), "Test Size").unwrap();
        assert_ne!(other, id);
        refresh(&[b]);
        assert!(chosen(&stage, id).is_none());
        assert_eq!(
            chosen(&stage, other).unwrap().params["plugin"],
            "two.plugin"
        );
        refresh(&[a]);
        assert!(chosen(&stage, id).is_none());
        assert!(chosen(&stage, other).is_none());
        refresh(&[]);
        assert!(script_number(&registry.snapshot(), "Test Size").is_none());

        // The file, command id and even the title can all be identical.
        // On refresh, selecting by an old number must still reach effect 0.
        let effect = |index| bae_aex::stay::Menu {
            effect: Some(index),
            ..one("one.plugin", "Tools Window")
        };
        let resident = one("one.plugin", "Resident");
        refresh(&[effect(0), effect(1), resident.clone()]);
        let mut args = json!({"waits":true,"session":"effect","source":r#"
            var command = app.findMenuCommandId("Tools Window");
            app.executeCommand(command);
            command
        "#});
        let report = run(&mut stage, args.clone());
        let wait: bae_script::Waits = serde_json::from_value(report["waits"].clone()).unwrap();
        let zero = wait.menu;
        let target = chosen(&stage, zero).unwrap();
        assert_eq!(target.id, CHOOSE);
        assert_eq!(target.params["plugin"], "one.plugin");
        assert_eq!(target.params["effect"], 0);
        assert_eq!(target.params["id"], 8);
        wait.goes_on(&mut args);
        assert_eq!(run(&mut stage, args)["result"], zero);
        refresh(&[resident, effect(1), effect(0)]);
        let first = script_number(&registry.snapshot(), "Tools Window").unwrap();
        assert_ne!(first, zero);
        assert_eq!(chosen(&stage, first).unwrap().params["effect"], 1);
        assert_eq!(chosen(&stage, zero).unwrap().params["effect"], 0);
        enabled.store(false, Ordering::Relaxed);
        assert!(chosen(&stage, zero).is_none());
        enabled.store(true, Ordering::Relaxed);
        refresh(&[effect(1)]);
        assert!(chosen(&stage, zero).is_none());
        assert_eq!(chosen(&stage, first).unwrap().params["effect"], 1);
    }

    /// The names in the menu at `path`, as the menu bar shows them.
    fn shown(menu: &Registry<MenuItemSpec>, path: &[&str]) -> Vec<String> {
        use bae_ui::menu::{MenuEntry, build_menus_localized};
        let tree = build_menus_localized(&menu.snapshot(), "motion", &str::to_owned);
        let top = tree.menus.into_iter().find(|(top, _)| top == path[0]);
        let mut entries = top.unwrap().1;
        for sub in &path[1..] {
            let mut all = entries.into_iter();
            entries = all
                .find_map(|e| match e {
                    MenuEntry::Submenu { title, entries } if title == *sub => Some(entries),
                    _ => None,
                })
                .unwrap();
        }
        let names = entries.into_iter().map(|e| match e {
            MenuEntry::Item { id, spec } if id.starts_with(ITEM) => format!("* {}", spec.title),
            MenuEntry::Item { spec, .. } => spec.title.clone(),
            MenuEntry::Separator => "-".into(),
            MenuEntry::Submenu { title, .. } => title,
        });
        names.collect()
    }

    /// They come up at the top, at the bottom, by their names and below another; Mocha's
    /// instead of the grey one that stands there without it, which comes back.
    #[test]
    fn the_menu_bar_shows_them_there() {
        let menu = Registry::<MenuItemSpec>::default();
        let owner = Owner::plugin("test");
        for (id, spec) in crate::menus::items() {
            let _ = menu.register(owner.clone(), id, spec);
        }
        let before = shown(&menu, &["Animation"]);
        let command = |name: &str, menu, after| MenuCommand {
            name: name.into(),
            menu,
            after,
            ..Default::default()
        };
        let one = bae_aex::stay::Menu {
            plugin: PathBuf::from("/x/One.plugin"),
            effect: None,
            commands: vec![
                command("At the Top", 5, 0),
                command("At the Bottom", 5, -1),
                command("Infos", 7, -2),
                command("Below", 3, 196_644),
                command("Below Too", 3, 196_644),
                command("An Import", 10, -1),
                command("Track in Boris FX Mocha", 14, -2),
            ],
        };
        put(&menu, &owner, &[one]);
        let layer = shown(&menu, &["Layer"]);
        assert_eq!(layer[0], "* At the Top");
        assert_eq!(layer.last().unwrap(), "* At the Bottom");
        assert_ne!(layer[layer.len() - 2], "-");
        let follows = |all: &[String], name: &str| {
            let at = all.iter().position(|n| n == name).unwrap();
            all[at + 1].clone()
        };
        assert_eq!(follows(&shown(&menu, &["Window"]), "Info"), "* Infos");
        let edit = shown(&menu, &["Edit"]);
        assert_eq!(follows(&edit, "Paste Mocha Mask"), "* Below");
        assert_eq!(follows(&edit, "* Below"), "* Below Too");
        let import = shown(&menu, &["File", "Import"]);
        assert_eq!(import.last().unwrap(), "* An Import");
        let animation = shown(&menu, &["Animation"]);
        let taken = |n: &String| n.trim_start_matches("* ").to_owned();
        assert_eq!(animation.iter().map(taken).collect::<Vec<_>>(), before);
        assert!(animation.contains(&"* Track in Boris FX Mocha".to_owned()));
        put(&menu, &owner, &[]);
        assert_eq!(shown(&menu, &["Animation"]), before);
    }
}
