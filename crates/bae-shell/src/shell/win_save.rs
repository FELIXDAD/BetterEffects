//! Save As on Windows: an IFileSaveDialog with our own IFileDialogEvents (issue
//! #126), because rfd cannot stop the dialog from walking into a `.bae` project
//! folder. The decisions live in [`SaveGuard`]; this module only wires them to
//! the callbacks:
//!
//! * `OnFolderChanging` into an existing project: navigation is refused, the
//!   dialog closes and the project's path is the answer.
//! * `OnFileOk`: a typed `proj` that the default extension turns into an
//!   existing `proj.bae` is that project. `FOS_NOTESTFILECREATE` keeps the dialog
//!   from first trying to create a file over the folder ("You don't have
//!   permission to save in this location"); write errors are reported by Save As
//!   in our own words instead.
//! * `OnOverwrite` for a project: accepted silently, Save As asks its own
//!   "Replace?" question. Existing `.baez` files keep the system's prompt.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    CDCS_ENABLEDVISIBLE, CDCS_VISIBLE, FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE,
    FDEOR_ACCEPT, FDEOR_DEFAULT, FDESVR_DEFAULT, FOS_FORCEFILESYSTEM, FOS_NOTESTFILECREATE,
    FileSaveDialog, IFileDialog, IFileDialogControlEvents, IFileDialogControlEvents_Impl,
    IFileDialogCustomize, IFileDialogEvents, IFileDialogEvents_Impl, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{
    BOOL, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Ref, Result as WinResult, implement,
};

use super::save_guard::{SaveGuard, typed_path};

/// One Save As dialog.
pub struct SaveRequest<'a> {
    pub title: &'a str,
    /// Suggested file name.
    pub name: &'a str,
    /// Folder to start in.
    pub dir: Option<&'a Path>,
    /// File types: label and extension (no dot); the first is the default.
    pub types: &'a [(&'a str, &'a str)],
    pub parent: Option<HWND>,
}

/// The chosen path and 1-based file type. Two AE versions share an extension.
pub fn pick(request: &SaveRequest<'_>) -> Option<(PathBuf, u32)> {
    let _com = Com::init();
    match show(request) {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!("save dialog: {error}");
            None
        }
    }
}

/// The dialog's events, sharing one [`SaveGuard`] with [`show`].
#[implement(IFileDialogEvents, IFileDialogControlEvents)]
struct Events {
    // Only Save As treats project directories as files.
    guard: Option<Rc<RefCell<SaveGuard>>>,
    /// File types' extensions, by the dialog's 1-based type index.
    extensions: Vec<String>,
    folder: Rc<RefCell<Option<String>>>,
}

fn show(request: &SaveRequest<'_>) -> windows::core::Result<Option<(PathBuf, u32)>> {
    // SAFETY: COM is initialized on this thread (`pick`); the class and interface
    // are the documented FileSaveDialog / IFileSaveDialog pair.
    let dialog: IFileSaveDialog =
        unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)? };
    let guard = Rc::new(RefCell::new(SaveGuard::default()));
    let events: IFileDialogEvents = Events {
        guard: Some(guard.clone()),
        folder: Rc::default(),
        extensions: request.types.iter().map(|(_, e)| (*e).to_owned()).collect(),
    }
    .into();
    configure(&dialog, request)?;
    // SAFETY: `dialog` and `events` are live COM objects on this thread; Show is
    // modal and returns before they are released, and the events are unadvised
    // before `guard` is read.
    unsafe {
        let cookie = dialog.Advise(&events)?;
        let shown = dialog.Show(request.parent);
        let _ = dialog.Unadvise(cookie);
        let result = match shown {
            Ok(()) => dialog.GetResult().ok().and_then(|item| item_path(&item)),
            Err(_) => None, // cancelled, or closed by OnFolderChanging
        };
        let selected = dialog.GetFileTypeIndex().unwrap_or_default();
        Ok(guard
            .borrow_mut()
            .picked(result)
            .map(|path| (path, selected)))
    }
}

