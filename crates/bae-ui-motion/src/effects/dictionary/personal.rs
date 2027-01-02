//! The user's own parameter labels. The file contains only explicit overrides,
//! never project paths, values or a dump of a plug-in's parameter block.
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use bae_model::effect::EffectParamDef;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use super::{
    CC, CC_EFFECTS, Category, Dictionary, EffectDef, LOCAL, Label, Text, builtin_type, valid,
};

const LIMIT: u64 = 8 * 1024 * 1024;
const FORMAT: &str = "bae-personal-effect-labels";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Entry {
    pub match_name: String,
    pub id: u32,
    pub source: String,
    kind: u8,
    pub value: String,
    pub note: String,
}

pub(super) fn vendor(def: &EffectDef) -> Option<&'static str> {
    if CC_EFFECTS.contains_key(def.match_name.as_str()) {
        return def.plugin.is_none().then_some(CC);
    }
    if def.plugin.as_ref()?.id != bae_aex::catalog::OWNER {
        return None;
    }
    Some(match LOCAL.as_ref() {
        Some(Dictionary::Scoped { vendor, effects })
            if vendor != CC && effects.contains_key(&def.match_name) =>
        {
            vendor
        }
        Some(Dictionary::Legacy(_)) => "legacy",
        _ => super::BUNDLED
            .effects
            .get(&def.match_name)
            .map_or("aex", |(id, _)| id.as_str()),
    })
}

fn kind(def: &EffectDef, p: &EffectParamDef) -> Option<u8> {
    if def.plugin.is_none() {
        builtin_type(&p.kind)
    } else {
        p.flags.ae_type
    }
}

impl Entry {
    pub fn new(def: &EffectDef, p: &EffectParamDef) -> Option<Self> {
        vendor(def)?;
        if p.id == 0
            || !valid(&def.match_name, 256)
            || !valid(&p.name, 256)
            || def.params.iter().filter(|other| other.id == p.id).count() != 1
        {
            return None;
        }
        Some(Self {
            match_name: def.match_name.clone(),
            id: p.id,
            source: p.name.clone(),
            kind: kind(def, p)?,
            value: String::new(),
            note: String::new(),
        })
    }

    pub fn valid(&self) -> bool {
        self.id != 0
            && valid(&self.match_name, 256)
            && valid(&self.source, 256)
            && valid(&self.value, 128)
            && (self.note.is_empty() || valid(&self.note, 512))
    }

    pub fn matches(&self, def: &EffectDef, source: &str) -> bool {
        let mut params = def.params.iter().filter(|p| p.id == self.id);
        self.source == source
            && def.match_name == self.match_name
            && params
                .next()
                .is_some_and(|p| p.name == source && kind(def, p) == Some(self.kind))
            && params.next().is_none()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    kind: String,
    schema_version: u32,
    locale: String,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Book(BTreeMap<String, BTreeMap<u32, Entry>>);

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}

impl Book {
    pub fn get(&self, name: &str, id: u32) -> Option<&Entry> {
        self.0.get(name)?.get(&id)
    }

    pub fn len(&self) -> usize {
        self.0.values().map(BTreeMap::len).sum()
    }

    pub fn insert(&mut self, entry: Entry) -> Option<Entry> {
        self.0
            .entry(entry.match_name.clone())
            .or_default()
            .insert(entry.id, entry)
    }

    pub fn remove(&mut self, entry: &Entry) {
        if let Some(rows) = self.0.get_mut(&entry.match_name) {
            rows.remove(&entry.id);
            if rows.is_empty() {
                self.0.remove(&entry.match_name);
            }
        }
    }

    pub(super) fn parse(bytes: &[u8]) -> io::Result<Self> {
        let data: File =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
        if data.kind != FORMAT || data.schema_version != 1 || data.locale != "zh-CN" {
            return Err(invalid());
        }
        let mut book = Self::default();
        for entry in data.entries {
            if !entry.valid() || book.insert(entry).is_some() {
                return Err(invalid());
            }
        }
        Ok(book)
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        let data = File {
            kind: FORMAT.into(),
            schema_version: 1,
            locale: "zh-CN".into(),
            entries: self
                .0
                .values()
                .flat_map(|rows| rows.values().cloned())
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&data)?;
        if bytes.len() as u64 > LIMIT || Self::parse(&bytes)? != *self {
            return Err(invalid());
        }
        bae_platform::settings::write_atomic(path, &bytes)
    }

