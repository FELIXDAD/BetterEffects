//! Painting: a stroke of a brush, and pixels that somebody made already.

use super::*;
use crate::blend::Mode;
use crate::brush::{Area, Brush, Ink, Point, Tip, Way};
use crate::paint::{self, NotHere, Paint, Stroke};
use crate::query::ColorMode;
use crate::tiles;
use bae_blocks::Blocks;
use bae_model::tiles::Content;
use bae_model::{BlockName, TileFormat, Tiles};

/// Where something is painted.
struct Canvas {
    path: PrimPath,
    format: TileFormat,
    /// Its last channel says how much there is of the others.
    alpha: bool,
    mode: ColorMode,
    /// Where its pixels begin, in the document.
    at: [i32; 2],
    /// What of it is in the document.
    within: Area,
    /// What is transparent stays so.
    keeps_alpha: bool,
    /// Where nobody painted yet it is white.
    on_white: bool,
    tiles: Tiles,
}

fn canvas(stage: &Stage, to: &PrimPath) -> Result<Canvas, CommandError> {
    let view = stage.require_prim(to)?;
    let photo = query::photo_of(stage, to);
    let info = photo.and_then(|p| query::photo_info(stage, &p));
    let info = info.ok_or_else(|| fail(format!("{to} is in no photo document")))?;
    let is = |attr: &str| view.value(attr) == Some(&Value::Bool(true));
    let (format, alpha) = if view.is_a(&PrimType::PHOTO_LAYER) {
        let layer = require_layer(stage, to)?;
        if layer.kind != LayerKind::Pixels {
            return Err(fail(format!("{to} has no pixels of its own")));
        }
        if is("lock:pixels") {
            return Err(fail(format!("the pixels of {to} are locked")));
        }
        (tiles::format(info.mode, info.depth), true)
    } else if view.is_a(&PrimType::PHOTO_MASK) || view.is_a(&PrimType::PHOTO_CHANNEL) {
        if let Some(layer) = to.parent().filter(|_| view.is_a(&PrimType::PHOTO_MASK)) {
            require_layer(stage, &layer)?;
        }
        (tiles::mask_format(info.depth), false)
    } else {
        return Err(fail(format!("nothing can be painted on {to}")));
    };
    let at = match view.value("position") {
        Some(Value::Vec2(v)) if v.iter().all(|v| v.is_finite()) => v.map(|v| v.round() as i32),
        _ => [0; 2],
    };
    let from = [0, 1].map(|i| info.origin[i] - at[i]);
    Ok(Canvas {
        format,
        alpha,
        mode: info.mode,
        at,
        within: Area {
            from,
            to: [0, 1].map(|i| from[i].saturating_add(info.size[i] as i32)),
        },
        keeps_alpha: is("lock:transparency") || is("background"),
        on_white: view.is_a(&PrimType::PHOTO_MASK)
            && view.value("outside") != Some(&Value::Bool(false)),
        tiles: match view.value("pixels") {
            Some(Value::Tiles(tiles)) if tiles.format() == format => (**tiles).clone(),
            _ => Tiles::new(format),
        },
        path: to.clone(),
    })
}

fn blocks(open: &OpenBlocks) -> Result<Blocks, CommandError> {
    let blocks = open.get();
    let blocks = blocks.ok_or_else(|| fail("there is no place for pixels"))?;
    blocks.room().map_err(fail)?;
    Ok(blocks)
}