fn configure(dialog: &IFileSaveDialog, request: &SaveRequest<'_>) -> windows::core::Result<()> {
    let names: Vec<HSTRING> = request
        .types
        .iter()
        .map(|(n, _)| HSTRING::from(*n))
        .collect();
    let specs: Vec<HSTRING> = request
        .types
        .iter()
        .map(|(_, e)| HSTRING::from(format!("*.{e}")))
        .collect();
    let types: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .zip(&specs)
        .map(|(name, spec)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(spec.as_ptr()),
        })
        .collect();
    // SAFETY: every string passed (including the ones `types` points into) is an
    // HSTRING that outlives these calls; the dialog copies what it keeps.
    unsafe {
        dialog.SetTitle(&HSTRING::from(request.title))?;
        dialog.SetFileTypes(&types)?;
        let extension = Path::new(request.name).extension();
        let selected = request
            .types
            .iter()
            .position(|(_, ext)| extension.is_some_and(|e| e.eq_ignore_ascii_case(ext)))
            .unwrap_or(0);
        dialog.SetFileTypeIndex((selected + 1) as u32)?;
        // Set before Show, the default extension follows the chosen file type.
        if let Some((_, ext)) = request.types.get(selected) {
            dialog.SetDefaultExtension(&HSTRING::from(*ext))?;
        }
        dialog.SetFileName(&HSTRING::from(request.name))?;
        if let Some(dir) = request.dir
            && let Ok(folder) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir), None)
        {
            dialog.SetFolder(&folder)?;
        }
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOTESTFILECREATE)?;
    }
    Ok(())
}

impl IFileDialogEvents_Impl for Events_Impl {
    fn OnFileOk(&self, pfd: Ref<'_, IFileDialog>) -> windows::core::Result<()> {
        let Some(dialog) = pfd.as_ref() else {
            return Ok(());
        };
        let Some(guard) = &self.guard else {
            // The edit box no longer owns its text after Show returns.
            self.folder.replace(subfolder(&dialog.cast()?)?);
            return Ok(());
        };
        let mut candidates = Vec::new();
        // SAFETY: the dialog calls back on its own thread with itself; these are
        // the getters documented as valid during OnFileOk.
        unsafe {
            if let Some(result) = dialog.GetResult().ok().and_then(|i| item_path(&i)) {
                candidates.push(result);
            }
            let folder = dialog.GetFolder().ok().and_then(|i| item_path(&i));
            let typed = dialog.GetFileName().ok().and_then(take_string);
            let ext = dialog
                .GetFileTypeIndex()
                .ok()
                .and_then(|i| self.extensions.get((i as usize).checked_sub(1)?))
                .map_or("", String::as_str);
            if let (Some(folder), Some(typed)) = (folder, typed)
                && let Some(path) = typed_path(&folder, &typed.to_string_lossy(), ext)
            {
                candidates.push(path);
            }
        }
        guard.borrow_mut().file_ok(&candidates);
        Ok(())
    }

    fn OnFolderChanging(
        &self,
        pfd: Ref<'_, IFileDialog>,
        psifolder: Ref<'_, IShellItem>,
    ) -> windows::core::Result<()> {
        let (Some(guard), Some(dialog), Some(target)) = (
            &self.guard,
            pfd.as_ref(),
            psifolder.as_ref().and_then(item_path),
        ) else {
            return Ok(());
        };
        // SAFETY: `dialog` is the live dialog calling back.
        let current = unsafe { dialog.GetFolder() }
            .ok()
            .and_then(|i| item_path(&i));
        let chosen = guard
            .borrow_mut()
            .folder_changing(&target, current.as_deref());
        if !chosen {
            return Ok(());
        }
        // Refuse the navigation (any failure but E_NOTIMPL does) and close; Show
        // returns this code and `show` takes the project from the guard.
        let cancelled = HRESULT::from_win32(ERROR_CANCELLED.0);
        // SAFETY: Close is documented to be called from the dialog's callbacks.
        unsafe {
            let _ = dialog.Close(cancelled);
        }
        Err(cancelled.into())
    }

