//! What a plug-in sets up for later when it starts: its hooks (the Register suite), and what it
//! asks about itself then. Suite-only copies must not publish the same UI again.
//! Unavailable registrations keep their slots so a plug-in can handle the refusal.

use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};

use after_effects_sys as ae;

use super::menus::{command_hook, menu_hook};
use super::script::{register_idle_hook, utf16_handle};
use super::{STUB_SLOTS, Stub, bad, fresh, ok, stubs_of, table};
use crate::gaps::{not_yet, unavailable};
use crate::general;

/// The hooks for AE's end: whose, the hook, what it is handed.
static DEATHS: Mutex<Vec<(ae::AEGP_PluginID, usize, usize)>> = Mutex::new(Vec::new());

/// The plug-ins' hooks for AE's end: this process ends.
pub fn over() {
    let hooks = std::mem::take(&mut *DEATHS.lock().unwrap_or_else(PoisonError::into_inner));
    let _doing = crate::crash::doing("a hook for the end");
    for (id, hook, refcon) in hooks {
        // SAFETY: a hook the plug-in registered, with what it gave for it.
        unsafe {
            let hook: ae::AEGP_DeathHook = std::mem::transmute(hook);
            if let Some(hook) = hook {
                hook(general::refcon(id) as _, refcon as _);
            }
        }
    }
    super::script::report_leaks();
}

unsafe extern "C" fn death_hook(
    id: ae::AEGP_PluginID,
    hook: ae::AEGP_DeathHook,
    refcon: ae::AEGP_DeathRefcon,
) -> ae::A_Err {
    let Some(hook) = hook else {
        return bad();
    };
    DEATHS.lock().unwrap_or_else(PoisonError::into_inner).push((
        id,
        hook as usize,
        refcon as usize,
    ));
    ok()
}

/// A general plug-in may require these registrations before it offers its suite.
/// A copy loaded for another effect cannot own a second About text or renderer.
fn duplicate(name: &'static str) -> ae::A_Err {
    crate::gaps::once(crate::gaps::Key::Text(name.to_owned()), || {
        format!("skipping duplicate {name} in a suite provider")
    });
    ok()
}

/// What AE asks for its About box and its versions: BAE has neither.
unsafe extern "C" fn about_hook<const SLOT: usize>(
    id: ae::AEGP_PluginID,
    hook: *const c_void,
    _: *const c_void,
) -> ae::A_Err {
    if hook.is_null() {
        return bad();
    }
    // Register 6 in AE 26.2.1 refuses all three valid hooks with error 20.
    use crate::gaps::refused_for;
    match SLOT {
        3 => refused_for(20, "AEGP_RegisterVersionHook"),
        4 if general::is_guest(id) => duplicate("AEGP_RegisterAboutStringHook"),
        4 => refused_for(20, "AEGP_RegisterAboutStringHook"),
        _ => refused_for(20, "AEGP_RegisterAboutHook"),
    }
}

/// A 3D renderer.
unsafe extern "C" fn artisan<const INTERACTIVE: bool>(
    _: ae::A_Version,
    _: ae::A_Version,
    id: ae::AEGP_PluginID,
    _: *mut c_void,
    _: *const c_char,
    _: *const c_char,
    entries: *mut ae::PR_ArtisanEntryPoints,
) -> ae::A_Err {
    if entries.is_null() {
        return bad();
    }
    match (INTERACTIVE, general::is_guest(id)) {
        (true, true) => duplicate("AEGP_RegisterInteractiveArtisan"),
        (false, true) => duplicate("AEGP_RegisterArtisan"),
        (true, false) => unavailable("AEGP_RegisterInteractiveArtisan"),
        (false, false) => unavailable("AEGP_RegisterArtisan"),
    }
}

