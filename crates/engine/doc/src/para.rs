//! Paragraphs: text with formatting runs and inline objects.
//!
//! A paragraph's text is one `String`. Formatting is a list of [`Run`]s whose byte lengths sum to
//! the text length. Inline objects (pictures, fields, note references, bookmarks, comment
//! anchors…) sit in the text as U+FFFC; the k-th U+FFFC is `objects[k]`. Special characters:
//! `\t` tab, `\n` manual line break, U+000C page break, U+000E column break.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::props::{CharProps, ParaProps};
use crate::section::SectionProps;
use crate::{DocError, Result};

/// Object replacement character: marks an inline object in paragraph text.
pub const OBJ: char = '\u{FFFC}';
/// Manual line break (Shift+Enter).
pub const LINE_BREAK: char = '\n';
/// Page break (Ctrl+Enter).
pub const PAGE_BREAK: char = '\u{000C}';
/// Column break (Ctrl+Shift+Enter).
pub const COLUMN_BREAK: char = '\u{000E}';
/// Optional hyphen (Ctrl+-).
pub const SOFT_HYPHEN: char = '\u{00AD}';
/// Nonbreaking hyphen (Ctrl+Shift+-).
pub const NB_HYPHEN: char = '\u{2011}';
/// Nonbreaking space (Ctrl+Shift+Space).
pub const NBSP: char = '\u{00A0}';

static REV: AtomicU64 = AtomicU64::new(1);

/// A fresh revision number (process-unique), used by layout caches to detect edits.
pub fn next_rev() -> u64 {
    REV.fetch_add(1, Ordering::Relaxed)
}

/// A formatting run: `len` bytes of text sharing `props`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub len: usize,
    #[serde(default, skip_serializing_if = "CharProps::is_empty")]
    pub props: CharProps,
}

/// How a floating object is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Wrap {
    /// In line with text (not floating).
    #[default]
    Inline,
    Square,
    Tight,
    Through,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

/// What a floating object's offset is relative to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    #[default]
    Column,
    Margin,
    Page,
    Paragraph,
    /// The page's left margin area (from the page's left edge to the text).
    LeftMargin,
    /// The page's right margin area (from the text to the page's right edge).
    RightMargin,
    /// The page's top margin area (from the page's top edge to the text).
    TopMargin,
    /// The page's bottom margin area (from the text to the page's bottom edge).
    BottomMargin,
    /// The inside margin (left on odd pages, right on even pages when mirrored).
    InsideMargin,
    /// The outside margin.
    OutsideMargin,
    /// The anchor character (horizontal only).
    Character,
    /// The anchor line (vertical only).
    Line,
}

/// Alignment of a floating object within its [`Anchor`] area, instead of an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FloatAlign {
    /// Left or top.
    Start,
    Center,
    /// Right or bottom.
    End,
    Inside,
    Outside,
}

impl FloatAlign {
    /// From an OOXML alignment (`wp:align`, `w:tblpXSpec`, `w:tblpYSpec`).
    pub fn from_ooxml(v: &str) -> Option<FloatAlign> {
        match v {
            "left" | "top" => Some(FloatAlign::Start),
            "center" => Some(FloatAlign::Center),
            "right" | "bottom" => Some(FloatAlign::End),
            "inside" => Some(FloatAlign::Inside),
            "outside" => Some(FloatAlign::Outside),
            _ => None,
        }
    }

    /// The OOXML name on the horizontal (`left`, `right`) or vertical (`top`, `bottom`) axis.
    pub fn ooxml(self, horizontal: bool) -> &'static str {
        match (self, horizontal) {
            (FloatAlign::Start, true) => "left",
            (FloatAlign::Start, false) => "top",
            (FloatAlign::Center, _) => "center",
            (FloatAlign::End, true) => "right",
            (FloatAlign::End, false) => "bottom",
            (FloatAlign::Inside, _) => "inside",
            (FloatAlign::Outside, _) => "outside",
        }
    }
}

/// Floating placement (ignored when `wrap` is `Inline`). Stored as [`StoredFloat`]: full words
/// for its members and its distance from the text one `office.Sides`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(from = "StoredFloat", into = "StoredFloat")]
pub struct Float {
    pub wrap: Wrap,
    pub h_rel: Anchor,
    pub v_rel: Anchor,
    /// Offsets, points (used when the matching alignment is `None`).
    pub x: f32,
    pub y: f32,
    /// Alignments within the anchor area; they take precedence over the offsets.
    pub h_align: Option<FloatAlign>,
    pub v_align: Option<FloatAlign>,
    /// Distance from surrounding text at the left and right (points).
    pub dist: f32,
    /// Distance from surrounding text above and below (points).
    pub dist_top: f32,
    pub dist_bottom: f32,
    /// Room around the object for effects such as shadows (left, top, right, bottom, points),
    /// inline or floating: lines and surrounding text keep clear of it. Rotation's own overhang
    /// is not in here: it follows from [`Float::rot`] (see [`Float::spin_pad`]). Negative where a
    /// turned object in the text takes less room than its bounds ([`Float::room`]).
    pub effect: [f32; 4],
    /// Rotation clockwise about the object's centre, degrees (DrawingML `a:xfrm/@rot`), stored as
    /// `rotation`. Offsets and the size stay those of the unrotated frame; see [`Float::spin`].
    pub rot: f32,
    /// Mirrored left to right / top to bottom (`a:xfrm/@flipH`, `@flipV`).
    pub flip_h: bool,
    pub flip_v: bool,
    /// Where the object sits among the floating objects, higher on top (DrawingML
    /// `wp:anchor/@relativeHeight`). `None`: below those that have one, in document order.
    pub z: Option<i64>,
    /// A tight or through wrap's polygon (`wp:wrapPolygon`): text follows its outline.
    /// `None`: the whole frame.
    pub wrap_polygon: Option<WrapPolygon>,
    /// The object may not overlap others that may not (`wp:anchor/@allowOverlap="0"`): it moves
    /// down below them.
    pub keep_apart: bool,
    /// A width set as a share of an area of the page (`wp14:sizeRelH`), which sizes the object
    /// instead of its stored width.
    pub rel_width: Option<RelSize>,
}

/// A [`Float`] as stored: what `x` and `y` are measured from (`horizontalFrom`,
/// `verticalFrom`), the alignments instead of them (`horizontalAlign`, `verticalAlign`), the
/// distance from the text (`wrapDistance`, an `office.Sides`; the model keeps one distance for the
/// left and the right, the larger), the room for effects (`effectExtent`, an `office.Sides`), the
/// turn, the stacking order (`zOrder`) and a width as a share of the page (`relativeWidth`).
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredFloat {
    wrap: Wrap,
    horizontal_from: Anchor,
    vertical_from: Anchor,
    x: f32,
    y: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    horizontal_align: Option<FloatAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vertical_align: Option<FloatAlign>,
    #[serde(with = "crate::stored::sides")]
    wrap_distance: [f32; 4],
    #[serde(with = "crate::stored::sides")]
    effect_extent: [f32; 4],
    #[serde(skip_serializing_if = "is_zero")]
    rotation: f32,
    #[serde(skip_serializing_if = "is_false")]
    flip_h: bool,
    #[serde(skip_serializing_if = "is_false")]
    flip_v: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    z_order: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wrap_polygon: Option<WrapPolygon>,
    #[serde(skip_serializing_if = "is_false")]
    keep_apart: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    relative_width: Option<RelSize>,
}

impl Default for StoredFloat {
    fn default() -> StoredFloat {
        Float::default().into()
    }
}

impl From<Float> for StoredFloat {
    fn from(f: Float) -> StoredFloat {
        StoredFloat {
            wrap: f.wrap,
            horizontal_from: f.h_rel,
            vertical_from: f.v_rel,
            x: f.x,
            y: f.y,
            horizontal_align: f.h_align,
            vertical_align: f.v_align,
            wrap_distance: [f.dist, f.dist_top, f.dist, f.dist_bottom],
            effect_extent: f.effect,
            rotation: f.rot,
            flip_h: f.flip_h,
            flip_v: f.flip_v,
            z_order: f.z,
            wrap_polygon: f.wrap_polygon,
            keep_apart: f.keep_apart,
            relative_width: f.rel_width,
        }
    }
}

impl From<StoredFloat> for Float {
    fn from(f: StoredFloat) -> Float {
        let [left, top, right, bottom] = f.wrap_distance;
        Float {
            wrap: f.wrap,
            h_rel: f.horizontal_from,
            v_rel: f.vertical_from,
            x: f.x,
            y: f.y,
            h_align: f.horizontal_align,
            v_align: f.vertical_align,
            dist: left.max(right),
            dist_top: top,
            dist_bottom: bottom,
            effect: f.effect_extent,
            rot: f.rotation,
            flip_h: f.flip_h,
            flip_v: f.flip_v,
            z: f.z_order,
            wrap_polygon: f.wrap_polygon,
            keep_apart: f.keep_apart,
            rel_width: f.relative_width,
        }
    }
}

/// A size as a share of an area of the page (`wp14:sizeRelH`, `wp14:sizeRelV`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelSize {
    /// The area: the page, the margins' text area or one margin.
    pub from: Anchor,
    /// The share of it, 1.0 for all of it.
    pub share: f32,
}

/// The outline text wraps tightly around (`wp:wrapPolygon`): its points as shares of the
/// object's frame (x, y), at most [`WrapPolygon::MAX`] of them. Stored as the points in use,
/// `[[x, y], …]`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct WrapPolygon {
    len: u8,
    points: [[f32; 2]; WrapPolygon::MAX],
}

impl Serialize for WrapPolygon {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.points().serialize(s)
    }
}

impl<'de> Deserialize<'de> for WrapPolygon {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<WrapPolygon, D::Error> {
        let points = Vec::<[f32; 2]>::deserialize(d)?;
        let pairs: Vec<(f32, f32)> = points.iter().map(|[x, y]| (*x, *y)).collect();
        Ok(WrapPolygon::new(&pairs).unwrap_or_default())
    }
}

impl WrapPolygon {
    /// The most points kept: longer outlines keep evenly spaced ones, their first and last among
    /// them.
    pub const MAX: usize = 32;

    /// The polygon through `points` (shares of the frame); `None` with fewer than three finite
    /// points.
    pub fn new(points: &[(f32, f32)]) -> Option<WrapPolygon> {
        let points: Vec<[f32; 2]> =
            points.iter().filter(|(x, y)| x.is_finite() && y.is_finite()).map(|(x, y)| [x.clamp(-1.0, 2.0), y.clamp(-1.0, 2.0)]).collect();
        if points.len() < 3 {
            return None;
        }
        let mut polygon = WrapPolygon::default();
        let n = points.len().min(Self::MAX);
        for k in 0..n {
            let at = if n == points.len() { k } else { k * (points.len() - 1) / (n - 1) };
            if let (Some(slot), Some(point)) = (polygon.points.get_mut(k), points.get(at)) {
                *slot = *point;
            }
        }
        polygon.len = n as u8;
        Some(polygon)
    }

    /// The rectangle (left, top, right, bottom) as a polygon.
    pub fn rect(l: f32, t: f32, r: f32, b: f32) -> WrapPolygon {
        WrapPolygon::new(&[(l, t), (l, b), (r, b), (r, t), (l, t)]).unwrap_or_default()
    }

