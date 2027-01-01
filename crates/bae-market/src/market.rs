//! The market: the catalog fetched and kept, and plug-ins installed from it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use bae_platform::AppDirs;
use bae_platform::links::REPOSITORY;
use bae_platform::settings::write_atomic;
use bae_plugin::PluginManifest;
use bae_plugin::advice::same_major;
use bae_plugin::manifest::MANIFEST_FILE;
use bae_update::signature::{from_hex, measure};
use bae_update::{Problem as Fetching, fetch, unpack};

use crate::catalog::{Catalog, Listing, Release, Remote, Withdrawn, Words};
use crate::github::Found;
use crate::staged::{COMING, passing};
use crate::{Done, Installed, Level, Origin, Problem, Staged, Store};

/// Where the catalog is. The next one is asked only when one does not answer or does not have it;
/// all of them serve the same signed file. One more is one more line.
fn catalogs() -> Vec<String> {
    let repository = REPOSITORY.trim_start_matches("https://github.com/");
    vec![
        // (A branch of its own: nobody but the machines that publish write there. It cannot be
        // called `market` while there are branches `market/…`.)
        format!("https://raw.githubusercontent.com/{repository}/market-catalog/catalog.signed"),
        // For where GitHub does not answer. It has the packages of others, too.
        "https://rimlight.studio/bae/market/catalog.signed".to_owned(),
    ]
}

/// Whose catalogs count. The private half is with whoever publishes (`cargo xtask market`); it
/// is another key than that of BAE's releases.
const KEYS: &[&str] = &["ca7694e2aafeef31e834a140ec40393b061ed6a30a1d4c5ac39f20f14bd34865"];

const LARGEST_CATALOG: u64 = 8 << 20;
const LARGEST_PICTURE: u64 = 2 << 20;

/// What BAE's own catalog is called where it is written down what came from it.
pub(crate) const OURS: &str = "bae";

/// Where a catalog comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// What is installed from here is updated from here, wherever that is by then.
    pub name: String,
    pub addresses: Vec<String>,
    pub keys: Vec<[u8; 32]>,
    /// Where repositories are: only tests have another.
    pub github: String,
}

impl Source {
    /// BAE's own.
    pub fn bae() -> Self {
        // (Another only in a program that was compiled to try it, as in `bae_update`.)
        const ADDRESS: Option<&str> = option_env!("BAE_MARKET_CATALOG");
        const KEY: Option<&str> = option_env!("BAE_MARKET_KEY");
        let (addresses, keys) = match (ADDRESS, KEY) {
            (Some(address), Some(key)) => (vec![address.to_owned()], vec![key]),
            _ => (catalogs(), KEYS.to_vec()),
        };
        let key = |key: &&str| from_hex(key)?.try_into().ok();
        Self {
            name: OURS.into(),
            addresses,
            keys: keys.iter().filter_map(key).collect(),
            github: "https://github.com".into(),
        }
    }
}

/// Finding and installing. Everything here waits for the net or the disk: off the UI thread.
#[derive(Clone, Debug)]
pub struct Market {
    pub store: Store,
    pub(crate) source: Source,
    /// What was fetched: the catalog, pictures, packages on their way.
    pub(crate) folder: PathBuf,
    shipped: Option<Arc<Shipped>>,
}

/// What came with BAE, so that there is a market where nobody answers: a catalog and packages, as
/// a server has them (`cargo xtask dist` puts them there). It is believed as little as a server.
#[derive(Debug)]
struct Shipped {
    folder: PathBuf,
    /// The pictures in the packages are where fetched ones are.
    pictures: OnceLock<()>,
}

const CATALOG: &str = "catalog.signed";

/// A newer version of something that is installed.
#[derive(Clone, Debug)]
pub struct Update {
    pub installed: Installed,
    pub version: semver::Version,
    /// What is new, as far as its author wrote it down.
    pub changes: Words,
    pub from: UpdateFrom,
}

/// Whether new versions out of repositories, which nobody at BAE has looked at, are installed
/// without a question, too. Only once an effect is tried small before it is drawn: its first
/// drawing could hang the graphics card.
const REPOSITORIES_BY_THEMSELVES: bool = true;

impl Update {
    /// Whether it may look otherwise than the installed one: its author says so with another
    /// first number (`1.9` to `2.0`, or `0.2` to `0.3`).
    pub fn is_major(&self) -> bool {
        !same_major(&self.installed.record.version, &self.version)
    }

