//! What a plug-in may want of others installed with it. AE starts its general
//! plug-ins (AEGPs) before every effect, in the process all share; one of them can
//! offer a suite of its own ("SP Suites Suite"), which effects ask for by name like
//! AE's. BAE has a process for each effect, and starts a general plug-in in it once the
//! effect asks for a suite that nobody there has: the one whose file says that name.
//! Others are not started, and one that crashes at that takes only this process with it,
//! which starts again without ([`General::failed`]).
//!
//! BAE knows the files ([`crate::scan::Found::general`]) and answers the runners
//! ([`Call`]); a runner started by hand looks for them itself.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use bae_model::ColdSort;
use serde::{Deserialize, Serialize};

use crate::service::{Call, Op, UNAVAILABLE};
use serde_json::Value;

/// Result code, operation data and an optional host-owned buffer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer(pub i32, pub Value, pub Option<(u64, bae_ipc::shm::ShmSpec)>);

/// The match name, display name, category and whether it is built in.
pub type InstalledEffect = ([String; 3], bool);

/// Lists every effect there is, for the registry service.
pub type Effects = dyn Fn(bool) -> Vec<InstalledEffect> + Send + Sync;

/// A general plug-in's file.
struct File {
    path: PathBuf,
    /// The names of suites in it ([`names_in`]): it is read once, when the first suite is
    /// asked for that nobody has.
    names: OnceLock<Vec<String>>,
}

/// The general plug-ins there are, and which of them offers what.
pub struct General {
    files: Vec<File>,
    effects: Box<Effects>,
    /// The files that do not offer a suite after all, though they have its name: they were
    /// started and did not.
    without: Mutex<HashMap<String, HashSet<PathBuf>>>,
    /// Those that crashed when they were started, or did not come back.
    failed: Mutex<Vec<PathBuf>>,
}

/// The one BAE's runners are answered by.
static INSTALLED: RwLock<Option<Arc<General>>> = RwLock::new(None);

impl General {
    /// Of the plug-in files `files`, each with the names of suites in it if they are known
    /// from an earlier session ([`General::names`]).
    pub fn new(files: Vec<(PathBuf, Option<Vec<String>>)>, effects: Box<Effects>) -> Self {
        let file = |(path, names): (PathBuf, Option<Vec<String>>)| File {
            path,
            names: names.map_or_else(OnceLock::new, OnceLock::from),
        };
        General {
            files: files.into_iter().map(file).collect(),
            effects,
            without: Mutex::default(),
            failed: Mutex::default(),
        }
    }

    /// The names of suites in the files that were read so far.
    pub fn names(&self) -> impl Iterator<Item = (&Path, &[String])> {
        self.files
            .iter()
            .filter_map(|file| Some((file.path.as_path(), file.names.get()?.as_slice())))
    }

    /// From now on runners are answered by it.
    pub fn install(self: &Arc<Self>) {
        *INSTALLED.write().unwrap_or_else(PoisonError::into_inner) = Some(self.clone());
    }