    pub fn points(&self) -> &[[f32; 2]] {
        self.points.get(..usize::from(self.len)).unwrap_or(&[])
    }

    /// Whether it covers the whole frame (the polygon of a wrap nobody edited): it goes through the
    /// frame's four corners and nothing else.
    pub fn is_frame(&self) -> bool {
        let corners = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        self.points().iter().all(|point| corners.contains(point)) && corners.iter().all(|corner| self.points().contains(corner))
    }

    /// The left and right edges of the outline between heights `v0` and `v1` (shares of the
    /// frame), `None` where it doesn't reach.
    pub fn span(&self, v0: f32, v1: f32) -> Option<(f32, f32)> {
        let mut span: Option<(f32, f32)> = None;
        let mut add = |x: f32| span = Some(span.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        let points = self.points();
        for (k, [ax, ay]) in points.iter().enumerate() {
            let [bx, by] = points.get((k + 1) % points.len()).copied().unwrap_or([*ax, *ay]);
            let (lo, hi) = (ay.min(by), ay.max(by));
            if hi < v0 || lo > v1 {
                continue;
            }
            if (by - ay).abs() < 1e-6 {
                add(*ax);
                add(bx);
                continue;
            }
            for v in [lo.max(v0), hi.min(v1)] {
                add(ax + (v - ay) / (by - ay) * (bx - ax));
            }
        }
        span
    }
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
fn is_zero_id(v: &u32) -> bool {
    *v == 0
}
fn is_no_crop(c: &crate::drawing::Crop) -> bool {
    *c == crate::drawing::NO_CROP
}
fn no_fill() -> crate::drawing::Fill {
    crate::drawing::Fill::None
}
fn is_false(v: &bool) -> bool {
    !*v
}

/// The widest and the tallest a picture, shape or chart is laid out, points: 440 inches. A watermark
/// picture may be many times the size of its page.
pub const MAX_OBJECT: f32 = 31_680.0;

impl Float {
    /// Set the wrapping. An object that starts to float is measured down the page from the line
    /// it stands on, where it is shown: a column gives no vertical origin, and a file has none.
    pub fn set_wrap(&mut self, wrap: Wrap) {
        if self.wrap == Wrap::Inline && wrap != Wrap::Inline && self.v_rel == Anchor::Column {
            self.v_rel = Anchor::Line;
        }
        self.wrap = wrap;
    }
    /// The rotation and flips, the angle normalised to `0..360` (a NaN angle is no rotation).
    pub fn spin(&self) -> kition_doc_geom::Spin {
        kition_doc_geom::Spin::new(self.rot, self.flip_h, self.flip_v)
    }
    /// Set the rotation and flips (the angle normalised). An object turned anew takes the room of its
    /// bounds.
    pub fn set_spin(&mut self, s: kition_doc_geom::Spin) {
        self.effect = self.effect.map(|e| e.max(0.0));
        self.rot = kition_doc_geom::normalize_degrees(s.deg);
        self.flip_h = s.flip_h;
        self.flip_v = s.flip_v;
    }
    /// How far a `w` × `h` frame's rotated bounds reach past it on each side (x, y): the room a
    /// rotated object takes beyond its frame (zero unrotated; negative where the turned object
    /// is narrower than its frame, as a wide picture turned 90° is).
    pub fn spin_pad(&self, w: f32, h: f32) -> (f32, f32) {
        let (w, h) = (kition_doc_geom::finite(w).clamp(0.0, MAX_OBJECT), kition_doc_geom::finite(h).clamp(0.0, MAX_OBJECT));
        let (bw, bh) = self.spin().extent(w, h);
        ((bw - w) / 2.0, (bh - h) / 2.0)
    }
    /// The room a `.docx` effect extent read may hold for a rotated object's overhang (x, y):
    /// [`Self::spin_pad`] where the rotated bounds reach past the frame, nothing where they fall
    /// inside it (a file may write that as a negative extent or as none).
    pub fn spin_overhang(&self, w: f32, h: f32) -> (f32, f32) {
        let (px, py) = self.spin_pad(w, h);
        (px.max(0.0), py.max(0.0))
    }
    /// How far past its `w` × `h` frame an object in the text takes room (left, top, right, bottom;
    /// negative where it takes less): its turned bounds and the room for its effects, and at least its
    /// frame upright or on its side, whichever it is turned nearer to ([`Self::quarter_pad`]).
    pub fn room(&self, w: f32, h: f32) -> [f32; 4] {
        let ((px, py), (qx, qy)) = (self.spin_pad(w, h), self.quarter_pad(w, h));
        let mut out = [(px, qx), (py, qy), (px, qx), (py, qy)];
        for (side, e) in out.iter_mut().zip(self.effect) {
            let e = if e.is_finite() { e.clamp(-1584.0, 1584.0) } else { 0.0 };
            side.0 = if e < 0.0 { (side.0 + e).max(side.1) } else { side.0 + e };
        }
        out.map(|(side, _)| side)
    }
    /// How far a `w` × `h` frame reaches past itself on each side (x, y) lying on its side: for one turned
    /// 45° or more from upright either way, and less than 135°. Nothing for one turned less.
    pub fn quarter_pad(&self, w: f32, h: f32) -> (f32, f32) {
        let turned = self.spin().deg;
        let side = (45.0..135.0).contains(&turned.min(360.0 - turned));
        let d = if side { (kition_doc_geom::finite(h) - kition_doc_geom::finite(w)) / 2.0 } else { 0.0 };
        (d, -d)
    }
    /// The effect extents a `.docx` has for the object (left, top, right, bottom): a turned one's reach
    /// past its frame and the room for its effects, and for one that takes less room than that, its room
    /// past its frame as it lies, upright or on its side.
    pub fn extent_on_file(&self, w: f32, h: f32) -> [f32; 4] {
        if self.effect.iter().any(|e| *e < 0.0) {
            let (qx, qy) = self.quarter_pad(w, h);
            let [l, t, r, b] = self.room(w, h);
            return [l - qx, t - qy, r - qx, b - qy];
        }
        let ((px, py), [l, t, r, b]) = (self.spin_pad(w, h), self.effect_extent());
        [l + px, t + py, r + px, b + py]
    }
    /// The effect extents, finite and clamped (left, top, right, bottom).
    pub fn effect_extent(&self) -> [f32; 4] {
        self.effect.map(|v| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum NoteKind {
    #[default]
    Footnote,
    Endnote,
}

/// An inline object anchored at a U+FFFC in the paragraph text. Stored with a `kind` member
/// naming the variant (`{"kind": "image", …}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InlineObject {
    Image {
        /// Key in `Document::media`.
        media: String,
        /// Display size, points (stored as `width` and `height`).
        #[serde(rename = "width")]
        w: f32,
        #[serde(rename = "height")]
        h: f32,
        /// The alternative text, stored as `altText`.
        #[serde(default, rename = "altText")]
        alt: String,
        #[serde(default)]
        float: Float,
        /// What is cut off each side, fractions, stored `{left, top, right, bottom}` (a side at 0 left
        /// out); a negative value pads.
        #[serde(default, skip_serializing_if = "is_no_crop", with = "kition_office_core::stored::ratio_sides")]
        crop: crate::drawing::Crop,
        /// Corrections and opacity (brightness and contrast, grey scale, opacity…).
        #[serde(default, skip_serializing_if = "crate::drawing::PictureAdjust::is_identity")]
        adjust: crate::drawing::PictureAdjust,
        /// The outline the picture is cut to (`pic:spPr/a:prstGeom`); left out, a rectangle.
        #[serde(default = "crate::drawing::rect", skip_serializing_if = "crate::drawing::is_rect")]
        geometry: crate::drawing::Geom,
        /// The line around it (`pic:spPr/a:ln`); left out, none.
        #[serde(default, skip_serializing_if = "crate::drawing::Line::is_empty")]
        stroke: crate::drawing::Line,
        /// Its shadow, glow and soft edges (`pic:spPr/a:effectLst`).
        #[serde(default, skip_serializing_if = "crate::effects::is_none")]
        effects: crate::drawing::Effects,
        /// The OLE object (embedded or linked file) this picture shows, as read from a file:
        /// saving writes the object back, not only its picture. See [`crate::graphic::Embedded`].
        #[serde(skip)]
        ole: Option<std::sync::Arc<crate::graphic::Embedded>>,
        /// The picture's number in the document, its tool id, kept in DOCX as
        /// `wp:docPr/@id`: one number space with the drawing objects' (`Document::assign_object_ids`);
        /// 0 until one is given. Stored as its id, `"shape:<n>"`.
        #[serde(default, skip_serializing_if = "is_zero_id", with = "crate::stored::shape_id")]
        uid: u32,
    },
    /// A chart or smart graphic (see [`crate::graphic`]).
    Graphic {
        #[serde(rename = "width")]
        w: f32,
        #[serde(rename = "height")]
        h: f32,
        /// The alternative text, stored as `altText`.
        #[serde(default, rename = "altText")]
        alt: String,
        #[serde(default)]
        float: Float,
        graphic: std::sync::Arc<crate::graphic::Graphic>,
    },
    /// Pictures, shapes and text boxes grouped into one object (Layout › Arrange › Group): it
    /// moves, wraps and resizes as one. Its members are laid out in the group's own coordinate
    /// space, `ch_w` × `ch_h`, which is stretched over the group's `w` × `h` (DrawingML's
    /// `a:chExt` and `a:ext`), so resizing the group scales them.
    Group {
        #[serde(rename = "width")]
        w: f32,
        #[serde(rename = "height")]
        h: f32,
        #[serde(default)]
        float: Float,
        /// Size of the members' coordinate space (their offsets and sizes are in it), stored as
        /// `childWidth` and `childHeight`.
        #[serde(rename = "childWidth")]
        ch_w: f32,
        #[serde(rename = "childHeight")]
        ch_h: f32,
        #[serde(deserialize_with = "flat_members")]
        children: Vec<GroupChild>,
        /// The group's id in the document (`KitDrawing` DR2, the drawing's `wp:docPr/@id`); 0 until
        /// one is given (then left out). Stored as its id, `"shape:<n>"`.
        #[serde(default, skip_serializing_if = "is_zero_id", with = "crate::stored::shape_id")]
        uid: u32,
    },
    /// A field: `instr` is the field code (`PAGE`, `NUMPAGES`, `DATE \@ "M/d/yyyy"`, `TOC \o "1-3"`…);
    /// `result` the cached display text.
    Field {
        /// The field code, stored as `code`.
        #[serde(rename = "code")]
        instr: String,
        #[serde(default)]
        result: String,
        #[serde(default)]
        locked: bool,
        /// The field code's own formatting as runs over `instr`'s bytes (an `EQ` field draws
        /// its code's text in it); empty when the whole code has the field's formatting. See
        /// [`field_code_runs`].
        #[serde(rename = "codeRuns", default, skip_serializing_if = "Vec::is_empty")]
        code_runs: Vec<Run>,
        /// Fields nested in the code (`{ = { PAGE } + 1 }`): where each one's cached result
        /// stands in `instr`, and its own code, so the enclosing field can be computed again.
        #[serde(rename = "codeFields", default, skip_serializing_if = "Vec::is_empty")]
        code_fields: Vec<CodeField>,
    },
    /// The start of a field whose result is ordinary content — formatted, possibly spanning
    /// paragraphs — up to the matching [`InlineObject::FieldEnd`]. Citation managers' `ADDIN`
    /// fields (Zotero, Mendeley, EndNote) are kept this way; `instr` is the field code. See
    /// [`crate::fields`].
    FieldStart {
        /// The field code, stored as `code`.
        #[serde(rename = "code")]
        instr: String,
        #[serde(default)]
        locked: bool,
    },
    /// The end of the innermost open [`InlineObject::FieldStart`].
    FieldEnd,
    NoteRef {
        /// Footnote or endnote, stored as `note` (`kind` names the variant).
        #[serde(rename = "note")]
        kind: NoteKind,
        /// `Document::parts` id of the note's story.
        id: u32,
        /// Custom mark (empty = automatic number).
        #[serde(default)]
        custom: String,
    },
    BookmarkStart {
        name: String,
    },
    BookmarkEnd {
        name: String,
    },
    /// The start of a comment's range in the view (`Document::comments`' key). Never stored as
    /// content: a stored document keeps a comment's range in its thread's `anchor` (KitModel M23),
    /// and the view places these from it on every read.
    CommentStart {
        id: u32,
    },
    /// The end of a comment's range in the view, as [`InlineObject::CommentStart`].
    CommentEnd {
        id: u32,
    },
    /// An equation: its linear format (`x=(-b±√(b^2-4ac))/2a`, for plain text) and structure.
    /// A display equation sits on a line of its own.
    Equation {
        linear: String,
        #[serde(default)]
        display: bool,
        /// The structure; empty = parse `linear`.
        #[serde(default, skip_serializing_if = "kition_office_core::math::Math::is_empty")]
        math: kition_office_core::math::Math,
        /// The equation's number in the document, its tool id: OMML keeps no id, so it
        /// is its place among the document's equations (`Document::assign_object_ids`), the same
        /// on every read of one file; 0 until one is given. Stored as its id, `"equation:<n>"`.
        #[serde(default, skip_serializing_if = "is_zero_id", with = "crate::stored::equation_id")]
        uid: u32,
    },
    /// Something we don't model, kept for round-trip (raw XML of the source format).
    Opaque {
        format: String,
        xml: String,
        #[serde(default)]
        text: String,
    },
    /// A shape, a text box or an ink stroke (`kind`: `shape`, `textBox` or `ink`, `KitDrawing`
    /// DR3 and section 7). Its fill, line, effects and geometry are the shared stored types, named
    /// as `drawing.describe` names them; its size is `width` × `height` and its placement `float`.
    #[serde(untagged, rename_all = "camelCase")]
    Shape {
        kind: crate::drawing::DrawingKind,
        #[serde(rename = "width")]
        w: f32,
        #[serde(rename = "height")]
        h: f32,
        #[serde(default)]
        float: Float,
        /// Its text: `Document::parts` id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        story: Option<u32>,
        /// Its outline: a DrawingML preset with its adjust values, or custom paths.
        #[serde(default = "crate::drawing::rect")]
        geometry: crate::drawing::Geom,
        #[serde(default = "no_fill")]
        fill: crate::drawing::Fill,
        /// Its outline's pen.
        #[serde(default)]
        stroke: crate::drawing::Line,
        /// Shadow, glow, soft edges and the other effects.
        #[serde(default, skip_serializing_if = "crate::effects::is_none")]
        effects: crate::drawing::Effects,
        /// An ink object's stroke (one), its points in the shape's own points from its frame's
        /// top-left corner.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ink: Vec<crate::drawing::InkStroke>,
        /// The object's id in the document (Kit Harness Protocol `KitDrawing 1.0` DR2), kept in DOCX
        /// as `wp:docPr/@id`; 0 until one is given (`Document::assign_object_ids`). Stored as its
        /// id, `"shape:<n>"`.
        #[serde(default, skip_serializing_if = "is_zero_id", with = "crate::stored::shape_id")]
        uid: u32,
        /// The legacy VML drawing (`w:pict`) a text box was read from, with its text left out:
        /// saving writes it back around the text box's current text while the shape is still a
        /// text box with the fill and pen it was read with (its style rewritten when moved or
        /// resized), so the file keeps its VML; otherwise the text box is written as DrawingML.
        /// See [`crate::graphic::Embedded`].
        #[serde(skip)]
        vml: Option<std::sync::Arc<crate::graphic::Embedded>>,
        /// A connector's glued ends (`wps:cNvCnPr`: `a:stCxn`, `a:endCxn`), by the shapes' ids and
        /// their connection sites; the connector follows them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection: Option<crate::graphic::Connection>,
        /// Art text's preset text warp (`wps:bodyPr/a:prstTxWarp`, KitDrawing 1.3 DR26): its preset
        /// and adjust values; its text bends with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warp: Option<crate::drawing::Geom>,
        /// Its text frame (`wps:bodyPr` vertical alignment, margins, wrapping and autofit), when
        /// not the default (top, DrawingML's margins, wrapped, no autofit): the shared text body's
        /// frame members (`office.TextBody`); the text itself is its story's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<crate::graphic::TextFrame>,
    },
}

/// What stands in a named field that has no content, so the field keeps its place in the paragraph:
/// an object that shows and writes nothing.
pub fn empty_place() -> InlineObject {
    InlineObject::Opaque { format: "docx".into(), xml: String::new(), text: String::new() }
}

/// One member of an [`InlineObject::Group`]: a picture or shape (its own `w`, `h` and story), at
/// `x`, `y` in the group's coordinate space. Its `float` is unused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChild {
    pub x: f32,
    pub y: f32,
    /// Stored as `object`.
    #[serde(rename = "object")]
    pub obj: InlineObject,
}

/// A group's members as stored. None is a group: a .docx's groups in groups are taken apart as they are
/// read, and what draws, writes and ungroups a group goes by that, so another file with one is not opened.
fn flat_members<'de, D: serde::Deserializer<'de>>(stored: D) -> std::result::Result<Vec<GroupChild>, D::Error> {
    let members = Vec::<GroupChild>::deserialize(stored)?;
    if members.iter().any(|member| matches!(member.obj, InlineObject::Group { .. })) {
        return Err(serde::de::Error::custom("a group among a group's members"));
    }
    Ok(members)
}

/// Most members of a group: a .docx with more in one is not opened, so none is made or written.
pub const MAX_GROUP_CHILDREN: usize = 20_000;

impl InlineObject {
    /// The object's `KitDrawing` id (0 until given) when it is a drawing object: a shape, text box,
    /// or chart.
    pub fn object_uid(&self) -> Option<u32> {
        match self {
            InlineObject::Shape { uid, .. } | InlineObject::Group { uid, .. } => Some(*uid),
            InlineObject::Graphic { graphic, .. } if graphic.kind == crate::graphic::GraphicKind::Chart => Some(graphic.uid),
            _ => None,
        }
    }
    /// Gives a drawing object (see [`Self::object_uid`]) its id.
    pub fn set_object_uid(&mut self, id: u32) {
        match self {
            InlineObject::Shape { uid, .. } | InlineObject::Group { uid, .. } => *uid = id,
            InlineObject::Graphic { graphic, .. } if graphic.kind == crate::graphic::GraphicKind::Chart => std::sync::Arc::make_mut(graphic).uid = id,
            _ => {}
        }
    }
    /// The object's number in the document, its tool id, when it is numbered: a drawing
    /// object ([`Self::object_uid`]), a picture or an equation. One number space; 0 until given.
    pub fn tool_uid(&self) -> Option<u32> {
        match self {
            InlineObject::Image { uid, .. } | InlineObject::Equation { uid, .. } => Some(*uid),
            _ => self.object_uid(),
        }
    }
    /// Gives a numbered object (see [`Self::tool_uid`]) its number.
    pub fn set_tool_uid(&mut self, id: u32) {
        match self {
            InlineObject::Image { uid, .. } | InlineObject::Equation { uid, .. } => *uid = id,
            _ => self.set_object_uid(id),
        }
    }
    /// A picture, chart or diagram, shape, text box or group: something drawn with a frame, sized and wrapped.
    pub fn is_drawing(&self) -> bool {
        matches!(self, InlineObject::Image { .. } | InlineObject::Graphic { .. } | InlineObject::Shape { .. } | InlineObject::Group { .. })
    }
    /// A drawing's size and placement.
    pub fn frame(&self) -> Option<(f32, f32, &Float)> {
        match self {
            InlineObject::Image { w, h, float, .. }
            | InlineObject::Graphic { w, h, float, .. }
            | InlineObject::Shape { w, h, float, .. }
            | InlineObject::Group { w, h, float, .. } => Some((*w, *h, float)),
            _ => None,
        }
    }
    /// A drawing's placement, to change.
    pub fn float_mut(&mut self) -> Option<&mut Float> {
        match self {
            InlineObject::Image { float, .. }
            | InlineObject::Graphic { float, .. }
            | InlineObject::Shape { float, .. }
            | InlineObject::Group { float, .. } => Some(float),
            _ => None,
        }
    }
    /// Resize a drawing (a group's members scale with it; an ink stroke's points with its frame).
    pub fn set_size(&mut self, nw: f32, nh: f32) {
        if let InlineObject::Shape { w, h, ink, .. } = self {
            let (sx, sy) = (if *w > 0.0 { f64::from(nw / *w) } else { 1.0 }, if *h > 0.0 { f64::from(nh / *h) } else { 1.0 });
            if (sx, sy) != (1.0, 1.0) {
                for s in ink.iter_mut() {
                    crate::drawing::scale_ink(s, sx, sy);
                }
            }
        }
        if let InlineObject::Image { w, h, .. }
        | InlineObject::Graphic { w, h, .. }
        | InlineObject::Shape { w, h, .. }
        | InlineObject::Group { w, h, .. } = self
        {
            *w = nw;
            *h = nh;
        }
    }
    /// The text box story this object shows, if it is a text box.
    pub fn text_box(&self) -> Option<u32> {
        match self {
            InlineObject::Shape { story, .. } => *story,
            _ => None,
        }
    }
    /// The text box stories this object shows: a text box's, or its group members'.
    pub fn text_boxes(&self) -> Vec<u32> {
        match self {
            InlineObject::Shape { story: Some(id), .. } => vec![*id],
            InlineObject::Group { children, .. } => children.iter().flat_map(|c| c.obj.text_boxes()).collect(),
            _ => Vec::new(),
        }
    }
    /// The text box story slots of this object and its group members, to repoint.
    pub fn text_box_slots(&mut self) -> Vec<&mut Option<u32>> {
        match self {
            InlineObject::Shape { story, .. } => vec![story],
            InlineObject::Group { children, .. } => children
                .iter_mut()
                .filter_map(|c| match &mut c.obj {
                    InlineObject::Shape { story, .. } => Some(story),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }
    /// A group's members placed in a `w` × `h` box at (`x`, `y`): each member's rectangle
    /// (x, y, w, h) and the member. Empty for anything else.
    pub fn group_rects(&self, x: f32, y: f32, w: f32, h: f32) -> Vec<([f32; 4], &InlineObject)> {
        let InlineObject::Group { ch_w, ch_h, children, .. } = self else { return Vec::new() };
        let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
        let sx = if fin(*ch_w) > 0.0 { fin(w) / ch_w } else { 1.0 };
        let sy = if fin(*ch_h) > 0.0 { fin(h) / ch_h } else { 1.0 };
        children
            .iter()
            .filter_map(|c| {
                let (cw, chh, _) = c.obj.frame()?;
                let r = [x + fin(c.x) * sx, y + fin(c.y) * sy, (fin(cw) * sx).clamp(0.0, MAX_OBJECT), (fin(chh) * sy).clamp(0.0, MAX_OBJECT)];
                (!matches!(c.obj, InlineObject::Group { .. })).then_some((r, &c.obj))
            })
            .collect()
    }
    /// The media key of each picture the object shows: its own, and those of its members.
    pub fn pictures<'a>(&'a self, f: &mut dyn FnMut(&'a str)) {
        match self {
            InlineObject::Image { media, .. } => f(media),
            InlineObject::Graphic { graphic, .. } => {
                for item in &graphic.items {
                    if let crate::graphic::GraphicItem::Image { media, .. } = item {
                        f(media);
                    }
                }
            }
            InlineObject::Group { children, .. } => {
                for child in children {
                    child.obj.pictures(f);
                }
            }
            _ => {}
        }
    }
    /// Zero-width markers don't take part in layout.
    pub fn is_marker(&self) -> bool {
        matches!(
            self,
            InlineObject::BookmarkStart { .. }
                | InlineObject::BookmarkEnd { .. }
                | InlineObject::CommentStart { .. }
                | InlineObject::CommentEnd { .. }
                | InlineObject::FieldStart { .. }
                | InlineObject::FieldEnd
        ) || self.permission_range().is_some()
    }
    /// The end of a range some people may edit in a protected document, kept as the file had it
    /// (`w:permStart`, `w:permEnd`): whether it is the start, and its markup.
    pub fn permission_range(&self) -> Option<(bool, &str)> {
        match self {
            InlineObject::Opaque { xml, .. } if xml.starts_with("<w:permStart") => Some((true, xml)),
            InlineObject::Opaque { xml, .. } if xml.starts_with("<w:permEnd") => Some((false, xml)),
            _ => None,
        }
    }
    pub fn is_floating(&self) -> bool {
        match self {
            InlineObject::Image { float, .. }
            | InlineObject::Graphic { float, .. }
            | InlineObject::Shape { float, .. }
            | InlineObject::Group { float, .. } => float.wrap != Wrap::Inline,
            _ => false,
        }
    }
    /// The stroke of an ink object, if this is one.
    pub fn ink(&self) -> Option<&crate::drawing::InkStroke> {
        match self {
            InlineObject::Shape { kind: crate::drawing::DrawingKind::Ink, ink, .. } => ink.first(),
            _ => None,
        }
    }
    /// Whether this is a text box.
    pub fn is_text_box(&self) -> bool {
        matches!(self, InlineObject::Shape { kind: crate::drawing::DrawingKind::TextBox, .. })
    }
    /// A shape of `kind` with `geometry`, `w` × `h` points, inline, with no fill, no line and no
    /// text.
    pub fn new_shape(kind: crate::drawing::DrawingKind, geometry: crate::drawing::Geom, w: f32, h: f32) -> InlineObject {
        InlineObject::Shape {
            kind,
            w,
            h,
            float: Float::default(),
            story: None,
            geometry,
            fill: crate::drawing::Fill::None,
            stroke: crate::drawing::Line::none(),
            effects: crate::drawing::Effects::default(),
            ink: Vec::new(),
            uid: 0,
            vml: None,
            connection: None,
            warp: None,
            text: None,
        }
    }
    /// The picture `media`, `w` × `h` points, inline, uncropped and uncorrected.
    pub fn new_image(media: &str, w: f32, h: f32) -> InlineObject {
        let media = media.to_string();
        InlineObject::Image {
            media,
            w,
            h,
            alt: String::new(),
            float: Float::default(),
            crop: crate::drawing::NO_CROP,
            adjust: crate::drawing::PictureAdjust::default(),
            geometry: crate::drawing::rect(),
            stroke: crate::drawing::Line::default(),
            effects: crate::drawing::Effects::default(),
            ole: None,
            uid: 0,
        }
    }
    /// A comment's range marker ([`InlineObject::CommentStart`], [`InlineObject::CommentEnd`]).
    /// See also [`Paragraph::only_comment_markers`].
    pub fn is_comment_marker(&self) -> bool {
        matches!(self, InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. })
    }

    /// The name of the bookmark this is the start or the end of.
    pub fn bookmark(&self) -> Option<&str> {
        match self {
            InlineObject::BookmarkStart { name } | InlineObject::BookmarkEnd { name } => Some(name),
            _ => None,
        }
    }
    /// Whether this is an end of a comment's range or of a bookmark, which shows nothing and is in
    /// no run of the file.
    pub fn is_range_end(&self) -> bool {
        self.is_comment_marker() || self.bookmark().is_some()
    }
    /// Whether this is an end of a range field ([`crate::fields`]).
    pub fn is_field_end(&self) -> bool {
        matches!(self, InlineObject::FieldStart { .. } | InlineObject::FieldEnd)
    }
    /// The text this object contributes to plain-text extraction.
    pub fn plain_text(&self) -> &str {
        match self {
            InlineObject::Field { result, .. } => result,
            InlineObject::Equation { linear, .. } => linear,
            InlineObject::Opaque { text, .. } => text,
            _ => "",
        }
    }
}

/// A field nested in another field's code (see [`InlineObject::Field`]): its cached result
/// fills `instr[start..start + len]` of the enclosing field; `instr` is its own code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeField {
    pub start: usize,
    pub len: usize,
    /// Its own code, stored as `code`.
    #[serde(rename = "code")]
    pub instr: String,
}

/// A field's code runs (see [`InlineObject::Field`]) when they cover `instr` exactly, each
/// ending on a character boundary; `None` when there are none or they no longer fit the code.
pub fn field_code_runs<'a>(instr: &str, runs: &'a [Run]) -> Option<&'a [Run]> {
    if runs.is_empty() {
        return None;
    }
    let mut end = 0usize;
    for r in runs {
        end = end.checked_add(r.len)?;
        if r.len == 0 || !instr.is_char_boundary(end) {
            return None;
        }
    }
    (end == instr.len()).then_some(runs)
}

/// A paragraph.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Paragraph {
    pub text: String,
    pub runs: Vec<Run>,
    #[serde(default, skip_serializing_if = "ParaProps::is_empty")]
    pub props: ParaProps,
    /// Formatting of the paragraph mark (used when typing into an empty paragraph).
    #[serde(default, skip_serializing_if = "CharProps::is_empty")]
    pub mark: CharProps,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<InlineObject>,
    /// Set when this paragraph ends a section (OOXML keeps `w:sectPr` on the last paragraph).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Box<SectionProps>>,
    /// The content controls and custom XML elements around the paragraph, outermost first, kept
    /// to be written back (consecutive blocks with the same wrapper are inside one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrap: Vec<crate::props::Wrapper>,
    /// Original text of a multi-letter drop cap, for a fresh frame while that prefix is unchanged.
    #[serde(skip)]
    pub dropped_word: Option<Box<str>>,
    /// Change counter for caches (not part of equality).
    #[serde(skip, default = "next_rev")]
    pub rev: u64,
}

impl PartialEq for Paragraph {
    fn eq(&self, o: &Self) -> bool {
        self.text == o.text
            && self.runs == o.runs
            && self.props == o.props
            && self.mark == o.mark
            && self.objects == o.objects
            && self.section == o.section
            && self.wrap == o.wrap
    }
}

impl Default for Paragraph {
    fn default() -> Self {
        Paragraph::new()
    }
}

impl Paragraph {
    pub fn new() -> Self {
        Paragraph {
            text: String::new(),
            runs: Vec::new(),
            props: ParaProps::default(),
            mark: CharProps::default(),
            objects: Vec::new(),
            section: None,
            wrap: Vec::new(),
            dropped_word: None,
            rev: next_rev(),
        }
    }
    /// A paragraph of plain text in one run.
    pub fn with_text(text: &str, props: CharProps) -> Self {
        let mut p = Paragraph::new();
        let clean: String = text.chars().filter(|c| *c != OBJ).collect();
        if !clean.is_empty() {
            p.runs.push(Run { len: clean.len(), props: props.clone() });
        }
        p.text = clean;
        p.mark = props;
        p
    }
    pub fn styled(mut self, style: &str) -> Self {
        self.props.style = Some(style.to_string());
        self
    }
    pub fn touch(&mut self) {
        self.rev = next_rev();
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    /// The characters a position counts, with their byte offsets: all but the markers of comments'
    /// ranges, which are in the view's text and not in the document's (KitModel M23), so a
    /// position is the same before and after someone comments on the text before it.
    fn counted(&self) -> impl Iterator<Item = (usize, char)> + '_ {
        let mut k = 0usize;
        self.text.char_indices().filter(move |(_, c)| {
            if *c != OBJ {
                return true;
            }
            k += 1;
            !self.objects.get(k - 1).is_some_and(InlineObject::is_comment_marker)
        })
    }
    /// The text's length in the unit commands and readouts count positions in: Unicode scalar
    /// values, an object one, a comment's markers none.
    pub fn scalar_len(&self) -> usize {
        self.counted().count()
    }
    /// The byte offset of the position `n` characters into the text (how commands write a
    /// position), right after the `n`-th one: before the comment markers that stand there. Past the
    /// end: the text's length plus the characters beyond it, so a position past the end stays past it.
    pub fn byte_of_scalar(&self, n: usize) -> usize {
        let Some(before) = n.checked_sub(1) else { return 0 };
        match self.counted().nth(before) {
            Some((at, c)) => at + c.len_utf8(),
            None => self.text.len() + n.saturating_sub(self.scalar_len()),
        }
    }
    /// The number of characters before byte offset `off` (how readouts give a position). An offset
    /// inside a character counts that character; past the end: the length plus the bytes beyond it.
    pub fn scalar_of_byte(&self, off: usize) -> usize {
        if off >= self.text.len() {
            return self.scalar_len() + (off - self.text.len());
        }
        self.counted().take_while(|(at, _)| *at < off).count()
    }
    /// The byte offsets the comment markers standing at `off` reach from and to: `off` twice where
    /// there are none.
    fn comment_markers_around(&self, off: usize) -> (usize, usize) {
        let is_marker = |at: usize| self.object_at(at).is_some_and(InlineObject::is_comment_marker);
        let (mut from, mut to) = (off, off);
        while from > 0 && is_marker(self.prev_boundary(from)) {
            from = self.prev_boundary(from);
        }
        while to < self.text.len() && is_marker(to) {
            to = self.next_boundary(to);
        }
        (from, to)
    }
    /// Where a caret put at `off` stands among the comment markers there: after a comment that ends
    /// there, before one that starts there, so what is typed is in neither.
    pub fn caret_beside_comments(&self, off: usize) -> usize {
        let (from, to) = self.comment_markers_around(off);
        let end = |at: &usize| (from..to).contains(at) && matches!(self.object_at(*at), Some(InlineObject::CommentEnd { .. }));
        self.object_offsets().into_iter().rfind(end).map_or(from, |at| self.next_boundary(at))
    }
    /// `off` as the start of a range: after the comment markers standing there.
    pub fn after_comment_markers(&self, off: usize) -> usize {
        self.comment_markers_around(off).1
    }
    /// `off` as the end of a range: before the comment markers standing there.
    pub fn before_comment_markers(&self, off: usize) -> usize {
        self.comment_markers_around(off).0
    }
    /// `from..to`, a range's ends here, reaching over the markers beside them of the comments on its
    /// text: the starts of those that begin at `from`, the ends of those that finish at `to`. A
    /// comment that stands whole beside the range, on no text, is left there.
    pub(crate) fn with_comment_ends(&self, from: Option<usize>, to: Option<usize>) -> (Option<usize>, Option<usize>) {
        let markers = |a: usize, b: usize| {
            let within = self.object_offsets().into_iter().filter(move |at| (a..b).contains(at));
            within.filter_map(|at| match self.object_at(at) {
                Some(InlineObject::CommentStart { id }) => Some((at, *id, true)),
                Some(InlineObject::CommentEnd { id }) => Some((at, *id, false)),
                _ => None,
            })
        };
        let from = from.map(|off| {
            let beside: Vec<_> = markers(self.comment_markers_around(off).0, off).collect();
            let opens = beside.iter().find(|(_, id, start)| *start && !beside.iter().any(|(_, other, start)| other == id && !start));
            opens.map_or(off, |(at, ..)| *at)
        });
        let to = to.map(|off| {
            let beside: Vec<_> = markers(off, self.comment_markers_around(off).1).collect();
            let closes = beside.iter().rfind(|(_, id, start)| !start && !beside.iter().any(|(_, other, start)| other == id && *start));
            closes.map_or(off, |(at, ..)| self.next_boundary(*at))
        });
        (from, to)
    }
    /// Whether `from..to` (byte offsets) holds nothing but comment range markers.
    pub fn only_comment_markers(&self, from: usize, to: usize) -> bool {
        let Some(between) = self.text.get(from..to) else { return false };
        let first = self.text.get(..from).map_or(0, |t| t.matches(OBJ).count());
        between.chars().zip(first..).all(|(c, k)| c == OBJ && self.objects.get(k).is_some_and(InlineObject::is_comment_marker))
    }

