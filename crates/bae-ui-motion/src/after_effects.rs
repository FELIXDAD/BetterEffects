//! Copying layers between After Effects and BAE. What was copied in AE is pasted with Edit ▸ Paste:
//! AE keeps copied layers to itself, so BAE has the AE that is open write the selected ones to a
//! file, looks whether they are those that were copied, and pastes them. Edit ▸ Copy to After
//! Effects writes a project of the selected layers and has AE put them into its open comp. Nothing
//! is installed in AE (`bae_platform::after_effects`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bae_interop_ae::ImportReport;
use bae_model::{PrimPath, Stage};
use bae_motion::{from_ae, query};
use bae_platform::after_effects::{AfterEffects, Refused};
use bae_ui::action::ids::NOTICE;
use bae_ui::{Actions, Invocation, PanelContext, tr};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;

use crate::artwork::Source;
use crate::dialogs::{self, SharedDialogs, ae_import};
use crate::session::{Pending, SharedSession};
use crate::{actions::ids, common, why};

const NOT_OPEN: &str = "After Effects is not open.";
const DIALOG: &str = "After Effects has a dialog open. Close it, then try again.";
const SEVERAL: &str = "More than one After Effects is open. Close all but one, then copy again.";
const BUSY: &str = "After Effects is busy. Try again when it is done.";
const NOT_ALLOWED: &str = "BAE may not control After Effects. Allow it in System Settings ▸ Privacy & Security ▸ Automation.";
const SILENT: &str =
    "After Effects does not answer. If it is rendering, try again when it is done.";
const NO_WRITING: &str = "Scripts may not write files in After Effects. Turn on “Allow Scripts to Write Files and Access Network” in its Preferences ▸ Scripting & Expressions.";
const NO_COMP_THERE: &str = "No composition is open in After Effects.";
const NOTHING_SELECTED: &str = "No layer is selected in After Effects.";
const CHANGED: &str =
    "The selection in After Effects is not what was copied any more. Copy the layers again there.";
const FAILED: &str = "After Effects could not do it: {why}";
const TOO_OLD: &str = "This needs After Effects 2023 or later.";
const PASTED: &str = "{n} layers are in “{comp}” in After Effects now.";
const PASTED_IN: &str = "{n} layers are in “{comp}” of {project} now. More than one After Effects is open; this is the one you used last.";
const THE_PROJECT: &str = "the project “{name}”";
const UNSAVED: &str = "a project that was never saved";
const FROM: &str = "Paste from After Effects";
const TO: &str = "Copy to After Effects";
const NOT_THERE: &str = "These are not in After Effects:";
const NO_FONTS: &str = "BAE does not find these fonts on this computer: {fonts}. After Effects may show others in their place.";

pub(crate) const ZH: &[(&str, &str)] = &[
    (NOT_OPEN, "After Effects 没有打开。"),
    (DIALOG, "After Effects 正开着一个对话框，先关掉它再试。"),
    (
        SEVERAL,
        "同时开着不止一个 After Effects，只留一个，再重新复制。",
    ),
    (BUSY, "After Effects 正忙，等它做完再试。"),
    (
        NOT_ALLOWED,
        "系统不让 BAE 控制 After Effects。到“系统设置 ▸ 隐私与安全性 ▸ 自动化”里允许。",
    ),
    (
        SILENT,
        "After Effects 没有回答。它要是正在渲染，等渲染完再试。",
    ),
    (
        NO_WRITING,
        "After Effects 不让脚本写文件。到它的“首选项 ▸ 脚本和表达式”里勾选“允许脚本写入文件和访问网络”，再试一次。",
    ),
    (NO_COMP_THERE, "After Effects 里没有打开合成。"),
    (NOTHING_SELECTED, "After Effects 里没有选中图层。"),
    (CHANGED, "AE 里的选择变了，请在 AE 里重新复制。"),
    (FAILED, "After Effects 没有做成：{why}"),
    (TOO_OLD, "这个功能要 After Effects 2023 或更新的版本。"),
    (PASTED, "{n} 个图层已经放进 After Effects 的合成“{comp}”。"),
    (
        PASTED_IN,
        "{n} 个图层已经放进{project}的合成“{comp}”。现在开着不止一个 After Effects，这是你最后用过的那个。",
    ),
    (THE_PROJECT, "工程“{name}”"),
    (UNSAVED, "一个还没保存过的工程"),
    (FROM, "从 After Effects 粘贴"),
    (TO, "复制到 After Effects"),
    (NOT_THERE, "下面这些没有带到 After Effects："),
    (
        NO_FONTS,
        "BAE 在这台电脑上找不到这些字体：{fonts}。After Effects 可能会显示成别的字体。",
    ),
];

