//! What a plug-in sets up for later when it starts: its hooks (the Register suite), and what it
//! asks about itself then. The runner runs idle hooks ([`super::script`]), menu hooks
//! ([`super::menus`]) and, when it ends, the hooks for the end. Renderers are unavailable.

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use after_effects_sys as ae;
use bae_aex_host::stay::Artisan;

use super::menus::{command_hook, menu_hook};
use super::script::{register_idle_hook, utf16_handle};
use super::{STUB_SLOTS, Stub, bad, fresh, ok, stubs_of, table};
use crate::gaps::not_yet;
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
    RENDERERS.with_borrow_mut(Vec::clear);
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

/// What AE asks for its About box and its versions: BAE has neither.
unsafe extern "C" fn about_hook(
    _: ae::AEGP_PluginID,
    hook: *const c_void,
    _: *const c_void,
) -> ae::A_Err {
    if hook.is_null() { bad() } else { ok() }
}

// Each renderer belongs to the thread that started its general plug-in.
// Keep a copy of the entries (the caller may use a stack table), never
// the caller's table pointer. The library stays loaded until process exit.
pub(super) struct Renderer {
    pub(super) description: Artisan,
    pub(super) owner: ae::AEGP_PluginID,
    pub(super) refcon: *mut c_void,
    pub(super) calls: ae::PR_ArtisanEntryPoints,
}

thread_local! {
    static RENDERERS: RefCell<Vec<Renderer>> = const { RefCell::new(Vec::new()) };
}

/// Only descriptions can cross the process boundary.
pub(crate) fn artisans() -> Vec<Artisan> {
    RENDERERS.with_borrow(|all| all.iter().map(|r| r.description.clone()).collect())
}

/// Revalidate the cached key and version in a fresh renderer process.
pub(super) fn load_renderer(path: &std::path::Path, expected: &[u8]) -> Result<Renderer, String> {
    RENDERERS.with_borrow_mut(Vec::clear);
    let result = general::started_as(path, false);
    let registered = RENDERERS.with_borrow_mut(std::mem::take);
    result?;
    registered
        .into_iter()
        .find(|r| r.description.identity() == expected)
        .ok_or_else(|| "renderer missing or changed".into())
}