    /// The paragraph as the document keeps it, without the markers the view places in it for
    /// comments (KitModel M23).
    pub fn without_comment_markers(&self) -> Paragraph {
        let mut out = self.clone();
        for at in self.object_offsets().into_iter().rev() {
            if out.object_at(at).is_some_and(InlineObject::is_comment_marker) {
                // Both offsets are in the text: nothing to report.
                let _ = out.delete(at, at + OBJ.len_utf8());
            }
        }
        out
    }

    /// The text with objects removed or replaced by their text (fields → result).
    pub fn plain_text(&self) -> String {
        let mut out = String::with_capacity(self.text.len());
        let mut k = 0;
        for c in self.text.chars() {
            if c == OBJ {
                if let Some(o) = self.objects.get(k) {
                    out.push_str(o.plain_text());
                }
                k += 1;
            } else {
                out.push(c);
            }
        }
        out
    }
    /// [`Self::plain_text`] without tracked deletions: the text as it reads with every change accepted.
    pub fn final_text(&self) -> String {
        self.text_without(&self.deleted_ranges())
    }
    /// The byte ranges of the tracked deletions.
    pub fn deleted_ranges(&self) -> Vec<std::ops::Range<usize>> {
        self.run_ranges().filter(|(_, c)| c.del.is_some()).map(|(r, _)| r).collect()
    }
    /// [`Self::plain_text`] without the text in the byte ranges `dropped` (in any order, overlapping
    /// or not).
    pub fn text_without(&self, dropped: &[std::ops::Range<usize>]) -> String {
        let mut sorted = dropped.to_vec();
        sorted.sort_unstable_by_key(|r| r.start);
        let mut next = sorted.iter().peekable();
        let mut out = String::with_capacity(self.text.len());
        let mut k = 0;
        for (i, c) in self.text.char_indices() {
            // By start: once the ranges that end by `i` are skipped, `i` is dropped if the next has begun.
            while next.next_if(|r| r.end <= i).is_some() {}
            let keep = next.peek().is_none_or(|r| r.start > i);
            if c == OBJ {
                if keep && let Some(o) = self.objects.get(k) {
                    out.push_str(o.plain_text());
                }
                k += 1;
            } else if keep {
                out.push(c);
            }
        }
        out
    }

