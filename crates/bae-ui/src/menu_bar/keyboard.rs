//! The menu bar with the keyboard, as a Windows menu bar works: Alt alone goes
//! to the bar, Alt with a title's underlined letter opens its menu; the arrows,
//! Enter, Esc and the underlined letters go on from there. While a menu is open
//! (also one the pointer opened) or a title is lit, every key goes to the menus.
//!
//! F10 is not one of these keys: it is a shortcut in AE (Switch to 3D View A).
//!
//! On Windows the system says when Alt was pressed alone and with which letter
//! ([`MenuBar::enter`]): it knows of what egui does not hear, and AltGr. Elsewhere
//! that is read from egui's events.

use egui::{Context, Event, FocusDirection, Id, Key, Modifiers, Popup};

use super::{Label, Line, MORE, MenuBar, Place, Title, spoken};
use crate::keymap::Keymap;

/// How the menu bar gets the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// Alt pressed and released alone: to the bar, or out of the menus.
    Bar,
    /// Alt with a letter: to the menu that has it underlined.
    Letter(char),
}

/// What the keyboard has of the menu bar besides the open menu ([`Place`]).
#[derive(Debug)]
pub(super) struct Keyboard {
    /// The title that has the keyboard while no menu is open.
    pub on_title: Option<usize>,
    /// The menus are used with the keyboard: letters are underlined.
    letters: bool,
    /// Asked for since the last pass.
    entered: Vec<Enter>,
    /// Letters that are shortcuts with Alt: they open no menu.
    shortcuts: Vec<char>,
    /// Read Alt from egui's events.
    hears_alt: bool,
    /// Alt is down and was pressed alone: nothing else came since.
    alt_alone: bool,
    /// Alt is down.
    alt_down: bool,
    /// A mouse button is down: Alt is for what is dragged.
    dragging: bool,
    /// What has the focus in the window; it keeps it while a menu is open.
    focused: Option<Id>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Keyboard {
            on_title: None,
            letters: false,
            entered: Vec::new(),
            shortcuts: Vec::new(),
            hears_alt: cfg!(not(windows)),
            alt_alone: false,
            alt_down: false,
            dragging: false,
            focused: None,
        }
    }
}

impl Keyboard {
    /// As on Linux, for tests on any system.
    #[cfg(test)]
    pub fn hearing_alt() -> Self {
        Keyboard {
            hears_alt: true,
            ..Keyboard::default()
        }
    }

    /// Whether the letters to press are underlined: while Alt is down, and
    /// while the menus are used with the keyboard.
    pub fn letters(&self, ctx: &Context) -> bool {
        self.letters || ctx.input(|i| only_alt(i.modifiers))
    }

    /// What Alt did with `event`, where egui's events tell.
    fn alt(&mut self, event: &Event, bar: &Bar<'_>) -> Option<Enter> {
        match event {
            Event::ModifiersChanged(now) => {
                let (was_down, was_alone) = (self.alt_down, self.alt_alone);
                self.alt_down = now.alt;
                self.alt_alone = only_alt(*now) && (!was_down || was_alone) && !self.dragging;
                (was_alone && !now.any()).then_some(Enter::Bar)
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                self.alt_alone = false;
                let c = letter(*key).filter(|_| only_alt(*modifiers))?;
                (!self.shortcuts.contains(&c) && bar.title_with(c).is_some())
                    .then_some(Enter::Letter(c))
            }
            // Alt with a drag, a click or the wheel is not for the menus, nor
            // is the Alt of Alt+Tab.
            Event::PointerButton { .. }
            | Event::MouseWheel { .. }
            | Event::Zoom(_)
            | Event::WindowFocused(_) => {
                self.alt_alone = false;
                None
            }
            _ => None,
        }
    }
}

/// The menu bar as it is drawn now.
pub(super) struct Bar<'a> {
    pub titles: &'a [Title],
    /// How many titles there is room for; the others are in [`MORE`].
    pub shown: usize,
    /// The lines of a title's menu, or of [`MORE`]'s.
    pub lines: &'a dyn Fn(usize) -> Vec<Line>,
}