/// Does something with an After Effects: the one that is open, or a test's.
pub trait Ae: Send + Sync {
    /// Its version, 26; `None`: none is open.
    fn version(&self) -> Option<u32>;
    /// Has it write the layers selected in its open comp to `file` (an interchange file), or put
    /// those of `file` (its own kind of project) into that comp.
    fn ask(&self, what: What, file: &Path) -> Result<Said, Why>;
    /// Brings it to the front.
    fn show(&self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Copy,
    Paste,
}

/// How many layers, and where they are.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Said {
    #[serde(default)]
    pub layers: usize,
    #[serde(default)]
    pub comp: String,
    /// The file of its project, empty where that was never saved. Told where more than one After
    /// Effects is open.
    pub project: Option<String>,
}

impl Said {
    /// What the user is told once they are there.
    pub(crate) fn text(&self) -> String {
        let text = match self.project.as_deref() {
            None => tr(PASTED).to_owned(),
            Some("") => tr(PASTED_IN).replace("{project}", tr(UNSAVED)),
            Some(name) => {
                let project = tr(THE_PROJECT).replace("{name}", name);
                tr(PASTED_IN).replace("{project}", &project)
            }
        };
        text.replace("{n}", &self.layers.to_string())
            .replace("{comp}", &self.comp)
    }
}

/// Why it did not do it, in the words of the window.
pub type Why = String;

/// The app's; without it the one of this computer.
#[derive(Clone)]
pub struct Link(pub Arc<dyn Ae>);

/// Writes a project whose files are found from a folder as the new file of the After Effects with
/// this version.
type Write = dyn Fn(&Stage, Option<&Path>, &Path, u32) -> Result<Unlike, String> + Send + Sync;

/// What is not in the file as it is in BAE.
#[derive(Clone, Debug, Default)]
pub struct Unlike {
    /// What After Effects has no place for.
    pub lacks: Vec<String>,
    /// Fonts BAE does not find on this computer.
    pub fonts: Vec<String>,
}

impl Unlike {
    fn text(&self) -> String {
        let mut text = Vec::new();
        if !self.lacks.is_empty() {
            text.push(format!("{}\n{}", tr(NOT_THERE), self.lacks.join("\n")));
        }
        if !self.fonts.is_empty() {
            text.push(tr(NO_FONTS).replace("{fonts}", &self.fonts.join(", ")));
        }
        text.join("\n\n")
    }
}

/// What the app writes AE projects with.
#[derive(Clone)]
pub struct Writer(pub Arc<Write>);

/// One at a time goes to After Effects.
static ONE: Mutex<()> = Mutex::new(());

/// Edit ▸ Paste (`at`: at the current time). False: the last copy was not one of layers in After
/// Effects.
pub(crate) fn paste(cx: &PanelContext<'_>, session: &SharedSession, id: &'static str) -> bool {
    let Some(source) = session.lock().artwork.ae_source() else {
        return false;
    };
    // (Without a window there is nobody to press it.)
    let Some(actions) = cx.resources.get::<Actions>().cloned() else {
        return false;
    };
    let Some(info) = common::active_comp(cx.stage, session) else {
        why::say(cx, id, why::NO_COMP);
        return true;
    };
    let before = query::comp_layers(cx.stage, &info.path);
    let (above, now) = {
        let s = session.lock();
        let above = before.iter().find(|l| s.selected_layers.contains(l));
        (above.cloned(), s.time(&info.path))
    };
    let mut params = json!({"comp": info.path, "above": above, "project_dir": folder(cx)});
    if id == ids::PASTE_AT_TIME {
        params["time"] = json!(now);
    }
    let (link, dialogs) = (link(cx), dialogs::shared(cx.resources));
    // (Plug-ins may still be being read: the ones of these layers are now.)
    let (session, effects) = (session.clone(), crate::ae_effect_lookup(cx.resources));
    aside("paste from After Effects", move || {
        let _one = ONE.lock();
        let began = Instant::now();
        let gave = layers(&*source, &*link.0, &effects);
        let ms = began.elapsed().as_millis();
        tracing::info!("asked After Effects for the layers copied there: {ms} ms");
        match gave {
            Ok((file, report)) => {
                params["file"] = json!(file);
                session.lock().expect(Pending::NewLayers {
                    comp: info.path,
                    before,
                });
                actions.send(Invocation::with_params("layer.paste_from_ae", params));
                say_differences(&dialogs, &report);
            }
            Err(why) => tell(&actions, id, &why),
        }
        bae_gpu::warm_up::request_redraw();
    })
}