    fn check(&self, off: usize) -> Result<()> {
        if off > self.text.len() || !self.text.is_char_boundary(off) {
            return Err(DocError::BadOffset(off));
        }
        Ok(())
    }

    /// Clamp `off` to the text and back to a char boundary.
    pub fn clamp(&self, off: usize) -> usize {
        let mut o = off.min(self.text.len());
        while o > 0 && !self.text.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    /// Index of the run containing byte `off` and the offset where that run starts. At a run
    /// boundary the earlier run wins (typing continues the formatting to the left).
    fn run_at(&self, off: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for (i, r) in self.runs.iter().enumerate() {
            let end = start + r.len;
            if off < end || (off == end && off > start) {
                return Some((i, start));
            }
            start = end;
        }
        None
    }

    /// Formatting in effect at `off` (what typing there would get): the run to the left, or the
    /// first run at offset 0, or the paragraph mark when empty.
    ///
    /// A bookmark's or a comment's end a file has beside the text has no formatting, and gives none:
    /// it is as if it were not there.
    pub fn props_at(&self, off: usize) -> &CharProps {
        let here = if off == 0 { 0 } else { self.prev_boundary(off) };
        if self.is_bare_mark(here) {
            if let Some(props) = self.props_beside(here) {
                return props;
            }
            if self.props_of_char(here).sdt.is_empty() {
                return &self.mark;
            }
        }
        if off == 0 {
            return self.runs.first().map(|r| &r.props).unwrap_or(&self.mark);
        }
        self.run_at(off).and_then(|(i, _)| self.runs.get(i)).map(|r| &r.props).unwrap_or(&self.mark)
    }

    /// The formatting text typed at `off` continues with: [`Paragraph::props_at`], except that
    /// text after a footnote or endnote reference mark doesn't take the mark's reference style
    /// (superscript).
    pub fn continuing_props(&self, off: usize) -> CharProps {
        let mut props = self.props_at(off).clone();
        let before = self.text.get(..off).and_then(|t| t.char_indices().next_back()).filter(|(_, c)| *c == OBJ).map(|(i, _)| i);
        if let Some(i) = before
            && matches!(self.object_at(i), Some(InlineObject::NoteRef { .. }))
            && matches!(props.style.as_deref(), Some("FootnoteReference" | "EndnoteReference"))
        {
            props.style = None;
        }
        // The mark of a list's field is the field's alone.
        props.style.take_if(|style| style == crate::ListField::OWN);
        // What the text there is to its phonetic guide, or an object to the markup kept with it,
        // text typed beside it is not; inside a guide's base it is.
        if !props.sdt.is_empty() {
            let inside = |id: u32| off > 0 && off < self.text.len() && self.props_of_char(off).sdt.iter().any(|w| w.id == id);
            props.sdt.retain(|w| match w.kind() {
                crate::WrapperKind::Ruby => inside(w.id),
                crate::WrapperKind::Field | crate::WrapperKind::Picture => false,
                _ => true,
            });
        }
        props
    }

    /// A paragraph without text that looks as this one: its formatting, and on its mark that of its
    /// words. A list goes on in it; a drop cap and a page break before are this paragraph's own.
    pub fn emptied(&self) -> Paragraph {
        let words = self.props_of_replaced(0..self.len()).unwrap_or_else(|| self.mark.clone());
        let mut mark = words.formatting();
        // Words that are all a link leave neither the link nor its look.
        if words.link.is_some() && mark.style.as_deref() == Some("Hyperlink") {
            mark.style = None;
        }
        let props = ParaProps {
            drop_cap: None,
            drop_cap_space: None,
            drop_cap_height: None,
            drop_cap_space_before: None,
            drop_cap_indent: None,
            drop_cap_in_margin: None,
            page_break_before: None,
            ..self.props.formatting()
        };
        Paragraph { props, mark, ..Paragraph::new() }
    }

    /// Whether what is at `off` is a bookmark's or a comment's end without any formatting, as a file
    /// has them: they stand between runs, not in one.
    fn is_bare_mark(&self, off: usize) -> bool {
        self.object_at(off).is_some_and(InlineObject::is_range_end) && self.props_of_char(off).formatting() == CharProps::default()
    }

    /// The formatting of the text nearest to the bare mark at `off` in the same controls: what is
    /// before it, or without any what is after it.
    fn props_beside(&self, off: usize) -> Option<&CharProps> {
        let controls = &self.props_of_char(off).sdt;
        let (mut before, mut object) = (None, 0);
        for (range, props) in self.run_ranges() {
            let bare = props.formatting() == CharProps::default();
            for (i, c) in self.text.get(range.clone()).unwrap_or_default().char_indices() {
                let mut mark = false;
                if c == OBJ {
                    mark = bare && self.objects.get(object).is_some_and(InlineObject::is_range_end);
                    object += 1;
                }
                if mark || props.sdt != *controls {
                    continue;
                }
                if range.start + i > off {
                    return before.or(Some(props));
                }
                before = Some(props);
            }
        }
        before
    }

    /// Formatting of the text that starts at `off`: of the character there, or when that is a
    /// bookmark's or a comment's end without any, of the text beside it.
    pub fn props_of_text(&self, off: usize) -> CharProps {
        let here = self.props_of_char(off);
        if !self.is_bare_mark(off) {
            return here.clone();
        }
        match self.props_beside(off) {
            Some(props) => props.clone(),
            None => here.cleared().overlaid(&if off == 0 { &self.mark } else { self.props_at(off) }.formatting()),
        }
    }

    /// The formatting text put in the place of `range` takes: that of the first character there
    /// that shows. Text outside a link, on the baseline and not in a symbol font goes first; a
    /// blank, deleted or hidden text and an object (a field, a note's mark, a picture, a
    /// bookmark) give theirs to nothing that replaces them. The new text stays in the link and in
    /// the controls all of `range` is in, and in no other. The letter of a drop cap gives its own only
    /// when it stands alone. `None` when nothing in `range` shows.
    pub fn props_of_replaced(&self, range: std::ops::Range<usize>) -> Option<CharProps> {
        if let Some(letter) = self.drop_cap_letter().filter(|letter| range.start < letter.end && letter.end < range.end)
            && let Some(props) = self.props_of_replaced(letter.end..range.end)
        {
            return Some(props);
        }
        const SYMBOLS: [&str; 6] = ["Symbol", "Wingdings", "Wingdings 2", "Wingdings 3", "Webdings", "Marlett"];
        let texts: Vec<(&str, &CharProps)> = self
            .run_ranges()
            .filter_map(|(run, props)| Some((self.text.get(run.start.max(range.start)..run.end.min(range.end))?, props)))
            .filter(|(text, props)| props.del.is_none() && text.contains(|c| c != OBJ))
            .collect();
        let shown =
            || texts.iter().filter(|(text, c)| c.hidden != Some(true) && text.contains(|c: char| c != OBJ && !c.is_whitespace())).map(|(_, c)| *c);
        let symbol = |c: &CharProps| c.font.as_deref().is_some_and(|font| SYMBOLS.iter().any(|s| s.eq_ignore_ascii_case(font)));
        let plain = |c: &&CharProps| c.link.is_none() && c.vert_align.is_none() && !symbol(c);
        let mut props = shown().find(plain).or_else(|| shown().next())?.clone();
        if props.link.is_some() && texts.iter().any(|(_, c)| c.link != props.link) {
            props.link = None;
            if props.style.as_deref() == Some("Hyperlink") {
                props.style = None;
            }
        }
        if props.style.as_deref() == Some("PlaceholderText") {
            props.style = None;
        }
        let around = |wrapper: &crate::Wrapper| texts.iter().all(|(_, c)| c.sdt.iter().any(|w| w.id == wrapper.id));
        let controls = props.sdt.len();
        props.sdt.retain(around);
        if props.sdt.len() < controls {
            props.control = None;
        }
        Some(props)
    }

    /// The letter a drop cap makes large: the paragraph's first character.
    pub fn drop_cap_letter(&self) -> Option<std::ops::Range<usize>> {
        self.props.drop_cap.filter(|lines| *lines > 0)?;
        let first = self.text.chars().next().filter(|c| *c != OBJ && !c.is_whitespace())?;
        Some(0..first.len_utf8())
    }

    /// What changes when `text` takes the place of `range`: the part of `range` to replace and the
    /// part of `text` to put there. The runs `range` starts and ends with stay, objects in them
    /// too, when `text` starts and ends with their words, so a label keeps its bold and only what
    /// follows it is written anew. A run whose words go on in `text` (`3` in `30 days`) changes.
    pub fn changed_by(&self, range: std::ops::Range<usize>, text: &str) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        // Characters of one word: scripts written without spaces have none.
        let joined = |at: usize| {
            let word = |c: char| c.is_alphanumeric() && u32::from(c) < 0x2E80;
            let (before, after) = text.split_at_checked(at).unwrap_or_default();
            before.chars().next_back().is_some_and(word) && after.chars().next().is_some_and(word)
        };
        let runs: Vec<(std::ops::Range<usize>, String)> = self
            .run_ranges()
            .filter_map(|(run, props)| {
                let part = run.start.max(range.start)..run.end.min(range.end);
                let words: String = self.text.get(part.clone())?.chars().filter(|c| *c != OBJ).collect();
                (props.del.is_none() && !words.is_empty()).then_some((part, words))
            })
            .collect();
        let (mut old, mut new) = (range.clone(), 0..text.len());
        let mut first = 0;
        for (part, words) in &runs {
            let to = new.start + words.len();
            if !text.get(new.clone()).is_some_and(|rest| rest.starts_with(words.as_str())) || joined(to) {
                break;
            }
            (old.start, new.start, first) = (part.end, to, first + 1);
        }
        for (part, words) in runs.get(first..).unwrap_or_default().iter().rev() {
            if !text.get(new.clone()).is_some_and(|rest| rest.ends_with(words.as_str())) || joined(new.end - words.len()) {
                break;
            }
            (old.end, new.end, first) = (part.start, new.end - words.len(), first + 1);
        }
        // Every word stays: so does what stands between them.
        if first == runs.len() && new.is_empty() && !runs.is_empty() {
            old.end = old.start;
        }
        (old, new)
    }