    fn OnFolderChange(&self, pfd: Ref<'_, IFileDialog>) -> windows::core::Result<()> {
        if let Some(guard) = &self.guard {
            guard.borrow_mut().folder_changed();
        } else if let Some(dialog) = pfd.as_ref() {
            align_folder(dialog);
        }
        Ok(())
    }

    fn OnSelectionChange(&self, _pfd: Ref<'_, IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnShareViolation(
        &self,
        _pfd: Ref<'_, IFileDialog>,
        _psi: Ref<'_, IShellItem>,
    ) -> windows::core::Result<FDE_SHAREVIOLATION_RESPONSE> {
        Ok(FDESVR_DEFAULT)
    }

    fn OnTypeChange(&self, _pfd: Ref<'_, IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnOverwrite(
        &self,
        _pfd: Ref<'_, IFileDialog>,
        psi: Ref<'_, IShellItem>,
    ) -> windows::core::Result<FDE_OVERWRITE_RESPONSE> {
        let Some(guard) = &self.guard else {
            return Ok(FDEOR_DEFAULT);
        };
        let ours = psi
            .as_ref()
            .and_then(item_path)
            .is_some_and(|p| guard.borrow().overwrite_is_ours(&p));
        Ok(if ours { FDEOR_ACCEPT } else { FDEOR_DEFAULT })
    }
}

const FOLDER: u32 = 1;
const NAME: u32 = 2;

// The Shell places both controls at the same x. Inset the name to the
// checkbox caption if this Windows version exposes that pair of controls.
fn align_folder(dialog: &IFileDialog) {
    use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::Ole::IOleWindow;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, FindWindowExW, GW_HWNDNEXT, GetClientRect, GetWindow, MoveWindow,
        WINDOWPOS, WM_NCDESTROY, WM_WINDOWPOSCHANGING,
    };
    use windows::core::w;

    // The Shell can reset the child width after the folder change, clipping
    // the right edge. Constrain every layout to the remaining host width.
    unsafe extern "system" fn fit(
        edit: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: Windows supplies a writable WINDOWPOS for this message.
        unsafe {
            if msg == WM_WINDOWPOSCHANGING {
                let pos = &mut *(l.0 as *mut WINDOWPOS);
                // The checkbox and gap occupy 17 px at 100%, 25 px at 150%.
                pos.x = (GetDpiForWindow(edit) as i32 * 33 + 96) / 192;
                // The Shell batches these moves. The host may not have its
                // new size yet, so use the incoming width of the edit itself.
                pos.cx = (pos.cx - pos.x).max(0);
            } else if msg == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(edit, Some(fit), id);
            }
            DefSubclassProc(edit, msg, w, l)
        }
    }

    unsafe extern "system" fn find(group: HWND, title: LPARAM) -> BOOL {
        let label = PCWSTR(title.0 as *const u16);
        let mut r = RECT::default();
        // SAFETY: Only our dialog's checkbox host and the immediately
        // following edit host are considered. Stay inside its client area.
        unsafe {
            if FindWindowExW(Some(group), None, w!("Button"), label).is_ok()
                && let Ok(next) = GetWindow(group, GW_HWNDNEXT)
                && let Ok(edit) = FindWindowExW(Some(next), None, w!("Edit"), PCWSTR::null())
                && GetClientRect(next, &mut r).is_ok()
                && SetWindowSubclass(edit, Some(fit), 1, 0).as_bool()
            {
                if r.right > r.bottom && r.bottom > 0 {
                    let _ = MoveWindow(edit, 0, 0, r.right, r.bottom, true);
                }
                return false.into();
            }
        }
        true.into()
    }
    let title = HSTRING::from(crate::i18n::tr("Save in subfolder"));
    // SAFETY: Synchronous on the dialog thread. The title outlives enumeration.
    unsafe {
        if let Ok(ole) = dialog.cast::<IOleWindow>()
            && let Ok(window) = ole.GetWindow()
            && !window.is_invalid()
        {
            let _ = EnumChildWindows(Some(window), Some(find), LPARAM(title.as_ptr() as isize));
        }
    }
}

