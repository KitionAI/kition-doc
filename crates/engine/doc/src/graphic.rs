//! Charts and smart graphics, kept as neutral items ready to draw. A chart is stored as the shared
//! stored chart (`kition_office_core::stored::Chart`) and written through its part (the shared chart
//! codec in `kition-office-core`); a diagram is shown only.

use kition_office_core::stored::Run;
use serde::{Deserialize, Serialize};

use crate::drawing::{Effects, Fill, Geom, Line};
use crate::props::Rgb;

/// A chart or a smart graphic, as items ready to draw.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Graphic {
    pub kind: GraphicKind,
    /// What to draw, in points from the object's top-left corner.
    #[serde(default)]
    pub items: Vec<GraphicItem>,
    /// The size (points) the items were built for, stored as `width` and `height`. Drawn scaled
    /// to the object's rectangle when that differs (layout shrinks oversized inline objects); 0
    /// means the rectangle's own size.
    #[serde(rename = "width", default)]
    pub w: f32,
    #[serde(rename = "height", default)]
    pub h: f32,
    /// Where the graphic was read from, so saving writes the chart or diagram itself back (not
    /// only these items). `None` for graphics made some other way.
    #[serde(skip)]
    pub source: Option<std::sync::Arc<Embedded>>,
    /// The object's id in the document (Kit Harness Protocol `KitDrawing` DR2), kept in DOCX as
    /// `wp:docPr/@id`; 0 until one is given (`Document::assign_object_ids`). Stored as its id,
    /// `"shape:<n>"`.
    #[serde(default, skip_serializing_if = "is_zero", with = "crate::stored::shape_id")]
    pub uid: u32,
    /// The chart, as the shared stored chart (`office.Chart`, `KitDrawing` 10.9) with its values
    /// inline: read from its part, or made in Kition Doc (then `kept.xml` is the part as made). Its
    /// part (`kept.xml`, or the read part `source` names) is patched to what the chart describes
    /// when that differs from what the part says, so a chart left alone is written back as read.
    /// Each member is its own entry in the KDM state, so concurrent edits of different members
    /// merge. `None` for a diagram and a chart whose part could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<Box<kition_office_core::stored::Chart>>,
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
    /// A shape of `geometry` filling `rect` ([x, y, width, height], stored as its `frame`), with
    /// the shared fill, line and effects (none when left out).
    Shape {
        #[serde(rename = "frame", with = "crate::stored::rect_frame")]
        rect: [f32; 4],
        geometry: Geom,
        #[serde(default = "no_fill", skip_serializing_if = "Fill::is_none")]
        fill: Fill,
        #[serde(default, skip_serializing_if = "Line::is_empty")]
        stroke: Line,
        /// The shadow behind it and the other effects.
        #[serde(default, skip_serializing_if = "crate::effects::is_none")]
        effects: Effects,
    },
    /// A path: polygons, pie slices, line series.
    Path {
        /// Stored as `segments`.
        #[serde(rename = "segments")]
        segs: Vec<PathSeg>,
        #[serde(default = "no_fill", skip_serializing_if = "Fill::is_none")]
        fill: Fill,
        #[serde(default, skip_serializing_if = "Line::is_empty")]
        stroke: Line,
        /// The shadow behind it and the other effects.
        #[serde(default, skip_serializing_if = "crate::effects::is_none")]
        effects: Effects,
    },
    /// One line of text in `rect`, aligned horizontally by `align`, centred vertically.
    Text {
        #[serde(rename = "frame", with = "crate::stored::rect_frame")]
        rect: [f32; 4],
        text: String,
        #[serde(rename = "fontSize")]
        size: f32,
        /// Stored as the shared colour, `{"rgb": "#RRGGBB"}`.
        #[serde(with = "crate::stored::rgb_color")]
        color: Rgb,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        align: TextAlign,
        #[serde(rename = "fontFamily", default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
        /// A placeholder's prompt (an empty smart graphic node's "[Text]"): drawn as outlines, not as
        /// document text, so it is never selected, searched or exported as text.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        prompt: bool,
        /// The line run by run, when a part of it is italic, underlined, struck through, raised or
        /// lowered, or bold otherwise than the line: the shared runs, each with these of its
        /// properties. Empty: the line is all alike.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        runs: Vec<Run>,
    },
    /// A picture (`Document::media` key) stretched into `rect` (stored as its `frame`).
    Image {
        #[serde(rename = "frame", with = "crate::stored::rect_frame")]
        rect: [f32; 4],
        media: String,
    },
}

fn no_fill() -> Fill {
    Fill::None
}