/// Only version 6 is known to take this module and callback layout.
unsafe extern "C" fn file_kind(
    id: ae::AEGP_PluginID,
    refcon: ae::AEGP_IORefcon,
    info: *const ae::AEIO_ModuleInfo,
    functions: *const ae::AEIO_FunctionBlock4,
) -> ae::A_Err {
    if info.is_null() || functions.is_null() {
        return bad();
    }
    // An effect's dependencies (e.g. Stardust) register for startup only.
    // Their modules must not compete with the dedicated plug-in process.
    if !general::is_primary(id) {
        return ok();
    }
    // SAFETY: v6 provides both records for the duration of this call.
    unsafe { crate::aeio::register(id, refcon, &*info, &*functions) }
}

unsafe extern "C" fn tracker(
    _: ae::A_Version,
    _: ae::A_Version,
    _: ae::AEGP_PluginID,
    _: *const c_void,
    _: *const c_char,
    _: *const c_char,
    entries: *const c_void,
) -> ae::A_Err {
    if entries.is_null() {
        return bad();
    }
    unavailable("AEGP_RegisterTracker")
}

type Names = Vec<(String, String)>;
thread_local! {
    static PRESET_NAMES: std::cell::RefCell<Option<Names>> = const { std::cell::RefCell::new(None) };
}

/// Only the general entry point can publish names to the preset reader.
/// Neither a failed start nor a different plug-in inherits these strings.
pub(crate) fn with_preset_names<R>(start: impl FnOnce() -> R) -> (R, Names) {
    let saved = PRESET_NAMES.replace(Some(Vec::new()));
    let result = start();
    (result, PRESET_NAMES.replace(saved).unwrap_or_default())
}

unsafe extern "C" fn preset_text(english: *const c_char, own: *const c_char) -> ae::A_Err {
    if english.is_null() || own.is_null() {
        return bad();
    }
    if general::starting_guest() {
        return unavailable("AEGP_RegisterPresetLocalizationString");
    }
    PRESET_NAMES.with_borrow_mut(|names| {
        let Some(names) = names else {
            return unavailable("AEGP_RegisterPresetLocalizationString");
        };
        names.push((crate::host::c_str(english), crate::host::c_str(own)));
        ok()
    })
}

/// Slots of AEGP_RegisterSuite5 (version 6).
static REGISTER_SUITE5: LazyLock<[Stub; STUB_SLOTS]> = LazyLock::new(|| {
    type Command = unsafe extern "C" fn(
        ae::AEGP_PluginID,
        ae::AEGP_HookPriority,
        ae::AEGP_Command,
        ae::AEGP_CommandHook,
        ae::AEGP_CommandRefcon,
    ) -> ae::A_Err;
    type Menu = unsafe extern "C" fn(
        ae::AEGP_PluginID,
        ae::AEGP_UpdateMenuHook,
        ae::AEGP_UpdateMenuRefcon,
    ) -> ae::A_Err;
    type Death = unsafe extern "C" fn(
        ae::AEGP_PluginID,
        ae::AEGP_DeathHook,
        ae::AEGP_DeathRefcon,
    ) -> ae::A_Err;
    type Idle = unsafe extern "C" fn(
        ae::AEGP_PluginID,
        ae::AEGP_IdleHook,
        ae::AEGP_IdleRefcon,
    ) -> ae::A_Err;
    type About = unsafe extern "C" fn(ae::AEGP_PluginID, *const c_void, *const c_void) -> ae::A_Err;
    type Artisan = unsafe extern "C" fn(
        ae::A_Version,
        ae::A_Version,
        ae::AEGP_PluginID,
        *mut c_void,
        *const c_char,
        *const c_char,
        *mut ae::PR_ArtisanEntryPoints,
    ) -> ae::A_Err;
    type FileKind = unsafe extern "C" fn(
        ae::AEGP_PluginID,
        ae::AEGP_IORefcon,
        *const ae::AEIO_ModuleInfo,
        *const ae::AEIO_FunctionBlock4,
    ) -> ae::A_Err;
    type Tracker = unsafe extern "C" fn(
        ae::A_Version,
        ae::A_Version,
        ae::AEGP_PluginID,
        *const c_void,
        *const c_char,
        *const c_char,
        *const c_void,
    ) -> ae::A_Err;
    type Text = unsafe extern "C" fn(*const c_char, *const c_char) -> ae::A_Err;
    table(
        stubs_of(ae::kAEGPRegisterSuite),
        &[
            (0, slot!(command_hook, Command)),
            (1, slot!(menu_hook, Menu)),
            (2, slot!(death_hook, Death)),
            (3, slot!(about_hook::<3>, About)),
            (4, slot!(about_hook::<4>, About)),
            (5, slot!(about_hook::<5>, About)),
            (6, slot!(artisan::<false>, Artisan)),
            (7, slot!(file_kind, FileKind)),
            (8, slot!(register_idle_hook, Idle)),
            (9, slot!(tracker, Tracker)),
            (10, slot!(artisan::<true>, Artisan)),
            (11, slot!(preset_text, Text)),
        ],
    )
});