fn enable_name(custom: &IFileDialogCustomize, checked: bool) -> windows::core::Result<()> {
    let state = if checked {
        CDCS_ENABLEDVISIBLE
    } else {
        CDCS_VISIBLE
    };
    // SAFETY: NAME belongs to this dialog.
    unsafe { custom.SetControlState(NAME, state) }
}

fn subfolder_controls(
    dialog: &IFileSaveDialog,
    folder: &str,
    checked: bool,
) -> windows::core::Result<IFileDialogCustomize> {
    let custom: IFileDialogCustomize = dialog.cast()?;
    // SAFETY: The dialog copies the labels. A group stacks its controls vertically.
    unsafe {
        custom.StartVisualGroup(3, &HSTRING::from(""))?;
        custom.AddCheckButton(
            FOLDER,
            &HSTRING::from(crate::i18n::tr("Save in subfolder")),
            checked,
        )?;
        custom.AddEditBox(NAME, &HSTRING::from(folder))?;
        custom.EndVisualGroup()?;
    }
    enable_name(&custom, checked)?;
    Ok(custom)
}

fn subfolder(custom: &IFileDialogCustomize) -> windows::core::Result<Option<String>> {
    // SAFETY: The controls are still live during OnFileOk. GetEditBoxText
    // transfers the allocated string to the caller, freed by take_string.
    unsafe {
        if !custom.GetCheckButtonState(FOLDER)?.as_bool() {
            return Ok(None);
        }
        let name = take_string(PWSTR(custom.GetEditBoxText(NAME)?)).unwrap_or_default();
        Ok(Some(name.to_string_lossy().into_owned()))
    }
}

fn output_events(folder: Rc<RefCell<Option<String>>>) -> IFileDialogEvents {
    Events {
        guard: None,
        folder,
        extensions: Vec::new(),
    }
    .into()
}

pub(super) fn output(
    parent: Option<HWND>,
    request: &bae_ui::files::SaveRequest,
    folder: &str,
    checked: bool,
) -> windows::core::Result<Option<(PathBuf, Option<String>)>> {
    let _com = Com::init();
    let types: Vec<_> = request
        .filters
        .iter()
        .flat_map(|(label, extensions)| {
            extensions
                .iter()
                .map(move |ext| (label.as_str(), ext.as_str()))
        })
        .collect();
    // SAFETY: COM is initialized on the calling thread.
    let dialog: IFileSaveDialog =
        unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)? };
    configure(
        &dialog,
        &SaveRequest {
            title: &request.title,
            name: &request.file_name,
            dir: request.directory.as_deref(),
            types: &types,
            parent,
        },
    )?;
    subfolder_controls(&dialog, folder, checked)?;
    let name = Rc::default();
    let events = output_events(Rc::clone(&name));
    // SAFETY: Synchronous on this thread. Release the event subscription even on cancel.
    unsafe {
        let cookie = dialog.Advise(&events)?;
        let result = dialog.Show(parent);
        let _ = dialog.Unadvise(cookie);
        if result.is_err() {
            return Ok(None);
        }
        Ok(item_path(&dialog.GetResult()?).map(|path| (path, name.take())))
    }
}

type Controls<'a> = Ref<'a, IFileDialogCustomize>;

impl IFileDialogControlEvents_Impl for Events_Impl {
    fn OnCheckButtonToggled(&self, custom: Controls<'_>, id: u32, checked: BOOL) -> WinResult<()> {
        if id == FOLDER
            && let Some(custom) = custom.as_ref()
        {
            enable_name(custom, checked.as_bool())?;
        }
        Ok(())
    }