    /// Formatting of the character starting at `off`.
    pub fn props_of_char(&self, off: usize) -> &CharProps {
        let mut start = 0;
        for r in &self.runs {
            if off < start + r.len {
                return &r.props;
            }
            start += r.len;
        }
        &self.mark
    }

    /// Runs as (byte range, props).
    pub fn run_ranges(&self) -> impl Iterator<Item = (std::ops::Range<usize>, &CharProps)> {
        let mut s = 0;
        self.runs.iter().map(move |r| {
            let a = s;
            s += r.len;
            (a..s, &r.props)
        })
    }

    /// Number of objects in `text[..off]`.
    fn objects_before(&self, off: usize) -> usize {
        self.text.get(..off).map(|t| t.chars().filter(|c| *c == OBJ).count()).unwrap_or(0)
    }

    /// The object at byte `off` (which must hold U+FFFC).
    pub fn object_at(&self, off: usize) -> Option<&InlineObject> {
        if !self.text.get(off..)?.starts_with(OBJ) {
            return None;
        }
        self.objects.get(self.objects_before(off))
    }
    pub fn object_at_mut(&mut self, off: usize) -> Option<&mut InlineObject> {
        if !self.text.get(off..)?.starts_with(OBJ) {
            return None;
        }
        let k = self.objects_before(off);
        self.objects.get_mut(k)
    }
    /// Byte offsets of all objects, in order.
    pub fn object_offsets(&self) -> Vec<usize> {
        self.text.char_indices().filter(|(_, c)| *c == OBJ).map(|(i, _)| i).collect()
    }