/// The file with the layers that were copied, and what of them BAE does not have.
fn layers(
    source: &dyn Source,
    ae: &dyn Ae,
    effects: bae_interop_ae::EffectLookup<'_>,
) -> Result<(PathBuf, ImportReport), Why> {
    let copied = source.ae_exchange();
    let file = file("from-ae", bae_interop_ae::FILE_SUFFIX)?;
    ae.ask(What::Copy, &file)?;
    let failed = |error: &dyn std::fmt::Display| tr(FAILED).replace("{why}", &error.to_string());
    let gave = bae_interop_ae::Interchange::read(&file).map_err(|e| failed(&e))?;
    if copied.is_some_and(|copied| !gave.can_be_the_copy(&copied)) {
        return Err(tr(CHANGED).to_owned());
    }
    let report = bae_interop_ae::preview_import(&file, effects, None).map_err(|e| failed(&e))?;
    Ok((file, report))
}

fn say_differences(dialogs: &SharedDialogs, report: &ImportReport) {
    if !report.is_clean() {
        dialogs
            .lock()
            .enqueue_alert(tr(FROM), ae_import::differences(report), false);
    }
}

/// Edit ▸ Copy to After Effects: the selected layers, into AE's open comp above what is selected
/// there. BAE's own clipboard stays as it is.
pub(crate) fn copy_to(cx: &PanelContext<'_>, session: &SharedSession, layers: &[PrimPath]) {
    let id = ids::COPY_TO_AE;
    let comp = layers.first().and_then(|l| query::owning_comp(cx.stage, l));
    let resources = cx.resources;
    let window = resources.get::<Writer>().zip(resources.get::<Actions>());
    let (Some(comp), Some((writer, actions))) = (comp, window) else {
        why::say(cx, id, why::NO_LAYER);
        return;
    };
    let now = session.lock().time(&comp);
    let copied = bae_motion::copy_layers(cx.stage, layers, now);
    let alone = from_ae::Alone::of(cx.stage, &comp, copied);
    let folder = base(cx);
    let (link, dialogs) = (link(cx), dialogs::shared(resources));
    let (writer, actions) = (writer.clone(), actions.clone());
    aside("copy to After Effects", move || {
        let _one = ONE.lock();
        let began = Instant::now();
        let failed = |e: &dyn std::fmt::Display| tr(FAILED).replace("{why}", &e.to_string());
        let sent = (|| {
            let version = link.0.version().ok_or_else(|| tr(NOT_OPEN).to_owned())?;
            if version < OLDEST {
                return Err(tr(TOO_OLD).to_owned());
            }
            let stage = alone.project().map_err(|e| failed(&e))?;
            let file = file("from-bae", ".aep")?;
            let unlike = (writer.0)(&stage, folder.as_deref(), &file, version)?;
            let written = began.elapsed().as_millis();
            let said = link.0.ask(What::Paste, &file);
            // (After Effects that did not answer in time is not to do it later.)
            let _ = std::fs::remove_file(&file);
            let said = said?;
            let all = began.elapsed().as_millis();
            tracing::info!("copied to After Effects: {written} ms to write, {all} ms in all");
            Ok((said, unlike.text()))
        })();
        match sent {
            Ok((said, unlike)) => {
                tell(&actions, id, &said.text());
                if unlike.is_empty() && std::env::var_os("BAE_LAYER_WINDOW_TEST").is_none() {
                    link.0.show();
                } else if !unlike.is_empty() {
                    dialogs.lock().enqueue_alert(tr(TO), unlike, false);
                }
            }
            Err(why) => tell(&actions, id, &why),
        }
        bae_gpu::warm_up::request_redraw();
    });
}

/// The first After Effects whose projects BAE writes.
const OLDEST: u32 = 23;

fn aside(name: &str, work: impl FnOnce() + Send + 'static) -> bool {
    let thread = std::thread::Builder::new().name(name.into());
    // (Layers can be nested deeply.)
    let thread = thread.stack_size(crate::artwork::STACK);
    thread.spawn(work).is_ok()
}

