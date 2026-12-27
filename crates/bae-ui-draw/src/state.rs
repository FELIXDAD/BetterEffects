//! What BAI has open and selected: the panels share it. Not in the project; commands are told
//! what they are about.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use bae_app::Resources;
use bae_draw::query;
use bae_model::{PrimPath, Stage, Value};
use bae_vector::kurbo::Point;
use parking_lot::Mutex;

use crate::tools::Tool;

/// An app resource.
pub type SharedDraw = Arc<Mutex<DrawState>>;

#[derive(Debug)]
pub struct DrawState {
    /// What the pointer does on the canvas.
    pub tool: Tool,
    pub rulers: bool,
    /// Only these anchors of the selected paths are selected: of which contour, which.
    pub anchors: Vec<(PrimPath, usize, usize)>,
    /// Fill and stroke of what is drawn next: attributes and their values.
    pub paint: BTreeMap<String, Value>,
    /// The object it is of.
    pub paint_of: Option<PrimPath>,
    /// Where a tool was clicked that asks for a size.
    pub clicked: Point,
    /// The point a dialog is about that a tool opened with a click there.
    pub about: Option<[f64; 2]>,
    drawing: Option<PrimPath>,
    /// Those whose tabs were closed.
    closed: Vec<PrimPath>,
    /// Where new artwork goes.
    layer: Option<PrimPath>,
    /// The artboard that was chosen last.
    board: Option<PrimPath>,
    /// Objects, in no order.
    selection: Vec<PrimPath>,
    /// What is to be selected once the project is another than at this revision: the names of
    /// prims, which are theirs wherever they go.
    later: Option<(u64, Vec<String>)>,
    /// What menus and keys asked of the canvas, until it is drawn.
    asked: Vec<String>,
}

/// White, with a black line of a point.
fn first_paint() -> BTreeMap<String, Value> {
    let color = |v: f64| Value::Color([v, v, v, 1.0]);
    let paint = [
        ("fill:kind", Value::Enum("color".into())),
        ("fill:color", color(1.0)),
        ("stroke:kind", Value::Enum("color".into())),
        ("stroke:color", color(0.0)),
        ("stroke:width", Value::Float(1.0)),
    ];
    paint.map(|(attr, value)| (attr.to_owned(), value)).into()
}

impl Default for DrawState {
    fn default() -> Self {
        DrawState {
            tool: Tool::default(),
            rulers: false,
            anchors: Vec::new(),
            paint: first_paint(),
            paint_of: None,
            clicked: Point::ZERO,
            about: None,
            drawing: None,
            closed: Vec::new(),
            layer: None,
            board: None,
            selection: Vec::new(),
            later: None,
            asked: Vec::new(),
        }
    }
}

pub fn of(resources: &Resources) -> SharedDraw {
    resources.get::<SharedDraw>().cloned().unwrap_or_default()
}

impl DrawState {
    /// The drawings with a tab, in the order of the project.
    pub fn open(&self, stage: &Stage) -> Vec<PrimPath> {
        let mut all = query::drawings(stage);
        all.retain(|d| !self.closed.contains(d));
        all
    }

    /// The one that is worked on.
    pub fn drawing(&mut self, stage: &Stage) -> Option<PrimPath> {
        let open = self.open(stage);
        let there = |d: &PrimPath| open.contains(d);
        if !self.drawing.as_ref().is_some_and(there) {
            // (Of the one that is gone. Without any, something may have been selected before.)
            if self.drawing.take().is_some() {
                self.layer = None;
                self.selection.clear();
            }
            self.drawing = open.first().cloned();
        }
        self.drawing.clone()
    }

    pub fn show(&mut self, drawing: PrimPath) {
        self.closed.retain(|d| *d != drawing);
        if self.drawing.as_ref() != Some(&drawing) {
            self.layer = None;
            self.selection.clear();
            self.drawing = Some(drawing);
        }
    }

    pub fn close(&mut self, drawing: PrimPath) {
        if self.drawing.as_ref() == Some(&drawing) {
            self.drawing = None;
        }
        self.closed.push(drawing);
    }

    /// The layer new artwork goes into: the one chosen, else the topmost.
    pub fn layer(&mut self, stage: &Stage) -> Option<PrimPath> {
        let drawing = self.drawing(stage)?;
        let there = |l: &PrimPath| {
            let layer = stage.prim(l);
            layer.is_some_and(|v| v.is_a(&bae_model::PrimType::ART_LAYER))
                && drawing.is_prefix_of(l)
        };
        if !self.layer.as_ref().is_some_and(there) {
            self.layer = query::layers(stage, &drawing).first().cloned();
        }
        self.layer.clone()
    }

    /// The active artboard: the one chosen, else the first.
    pub fn board(&mut self, stage: &Stage) -> Option<PrimPath> {
        let drawing = self.drawing(stage)?;
        let all = query::artboards(stage, &drawing);
        let chosen = self.board.as_ref().filter(|b| all.contains(b));
        chosen.or(all.first()).cloned()
    }

    pub fn choose_board(&mut self, board: PrimPath) {
        self.board = Some(board);
    }

    /// What is selected and still there, wherever it went.
    pub fn selection(&mut self, stage: &Stage) -> Vec<PrimPath> {
        let names = match self
            .later
            .take_if(|(revision, _)| *revision != stage.revision())
        {
            Some((_, names)) => Some(names),
            None if self.selection.iter().all(|s| stage.has_prim(s)) => None,
            None => Some(self.selection.iter().map(|s| s.name().to_owned()).collect()),
        };
        if let Some(names) = names {
            let names: HashSet<String> = names.into_iter().collect();
            self.selection.clear();
            if let Some(drawing) = self.drawing(stage) {
                find(
                    stage,
                    &query::layers(stage, &drawing),
                    &names,
                    &mut self.selection,
                );
            }
        }
        self.selection.clone()
    }

    pub fn select(&mut self, objects: Vec<PrimPath>) {
        self.later = None;
        self.selection = objects;
    }

    /// Selects those with these names of prims after the command that is about to run.
    pub fn select_after(&mut self, stage: &Stage, names: Vec<String>) {
        self.later = Some((stage.revision(), names));
    }

    pub fn ask(&mut self, action: &str) {
        self.asked.push(action.to_owned());
    }

    pub fn asked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.asked)
    }

    pub fn choose_layer(&mut self, layer: PrimPath) {
        self.layer = Some(layer);
    }
}

fn find(stage: &Stage, within: &[PrimPath], names: &HashSet<String>, out: &mut Vec<PrimPath>) {
    for path in within {
        match names.contains(path.name()) {
            true => out.push(path.clone()),
            false => find(stage, &query::artwork(stage, path), names, out),
        }
    }
}