    /// [`Self::install`]ed last.
    pub(crate) fn installed() -> Option<Arc<General>> {
        INSTALLED
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The requester path only determines proximity. Never read a path
    /// provided by a runner: candidates always come from the installed list.
    pub fn answer(&self, call: &Call) -> Result<Value, i32> {
        match (call.op, call.path.as_str(), &call.data) {
            (Op::Read, "registry/provider", Value::Array(args)) => {
                let [Value::String(from), Value::String(suite), previous] = args.as_slice() else {
                    return Err(UNAVAILABLE);
                };
                let not = match previous {
                    Value::Null => None,
                    Value::String(path) => Some(Path::new(path)),
                    _ => return Err(UNAVAILABLE),
                };
                let candidate = self.who_offers(Path::new(from), suite, not);
                serde_json::to_value(candidate).map_err(|_| UNAVAILABLE)
            }
            (Op::Command, "registry/offered", Value::Null) => Ok(Value::Null),
            (Op::Read, "registry/effects", Value::Bool(chinese)) => {
                serde_json::to_value((self.effects)(*chinese)).map_err(|_| UNAVAILABLE)
            }
            _ => Err(UNAVAILABLE),
        }
    }

    fn who_offers(&self, from: &Path, suite: &str, not: Option<&Path>) -> Option<PathBuf> {
        let without = |path: &Path| {
            let without = self.without.lock().unwrap_or_else(PoisonError::into_inner);
            without.get(suite).is_some_and(|files| files.contains(path))
        };
        if let Some(not) = not {
            let mut without = self.without.lock().unwrap_or_else(PoisonError::into_inner);
            let files = without.entry(suite.to_owned()).or_default();
            files.insert(not.to_owned());
        }
        // A maker's plug-ins are together: the nearest first, and no more are read than
        // it takes.
        let near = |file: &&File| {
            let both = file.path.components().zip(from.components());
            std::cmp::Reverse(both.take_while(|(a, b)| a == b).count())
        };
        let mut files: Vec<&File> = self.files.iter().collect();
        files.cold_sort_by_cached_key(near);
        // (No lock is held while a file is read: others ask meanwhile.)
        let offers = |file: &&File| {
            if !suite.to_ascii_lowercase().contains("suite") {
                return says(&file.path, suite);
            }
            let names = file.names.get_or_init(|| names_in(&file.path));
            // (What is before it in the file can look like a part of it.)
            names.iter().any(|name| name.ends_with(suite))
        };
        let file = files
            .into_iter()
            .filter(|file| !without(&file.path) && !self.has_failed(&file.path))
            .find(offers)?;
        Some(file.path.clone())
    }

    fn has_failed(&self, plugin: &Path) -> bool {
        let failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        failed.iter().any(|p| p == plugin)
    }

    /// `plugin` crashed when it was started for another plug-in, or did not come back: it
    /// is not started again.
    pub fn failed(&self, plugin: &Path) {
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        failed.push(plugin.to_owned());
    }
}

/// The names of suites in the code of `plugin`: of one that offers a suite it is among them
/// (and of another that asks for it, which turns out when it is started). They are all
/// texts with "suite" in them; the few suites named otherwise are looked for by [`says`].
fn names_in(plugin: &Path) -> Vec<String> {
    let code = crate::binary::library(plugin).and_then(|library| std::fs::read(library).ok());
    let mut names = suite_texts(&code.unwrap_or_default());
    names.cold_sort();
    names.dedup();
    names
}

/// Whether the code of `plugin` has `name` in it.
fn says(plugin: &Path, name: &str) -> bool {
    let code = crate::binary::library(plugin).and_then(|library| std::fs::read(library).ok());
    let mut parts = code.as_deref().unwrap_or_default().split(|b| *b == 0);
    parts.any(|text| text.ends_with(name.as_bytes()))
}

/// The texts of `code` (visible ASCII up to a zero, at most [`LONGEST`]) with "suite" in
/// them, in small letters or large.
fn suite_texts(code: &[u8]) -> Vec<String> {
    /// How far the end of a window can go on when this is its last byte: none of them is
    /// passed over.
    const fn steps() -> [u8; 256] {
        let word = b"suite";
        let mut steps = [word.len() as u8; 256];
        let mut i = 0;
        while i < word.len() {
            let left = (word.len() - 1 - i) as u8;
            steps[word[i] as usize] = left;
            steps[word[i].to_ascii_uppercase() as usize] = left;
            i += 1;
        }
        steps
    }
    static STEPS: [u8; 256] = steps();
    let mut texts = Vec::new();
    let mut end = 4;
    while let Some(last) = code.get(end) {
        let step = STEPS[usize::from(*last)];
        if step > 0 {
            end += usize::from(step);
            continue;
        }
        if !code[end - 4..=end].eq_ignore_ascii_case(b"suite") {
            end += 5;
            continue;
        }
        let visible = |b: &&u8| (b' '..=b'~').contains(b);
        let before = code[..end].iter().rev().take(LONGEST).take_while(visible);
        let from = end - before.count();
        let after = code[end..].iter().take(LONGEST).take_while(visible).count();
        let to = end + after;
        if code.get(to) == Some(&0) {
            texts.push(String::from_utf8_lossy(&code[from..to]).into_owned());
        }
        end = to + 5;
    }
    texts
}

/// Bytes of the longest name.
const LONGEST: usize = 128;

#[cfg(test)]
mod tests {
    use super::*;

