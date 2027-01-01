//! The commands a plug-in has in AE's menus (AEGP_CommandSuite1 and the hooks for them): kept
//! here as it sets them up, told to BAE, which shows them ([`bae_aex_host::stay`]), and run
//! when the user chooses one.
//!
//! As AE's guide for plug-ins has it: a plug-in with a hook for menus is asked each time what
//! of its own can be chosen now, and what it does not turn on then cannot; every hook for a
//! command is called with whether one before it did something.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::ffi::c_char;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use after_effects_sys as ae;
use bae_aex_host::stay::MenuCommand;

use super::{STUB_SLOTS, Stub, bad, idle, ok, stubs_of, table};
use crate::general;

/// The commands the plug-ins here put into the menus.
static COMMANDS: Mutex<Vec<MenuCommand>> = Mutex::new(Vec::new());
/// They are others than BAE was told.
static CHANGED: AtomicBool = AtomicBool::new(false);

/// What is called when a command is chosen.
#[derive(Clone, Copy)]
struct Hook {
    plugin: ae::AEGP_PluginID,
    /// Before AE does its own part of the command, or after.
    priority: ae::AEGP_HookPriority,
    /// 0: every one.
    command: i32,
    hook: usize,
    refcon: usize,
}

static HOOKS: Mutex<Vec<Hook>> = Mutex::new(Vec::new());

/// Whose, the hook, what it is handed.
static MENU_HOOKS: Mutex<Vec<(ae::AEGP_PluginID, usize, usize)>> = Mutex::new(Vec::new());

fn all() -> MutexGuard<'static, Vec<MenuCommand>> {
    COMMANDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The commands the plug-ins here have in AE's menus.
pub fn commands() -> Vec<MenuCommand> {
    CHANGED.store(false, Ordering::Relaxed);
    all().clone()
}

/// A description process can load several effects from one file. Their
/// live menu processes each start fresh, so keep identifiers local to each
/// description too, including after a failed setup. Never run hooks here.
pub fn described_commands() -> Vec<MenuCommand> {
    if NEXT.load(Ordering::Relaxed) != FIRST {
        NEXT.store(FIRST, Ordering::Relaxed);
    }
    if !CHANGED.load(Ordering::Relaxed) {
        return Vec::new();
    }
    CHANGED.store(false, Ordering::Relaxed);
    std::mem::take(&mut *all())
}

/// [`commands`], if they are others than when that was asked last.
pub(crate) fn changed() -> Option<Vec<MenuCommand>> {
    CHANGED.load(Ordering::Relaxed).then(commands)
}

/// Only the owner runs these hooks. Copies loaded for a suite register no menu hooks.
pub(crate) fn updates_menus() -> bool {
    !MENU_HOOKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
}

/// Asks the plug-in what of its own can be chosen now.
pub(crate) fn asked() {
    let hooks = MENU_HOOKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if hooks.is_empty() {
        return;
    }
    let before = all().clone();
    all().iter_mut().for_each(|c| c.enabled = false);
    let _doing = crate::crash::doing("a hook for menus");
    for (plugin, hook, refcon) in hooks {
        // SAFETY: a hook the plug-in registered, with what it gave for it.
        unsafe {
            let hook: ae::AEGP_UpdateMenuHook = std::mem::transmute(hook);
            if let Some(hook) = hook {
                let window = match super::script::idle_comp() {
                    Some(_) => ae::AEGP_WindType_COMP,
                    None => ae::AEGP_WindType_PROJECT,
                };
                hook(general::refcon(plugin) as _, refcon as _, window as _);
            }
        }
    }
    if *all() != before {
        CHANGED.store(true, Ordering::Relaxed);
    }
}

/// The user chose `command`.
pub(crate) fn chosen(command: i32) {
    asked();
    let mut hooks = HOOKS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    hooks.retain(|h| h.command == 0 || h.command == command);
    let _doing = crate::crash::doing("a menu command");
    let mut done = false;
    for h in hooks {
        let mut handled: ae::A_Boolean = 0;
        // SAFETY: a hook the plug-in registered, with what it gave for it.
        let e = unsafe {
            let hook: ae::AEGP_CommandHook = std::mem::transmute(h.hook);
            let Some(hook) = hook else { continue };
            hook(
                general::refcon(h.plugin) as _,
                h.refcon as _,
                command as _,
                h.priority,
                done.into(),
                &mut handled,
            )
        };
        if e != ok() {
            eprintln!("bae-aex-runner: a menu command of the plug-in failed ({e})");
        }
        done |= handled != 0;
    }
    // (What it did may be checked now, or not to be chosen.)
    asked();
}

