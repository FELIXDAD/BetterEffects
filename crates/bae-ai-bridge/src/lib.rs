//! File model of `bridges/ai/FORMAT.md`. Unknown fields are ignored so that
//! newer exporters can add information without breaking this reader.
//! Mapping the document to artwork remains in `bae-interop-ai`.

use serde::Deserialize;

/// Decode validated UTF-8 after the importer removes any byte order mark.
pub fn read(text: &str) -> serde_json::Result<FileDto> {
    serde_json::from_str(text)
}

#[derive(Deserialize)]
pub struct FileDto {
    pub format: String,
    pub format_version: String,
    #[serde(default)]
    pub document: DocumentDto,
    #[serde(default)]
    pub artboards: Vec<ArtboardDto>,
    #[serde(default)]
    pub layers: Vec<ItemDto>,
    #[serde(default)]
    pub report: ReportDto,
}

#[derive(Deserialize, Default)]
pub struct DocumentDto {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct ArtboardDto {
    #[serde(default)]
    pub name: String,
    /// `[left, top, right, bottom]`, document space, y down.
    pub rect: [f64; 4],
}

#[derive(Deserialize, Default)]
pub struct ReportDto {
    #[serde(default)]
    pub warnings: Vec<String>,
}

fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}
fn normal() -> String {
    "normal".to_owned()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemDto {
    Layer(LayerDto),
    Group(GroupDto),
    Path(PathDto),
    Text(TextDto),
    Image(OtherDto),
    Other(OtherDto),
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub struct LayerDto {
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "yes")]
    pub printable: bool,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default = "normal")]
    pub blend: String,
    #[serde(default)]
    pub items: Vec<ItemDto>,
}

#[derive(Deserialize)]
pub struct GroupDto {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default = "normal")]
    pub blend: String,
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub clipped: bool,
    #[serde(default)]
    pub clip: Option<Vec<SubpathDto>>,
    #[serde(default)]
    pub items: Vec<ItemDto>,
}

#[derive(Deserialize)]
pub struct SubpathDto {
    #[serde(default)]
    pub closed: bool,
    /// `[x, y, in_x, in_y, out_x, out_y]`, absolute handles.
    pub points: Vec<[f64; 6]>,
}

#[derive(Deserialize)]
pub struct PathDto {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default = "normal")]
    pub blend: String,
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
    pub subpaths: Vec<SubpathDto>,
    #[serde(default)]
    pub fill_rule: Option<String>,
    #[serde(default)]
    pub fill: Option<PaintDto>,
    #[serde(default)]
    pub stroke: Option<StrokeDto>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaintDto {
    Color {
        color: [f64; 4],
    },
    Gradient(GradientDto),
    Pattern {
        #[serde(default)]
        name: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub struct GradientDto {
    pub gradient: String,
    pub stops: Vec<StopDto>,
    pub start: [f64; 2],
    pub end: [f64; 2],
    #[serde(default)]
    pub focal: Option<[f64; 2]>,
    /// Gradient space → document, `[a, b, c, d, tx, ty]`, y down.
    #[serde(default)]
    pub matrix: Option<[f64; 6]>,
}

#[derive(Deserialize)]
pub struct StopDto {
    pub offset: f64,
    #[serde(default = "half")]
    pub midpoint: f64,
    pub color: [f64; 4],
}

fn half() -> f64 {
    0.5
}

#[derive(Deserialize)]
pub struct StrokeDto {
    pub paint: PaintDto,
    pub width: f64,
    #[serde(default)]
    pub cap: String,
    #[serde(default)]
    pub join: String,
    #[serde(default = "ten")]
    pub miter_limit: f64,
    #[serde(default)]
    pub dashes: Vec<f64>,
    #[serde(default)]
    pub dash_offset: f64,
}

fn ten() -> f64 {
    10.0
}

#[derive(Deserialize)]
pub struct TextDto {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default = "normal")]
    pub blend: String,
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub text_kind: String,
    #[serde(default)]
    pub contents: String,
    #[serde(default)]
    pub anchor: Option<[f64; 2]>,
    /// Linear part `[a, b, c, d]`, y down.
    #[serde(default)]
    pub matrix: Option<[f64; 4]>,
    #[serde(default)]
    pub orientation: String,
    #[serde(default)]
    pub paragraphs: Vec<ParagraphDto>,
    #[serde(default)]
    pub runs: Vec<RunDto>,
    #[serde(default)]
    pub frame: Option<SubpathDto>,
    #[serde(default)]
    pub outline: Option<GroupDto>,
}

#[derive(Deserialize)]
pub struct ParagraphDto {
    #[serde(default)]
    pub justification: String,
}

#[derive(Deserialize)]
pub struct RunDto {
    #[serde(default)]
    pub font: String,
    #[serde(default)]
    pub size: f64,
    #[serde(default = "hundred")]
    pub h_scale: f64,
    #[serde(default = "hundred")]
    pub v_scale: f64,
    #[serde(default)]
    pub fill: Option<PaintDto>,
    #[serde(default)]
    pub stroke: Option<PaintDto>,
    #[serde(default)]
    pub stroke_width: Option<f64>,
}

fn hundred() -> f64 {
    100.0
}

#[derive(Deserialize)]
pub struct OtherDto {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub item_type: Option<String>,
    #[serde(default)]
    pub image_kind: Option<String>,
    #[serde(default)]
    pub bounds: Option<[f64; 4]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_defaults_and_unknown_items_survive_newer_exports() {
        let file = read(
            r#"{
            "format":"bae-ai-bridge", "format_version":"0.1.0", "future":true,
            "layers":[{"type":"layer", "items":[{"type":"future"}]}]
        }"#,
        )
        .unwrap();
        let [ItemDto::Layer(layer)] = file.layers.as_slice() else {
            panic!("missing layer")
        };
        assert!(layer.visible && layer.printable && !layer.locked);
        assert_eq!((layer.opacity, layer.blend.as_str()), (1.0, "normal"));
        assert!(matches!(layer.items.as_slice(), [ItemDto::Unknown]));
    }
}