fn tell(actions: &Actions, command: &str, text: &str) {
    let params = json!({"text": text, "log": format!("{command}: {text}")});
    actions.send(Invocation::with_params(NOTICE, params));
}

fn link(cx: &PanelContext<'_>) -> Link {
    let link = cx.resources.get::<Link>().cloned();
    link.unwrap_or_else(|| Link(Arc::new(System)))
}

/// Where the project is: its folder, and that of a `.bae` folder is that folder.
fn base(cx: &PanelContext<'_>) -> Option<PathBuf> {
    let file = cx.resources.get::<bae_ui::files::ProjectFile>()?.get()?;
    match file.is_dir() {
        true => Some(file),
        false => file.parent().map(Path::to_owned),
    }
}

fn folder(cx: &PanelContext<'_>) -> Option<String> {
    Some(base(cx)?.to_string_lossy().into_owned())
}

/// The folder BAE and After Effects pass files in.
fn exchange() -> Result<PathBuf, Why> {
    let failed = |e: &dyn std::fmt::Display| tr(FAILED).replace("{why}", &e.to_string());
    let dirs = bae_platform::AppDirs::resolve().map_err(|e| failed(&e))?;
    let folder = dirs.state.join("after-effects");
    std::fs::create_dir_all(&folder).map_err(|e| failed(&e))?;
    Ok(folder)
}

