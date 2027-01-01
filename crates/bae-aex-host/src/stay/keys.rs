//! The keys by the names BAE's shortcuts have for them and by the system's numbers.

/// The system's number of the key BAE's shortcuts call `name`.
pub fn number(name: &str) -> Option<i32> {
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
    // OEM virtual keys on the US layout, like the shortcut editor.
    ("IntlBackslash", 0xe2),
    ("Backtick", 0xc0),
    ("Minus", 0xbd),
    ("Equals", 0xbb),
    ("OpenBracket", 0xdb),
    ("CloseBracket", 0xdd),
    ("Backslash", 0xdc),
    ("Semicolon", 0xba),
    ("Quote", 0xde),
    ("Comma", 0xbc),
    ("Period", 0xbe),
    ("Slash", 0xbf),
    ("PadMultiply", 0x6a),
    ("PadSlash", 0x6f),
    ("PadPlus", 0x6b),
    ("PadMinus", 0x6d),
    ("PadDecimal", 0x6e),
    ("Pad0", 0x60),
    ("Pad1", 0x61),
    ("Pad2", 0x62),
    ("Pad3", 0x63),
    ("Pad4", 0x64),
    ("Pad5", 0x65),
    ("Pad6", 0x66),
    ("Pad7", 0x67),
    ("Pad8", 0x68),
    ("Pad9", 0x69),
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
    ("PadClear", 71),
    ("PadEnter", 76),
    ("Backtick", 50),
    ("Minus", 27),
    ("Equals", 24),
    ("OpenBracket", 33),
    ("CloseBracket", 30),
    ("Backslash", 42),
    ("Semicolon", 41),
    ("Quote", 39),
    ("Comma", 43),
    ("Period", 47),
    ("Slash", 44),
    ("PadMultiply", 67),
    ("PadSlash", 75),
    ("PadPlus", 69),
    ("PadMinus", 78),
    ("PadDecimal", 65),
    ("Pad0", 82),
    ("Pad1", 83),
    ("Pad2", 84),
    ("Pad3", 85),
    ("Pad4", 86),
    ("Pad5", 87),
    ("Pad6", 88),
    ("Pad7", 89),
    ("Pad8", 91),
    ("Pad9", 92),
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

/// The name of the key with that number.
pub fn name(key: i32) -> Option<String> {
    if let Some((name, _)) = NAMED.iter().find(|(_, code)| *code == key) {
        return Some((*name).to_owned());
    }
    let signs = ('A'..='Z').chain('0'..='9').map(String::from);
    let functions = (1..=24).map(|n| format!("F{n}"));
    signs.chain(functions).find(|name| other(name) == Some(key))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn punctuation_and_keypad_shortcuts_keep_their_own_numbers() {
        let names = [
            "Backtick",
            "Minus",
            "Equals",
            "OpenBracket",
            "CloseBracket",
            "Backslash",
            "Semicolon",
            "Quote",
            "Comma",
            "Period",
            "Slash",
            "PadMultiply",
            "PadSlash",
            "PadPlus",
            "PadMinus",
            "PadDecimal",
            "Pad0",
            "Pad1",
            "Pad2",
            "Pad3",
            "Pad4",
            "Pad5",
            "Pad6",
            "Pad7",
            "Pad8",
            "Pad9",
        ];
        #[cfg(windows)]
        let codes = [
            192, 189, 187, 219, 221, 220, 186, 222, 188, 190, 191, 106, 111, 107, 109, 110, 96, 97,
            98, 99, 100, 101, 102, 103, 104, 105,
        ];
        #[cfg(not(windows))]
        let codes = [
            50, 27, 24, 33, 30, 42, 41, 39, 43, 47, 44, 67, 75, 69, 78, 65, 82, 83, 84, 85, 86, 87,
            88, 89, 91, 92,
        ];
        for (key, code) in names.into_iter().zip(codes) {
            assert_eq!(name(code).as_deref(), Some(key));
            assert_eq!(number(key), Some(code));
        }
    }

    #[test]
    fn a_number_gives_the_name_again() {
        for key in ["Space", "Tab", "S", "7", "F9", "Left"] {
            assert_eq!(name(number(key).unwrap()).as_deref(), Some(key));
        }
        assert_eq!(name(-1), None);
        assert_eq!(name(0xffff), None);
    }
}