impl Bar<'_> {
    /// The titles that can be gone to, left to right.
    fn stops(&self) -> Vec<usize> {
        let (shown, more) = self.titles.split_at(self.shown.min(self.titles.len()));
        let mut stops: Vec<usize> = (0..shown.len()).filter(|&i| shown[i].enabled).collect();
        if more.iter().any(|t| t.enabled) {
            stops.push(MORE);
        }
        stops
    }

    /// The title beside `title`, to the right or the left, around the ends.
    fn beside(&self, title: usize, right: bool) -> Option<usize> {
        let stops = self.stops();
        beside(&stops, stops.iter().position(|&s| s == title), right)
    }

    /// The title Alt+`c` opens: the one with that letter underlined, else one
    /// without an underlined letter that begins with it.
    fn title_with(&self, c: char) -> Option<usize> {
        let texts = self.titles.iter().map(|t| t.text.as_str());
        let found = with_letter(texts.enumerate(), c);
        found.into_iter().find(|&i| self.titles[i].enabled)
    }
}

impl MenuBar {
    /// The menu bar gets the keyboard. For the shell on Windows, which hears of
    /// it from the system (`WM_SYSCOMMAND` with `SC_KEYMENU`).
    pub fn enter(&mut self, how: Enter) {
        self.keyboard.entered.push(how);
    }

    /// The shortcuts are those of `keymap` now: Alt with a letter that is one
    /// of them opens no menu (Alt+W is the Roto Brush). On Windows the shell
    /// keeps such a letter from the system instead.
    pub fn leave_to_shortcuts(&mut self, keymap: &Keymap) {
        let chords = keymap.bindings.iter().map(|b| &b.chord);
        let alone = chords.filter(|c| c.alt && !(c.command || c.mac_ctrl || c.shift));
        self.keyboard.shortcuts = alone.filter_map(|c| letter(c.key)).collect();
    }

    /// Takes the keys that are for the menus out of this pass's events and does
    /// what they say. The id of the item that was chosen.
    pub(super) fn keys(&mut self, ctx: &Context, bar: &Bar<'_>) -> Option<String> {
        let was_open = self.is_open();
        let focused = ctx.memory(|m| m.focused());
        if !was_open {
            self.keyboard.focused = focused;
        } else if let Some(id) = self.keyboard.focused
            && focused.is_none()
        {
            // egui took it on Esc, when the pass began.
            ctx.memory_mut(|m| m.request_focus(id));
        }
        self.keyboard.dragging = ctx.input(|i| i.pointer.any_down());
        for how in std::mem::take(&mut self.keyboard.entered) {
            self.go(how, bar);
        }
        if !self.is_open() && !self.keyboard.hears_alt {
            return None;
        }
        let chosen = self.take_keys(ctx, bar);
        if self.is_open() {
            if !was_open {
                Popup::close_all(ctx);
            }
            spoken::open(ctx);
        }
        chosen
    }