pub(super) unsafe extern "C" fn command_hook(
    plugin: ae::AEGP_PluginID,
    priority: ae::AEGP_HookPriority,
    command: ae::AEGP_Command,
    hook: ae::AEGP_CommandHook,
    refcon: ae::AEGP_CommandRefcon,
) -> ae::A_Err {
    let Some(hook) = hook else {
        return bad();
    };
    if general::is_guest(plugin) {
        return ok();
    }
    let mut hooks = HOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    // Keep registration order among hooks of the same priority.
    let at = hooks.partition_point(|h| h.priority <= priority);
    hooks.insert(
        at,
        Hook {
            plugin,
            priority,
            command: command as i32,
            hook: hook as usize,
            refcon: refcon as usize,
        },
    );
    ok()
}

pub(super) unsafe extern "C" fn menu_hook(
    plugin: ae::AEGP_PluginID,
    hook: ae::AEGP_UpdateMenuHook,
    refcon: ae::AEGP_UpdateMenuRefcon,
) -> ae::A_Err {
    let Some(hook) = hook else {
        return bad();
    };
    if general::is_guest(plugin) {
        return ok();
    }
    let mut hooks = MENU_HOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    hooks.push((plugin, hook as usize, refcon as usize));
    ok()
}

/// AE 26.2.1's first is 5040.
const FIRST: i32 = 5040;
static NEXT: AtomicI32 = AtomicI32::new(FIRST);

unsafe extern "C" fn unique(command: *mut ae::AEGP_Command) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    match unsafe { command.as_mut() } {
        Some(command) => {
            *command = NEXT.fetch_add(1, Ordering::Relaxed) as ae::AEGP_Command;
            ok()
        }
        None => bad(),
    }
}

unsafe extern "C" fn insert(
    command: ae::AEGP_Command,
    name: *const c_char,
    menu: ae::AEGP_MenuID,
    after: ae::A_long,
) -> ae::A_Err {
    // SAFETY: the plug-in's name in the system's text, ending in NUL.
    let Some(name) = (unsafe { idle::name(name.cast(), false) }) else {
        return bad();
    };
    if !general::starting_guest() {
        all().push(MenuCommand {
            id: command as i32,
            name,
            menu: menu as i32,
            after: after as i32,
            // AE 26.2.1, case 109: a general command stays disabled until
            // enabled explicitly. Describing an effect runs no menu hooks.
            enabled: !general::general_menu(),
            checked: false,
        });
        CHANGED.store(true, Ordering::Relaxed);
    }
    ok()
}

/// Changes command `id` of the plug-in's.
fn with(id: ae::AEGP_Command, change: impl Fn(&mut MenuCommand)) -> ae::A_Err {
    let mut all = all();
    for c in all.iter_mut().filter(|c| c.id == id as i32) {
        let before = c.clone();
        change(c);
        if *c != before {
            CHANGED.store(true, Ordering::Relaxed);
        }
    }
    ok()
}

unsafe extern "C" fn remove(id: ae::AEGP_Command) -> ae::A_Err {
    let mut all = all();
    let many = all.len();
    all.retain(|c| c.id != id as i32);
    if all.len() != many {
        CHANGED.store(true, Ordering::Relaxed);
    }
    ok()
}

unsafe extern "C" fn set_name(id: ae::AEGP_Command, name: *const c_char) -> ae::A_Err {
    // SAFETY: the plug-in's name in the system's text, ending in NUL.
    match unsafe { idle::name(name.cast(), false) } {
        Some(name) => with(id, |c| c.name.clone_from(&name)),
        None => bad(),
    }
}

unsafe extern "C" fn enable<const ON: bool>(id: ae::AEGP_Command) -> ae::A_Err {
    with(id, |c| c.enabled = ON)
}

unsafe extern "C" fn check(id: ae::AEGP_Command, on: ae::A_Boolean) -> ae::A_Err {
    with(id, |c| c.checked = on != 0)
}

/// AEGP_DoCommand: one of the plug-ins' own, or one of AE's by its number.
unsafe extern "C" fn act(id: ae::AEGP_Command) -> ae::A_Err {
    if super::draws() {
        return super::locked();
    }
    let id = id as i32;
    let own = all().iter().any(|c| c.id == id);
    if own {
        chosen(id);
        return ok();
    }
    idle::run(&format!("app.executeCommand({id})")).map_or_else(|e| e, |_| ok())
}