    /// Whether it is installed without a question: it draws what the old one did, has no code
    /// as far as anybody says, is not one the user went back from, and somebody looked at it.
    pub fn comes_by_itself(&self) -> bool {
        let level = match &self.from {
            UpdateFrom::Market(from) => Some(from.1.level),
            UpdateFrom::GitHub(found) => found.note.as_ref().map(|n| n.release.level),
        };
        let looked_at = REPOSITORIES_BY_THEMSELVES || matches!(self.from, UpdateFrom::Market(_));
        looked_at
            && !self.is_major()
            && level.is_none_or(|l| l == Level::Content)
            && self.installed.record.unwanted.as_ref() != Some(&self.version)
    }

    /// How large the download is, if somebody says.
    pub fn size(&self) -> Option<u64> {
        match &self.from {
            UpdateFrom::Market(from) => Some(from.1.package.size),
            UpdateFrom::GitHub(found) => found.size(),
        }
    }
}

/// The pictures the plug-in in `folder` shows in the market, and what is in them.
fn pictures_in(folder: &Path) -> Vec<(PathBuf, String)> {
    let manifest = fs::read_to_string(folder.join(MANIFEST_FILE)).ok();
    let manifest = manifest.and_then(|text| PluginManifest::parse(&text).ok());
    let about = manifest.and_then(|manifest| manifest.market);
    let pictures = about
        .iter()
        .flat_map(|a| a.cover.iter().chain(&a.screenshots));
    let found = pictures.filter_map(|picture| {
        let parts = picture.split('/');
        let picture = parts.fold(folder.to_owned(), |path, part| path.join(part));
        let (_, sha256) = measure(&picture).ok()?;
        Some((picture, sha256))
    });
    found.collect()
}

/// Where a newer version comes from: the place the installed one is from, no other.
#[derive(Clone, Debug)]
pub enum UpdateFrom {
    Market(Box<(Listing, Release)>),
    GitHub(Box<Found>),
}

impl Market {
    pub fn new(dirs: &AppDirs, source: Source) -> Self {
        Self {
            store: Store::new(dirs),
            source,
            folder: dirs.cache.join("market"),
            shipped: (dirs.shipped("market"))
                .filter(|folder| folder.join(CATALOG).is_file())
                .map(|folder| {
                    Arc::new(Shipped {
                        folder,
                        pictures: OnceLock::new(),
                    })
                }),
        }
    }

    fn kept(&self) -> PathBuf {
        self.folder.join(CATALOG)
    }

    /// The catalog as it was the last time, or as it came with BAE if that is the newer one,
    /// without asking anybody.
    pub fn known(&self) -> Option<Catalog> {
        self.known_with(Catalog::read)
    }

    fn known_with(
        &self,
        decode: fn(&str, &[[u8; 32]]) -> Result<Catalog, Problem>,
    ) -> Option<Catalog> {
        let read = |path: &Path| {
            let text = fs::read_to_string(path).ok()?;
            decode(&text, &self.source.keys).ok()
        };
        let shipped = self.shipped.as_ref();
        let shipped = shipped.and_then(|s| read(&s.folder.join(CATALOG)));
        let kept = read(&self.kept());
        [kept, shipped]
            .into_iter()
            .flatten()
            .reduce(|kept, shipped| match shipped.number > kept.number {
                true => shipped,
                false => kept,
            })
    }