impl GraphicItem {
    /// A shape of preset `preset` in `rect`, filled with `fill` and outlined in `stroke` (`width`
    /// points), as charts and diagrams draw them.
    pub fn shape(rect: [f32; 4], preset: &str, fill: Option<Rgb>, stroke: Option<Rgb>, width: f32) -> GraphicItem {
        GraphicItem::Shape { rect, geometry: Geom::preset(preset), fill: paint(fill), stroke: pen(stroke, width), effects: Effects::default() }
    }
    /// A path filled with `fill` and outlined in `stroke` (`width` points).
    pub fn path(segs: Vec<PathSeg>, fill: Option<Rgb>, stroke: Option<Rgb>, width: f32) -> GraphicItem {
        GraphicItem::Path { segs, fill: paint(fill), stroke: pen(stroke, width), effects: Effects::default() }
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
pub enum VerticalAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// A shape's text frame (`wps:bodyPr`): where its text sits up and down, its margins (left, top,
/// right, bottom, points), whether its lines wrap and whether the box takes its text's size.
///
/// Stored as the frame members of the shared text body (`office.TextBody`, `KitDrawing` 10.8:
/// `verticalAlign`, `insets`, `wrap`, `autofit`, `textDirection`, `upright`); its story is the document's own
/// paragraphs, so the stored body's `paragraphs` is empty. A member at its default (top, DrawingML's insets, wrapped,
/// no autofit) is left out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "kition_office_core::stored::TextBody", into = "kition_office_core::stored::TextBody")]
pub struct TextFrame {
    pub vertical_align: VerticalAlign,
    pub insets: [f32; 4],
    /// The lines wrap at the box's width (`wrap="square"`); `false`: each line runs on
    /// (`wrap="none"`).
    pub wrap: bool,
    /// The box takes its text's size (`a:spAutoFit`): with its lines wrapped it keeps its width
    /// and takes its text's height; unwrapped it is as wide as its widest line too.
    pub resize: bool,
    /// The way its lines run; `None`: left to right.
    pub direction: Option<kition_office_core::stored::TextDirection>,
    /// The text stays level when the box is turned (`upright`); otherwise it turns with the box.
    pub upright: bool,
}

impl TextFrame {
    /// How its lines are turned on the page.
    pub fn turn(&self) -> crate::props::TextDirection {
        use kition_office_core::stored::TextDirection as Shared;
        match self.direction {
            Some(Shared::Vertical | Shared::EastAsianVertical | Shared::MongolianVertical) => crate::props::TextDirection::Down,
            Some(Shared::Vertical270) => crate::props::TextDirection::Up,
            _ => crate::props::TextDirection::Horizontal,
        }
    }

    /// DrawingML's default margins: 0.1 inch left and right, 0.05 inch top and bottom.
    pub const DEFAULT_INSETS: [f32; 4] = [7.2, 3.6, 7.2, 3.6];

    /// The box is as wide as its widest line and as tall as its text (unwrapped, resized).
    pub fn fit(&self) -> bool {
        !self.wrap && self.resize
    }
    /// The text is not wrapped but the box keeps its size: each line runs on past its margins.
    pub fn no_wrap(&self) -> bool {
        !self.wrap && !self.resize
    }
    /// The box keeps its width and takes its wrapped text's height.
    pub fn fit_height(&self) -> bool {
        self.wrap && self.resize
    }
}

impl Default for TextFrame {
    fn default() -> Self {
        Self { vertical_align: VerticalAlign::Top, insets: Self::DEFAULT_INSETS, wrap: true, resize: false, direction: None, upright: false }
    }
}

/// A single-precision value as the double with its shortest digits (`7.2`, not `7.199999809`).
fn wide(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(f64::from(v))
}

impl From<TextFrame> for kition_office_core::stored::TextBody {
    fn from(f: TextFrame) -> Self {
        use kition_office_core::stored::{Autofit, VerticalAlign as Shared};
        let vertical_align = match f.vertical_align {
            VerticalAlign::Top => None,
            VerticalAlign::Center => Some(Shared::Center),
            VerticalAlign::Bottom => Some(Shared::Bottom),
        };
        let insets = if f.insets == TextFrame::DEFAULT_INSETS { [None; 4] } else { f.insets.map(|v| Some(wide(v))) };
        kition_office_core::stored::TextBody {
            vertical_align,
            insets,
            wrap: (!f.wrap).then_some(false),
            autofit: f.resize.then_some(Autofit::Resize),
            direction: f.direction,
            upright: f.upright.then_some(true),
            ..Default::default()
        }
    }
}

/// The frame of a stored text body: a member left out takes its default; a justified or
/// distributed vertical alignment is the top, and a shrinking autofit none (a word processor's text box
/// neither has).
impl TryFrom<kition_office_core::stored::TextBody> for TextFrame {
    type Error = String;
    fn try_from(b: kition_office_core::stored::TextBody) -> Result<Self, String> {
        use kition_office_core::stored::{Autofit, VerticalAlign as Shared};
        if !b.paragraphs.is_empty() {
            return Err("a text box's frame holds no paragraphs: its story is the document's".into());
        }
        let mut insets = TextFrame::DEFAULT_INSETS;
        for (side, v) in insets.iter_mut().zip(b.insets) {
            if let Some(v) = v {
                *side = v as f32;
            }
        }
        Ok(TextFrame {
            vertical_align: match b.vertical_align {
                Some(Shared::Center) => VerticalAlign::Center,
                Some(Shared::Bottom) => VerticalAlign::Bottom,
                _ => VerticalAlign::Top,
            },
            insets,
            wrap: b.wrap.unwrap_or(true),
            resize: matches!(b.autofit, Some(Autofit::Resize)),
            direction: b.direction,
            upright: b.upright.unwrap_or(false),
        })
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
