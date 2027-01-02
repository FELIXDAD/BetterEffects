//! What a saved project says about where its footage is, with the list of this
//! computer's places the app and the MCP server keep
//! (`bae_model::asset::keep_in`; for the whole process, so these tests have
//! one of their own and take turns).

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bae_model::asset::{attrs, keep_in, project_is_at, to_slash};
use bae_model::{AssetFile, AuthorId, CommandRegistry, PrimPath, Project};
use bae_package::{AssetLocation, embed, open_project};
use serde_json::json;

const USER: &str = "xiaoming.zhang";
const FOLDER: &str = "Geheimer Kunde";

struct Desk {
    _turn: MutexGuard<'static, ()>,
    _tmp: tempfile::TempDir,
    root: PathBuf,
    registry: CommandRegistry,
}

impl Desk {
    fn new() -> Self {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let tmp = tempfile::tempdir().unwrap();
        // As projects name files: without Windows' `\\?\`.
        let root = PathBuf::from(to_slash(&tmp.path().canonicalize().unwrap()));
        keep_in(&root.join("state/footage-places"));
        project_is_at(None);
        let mut registry = CommandRegistry::with_builtins();
        bae_package::register_commands(&mut registry);
        Desk {
            _turn: turn,
            _tmp: tmp,
            root,
            registry,
        }
    }

    /// A file of footage, all of its bytes `byte`.
    fn file(&self, name: &str, byte: u8) -> PathBuf {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, [byte; 300]).unwrap();
        path
    }

    /// Imports `file`, or replaces what is at `path` with it.
    fn import(&self, project: &mut Project, path: &str, file: &Path) {
        let at = PrimPath::new(path).unwrap();
        let there = project.stage.has_prim(&at);
        let mut run = |id: &str, params| {
            let who = AuthorId::new("user:test").unwrap();
            self.registry
                .execute(&mut project.stage, &who, id, params)
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        };
        if !there {
            run("prim.create", json!({"path": path, "prim_type": "Asset"}));
        }
        let file = AssetFile::from_path(file, None, false).unwrap();
        run("asset.set_file", json!({"path": at, "file": file}));
    }
}

/// What the project says, as it is stored: `file:relative`, `file:original`.
fn stored(project: &Project, path: &str) -> (Option<String>, String) {
    let prim = project.stage.prim(&PrimPath::new(path).unwrap()).unwrap();
    let text = |attr| prim.value(attr).and_then(|v| v.as_str()).map(str::to_owned);
    (text(attrs::RELATIVE), text(attrs::ORIGINAL).unwrap())
}

fn known(project: &Project, path: &str) -> AssetFile {
    let prim = project.stage.prim(&PrimPath::new(path).unwrap()).unwrap();
    AssetFile::from_prim(&prim).unwrap()
}

/// Everything in the file, every edit in its documents, and the file's bytes.
fn all_text(path: &Path) -> String {
    let raw = fs::read(path).unwrap();
    let mut text = String::new();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&raw)).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if entry.name().unwrap().ends_with(".loro") {
            let doc = bae_model::loro::LoroDoc::new();
            doc.import(&content).unwrap();
            let edits = doc.export_json_updates(&Default::default(), &doc.oplog_vv());
            text.push_str(&serde_json::to_string(&edits.unwrap()).unwrap());
        }
        text.push_str(&String::from_utf8_lossy(&content));
    }
    text + &String::from_utf8_lossy(&raw)
}