/// The examiner found a different function in slot 7 in both later
/// versions. Do not inspect any arguments until their layout is known.
unsafe extern "C" fn unsupported_io() -> ae::A_Err {
    // Keep the rest of the plug-in (e.g. Cineware's commands) available.
    not_yet("AEGP_RegisterIO in Register Suite v7/v8");
    ok()
}

pub(super) fn suite(version: i32) -> &'static [Stub; STUB_SLOTS] {
    static LATER: LazyLock<[Stub; STUB_SLOTS]> = LazyLock::new(|| {
        let mut slots = *REGISTER_SUITE5;
        slots[7] = slot!(unsupported_io, unsafe extern "C" fn() -> ae::A_Err);
        slots
    });
    if version == 6 {
        &REGISTER_SUITE5
    } else {
        &LATER
    }
}

/// The AEIO reader does not consume FIM callbacks. Leave no valid-looking
/// flavor for plug-ins which keep using their output after an error.
unsafe extern "C" fn import_flavor(
    name: *const c_char,
    out: *mut ae::AE_FIM_ImportFlavorRef,
) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    match (name.is_null(), unsafe { fresh(out) }) {
        (false, Some(_)) => unavailable("AEGP_RegisterImportFlavor"),
        _ => bad(),
    }
}

unsafe extern "C" fn flavor_types(
    flavor: ae::AE_FIM_ImportFlavorRef,
    _: ae::A_long,
    _: *const ae::AEIO_FileKind,
    _: ae::A_long,
    _: *const ae::AEIO_FileKind,
) -> ae::A_Err {
    if flavor <= 0 {
        return bad();
    }
    unavailable("AEGP_RegisterImportFlavorFileTypes")
}

unsafe extern "C" fn flavor_callbacks(
    flavor: ae::AE_FIM_ImportFlavorRef,
    _: ae::AE_FIM_ImportFlags,
    callbacks: *const ae::AE_FIM_ImportCallbacks,
) -> ae::A_Err {
    if flavor <= 0 || callbacks.is_null() {
        return bad();
    }
    unavailable("AEGP_RegisterImportFlavorImportCallbacks")
}

/// Keep FIM distinct from AEIO module registration, including the return codes.
pub(super) fn import_suite(version: i32) -> Option<*const c_void> {
    static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());
    type Flavor = unsafe extern "C" fn(*const c_char, *mut ae::AE_FIM_ImportFlavorRef) -> ae::A_Err;
    type Types = unsafe extern "C" fn(
        ae::AE_FIM_ImportFlavorRef,
        ae::A_long,
        *const ae::AEIO_FileKind,
        ae::A_long,
        *const ae::AEIO_FileKind,
    ) -> ae::A_Err;
    type Callbacks = unsafe extern "C" fn(
        ae::AE_FIM_ImportFlavorRef,
        ae::AE_FIM_ImportFlags,
        *const ae::AE_FIM_ImportCallbacks,
    ) -> ae::A_Err;
    let given = [
        ("AEGP_RegisterImportFlavor", slot!(import_flavor, Flavor)),
        (
            "AEGP_RegisterImportFlavorFileTypes",
            slot!(flavor_types, Types),
        ),
        (
            "AEGP_RegisterImportFlavorImportCallbacks",
            slot!(flavor_callbacks, Callbacks),
        ),
    ];
    super::by_name(ae::kAEGPFIMSuite, version, &given, &TABLES)
}