/// AEGP_CommandSuite1.
pub(super) static SUITE1: LazyLock<[Stub; STUB_SLOTS]> = LazyLock::new(|| {
    type Unique = unsafe extern "C" fn(*mut ae::AEGP_Command) -> ae::A_Err;
    type Insert = unsafe extern "C" fn(
        ae::AEGP_Command,
        *const c_char,
        ae::AEGP_MenuID,
        ae::A_long,
    ) -> ae::A_Err;
    type One = unsafe extern "C" fn(ae::AEGP_Command) -> ae::A_Err;
    type Name = unsafe extern "C" fn(ae::AEGP_Command, *const c_char) -> ae::A_Err;
    type Mark = unsafe extern "C" fn(ae::AEGP_Command, ae::A_Boolean) -> ae::A_Err;
    table(
        stubs_of(ae::kAEGPCommandSuite),
        &[
            (0, slot!(unique, Unique)),
            (1, slot!(insert, Insert)),
            (2, slot!(remove, One)),
            (3, slot!(set_name, Name)),
            (4, slot!(enable::<true>, One)),
            (5, slot!(enable::<false>, One)),
            (6, slot!(check, Mark)),
            (7, slot!(act, One)),
        ],
    )
});

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    unsafe extern "C" fn hook(
        _: ae::AEGP_GlobalRefcon,
        refcon: ae::AEGP_CommandRefcon,
        command: ae::AEGP_Command,
        _: ae::AEGP_HookPriority,
        before: ae::A_Boolean,
        handled: *mut ae::A_Boolean,
    ) -> ae::A_Err {
        let mut seen = SEEN.lock().unwrap();
        seen.push(format!("{} {command} {before}", refcon as usize));
        // SAFETY: the host's.
        unsafe { *handled = 1 };
        ok()
    }

    unsafe extern "C" fn menus(
        _: ae::AEGP_GlobalRefcon,
        refcon: ae::AEGP_UpdateMenuRefcon,
        _: ae::AEGP_WindowType,
    ) -> ae::A_Err {
        with(refcon as usize as ae::AEGP_Command, |c| c.enabled = true)
    }

    static MENU_TEST: Mutex<()> = Mutex::new(());

    #[test]
    fn menu_descriptions_are_local_to_each_effect_in_a_file() {
        let _menu = MENU_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = described_commands();
        for title in [c"First Panel", c"Other Panel"] {
            let mut id = 0;
            // SAFETY: this test owns the command slot and zero-terminated name.
            unsafe {
                assert_eq!(unique(&mut id), ok());
                assert_eq!(insert(id, title.as_ptr(), 7, -1), ok());
            }
            let items = described_commands();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].id, FIRST);
            assert_eq!(items[0].name, title.to_str().unwrap());
            assert!(commands().is_empty());
        }
    }

    /// Chosen, the hooks of a command and those of all are called; only what the plug-in
    /// turns on can be chosen.
    #[test]
    fn registering_an_update_hook_keeps_the_menu_owner_available() {
        let _menu = MENU_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(!updates_menus());
        // SAFETY: local test callback, never invoked with a foreign refcon.
        let result = unsafe { menu_hook(0, Some(menus), std::ptr::null_mut()) };
        let updates = updates_menus();
        MENU_HOOKS.lock().unwrap().clear();
        assert_eq!(result, ok());
        assert!(updates);
    }

    #[test]
    fn commands_are_shown_and_run() {
        let _menu = MENU_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: values of this test, and hooks as AE calls them.
        unsafe {
            let (mut one, mut two) = (0, 0);
            assert_eq!((unique(&mut one), unique(&mut two)), (ok(), ok()));
            assert_ne!(one, two);
            let late = ae::AEGP_HP_AfterAE as ae::AEGP_HookPriority;
            let early = ae::AEGP_HP_BeforeAE as ae::AEGP_HookPriority;
            command_hook(0, late, 0, Some(hook), 1 as _);
            command_hook(0, early, one, Some(hook), 2 as _);
            for id in [one, two] {
                assert_eq!(insert(id, c"x".as_ptr(), 7, -1), ok());
            }
            menu_hook(0, Some(menus), two as usize as _);
            assert_eq!(commands().len(), 2);
            assert_eq!(act(one), ok());
            let seen = std::mem::take(&mut *SEEN.lock().unwrap());
            assert_eq!(seen, [format!("2 {one} 0"), format!("1 {one} 1")]);
            assert_eq!(act(two), ok());
            assert_eq!(SEEN.lock().unwrap()[..], [format!("1 {two} 0")]);
            set_name(two, c"Two".as_ptr());
            check(two, 1);
            let told = changed().unwrap();
            let of = |id| told.iter().find(|c| c.id == id as i32).unwrap();
            assert!(!of(one).enabled && of(two).enabled);
            assert_eq!((of(two).name.as_str(), of(two).checked), ("Two", true));
            assert!(changed().is_none());
            remove(one);
            remove(two);
            assert!(commands().is_empty());
            HOOKS.lock().unwrap().clear();
            MENU_HOOKS.lock().unwrap().clear();
        }
    }
}