    /// The catalog as it is now, from the first address that has it ([`fetch::first`]: one that
    /// does not answer is passed over within seconds).
    pub fn look(&self) -> Result<Catalog, Problem> {
        let known = self.known();
        let cache = self.folder.join("catalog.etag");
        let saved = fs::read_to_string(&cache).unwrap_or_default();
        let (mut old, mut wrong) = (false, None);
        let read = fetch::first(&self.beside(), |folder| {
            // (The folder is what is remembered of one that does not answer: the pictures are there, too.)
            let is = |a: &&String| a.rsplit_once('/').is_some_and(|(f, _)| f == folder);
            let address = self.source.addresses.iter().find(is);
            let url = address.map_or(folder, String::as_str);
            let tag = known
                .as_ref()
                .and_then(|k| saved.strip_prefix(&format!("{url}\n{}\n", k.number)));
            let Some((text, tag)) =
                fetch::conditional_text(url, LARGEST_CATALOG, tag.unwrap_or(""))?
            else {
                return Ok(None);
            };
            let catalog = Catalog::read(&text, &self.source.keys).map_err(|problem| {
                wrong.get_or_insert(problem);
                Fetching::NotSigned
            })?;
            // (A server that has not heard of the newest one yet, or keeps it back.)
            if known.as_ref().is_some_and(|k| k.number > catalog.number) {
                old = true;
                return Err(Fetching::NoRelease);
            }
            tracing::info!("market: catalog {} from {folder}", catalog.number);
            let meta = format!("{url}\n{}\n{tag}", catalog.number);
            Ok(Some((catalog, text, meta)))
        });
        match (read, known) {
            (Ok(None), known) => known.ok_or(Problem::NoCatalog),
            (Ok(Some((catalog, text, meta))), _) => {
                if let Err(error) = write_atomic(&self.kept(), text.as_bytes()) {
                    tracing::warn!("the catalog is not kept: {error}");
                } else {
                    let _ = write_atomic(&cache, meta.as_bytes());
                }
                Ok(catalog)
            }
            (Err(_), Some(known)) if old => Ok(known),
            (Err(Fetching::NoPackage), _) => Err(Problem::NoCatalog),
            (Err(Fetching::NotSigned), _) => Err(wrong.unwrap_or(Problem::NotSigned)),
            (Err(problem), _) => Err(Problem::Fetching(problem)),
        }
    }

    /// The folders of the catalogs: what is beside them has a relative address.
    fn beside(&self) -> Vec<String> {
        let folder = |a: &String| Some(a.rsplit_once('/')?.0.to_owned());
        self.source.addresses.iter().filter_map(folder).collect()
    }

    /// A file as `to`, whole and the right one: from where it says, and from the folders `beside`,
    /// where one that is somewhere else has the name `named`.
    fn get(
        &self,
        file: &Remote,
        beside: &[String],
        named: Option<&str>,
        to: &Path,
        stop: &AtomicBool,
        at: &dyn Fn(bae_platform::download::Progress),
    ) -> Result<(), Problem> {
        let right = |path: &Path| {
            measure(path).is_ok_and(|(size, sha256)| size == file.size && sha256 == file.sha256)
        };
        if right(to) {
            return Ok(());
        }
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = to.with_extension("part");
        let own = file.url.starts_with("https://").then(|| file.url.clone());
        let name = if own.is_some() {
            named
        } else {
            Some(file.url.as_str())
        };
        // (What came with BAE needs no net. What it is, is looked at all the same.)
        let shipped = self.shipped.as_ref().zip(name);
        let shipped = shipped.map(|(shipped, name)| shipped.folder.join(name));
        if let Some(here) = shipped.filter(|here| right(here)) {
            fs::write(&part, fs::read(here)?)?;
            return Ok(fs::rename(&part, to)?);
        }
        let mut urls: Vec<_> = own.into_iter().collect();
        if let Some(name) = name {
            urls.extend(beside.iter().map(|place| format!("{place}/{name}")));
        }
        let index = fetch::verified(
            &urls,
            &part,
            file.size,
            fetch::Control::Stop(stop),
            at,
            &|| Ok(right(&part)),
        )
        .map_err(Problem::Fetching)?;
        tracing::info!("market: {}", urls[index]);
        fs::rename(&part, to)?;
        Ok(())
    }

    /// Where a picture is once it was fetched.
    pub fn picture_path(&self, picture: &Remote) -> PathBuf {
        let plain = |s: &str| {
            s.chars()
                .filter(char::is_ascii_hexdigit)
                .collect::<String>()
        };
        self.folder.join("pictures").join(plain(&picture.sha256))
    }

    pub fn picture(&self, picture: &Remote, stop: &AtomicBool) -> Result<PathBuf, Problem> {
        if picture.size > LARGEST_PICTURE {
            return Err(Problem::TooLarge);
        }
        let to = self.picture_path(picture);
        if !to.is_file() {
            self.unpack_pictures();
        }
        self.get(picture, &self.beside(), None, &to, stop, &|_| {})?;
        Ok(to)
    }