    /// Insert plain text (U+FFFC is dropped) at `off` with `props`. Returns the inserted length.
    pub fn insert_text(&mut self, off: usize, s: &str, props: &CharProps) -> Result<usize> {
        self.check(off)?;
        let clean: std::borrow::Cow<str> = if s.contains(OBJ) { s.chars().filter(|c| *c != OBJ).collect::<String>().into() } else { s.into() };
        if clean.is_empty() {
            return Ok(0);
        }
        self.text.insert_str(off, &clean);
        self.insert_run(off, clean.len(), props.clone());
        self.touch();
        Ok(clean.len())
    }

    /// Insert an object at `off`.
    pub fn insert_object(&mut self, off: usize, obj: InlineObject, props: &CharProps) -> Result<()> {
        self.check(off)?;
        let k = self.objects_before(off);
        self.text.insert(off, OBJ);
        self.objects.insert(k.min(self.objects.len()), obj);
        self.insert_run(off, OBJ.len_utf8(), props.clone());
        self.touch();
        Ok(())
    }

    fn insert_run(&mut self, off: usize, len: usize, props: CharProps) {
        // Split the run at `off`, insert, merge neighbours.
        let mut start = 0;
        let mut idx = self.runs.len();
        for (i, r) in self.runs.iter().enumerate() {
            if off <= start {
                idx = i;
                break;
            }
            if off < start + r.len {
                // split
                let left = off - start;
                let right = r.len - left;
                let p = r.props.clone();
                if let Some(r) = self.runs.get_mut(i) {
                    r.len = left;
                }
                self.runs.insert(i + 1, Run { len: right, props: p });
                idx = i + 1;
                break;
            }
            start += r.len;
        }
        self.runs.insert(idx.min(self.runs.len()), Run { len, props });
        self.normalize();
    }

    /// Merge adjacent equal runs and drop empty ones.
    pub fn normalize(&mut self) {
        let mut out: Vec<Run> = Vec::with_capacity(self.runs.len());
        for r in self.runs.drain(..) {
            if r.len == 0 {
                continue;
            }
            match out.last_mut() {
                Some(l) if l.props.can_merge(&r.props) => l.len += r.len,
                _ => out.push(r),
            }
        }
        self.runs = out;
        // Repair a run list that doesn't cover the text exactly (never expected, but files lie).
        let total: usize = self.runs.iter().map(|r| r.len).sum();
        if total != self.text.len() {
            if total < self.text.len() {
                let p = self.runs.last().map(|r| r.props.clone()).unwrap_or_else(|| self.mark.clone());
                self.runs.push(Run { len: self.text.len() - total, props: p });
            } else {
                let mut keep = self.text.len();
                for r in &mut self.runs {
                    r.len = r.len.min(keep);
                    keep -= r.len;
                }
                self.runs.retain(|r| r.len > 0);
            }
        }
    }

    /// Delete `a..b` (bytes). Objects inside are removed.
    pub fn delete(&mut self, a: usize, b: usize) -> Result<()> {
        let (a, b) = (a.min(b), a.max(b));
        self.check(a)?;
        self.check(b)?;
        if a == b {
            return Ok(());
        }
        if self.runs.is_empty() || a == 0 {
            // Keep the formatting of what's deleted for the mark when emptying.
            if b == self.text.len() {
                // That is the text's: a bookmark or another object before it has none of its own,
                // and a paragraph of objects alone leaves the mark as it was.
                if let Some(first) = self.text.get(a..b).and_then(|cut| cut.char_indices().find(|(_, c)| *c != OBJ)).map(|(at, _)| a + at) {
                    // The mark's tracked insertion, deletion or change of format stays its own: the
                    // text's says nothing about the paragraph break.
                    let words = self.props_of_char(first).clone();
                    let (ins, del, fmt_change) = (self.mark.ins, self.mark.del, self.mark.fmt_change.take());
                    self.mark = CharProps { ins, del, fmt_change, ..words };
                }
                // A link or inline control ends with its last character.
                self.mark.link = None;
                self.mark.sdt.retain(|w| w.element() != "w:sdt" && !w.is_template_field());
                self.mark.control = None;
            }
        }
        let k0 = self.objects_before(a);
        let k1 = self.objects_before(b);
        if k1 > k0 && k1 <= self.objects.len() {
            self.objects.drain(k0..k1);
        }
        self.text.replace_range(a..b, "");
        let mut start = 0;
        for r in &mut self.runs {
            let (rs, re) = (start, start + r.len);
            start = re;
            let ov = re.min(b).saturating_sub(rs.max(a));
            r.len -= ov.min(r.len);
        }
        self.normalize();
        self.touch();
        Ok(())
    }

    /// Apply `f` to the formatting of `a..b`.
    pub fn format(&mut self, a: usize, b: usize, f: &dyn Fn(&mut CharProps)) -> Result<()> {
        let (a, b) = (a.min(b), a.max(b));
        self.check(a)?;
        self.check(b)?;
        if a == b {
            return Ok(());
        }
        let mut out = Vec::with_capacity(self.runs.len() + 2);
        let mut start = 0;
        for r in self.runs.drain(..) {
            let (rs, re) = (start, start + r.len);
            start = re;
            let cut = [rs, a.clamp(rs, re), b.clamp(rs, re), re];
            for w in cut.windows(2) {
                let (x, y) = (w[0], w[1]);
                if y <= x {
                    continue;
                }
                let mut p = r.props.clone();
                if x >= a && y <= b {
                    f(&mut p);
                }
                out.push(Run { len: y - x, props: p });
            }
        }
        self.runs = out;
        self.normalize();
        self.touch();
        Ok(())
    }

    /// Split at `off`: `self` keeps `..off`, the returned paragraph gets `off..` with the same
    /// paragraph properties (the section break, if any, moves to the second half).
    pub fn split_off(&mut self, off: usize) -> Result<Paragraph> {
        self.check(off)?;
        let k = self.objects_before(off);
        let tail_text = self.text.split_off(off);
        let tail_objs = if k <= self.objects.len() { self.objects.split_off(k) } else { Vec::new() };
        let mut tail_runs = Vec::new();
        let mut start = 0;
        let mut keep = Vec::new();
        for r in self.runs.drain(..) {
            let (rs, re) = (start, start + r.len);
            start = re;
            if re <= off {
                keep.push(r);
            } else if rs >= off {
                tail_runs.push(r);
            } else {
                keep.push(Run { len: off - rs, props: r.props.clone() });
                tail_runs.push(Run { len: re - off, props: r.props });
            }
        }
        self.runs = keep;
        // A paragraph mark is no link (`w:rPr` of a mark holds none; a save drops it): the
        // second part's mark continues the formatting at the split, without the link.
        let mut carry = self.continuing_props(off);
        carry.link = None;
        let mut tail = Paragraph {
            text: tail_text,
            runs: tail_runs,
            props: self.props.clone(),
            mark: if self.text.is_empty() && off == 0 { self.mark.clone() } else { carry },
            objects: tail_objs,
            section: self.section.take(),
            wrap: self.wrap.clone(),
            dropped_word: if off == 0 { self.dropped_word.take() } else { None },
            rev: next_rev(),
        };
        if tail.text.is_empty() {
            tail.mark = self.continuing_props(off);
            tail.mark.link = None;
        }
        self.normalize();
        tail.normalize();
        self.touch();
        Ok(tail)
    }

