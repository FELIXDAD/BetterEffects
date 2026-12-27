//! Documents as they are seen.

use std::sync::Arc;

use bae_blocks::{Blocks, OpenBlocks, Record};
use bae_model::tiles::Content;
use bae_model::{AuthorId, BlockName, CommandRegistry, Op, PrimPath, Stage, Tiles, Value};
use bae_photo::compose::Plan;
use bae_photo::query::{self, ColorMode};
use bae_photo::tiles::{self, SIDE};
use serde_json::{Value as Json, json};

struct Desk {
    stage: Stage,
    commands: CommandRegistry,
    blocks: Blocks,
    photo: PrimPath,
    _dir: tempfile::TempDir,
}

fn me() -> AuthorId {
    AuthorId::new("user:me").unwrap()
}

fn path(v: &Json) -> PrimPath {
    PrimPath::new(v.as_str().unwrap()).unwrap()
}

impl Desk {
    /// Gray 128, 300 × 300.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let blocks = Blocks::new(dir.path(), None);
        let open = OpenBlocks::default();
        open.set(Some(blocks.clone()));
        let mut commands = CommandRegistry::new();
        bae_photo::register_commands(&mut commands, &open).unwrap();
        let mut desk = Desk {
            stage: Stage::new(),
            commands,
            blocks,
            photo: PrimPath::root(),
            _dir: dir,
        };
        let gray = json!({"color": [0.502, 0.502, 0.502]});
        let out = desk.run(
            "photo.create",
            json!({"size": [300, 300], "background": gray}),
        );
        desk.photo = path(&out["path"]);
        desk
    }

    #[track_caller]
    fn run(&mut self, id: &str, params: Json) -> Json {
        let run = self.commands.execute(&mut self.stage, &me(), id, params);
        run.unwrap().output
    }

    fn set(&mut self, path: &PrimPath, attr: &str, value: Value) {
        let set = Op::SetValue {
            path: path.clone(),
            attr: attr.into(),
            value: Some(value),
        };
        let edit = |tx: &mut bae_model::Transaction<'_>| tx.apply(set).map(|_| ());
        let done = self
            .stage
            .transact::<_, bae_model::ModelError>(&me(), "set", edit);
        done.unwrap();
    }

    /// A layer with a square of one color, `from` to `to`, in `within`.
    fn layer(&mut self, within: &PrimPath, color: [u8; 4], from: i32, to: i32) -> PrimPath {
        let out = self.run("photo.create_layer", json!({"within": within}));
        let layer = path(&out["path"]);
        let tiles = self.square(&color, from, to);
        self.set(&layer, "pixels", Value::Tiles(tiles.into()));
        layer
    }

    fn square(&self, color: &[u8], from: i32, to: i32) -> Tiles {
        let format = match color.len() {
            1 => tiles::mask_format(8),
            _ => tiles::format(ColorMode::Rgb, 8),
        };
        let side = i32::from(SIDE);
        let mut out = Tiles::new(format);
        let mut new = Vec::new();
        for y in from.div_euclid(side)..=(to - 1).div_euclid(side) {
            for x in from.div_euclid(side)..=(to - 1).div_euclid(side) {
                let is_in = |p: i32| (from..to).contains(&p);
                let pixel = |i: i32| {
                    let there = is_in(x * side + i % side) && is_in(y * side + i / side);
                    let nothing = vec![0; color.len()];
                    if there { color.to_vec() } else { nothing }
                };
                let pixels = (0..side * side).flat_map(pixel).collect();
                let name = self.blocks.put(Record::new(format, pixels).unwrap());
                new.push(([x, y], Content::Block(name)));
            }
        }
        out.put(new);
        out
    }

    fn pixel(&self, at: [i32; 2]) -> [u8; 4] {
        let plan = Plan::of(&self.stage, &self.photo).unwrap();
        let side = i32::from(SIDE);
        let mut blocks = |name: BlockName| self.blocks.read(name).ok();
        let picture = plan.tile(at.map(|v| v.div_euclid(side)), &mut blocks);
        assert!(picture.missing.is_empty());
        let [x, y] = at.map(|v| v.rem_euclid(side) as usize);
        let i = (y * side as usize + x) * 4;
        picture.rgba[i..i + 4].try_into().unwrap()
    }
}

#[test]
fn layers_lie_on_each_other() {
    let mut desk = Desk::new();
    let photo = desk.photo.clone();
    let red = desk.layer(&photo, [255, 0, 0, 255], 10, 280);
    assert_eq!(desk.pixel([5, 5]), [128, 128, 128, 255]);
    assert_eq!(desk.pixel([20, 270]), [255, 0, 0, 255]);
    desk.run(
        "photo.update_layers",
        json!({"layers": [red], "opacity": 50}),
    );
    assert_eq!(desk.pixel([20, 20]), [192, 64, 64, 255]);
    desk.run(
        "photo.update_layers",
        json!({"layers": [red], "blend_mode": "multiply", "opacity": 100}),
    );
    assert_eq!(desk.pixel([20, 20]), [128, 0, 0, 255]);
    desk.run(
        "photo.update_layers",
        json!({"layers": [red], "visible": false}),
    );
    assert_eq!(desk.pixel([20, 20]), [128, 128, 128, 255]);
    // Moved, over the edges of tiles; the blocks are where they were.
    desk.run(
        "photo.update_layers",
        json!({"layers": [red], "visible": true, "blend_mode": "normal"}),
    );
    desk.set(&red, "position", Value::Vec2([-37.0, 21.0]));
    assert_eq!(desk.pixel([242, 40]), [255, 0, 0, 255]);
    assert_eq!(desk.pixel([243, 40]), [128, 128, 128, 255]);
    assert_eq!(desk.pixel([100, 30]), [128, 128, 128, 255]);
    assert_eq!(desk.pixel([100, 31]), [255, 0, 0, 255]);
}