    /// The pictures of what came with BAE are in its packages, or in the folders of what is built
    /// in: they are put where fetched ones are, by what is in them, all of them once.
    fn unpack_pictures(&self) {
        let Some(shipped) = &self.shipped else {
            return;
        };
        shipped.pictures.get_or_init(|| {
            let folder = self.folder.join("pictures");
            let packages = fs::read_dir(shipped.folder.join("packages"));
            for package in packages.into_iter().flatten().flatten() {
                let coming = passing(&folder, COMING);
                let done = fs::create_dir_all(&coming)
                    .and_then(|()| unpack::zip(&package.path(), &coming, None, 16 << 20));
                if let Err(error) = done {
                    tracing::info!("{}: {error}", package.path().display());
                }
                for (picture, sha256) in pictures_in(&coming) {
                    let _ = fs::rename(picture, folder.join(sha256));
                }
                let _ = fs::remove_dir_all(&coming);
            }
            for plugin in self.store.built_in_folders() {
                for (picture, sha256) in pictures_in(&plugin) {
                    let coming = passing(&folder, COMING);
                    let done = fs::create_dir_all(&folder)
                        .and_then(|()| fs::copy(picture, &coming))
                        .and_then(|_| fs::rename(&coming, folder.join(sha256)));
                    if let Err(error) = done {
                        tracing::info!("{}: {error}", plugin.display());
                    }
                }
            }
        });
    }

    /// Fetches a version and unpacks it to be looked at. What is in it has to be what the
    /// catalog says it is.
    pub fn fetch(
        &self,
        listing: &Listing,
        release: &Release,
        stop: &AtomicBool,
        at: &dyn Fn(bae_platform::download::Progress),
    ) -> Result<Staged, Problem> {
        self.bring(&listing.id, release, &self.beside(), stop, at)
    }

    /// The same with a package that is in one of the folders `beside`.
    pub(crate) fn bring(
        &self,
        id: &str,
        release: &Release,
        beside: &[String],
        stop: &AtomicBool,
        at: &dyn Fn(bae_platform::download::Progress),
    ) -> Result<Staged, Problem> {
        self.bring_for(id, release, beside, stop, at, false)
    }

    /// Check the same catalog fingerprint as an install, using a separate transfer.
    pub fn license_file(&self, id: &str, release: &Release) -> Option<(String, String)> {
        self.bring_for(
            id,
            release,
            &self.beside(),
            &AtomicBool::new(false),
            &|_| {},
            true,
        )
        .ok()?
        .license_file()
    }

    fn bring_for(
        &self,
        id: &str,
        release: &Release,
        beside: &[String],
        stop: &AtomicBool,
        at: &dyn Fn(bae_platform::download::Progress),
        preview: bool,
    ) -> Result<Staged, Problem> {
        if release.package.size > crate::files::MOST_BYTES {
            return Err(Problem::TooLarge);
        }
        // (It becomes the name of a file.)
        if bae_plugin::id::check_plugin_id(id).is_err() {
            return Err(Problem::Fetching(Fetching::Damaged));
        }
        let name = format!("{id}-{}.{}", release.version, crate::pack::EXTENSION);
        let folder = self.folder.join("packages");
        let package = if preview {
            passing(&folder, COMING).with_extension(crate::pack::EXTENSION)
        } else {
            folder.join(&name)
        };
        let named = format!("packages/{name}");
        let fetched = self.get(&release.package, beside, Some(&named), &package, stop, at);
        if preview && fetched.is_err() {
            let _ = fs::remove_file(package.with_extension("part"));
        }
        fetched?;
        let staged = self.store.stage(&package);
        let _ = fs::remove_file(&package);
        let staged = staged?;
        let same = staged.id() == id
            && *staged.package.version() == release.version
            && staged.fingerprint == release.fingerprint
            && staged.level() == release.level;
        match same {
            true => Ok(staged),
            false => Err(Problem::Fetching(Fetching::Damaged)),
        }
    }

    /// Where what [`Self::fetch`] brings is from.
    pub fn origin(&self) -> Origin {
        Origin::Catalog(self.source.name.clone())
    }

    /// Installs what [`Self::fetch`] brought.
    pub fn install(&self, staged: Staged, approval: Option<&str>) -> Result<Done, Problem> {
        self.store.install(staged, self.origin(), approval)
    }