    /// Append `other`'s content (its paragraph properties are dropped; its section break kept).
    pub fn append(&mut self, other: Paragraph) {
        let Paragraph { text, runs, objects, section, .. } = other;
        self.text.push_str(&text);
        self.runs.extend(runs);
        self.objects.extend(objects);
        if section.is_some() {
            self.section = section;
        }
        self.normalize();
        self.touch();
    }

    /// Previous grapheme boundary before `off` (0 at start).
    pub fn prev_boundary(&self, off: usize) -> usize {
        use unicode_segmentation::GraphemeCursor;
        let off = self.clamp(off);
        let mut c = GraphemeCursor::new(off, self.text.len(), true);
        c.prev_boundary(&self.text, 0).ok().flatten().unwrap_or(0)
    }
    /// Next grapheme boundary after `off` (len at end).
    pub fn next_boundary(&self, off: usize) -> usize {
        use unicode_segmentation::GraphemeCursor;
        let off = self.clamp(off);
        let mut c = GraphemeCursor::new(off, self.text.len(), true);
        c.next_boundary(&self.text, 0).ok().flatten().unwrap_or(self.text.len())
    }
    /// Start of the word at or before `off` (Ctrl+Left). A stretch of Chinese (or other script
    /// written without spaces) is cut where this thread's word breaker says ([`crate::words`]).
    pub fn word_start(&self, off: usize) -> usize {
        let off = self.clamp(off);
        let Some(before) = self.text.get(..off) else { return 0 };
        let mut idx = off;
        let mut seen_word = false;
        for (i, c) in before.char_indices().rev() {
            let w = crate::bidi::is_word_char(c);
            if w {
                seen_word = true;
                idx = i;
            } else if seen_word {
                break;
            } else {
                idx = i;
            }
        }
        if !seen_word {
            return idx;
        }
        let end = self.stretch_end(idx);
        let upto = end.min(off);
        crate::words::inner_breaks(&self.text, idx, end).into_iter().rev().find(|&at| at < upto).unwrap_or(idx)
    }
    /// End of the word after `off`, including trailing spaces (Ctrl+Right); inside a
    /// stretch the word breaker cuts, the end of the word only.
    pub fn word_end(&self, off: usize) -> usize {
        let off = self.clamp(off);
        let Some(after) = self.text.get(off..) else { return self.text.len() };
        let it = after.char_indices().peekable();
        let mut end = self.text.len();
        let first_word = after.chars().next().is_some_and(|c| crate::bidi::is_word_char(c) && c != '\'');
        if first_word {
            let (a, b) = (self.stretch_start(off), self.stretch_end(off));
            if let Some(at) = crate::words::inner_breaks(&self.text, a, b).into_iter().find(|&at| at > off) {
                return at;
            }
        }
        let mut in_space = false;
        for (i, c) in it {
            let w = crate::bidi::is_word_char(c);
            if c == ' ' || c == NBSP {
                in_space = true;
                continue;
            }
            if in_space || (first_word && !w) || (!first_word && i > 0) {
                end = off + i;
                break;
            }
        }
        end
    }
    /// The word around `off` (double-click): (start, end) without trailing space; inside a
    /// stretch the word breaker cuts, the word it says `off` is in.
    pub fn word_at(&self, off: usize) -> (usize, usize) {
        let off = self.clamp(off);
        let is_w = |c: char| crate::bidi::is_word_char(c);
        let mut a = off;
        for (i, c) in self.text.get(..off).unwrap_or("").char_indices().rev() {
            if !is_w(c) {
                break;
            }
            a = i;
        }
        let mut b = off;
        for (i, c) in self.text.get(off..).unwrap_or("").char_indices() {
            if !is_w(c) {
                if i == 0 && a == off {
                    b = off + c.len_utf8();
                }
                break;
            }
            b = off + i + c.len_utf8();
        }
        if b > a && self.text.get(a..).and_then(|t| t.chars().next()).is_some_and(is_w) {
            let breaks = crate::words::inner_breaks(&self.text, a, b);
            if !breaks.is_empty() {
                // The character the press is on: the last one when it is at the stretch's end.
                let on = if off >= b { self.text.get(..b).and_then(|t| t.char_indices().next_back()).map_or(a, |(i, _)| i) } else { off };
                let start = breaks.iter().rev().find(|&&at| at <= on).copied().unwrap_or(a);
                if let Some(&stop) = breaks.iter().find(|&&at| at > on) {
                    return (start, stop);
                }
                a = start;
            }
        }
        // The trailing spaces are selected too.
        let mut e = b;
        for (i, c) in self.text.get(b..).unwrap_or("").char_indices() {
            if c != ' ' {
                break;
            }
            e = b + i + 1;
        }
        (a, e)
    }
    /// Start of the stretch of word characters holding `off` (`off` when none is before it).
    fn stretch_start(&self, off: usize) -> usize {
        let mut a = off;
        for (i, c) in self.text.get(..off).unwrap_or("").char_indices().rev() {
            if !crate::bidi::is_word_char(c) {
                break;
            }
            a = i;
        }
        a
    }
    /// End of the stretch of word characters from `off` on (`off` when none follows).
    fn stretch_end(&self, off: usize) -> usize {
        let mut b = off;
        for (i, c) in self.text.get(off..).unwrap_or("").char_indices() {
            if !crate::bidi::is_word_char(c) {
                break;
            }
            b = off + i + c.len_utf8();
        }
        b
    }
    /// Sentence around `off` (Ctrl+click): ends after `.`, `!`, `?` (and the Chinese `。`, `！`,
    /// `？`) and following spaces.
    pub fn sentence_at(&self, off: usize) -> (usize, usize) {
        let off = self.clamp(off);
        let t = &self.text;
        let mut a = 0;
        let mut prev_end = false;
        for (i, c) in t.char_indices() {
            if i >= off {
                break;
            }
            if prev_end && c != ' ' {
                a = i;
            }
            if matches!(c, '.' | '!' | '?' | '。' | '！' | '？') {
                prev_end = true;
            } else if c != ' ' {
                prev_end = false;
            }
        }
        let mut b = t.len();
        let mut ended = false;
        for (i, c) in t.get(off..).unwrap_or("").char_indices() {
            if ended && c != ' ' {
                b = off + i;
                break;
            }
            if matches!(c, '.' | '!' | '?' | '。' | '！' | '？') {
                ended = true;
            }
        }
        (a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold() -> CharProps {
        CharProps { bold: Some(true), ..Default::default() }
    }

    #[test]
    fn text_without_takes_ranges_in_any_order() {
        // Multi-byte chars at range edges, an object, and ranges unsorted, overlapping, nested and empty.
        let mut p = Paragraph::with_text("añb€c", CharProps::default());
        p.insert_object(
            3,
            InlineObject::Field { instr: "PAGE".into(), result: "7".into(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
            &CharProps::default(),
        )
        .unwrap();
        let text = p.text.clone();
        let naive = |dropped: &[std::ops::Range<usize>]| {
            let mut out = String::new();
            let mut k = 0;
            for (i, c) in text.char_indices() {
                let keep = !dropped.iter().any(|r| r.contains(&i));
                if c == OBJ {
                    if keep && let Some(o) = p.objects.get(k) {
                        out.push_str(o.plain_text());
                    }
                    k += 1;
                } else if keep {
                    out.push(c);
                }
            }
            out
        };
        let n = text.len();
        let cases: Vec<Vec<std::ops::Range<usize>>> =
            vec![vec![], vec![1..3], vec![5..n, 0..1], vec![0..4, 2..3, 3..6], vec![2..9, 1..2, 4..4, 0..n], vec![6..6, 9..n, 0..0], vec![3..n + 10]];
        for dropped in cases {
            assert_eq!(p.text_without(&dropped), naive(&dropped), "{dropped:?} of {text:?}");
        }
        assert_eq!(p.text_without(std::slice::from_ref(&(1..3))), "a7b€c");
    }

    #[test]
    fn insert_and_runs() {
        let mut p = Paragraph::with_text("Hello world", CharProps::default());
        p.insert_text(5, ",", &CharProps::default()).unwrap();
        assert_eq!(p.text, "Hello, world");
        assert_eq!(p.runs.len(), 1);
        p.insert_text(0, "Oh ", &bold()).unwrap();
        assert_eq!(p.runs.len(), 2);
        assert_eq!(p.runs[0].len, 3);
        assert!(p.insert_text(100, "x", &bold()).is_err());
    }

    /// The mark of an emptied paragraph has the formatting of its text, which a bookmark before the
    /// text has none of; a paragraph of objects alone leaves its mark as it was.
    #[test]
    fn an_emptied_paragraph_s_mark_has_its_text_s_formatting() {
        let red = CharProps { size: Some(41.0), font: Some("Georgia".into()), ..Default::default() };
        let mark = CharProps { size: Some(16.0), ..Default::default() };
        let mut p = Paragraph::with_text("Title", red.clone());
        p.mark = mark.clone();
        p.insert_object(0, InlineObject::BookmarkStart { name: "head".into() }, &CharProps::default()).unwrap();
        p.delete(0, p.len()).unwrap();
        assert_eq!((p.mark.size, p.mark.font.as_deref()), (Some(41.0), Some("Georgia")));

        let mut p = Paragraph::with_text("", mark.clone());
        p.mark = mark;
        p.insert_object(0, InlineObject::BookmarkStart { name: "head".into() }, &CharProps::default()).unwrap();
        p.delete(0, p.len()).unwrap();
        assert_eq!(p.mark.size, Some(16.0));
    }

    /// Text written beside a bookmark or a comment's end that a file has without formatting takes that
    /// of the text there, and in a control that of the control's text.
    #[test]
    fn a_bare_mark_gives_no_formatting() {
        let mark = |name: &str| InlineObject::BookmarkStart { name: name.into() };
        let red = CharProps { size: Some(41.0), ..Default::default() };
        let small = CharProps { size: Some(8.0), ..Default::default() };
        let obj = OBJ.len_utf8();
        // Before the text, between two texts, and after the text.
        let mut p = Paragraph::with_text("Title", red.clone());
        p.insert_object(0, mark("a"), &CharProps::default()).unwrap();
        assert_eq!((p.props_at(0).size, p.props_at(obj).size, p.props_of_text(0).size), (Some(41.0), Some(41.0), Some(41.0)));
        let end = p.len();
        p.insert_object(end, InlineObject::CommentEnd { id: 1 }, &CharProps::default()).unwrap();
        p.insert_text(end + obj, "note", &small).unwrap();
        assert_eq!((p.props_at(end + obj).size, p.props_of_text(end).size, p.props_at(p.len()).size), (Some(41.0), Some(41.0), Some(8.0)));
        assert_eq!(p.props_of_char(0).size, None, "the mark itself stays as it was");
        // Text without any formatting beside the mark is text.
        let mut p = Paragraph::with_text("plain", CharProps::default());
        p.insert_text(5, "red", &red).unwrap();
        p.insert_object(0, mark("a"), &CharProps::default()).unwrap();
        assert_eq!((p.props_at(obj).size, p.props_of_text(0).size), (None, None));
        // Alone in a paragraph: the paragraph mark's.
        let mut p = Paragraph::new();
        p.mark = red.clone();
        p.insert_object(0, mark("a"), &CharProps::default()).unwrap();
        assert_eq!((p.props_at(0).size, p.props_at(obj).size, p.props_of_text(0).size), (Some(41.0), Some(41.0), Some(41.0)));
        // At the start of a control: the control's text, not what is before the control.
        let inside = |c: &CharProps| CharProps { sdt: vec![crate::Wrapper::kept(7, "")], ..c.clone() };
        let mut p = Paragraph::with_text("before", small.clone());
        p.insert_object(6, mark("a"), &inside(&CharProps::default())).unwrap();
        p.insert_text(6 + obj, "in", &inside(&red)).unwrap();
        for props in [p.props_at(6 + obj).clone(), p.props_of_text(6)] {
            assert_eq!((props.size, props.sdt.len()), (Some(41.0), 1));
        }
        // A control that holds the mark alone keeps to the control, with the formatting beside it.
        p.delete(6 + obj, p.len()).unwrap();
        let props = p.props_of_text(6);
        assert_eq!((props.size, props.sdt.len()), (Some(8.0), 1));
    }

    /// Text in the place of other text looks as the first of it that shows did: never as a blank,
    /// a note's mark, a link or deleted text beside it.
    #[test]
    fn replaced_text_gives_its_formatting() {
        let sized = |size: f32| CharProps { size: Some(size), ..Default::default() };
        let of = |p: &Paragraph, range: std::ops::Range<usize>| p.props_of_replaced(range).and_then(|c| c.size);
        // Blanks before a date, a note's mark after it.
        let mut p = Paragraph::with_text("   ", sized(9.0));
        p.insert_text(3, "date", &sized(16.0)).unwrap();
        p.insert_object(7, InlineObject::BookmarkStart { name: "a".into() }, &sized(5.0)).unwrap();
        assert_eq!((of(&p, 0..p.len()), of(&p, 0..3), of(&p, 7..p.len())), (Some(16.0), None, None));
        // Text beside a link, a link alone; deleted and hidden text.
        let link = CharProps { link: Some("https://example.com".into()), ..sized(11.0) };
        let mut p = Paragraph::with_text("site", link);
        assert_eq!(of(&p, 0..4), Some(11.0));
        assert!(p.props_of_replaced(0..4).is_some_and(|c| c.link.is_some()), "in the link still");
        p.insert_text(4, " ", &sized(12.0)).unwrap();
        assert_eq!(p.props_of_replaced(0..p.len()).map(|c| (c.link, c.size)), Some((None, Some(11.0))), "more than the link");
        p.insert_text(5, "is ours", &sized(12.0)).unwrap();
        assert_eq!(of(&p, 0..p.len()), Some(12.0));
        // A box to tick in a symbol font, a raised number: not what the words look like.
        let mut p = Paragraph::with_text("o", CharProps { font: Some("Wingdings".into()), ..sized(10.0) });
        p.insert_text(1, "2", &CharProps { vert_align: Some(crate::props::VertAlign::Superscript), ..sized(9.0) }).unwrap();
        assert_eq!(of(&p, 0..p.len()), Some(10.0), "nothing else there");
        p.insert_text(2, " I agree", &sized(12.0)).unwrap();
        assert_eq!(of(&p, 0..p.len()), Some(12.0));
        // A control only a part of the text is in ends with that text.
        let held = CharProps { sdt: vec![crate::Wrapper::kept(7, "")], style: Some("PlaceholderText".into()), ..sized(15.0) };
        let mut p = Paragraph::with_text("Enter a name", held);
        let inside = p.props_of_replaced(0..5).unwrap();
        assert_eq!((inside.sdt.len(), inside.style, inside.size), (1, None, Some(15.0)));
        p.insert_text(12, " here", &sized(12.0)).unwrap();
        assert!(p.props_of_replaced(0..p.len()).unwrap().sdt.is_empty());
        let mut p = Paragraph::with_text("old", CharProps { del: Some(0), ..sized(7.0) });
        p.insert_text(3, "secret", &CharProps { hidden: Some(true), ..sized(8.0) }).unwrap();
        p.insert_text(9, "new", &sized(14.0)).unwrap();
        assert_eq!(of(&p, 0..p.len()), Some(14.0));
    }

    /// Only what changes is written: the runs at both ends whose words stay are left as they are.
    #[test]
    fn a_new_text_changes_the_runs_whose_words_change() {
        let mut p = Paragraph::with_text("Contact: ", bold());
        p.insert_text(9, "Ann Lee", &CharProps::default()).unwrap();
        p.insert_text(16, " (head)", &bold()).unwrap();
        let all = 0..p.len();
        assert_eq!(p.changed_by(all.clone(), "Contact: Bo Ray (head)"), (9..16, 9..15));
        assert_eq!(p.changed_by(all.clone(), "Contact: Bo Ray"), (9..23, 9..15));
        assert_eq!(p.changed_by(all.clone(), "Phone: 12"), (0..23, 0..9));
        assert_eq!(p.changed_by(all.clone(), "Contact: Ann Lee (head)"), (23..23, 23..23));
        assert_eq!(p.changed_by(all.clone(), ""), (0..23, 0..0));
        // Written over a part of it.
        assert_eq!(p.changed_by(9..23, "Bo (head)"), (9..16, 0..2));
        // A number that goes on is another number; in Chinese every character is a word.
        let mut p = Paragraph::with_text("3", bold());
        p.insert_text(1, " on track", &CharProps::default()).unwrap();
        assert_eq!(p.changed_by(0..10, "30 done"), (0..10, 0..7));
        assert_eq!(p.changed_by(0..10, "3 done"), (1..10, 1..6));
        let mut p = Paragraph::with_text("\u{59D3}\u{540D}", bold());
        p.insert_text(6, "\u{738B}", &CharProps::default()).unwrap();
        assert_eq!(p.changed_by(0..9, "\u{59D3}\u{540D}\u{674E}"), (6..9, 6..9));
        // An object among words that stay stays with them; words that stay whole change nothing.
        let mut p = Paragraph::with_text("A", CharProps::default());
        p.insert_object(1, InlineObject::BookmarkStart { name: "a".into() }, &CharProps::default()).unwrap();
        p.insert_text(p.len(), "B", &CharProps::default()).unwrap();
        p.insert_object(p.len(), InlineObject::BookmarkEnd { name: "a".into() }, &bold()).unwrap();
        assert!(p.changed_by(0..p.len(), "AB").0.is_empty());
    }

    #[test]
    fn insert_rejects_mid_char() {
        let mut p = Paragraph::with_text("é", CharProps::default());
        assert!(p.insert_text(1, "x", &bold()).is_err());
    }

    #[test]
    fn format_splits_runs() {
        let mut p = Paragraph::with_text("abcdef", CharProps::default());
        p.format(2, 4, &|c| c.bold = Some(true)).unwrap();
        assert_eq!(p.runs.iter().map(|r| r.len).collect::<Vec<_>>(), vec![2, 2, 2]);
        assert_eq!(p.props_of_char(2).bold, Some(true));
        p.format(0, 6, &|c| c.bold = Some(true)).unwrap();
        assert_eq!(p.runs.len(), 1);
    }

    #[test]
    fn delete_merges() {
        let mut p = Paragraph::with_text("abcdef", CharProps::default());
        p.format(2, 4, &|c| c.bold = Some(true)).unwrap();
        p.delete(2, 4).unwrap();
        assert_eq!(p.text, "abef");
        assert_eq!(p.runs.len(), 1);
        p.delete(0, 4).unwrap();
        assert!(p.runs.is_empty());
    }

    #[test]
    fn objects_track_text() {
        let mut p = Paragraph::with_text("ab", CharProps::default());
        p.insert_object(
            1,
            InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
            &CharProps::default(),
        )
        .unwrap();
        p.insert_object(0, InlineObject::BookmarkStart { name: "x".into() }, &CharProps::default()).unwrap();
        assert_eq!(p.objects.len(), 2);
        assert!(matches!(p.object_at(0), Some(InlineObject::BookmarkStart { .. })));
        let off = p.object_offsets()[1];
        assert!(matches!(p.object_at(off), Some(InlineObject::Field { .. })));
        assert_eq!(p.plain_text(), "a1b");
        p.delete(0, 3).unwrap();
        assert_eq!(p.objects.len(), 1);
        let tail = p.split_off(p.object_offsets()[0]).unwrap();
        assert!(p.objects.is_empty());
        assert_eq!(tail.objects.len(), 1);
    }

    #[test]
    fn split_and_append() {
        let mut p = Paragraph::with_text("Hello world", bold());
        let t = p.split_off(5).unwrap();
        assert_eq!(p.text, "Hello");
        assert_eq!(t.text, " world");
        assert_eq!(t.runs[0].props.bold, Some(true));
        p.append(t);
        assert_eq!(p.text, "Hello world");
        assert_eq!(p.runs.len(), 1);
        let t = p.split_off(p.len()).unwrap();
        assert!(t.is_empty());
        assert_eq!(t.mark.bold, Some(true));
    }

    #[test]
    fn words() {
        let p = Paragraph::with_text("The quick  brown fox.", CharProps::default());
        assert_eq!(p.word_end(0), 4);
        assert_eq!(p.word_end(4), 11);
        assert_eq!(p.word_start(10), 4);
        assert_eq!(p.word_start(11), 4);
        assert_eq!(p.word_at(5), (4, 11));
        assert_eq!(p.sentence_at(3), (0, 21));
        assert_eq!(p.next_boundary(0), 1);
        assert_eq!(p.prev_boundary(0), 0);
    }

    proptest::proptest! {
        #[test]
        fn edits_keep_runs_consistent(ops in proptest::collection::vec((0u8..4, 0usize..40, 0usize..40, "[a-zé ]{0,5}"), 0..40)) {
            let mut p = Paragraph::with_text("seed text", CharProps::default());
            for (k, a, b, s) in ops {
                let a = p.clamp(a);
                let b = p.clamp(b);
                let _ = match k {
                    0 => p.insert_text(a, &s, &bold()).map(|_| ()),
                    1 => p.delete(a, b),
                    2 => p.format(a, b, &|c| c.italic = Some(true)),
                    _ => p.split_off(a).map(|t| p.append(t)),
                };
                let total: usize = p.runs.iter().map(|r| r.len).sum();
                proptest::prop_assert_eq!(total, p.text.len());
                proptest::prop_assert!(p.runs.iter().all(|r| r.len > 0));
                proptest::prop_assert_eq!(p.text.matches(OBJ).count(), p.objects.len());
            }
        }
    }
}
