//! A clip keeps its ordinary serial stack in `effects`. A fork on effect N
//! is a sibling subtree at `grade/N`, with its own `effects` in port order.
//! Names are relative to the clip so copying it never links back to the original.
use crate::{PrimPath, PrimType, Stage, Value};

pub const LUMETRI: &str = "ADBE Lumetri";
pub const MODE: &str = "grade:mode";
pub const MODES: [&str; 6] = ["parallel", "normal", "add", "color", "burn", "dodge"];
/// Evaluation only. Not a Lumetri parameter or saved in a project.
pub const ROUTE: &str = "grade:route";
pub const FORK: i64 = -1;
pub const BYPASS: i64 = 8;

pub fn root(clip: &PrimPath) -> Option<PrimPath> {
    clip.child("grade").ok()
}

pub fn mixer(anchor: &PrimPath) -> Option<PrimPath> {
    root(&anchor.parent()?.parent()?)?.child(anchor.name()).ok()
}

pub fn mode(stage: &Stage, group: &PrimPath) -> Option<usize> {
    let v = stage.prim(group)?;
    let token = v.value(MODE)?.as_str()?;
    MODES.iter().position(|s| *s == token)
}

pub fn is_grade(stage: &Stage, node: &PrimPath) -> bool {
    stage.prim(node).is_some_and(|p| {
        p.is_a(&PrimType::EFFECT) && p.value("match_name").and_then(Value::as_str) == Some(LUMETRI)
    })
}

/// A bare main effect, or the main effect owning this branch.
pub fn anchor(clip: &PrimPath, node: &PrimPath) -> Option<PrimPath> {
    let folder = node.parent()?;
    if folder.name() != "effects" {
        return None;
    }
    let container = folder.parent()?;
    if container == *clip {
        return Some(node.clone());
    }
    if container.parent()? != root(clip)? {
        return None;
    }
    clip.child("effects").ok()?.child(container.name()).ok()
}

/// Return only valid forks. Unknown and orphaned subtrees stay in the document.
pub fn branches(stage: &Stage, main: &PrimPath) -> Option<(usize, Vec<PrimPath>)> {
    let group = mixer(main)?;
    let mode = mode(stage, &group)?;
    if !is_grade(stage, main) {
        return None;
    }
    let side = stage
        .children_of_type(&group.child("effects").ok()?, &PrimType::EFFECT)
        .into_iter()
        .filter(|e| is_grade(stage, e))
        .collect::<Vec<_>>();
    (!side.is_empty()).then_some((mode, side))
}

/// The end of the drawing path. No attribute means the entire serial stack.
pub fn output(stage: &Stage, clip: &PrimPath) -> Option<PrimPath> {
    let folder = stage.prim(&root(clip)?)?;
    let name = folder.value("grade:output")?.as_str()?;
    let (main, port) = name
        .split_once('/')
        .map_or((name, None), |(a, b)| (a, Some(b)));
    let node = clip.child("effects").ok()?.child(main).ok()?;
    if !is_grade(stage, &node) {
        return None;
    }
    if let Some(port) = port {
        let group = mixer(&node)?;
        mode(stage, &group)?;
        if port.is_empty() {
            return Some(group);
        }
        let side = group.child("effects").ok()?.child(port).ok()?;
        return is_grade(stage, &side).then_some(side);
    }
    Some(node)
}

pub fn nodes(stage: &Stage, clip: &PrimPath) -> Vec<PrimPath> {
    let Some(folder) = clip.child("effects").ok() else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for main in stage.children_of_type(&folder, &PrimType::EFFECT) {
        let branch = branches(stage, &main);
        list.push(main);
        if let Some((_, side)) = branch {
            list.extend(side);
        }
    }
    list
}
