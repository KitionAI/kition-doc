//! Charts and smart graphics, kept as neutral items ready to draw. A chart is edited through its
//! part (`KitDrawing 1.1`, the shared chart codec in `kition-office-core`); a diagram is shown only.

use serde::{Deserialize, Serialize};

use crate::drawing::{Fill, Geom, Line};
use crate::props::Rgb;

/// A chart or a smart graphic, as items ready to draw.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Graphic {
    pub kind: GraphicKind,
    /// What to draw, in points from the object's top-left corner.
    #[serde(default)]
    pub items: Vec<GraphicItem>,
    /// The size (points) the items were built for. Drawn scaled to the object's rectangle when
    /// that differs (layout shrinks oversized inline objects); 0 means the rectangle's own size.
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub h: f32,
    /// Where the graphic was read from, so saving writes the chart or diagram itself back (not
    /// only these items). `None` for graphics made some other way.
    #[serde(skip)]
    pub source: Option<std::sync::Arc<Embedded>>,
    /// The object's id in the document (Kit Harness Protocol `KitDrawing` DR2), kept in DOCX as
    /// `wp:docPr/@id`; 0 until one is given (`Document::assign_object_ids`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uid: u32,
    /// The part (`c:chartSpace`) of a chart made in Kition Doc, as it was made; `None` for one
    /// read from a file (its part is the one `source` names). Never changed by an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<std::sync::Arc<String>>,
    /// A chart as edited (`KitDrawing 1.1`): its part is its made or read part patched to this
    /// description when it is drawn or saved, so concurrent edits of different members merge (each
    /// member is its own entry in the replica). `None`: as its part says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Box<kition_office_core::chart::ChartSpec>>,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// What an object read from a file needs to be written back as it was: its own markup in the
/// source format and the package parts that markup refers to. Never edited; Kition Doc only moves
/// and resizes the object around it. The parts themselves (bytes, content type and their own
/// relationships) are kept in [`crate::Document::passthrough`] under their part names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Embedded {
    /// The object's markup as a standalone XML element with its namespace declarations (DOCX:
    /// the `a:graphic` of a chart or smart graphic, the `w:object` of an OLE object).
    pub xml: String,
    /// The relationships it uses, by the ids in `xml` (or in its parts, for a smart graphic's drawing).
    pub refs: Vec<EmbeddedRef>,
}

/// One relationship an [`Embedded`] object uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbeddedRef {
    /// The relationship id the markup uses.
    pub id: String,
    /// Relationship type (a URI).
    pub kind: String,
    /// The part name (a `Document::passthrough` key), or the URL of an external target.
    pub target: String,
    pub external: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphicKind {
    #[default]
    Chart,
    Diagram,
}

impl GraphicKind {
    /// What the graphic is, in words: the alt text of one that has none of its own.
    pub fn noun(self) -> &'static str {
        match self {
            GraphicKind::Chart => "chart",
            GraphicKind::Diagram => "diagram",
        }
    }
}

/// One item of a graphic, stored with a `kind` member naming the variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GraphicItem {
    /// A shape of `geometry` filling `rect` ([x, y, w, h]), with the shared fill and line
    /// (no fill and no line when left out).
    Shape {
        rect: [f32; 4],
        geometry: Geom,
        #[serde(default = "no_fill", skip_serializing_if = "Fill::is_none")]
        fill: Fill,
        #[serde(default, skip_serializing_if = "Line::is_empty")]
        stroke: Line,
    },
    /// A path: polygons, pie slices, line series.
    Path {
        segs: Vec<PathSeg>,
        #[serde(default = "no_fill", skip_serializing_if = "Fill::is_none")]
        fill: Fill,
        #[serde(default, skip_serializing_if = "Line::is_empty")]
        stroke: Line,
    },
    /// One line of text in `rect`, aligned horizontally by `align`, centred vertically.
    Text {
        rect: [f32; 4],
        text: String,
        size: f32,
        color: Rgb,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        align: TextAlign,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
        /// A placeholder's prompt (an empty smart graphic node's "[Text]"): drawn as outlines, not as
        /// document text, so it is never selected, searched or exported as text.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        prompt: bool,
    },
    /// A picture (`Document::media` key) stretched into `rect`.
    Image { rect: [f32; 4], media: String },
}

fn no_fill() -> Fill {
    Fill::None
}