unsafe extern "C" fn artisan<const INTERACTIVE: bool>(
    api: ae::A_Version,
    version: ae::A_Version,
    id: ae::AEGP_PluginID,
    refcon: *mut c_void,
    key: *const c_char,
    name: *const c_char,
    entries: *mut ae::PR_ArtisanEntryPoints,
) -> ae::A_Err {
    // SAFETY: both registration slots have the same signature.
    unsafe { register_renderer(api, version, id, refcon, key, name, entries, INTERACTIVE) }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
unsafe fn register_renderer(
    api: ae::A_Version,
    version: ae::A_Version,
    id: ae::AEGP_PluginID,
    refcon: *mut c_void,
    key: *const c_char,
    name: *const c_char,
    entries: *mut ae::PR_ArtisanEntryPoints,
    interactive: bool,
) -> ae::A_Err {
    if entries.is_null() {
        return bad();
    }
    // Never read a different ABI's table or let a dependency register
    // under the file name of the plug-in that happened to load it.
    let guest = general::is_guest(id);
    if api.majorS != ae::PR_ARTISAN_API_VERSION_MAJOR as i16
        || api.minorS != ae::PR_ARTISAN_API_VERSION_MINOR as i16
        || (!guest && !general::is_primary(id))
    {
        let code = ae::PF_Err_INVALID_CALLBACK as ae::A_Err;
        return if interactive {
            crate::gaps::refused_for(
                code,
                "AEGP_RegisterInteractiveArtisan: unsupported owner or API",
            )
        } else {
            crate::gaps::refused_for(code, "AEGP_RegisterArtisan: unsupported owner or API")
        };
    }
    if guest {
        // A suite provider may abort startup on any error. Its own
        // process will publish the renderer under the correct file.
        crate::gaps::once(crate::gaps::Key::Place(file!(), line!(), column!()), || {
            "the plug-in registers its renderer in its own process".into()
        });
        return ok();
    }
    if key.is_null() || name.is_null() {
        return bad();
    }
    // SAFETY: the supported registration ABI supplies two C strings and
    // an initialized function table for the duration of this call.
    let (key, name, calls) = unsafe { (CStr::from_ptr(key), CStr::from_ptr(name), *entries) };
    let Ok(key) = key.to_str() else {
        return bad();
    };
    // The ABI packs pointers to four-byte alignment. Copy before borrowing.
    let (render, query) = (calls.render_func, calls.query_func0);
    if key.is_empty() || name.is_empty() || render.is_none() {
        return bad();
    }
    let (dialog, flatten, about) = (
        calls.do_instance_dialog_func0,
        calls.flatten_instance_func0,
        calls.global_do_about_func0,
    );
    let description = Artisan {
        match_name: key.to_owned(),
        name: crate::host::text(name.to_bytes()),
        interactive,
        api: [api.majorS, api.minorS],
        version: [version.majorS, version.minorS],
        query: query.is_some(),
        options: dialog.is_some() && flatten.is_some(),
        about: about.is_some(),
    };
    RENDERERS.with_borrow_mut(|all| {
        all.push(Renderer {
            description,
            owner: id,
            refcon,
            calls,
        })
    });
    ok()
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
    api: ae::A_Version,
    _: ae::A_Version,
    id: ae::AEGP_PluginID,
    _: ae::AEGP_GlobalRefcon,
    key: *const c_char,
    name: *const c_char,
    entries: *const ae::PT_TrackerEntryPoints,
) -> ae::A_Err {
    if entries.is_null() {
        return bad();
    }
    if api.majorS != 1
        || !general::stays()
        || general::is_guest(id)
        || general::library_of(id).is_none()
    {
        return crate::gaps::refused_for(ae::PF_Err_INVALID_CALLBACK as _, "AEGP_RegisterTracker");
    }
    if key.is_null() || name.is_null() {
        return bad();
    }
    // SAFETY: both names and the callback table are borrowed for registration.
    unsafe { super::tracker::register(CStr::from_ptr(key), CStr::from_ptr(name), *entries) }
}

unsafe extern "C" fn preset_text(english: *const c_char, own: *const c_char) -> ae::A_Err {
    if english.is_null() || own.is_null() {
        bad()
    } else {
        ok()
    }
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
        ae::AEGP_GlobalRefcon,
        *const c_char,
        *const c_char,
        *const ae::PT_TrackerEntryPoints,
    ) -> ae::A_Err;
    type Text = unsafe extern "C" fn(*const c_char, *const c_char) -> ae::A_Err;
    table(
        stubs_of(ae::kAEGPRegisterSuite),
        &[
            (0, slot!(command_hook, Command)),
            (1, slot!(menu_hook, Menu)),
            (2, slot!(death_hook, Death)),
            (3, slot!(about_hook, About)),
            (4, slot!(about_hook, About)),
            (5, slot!(about_hook, About)),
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

/// AEGP_RegisterImportFlavor: a kind of file it imports by itself, by a number from 1.
unsafe extern "C" fn import_flavor(
    name: *const c_char,
    out: *mut ae::AE_FIM_ImportFlavorRef,
) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    match (name.is_null(), unsafe { fresh(out) }) {
        (false, Some(out)) => {
            not_yet("AEGP_RegisterImportFlavor");
            *out = FLAVORS.fetch_add(1, Ordering::Relaxed) + 1;
            ok()
        }
        _ => bad(),
    }
}

/// How many kinds of files plug-ins said they import.
static FLAVORS: AtomicI32 = AtomicI32::new(0);

fn is_flavor(flavor: ae::AE_FIM_ImportFlavorRef) -> bool {
    (1..=FLAVORS.load(Ordering::Relaxed)).contains(&flavor)
}

unsafe extern "C" fn flavor_types(
    flavor: ae::AE_FIM_ImportFlavorRef,
    _: ae::A_long,
    _: *const ae::AEIO_FileKind,
    _: ae::A_long,
    _: *const ae::AEIO_FileKind,
) -> ae::A_Err {
    if is_flavor(flavor) { ok() } else { bad() }
}

unsafe extern "C" fn flavor_callbacks(
    flavor: ae::AE_FIM_ImportFlavorRef,
    _: ae::AE_FIM_ImportFlags,
    callbacks: *const ae::AE_FIM_ImportCallbacks,
) -> ae::A_Err {
    if is_flavor(flavor) && !callbacks.is_null() {
        ok()
    } else {
        bad()
    }
}

/// The File Import Manager suite: BAE imports nothing through a plug-in, but those that say
/// they could do more than that (Cineware's exporter and OpenEXR have menu commands).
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

    unsafe extern "C" fn draw(
        _: *const ae::PR_InData,
        _: ae::PR_GlobalContextH,
        _: ae::PR_InstanceContextH,
        _: ae::PR_RenderContextH,
        _: ae::PR_Handle,
        _: ae::PR_Handle,
        _: ae::PR_Handle,
    ) -> i32 {
        0
    }

    #[test]
    fn artisan_entries_are_owned_by_the_primary_plugin() {
        let _alone = crate::gaps::alone();
        let id = general::test_general(false);
        let guest = general::test_general(true);
        let effect = general::number_effect(0);
        let mut token = 7_u8;
        let refcon = std::ptr::from_mut(&mut token).cast();
        let api = ae::A_Version {
            majorS: 1,
            minorS: 0,
        };
        let other = ae::A_Version {
            majorS: 2,
            minorS: 0,
        };
        let invalid = ae::PF_Err_INVALID_CALLBACK as ae::A_Err;
        let param = ae::A_Err_PARAMETER as ae::A_Err;
        // SAFETY: v6 is RegisterSuite5. The strings and local callback
        // table outlive each call. Null arguments exercise validation.
        unsafe {
            let suite = &*suite(6).as_ptr().cast::<ae::AEGP_RegisterSuite5>();
            for (method, interactive) in [
                (suite.AEGP_RegisterArtisan, false),
                (suite.AEGP_RegisterInteractiveArtisan, true),
            ] {
                RENDERERS.with_borrow_mut(Vec::clear);
                let register = method.unwrap();
                let call = |owner, v, key, entries| {
                    register(v, other, owner, refcon, key, c"Scene".as_ptr(), entries)
                };
                let key = c"Test Scene".as_ptr();
                let mut entries: ae::PR_ArtisanEntryPoints = std::mem::zeroed();
                assert_eq!(call(id, api, key, std::ptr::null_mut()), param);
                assert_eq!(call(id, api, key, &mut entries), param);
                entries.render_func = Some(draw);
                assert_eq!(call(id, api, c"".as_ptr(), &mut entries), param);
                assert_eq!(call(id, api, std::ptr::null(), &mut entries), param);
                assert_eq!(call(id, other, key, &mut entries), invalid);
                assert_eq!(call(effect, api, key, &mut entries), invalid);
                assert_eq!(call(guest, other, key, &mut entries), invalid);
                assert_eq!(call(guest, api, key, &mut entries), ok());
                assert!(artisans().is_empty());
                assert_eq!(call(id, api, key, &mut entries), ok());
                entries.render_func = None;
                assert_eq!(call(id, api, key, &mut entries), param);
                RENDERERS.with_borrow(|all| {
                    let r = all
                        .iter()
                        .find(|r| r.description.interactive == interactive)
                        .unwrap();
                    assert_eq!(r.owner, id);
                    assert_eq!(r.refcon, refcon);
                    let copied = r.calls.render_func;
                    assert!(copied.is_some());
                    assert!(!r.description.query);
                    assert_eq!(r.description.version, [2, 0]);
                });
                RENDERERS.with_borrow_mut(Vec::clear);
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

#[test]
fn an_absent_tracker_table_is_a_parameter_error() {
    let v = ae::A_Version {
        majorS: 1,
        minorS: 0,
    };
    // SAFETY: the tracker entry point must reject a null table without reading it.
    let err = unsafe {
        tracker(
            v,
            v,
            1,
            std::ptr::null_mut(),
            c"test".as_ptr(),
            c"Test".as_ptr(),
            std::ptr::null(),
        )
    };
    assert_eq!(err, ae::A_Err_PARAMETER as ae::A_Err);
}
