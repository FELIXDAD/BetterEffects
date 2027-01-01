//! The PF AE Adv App suite (versions 1 and 2): what AE's application does
//! for a plug-in outside its effect (the project's state, the windows, the
//! Info panel).

use std::ffi::c_char;

use after_effects_sys as ae;

use crate::host::c_str;
use crate::host::events::{tell, tell_color, tell_lines};

fn none() -> ae::PF_Err {
    ae::PF_Err_NONE as ae::PF_Err
}

/// PF_SetProjectDirty: BAE's project changes with what a command gives back
/// (parameters, sequence data); nothing more to mark.
unsafe extern "C" fn set_project_dirty() -> ae::PF_Err {
    none()
}

/// PF_SaveProject: save through the same command and desktop service as
/// the Project suite, without choosing a different destination.
unsafe extern "C" fn save_project() -> ae::PF_Err {
    if super::draws() {
        return super::locked() as ae::PF_Err;
    }
    match super::idle::run("app.project.save()") {
        Ok(_) => none(),
        Err(e) => e as ae::PF_Err,
    }
}

/// PF_SaveBackgroundState, PF_ForceForeground, PF_RestoreBackgroundState:
/// for a plug-in about to show a window while AE is in the background. The
/// runner does not bring its windows to the front yet.
unsafe extern "C" fn save_background() -> ae::PF_Err {
    crate::gaps::not_yet("PF_SaveBackgroundState");
    none()
}

unsafe extern "C" fn foreground() -> ae::PF_Err {
    crate::gaps::not_yet("PF_ForceForeground");
    none()
}

unsafe extern "C" fn restore_background() -> ae::PF_Err {
    crate::gaps::not_yet("PF_RestoreBackgroundState");
    none()
}

/// PF_RefreshAllWindows: BAE redraws its views after every command.
unsafe extern "C" fn refresh_all_windows() -> ae::PF_Err {
    none()
}

// The Info panel functions: what they write shows while the user works with the plug-in's
// controls.

unsafe extern "C" fn info_text(one: *const c_char, two: *const c_char) -> ae::PF_Err {
    tell_lines(&[one, two])
}

unsafe extern "C" fn info_color(color: ae::PF_Pixel) -> ae::PF_Err {
    tell_color(color)
}

unsafe extern "C" fn info_text3(
    one: *const c_char,
    two: *const c_char,
    three: *const c_char,
) -> ae::PF_Err {
    tell_lines(&[one, two, three])
}

/// PF_InfoDrawText3Plus: the second and the third line in two pieces each, the right one
/// before the left one.
unsafe extern "C" fn info_text3_plus(
    one: *const c_char,
    two_right: *const c_char,
    two_left: *const c_char,
    three_right: *const c_char,
    three_left: *const c_char,
) -> ae::PF_Err {
    tell(|info| {
        let line = |left, right| {
            let mut text = format!("{} {}", c_str(left), c_str(right));
            text.truncate(text.trim_end().len());
            text.drain(..text.len() - text.trim_start().len());
            text
        };
        info.lines = vec![
            c_str(one),
            line(two_left, two_right),
            line(three_left, three_right),
        ];
    })
}

/// PF_AppendInfoText: after what is there.
unsafe extern "C" fn append_info_text(more: *const c_char) -> ae::PF_Err {
    crate::host::events::tell_as(true, |info| {
        let more = c_str(more);
        match info.lines.last_mut() {
            Some(last) => last.push_str(&more),
            None => info.lines.push(more),
        }
    })
}

pub(super) static ADV_APP_SUITE1: ae::PF_AdvAppSuite1 = ae::PF_AdvAppSuite1 {
    PF_SetProjectDirty: Some(set_project_dirty),
    PF_SaveProject: Some(save_project),
    PF_SaveBackgroundState: Some(save_background),
    PF_ForceForeground: Some(foreground),
    PF_RestoreBackgroundState: Some(restore_background),
    PF_RefreshAllWindows: Some(refresh_all_windows),
    PF_InfoDrawText: Some(info_text),
    PF_InfoDrawColor: Some(info_color),
    PF_InfoDrawText3: Some(info_text3),
    PF_InfoDrawText3Plus: Some(info_text3_plus),
};

pub(super) static ADV_APP_SUITE2: ae::PF_AdvAppSuite2 = ae::PF_AdvAppSuite2 {
    PF_SetProjectDirty: Some(set_project_dirty),
    PF_SaveProject: Some(save_project),
    PF_SaveBackgroundState: Some(save_background),
    PF_ForceForeground: Some(foreground),
    PF_RestoreBackgroundState: Some(restore_background),
    PF_RefreshAllWindows: Some(refresh_all_windows),
    PF_InfoDrawText: Some(info_text),
    PF_InfoDrawColor: Some(info_color),
    PF_InfoDrawText3: Some(info_text3),
    PF_InfoDrawText3Plus: Some(info_text3_plus),
    PF_AppendInfoText: Some(append_info_text),
};

#[test]
fn save_uses_the_current_project_and_reports_the_host_error() {
    let _one = crate::host::ONE_CALL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut scripts = Vec::new();
    let mut service = |source: &str| {
        scripts.push(source.to_string());
        if scripts.len() == 1 {
            Ok(String::new())
        } else {
            Err("save failed".into())
        }
    };
    super::script::with_idle(None, 7, &mut service, || {
        // SAFETY: no arguments. The examiner uses the live script scope.
        unsafe {
            assert_eq!(ADV_APP_SUITE1.PF_SaveProject.unwrap()(), 0);
            assert_ne!(ADV_APP_SUITE2.PF_SaveProject.unwrap()(), 0);
        }
    });
    assert_eq!(scripts.len(), 2);
    assert!(scripts.iter().all(|s| s.ends_with("app.project.save()")));
    // SAFETY: no arguments. Without a project service no save is accepted.
    unsafe {
        assert_ne!(save_project(), 0);
    }
}