/// A `.baez` keeps its edit history, for the team; but not one edit in it says
/// which folders this computer has: not the imports before the project was
/// saved first, nor later ones, a replacement, or footage that was deleted.
#[test]
fn a_baez_never_says_where_its_footage_was() {
    let desk = Desk::new();
    let home = format!("Users/{USER}/{FOLDER}");
    let plate = desk.file(&format!("{home}/plate.mov"), 1);
    let second = desk.file(&format!("{home}/second.mov"), 2);
    let gone = desk.file(&format!("{home}/gone.mov"), 3);
    fs::create_dir_all(desk.root.join("work")).unwrap();
    let path = desk.root.join("work/Film.baez");

    let mut project = Project::new();
    desk.import(&mut project, "/plate", &plate);
    desk.import(&mut project, "/gone", &gone);
    fs::remove_file(&gone).unwrap();
    let left_out = embed::save_as(&mut project, &path).unwrap();
    // The user is told where it was; the file does not say.
    let place = to_slash(&desk.root.join(&home).join("gone.mov"));
    assert_eq!(left_out.missing, [("gone.mov".to_owned(), place)]);
    desk.import(&mut project, "/second", &plate);
    desk.import(&mut project, "/second", &second);
    embed::save(&mut project).unwrap();
    let text = all_text(&path);
    for secret in [USER, FOLDER] {
        assert!(!text.contains(secret), "{secret} is in the file");
    }
    assert!(text.contains("second.mov"));

    // Here the originals are used, and known.
    assert_eq!(known(&project, "/second").original, to_slash(&second));
    let find = |asset: &str| {
        let opened = open_project(&path).unwrap();
        opened.locate(&PrimPath::new(asset).unwrap())
    };
    assert_eq!(find("/second").path(), Some(&*second));
    // Rendered again by somebody else: the project shows what is in it.
    fs::write(&second, [9; 200]).unwrap();
    assert!(matches!(find("/second"), AssetLocation::Packaged { .. }));

    // Another computer.
    keep_in(&desk.root.join("elsewhere/footage-places"));
    let mut theirs = Project::open(&path).unwrap();
    let original = known(&theirs, "/plate").original;
    assert!(original.starts_with("local:") && original.ends_with("/plate.mov"));
    assert!(matches!(find("/plate"), AssetLocation::Packaged { .. }));
    let more = desk.file("more/title.png", 4);
    desk.import(&mut theirs, "/title", &more);
    embed::save(&mut theirs).unwrap();

    // Back here, what this computer knew is still in the project.
    keep_in(&desk.root.join("state/footage-places"));
    let again = Project::open(&path).unwrap();
    assert_eq!(known(&again, "/plate").original, to_slash(&plate));
    assert!(matches!(find("/title"), AssetLocation::Packaged { .. }));
}

/// A `.bae` says where its footage is from itself; the whole path too of one
/// that is far away. Saved to another folder it says it from there, for
/// everybody else too.
#[test]
fn a_bae_says_where_its_footage_is_from_itself() {
    let desk = Desk::new();
    let near = desk.file("job/footage/near.mov", 1);
    let far = desk.file("far.mov", 2);
    let deep = desk.root.join("job/a/b/c/d/e/f");
    fs::create_dir_all(&deep).unwrap();
    let path = desk.root.join("job/Film.bae");

    let mut project = Project::new();
    desk.import(&mut project, "/near", &near);
    let (relative, original) = stored(&project, "/near");
    assert!(relative.is_none() && original.starts_with("local:"));
    embed::save_as(&mut project, &path).unwrap();
    let (relative, original) = stored(&project, "/near");
    assert_eq!(relative.as_deref(), Some("../footage/near.mov"));
    assert!(original.starts_with("local:"), "{original}");
    // A save that fails changes nothing.
    let nowhere = desk.root.join("no/such/folder/Film.bae");
    embed::save_as(&mut project, &nowhere).unwrap_err();
    let (relative, _) = stored(&project, "/near");
    assert_eq!(relative.as_deref(), Some("../footage/near.mov"));
    // Imported while it is open.
    desk.import(&mut project, "/far", &far);
    assert_eq!(stored(&project, "/far").0.as_deref(), Some("../../far.mov"));

    // Seven folders further down: the whole path, and the way there for a
    // computer that has the disk under another name.
    let moved = deep.join("Film.bae");
    embed::save_as(&mut project, &moved).unwrap();
    let up = "../".repeat(7);
    for (asset, file, relative) in [
        ("/near", &near, format!("{up}footage/near.mov")),
        ("/far", &far, format!("{up}../far.mov")),
    ] {
        let want = (Some(relative), to_slash(file));
        assert_eq!(stored(&project, asset), want, "{asset}");
    }
    let other = desk.root.with_extension("mounted elsewhere");
    fs::rename(&desk.root, &other).unwrap();
    let opened = open_project(other.join("job/a/b/c/d/e/f/Film.bae")).unwrap();
    assert_eq!(opened.missing(), []);
    fs::rename(&other, &desk.root).unwrap();
    embed::save_as(&mut project, &desk.root.join("job/a/Film.bae")).unwrap();
    let (relative, _) = stored(&project, "/near");
    assert_eq!(relative.as_deref(), Some("../../footage/near.mov"));

    // On another computer the relative path is all there is.
    keep_in(&desk.root.join("elsewhere/footage-places"));
    let opened = open_project(desk.root.join("job/a/Film.bae")).unwrap();
    assert_eq!(opened.missing(), []);
}