impl Canvas {
    fn put(
        mut self,
        tx: &mut Transaction<'_>,
        new: Vec<([i32; 2], Content)>,
    ) -> Result<PaintOutput, CommandError> {
        let count = new.len();
        if count > 0 {
            self.tiles.put(new);
            set(tx, &self.path, "pixels", Value::Tiles(self.tiles.into()))?;
        }
        Ok(PaintOutput { tiles: count })
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PaintOutput {
    /// So many tiles of 256 × 256 pixels were changed.
    pub tiles: usize,
}

pub struct PaintStroke(pub OpenBlocks);

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct StrokeParams {
    /// A layer of pixels, or a mask.
    pub to: PrimPath,
    /// Where the brush goes, in pixels of the document: x, y and how much a pen is pressed (0–1,
    /// default 1). One point is one print.
    pub points: Vec<Vec<f64>>,
    #[serde(default)]
    pub brush: Brush,
    /// 0–1, as many as the color mode has channels (CMYK: 1 is no ink); of a mask one. Default
    /// black.
    #[serde(default)]
    pub color: Option<Vec<f64>>,
    /// Percent: what the stroke covers at most, however often it goes somewhere (default 100).
    #[serde(default)]
    pub opacity: Option<f64>,
    /// How it blends with what is on the layer (default normal). RGB and gray only.
    #[serde(default)]
    pub blend_mode: Option<String>,
    /// The eraser: what it goes over is transparent. On a Background and where transparency is
    /// locked it paints `color`.
    #[serde(default)]
    pub erase: bool,
}

/// How a stroke covers, for `canvas`.
fn paint_of(canvas: &Canvas, p: &StrokeParams) -> Result<Paint, CommandError> {
    if p.erase && canvas.alpha && !canvas.keeps_alpha {
        return Ok(Paint::Nothing);
    }
    let colors = usize::from(canvas.format.channels) - usize::from(canvas.alpha);
    let color = match &p.color {
        Some(color) => color.clone(),
        None if canvas.alpha => canvas.mode.black(),
        None => vec![0.0],
    };
    if color.len() != colors {
        let had = color.len();
        return Err(fail(format!(
            "a color here has {colors} numbers, not {had}"
        )));
    }
    let mode = match p.blend_mode.as_deref() {
        Some(token) if !p.erase => {
            let mode = Mode::parse(token);
            mode.ok_or_else(|| fail(format!("there is no blend mode `{token}`")))?
        }
        _ => Mode::Normal,
    };
    let blends = !canvas.alpha || matches!(canvas.mode, ColorMode::Rgb | ColorMode::Gray);
    if mode != Mode::Normal && !blends {
        return Err(fail("brushes blend in RGB and gray documents only"));
    }
    let color = color.iter().map(|v| v.clamp(0.0, 1.0) as f32).collect();
    Ok(Paint::Color(color, mode))
}

impl Command for PaintStroke {
    type Params = StrokeParams;
    type Output = PaintOutput;
    const ID: &'static str = "photo.stroke";
    const TITLE: &'static str = "Brush Stroke";
    const DESCRIPTION: &'static str = "Paint a stroke of a round brush on a pixel layer or a mask of a photo document, or erase with it.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<PaintOutput, CommandError> {
        let canvas = canvas(tx.stage(), &p.to)?;
        let paint = paint_of(&canvas, &p)?;
        let blocks = blocks(&self.0)?;
        if !(1.0..=crate::brush::MAX_SIZE).contains(&p.brush.size) {
            return Err(fail("a brush is from 1 to 5000 pixels across"));
        }
        let mut ink = Ink::new(Tip::of(&p.brush), canvas.within);
        let mut way = Way::new(p.brush);
        for point in &p.points {
            let (at, pressure) = match point[..] {
                [x, y] => ([x, y], 1.0),
                [x, y, pressure] => ([x, y], pressure),
                _ => return Err(fail("a point is x, y and how much the pen is pressed")),
            };
            if !at.iter().all(|v| v.is_finite()) || !pressure.is_finite() {
                return Err(fail("a point is not a number"));
            }
            let at = [0, 1].map(|i| at[i] - f64::from(canvas.at[i]));
            ink.print(&way.go(Point { at, pressure }));
        }
        let stroke = Stroke {
            ink: &ink,
            paint,
            opacity: (p.opacity.unwrap_or(100.0) / 100.0).clamp(0.0, 1.0) as f32,
            keeps_alpha: canvas.keeps_alpha,
            on_white: canvas.on_white,
        };
        let new = paint::on(&blocks, &canvas.tiles, &stroke, canvas.alpha).map_err(
            |NotHere(names)| {
                let count = names.len();
                fail(format!(
                    "{count} pieces of the picture are not here yet: nothing was painted"
                ))
            },
        )?;
        canvas.put(tx, new)
    }
}

pub struct PutPixels(pub OpenBlocks);

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct PutTile {
    /// Column and row, from where the layer's pixels begin.
    pub at: [i32; 2],
    /// The name of the block (32 hexadecimal digits), which is in the store already; nothing: the
    /// place is empty.
    #[serde(default)]
    pub block: Option<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct PutPixelsParams {
    /// A layer of pixels, or a mask.
    pub to: PrimPath,
    pub tiles: Vec<PutTile>,
}

impl Command for PutPixels {
    type Params = PutPixelsParams;
    type Output = PaintOutput;
    const ID: &'static str = "photo.put_pixels";
    const TITLE: &'static str = "Paint";
    const DESCRIPTION: &'static str = "Put pixels that were made already, as blocks, on a layer or a mask of a photo document: a stroke that was painted, the result of a filter.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<PaintOutput, CommandError> {
        let canvas = canvas(tx.stage(), &p.to)?;
        let blocks = blocks(&self.0)?;
        let mut new = Vec::with_capacity(p.tiles.len());
        for tile in &p.tiles {
            let content = match &tile.block {
                None => Content::Nothing,
                Some(name) => {
                    let known = name.parse::<BlockName>().ok();
                    let known = known.and_then(|name| Some((name, blocks.get(name)?)));
                    let (name, record) =
                        known.ok_or_else(|| fail(format!("there is no block {name}")))?;
                    if record.format != canvas.format {
                        return Err(fail(format!("the block {name} does not fit {}", p.to)));
                    }
                    Content::Block(name)
                }
            };
            new.push((tile.at, content));
        }
        canvas.put(tx, new)
    }
}