/// A file for one paste. It stays until a few pastes later: the window reads it after this.
fn file(name: &str, ending: &str) -> Result<PathBuf, Why> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed) % 4;
    let file = exchange()?.join(format!("{name}-{}-{next}{ending}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    Ok(file)
}

/// The After Effects of this computer.
struct System;

/// It runs a script at once if it runs it at all; where it does not, it says nothing. (macOS asks
/// the user the first time.)
const BEGINS: Duration = Duration::from_secs(if cfg!(target_os = "macos") { 30 } else { 8 });
const LONGEST: Duration = Duration::from_secs(300);
const WRITES: Duration = Duration::from_secs(1);

impl Ae for System {
    fn version(&self) -> Option<u32> {
        AfterEffects::open()?.version()
    }

    fn ask(&self, what: What, file: &Path) -> Result<Said, Why> {
        let (ae, does) = match what {
            What::Copy => (AfterEffects::that_copied().map_err(refused)?, "copy"),
            What::Paste => (AfterEffects::open(), "paste"),
        };
        let ae = ae.ok_or_else(|| tr(NOT_OPEN).to_owned())?;
        ae.is_ready().map_err(refused)?;
        ae.before_the_others().map_err(refused)?;
        let failed = |e: &dyn std::fmt::Display| tr(FAILED).replace("{why}", &e.to_string());
        let folder = exchange()?;
        let script = folder.join("bae-layers.jsx");
        let text = bae_interop_ae::jsx::layers_script();
        if std::fs::read_to_string(&script).ok().as_ref() != Some(&text) {
            std::fs::write(&script, text).map_err(|e| failed(&e))?;
        }
        let talk = Talk::new(&folder).map_err(|e| failed(&e))?;
        let line = format!(
            "$.evalFile(new File('{}'));BAE_LAYERS.answer('{does}','{}','{}')",
            uri(&script),
            uri(file),
            uri(&talk.0)
        );
        let behind = what == What::Copy;
        let mut asked = ae.run(&line, behind).map_err(|e| failed(&e))?;
        let (since, mut empty) = (Instant::now(), None);
        loop {
            if let Ok(said) = std::fs::read_to_string(&talk.0) {
                let mut said = answer(&said)?;
                said.project = said.project.filter(|_| AfterEffects::are_several());
                return Ok(said);
            }
            if let Some(why) = asked.refused() {
                return Err(refused(why));
            }
            // (It is made empty first, and stays so where scripts may not write files.)
            let begun = std::fs::metadata(talk.with(BEGUN)).ok().map(|m| m.len());
            empty = begun
                .filter(|n| *n == 0)
                .map(|_| empty.unwrap_or_else(Instant::now));
            if empty.is_some_and(|at| at.elapsed() > WRITES) {
                return Err(tr(NO_WRITING).to_owned());
            }
            if since.elapsed() > if begun.is_some() { LONGEST } else { BEGINS } {
                return Err(ae
                    .is_ready()
                    .map_or_else(refused, |()| tr(SILENT).to_owned()));
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn show(&self) {
        if let Some(ae) = AfterEffects::open() {
            ae.show();
        }
    }
}

fn refused(why: Refused) -> Why {
    let why = match why {
        Refused::Dialog => DIALOG,
        Refused::Busy => BUSY,
        Refused::Several => SEVERAL,
        Refused::NotAllowed => NOT_ALLOWED,
        Refused::Failed => SILENT,
    };
    tr(why).to_owned()
}

/// What `BAE_LAYERS.answer` wrote.
fn answer(said: &str) -> Result<Said, Why> {
    #[derive(Deserialize)]
    struct Answer {
        error: Option<String>,
        #[serde(default)]
        why: String,
        #[serde(flatten)]
        said: Said,
    }
    let failed = |e: &str| tr(FAILED).replace("{why}", e);
    let answer: Answer =
        bae_model::read_json(said.as_bytes()).map_err(|e| failed(&e.to_string()))?;
    match answer.error.as_deref() {
        None => Ok(answer.said),
        Some("no comp") => Err(tr(NO_COMP_THERE).to_owned()),
        Some("no layers") => Err(tr(NOTHING_SELECTED).to_owned()),
        Some(_) => Err(failed(&answer.why)),
    }
}

/// The file of one answer. The script does nothing without `.wanted` beside it: After Effects can
/// come to it long after BAE gave up.
struct Talk(PathBuf);

const WANTED: &str = ".wanted";
const BEGUN: &str = ".begun";

impl Talk {
    fn new(folder: &Path) -> std::io::Result<Self> {
        // A delayed script must not find the next request's permission file.
        static REQUEST: AtomicU32 = AtomicU32::new(0);
        let id = REQUEST.fetch_add(1, Ordering::Relaxed);
        let talk = Talk(folder.join(format!("answer-{}-{id}.json", std::process::id())));
        talk.clear();
        std::fs::write(talk.with(WANTED), "")?;
        Ok(talk)
    }

    fn with(&self, ending: &str) -> PathBuf {
        let mut name = self.0.clone().into_os_string();
        name.push(ending);
        name.into()
    }

    fn clear(&self) {
        for file in [&self.with(WANTED), &self.with(BEGUN), &self.0] {
            let _ = std::fs::remove_file(file);
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.clear();
    }
}

/// `path` as ExtendScript names files, in letters any code page has: `/c/Temp/%E7%8E%8B/…`.
fn uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = match cfg!(windows) {
        true => text.replace('\\', "/"),
        false => text.into_owned(),
    };
    let text = match text.split_once(":/") {
        Some((drive, rest)) if cfg!(windows) && drive.len() == 1 => {
            format!("/{}/{rest}", drive.to_lowercase())
        }
        _ => text,
    };
    let mut uri = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' => {
                uri.push(char::from(byte));
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timed_out_script_stays_cancelled_during_the_next_request() {
        let folder = tempfile::tempdir().unwrap();
        let wanted = Talk::new(folder.path()).unwrap().with(WANTED);
        let current = Talk::new(folder.path()).unwrap();
        assert!(!wanted.exists());
        assert!(current.with(WANTED).exists());
    }

    #[test]
    fn answers_of_the_script() {
        let said = answer(r#"{"layers":3,"comp":"镜头"}"#).unwrap();
        assert_eq!((said.layers, said.comp.as_str()), (3, "镜头"));
        for (said, why) in [
            (r#"{"error":"no comp"}"#, NO_COMP_THERE),
            (r#"{"error":"no layers"}"#, NOTHING_SELECTED),
        ] {
            assert_eq!(answer(said).unwrap_err(), tr(why));
        }
        let failed = answer(r#"{"error":"failed","why":"nope (line 3)"}"#).unwrap_err();
        assert!(failed.contains("nope (line 3)"), "{failed}");
    }

    #[test]
    fn files_as_extendscript_names_them() {
        let (path, name) = match cfg!(windows) {
            true => (r"C:\Temp\王 a'b\x.jsx", "/c/Temp/%E7%8E%8B%20a%27b/x.jsx"),
            false => ("/tmp/王 a'b/x.jsx", "/tmp/%E7%8E%8B%20a%27b/x.jsx"),
        };
        assert_eq!(uri(Path::new(path)), name);
    }
}