    fn take_keys(&mut self, ctx: &Context, bar: &Bar<'_>) -> Option<String> {
        let events = ctx.input_mut(|i| std::mem::take(&mut i.events));
        let mut kept = Vec::with_capacity(events.len());
        let mut chosen = None;
        // Until the pass is over also after the menus closed: a letter that chose
        // an item comes once more as text.
        let mut ours = self.is_open();
        for event in events {
            if chosen.is_none() {
                chosen = self.hear(&event, bar);
                ours |= self.is_open();
            }
            let key = matches!(
                event,
                Event::Key { .. }
                    | Event::Text(_)
                    | Event::Copy
                    | Event::Cut
                    | Event::Paste(_)
                    | Event::Ime(_)
            );
            if !(ours && key) {
                kept.push(event);
            }
        }
        ctx.input_mut(|i| i.events = kept);
        if ours {
            // egui read Tab and the arrows when the pass began.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        }
        chosen
    }

    /// What one event says; the id of the item it chose.
    fn hear(&mut self, event: &Event, bar: &Bar<'_>) -> Option<String> {
        if self.keyboard.hears_alt
            && let Some(how) = self.keyboard.alt(event, bar)
        {
            self.go(how, bar);
            return None;
        }
        match event {
            Event::WindowFocused(false) => self.leave(),
            // The press goes on to what it hit; an open menu sees to it itself.
            Event::PointerButton { pressed: true, .. } if self.keyboard.on_title.is_some() => {
                self.leave();
            }
            Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if self.is_open() && (!modifiers.any() || modifiers.shift_only()) => {
                return self.press(*key, *repeat, bar);
            }
            _ => {}
        }
        None
    }

    /// Alt, alone or with a letter.
    fn go(&mut self, how: Enter, bar: &Bar<'_>) {
        match how {
            _ if self.keyboard.dragging => {}
            Enter::Bar if self.is_open() => self.leave(),
            Enter::Bar => {
                self.keyboard.on_title = bar.stops().first().copied();
                self.keyboard.letters = self.keyboard.on_title.is_some();
                self.by_pointer = false;
            }
            Enter::Letter(c) => {
                if let Some(title) = bar.title_with(lower(c)) {
                    self.open(title, bar);
                }
            }
        }
    }

    /// Out of the menus.
    pub(super) fn leave(&mut self) {
        self.place = None;
        self.keyboard.on_title = None;
        self.keyboard.letters = false;
    }

    /// Opens the menu of `title`, its first line lit.
    fn open(&mut self, title: usize, bar: &Bar<'_>) {
        let (title, mut lit, open) = if title != MORE && title >= bar.shown {
            (MORE, vec![title - bar.shown], 1)
        } else {
            (title, Vec::new(), 0)
        };
        let lines = (bar.lines)(title);
        lit.extend(level(&lines, &lit).and_then(|l| stops(l).first().copied()));
        self.place = Some(Place { title, lit, open });
        self.by_pointer = false;
        self.keyboard.on_title = None;
        self.keyboard.letters = true;
    }

    /// A key while a menu is open or a title is lit; the id of the item it chose.
    fn press(&mut self, key: Key, repeat: bool, bar: &Bar<'_>) -> Option<String> {
        self.by_pointer = false;
        let by_keys = std::mem::replace(&mut self.keyboard.letters, true);
        let arrow = matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
        );
        if repeat && !arrow {
            return None;
        }
        let Some(mut at) = self.place.take() else {
            self.press_on_title(key, bar);
            return None;
        };
        let lines = (bar.lines)(at.title);
        let Some(level) = level(&lines, at.lit.get(..at.open).unwrap_or(&[])) else {
            // The menu has other lines than when this was lit.
            (at.lit, at.open) = (Vec::new(), 0);
            self.place = Some(at);
            return None;
        };
        let stops = stops(level);
        // Not one that can be lit: the menu has other lines than it had.
        let lit = at.lit.get(at.open).copied().filter(|i| stops.contains(i));
        let mut to = |line: Option<usize>| {
            if let Some(line) = line {
                at.lit.truncate(at.open);
                at.lit.push(line);
            }
        };
        let on = stops.iter().position(|&s| Some(s) == lit);
        match key {
            Key::ArrowDown => to(beside(&stops, on, true)),
            Key::ArrowUp => to(beside(&stops, on, false)),
            Key::Home => to(stops.first().copied()),
            Key::End => to(stops.last().copied()),
            Key::ArrowRight => {
                if !into(&mut at, level) {
                    if let Some(title) = bar.beside(at.title, true) {
                        self.open(title, bar);
                    }
                    return None;
                }
            }
            Key::ArrowLeft if at.open == 0 => {
                if let Some(title) = bar.beside(at.title, false) {
                    self.open(title, bar);
                }
                return None;
            }
            Key::Escape if at.open == 0 => {
                // Back to the bar, as Alt got here; a click did not come from it.
                if by_keys {
                    self.keyboard.on_title = Some(at.title);
                } else {
                    self.leave();
                }
                return None;
            }
            Key::ArrowLeft | Key::Escape => {
                at.lit.truncate(at.open);
                at.open -= 1;
            }
            Key::Enter | Key::Space => {
                if let Some(id) = choose(&mut at, level) {
                    self.leave();
                    return Some(id);
                }
            }
            _ => {
                let texts = level.iter().enumerate();
                let texts = texts.filter_map(|(i, l)| Some((i, l.text()?)));
                let found = letter(key).map_or(Vec::new(), |c| with_letter(texts, c));
                let on = found.iter().position(|&s| Some(s) == lit);
                to(beside(&found, on, true));
                if found.len() == 1
                    && let Some(id) = choose(&mut at, level)
                {
                    self.leave();
                    return Some(id);
                }
            }
        }
        self.place = Some(at);
        None
    }