/// AEGP_GetPluginPaths: where AE keeps plug-ins, and where it is itself (asked of AE 26.2.1;
/// for the plug-in's own path it stops with an error).
pub(super) unsafe extern "C" fn plugin_paths(
    _: ae::AEGP_PluginID,
    which: ae::AEGP_GetPathTypes,
    out: *mut ae::AEGP_MemHandle,
) -> ae::A_Err {
    let folders = bae_aex_host::scan::common_folders();
    let path = match which as u32 {
        x if x == ae::AEGP_GetPathTypes_USER_PLUGIN as u32 => {
            let of_the_user = folders.get(1).filter(|_| cfg!(target_os = "macos"));
            of_the_user.or(folders.first()).cloned()
        }
        x if x == ae::AEGP_GetPathTypes_ALLUSER_PLUGIN as u32 => folders.first().cloned(),
        x if x == ae::AEGP_GetPathTypes_APP as u32 => app_folder(),
        _ => None,
    };
    // SAFETY: the plug-in's out value.
    match (path, unsafe { fresh(out) }) {
        (Some(path), Some(out)) => {
            *out = utf16_handle(&path.to_string_lossy());
            ok()
        }
        _ => bad(),
    }
}

fn app_folder() -> Option<PathBuf> {
    let app = bae_aex_host::scan::newest_ae()?;
    Some(match cfg!(windows) {
        true => app.join("Support Files"),
        false => app,
    })
}

/// AEGP_GetPluginPlatformRef: the module of a general plug-in (null for an effect, as in
/// AE); on macOS its bundle.
pub(super) unsafe extern "C" fn platform_ref(
    id: ae::AEGP_PluginID,
    out: *mut *mut c_void,
) -> ae::A_Err {
    let library = general::library_of(id);
    #[cfg(windows)]
    let module = library.map(|path| crate::host::module_of(&path));
    #[cfg(target_os = "macos")]
    let module = library.and_then(|path| crate::bundle::folder_of(&path).map(crate::bundle::of));
    #[cfg(not(any(windows, target_os = "macos")))]
    let module = library.map(|_| std::ptr::null_mut::<c_void>());
    // SAFETY: the plug-in's out value.
    match unsafe { fresh(out) } {
        Some(out) => {
            *out = module.unwrap_or(std::ptr::null_mut());
            ok()
        }
        None => bad(),
    }
}

