//! Per-comp magnification, pan and Fit mode survive comp switches, closing the
//! last comp and project switches without leaking into other comps (#4020).

use super::*;
use egui::Vec2;
use egui::vec2;

#[test]
fn comp_view_viewer_remembers_zoom_pan_and_fit_per_comp() {
    let mut h = H::new();
    h.viewer.zoom = Some(2.0);
    h.viewer.pan = vec2(30.0, -12.0);
    h.viewer.fit_all = true;
    h.frame(Vec::new(), Modifiers::NONE);

    let other = path(&h.run("comp.create", json!({"width": 1920, "height": 1080}))["path"]);
    h.session().lock().open_comp(&other);
    h.frame(Vec::new(), Modifiers::NONE);
    // A first-time comp starts with default Fit up to 100% and no pan, not the
    // previous comp's pan.
    assert_eq!(h.viewer.zoom, None);
    assert_eq!(h.viewer.pan, Vec2::ZERO);
    assert!(!h.viewer.fit_all);

    h.viewer.zoom = Some(0.5);
    h.viewer.pan = vec2(-20.0, 8.0);
    h.viewer.fit_all = false;
    h.frame(Vec::new(), Modifiers::NONE);

    h.session().lock().open_comp(&h.comp);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.zoom, Some(2.0));
    assert_eq!(h.viewer.pan, vec2(30.0, -12.0));
    assert!(h.viewer.fit_all);

    // Close `other` first so closing `h.comp` is closing the last tab.
    h.session().lock().close_comp(&other);
    h.session().lock().close_comp(&h.comp);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.view_comp, None);
    h.session().lock().open_comp(&h.comp);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.zoom, Some(2.0));
    assert_eq!(h.viewer.pan, vec2(30.0, -12.0));
    assert!(h.viewer.fit_all);

    // Replacing the project clears cached viewer views.
    h.viewer.zoom = Some(3.0);
    h.session().replace_project();
    h.session().lock().open_comp(&h.comp);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.zoom, None);
    assert_eq!(h.viewer.pan, Vec2::ZERO);
    assert!(!h.viewer.fit_all);
}