    /// A key while a title is lit and no menu is open.
    fn press_on_title(&mut self, key: Key, bar: &Bar<'_>) {
        let Some(title) = self.keyboard.on_title else {
            return;
        };
        let to = |to: Option<usize>| to.or(Some(title));
        match key {
            Key::ArrowLeft => self.keyboard.on_title = to(bar.beside(title, false)),
            Key::ArrowRight => self.keyboard.on_title = to(bar.beside(title, true)),
            Key::Home => self.keyboard.on_title = to(bar.stops().first().copied()),
            Key::End => self.keyboard.on_title = to(bar.stops().last().copied()),
            Key::ArrowDown | Key::ArrowUp | Key::Enter | Key::Space => self.open(title, bar),
            Key::Escape => self.leave(),
            _ => {
                if let Some(title) = letter(key).and_then(|c| bar.title_with(c)) {
                    self.open(title, bar);
                }
            }
        }
    }
}

impl Line {
    /// The text of an item or a submenu.
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Line::Separator => None,
            Line::Item { text, .. } | Line::Submenu { text, .. } => Some(text),
        }
    }
}

/// The lines `path` leads to: each a line whose submenu is gone into.
fn level<'a>(lines: &'a [Line], path: &[usize]) -> Option<&'a [Line]> {
    path.iter()
        .try_fold(lines, |lines, &i| match lines.get(i)? {
            Line::Submenu { lines, .. } => Some(lines.as_slice()),
            _ => None,
        })
}

/// The lines that can be lit. A greyed one can be, as in Windows' menus: a
/// screen reader says that it is there.
fn stops(lines: &[Line]) -> Vec<usize> {
    let lines = lines.iter().enumerate();
    lines
        .filter(|(_, l)| l.text().is_some())
        .map(|(i, _)| i)
        .collect()
}

/// The one after (`forward`) or before the one at `on`, around the ends; the
/// first or the last when none is lit.
fn beside(of: &[usize], on: Option<usize>, forward: bool) -> Option<usize> {
    let last = of.len().checked_sub(1)?;
    let to = match (on, forward) {
        (Some(i), true) if i < last => i + 1,
        (Some(i), false) if i > 0 => i - 1,
        (_, true) => 0,
        (_, false) => last,
    };
    of.get(to).copied()
}

/// Opens the submenu of the lit line of `level`, its first line lit; `false` if
/// it has none.
fn into(at: &mut Place, level: &[Line]) -> bool {
    let line = at.lit.get(at.open).and_then(|&i| level.get(i));
    let Some(Line::Submenu {
        enabled: true,
        lines,
        ..
    }) = line
    else {
        return false;
    };
    at.open += 1;
    at.lit.extend(stops(lines).first());
    true
}

/// Enter on the lit line of `level`: the id of an item, or into a submenu.
fn choose(at: &mut Place, level: &[Line]) -> Option<String> {
    let line = at.lit.get(at.open).and_then(|&i| level.get(i))?;
    if let Line::Item {
        id, enabled: true, ..
    } = line
    {
        return Some(id.clone());
    }
    into(at, level);
    None
}

fn only_alt(m: Modifiers) -> bool {
    m.alt && !(m.ctrl || m.shift || m.command || m.mac_cmd)
}

/// The letter or digit on `key`.
fn letter(key: Key) -> Option<char> {
    let mut name = key.symbol_or_name().chars();
    let c = name.next().filter(|c| c.is_ascii_alphanumeric())?;
    name.next().is_none().then_some(lower(c))
}

fn lower(c: char) -> char {
    c.to_ascii_lowercase()
}

/// Which of `texts` the letter `c` is for: those that have it underlined, else
/// those without an underlined letter that begin with it.
fn with_letter<'a>(texts: impl Iterator<Item = (usize, &'a str)>, c: char) -> Vec<usize> {
    let (mut marked, mut first) = (Vec::new(), Vec::new());
    for (i, text) in texts {
        match underlined(text) {
            Some(u) if u == c => marked.push(i),
            Some(_) => {}
            None if text.chars().next().map(lower) == Some(c) => first.push(i),
            None => {}
        }
    }
    if marked.is_empty() { first } else { marked }
}

