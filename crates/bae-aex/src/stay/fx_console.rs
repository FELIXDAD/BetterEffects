//! The keys FX Console opens its window with, for the window of BAE's that takes its place:
//! who has given it others finds BAE's with those. Its file is only read.
//!
//! It is `VideoCopilot/effects_settings` in the user's application data, else in everybody's:
//! a mark of eight bytes, then entries, each its number, the length of its value and the
//! value; numbers have 32 bits, the least byte first. (As version 1.0.7 writes and reads it on
//! macOS and Windows.)

use std::path::PathBuf;

use bae_aex_host::stay::{Keys, keys};

/// Which of its keys the user chose in its settings.
const CHOSEN: u32 = 2;
/// The user's own: the key by the system's number, or one of [`SPACE`] and [`TAB`], and
/// whether each modifier belongs to it.
const KEY: u32 = 8;
const CTRL: u32 = 9;
const ALT: u32 = 10;
const SHIFT: u32 = 11;
const COMMAND: u32 = 12;

const SPACE: i32 = -0x58;
const TAB: i32 = -0x57;

/// The file's name without its ending, as the plug-in is installed.
pub(super) fn is_it(plugin: &str) -> bool {
    plugin.eq_ignore_ascii_case("FXConsole")
}

/// The keys it has now; those it comes with where nothing else is to be found.
pub(super) fn window_keys() -> Keys {
    let file = files().into_iter().find(|file| file.is_file());
    let bytes = file.and_then(|file| std::fs::read(file).ok());
    let keys = bytes.map_or_else(|| Some(own()), |bytes| keys_in(&bytes));
    keys.unwrap_or_else(|| {
        tracing::info!("FX Console: its key is none BAE has a name for");
        own()
    })
}

fn own() -> Keys {
    Keys {
        ctrl: true,
        key: "Space".into(),
        ..Keys::default()
    }
}

/// Where it keeps them, the first there is.
fn files() -> Vec<PathBuf> {
    #[cfg(windows)]
    let folders =
        ["LOCALAPPDATA", "PROGRAMDATA"].map(|name| Some(PathBuf::from(std::env::var_os(name)?)));
    #[cfg(not(windows))]
    let folders = {
        const SUPPORT: &str = "Library/Application Support";
        let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(SUPPORT));
        [home, Some(PathBuf::from("/").join(SUPPORT))]
    };
    let file = |folder: PathBuf| folder.join("VideoCopilot").join("effects_settings");
    folders.into_iter().flatten().map(file).collect()
}

/// The value of entry `number`, if it is a number. (Of a file that is cut off or another
/// one, what can be read.)
fn value(file: &[u8], number: u32) -> Option<i32> {
    let word = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let mut at = 8;
    loop {
        let (entry, length) = (word(at)?, word(at + 4)? as usize);
        if entry == number {
            return (length == 4)
                .then(|| word(at + 8))
                .flatten()
                .map(|v| v as i32);
        }
        at = at.checked_add(8)?.checked_add(length)?;
    }
}

/// The keys in `file`; none where the key has no name.
fn keys_in(file: &[u8]) -> Option<Keys> {
    let is = |number| value(file, number).is_some_and(|v| v != 0);
    let with = |shift: bool, key: &str| Keys {
        ctrl: !shift,
        shift,
        key: key.into(),
        ..Keys::default()
    };
    Some(match value(file, CHOSEN) {
        Some(1) => with(true, "Space"),
        Some(2) => with(false, "Tab"),
        Some(3) => with(true, "Tab"),
        Some(4) => Keys {
            ctrl: is(CTRL),
            shift: is(SHIFT),
            alt: is(ALT),
            command: is(COMMAND),
            key: match value(file, KEY)? {
                SPACE => "Space".into(),
                TAB => "Tab".into(),
                key => keys::name(key)?,
            },
        },
        _ => own(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with these entries, as it writes one.
    fn file(entries: &[(u32, &[u8])]) -> Vec<u8> {
        let mut file = b"VCCHF\0\0\x01".to_vec();
        for (number, value) in entries {
            file.extend(number.to_le_bytes());
            file.extend((value.len() as u32).to_le_bytes());
            file.extend(*value);
        }
        file
    }

    fn chosen(which: i32, own: &[(u32, i32)]) -> Option<Keys> {
        let which = which.to_le_bytes();
        let own: Vec<_> = own.iter().map(|(n, v)| (*n, v.to_le_bytes())).collect();
        // (In between are others: a folder's path, one byte, eight, none.)
        let mut all = vec![(1, &[0; 4][..]), (CHOSEN, &which[..])];
        all.extend([(3, &b"/Pictures"[..]), (4, &[1][..]), (5, &[7; 8][..])]);
        all.push((7, &[][..]));
        all.extend(own.iter().map(|(n, v)| (*n, &v[..])));
        keys_in(&file(&all))
    }

    #[test]
    fn its_window_keys_are_read() {
        let keys = |keys: Option<Keys>| {
            let keys = keys?;
            let with = [keys.ctrl, keys.shift, keys.alt, keys.command];
            Some((with.map(u8::from), keys.key))
        };
        let is = |with, key: &str| Some((with, key.to_owned()));
        let none = [(KEY, -1), (CTRL, 0), (ALT, 0), (SHIFT, 0), (COMMAND, 0)];
        assert_eq!(keys(chosen(0, &none)), is([1, 0, 0, 0], "Space"));
        assert_eq!(keys(chosen(1, &none)), is([0, 1, 0, 0], "Space"));
        assert_eq!(keys(chosen(2, &none)), is([1, 0, 0, 0], "Tab"));
        assert_eq!(keys(chosen(3, &none)), is([0, 1, 0, 0], "Tab"));
        let g = keys::number("G").unwrap();
        let own = [(KEY, g), (CTRL, 1), (ALT, 1), (SHIFT, 0), (COMMAND, 0)];
        assert_eq!(keys(chosen(4, &own)), is([1, 0, 1, 0], "G"));
        let own = [(KEY, SPACE), (CTRL, 0), (SHIFT, 1), (COMMAND, 1)];
        assert_eq!(keys(chosen(4, &own)), is([0, 1, 0, 1], "Space"));
        // No key of its own yet, or one without a name.
        assert_eq!(keys(chosen(4, &none)), None);
    }

    #[test]
    fn another_file_gives_the_keys_it_comes_with() {
        let whole = file(&[(1, &[0; 4][..]), (CHOSEN, &1i32.to_le_bytes()[..])]);
        for end in 0..whole.len() {
            assert_eq!(keys_in(&whole[..end]), Some(own()), "{end}");
        }
        let endless = file(&[(1, &[0; 4][..])])
            .into_iter()
            .chain([3, 0, 0, 0, 255, 255, 255, 255]);
        assert_eq!(keys_in(&endless.collect::<Vec<_>>()), Some(own()));
        assert!(is_it("FXConsole") && !is_it("Stays"));
    }
}