    /// Only files that have the suite's name in them are named, the ones near the plug-in
    /// that asks first; one that did not offer it is not named again, nor one that crashed.
    #[test]
    fn who_may_offer_a_suite_is_found_by_its_name() {
        let root = std::env::temp_dir().join(format!("bae-aex-general-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = |name: &str, code: &[u8]| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, code).unwrap();
            path
        };
        let far = file("Another/Asks.aex", b"..V.Vendor Suite 1\0..");
        let near = file("Vendor/Offers.aex", b"\0Vendor Suite 1\0Other Suite\0");
        let other = file(
            "Vendor/Other.aex",
            b"\0Vendor Suit\0Third Suite\0Vendor Cache\0",
        );
        let effect: InstalledEffect = (
            ["Vendor Glow".into(), "Glow".into(), "Vendor".into()],
            false,
        );
        let told = vec![effect.clone()];
        let files = [&far, &near, &other].map(|file| (file.clone(), None));
        let general = General::new(files.into(), Box::new(move |_| told.clone()));
        let provider = |from: PathBuf, suite: &str, not: Option<&PathBuf>| Call {
            op: Op::Read,
            path: "registry/provider".into(),
            data: serde_json::json!([from, suite, not]),
        };
        let who = |suite: &str, not: Option<&PathBuf>| {
            let question = provider(root.join("Vendor/Glow.aex"), suite, not);
            serde_json::from_value::<Option<PathBuf>>(general.answer(&question).unwrap()).unwrap()
        };
        assert_eq!(who("Vendor Suite 1", None).as_ref(), Some(&near));
        assert_eq!(who("Vendor Suite 1", Some(&near)).as_ref(), Some(&far));
        let done = Call {
            op: Op::Command,
            path: "registry/offered".into(),
            data: Value::Null,
        };
        assert_eq!(general.answer(&done), Ok(Value::Null));
        // The next process is not sent to the wrong one again.
        assert_eq!(who("Vendor Suite 1", None).as_ref(), Some(&far));
        general.failed(&far);
        assert_eq!(who("Vendor Suite 1", None), None);
        assert_eq!(who("Third Suite", None).as_ref(), Some(&other));
        assert_eq!(who("Nobody's Suite", None), None);
        assert_eq!(who("Vendor Cache", None).as_ref(), Some(&other));
        assert_eq!(who("Vendor", None), None);
        // Each was read once: what is in them is known the next time, without them.
        let names: Vec<_> = general
            .names()
            .map(|(file, names)| (file.to_owned(), Some(names.to_vec())))
            .collect();
        assert_eq!(names.len(), 3);
        std::fs::write(&near, b"nothing").unwrap();
        let next = General::new(names, Box::new(|_| Vec::new()));
        let question = provider(near.clone(), "Other Suite", None);
        assert_eq!(next.answer(&question), Ok(serde_json::json!(near)));
        let query = Call {
            op: Op::Read,
            path: "registry/effects".into(),
            data: Value::Bool(false),
        };
        assert_eq!(general.answer(&query), Ok(serde_json::json!([effect])));
        assert_eq!(
            general.answer(&Call {
                op: Op::Command,
                ..question
            }),
            Err(UNAVAILABLE)
        );
        assert_eq!(
            general.answer(&Call {
                data: Value::Null,
                ..query
            }),
            Err(UNAVAILABLE)
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Texts with "suite" anywhere in them, whatever is around; none that are no C strings.
    #[test]
    fn the_names_of_suites_are_found_in_code() {
        let long = format!("{} Suite", "x".repeat(200));
        let code = [
            &b"\x90\x90AEGP Vendor Suite 1\0"[..],
            b"SUITE\0",
            b"\xffsuites of suites\0suit",
            b"\0ANonexistentSuite\0no end of this Suite\n\0",
            long.as_bytes(),
            b"\0last suite\0",
        ]
        .concat();
        let mut found = suite_texts(&code);
        // (A part of the long one, whose name it is not.)
        found.retain(|name| !name.starts_with('x'));
        let names = [
            "AEGP Vendor Suite 1",
            "SUITE",
            "suites of suites",
            "ANonexistentSuite",
            "last suite",
        ];
        assert_eq!(found, names);
        for short in [&b""[..], b"suit", b"suite", b"uite\0"] {
            assert_eq!(suite_texts(short), Vec::<String>::new(), "{short:?}");
        }
    }
}
