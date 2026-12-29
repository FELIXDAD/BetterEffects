//! The combinations of keys BAE acts on itself ([`Keys`]). A plug-in that looks at the keyboard
//! sees them as well and would act on them, too: while one is held, its key is up for the
//! plug-in. All other keys are what they are.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use bae_aex_host::stay::Keys;

/// One of them: Ctrl, Shift, Alt and Cmd (the Windows key), and the system's number of the key.
struct Kept {
    with: [bool; 4],
    key: i32,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
static ANY: AtomicBool = AtomicBool::new(false);

/// BAE takes these and no others from here on.
pub(super) fn keep(keys: &[Keys]) {
    let kept = |keys: &Keys| {
        let key = number(&keys.key);
        if key.is_none() {
            eprintln!("bae-aex-runner: no key is called {:?}", keys.key);
        }
        let with = [keys.ctrl, keys.shift, keys.alt, keys.command];
        Some(Kept { with, key: key? })
    };
    let kept: Vec<Kept> = keys.iter().filter_map(kept).collect();
    ANY.store(!kept.is_empty(), Ordering::Relaxed);
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = kept;
}

/// Whether `key` is part of one that BAE takes, with what is `down` now.
pub(super) fn are_kept(key: i32, down: impl Fn(i32) -> bool) -> bool {
    // (Asked for every key thirty times a second.)
    if !ANY.load(Ordering::Relaxed) {
        return false;
    }
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut of_key = kept.iter().filter(|kept| kept.key == key).peekable();
    if of_key.peek().is_none() {
        return false;
    }
    let with = MODIFIERS.map(|either| either.iter().any(|key| down(*key)));
    of_key.any(|kept| kept.with == with)
}

/// The numbers of Ctrl, Shift, Alt and Cmd (the Windows key).
#[cfg(windows)]
const MODIFIERS: [&[i32]; 4] = [&[0x11], &[0x10], &[0x12], &[0x5b, 0x5c]];
#[cfg(not(windows))]
const MODIFIERS: [&[i32]; 4] = [&[59, 62], &[56, 60], &[58, 61], &[55, 54]];

/// The system's number of the key BAE's shortcuts call `name`.
fn number(name: &str) -> Option<i32> {
    let named = NAMED.iter().find(|(n, _)| *n == name);
    named.map(|(_, number)| *number).or_else(|| other(name))
}

#[cfg(windows)]
const NAMED: &[(&str, i32)] = &[
    ("Space", 0x20),
    ("Enter", 0x0d),
    ("Tab", 0x09),
    ("Escape", 0x1b),
    ("Backspace", 0x08),
    ("Insert", 0x2d),
    ("Delete", 0x2e),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
];

/// Letters and digits have their own number, the function keys follow one another.
#[cfg(windows)]
fn other(name: &str) -> Option<i32> {
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(i32::from(c.to_ascii_uppercase())),
        [b'F', number @ ..] => {
            let number: i32 = std::str::from_utf8(number).ok()?.parse().ok()?;
            (1..=24).contains(&number).then_some(0x6f + number)
        }
        _ => None,
    }
}

#[cfg(not(windows))]
const NAMED: &[(&str, i32)] = &[
    ("Space", 49),
    ("Enter", 36),
    ("Tab", 48),
    ("Escape", 53),
    ("Backspace", 51),
    ("Delete", 117),
    ("Home", 115),
    ("End", 119),
    ("PageUp", 116),
    ("PageDown", 121),
    ("Left", 123),
    ("Right", 124),
    ("Down", 125),
    ("Up", 126),
];

/// A key has a number for its place: letters and digits as they are on an American keyboard.
#[cfg(not(windows))]
fn other(name: &str) -> Option<i32> {
    const PLACES: &str = "ASDFHGZXCV-BQWERYT123465-97-80-OU-IP-LJ-K----NM";
    const FUNCTIONS: [i32; 20] = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ];
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => {
            let place = PLACES.find(char::from(c.to_ascii_uppercase()))?;
            Some(place as i32)
        }
        [b'F', number @ ..] => {
            let number: usize = std::str::from_utf8(number).ok()?.parse().ok()?;
            FUNCTIONS.get(number.checked_sub(1)?).copied()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the key of what is kept, only with just its modifiers, and only as long as it is
    /// kept.
    #[test]
    fn the_key_of_what_bae_takes_is_up() {
        let (space, enter) = (number("Space").unwrap(), number("Enter").unwrap());
        let [ctrl, shift, _, command] = MODIFIERS.map(|either| *either.last().unwrap());
        let kept = |held: &[i32], key| are_kept(key, |k| held.contains(&k));
        assert!(!kept(&[ctrl, space], space));
        let with_ctrl = |key: &str| Keys {
            ctrl: true,
            key: key.into(),
            ..Keys::default()
        };
        keep(&[with_ctrl("Space"), with_ctrl("Enter"), with_ctrl("No Key")]);
        assert!(kept(&[ctrl, space], space) && kept(&[ctrl, enter], enter));
        assert!(!kept(&[ctrl, space], ctrl), "Ctrl is down all the same");
        assert!(!kept(&[space], space) && !kept(&[shift, space], space));
        assert!(!kept(&[ctrl, shift, space], space) && !kept(&[command, space], space));
        keep(&[]);
        assert!(!kept(&[ctrl, space], space));
    }

    #[test]
    fn keys_have_the_systems_numbers() {
        let numbers = |names: &[&str]| -> Vec<_> { names.iter().map(|n| number(n)).collect() };
        let names = ["A", "E", "M", "5", "0", "F1", "F12", "F99", "Ctrl", "É"];
        #[cfg(windows)]
        let is = [0x41, 0x45, 0x4d, 0x35, 0x30, 0x70, 0x7b];
        #[cfg(not(windows))]
        let is = [0, 14, 46, 23, 29, 122, 111];
        let is = is.map(Some).into_iter().chain([None; 3]);
        assert_eq!(numbers(&names), is.collect::<Vec<_>>());
    }
}
