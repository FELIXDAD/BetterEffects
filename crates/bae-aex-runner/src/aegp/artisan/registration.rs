//! Callback tables and plug-in data stay on the owning thread.
use super::{ae, bad, ok};
use crate::general;
use bae_aex_host::stay::Artisan;
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};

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
pub(crate) fn registered() -> Vec<Artisan> {
    RENDERERS.with_borrow(|all| all.iter().map(|r| r.description.clone()).collect())
}

/// Revalidate the cached key and version in a fresh renderer process.
pub(super) fn load_renderer(path: &std::path::Path, expected: &[u8]) -> Result<Renderer, String> {
    RENDERERS.with_borrow_mut(Vec::clear);
    let result = general::started_as(path, false);
    let registered = RENDERERS.with_borrow_mut(std::mem::take);
    result?;
    let mut matching = registered
        .into_iter()
        .filter(|r| r.description.identity() == expected);
    match (matching.next(), matching.next()) {
        (Some(entry), None) => Ok(entry),
        _ => Err("renderer missing, ambiguous or changed".into()),
    }
}

pub(in crate::aegp) unsafe extern "C" fn register<const INTERACTIVE: bool>(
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
    if general::is_guest(id) {
        return crate::aegp::register::duplicate(if interactive {
            "AEGP_RegisterInteractiveArtisan"
        } else {
            "AEGP_RegisterArtisan"
        });
    }
    if api.majorS != ae::PR_ARTISAN_API_VERSION_MAJOR as i16
        || api.minorS != ae::PR_ARTISAN_API_VERSION_MINOR as i16
        || !general::is_primary(id)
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

pub(in crate::aegp) fn clear() {
    RENDERERS.with_borrow_mut(Vec::clear);
}