    fn load(path: &Path) -> io::Result<Self> {
        match read(path) {
            Ok(bytes) => Self::parse(&bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    // A personal backup has explicit keys. A legacy titles file or a vendor
    // sample is converted only for this effect, against its actual layout.
    pub fn import(path: &Path, def: &EffectDef) -> io::Result<(Self, bool)> {
        let bytes = read(path)?;
        if let Ok(book) = Self::parse(&bytes) {
            if book.0.is_empty() {
                return Err(invalid());
            }
            return Ok((book, false));
        }
        let data: serde_json::Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        if data.get("kind").is_some() || data.get("entries").is_some() {
            return Err(invalid());
        }
        let dictionary = Dictionary::parse(&bytes).ok_or_else(invalid)?;
        let mut book = Self::default();
        for param in &def.params {
            let Some(mut entry) = Entry::new(def, param) else {
                continue;
            };
            if let Some(caption) =
                dictionary.translate(def, Text::Parameter(param.id), &param.name, |_, _| true)
                && let Some(term) = caption.term
            {
                entry.value = caption.value;
                entry.note = term.note.clone();
                if entry.valid() {
                    book.insert(entry);
                }
            }
        }
        if book.0.is_empty() {
            return Err(invalid());
        }
        Ok((book, true))
    }

    pub fn conflicts<'a>(
        &'a self,
        incoming: &'a Self,
    ) -> impl Iterator<Item = (&'a Entry, &'a Entry)> {
        incoming
            .0
            .values()
            .flat_map(|v| v.values())
            .filter_map(|new| {
                let old = self.get(&new.match_name, new.id)?;
                (old != new).then_some((old, new))
            })
    }

    pub fn merge(&mut self, incoming: &Self, replace: bool) -> (usize, usize) {
        let (mut added, mut conflicts) = (0, 0);
        for row in incoming.0.values().flat_map(|v| v.values()) {
            match self.get(&row.match_name, row.id) {
                Some(old) if old == row => continue,
                Some(_) => {
                    conflicts += 1;
                    if !replace {
                        continue;
                    }
                }
                None => added += 1,
            }
            self.insert(row.clone());
        }
        (added, conflicts)
    }
}

// Timeline labels have no panel context. Publish a snapshot only after a
// successful atomic write; opening a dialog always rechecks the disk copy.
static CURRENT: OnceLock<RwLock<Book>> = OnceLock::new();

pub(crate) fn install(dirs: &bae_platform::AppDirs) {
    let path = path(dirs);
    CURRENT.get_or_init(|| RwLock::new(Book::load(&path).unwrap_or_default()));
    super::invalidate();
}

fn path(dirs: &bae_platform::AppDirs) -> PathBuf {
    dirs.config_file("personal-effect-labels.json")
}

pub(super) fn caption(name: &str, key: Text, source: &str) -> Option<super::Caption<'static>> {
    let Text::Parameter(id) = key else {
        return None;
    };
    let book = CURRENT.get()?.read();
    let installed;
    let row = if let Some(row) = book.get(name, id) {
        row
    } else {
        installed = super::PACKAGES.get()?.read().unwrap();
        installed.get(name, id)?
    };
    let def = crate::effects::definition(name)?;
    if !row.matches(&def, source) {
        return None;
    }
    if !super::selected(vendor(&def)?, Category::ParameterName) {
        return Some(super::Caption::original(source));
    }
    Some(super::Caption {
        value: row.value.clone(),
        term: Some(std::borrow::Cow::Owned(Label {
            source: row.source.clone(),
            value: row.value.clone(),
            note: row.note.clone(),
        })),
    })
}

#[derive(Debug, Clone)]
pub(super) struct Store {
    path: PathBuf,
    pub book: Book,
}

impl Store {
    pub fn open(dirs: &bae_platform::AppDirs) -> io::Result<Self> {
        let path = path(dirs);
        Ok(Self {
            book: Book::load(&path)?,
            path,
        })
    }

