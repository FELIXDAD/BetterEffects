//! A walkthrough opens at different places in one project. Bookmarks here
//! apply only to the supplied examples, never to a user-saved project.
use super::Document;
use crate::ui::Workspace;
use bae_model::{PrimPath, Time};
use serde::Deserialize;
use std::path::Path;
mod generate;
pub(crate) fn load(doc: &mut Document) -> anyhow::Result<()> {
    generate::build(doc)
}

#[derive(Deserialize)]
struct Views {
    logo: PrimPath,
    background: PrimPath,
    intro: PrimPath,
    cube: PrimPath,
    icons: PrimPath,
    clip: PrimPath,
}

pub(crate) fn show(doc: &Document, work: &mut Workspace, file: Option<&Path>) -> bool {
    if !bae_platform::is_suite() {
        return false;
    }
    let target = match file.and_then(Path::file_name).and_then(|s| s.to_str()) {
        Some("1 标志.bai") => "draw",
        Some("2 背景.bps") => "photo",
        Some("3 片头.bae") => "motion",
        Some("4 三维.bblend") => "blend",
        Some("6 调色.brp") => "leonardo_color",
        Some("5 成片.bpr" | "演示.bae") | None => "edit",
        _ => return false,
    };
    let stage = doc.stage();
    let Ok(parent) = PrimPath::root().child("sequences") else {
        return false;
    };
    let Some(v) = stage.children(&parent).into_iter().find_map(|p| {
        let marker = stage.prim(&p)?.value("preview:demo")?.as_str()?;
        serde_json::from_str::<Views>(marker).ok()
    }) else {
        return false;
    };
    let t = Some(Time::from_seconds(2.16));
    let mut comps = [&v.icons, &v.cube, &v.intro];
    if target == "blend" {
        comps.swap(1, 2);
    }
    if let Some(craft) = work.crafts().get("motion") {
        for comp in comps {
            craft.show(stage, comp, t);
        }
    }
    for (id, path) in [
        ("draw", &v.logo),
        ("photo", &v.background),
        ("edit", &v.clip),
    ] {
        if let Some(craft) = work.crafts().get(id) {
            craft.show(stage, path, t);
        }
    }
    work.walkthrough(target, v.intro, v.cube);
    true
}