/// An untitled project has only a private copy. First save and Save As must
/// work on another computer with neither that copy nor the extension installed.
#[test]
fn market_footage_first_save() {
    use bae_package::{PackSource, PackageReader, collect_files};

    let desk = Desk::new();
    let raw = desk.file("extension/grid.png", 4);
    let name = format!("{}.png", bae_model::asset::hash_file(&raw).unwrap());
    let staged = desk.file(&format!("data/BAE Footage/{name}"), 4);
    let mut project = Project::new();
    desk.import(&mut project, "/one", &staged);
    desk.import(&mut project, "/two", &staged);
    fs::remove_file(raw).unwrap();
    let mut previous = staged;
    for dir in ["share", "another"] {
        let folder = desk.root.join(dir);
        fs::create_dir(&folder).unwrap();
        let film = folder.join("Film.bae");
        embed::save_as(&mut project, &film).unwrap();
        let copies = folder.join("BAE Footage");
        let copy = copies.join(&name);
        assert!(copy.is_file(), "the staged asset was left behind");
        assert_eq!(fs::read_dir(copies).unwrap().count(), 1);
        assert_eq!(fs::read(&copy).unwrap(), [4; 300]);
        assert_eq!(
            stored(&project, "/one").0,
            Some(format!("../BAE Footage/{name}"))
        );
        fs::remove_file(previous).unwrap();
        previous = copy;
    }

    // Same share mounted at a different path, no local path mappings.
    let peer = desk.root.join("peer");
    fs::rename(desk.root.join("another"), &peer).unwrap();
    keep_in(&desk.root.join("peer-state/places"));
    let opened = open_project(peer.join("Film.bae")).unwrap();
    for path in ["/one", "/two"] {
        let found = opened.locate(&PrimPath::new(path).unwrap());
        assert_eq!(
            found.path(),
            Some(peer.join("BAE Footage").join(&name).as_path())
        );
    }
    let collected = desk.root.join("collected/Film.bae");
    let packed = desk.root.join("Film.baez");
    let mut project = opened.project;
    collect_files(
        &PackSource::project(&project),
        &collected,
        &Default::default(),
    )
    .unwrap();
    assert!(embed::save_as(&mut project, &packed).unwrap().is_empty());
    assert_eq!(PackageReader::open(&packed).unwrap().entries().len(), 1);
    fs::remove_file(peer.join("BAE Footage").join(name)).unwrap();
    for path in [&collected, &packed] {
        assert!(open_project(path).unwrap().missing().is_empty());
    }
}

#[test]
fn market_footage_failed_copy_keeps_all_links() {
    let desk = Desk::new();
    let mut project = Project::new();
    let raw = desk.file("extension/tick.wav", 9);
    let name = format!("{}.wav", bae_model::asset::hash_file(&raw).unwrap());
    let file = desk.file(&format!("data/BAE Footage/{name}"), 9);
    let occupied = desk.file(&format!("work/BAE Footage/{name}"), 3);
    desk.import(&mut project, "/tick", &file);
    let before = stored(&project, "/tick");
    let film = desk.root.join("work/Film.bae");
    assert!(embed::save_as(&mut project, &film).is_err());
    assert!(!film.exists());
    assert_eq!(stored(&project, "/tick"), before);
    assert_eq!(fs::read(&occupied).unwrap(), [3; 300]);
    assert_eq!(fs::read(&file).unwrap(), [9; 300]);
}

/// Only the normal model update travels over the collaboration log. Both
/// clients can resolve the immutable sibling immediately, before the next save.
#[test]
fn market_footage_live_peer_needs_no_extension_or_resave() {
    let desk = Desk::new();
    let share = desk.root.join("shared");
    fs::create_dir(&share).unwrap();
    let film = share.join("Cut.bae");
    let mut local = Project::new();
    embed::save_as(&mut local, &film).unwrap();
    let mut peer = open_project(&film).unwrap();
    let root = local.stage.edit_target().clone();
    let since = peer.project.stage.sublayer(&root).unwrap().version();
    let source = desk.file("extension/drop.wav", 73);
    let managed = bae_package::footage::keep(&source, &share).unwrap();
    desk.import(&mut local, "/click", &managed);
    fs::remove_file(source).unwrap();
    let delta = local
        .stage
        .sublayer(&root)
        .unwrap()
        .export_updates(&since)
        .unwrap();
    keep_in(&desk.root.join("guest/places"));
    peer.project.stage.import_updates(&root, &delta).unwrap();
    assert!(
        known(&peer.project, "/click")
            .original
            .starts_with("local:")
    );
    let item = PrimPath::new("/click").unwrap();
    assert!(!Project::open(&film).unwrap().stage.has_prim(&item));
    let found = peer.locate(&item);
    assert_eq!(found.path(), Some(managed.as_path()));
    assert_eq!(fs::read(found.path().unwrap()).unwrap(), [73; 300]);
}