/// The letter that is underlined in `text`, in lower case.
pub(super) fn underlined(text: &str) -> Option<char> {
    let label = Label::new(text);
    label.text[label.letter?].chars().next().map(lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(text: &str) -> Line {
        Line::Item {
            id: format!("id:{}", text.replace('&', "")),
            text: text.to_owned(),
            enabled: true,
            checked: None,
            keys: None,
        }
    }

    fn grey(text: &str) -> Line {
        match item(text) {
            Line::Item { id, text, .. } => Line::Item {
                id,
                text,
                enabled: false,
                checked: None,
                keys: None,
            },
            other => other,
        }
    }

    fn sub(text: &str, lines: Vec<Line>) -> Line {
        Line::Submenu {
            text: text.to_owned(),
            enabled: true,
            lines,
        }
    }

    fn titles() -> Vec<Title> {
        [
            ("&File", true),
            ("&Edit", true),
            ("Grey (&G)", false),
            ("&Layer", true),
            ("Window", true),
        ]
        .map(|(text, enabled)| Title {
            text: text.to_owned(),
            enabled,
        })
        .into()
    }

    fn lines(title: usize, shown: usize) -> Vec<Line> {
        match title {
            0 => vec![
                item("&New"),
                sub("New &From", vec![item("&Comp"), item("&Footage")]),
                Line::Separator,
                grey("&Save"),
                item("E&xit"),
            ],
            1 => vec![
                Line::Separator,
                item("&Undo"),
                item("Cut"),
                item("Copy"),
                item("&Paste"),
            ],
            3 => vec![sub("&New", vec![item("&Solid")])],
            4 => vec![item("Info")],
            MORE => (shown..titles().len())
                .map(|i| sub(&titles()[i].text, lines(i, shown)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Somebody at the keyboard, a pass per event unless said otherwise.
    struct Hand {
        ctx: Context,
        bar: MenuBar,
        shown: usize,
        /// What the last pass left for the rest of the UI.
        left: Vec<Event>,
    }

    impl Hand {
        fn new() -> Self {
            Hand {
                ctx: Context::default(),
                bar: MenuBar {
                    keyboard: Keyboard::hearing_alt(),
                    ..MenuBar::default()
                },
                shown: 5,
                left: Vec::new(),
            }
        }

        /// A pass; the keys pressed in it are released again.
        fn pass(&mut self, mut events: Vec<Event>) -> Option<String> {
            let mut released = events.clone();
            released.retain_mut(|e| match e {
                Event::Key { pressed, .. } => std::mem::take(pressed),
                _ => false,
            });
            events.extend(released);
            self.hold(events)
        }

        /// A pass whose keys stay down: egui says of the next press that it repeats.
        fn hold(&mut self, events: Vec<Event>) -> Option<String> {
            let (bar, shown, left) = (&mut self.bar, self.shown, &mut self.left);
            let mut chosen = None;
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                let titles = titles();
                let now = Bar {
                    titles: &titles,
                    shown,
                    lines: &|i| lines(i, shown),
                };
                chosen = chosen.take().or(bar.keys(ui.ctx(), &now));
                *left = ui.input(|i| i.events.clone());
                left.retain(|e| !matches!(e, Event::Key { pressed: false, .. }));
            });
            out.textures_delta.clear();
            chosen
        }

        fn press(&mut self, keys: &[Key]) -> Option<String> {
            keys.iter()
                .filter_map(|&k| self.pass(vec![key(k, Modifiers::NONE)]))
                .last()
        }

        /// The open menu, the lit lines and how many submenus are open.
        fn at(&self) -> Option<(usize, &[usize], usize)> {
            let place = self.bar.place.as_ref()?;
            Some((place.title, &place.lit, place.open))
        }

        fn on_title(&self) -> Option<usize> {
            self.bar.keyboard.on_title
        }
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn alt(down: bool) -> Event {
        Event::ModifiersChanged(if down {
            Modifiers::ALT
        } else {
            Modifiers::NONE
        })
    }

    fn button(pressed: bool) -> Event {
        Event::PointerButton {
            pos: egui::pos2(5.0, 5.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::ALT,
        }
    }

    use Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter as Return, Escape};

    #[test]
    fn alt_alone_goes_to_the_bar_and_out_again() {
        let mut hand = Hand::new();
        hand.pass(vec![alt(true)]);
        assert!(!hand.bar.is_open(), "not before Alt is released");
        hand.pass(vec![alt(false)]);
        assert_eq!((hand.on_title(), hand.at()), (Some(0), None));
        // The greyed title is passed over; around both ends.
        let mut seen = Vec::new();
        for k in [ArrowRight, ArrowRight, ArrowRight, ArrowRight, ArrowLeft] {
            hand.press(&[k]);
            seen.push(hand.on_title().unwrap());
        }
        assert_eq!(seen, [1, 3, 4, 0, 4]);
        // Pressed and released within one pass.
        hand.pass(vec![alt(true), alt(false)]);
        assert!(!hand.bar.is_open());
        hand.pass(vec![alt(true), alt(false)]);
        assert!(hand.bar.is_open());
        hand.press(&[Escape]);
        assert!(!hand.bar.is_open());
    }

    #[test]
    fn alt_used_for_something_else_opens_nothing() {
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::ALT,
        };
        for used in [
            button(true),
            wheel,
            Event::WindowFocused(false),
            key(Key::ArrowUp, Modifiers::ALT),
            Event::ModifiersChanged(Modifiers::ALT | Modifiers::SHIFT),
        ] {
            let mut hand = Hand::new();
            hand.pass(vec![alt(true)]);
            hand.pass(vec![used.clone()]);
            hand.pass(vec![alt(false)]);
            assert!(!hand.bar.is_open(), "{used:?}");
        }
        // Alt during a drag that began before, let go before the button or after.
        for button_first in [false, true] {
            let mut hand = Hand::new();
            hand.pass(vec![button(true)]);
            hand.pass(vec![alt(true)]);
            let mut ends = [alt(false), button(false)];
            if button_first {
                ends.reverse();
            }
            for end in ends {
                hand.pass(vec![end]);
            }
            assert!(!hand.bar.is_open(), "{button_first}");
        }
        // Ctrl and Alt (AltGr) released one after the other.
        let mut hand = Hand::new();
        for m in [
            Modifiers::CTRL,
            Modifiers::CTRL | Modifiers::ALT,
            Modifiers::ALT,
        ] {
            hand.pass(vec![Event::ModifiersChanged(m)]);
        }
        hand.pass(vec![alt(false)]);
        assert!(!hand.bar.is_open());
    }

    #[test]
    fn alt_with_a_letter_opens_its_menu() {
        let mut hand = Hand::new();
        hand.pass(vec![alt(true)]);
        hand.pass(vec![key(Key::L, Modifiers::ALT)]);
        assert_eq!(hand.at(), Some((3, &[0][..], 0)));
        assert!(hand.left.is_empty(), "{:?}", hand.left);
        hand.pass(vec![alt(false)]);
        assert!(hand.bar.is_open(), "releasing Alt leaves the menu open");
        // Another one while it is open.
        hand.pass(vec![key(Key::E, Modifiers::ALT)]);
        assert_eq!(hand.at(), Some((1, &[1][..], 0)));
        // A greyed title's, a letter nobody has: they go to the shortcuts.
        let mut hand = Hand::new();
        for k in [Key::G, Key::Q] {
            hand.pass(vec![key(k, Modifiers::ALT)]);
            assert!(!hand.bar.is_open() && hand.left.len() == 1, "{k:?}");
        }
        // Alt+W is the Roto Brush: the Window menu has no letter underlined, and
        // its first one opens it only while that is no shortcut.
        hand.pass(vec![key(Key::W, Modifiers::ALT)]);
        assert_eq!(hand.at(), Some((4, &[0][..], 0)));
        let mut hand = Hand::new();
        hand.bar.leave_to_shortcuts(&Keymap {
            bindings: vec![crate::keymap::Binding {
                chord: crate::keymap::Chord::parse("Alt+W").unwrap(),
                action: "tool.roto".to_owned(),
                params: serde_json::Value::Null,
                when: None,
            }],
            ..Keymap::default()
        });
        hand.pass(vec![key(Key::W, Modifiers::ALT)]);
        assert!(!hand.bar.is_open() && hand.left.len() == 1);
    }

    #[test]
    fn the_arrows_go_through_a_menu_and_its_submenus() {
        let mut hand = Hand::new();
        hand.pass(vec![alt(true), alt(false)]);
        hand.press(&[ArrowDown]);
        assert_eq!(hand.at(), Some((0, &[0][..], 0)));
        // Separators are passed over, greyed lines are not; around the ends.
        let mut seen = Vec::new();
        for _ in 0..4 {
            hand.press(&[ArrowDown]);
            seen.push(hand.at().unwrap().1[0]);
        }
        assert_eq!(seen, [1, 3, 4, 0]);
        hand.press(&[ArrowUp]);
        assert_eq!(hand.at(), Some((0, &[4][..], 0)));
        hand.press(&[Key::Home, ArrowDown, ArrowRight]);
        assert_eq!(hand.at(), Some((0, &[1, 0][..], 1)));
        hand.press(&[ArrowDown, ArrowLeft]);
        assert_eq!(hand.at(), Some((0, &[1][..], 0)));
        // Right on a line without a submenu, left in the first level: the menu
        // beside.
        hand.press(&[ArrowDown, ArrowRight]);
        assert_eq!(hand.at(), Some((1, &[1][..], 0)));
        hand.press(&[ArrowLeft, ArrowLeft]);
        assert_eq!(hand.at(), Some((4, &[0][..], 0)));
    }

    #[test]
    fn esc_goes_back_a_step_at_a_time() {
        let mut hand = Hand::new();
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        hand.press(&[ArrowDown, Return]);
        assert_eq!(hand.at(), Some((0, &[1, 0][..], 1)));
        hand.press(&[Escape]);
        assert_eq!(hand.at(), Some((0, &[1][..], 0)));
        hand.press(&[Escape]);
        assert_eq!((hand.at(), hand.on_title()), (None, Some(0)));
        hand.press(&[Escape]);
        assert!(!hand.bar.is_open());
    }

    #[test]
    fn enter_and_letters_choose() {
        let open = |keys: &[Key]| {
            let mut hand = Hand::new();
            hand.pass(vec![key(Key::F, Modifiers::ALT)]);
            let chosen = hand.press(keys);
            (chosen, hand.bar.is_open())
        };
        let id = |s: &str| (Some(s.to_owned()), false);
        assert_eq!(open(&[Return]), id("id:New"));
        assert_eq!(open(&[Key::X]), id("id:Exit"));
        // F opens the submenu, F again is its Footage.
        assert_eq!(open(&[Key::F, Key::F]), id("id:Footage"));
        // Greyed: lit, not chosen.
        assert_eq!(open(&[Key::S]), (None, true));
        assert_eq!(open(&[Key::S, Return]), (None, true));
        assert_eq!(open(&[Key::Q]), (None, true));
        // Two that begin with the letter and have none underlined: one, then the
        // other; Enter takes it.
        let mut hand = Hand::new();
        hand.pass(vec![key(Key::E, Modifiers::ALT)]);
        assert_eq!(hand.press(&[Key::C]), None);
        assert_eq!(hand.at(), Some((1, &[2][..], 0)));
        assert_eq!(hand.press(&[Key::C]), None);
        assert_eq!(hand.press(&[Return]), Some("id:Copy".to_owned()));
        // Held since before the menu opened: it chooses nothing.
        let mut hand = Hand::new();
        hand.hold(vec![key(Return, Modifiers::NONE)]);
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        assert_eq!(hand.hold(vec![key(Return, Modifiers::NONE)]), None);
        assert_eq!(hand.at(), Some((0, &[0][..], 0)));
        // An arrow held goes on.
        hand.hold(vec![key(ArrowDown, Modifiers::NONE)]);
        hand.hold(vec![key(ArrowDown, Modifiers::NONE)]);
        assert_eq!(hand.at(), Some((0, &[3][..], 0)));
    }

    #[test]
    fn keys_reach_the_rest_of_the_ui_only_without_a_menu() {
        let mut hand = Hand::new();
        let typed = |k, s: &str| vec![key(k, Modifiers::NONE), Event::Text(s.to_owned())];
        hand.pass(typed(Key::N, "n"));
        assert_eq!(hand.left.len(), 2);
        // The letter that chooses an item is typed nowhere, nor is what comes
        // after it in the same pass.
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        let mut events = typed(Key::N, "n");
        events.extend(typed(Key::V, "v"));
        assert_eq!(hand.pass(events), Some("id:New".to_owned()));
        assert!(hand.left.is_empty(), "{:?}", hand.left);
        // Shortcuts and the clipboard's keys wait too; the pointer does not.
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        hand.pass(vec![
            key(Key::S, Modifiers::COMMAND),
            Event::Copy,
            Event::Paste("text".to_owned()),
            button(true),
        ]);
        assert!(hand.bar.is_open());
        assert_eq!(hand.left, [button(true)]);
        // A press beside a lit title, another window: out.
        let mut hand = Hand::new();
        hand.pass(vec![alt(true), alt(false)]);
        hand.pass(vec![button(true)]);
        assert!(!hand.bar.is_open());
        hand.pass(vec![button(false)]);
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        assert!(hand.bar.is_open());
        hand.pass(vec![Event::WindowFocused(false)]);
        assert!(!hand.bar.is_open());
    }

    #[test]
    fn titles_without_room_open_from_the_last_one() {
        let mut hand = Hand::new();
        hand.shown = 2;
        hand.pass(vec![alt(true), alt(false)]);
        hand.press(&[ArrowRight, ArrowRight]);
        assert_eq!(hand.on_title(), Some(MORE));
        hand.press(&[ArrowRight]);
        assert_eq!(hand.on_title(), Some(0));
        hand.press(&[ArrowLeft, ArrowDown]);
        assert_eq!(hand.at(), Some((MORE, &[0][..], 0)));
        // Layer is the second title in it.
        let mut hand = Hand::new();
        hand.shown = 2;
        hand.pass(vec![key(Key::L, Modifiers::ALT)]);
        assert_eq!(hand.at(), Some((MORE, &[1, 0][..], 1)));
        assert_eq!(hand.press(&[Key::N, Return]), Some("id:Solid".to_owned()));
    }

    /// Windows says itself when Alt was pressed alone or with a letter; the same
    /// keys come from egui as well.
    #[test]
    fn what_the_system_says_counts_once() {
        let mut hand = Hand::new();
        hand.bar.keyboard.hears_alt = false;
        hand.pass(vec![alt(true), key(Key::F, Modifiers::ALT), alt(false)]);
        assert!(!hand.bar.is_open());
        hand.bar.enter(Enter::Letter('F'));
        hand.pass(vec![key(Key::F, Modifiers::ALT)]);
        assert_eq!(hand.at(), Some((0, &[0][..], 0)));
        hand.bar.enter(Enter::Bar);
        hand.pass(vec![alt(false)]);
        assert!(!hand.bar.is_open());
        hand.bar.enter(Enter::Bar);
        hand.pass(vec![alt(false)]);
        assert_eq!(hand.on_title(), Some(0));
    }

    /// Whatever is pressed, what is lit is a line of the menu that is open.
    #[test]
    fn what_is_lit_is_always_there() {
        use Key::*;
        let keys = [
            ArrowDown, ArrowUp, ArrowLeft, ArrowRight, Enter, Escape, Home, End, Space, Tab, N, F,
            C, L, S,
        ];
        let mut seed = 7_u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        // The last round: the window gets narrower and wider while menus are
        // open, so they have other lines than what was lit was one of.
        for round in 1..=6 {
            let mut hand = Hand::new();
            let mut opened = 0;
            for step in 0..800 {
                hand.shown = if round == 6 { 1 + random(5) } else { round };
                if !hand.bar.is_open() {
                    hand.pass(vec![alt(true), alt(false)]);
                    hand.press(&[ArrowDown]);
                }
                match random(12) {
                    0 => _ = hand.pass(vec![alt(true), alt(false)]),
                    1 => _ = hand.pass(vec![key(keys[random(keys.len())], Modifiers::ALT)]),
                    _ => _ = hand.press(&[keys[random(keys.len())]]),
                }
                let Some((title, lit, open)) = hand.at() else {
                    continue;
                };
                opened += 1;
                assert!(lit.len() == open || lit.len() == open + 1, "{round} {step}");
                if round < 6 {
                    let lines = lines(title, round);
                    let level = level(&lines, &lit[..open]).expect("an open submenu");
                    if let Some(&i) = lit.get(open) {
                        assert!(level[i].text().is_some(), "{round} {step}: a separator");
                    }
                }
            }
            assert!(opened > 200, "{round}: {opened}");
        }
    }
}