impl GraphicItem {
    /// A shape of preset `preset` in `rect`, filled with `fill` and outlined in `stroke` (`width`
    /// points), as charts and diagrams draw them.
    pub fn shape(rect: [f32; 4], preset: &str, fill: Option<Rgb>, stroke: Option<Rgb>, width: f32) -> GraphicItem {
        GraphicItem::Shape { rect, geometry: Geom::preset(preset), fill: paint(fill), stroke: pen(stroke, width) }
    }
    /// A path filled with `fill` and outlined in `stroke` (`width` points).
    pub fn path(segs: Vec<PathSeg>, fill: Option<Rgb>, stroke: Option<Rgb>, width: f32) -> GraphicItem {
        GraphicItem::Path { segs, fill: paint(fill), stroke: pen(stroke, width) }
    }
}

/// A solid fill in `c`, or none.
fn paint(c: Option<Rgb>) -> Fill {
    c.map_or(Fill::None, |c| Fill::Solid(c.into()))
}

/// A solid line in `c`, `width` points wide, or none.
fn pen(c: Option<Rgb>, width: f32) -> Line {
    match c {
        Some(c) => crate::drawing::solid_line(c.into(), width),
        None => Line::default(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// One segment of a path, in points. Stored with a `kind` member: `{"kind": "move", "x", "y"}`,
/// `line` the same, `{"kind": "cubic", "x1", "y1", "x2", "y2", "x", "y"}` (two control points,
/// then the end), `{"kind": "close"}`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "PathSegForm", into = "PathSegForm")]
pub enum PathSeg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// [`PathSeg`]'s stored form.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PathSegForm {
    Move { x: f32, y: f32 },
    Line { x: f32, y: f32 },
    Cubic { x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32 },
    Close,
}

impl From<PathSegForm> for PathSeg {
    fn from(f: PathSegForm) -> PathSeg {
        match f {
            PathSegForm::Move { x, y } => PathSeg::Move(x, y),
            PathSegForm::Line { x, y } => PathSeg::Line(x, y),
            PathSegForm::Cubic { x1, y1, x2, y2, x, y } => PathSeg::Cubic(x1, y1, x2, y2, x, y),
            PathSegForm::Close => PathSeg::Close,
        }
    }
}

impl From<PathSeg> for PathSegForm {
    fn from(s: PathSeg) -> PathSegForm {
        match s {
            PathSeg::Move(x, y) => PathSegForm::Move { x, y },
            PathSeg::Line(x, y) => PathSegForm::Line { x, y },
            PathSeg::Cubic(x1, y1, x2, y2, x, y) => PathSegForm::Cubic { x1, y1, x2, y2, x, y },
            PathSeg::Close => PathSegForm::Close,
        }
    }
}

/// Where a shape's text sits up and down within it (`wps:bodyPr@anchor`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextAnchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// A shape's text frame (`wps:bodyPr`): where its text sits up and down, and its margins (left,
/// top, right, bottom, points).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextFrame {
    pub anchor: TextAnchor,
    pub insets: [f32; 4],
    /// The box takes its text's size (`wrap="none"` with `a:spAutoFit`): its text is not
    /// wrapped, and the box is as wide as its widest line and as tall as its text.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fit: bool,
    /// The text is not wrapped but the box keeps its size (`wrap="none"` without
    /// `a:spAutoFit`): each line runs on past the box's margins.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_wrap: bool,
    /// The box keeps its width and takes its wrapped text's height (`a:spAutoFit` with the text
    /// wrapped), growing or shrinking with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fit_height: bool,
}

impl TextFrame {
    /// DrawingML's default margins: 0.1 inch left and right, 0.05 inch top and bottom.
    pub const DEFAULT_INSETS: [f32; 4] = [7.2, 3.6, 7.2, 3.6];
}

impl Default for TextFrame {
    fn default() -> Self {
        Self { anchor: TextAnchor::Top, insets: Self::DEFAULT_INSETS, fit: false, no_wrap: false, fit_height: false }
    }
}

/// A connector's glued ends, each the shape's id (`uid`) and its connection site, stored as
/// `{"id", "site"}` (KitDrawing DR25).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    #[serde(with = "crate::stored::glued_opt", skip_serializing_if = "Option::is_none")]
    pub start: Option<(u32, u32)>,
    #[serde(with = "crate::stored::glued_opt", skip_serializing_if = "Option::is_none")]
    pub end: Option<(u32, u32)>,
}

/// Whether a picture file may have see-through pixels: not a JPEG, nor a PNG without an alpha
/// channel or a transparent colour (`tRNS`).
pub fn may_be_transparent(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return false;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        // The IHDR colour type: 4 (grey and alpha) or 6 (RGBA) carry alpha.
        let alpha = matches!(bytes.get(25), Some(4 | 6));
        let trns = bytes.windows(4).take(1 << 20).any(|w| w == b"tRNS");
        return alpha || trns;
    }
    true
}