    fn OnItemSelected(&self, _: Controls<'_>, _: u32, _: u32) -> WinResult<()> {
        Ok(())
    }
    fn OnButtonClicked(&self, _: Controls<'_>, _: u32) -> WinResult<()> {
        Ok(())
    }
    fn OnControlActivating(&self, _: Controls<'_>, _: u32) -> WinResult<()> {
        Ok(())
    }
}

/// A shell item's file-system path (`None` for virtual items).
pub(super) fn item_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: `item` is a live shell item; the returned string is freed by
    // `take_string`.
    let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    take_string(name).map(PathBuf::from)
}

/// A COM-allocated string, copied; frees it.
fn take_string(s: PWSTR) -> Option<OsString> {
    if s.is_null() {
        return None;
    }
    // SAFETY: `s` is a non-null, NUL-terminated string the shell allocated with
    // CoTaskMemAlloc and handed to us; it is copied, then freed exactly once.
    unsafe {
        let text = s.to_hstring().to_os_string();
        CoTaskMemFree(Some(s.0 as *const std::ffi::c_void));
        Some(text)
    }
}

/// Read only the stored target on the background indexer. No execution,
/// no Resolve (search, network or UI), and no changes to the link.
pub(crate) fn preset_shortcut(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::System::Com::{IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::Interface;
    let _com = Com::init();
    let mut name = [0u16; 260];
    // SAFETY: this thread holds COM until after both interfaces are dropped.
    // The path is NUL terminated, the output slice sized by the binding.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(path), STGM_READ)
            .ok()?;
        link.GetPath(&mut name, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
    }
    let end = name.iter().position(|&x| x == 0)?;
    let target = PathBuf::from(OsString::from_wide(&name[..end]));
    if !preset_drive(&target, |root| {
        // SAFETY: the root is a NUL-terminated drive letter and backslash.
        unsafe { GetDriveTypeW(&HSTRING::from(root)) }
    }) {
        return None;
    }
    // A disconnected mapped library is retried on the next background scan.
    target.exists().then_some(target)
}

fn preset_drive(path: &Path, kind: impl FnOnce(&Path) -> u32) -> bool {
    use std::path::{Component, Prefix};
    // Reject UNC before asking Windows anything about that host. A drive
    // explicitly mapped by the user is allowed (removable, fixed or remote).
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path
            .ancestors()
            .last()
            .is_some_and(|root| matches!(kind(root), 2..=4))
}

/// COM for this thread while a dialog is up (winit has usually initialized it
/// already; then this only balances its own reference).
pub(super) struct Com(bool);

impl Com {
    pub(super) fn init() -> Self {
        // SAFETY: plain per-thread COM initialization, balanced in `drop`.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Com(hr.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx in `init`; a `Com`
            // lives in one function call, so it is dropped on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    //! The callbacks driven through the COM interface, without showing the
    //! dialog (CI has no desktop to click on).

    use std::fs;

    use super::*;

    #[test]
    fn preset_shortcuts_accept_mapped_drives_without_probing_unc_hosts() {
        for link in [
            r"\\example.invalid\share\A.ffx",
            r"\\?\UNC\example.invalid\share\A.ffx",
            r"Z:relative.ffx",
        ] {
            assert!(!preset_drive(Path::new(link), |_| panic!(
                "unexpected probe"
            )));
        }
        let mapped = Path::new(r"Z:\Presets\A.ffx");
        for kind in [2, 3, 4] {
            assert!(preset_drive(mapped, |root| {
                assert_eq!(root, Path::new(r"Z:\"));
                kind
            }));
        }
        assert!(!preset_drive(mapped, |_| 1));
    }

    fn item(path: &Path) -> IShellItem {
        // SAFETY: COM is initialized by `setup` on this test thread.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.unwrap()
    }

    fn setup() -> (
        Com,
        IFileSaveDialog,
        IFileDialogEvents,
        Rc<RefCell<SaveGuard>>,
    ) {
        let com = Com::init();
        // SAFETY: COM was just initialized on this thread.
        let dialog: IFileSaveDialog =
            unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let guard = Rc::new(RefCell::new(SaveGuard::default()));
        let events: IFileDialogEvents = Events {
            guard: Some(guard.clone()),
            folder: Rc::default(),
            extensions: vec!["bae".into(), "baez".into()],
        }
        .into();
        (com, dialog, events, guard)
    }

    #[test]
    fn walking_into_a_project_is_refused_and_picks_it() {
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj.bae");
        fs::create_dir(&proj).unwrap();
        fs::write(proj.join("project.json"), b"{}").unwrap();
        let plain = dir.path().join("Videos");
        fs::create_dir(&plain).unwrap();
        let (_com, dialog, events, guard) = setup();
        let request = SaveRequest {
            title: "Save As",
            name: "Untitled Project.bae",
            dir: Some(dir.path()),
            types: &[("BAE Project", "bae"), ("BAE Package", "baez")],
            parent: None,
        };
        configure(&dialog, &request).unwrap();
        // SAFETY: live COM objects on this thread.
        let options = unsafe { dialog.GetOptions() }.unwrap();
        assert!(options.contains(FOS_NOTESTFILECREATE));
        // SAFETY: live COM objects on this thread; the events are called the way
        // the dialog would call them.
        unsafe {
            events.OnFolderChange(&dialog).unwrap();
            assert!(events.OnFolderChanging(&dialog, &item(&plain)).is_ok());
            let refused = events.OnFolderChanging(&dialog, &item(&proj)).unwrap_err();
            assert_eq!(refused.code(), HRESULT::from_win32(ERROR_CANCELLED.0));
            assert_eq!(
                events.OnOverwrite(&dialog, &item(&proj)).unwrap(),
                FDEOR_ACCEPT
            );
        }
        let picked = guard.borrow_mut().picked(None).unwrap();
        assert!(crate::document::same_path(&picked, &proj), "{picked:?}");
    }

    #[test]
    fn output_folder_field_follows_the_checkbox_and_keeps_its_text() {
        let (_com, dialog, _, _) = setup();
        let name = Rc::default();
        let events = output_events(Rc::clone(&name));
        let custom = subfolder_controls(&dialog, "Main", false).unwrap();
        let control: IFileDialogControlEvents = events.cast().unwrap();
        assert_eq!(subfolder(&custom).unwrap(), None);
        // SAFETY: The dialog and its controls live on this COM thread.
        unsafe {
            events.OnFolderChange(&dialog).unwrap();
            assert_eq!(custom.GetControlState(NAME).unwrap(), CDCS_VISIBLE);
            custom.SetCheckButtonState(FOLDER, true).unwrap();
            control.OnCheckButtonToggled(&custom, FOLDER, true).unwrap();
            assert_eq!(custom.GetControlState(NAME).unwrap(), CDCS_ENABLEDVISIBLE);
            assert_eq!(subfolder(&custom).unwrap().as_deref(), Some("Main"));
            custom
                .SetEditBoxText(NAME, &HSTRING::from("Version 2"))
                .unwrap();
            events.OnFileOk(&dialog).unwrap();
            custom.SetEditBoxText(NAME, &HSTRING::from("")).unwrap();
            assert_eq!(name.take().as_deref(), Some("Version 2"));
        }
    }

    #[test]
    fn files_keep_the_system_overwrite_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("old.baez");
        fs::write(&file, b"PK").unwrap();
        let (_com, dialog, events, guard) = setup();
        // SAFETY: live COM objects on this thread.
        unsafe {
            assert_eq!(
                events.OnOverwrite(&dialog, &item(&file)).unwrap(),
                FDEOR_DEFAULT
            );
        }
        assert_eq!(guard.borrow_mut().picked(None), None);
    }
}