    pub fn save(&mut self, next: Book) -> io::Result<()> {
        if Book::load(&self.path)? != self.book {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        next.write(&self.path)?;
        self.book = next;
        if let Some(current) = CURRENT.get() {
            *current.write() = self.book.clone();
            super::invalidate();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Entry {
        let def = super::super::tests::glow();
        let mut e = Entry::new(&def, &def.params[0]).unwrap();
        e.value = "明亮程度".into();
        e.note = "自定义说明".into();
        e
    }

    #[test]
    fn label_requires_the_same_effect_parameter_source_and_type() {
        let mut def = super::super::tests::glow();
        let mut entry = sample();
        assert!(entry.matches(&def, "Brightness"));
        assert!(!entry.matches(&def, "Other"));
        def.params[0].flags.ae_type = Some(7);
        assert!(!entry.matches(&def, "Brightness"));
        def.params[0].flags.ae_type = Some(2);
        def.match_name.push('2');
        assert!(!entry.matches(&def, "Brightness"));
        let mut book = Book::default();
        book.insert(entry.clone());
        entry.match_name = def.match_name.clone();
        entry.value = "另一效果".into();
        book.insert(entry.clone());
        assert_eq!(book.len(), 2);
        book.remove(&entry);
        assert_eq!(book.get("S_Glow", 50), Some(&sample()));
        assert_eq!(book.len(), 1);
    }

    #[test]
    fn personal_backup_is_strict_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out.json");
        let mut book = Book::default();
        book.insert(sample());
        book.write(&file).unwrap();
        let bytes = read(&file).unwrap();
        let mut data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            Book::parse(&[b"\xef\xbb\xbf".as_slice(), &bytes].concat()).unwrap(),
            book
        );
        let first = data["entries"][0].clone();
        data["entries"].as_array_mut().unwrap().push(first);
        assert!(Book::parse(&serde_json::to_vec(&data).unwrap()).is_err());
        let mut over = sample();
        over.value = "长".repeat(129);
        book.insert(over);
        assert!(book.write(&file).is_err());
        assert_eq!(read(&file).unwrap(), bytes);
        let mut bad = sample();
        bad.note = "hidden\nline".into();
        assert!(!bad.valid());
    }

    #[test]
    fn conflict_resolution_keeps_existing_by_default() {
        let mut book = Book::default();
        let mut other = Book::default();
        book.insert(sample());
        let mut entry = sample();
        entry.value = "新译文".into();
        other.insert(entry.clone());
        entry.id = 60;
        other.insert(entry);
        assert_eq!(book.merge(&other, false), (1, 1));
        assert_eq!(book.get("S_Glow", 50), Some(&sample()));
        assert_eq!(book.merge(&other, true), (0, 1));
        assert_eq!(book, other);
        assert_eq!(book.merge(&other, false), (0, 0));
    }

    #[test]
    fn stale_or_corrupt_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = bae_platform::AppDirs::under_root(dir.path());
        let mut store = Store::open(&dirs).unwrap();
        let mut book = Book::default();
        book.insert(sample());
        book.write(&store.path).unwrap();
        assert!(store.save(Book::default()).is_err());
        assert_eq!(Book::load(&store.path).unwrap(), book);
        std::fs::write(&store.path, b"broken").unwrap();
        assert!(store.save(book).is_err());
        assert!(Store::open(&dirs).is_err());
        assert_eq!(read(&store.path).unwrap(), b"broken");
    }

    #[test]
    fn import_converts_legacy_and_vendor_labels_only_for_current_effect() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("source.json");
        let mut def = super::super::tests::glow();
        def.params.truncate(1);
        let data = json!({"enabled":true,"titles":{"Brightness":"亮度","Unknown":"其他"}});
        std::fs::write(&file, data.to_string()).unwrap();
        let (book, scoped) = Book::import(&file, &def).unwrap();
        assert!(scoped);
        assert_eq!(book.len(), 1);
        assert_eq!(book.get("S_Glow", 50).unwrap().value, "亮度");
        std::fs::write(&file, super::super::tests::sample().to_string()).unwrap();
        let (book, scoped) = Book::import(&file, &def).unwrap();
        assert!(scoped);
        assert_eq!(book.len(), 1);
        def.match_name.push('2');
        assert!(Book::import(&file, &def).is_err());
        book.write(&file).unwrap();
        assert_eq!(Book::import(&file, &def).unwrap(), (book, false));
    }
}