    /// What there is a newer version of, among what came from this catalog. For what came from a
    /// repository see [`Self::follow`].
    pub fn updates(&self, catalog: &Catalog) -> Vec<Update> {
        let ours = self.origin();
        let installed = self.store.all().into_iter();
        let newer = installed.filter_map(|installed| {
            let from_here = match &installed.record.origin {
                // (It came from its repository before that was in the market.)
                Origin::GitHub { repository, .. } => catalog.has_from(installed.id(), repository),
                origin => *origin == ours || installed.built_in,
            };
            let listing = catalog.get(installed.id()).filter(|_| from_here)?;
            let now = &installed.record.version;
            // (The newest that draws the same, and only after that one that may not.)
            let release = (listing.versions.iter())
                .filter(|r| r.fits() && r.version > *now)
                .max_by_key(|r| (same_major(now, &r.version), r.version.clone()))?;
            Some(Update {
                version: release.version.clone(),
                changes: release.changes.clone(),
                from: UpdateFrom::Market(Box::new((listing.clone(), release.clone()))),
                installed,
            })
        });
        newer.collect()
    }

    /// Fetches a newer version, to be installed with the origin that comes with it.
    pub fn fetch_update(
        &self,
        update: &Update,
        catalog: Option<&Catalog>,
        stop: &AtomicBool,
        at: &dyn Fn(bae_platform::download::Progress),
    ) -> Result<(Staged, Origin), Problem> {
        match &update.from {
            UpdateFrom::Market(from) => {
                let staged = self.fetch(&from.0, &from.1, stop, at)?;
                Ok((staged, self.origin()))
            }
            UpdateFrom::GitHub(found) => {
                let staged = self.fetch_found(found, catalog, stop, at)?;
                // (Somebody else's plug-in took its place there.)
                match staged.id() == update.installed.id() {
                    true => Ok((staged, found.origin())),
                    false => Err(Problem::NotAsNoted),
                }
            }
        }
    }

    /// Honor the latest signed withdrawal list before the very first scan, even offline.
    pub fn before_loading(
        &self,
        runtime: &bae_plugin::PluginRuntime,
    ) -> Vec<(Installed, Withdrawn)> {
        self.store.prepare_scan(runtime);
        self.known_with(Catalog::withdrawals)
            .map(|catalog| self.withdraw_for_session(&catalog, runtime))
            .unwrap_or_default()
    }

    /// Block in memory first. A read-only settings file must not lose the rest of the list.
    pub fn withdraw_for_session(
        &self,
        catalog: &Catalog,
        runtime: &bae_plugin::PluginRuntime,
    ) -> Vec<(Installed, Withdrawn)> {
        if catalog.withdrawn.is_empty() {
            return Vec::new();
        }
        let mut stopped = Vec::new();
        for plugin in self.store.all() {
            let record = &plugin.record;
            if let Some(why) =
                catalog.stopped(plugin.id(), &record.version, record.origin.repository())
                && runtime.withdraw(plugin.id())
                && plugin.enabled
            {
                if let Err(problem) = self.store.enable(plugin.id(), false) {
                    tracing::warn!(
                        "withdrawn {} for this session: {}",
                        plugin.id(),
                        problem.sentence()
                    );
                }
                stopped.push((plugin, why.clone()));
            }
        }
        stopped
    }

    /// Check the version on disk after a replacement, rollback or request to enable.
    pub fn check_installed(
        &self,
        catalog: &Catalog,
        runtime: &bae_plugin::PluginRuntime,
        id: &str,
    ) -> Result<(), Problem> {
        let plugin = self.store.get(id)?;
        let record = &plugin.record;
        if let Some(why) = catalog.stopped(id, &record.version, record.origin.repository()) {
            runtime.withdraw(id);
            return Err(Problem::Withdrawn(Box::new(why.why.clone())));
        }
        if runtime.is_withdrawn(id) {
            if plugin.manifest.ae_plugins.is_empty() {
                self.store.enable(id, true)?;
            }
            runtime.clear_withdrawal(id);
        }
        Ok(())
    }

    /// Stops what the catalog says does harm from being loaded, wherever it came from. Which
    /// that were and why, the first time.
    pub fn withdraw(&self, catalog: &Catalog) -> Result<Vec<(Installed, Withdrawn)>, Problem> {
        let mut stopped = Vec::new();
        for installed in self.store.all() {
            let repository = installed.record.origin.repository();
            let version = &installed.record.version;
            if let Some(why) = catalog.stopped(installed.id(), version, repository)
                && self.store.enable(installed.id(), false)?
            {
                stopped.push((installed, why.clone()));
            }
        }
        Ok(stopped)
    }
}