/// AEGP_GetSuppressInteractiveUI: AE does not while somebody uses it.
pub(super) unsafe extern "C" fn no_windows(out: *mut ae::A_Boolean) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    match unsafe { fresh(out) } {
        Some(out) => {
            *out = 0;
            ok()
        }
        None => bad(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_registrations_do_not_claim_a_hook_or_hand_back_a_flavor() {
        let id = general::test_general(false);
        let name = c"Test".as_ptr();
        let none = std::ptr::null_mut();
        let unsupported = ae::PF_Err_INVALID_CALLBACK as i32;
        // SAFETY: all records contain only integers, null pointers and absent
        // callbacks. A refused registration must not invoke or retain them.
        unsafe {
            let v: ae::A_Version = std::mem::zeroed();
            let mut draw: ae::PR_ArtisanEntryPoints = std::mem::zeroed();
            let record = (&raw mut draw).cast();
            let calls = std::mem::zeroed();
            let mut flavor = 91;
            let made = import_flavor(name, &mut flavor);
            let kinds = flavor_types(1, 0, std::ptr::null(), 0, std::ptr::null());
            let set = flavor_callbacks(1, 1, &calls);
            let handlers = &*suite(6).as_ptr().cast::<ae::AEGP_RegisterSuite5>();
            let create =
                handlers.AEGP_RegisterArtisan.unwrap()(v, v, id, none, name, name, &mut draw);
            let interactive = handlers.AEGP_RegisterInteractiveArtisan.unwrap()(
                v, v, id, none, name, name, &mut draw,
            );
            let track = tracker(v, v, id, none, name, name, record);
            let preset = preset_text(name, name);
            assert_eq!(
                [made, kinds, set, create, interactive, track, preset],
                [unsupported; 7]
            );
            assert_eq!(flavor, 0);
            assert_eq!(import_flavor(std::ptr::null(), &mut flavor), 3);
            assert_eq!(flavor_callbacks(0, 1, &calls), 3);
            assert_eq!(preset_text(name, std::ptr::null()), 3);
        }
    }

    #[test]
    fn register_six_reports_the_measured_error_for_valid_deprecated_hooks() {
        unsafe extern "C" fn about(_: ae::AEGP_GlobalRefcon, _: ae::AEGP_AboutRefcon) -> i32 {
            0
        }
        unsafe extern "C" fn version(
            _: ae::AEGP_GlobalRefcon,
            _: ae::AEGP_VersionRefcon,
            _: *mut u32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn text(
            _: ae::AEGP_GlobalRefcon,
            _: ae::AEGP_AboutStringRefcon,
            _: *mut c_char,
        ) -> i32 {
            0
        }
        let id = general::test_general(false);
        // SAFETY: Register 6, live callbacks with the three published signatures.
        unsafe {
            let r = &*suite(6).as_ptr().cast::<ae::AEGP_RegisterSuite5>();
            let null = std::ptr::null_mut();
            assert_eq!(r.AEGP_RegisterAboutHook.unwrap()(id, None, null), 3);
            assert_eq!(
                r.AEGP_RegisterVersionHook.unwrap()(id, None, std::ptr::null_mut()),
                3
            );
            assert_eq!(
                r.AEGP_RegisterAboutStringHook.unwrap()(id, None, std::ptr::null_mut()),
                3
            );
            let a = r.AEGP_RegisterAboutHook.unwrap()(id, Some(about), std::ptr::null_mut());
            let v = r.AEGP_RegisterVersionHook.unwrap()(id, Some(version), std::ptr::null_mut());
            let t = r.AEGP_RegisterAboutStringHook.unwrap()(id, Some(text), std::ptr::null_mut());
            assert_eq!([a, v, t], [20; 3]);
            let guest = general::test_general(true);
            let register = r.AEGP_RegisterAboutStringHook.unwrap();
            assert_eq!(register(guest, None, std::ptr::null_mut()), 3);
            assert_eq!(register(guest, Some(text), std::ptr::null_mut()), 0);
            assert_eq!(register(0, Some(text), std::ptr::null_mut()), 20);
            assert_eq!(
                r.AEGP_RegisterAboutHook.unwrap()(guest, Some(about), null),
                20
            );
            assert_eq!(
                r.AEGP_RegisterVersionHook.unwrap()(guest, Some(version), std::ptr::null_mut()),
                20
            );
        }
    }

    #[test]
    fn a_suite_provider_skips_duplicate_renderers_but_still_checks_the_table() {
        let guest = general::test_general(true);
        let none = std::ptr::null_mut();
        let name = c"Test".as_ptr();
        // SAFETY: valid empty records. Neither renderer may be retained by the guest.
        unsafe {
            let v = std::mem::zeroed();
            let mut draw = std::mem::zeroed();
            let handlers = &*suite(6).as_ptr().cast::<ae::AEGP_RegisterSuite5>();
            for register in [
                handlers.AEGP_RegisterArtisan,
                handlers.AEGP_RegisterInteractiveArtisan,
            ] {
                let register = register.unwrap();
                assert_eq!(
                    register(v, v, guest, none, name, name, std::ptr::null_mut()),
                    3
                );
                assert_eq!(register(v, v, guest, none, name, name, &mut draw), 0);
            }
        }
    }

    #[test]
    fn only_the_register_io_slot_changes_after_v6() {
        for version in [7, 8] {
            let later = suite(version);
            for (i, &f) in later[..12].iter().enumerate() {
                assert_eq!(std::ptr::fn_addr_eq(f, REGISTER_SUITE5[i]), i != 7);
            }
            assert_eq!(later[7] as usize, unsupported_io as *const () as usize);
        }
        // SAFETY: this startup acknowledgement reads no parameters.
        assert_eq!(unsafe { unsupported_io() }, ok());
    }
}