#[test]
fn what_is_clipped_is_only_where_its_base_is() {
    let mut desk = Desk::new();
    let photo = desk.photo.clone();
    let base = desk.layer(&photo, [0, 0, 0, 128], 50, 100);
    let blue = desk.layer(&photo, [0, 0, 255, 255], 0, 300);
    desk.run("photo.clip", json!({"layers": [blue], "clip": true}));
    assert_eq!(desk.pixel([20, 20]), [128, 128, 128, 255]);
    // Half of the base is there, and all of it is blue.
    assert_eq!(desk.pixel([60, 60]), [64, 64, 192, 255]);
    desk.run(
        "photo.update_layers",
        json!({"layers": [base], "visible": false}),
    );
    assert_eq!(desk.pixel([60, 60]), [128, 128, 128, 255]);
}

#[test]
fn a_group_blends_as_one_or_passes_through() {
    let mut desk = Desk::new();
    let photo = desk.photo.clone();
    let a = desk.layer(&photo, [255, 255, 255, 255], 0, 300);
    desk.run(
        "photo.update_layers",
        json!({"layers": [a], "blend_mode": "difference"}),
    );
    let group = path(&desk.run("photo.group", json!({"layers": [a]}))["path"]);
    // Through it: the difference to the gray below.
    assert_eq!(desk.pixel([9, 9]), [127, 127, 127, 255]);
    desk.run(
        "photo.update_layers",
        json!({"layers": [group], "opacity": 0}),
    );
    assert_eq!(desk.pixel([9, 9]), [128, 128, 128, 255]);
    // By itself it has nothing below, and is white.
    desk.run(
        "photo.update_layers",
        json!({"layers": [group], "opacity": 100, "blend_mode": "normal"}),
    );
    assert_eq!(desk.pixel([9, 9]), [255, 255, 255, 255]);
}

#[test]
fn a_mask_hides_and_shows() {
    let mut desk = Desk::new();
    let photo = desk.photo.clone();
    let red = desk.layer(&photo, [255, 0, 0, 255], 0, 300);
    let out = desk.run("photo.create_mask", json!({"layer": red, "hide": true}));
    let mask = path(&out["path"]);
    assert_eq!(desk.pixel([9, 9]), [128, 128, 128, 255]);
    let white = desk.square(&[255], 0, 100);
    desk.set(&mask, "pixels", Value::Tiles(white.into()));
    assert_eq!(desk.pixel([9, 9]), [255, 0, 0, 255]);
    assert_eq!(desk.pixel([200, 9]), [128, 128, 128, 255]);
    desk.run("photo.update_mask", json!({"layers": [red], "density": 50}));
    assert_eq!(desk.pixel([200, 9]), [192, 64, 64, 255]);
    desk.run(
        "photo.update_mask",
        json!({"layers": [red], "enabled": false}),
    );
    assert_eq!(desk.pixel([200, 9]), [255, 0, 0, 255]);
}

/// A tile is made again only when something of it changed, and what is not there yet is said.
#[test]
fn a_tile_knows_what_it_is_made_of() {
    let mut desk = Desk::new();
    let photo = desk.photo.clone();
    let red = desk.layer(&photo, [255, 0, 0, 255], 0, 100);
    let stamps = |desk: &Desk| {
        let plan = Plan::of(&desk.stage, &desk.photo).unwrap();
        [[0, 0], [1, 1], [5, 5]].map(|at| plan.stamp(at))
    };
    let before = stamps(&desk);
    assert!(before[0].is_some() && before[2].is_none());
    desk.run(
        "photo.update_layers",
        json!({"layers": [red], "name": "Red"}),
    );
    assert_eq!(stamps(&desk), before);
    let blue = desk.square(&[0, 0, 255, 255], 0, 90);
    desk.set(&red, "pixels", Value::Tiles(blue.into()));
    let now = stamps(&desk);
    assert!(
        now[0] != before[0] && now[1] == before[1],
        "{before:?} {now:?}"
    );
    let plan = Plan::of(&desk.stage, &photo).unwrap();
    let mut nothing = |_: BlockName| None::<Arc<Record>>;
    let picture = plan.tile([0, 0], &mut nothing);
    assert_eq!(picture.missing.len(), 2);
    assert!(query::photo_info(&desk.stage, &photo).is_some());
}
