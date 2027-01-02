//! Kition Doc layout: turns a [`Document`] into pages.
//!
//! - [`para`]: one paragraph → lines (shaping, first-fit line breaking, tabs, list labels,
//!   alignment). Results are memoised per paragraph revision in a [`LayoutCache`].
//! - [`layout`]: sections → pages and columns; tables; keep/widow rules; page breaks; headers
//!   and footers; page-number fields.
//! - [`display`]: a page → draw items (glyph runs, rules, fills, images) for the renderers.
//! - [`hit`]: point ↔ position, caret geometry, line navigation, selection rectangles.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod auto_spacing;
mod borders;
mod camera;
mod compression;
pub mod display;
mod emphasis;
mod eq_field;
pub mod fields;
mod fit_text;
mod fonts_needed;
pub mod gridlines;
pub mod hit;
mod inline_groups;
mod kept_beside;
pub mod kinsoku;
mod letters;
mod lookahead;
pub mod math;
mod merged;
mod note_numbers;
pub mod para;
mod pen;
mod shown;
mod spacing_units;
mod table;
mod two_lines;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kition_doc_doc::graphic::{TextFrame, VerticalAlign};
use kition_doc_doc::numbering::{Counters, Level};
use kition_doc_doc::para::{Anchor, Float, FloatAlign, InlineObject, MAX_OBJECT, Wrap};
use kition_doc_doc::props::{Border, CharProps, LineSpacing, Rgb, TableFloat, TextDirection};
use kition_doc_doc::section::{BordersFrom, CharGrid, DocumentGrid, SectionProps, SectionStart};
use kition_doc_doc::{Block, Blocks, Document, Paragraph, Path, StoryRef};
use kition_doc_geom::{Point, Rect, Spin};
use note_numbers::{NotePages, footnote_pages, note_numbers};

pub use fields::FieldCtx;
pub use fonts_needed::want_fonts;
pub use hit::{TableZone, VisualStep};
pub use para::{LineEnd, ParaLayout};
pub use shown::{Overflow, Shown};
pub use table::{autofit_widths, measure_table_columns, object_room};

/// How the document is viewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    #[default]
    Print,
    /// One page as wide as the window, no page breaks.
    Web,
    /// Draft/Outline: like web, page breaks shown as rules.
    Draft,
}

#[derive(Clone, Debug, Default)]
pub struct LayoutOptions {
    pub view: ViewMode,
    /// Width of the window in Web/Draft views, points.
    pub web_width: f32,
    pub show_hidden: bool,
    /// Final text ("No Markup"): tracked deletions take no space and draw nothing.
    pub hide_deleted: bool,
    /// Check spelling and grammar (squiggles).
    pub proofing: bool,
}

/// Something placed on a page (page coordinates, points, y down).
#[derive(Clone, Debug)]
pub enum Placed {
    /// Lines `l0..l1` of a paragraph; `y` is the top of line `l0`; `x` the column's left edge.
    /// Turned lines (a table cell's text direction) run as `turn` says from the page point
    /// (`x`, `y`): see [`turn_point`].
    Lines {
        story: StoryRef,
        path: Path,
        para: Arc<ParaLayout>,
        l0: usize,
        l1: usize,
        x: f32,
        y: f32,
        turn: TextDirection,
    },
    Fill {
        rect: Rect,
        color: Rgb,
    },
    Rule {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        border: Border,
    },
    /// A picture in `rect`, turned about the rect's centre by `spin` (as are shapes and charts).
    Image {
        rect: Rect,
        media: String,
        crop: kition_doc_doc::drawing::Crop,
        /// Its corrections and opacity.
        adjust: kition_doc_doc::drawing::PictureAdjust,
        /// The outline it is cut to.
        geometry: kition_doc_doc::drawing::Geom,
        /// Its line and effects.
        stroke: kition_doc_doc::drawing::Line,
        effects: kition_doc_doc::drawing::Effects,
        story: StoryRef,
        path: Path,
        off: usize,
        spin: Spin,
    },
    /// A shape, text box or ink stroke in `rect`, turned about the rect's centre by `spin`: its
    /// stored geometry, fill, line, effects and ink, resolved where they are drawn.
    Shape {
        rect: Rect,
        kind: kition_doc_doc::drawing::DrawingKind,
        geometry: kition_doc_doc::drawing::Geom,
        fill: kition_doc_doc::drawing::Fill,
        stroke: kition_doc_doc::drawing::Line,
        effects: kition_doc_doc::drawing::Effects,
        ink: Vec<kition_doc_doc::drawing::InkStroke>,
        spin: Spin,
    },
    /// A floating chart or diagram, drawn from its items inside `rect`. The object is the U+FFFC at
    /// byte `off` of paragraph `path` (its alt text).
    Graphic {
        rect: Rect,
        graphic: Arc<kition_doc_doc::graphic::Graphic>,
        story: StoryRef,
        path: Path,
        off: usize,
        spin: Spin,
    },
    /// A table cell's area (for hit testing and cell selection).
    Cell {
        rect: Rect,
        table: Path,
        row: usize,
        cell: usize,
        story: StoryRef,
    },
    /// The area of a picture, shape or text box, for hit testing, selection handles and dragging
    /// (drawn by `Image`/`Shape`/`Lines`). The object is the U+FFFC at byte `off` of paragraph
    /// `path` in `story`. `rect` is its unrotated frame; `spin` turns it about the centre.
    Object {
        rect: Rect,
        spin: Spin,
        story: StoryRef,
        path: Path,
        off: usize,
        /// The text box story it shows (`Document::parts` id).
        text_box: Option<u32>,
        wrap: Wrap,
        /// Its paragraph's column left and top: where offsets relative to the column and the
        /// paragraph (`Anchor::Column` / `Anchor::Paragraph`) start.
        origin: kition_doc_geom::Point,
    },
    /// The next `items` placed items, the text of text box `text_box`, are drawn turned with the
    /// box: `spin` takes them about the centre of its frame `rect`. They are laid out as in the box
    /// before it is turned.
    Spun {
        rect: Rect,
        spin: Spin,
        text_box: u32,
        items: usize,
    },
    /// Art text (KitDrawing 1.3 DR26): the next `items` placed items, a text box's text inside
    /// its margins `rect`, are drawn bent by the preset text warp `warp`, turned with the shape
    /// by `spin` about `rect`'s centre. Hit testing and the caret use the items as laid out.
    Warp {
        rect: Rect,
        warp: kition_doc_doc::drawing::Geom,
        items: usize,
        spin: kition_doc_geom::Spin,
        /// The room its lines have above and below their letters is in the box too; without it the
        /// letters themselves reach its top and bottom.
        lines: bool,
    },
    /// A group printed as one picture (one of its members has a blurred shadow, a glow or soft
    /// edges): the next `items` placed items, its text boxes' text inside the group's frame
    /// `rect`, are drawn as ink (their letters' outlines), not text. Hit testing and the caret use
    /// the items as laid out.
    Flat {
        rect: Rect,
        items: usize,
    },
    /// The next `items` placed items (a text box's text) are drawn clipped to `rect`, the box: a
    /// line that starts inside it and runs past its edge is cut off there.
    Clip {
        rect: Rect,
        items: usize,
    },
    /// The next `items` placed items are one object in a table cell, with its text: where the cell's row goes
    /// on on another page they stay together, on the page that has all of `rect`, or its line. Only in the rows
    /// of a table that is being laid out: a page's items are without it.
    Whole {
        rect: Rect,
        items: usize,
    },
}

/// `items` without the marks of the objects in table cells, which a page does not need.
fn unmarked(items: impl IntoIterator<Item = Placed>) -> impl Iterator<Item = Placed> {
    items.into_iter().filter(|it| !matches!(it, Placed::Whole { .. }))
}

impl Placed {
    /// How many of the items after it are in it.
    pub(crate) fn inside(&self) -> usize {
        match self {
            Placed::Warp { items, .. }
            | Placed::Flat { items, .. }
            | Placed::Spun { items, .. }
            | Placed::Clip { items, .. }
            | Placed::Whole { items, .. } => *items,
            _ => 0,
        }
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Placed::Lines { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Placed::Fill { rect, .. }
            | Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Cell { rect, .. }
            | Placed::Warp { rect, .. }
            | Placed::Flat { rect, .. }
            | Placed::Spun { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Whole { rect, .. } => {
                rect.x += dx;
                rect.y += dy;
            }
            Placed::Object { rect, origin, .. } => {
                rect.x += dx;
                rect.y += dy;
                origin.x += dx;
                origin.y += dy;
            }
            Placed::Rule { x0, y0, x1, y1, .. } => {
                *x0 += dx;
                *x1 += dx;
                *y0 += dy;
                *y1 += dy;
            }
        }
    }

    /// The page area of turned lines (`None` for anything else).
    pub fn turned_bounds(&self) -> Option<Rect> {
        let Placed::Lines { para, l0, l1, x, y, turn, .. } = self else { return None };
        if !turn.is_turned() {
            return None;
        }
        let first = para.lines.get(*l0)?;
        let last = para.lines.get(l1.checked_sub(1)?)?;
        let len = para.lines.get(*l0..*l1).unwrap_or(&[]).iter().map(|l| l.right).fold(0.0f32, f32::max);
        Some(turn_rect(*turn, *x, *y, Rect::new(0.0, 0.0, len, last.top + last.height - first.top)))
    }

    /// Move an item laid out in a turned frame (a table cell's text running `turn`) onto the
    /// page, the frame's origin landing on page point (`x`, `y`).
    fn turn(&mut self, turn: TextDirection, x: f32, y: f32) {
        if !turn.is_turned() {
            self.translate(x, y);
            return;
        }
        match self {
            Placed::Lines { x: lx, y: ly, turn: t, .. } => {
                (*lx, *ly) = turn_point(turn, x, y, *lx, *ly);
                // Turned text inside turned text keeps its own direction (no 180° text).
                if !t.is_turned() {
                    *t = turn;
                }
            }
            Placed::Fill { rect, .. }
            | Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Cell { rect, .. }
            | Placed::Warp { rect, .. }
            | Placed::Flat { rect, .. }
            | Placed::Spun { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Whole { rect, .. } => {
                *rect = turn_rect(turn, x, y, *rect);
            }
            Placed::Object { rect, origin, .. } => {
                *rect = turn_rect(turn, x, y, *rect);
                (origin.x, origin.y) = turn_point(turn, x, y, origin.x, origin.y);
            }
            Placed::Rule { x0, y0, x1, y1, .. } => {
                (*x0, *y0) = turn_point(turn, x, y, *x0, *y0);
                (*x1, *y1) = turn_point(turn, x, y, *x1, *y1);
            }
        }
    }
}

/// Where point (`u`, `v`) of a frame turned `turn` lands on the page, the frame's origin being
/// page point (`x`, `y`): `u` runs along the lines, `v` across them (down for horizontal text).
pub fn turn_point(turn: TextDirection, x: f32, y: f32, u: f32, v: f32) -> (f32, f32) {
    match turn {
        TextDirection::Horizontal => (x + u, y + v),
        TextDirection::Down => (x - v, y + u),
        TextDirection::Up => (x + v, y - u),
    }
}

/// The inverse of [`turn_point`]: the frame point at page point (`px`, `py`).
pub fn unturn_point(turn: TextDirection, x: f32, y: f32, px: f32, py: f32) -> (f32, f32) {
    match turn {
        TextDirection::Horizontal => (px - x, py - y),
        TextDirection::Down => (py - y, x - px),
        TextDirection::Up => (y - py, px - x),
    }
}

/// The page rectangle a frame rectangle covers (see [`turn_point`]).
pub fn turn_rect(turn: TextDirection, x: f32, y: f32, r: Rect) -> Rect {
    match turn {
        TextDirection::Horizontal => Rect::new(x + r.x, y + r.y, r.w, r.h),
        TextDirection::Down => Rect::new(x - r.y - r.h, y + r.x, r.h, r.w),
        TextDirection::Up => Rect::new(x + r.y, y - r.x - r.w, r.h, r.w),
    }
}

/// One laid-out page.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    /// Index into `Document::sections()`.
    pub section: usize,
    /// Page number as displayed (after section restarts).
    pub number: u32,
    pub items: Vec<Placed>,
    /// Header / footer items (drawn dimmed while editing the body).
    pub header: Vec<Placed>,
    pub footer: Vec<Placed>,
    /// The body text area (margins).
    pub body: Rect,
    pub header_story: Option<u32>,
    pub footer_story: Option<u32>,
    /// Top-level body block index at the start of the page.
    pub first_block: usize,
    /// A blank page inserted so a section starts on an even or odd page: it shows no header or
    /// footer.
    pub blank: bool,
}

/// The whole layout.
#[derive(Clone, Debug, Default)]
pub struct DocLayout {
    pub pages: Vec<Page>,
    /// Index: (story, paragraph path) → (page, item index) of each placed piece, in order.
    pub index: HashMap<(StoryRef, Path), Vec<(usize, usize)>>,
    /// Layout time, milliseconds.
    pub ms: f64,
    /// Text box stories laid out (each time a box's text was).
    pub text_boxes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    rev: u64,
    width: u32,
    label: Option<String>,
    page: Option<(u32, u32, u32, u32)>,
    table: u64,
    notes: u64,
    excl: u64,
    eq: u32,
    grid: u32,
    chars: Option<(bool, u32)>,
    vertical: bool,
    upright: para::Upright,
    held: para::Held,
    widths: Vec<(usize, u32)>,
    fitted: Vec<(usize, u32, u32)>,
    margins: Option<(u32, u32)>,
    gone: bool,
}

/// Memoised paragraph layouts.
#[derive(Default)]
pub struct LayoutCache {
    paras: HashMap<Key, Arc<ParaLayout>>,
    env: u64,
    /// The font database's revision when the last layout ended ([`layout`]).
    fonts: u64,
    used: HashSet<Key>,
    pub hits: u64,
    pub misses: u64,
    /// The keep-with-next lookahead's own paragraph layouts ([`lookahead::height`]: laid out
    /// without proofing marks), kept from one layout to the next as `paras` is, with its own
    /// environment. Without it a heading's next paragraph was shaped again at every layout.
    peek: Option<Box<LayoutCache>>,
}

impl LayoutCache {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.paras.len()
    }
    pub fn is_empty(&self) -> bool {
        self.paras.is_empty()
    }
    pub fn clear(&mut self) {
        self.paras.clear();
        self.peek = None;
    }
    /// Drops the paragraph layouts this pass did not use, once the cache grew large.
    fn evict(&mut self) {
        if self.paras.len() > 4 * self.used.len().max(1024) {
            let used = std::mem::take(&mut self.used);
            self.paras.retain(|k, _| used.contains(k));
            self.used = used;
        }
    }
}

fn hash_of<T: Hash>(t: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn env_hash(doc: &Document, opts: &LayoutOptions) -> u64 {
    let s = serde_json::to_string(&(
        &doc.styles,
        &doc.numbering,
        doc.settings.default_tab,
        &doc.settings.footnote_format,
        &doc.settings.char_spacing,
        &doc.settings.font_charsets,
        spacing_units::fixed_auto_spacing(doc),
        para::balanced_widths(doc),
        doc.kerns_punctuation(),
        doc.settings.compat_mode,
        &doc.settings.compat_flags,
    ))
    .unwrap_or_default();
    hash_of(&(s, opts.show_hidden, opts.hide_deleted, opts.proofing, kition_doc_proof::user_dictionary().len(), doc.settings.auto_hyphenation))
}

fn has_page_fields(p: &Paragraph) -> bool {
    p.objects.iter().any(|o| match o {
        InlineObject::Field { instr, code_fields, .. } => {
            let page_field = |instr: &str| matches!(fields::field_name(instr).as_str(), "PAGE" | "NUMPAGES" | "SECTIONPAGES" | "SECTION");
            page_field(instr) || (instr.trim_start().starts_with('=') && code_fields.iter().any(|f| page_field(&f.instr)))
        }
        _ => false,
    })
}

/// Walk state while paginating.
struct Ctx<'a> {
    doc: &'a Document,
    cache: &'a mut LayoutCache,
    opts: &'a LayoutOptions,
    counters: Counters,
    fields: FieldCtx,
    notes_hash: u64,
    numbers: HashMap<u32, Arc<ParaLayout>>,
    /// Automatic equation numbers so far.
    eq_count: u32,
    grid_pitch: Option<f32>,
    /// The section's character grid (`w:docGrid` `linesAndChars`, `snapToChars`).
    char_grid: Option<CharGrid>,
    /// The section's document grid with the default paragraph style's size and character spacing,
    /// which set the width of the body's lines ([`Ctx::line_width`]).
    cells: Option<(DocumentGrid, f32, f32)>,
    /// The section's text runs top to bottom (see `turned_frame`).
    vertical: bool,
    /// The paper left and right of the column the body's paragraph is laid out in.
    margins: Option<(f32, f32)>,
    /// The paragraph being laid out shows nothing and takes no room ([`Ctx::hides`]).
    gone: bool,
    /// Which characters stand upright in the text being laid out, where it runs top to bottom.
    upright: para::Upright,
    /// Kerned text sets neighbouring full-width marks closer ([`Document::kerns_punctuation`]).
    kern_marks: bool,
    /// What holds the text being laid out.
    held: para::Held,
    /// Bounds laying out text boxes inside text boxes, for the whole layout.
    boxes: kition_doc_doc::BoxBudget,
    table_starts: HashMap<usize, lookahead::TableStart>,
}

impl Ctx<'_> {
    /// The width of the lines of the body's paragraph `p` in a column `width` wide: whole cells of
    /// the section's character grid, unless its right indent doesn't follow the grid. Table cells,
    /// text boxes, notes, headers and footers keep their own width.
    fn line_width(&self, p: &Paragraph, width: f32) -> f32 {
        match &self.cells {
            Some((grid, size, spacing)) if self.doc.styles.resolve_para(&p.props).adjust_right_ind => grid.line_width(width, *size, *spacing),
            _ => width,
        }
    }

    /// A laid-out line number (cached).
    fn number_para(&mut self, n: u32) -> Arc<ParaLayout> {
        if let Some(p) = self.numbers.get(&n) {
            return p.clone();
        }
        // In the "Line Number" character style when the document has one, otherwise in the
        // document's default text formatting, in the text's colour.
        let style = self.doc.styles.find("line number").filter(|s| s.kind == kition_doc_doc::StyleKind::Character).map(|s| s.id.clone());
        let mut p = Paragraph::with_text(&n.to_string(), CharProps { style, ..Default::default() });
        p.props.space_after = Some(0.0);
        p.props.space_before = Some(0.0);
        let env = para::ParaEnv {
            doc: self.doc,
            width: 60.0,
            margins: (0.0, 0.0),
            label: None,
            fields: &self.fields,
            show_hidden: false,
            hide_deleted: false,
            table: None,
            proofing: false,
            exclusions: &[],
            eq_number: 0,
            grid_pitch: None,
            char_grid: None,
            vertical: false,
            upright: para::Upright::default(),
            kern_marks: false,
            held: para::Held::Page,
            widths: &[],
            fitted: &[],
        };
        let mut pl = para::layout_para(&p, &env);
        // No document paragraph holds the number: its clusters name the text they draw.
        pl.shown = pl
            .clusters
            .iter()
            .enumerate()
            .filter_map(|(i, c)| p.text.get(c.start..c.end).map(|t| (i, t.to_string(), vec![std::ops::Range { start: 0, end: t.len() }])))
            .collect();
        let pl = Arc::new(pl);
        self.numbers.insert(n, pl.clone());
        pl
    }

    /// The list label of `p`, advancing the list counters: call it once per paragraph, in
    /// document order (only for paragraphs that will show).
    fn next_label(&mut self, p: &Paragraph) -> Option<(String, Level)> {
        let n = p.props.numbering.or_else(|| self.doc.styles.resolve_para(&p.props).numbering).filter(|n| n.num != 0)?;
        self.counters.next_label(&self.doc.numbering, n.num, n.level)
    }

    /// Lay out `p` with its already counted `label`, so laying a paragraph out again (around
    /// floating objects, or after it moved) doesn't advance the list counters twice.
    fn para_labelled(
        &mut self,
        p: &Paragraph,
        width: f32,
        table: Option<&para::CellText>,
        exclusions: &[para::Exclusion],
        label: Option<(String, Level)>,
    ) -> Arc<ParaLayout> {
        self.para_of_widths(p, width, table, exclusions, label, &[])
    }

    /// [`Ctx::para_labelled`], the lines from each of `widths` on as wide as it says (a paragraph that
    /// goes on in columns of other widths).
    fn para_of_widths(
        &mut self,
        p: &Paragraph,
        width: f32,
        table: Option<&para::CellText>,
        exclusions: &[para::Exclusion],
        label: Option<(String, Level)>,
        widths: &[(usize, f32)],
    ) -> Arc<ParaLayout> {
        let page = if has_page_fields(p) { Some(self.fields.page_key()) } else { None };
        // Automatic equation numbers count through the document.
        let eq_here: u32 = p
            .objects
            .iter()
            .map(|o| match o {
                InlineObject::Equation { math, display, .. } => kition_office_core::math::layout::auto_numbers(math, *display),
                _ => 0,
            })
            .sum();
        let eq_number = self.eq_count;
        self.eq_count = self.eq_count.saturating_add(eq_here);
        let fitted = self.fitted_boxes(p);
        // Only a drop cap in the margin reaches out of the column.
        let margins = self.margins.filter(|_| p.props.drop_cap_in_margin == Some(true));
        let key = Key {
            rev: p.rev,
            width: width.to_bits(),
            label: label.as_ref().map(|(t, l)| format!("{t}|{}|{}|{:?}|{:?}|{:?}|{:?}", l.indent, l.hanging, l.suffix, l.align, l.tab, l.chr)),
            page,
            table: table.map(|t| hash_of(&format!("{t:?}"))).unwrap_or(0),
            notes: if p.objects.iter().any(|o| matches!(o, InlineObject::NoteRef { .. })) { self.notes_hash } else { 0 },
            excl: if exclusions.is_empty() { 0 } else { hash_of(&format!("{exclusions:?}")) },
            eq: if eq_here > 0 { eq_number } else { 0 },
            grid: self.grid_pitch.unwrap_or(0.0).to_bits(),
            chars: self.char_grid.map(|grid| match grid {
                CharGrid::Cells(pitch) => (true, pitch.to_bits()),
                CharGrid::Added(space) => (false, space.to_bits()),
            }),
            vertical: self.vertical,
            upright: self.upright,
            held: self.held,
            widths: widths.iter().map(|(line, w)| (*line, w.to_bits())).collect(),
            fitted: fitted.iter().map(|(k, w, h)| (*k, w.to_bits(), h.to_bits())).collect(),
            margins: margins.map(|(left, right)| (left.to_bits(), right.to_bits())),
            gone: self.gone,
        };
        let margins = margins.unwrap_or_default();
        self.cache.used.insert(key.clone());
        if let Some(pl) = self.cache.paras.get(&key) {
            self.cache.hits += 1;
            return pl.clone();
        }
        self.cache.misses += 1;
        let env = para::ParaEnv {
            doc: self.doc,
            width,
            margins,
            label,
            fields: &self.fields,
            show_hidden: self.opts.show_hidden,
            hide_deleted: self.opts.hide_deleted,
            table,
            proofing: self.opts.proofing,
            exclusions,
            eq_number,
            grid_pitch: self.grid_pitch,
            char_grid: self.char_grid,
            vertical: self.vertical,
            upright: self.upright,
            kern_marks: self.kern_marks,
            held: self.held,
            widths,
            fitted: &fitted,
        };
        let mut pl = para::layout_para(p, &env);
        if self.gone {
            pl.take_no_room();
        }
        let pl = Arc::new(pl);
        self.cache.paras.insert(key, pl.clone());
        pl
    }
}

/// Whether `p`, the last paragraph of a cell, is there only because a cell ends with one: empty, after a
/// table in the cell's text. It takes no room, whatever its spacing and size.
fn only_closes_cell(p: &Paragraph, above: Option<&Block>) -> bool {
    matches!(above, Some(Block::Table(table)) if table.props.float.is_none())
        && p.text.chars().all(|c| c == kition_doc_doc::para::OBJ)
        && p.objects.iter().all(InlineObject::is_marker)
}

impl Ctx<'_> {
    /// Whether paragraph `p`, before `next`, shows nothing and takes no room: its mark and all of its
    /// text are hidden, so the paragraph after it starts where it would. Before a table, or as the
    /// last one of its text, it keeps its line, and so does one that ends a section or has a number.
    fn hides(&self, p: &Paragraph, next: Option<&Block>, table: Option<&para::CellText>) -> bool {
        if self.opts.show_hidden || p.section.is_some() || !matches!(next, Some(Block::Para(_))) {
            return false;
        }
        let (style, table_chr) = (p.props.style.as_deref(), table.map(|t| &t.chr));
        let hidden = |props: &CharProps| self.doc.styles.resolve_char_in(style, table_chr, props).hidden;
        if !hidden(&p.mark) || self.doc.styles.resolve_para_in(&p.props, table.map(|t| &t.para)).numbering.is_some() {
            return false;
        }
        let mut objects = p.objects.iter();
        p.run_ranges().all(|(range, props)| {
            let text = p.text.get(range).unwrap_or("");
            let markers = objects.by_ref().take(text.matches(kition_doc_doc::para::OBJ).count()).filter(|object| !object.is_marker()).count() == 0;
            hidden(props) || (markers && text.chars().all(|c| c == kition_doc_doc::para::OBJ))
        })
    }

    /// The text boxes in the lines of `p` that take their text's size ([`para::ParaEnv::fitted`]).
    fn fitted_boxes(&mut self, p: &Paragraph) -> Vec<(usize, f32, f32)> {
        let mut out = Vec::new();
        for (k, o) in p.objects.iter().enumerate() {
            if let Some((w, h, _)) = o.frame().filter(|(_, _, float)| float.wrap == Wrap::Inline) {
                let size = placed_size(self, o, w, h, 0);
                if size != (w, h) {
                    out.push((k, size.0, size.1));
                }
            }
        }
        out
    }
}

/// Which of `p`'s objects (by index) the layout leaves out ([`para::left_out`]): anchored in hidden
/// text unless `show_hidden`, or in a tracked deletion with `hide_deleted`. `table_chr` is the
/// cell's table-style character formatting ([`para::CellText::chr`]), resolved as the paragraph is
/// laid out with (`StyleSheet::resolve_char_in`).
fn left_out_objects(doc: &Document, p: &Paragraph, table_chr: Option<&CharProps>, show_hidden: bool, hide_deleted: bool) -> impl Fn(usize) -> bool {
    let mut left = Vec::new();
    // Nothing can be left out with hidden text shown and markup on.
    if (hide_deleted || !show_hidden) && !p.objects.is_empty() {
        let style = p.props.style.as_deref();
        let is_left = |c: &CharProps| {
            let rc = doc.styles.resolve_char_in(style, table_chr, c);
            para::left_out(&rc, show_hidden, hide_deleted)
        };
        // Runs and objects are both in order: one walk finds each object's run (past the last run,
        // the paragraph mark, as `props_of_char` gives), resolving a run's formatting only once.
        let mut runs = p.run_ranges().peekable();
        let mut last: Option<(usize, bool)> = None;
        for off in p.object_offsets() {
            while runs.next_if(|(r, _)| r.end <= off).is_some() {}
            let l = match runs.peek() {
                Some((r, c)) => match last {
                    Some((end, l)) if end == r.end => l,
                    _ => {
                        let l = is_left(c);
                        last = Some((r.end, l));
                        l
                    }
                },
                None => is_left(&p.mark),
            };
            left.push(l);
        }
    }
    move |k| left.get(k).copied().unwrap_or(false)
}

/// Additional distance after the preceding paragraph's raw space-after was applied.
fn paragraph_spacing(current: &kition_doc_doc::resolve::ResolvedPara, previous: Option<(&str, bool, f32)>, before: f32) -> f32 {
    let Some((style, contextual, after)) = previous else { return before };
    let same = style == current.style;
    let effective_after = if same && contextual { 0.0 } else { after };
    let effective_before = if same && current.contextual_spacing { 0.0 } else { before };
    effective_before.max(effective_after) - after
}

/// Which characters of a text box stand upright: East Asian vertical text stands them, plain
/// vertical text is turned as a whole.
fn upright_in(frame: &TextFrame) -> para::Upright {
    use kition_office_core::stored::TextDirection as Shared;
    match frame.direction {
        Some(Shared::EastAsianVertical | Shared::MongolianVertical) => para::Upright::Alone,
        Some(Shared::Vertical) => para::Upright::None,
        _ => para::Upright::default(),
    }
}

/// Lay out a block list into a free-standing box of `width` (no page breaks): table cells,
/// headers, footers, notes, text boxes. Returns items relative to (0, 0) and the height. `frame`
/// says where the box sits on its page, for floating objects positioned relative to the page or
/// its margins; without it (cells, notes, text boxes) they're positioned in the box. `cell`: the box is
/// the text of a table cell, which reaches that far past it. Its lines,
/// text boxes' included, follow the section's line grid.
#[allow(clippy::too_many_arguments)]
fn layout_box(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    width: f32,
    table: Option<&para::CellText>,
    depth: usize,
    frame: Option<PageFrame>,
    cell: Option<table::CellEdges>,
) -> BoxLayout {
    let mut items = Vec::new();
    // Pictures behind the text go first; `behind` counts them.
    let mut behind = 0;
    // Wrap areas of the box's floating objects.
    let mut excl: Vec<(Rect, para::Clear)> = Vec::new();
    // Areas of the box's floating tables, which other floating tables may have to avoid.
    let mut float_tables: Vec<Rect> = Vec::new();
    // Where the objects a cell grows to hold end.
    let mut floats_bottom = 0.0f32;
    let mut y = 0.0f32;
    let mut prev_after = 0.0f32;
    let mut prev_style: Option<(String, bool)> = None;
    // Only table cells have a path prefix, and only text boxes lie in something else.
    let held = match (prefix.is_empty(), depth) {
        (false, _) => para::Held::Cell,
        (true, 1..) => para::Held::Box,
        (true, 0) => ctx.held,
    };
    let around = (std::mem::replace(&mut ctx.held, held), ctx.gone);
    for (i, b) in blocks.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(i as u32);
        match &**b {
            Block::Para(p) => {
                let label = ctx.next_label(p);
                let above = i.checked_sub(1).and_then(|index| blocks.get(index)).map(AsRef::as_ref);
                ctx.gone = ctx.hides(p, blocks.get(i + 1).map(AsRef::as_ref), table)
                    || (held == para::Held::Cell && i + 1 == blocks.len() && only_closes_cell(p, above));
                let gone = ctx.gone.then(|| (y, prev_after, prev_style.clone()));
                let mut pl = ctx.para_labelled(p, width, table, &[], label.clone());
                let ctxl = pl.rp.contextual_spacing;
                let neighbors = (i.checked_sub(1).and_then(|index| blocks.get(index)).map(AsRef::as_ref), blocks.get(i + 1).map(AsRef::as_ref));
                // Only table-cell callers supply a path prefix; standalone stories
                // (headers, notes and text boxes) start with an empty path.
                let (before, after) = spacing_units::margins(ctx.doc, &pl.rp, neighbors, table, i == 0, !prefix.is_empty() && i + 1 == blocks.len());
                // Adjacent paragraph constraints overlap. Each contextual flag suppresses
                // only that paragraph's side of the gap (ISO 29500, 17.3.1.9 and 17.3.1.33).
                let before = paragraph_spacing(&pl.rp, prev_style.as_ref().map(|(s, c)| (s.as_str(), *c, prev_after)), before);
                let room = border_room(ctx.doc, &pl.rp, neighbors, table);
                let top = y;
                y += before + room.top;
                // Floating objects anchored here: place them, then wrap the text around them.
                // One left out of the layout (hidden, or deleted in the final text) takes no room.
                let (mut floats, mut shifts) = (HashMap::new(), Vec::new());
                let left_out = left_out_objects(ctx.doc, p, table.map(|t| &t.chr), ctx.opts.show_hidden, ctx.opts.hide_deleted);
                let earlier = excl.clone();
                let aside = lines_beside(ctx, p, &earlier, (0.0, width), (top, y), |ctx, rel| ctx.para_labelled(p, width, table, rel, label.clone()));
                for (oi, o) in p.objects.iter().enumerate() {
                    let Some((w, h, float)) = floating(o) else { continue };
                    if left_out(oi) {
                        continue;
                    }
                    let w = rel_width(float, frame.map(|f| f.sect), w);
                    let (w, h) = placed_size(ctx, o, w, h, depth);
                    let mut natural = float_rect(frame, (0.0, width), (top, y), w, h, float);
                    // One the text of a cell goes around stays below the cell's top, and the cell grows to hold
                    // it.
                    let held = !prefix.is_empty() && !wrap_areas(natural, float).is_empty();
                    if held {
                        natural.y = natural.y.max(0.0);
                    }
                    let beside = aside.as_ref().zip(frame).map(|((pl, rel), frame)| (para::pushed_aside(pl, rel, oi, width), frame));
                    let r = beside.map_or(natural, |beside| beside_line(natural, beside, float));
                    shifts.push((oi, Point::new(r.x - natural.x, 0.0)));
                    if held {
                        floats_bottom = floats_bottom.max(r.bottom());
                    }
                    excl.extend(wrap_areas(r, float));
                    floats.insert(oi, r);
                }
                let spaced = !excl.is_empty() && after > 0.0 && keeps_space_after(ctx.doc, p, neighbors.1);
                let rel = rel_exclusions(&excl, 0.0, (top, y), spaced);
                if !rel.is_empty() {
                    pl = ctx.para_labelled(p, width, table, &rel, label);
                }
                let lead = pl.lines.first().map_or(0.0, |l| l.top.max(0.0));
                // Shading goes neither above the box's first paragraph nor below its last.
                let beyond = (
                    if i == 0 { 0.0 } else { y + lead - top },
                    if i + 1 == blocks.len() { 0.0 } else { shaded_after(ctx.doc, p, &pl, neighbors.1, room.bottom + after) },
                );
                push_para(&mut items, story, &path, &pl, 0, pl.lines.len(), 0.0, y + lead, width, room, beyond, &ctx.doc.palette());
                // Pictures, shapes and text boxes: drawn, their areas and text boxes' text.
                if !p.objects.is_empty() {
                    let at = ObjFrame { page: frame, col: (0.0, width), para_y: (top, y), table_chr: table.map(|t| &t.chr), shifts: &shifts };
                    let (back, front) = place_objects(ctx, story, &path, p, &pl, (0, pl.lines.len()), (0.0, y + lead), &at, &floats, depth).flatten();
                    let at = behind.min(items.len());
                    behind += back.len();
                    items.splice(at..at, back);
                    items.extend(front);
                }
                y += pl.height + room.bottom + after;
                prev_after = after;
                prev_style = Some((pl.rp.style.clone(), ctxl));
                ctx.gone = false;
                if let Some(gone) = gone {
                    (y, prev_after, prev_style) = gone;
                }
            }
            Block::Table(t) => {
                if depth > 8 {
                    continue;
                }
                let tl = table::layout_table(ctx, story, t, &path, width, depth + 1);
                let (tx, ty) = match t.props.float {
                    // A floating table stands at its own position and takes no room; the text
                    // after it wraps around it.
                    Some(f) => {
                        let (r, area) = match cell {
                            Some(cell) => cell_float_table_rect(cell, width, y, &tl, &f, &float_tables),
                            None => box_float_table_rect(frame, width, y, &tl, &f, float_table_outset(ctx, t, &f), &float_tables),
                        };
                        excl.push((area, para::Clear::Beside));
                        float_tables.push(area);
                        (r.x, r.y)
                    }
                    // A table in the text flow starts below the floating objects in its way.
                    None => (tl.x, below(&excl, y, tl.x, tl.x + tl.width)),
                };
                let mut row_y = ty;
                for row in &tl.rows {
                    let placed = row.items.iter().cloned().map(|mut it| {
                        it.translate(tx, row_y);
                        it
                    });
                    // Only the rows of a table that holds this one are parted.
                    if held == para::Held::Cell {
                        items.extend(placed)
                    } else {
                        items.extend(unmarked(placed))
                    }
                    row_y += row.height;
                }
                if t.props.float.is_none() {
                    y = row_y;
                    prev_after = 0.0;
                    prev_style = None;
                }
            }
        }
    }
    let floats_bottom = float_tables.iter().map(|r| r.bottom()).fold(floats_bottom, f32::max);
    (ctx.held, ctx.gone) = around;
    BoxLayout { items, height: y.max(0.0), floats_bottom, areas: excl }
}

/// A laid-out box: items relative to its top-left, the height of its text flow, and where its
/// floating tables, and the objects its text goes around, end (a table cell grows to hold them).
struct BoxLayout {
    items: Vec<Placed>,
    height: f32,
    floats_bottom: f32,
    /// What its text keeps clear of around its floating objects and tables.
    areas: Vec<(Rect, para::Clear)>,
}

/// Where floating table `tl` goes in a box `width` wide whose next paragraph starts at `y`, and
/// the area text keeps clear of. Positions relative to the page or its margins need the box's
/// `frame`; without one (a text box) they're relative to the box. `outset`:
/// [`float_table_outset`].
fn box_float_table_rect(
    frame: Option<PageFrame>,
    width: f32,
    y: f32,
    tl: &table::TableLayout,
    f: &TableFloat,
    outset: f32,
    float_tables: &[Rect],
) -> (Rect, Rect) {
    let h = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    let page_x = |s: &SectionProps| match f.h_rel {
        Anchor::Page => Some((0.0, s.page_width)),
        Anchor::Margin => Some((s.margin_left + s.gutter, s.text_width())),
        _ => None,
    };
    let page_y = |s: &SectionProps| match f.v_rel {
        Anchor::Page => Some((0.0, s.page_height)),
        Anchor::Margin => Some((s.margin_top, s.text_height())),
        _ => None,
    };
    let h_area = frame.and_then(|fr| page_x(fr.sect).map(|(a, e)| (a - fr.origin.0, e))).unwrap_or((0.0, width));
    // In a text box an offset from the page or margin has nothing to measure from: the table stands
    // where the text is.
    let (v_area, y_off) = match frame.and_then(|fr| page_y(fr.sect).map(|(a, e)| (a - fr.origin.1, e))) {
        Some(area) => (area, f.y),
        None if matches!(f.v_rel, Anchor::Page | Anchor::Margin) => ((y, 0.0), 0.0),
        None => ((y, 0.0), f.y),
    };
    // Nor is there an area to align in: the table starts where the text is.
    let v_align = if frame.is_none() && matches!(f.v_rel, Anchor::Page | Anchor::Margin) { None } else { f.v_align };
    let x = align_in(h_area, f.x, w, f.h_align) - outset;
    let r = clear_of_float_tables(Rect::new(x, align_in(v_area, y_off, h, v_align), w, h), f, float_tables);
    (r, float_table_area(r, tl, f))
}

/// [`box_float_table_rect`] in a table cell, `width` its text's. An offset from the page is from the cell's
/// left side and the top of its text, one from a margin from where its text starts; the table's own side
/// stands there, not its text, and the table stays inside the cell's sides and below its top.
fn cell_float_table_rect(cell: table::CellEdges, width: f32, y: f32, tl: &table::TableLayout, f: &TableFloat, float_tables: &[Rect]) -> (Rect, Rect) {
    let h = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    let h_area = if f.h_rel == Anchor::Page { (-cell.left, cell.left + width + cell.right) } else { (0.0, width) };
    let x = align_in(h_area, f.x, w, f.h_align).min(width + cell.right - w).max(-cell.left);
    let y = match f.v_rel {
        Anchor::Page | Anchor::Margin => align_in((0.0, 0.0), f.y, h, None),
        _ => align_in((y, 0.0), f.y, h, f.v_align),
    };
    let r = clear_of_float_tables(Rect::new(x + tl.beyond.0, y.max(-cell.top), w, h), f, float_tables);
    (r, float_table_area(r, tl, f))
}

/// What text keeps clear of around the floating table `tl` at `r`: its distance from text, from its borders.
/// Text with no distance to keep stands at the table's edge.
fn float_table_area(r: Rect, tl: &table::TableLayout, f: &TableFloat) -> Rect {
    let [dl, dt, dr, db] = f.dist_from_text();
    let beside = |distance: f32, border: f32| if distance > 0.0 { distance + border } else { 0.0 };
    r.inset(-beside(dl, tl.beyond.0), -dt, -beside(dr, tl.beyond.1), -db)
}

/// How far a floating table's edge stands left of where `w:tblpPr` puts it: its first cell's left
/// margin, as the place an offset gives is the cell's text's, not the edge's. So it is at the left
/// side of the text, and at the right side its last cell's text ends there, its edge a margin to the
/// right of it. A table centred or set to a side of the page stands there itself.
fn float_table_outset(ctx: &Ctx, t: &kition_doc_doc::Table, f: &TableFloat) -> f32 {
    let (first, last) = table::side_text_insets(ctx, t);
    match f.h_align {
        None => first,
        Some(FloatAlign::Start | FloatAlign::Inside) if f.h_rel != Anchor::Page => first,
        Some(FloatAlign::End | FloatAlign::Outside) if f.h_rel != Anchor::Page => -last,
        Some(_) => 0.0,
    }
}

/// Floating table `f` at `r`, moved below the floating tables in its way when it may not
/// overlap them.
fn clear_of_float_tables(mut r: Rect, f: &TableFloat, others: &[Rect]) -> Rect {
    let [dl, dt, dr, db] = f.dist_from_text();
    for _ in 0..64 {
        let area = r.inset(-dl, -dt, -dr, -db);
        let Some(below) = others.iter().filter(|o| !f.overlap && o.intersects(&area)).map(|o| o.bottom()).reduce(f32::max) else { break };
        r.y = below + dt;
    }
    r
}

/// A shape's text frame in a box `w` × `h`: its own, else the default (top, DrawingML's margins). Its
/// margins are from the edges of the area its outline has for text, and the inner edge of its border, which
/// is half inside the box: also of one that has a width and is not drawn.
fn text_frame(obj: &InlineObject, w: f32, h: f32) -> TextFrame {
    let InlineObject::Shape { text, stroke, geometry, .. } = obj else { return TextFrame::default() };
    let mut frame = text.unwrap_or_default();
    let border = kition_doc_doc::drawing::line_width(stroke);
    for (inset, room) in frame.insets.iter_mut().zip(text_room(geometry, w, h)) {
        *inset += border / 2.0 + room;
    }
    frame
}

/// What the area for text in an outline leaves of its box, `w` × `h` (left, top, right, bottom): an
/// ellipse's, an arrow's or a callout's is smaller than the box.
fn text_room(geometry: &kition_doc_doc::drawing::Geom, w: f32, h: f32) -> [f32; 4] {
    let (w, h) = (f64::from(w), f64::from(h));
    let Some(shape) = geometry
        .preset_name()
        .filter(|name| *name != "rect")
        .and_then(|name| kition_doc_doc::outline::preset_geometry(name, &geometry.adjust_values(), w, h))
    else {
        return [0.0; 4];
    };
    let area = shape.text_rect;
    [area.x0, area.y0, w - area.x1, h - area.y1].map(|room| if room.is_finite() { room.max(0.0) as f32 } else { 0.0 })
}

/// Whether the art text of a shape fills it with its lines' room above and below the letters, as a
/// VML text path does unless it is trimmed (`v:textpath@trim`).
fn keeps_line_room(obj: &InlineObject) -> bool {
    let InlineObject::Shape { vml: Some(kept), .. } = obj else { return false };
    let path = kept.xml.split("<v:textpath").skip(1).map(|rest| rest.split('>').next().unwrap_or(""));
    path.filter(|path| path.contains("string=")).all(|path| !["t", "true", "1"].iter().any(|on| path.contains(&format!("trim=\"{on}\""))))
}

/// How far below the foot of a text box its content may start and still be drawn, points.
const BOX_EDGE: f32 = 0.5;

/// Keep what fits in a box `height` tall (items relative to its top): lines that don't fit are
/// dropped (whole lines; a line that only partly fits too) and so is anything starting below.
/// The first line always stays, so even a tiny box shows the start of its text.
fn fit_box(items: Vec<Placed>, height: f32) -> Vec<Placed> {
    let limit = height + BOX_EDGE;
    let mut out = Vec::with_capacity(items.len());
    let mut kept_line = false;
    let mut items = items.into_iter();
    while let Some(it) = items.next() {
        // The text of a box in it that is turned, bent or cut off stays together, with that box.
        if let Placed::Warp { rect, .. } | Placed::Flat { rect, .. } | Placed::Spun { rect, .. } | Placed::Clip { rect, .. } = &it {
            let (shown, count) = (rect.y < limit, it.inside());
            let inside = items.by_ref().take(count);
            if shown {
                out.push(it);
                out.extend(inside);
            } else {
                inside.for_each(drop);
            }
            continue;
        }
        if let Some(r) = it.turned_bounds() {
            // Turned text (in a table cell) stays whole.
            if r.y < limit {
                out.push(it);
            }
            continue;
        }
        match it {
            Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
                let Some(first) = para.lines.get(l0) else { continue };
                // A line as high as its text shows where it starts in the box.
                let limit = if matches!(para.rp.line_spacing, LineSpacing::Exactly(_)) { limit } else { height };
                let mut end = l0;
                for k in l0..l1 {
                    let Some(l) = para.lines.get(k) else { break };
                    // A line that starts inside the box is kept and drawn cut off at its edge;
                    // one that starts below it is hidden.
                    if y + (l.top - first.top) >= limit && kept_line {
                        break;
                    }
                    end = k + 1;
                    kept_line = true;
                }
                if end > l0 {
                    out.push(Placed::Lines { story, path, para, l0, l1: end, x, y, turn });
                }
            }
            Placed::Fill { rect, color } if rect.y < limit => {
                out.push(Placed::Fill { rect: Rect::new(rect.x, rect.y, rect.w, rect.h.min(limit - rect.y)), color });
            }
            Placed::Rule { x0, y0, x1, y1, border } if y0.min(y1) < limit => {
                out.push(Placed::Rule { x0, y0: y0.min(limit), x1, y1: y1.min(limit), border });
            }
            Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Cell { rect, .. }
            | Placed::Object { rect, .. }
                if rect.y < limit =>
            {
                out.push(it);
            }
            _ => {}
        }
    }
    out
}

/// The room a paragraph's borders take above its first line and below its last, outside its
/// space before and after. Paragraphs in a row with the same borders
/// share them: the first gets the top border's space and width, the last the bottom's, and between
/// them a between border takes its space on both sides plus its width.
#[derive(Clone, Copy, Debug, Default)]
struct BorderRoom {
    top: f32,
    bottom: f32,
    /// The paragraph before has the same borders.
    joined_above: bool,
    /// The paragraph after has the same borders.
    joined_below: bool,
}

fn border_room(
    doc: &Document,
    rp: &kition_doc_doc::resolve::ResolvedPara,
    neighbors: (Option<&Block>, Option<&Block>),
    table: Option<&para::CellText>,
) -> BorderRoom {
    let Some(borders) = rp.borders.as_ref() else { return BorderRoom::default() };
    let same = |block: Option<&Block>| match block {
        Some(Block::Para(other)) => doc.styles.resolve_para_in(&other.props, table.map(|t| &t.para)).borders.as_ref() == Some(borders),
        _ => false,
    };
    let band = |border: Option<&Border>| border.filter(|b| b.is_visible()).map_or(0.0, |b| (b.space + borders::extent(b)).clamp(0.0, 1000.0));
    let (joined_above, joined_below) = (same(neighbors.0), same(neighbors.1));
    let top = if joined_above {
        borders.between.as_ref().filter(|b| b.is_visible()).map_or(0.0, |b| (b.space * 2.0 + borders::extent(b)).clamp(0.0, 1000.0))
    } else {
        band(borders.top.as_ref())
    };
    let bottom = if joined_below { 0.0 } else { band(borders.bottom.as_ref()) };
    BorderRoom { top, bottom, joined_above, joined_below }
}

/// How high the line of a wavy border is drawn: four of its widths, six for a double one; 0 for any other.
pub(crate) fn wave_height(b: &Border) -> f32 {
    use kition_doc_doc::props::BorderStyle;
    match b.style {
        BorderStyle::Wavy => (b.width * 4.0).max(0.5),
        BorderStyle::WavyDouble => (b.width * 6.0).max(1.0),
        _ => 0.0,
    }
}

/// Paragraph lines plus their shading and borders. `beyond` is the room above its first line and below
/// its last that belongs to the paragraph (its space before and after): shading covers it where the
/// paragraph has no borders and runs the whole width of its column, or where the border box goes on into
/// the paragraph next to it.
#[allow(clippy::too_many_arguments)]
fn push_para(
    items: &mut Vec<Placed>,
    story: StoryRef,
    path: &[u32],
    pl: &Arc<ParaLayout>,
    l0: usize,
    l1: usize,
    x: f32,
    y: f32,
    width: f32,
    room: BorderRoom,
    beyond: (f32, f32),
    pal: &kition_doc_doc::Palette,
) {
    let (Some(first), Some(last)) = (pl.lines.get(l0), l1.checked_sub(1).and_then(|k| pl.lines.get(k))) else {
        return;
    };
    let h = last.top + last.height - first.top;
    // Indents are logical: a right-to-left paragraph's start indent (and hanging indent) is on the right.
    let start = pl.rp.indent_left.min(pl.rp.indent_left + pl.rp.indent_first);
    let (li, ri) = if pl.rp.bidi { (pl.rp.indent_right, start) } else { (start, pl.rp.indent_right) };
    let left = x + li;
    let right = x + width - ri;
    let space = |o: &Option<Border>| o.as_ref().filter(|b| b.is_visible()).map_or(0.0, |b| b.space);
    let whole_width = start == 0.0 && pl.rp.indent_right == 0.0;
    let reach = |joined: bool, edge: f32, beyond: f32| match &pl.rp.borders {
        Some(_) if !joined => edge,
        None if !whole_width => 0.0,
        _ => beyond.max(0.0),
    };
    let edges = pl.rp.borders.as_ref().map_or((0.0, 0.0), |b| (space(&b.top), space(&b.bottom)));
    let up = if l0 == 0 { reach(room.joined_above, edges.0, beyond.0) } else { edges.0 };
    let down = if l1 >= pl.lines.len() { reach(room.joined_below, edges.1, beyond.1) } else { edges.1 };
    if let Some(c) = pal.opt(pl.rp.shading.as_ref()) {
        let pad = pl.rp.borders.as_ref().map(|b| b.left.as_ref().map(|l| l.space).unwrap_or(4.0)).unwrap_or(0.0);
        items.push(Placed::Fill { rect: Rect::new(left - pad, y - up, right - left + pad * 2.0, up + h + down), color: c });
    }
    items.push(Placed::Lines { story, path: Path(path.to_vec()), para: pl.clone(), l0, l1, x, y, turn: TextDirection::Horizontal });
    if let Some(b) = &pl.rp.borders {
        let sp = |o: &Option<Border>| o.as_ref().map(|b| b.space).unwrap_or(0.0);
        let (lx, rx) = (left - sp(&b.left), right + sp(&b.right));
        let (ty, by) = (y - sp(&b.top), y + h + sp(&b.bottom));
        // A border of several lines stands outside the edge, one line about it. The horizontal lines
        // close the corners with the vertical ones.
        let visible = |o: &Option<Border>| o.as_ref().filter(|b| b.is_visible()).cloned();
        let several = |o: &Option<Border>| visible(o).filter(borders::several).map_or(0.0, |b| borders::extent(&b));
        let outside = |o: &Option<Border>| if several(o) > 0.0 { several(o) } else { borders::half(o.as_ref()) };
        let (from, to) = (lx - outside(&b.left), rx + outside(&b.right));
        let (top, foot) =
            (b.top.as_ref().filter(|_| l0 == 0 && !room.joined_above), b.bottom.as_ref().filter(|_| l1 >= pl.lines.len() && !room.joined_below));
        // In a row of paragraphs with the same borders, the top border goes above the first and
        // the between border above the others; the bottom border below the last.
        let above = if room.joined_above { b.between.clone() } else { b.top.clone() };
        let ty = if room.joined_above { y - sp(&b.between) } else { ty };
        if let Some(t) = above.filter(|_| l0 == 0)
            && t.is_visible()
        {
            if borders::several(&t) {
                let corners = if room.joined_above { (None, None) } else { (b.left.as_ref(), b.right.as_ref()) };
                items.extend(borders::rules(borders::Edge::Top, ty - borders::extent(&t), (from, to), corners, &t));
            } else {
                // A wavy line keeps clear of the text with all of its waves.
                let ty = ty - wave_height(&t) / 2.0;
                items.push(Placed::Rule { x0: from, y0: ty, x1: to, y1: ty, border: t });
            }
        }
        if let Some(t) = foot.filter(|t| t.is_visible()).cloned() {
            if borders::several(&t) {
                items.extend(borders::rules(borders::Edge::Bottom, by, (from, to), (b.left.as_ref(), b.right.as_ref()), &t));
            } else {
                let by = by + wave_height(&t) / 2.0;
                items.push(Placed::Rule { x0: from, y0: by, x1: to, y1: by, border: t });
            }
        }
        // The sides run on through the space between it and the paragraphs of the row.
        let ty = if room.joined_above { ty.min(y - up) } else { ty };
        let by = if room.joined_below { by.max(y + h + down) } else { by };
        let (ty, by) = (ty - several(&top.cloned()), by + several(&foot.cloned()));
        for (edge, x, border) in [(borders::Edge::Left, lx, &b.left), (borders::Edge::Right, rx, &b.right)] {
            let Some(t) = visible(border) else { continue };
            if borders::several(&t) {
                let side = if edge == borders::Edge::Left { x - borders::extent(&t) } else { x };
                items.extend(borders::rules(edge, side, (ty, by), (top, foot), &t));
            } else {
                items.push(Placed::Rule { x0: x, y0: ty, x1: x, y1: by, border: t });
            }
        }
    }
}

struct PageBuilder<'a> {
    pages: Vec<Page>,
    /// Floating objects placed on each page (by page index), drawn in stacking order once the
    /// page is done ([`stack_floats`]).
    floats: HashMap<usize, Vec<Layered>>,
    sect: &'a SectionProps,
    sect_idx: usize,
    col: usize,
    cols: Vec<(f32, f32)>,
    y: f32,
    top: f32,
    bottom: f32,
    number: u32,
    /// The number the next page takes instead of counting on (a section that restarts its
    /// numbering, possibly at 0).
    next_number: Option<u32>,
    web: bool,
    /// Footnotes waiting for the bottom of the current page (first the rest of notes continued
    /// from the page before).
    notes: Vec<NoteBox>,
    /// The parts of footnotes that didn't fit in their column, continued in the next one.
    carry: Vec<NoteBox>,
    /// What stands at the foot of the current page's columns that are full or done: it joins the page when
    /// that ends.
    feet: Vec<Placed>,
    /// The top of the highest of them.
    feet_top: f32,
    /// The bottom of the columns before footnotes took space.
    orig_bottom: f32,
    /// Columns being balanced end here at the latest, their footnotes at the foot of the page.
    limit: f32,
    /// The paragraph being placed takes no room and stays on its page, however full that is (see
    /// [`place_para`]).
    stays: bool,
    /// The previous paragraph: (style, contextual spacing, space after) for contextual spacing.
    prev: Option<(String, bool, f32)>,
    /// Wrap areas of floating objects on this page (see [`wrap_areas`]).
    excl: Vec<(Rect, para::Clear)>,
    /// The wrap areas the paragraph being placed was laid out around (relative to it).
    para_excl: Vec<para::Exclusion>,
    /// The body's paragraphs that only end a section or a page (by block): they take no room.
    marks: std::collections::HashSet<usize>,
    /// Where the section's first paragraph ends with the space after it, in the section's first column and of
    /// one line: a balanced section is at least as tall.
    first_end: Option<f32>,
    /// What the paragraph that only ends the section leaves the next one's space before to collapse with.
    mark_end: Option<(String, bool, f32)>,
    palette: kition_doc_doc::Palette,
    /// The colour of the page.
    paper: Rgb,
    /// Where the floating objects on this page that may not overlap others stand, by anchor
    /// (block, object).
    apart: Apart,
    /// A page (by index) whose columns end higher: the last page of a section being balanced
    /// (see [`balance_last_page`]).
    balance_at: Option<(usize, f32)>,
    /// Wrap areas of the floating tables on this page, which others may not overlap.
    float_tables: Vec<Rect>,
    /// The last line number given (`None` until a line is numbered after a restart: the next
    /// one is the section's start value).
    line_no: Option<u32>,
    /// Index of the first body item of the current page (vertical alignment shifts from here).
    page_items_start: usize,
    /// The page's first item placed in the current column.
    column_items_start: usize,
    /// The current section's first block.
    section_first: usize,
    /// The next section continues on the same page.
    next_continuous: bool,
    /// The current one-column layout began below the page's body top (a continuous section):
    /// its start is not a column top, so text that doesn't fit there moves to the next page.
    mid_page: bool,
    /// The page began at a page break that ended the previous paragraph.
    after_break: bool,
    /// Where the current section's footers start (default, even and first page): the body ends
    /// above a footer that reaches past the bottom margin.
    footer_tops: [f32; 3],
    /// What the body keeps clear of around the floating objects of the current section's headers and
    /// footers (default, even and first page).
    page_areas: [Vec<(Rect, para::Clear)>; 3],
    /// Where the text of even pages starts, under their own header.
    even_top: Option<f32>,
    /// Even pages take the even footer.
    even_odd: bool,
    /// The next page is the first of its section.
    section_start: bool,
    /// The columns placed on the current page since the page or a continuous section began
    /// there: the lines between them are drawn when they end.
    region: ColumnRegion,
    /// The vertical alignment of the section that started the current page: a page a next
    /// section's break ends keeps its own section's alignment.
    page_vertical_align: kition_doc_doc::props::VAlign,
    /// Floating objects that reach back into an earlier column of their page or above their
    /// paragraph (see [`PageBuilder::reach_back`]), known when the page is placed again
    /// ([`place_blocks`]): their wrap areas join the page's from its start, so the text before their
    /// anchors wraps around them too, and they keep their places.
    seeds: ReachBack,
    /// Floating objects whose wrap areas reach into an earlier column of their page, by anchor
    /// (block, object).
    reach_back: ReachBack,
    /// The floating objects text goes around, where they were placed, by anchor (block, object).
    standing: ReachBack,
    /// How far the objects kept in place (see [`PageBuilder::seeds`]) are from where their
    /// anchors put them now, by anchor (block, object): where offsets from the anchor start for
    /// them.
    pin_shift: HashMap<(usize, usize), Point>,
}

/// A floating object reaching back into an earlier column of its page, by anchor (block, object
/// index): its page, its frame and its wrap area, if text goes around it (and whether text only goes
/// above and below).
type ReachBack = HashMap<(usize, usize), (usize, Rect, Option<(Rect, para::Clear)>)>;

/// Gap above the footnote separator and its length.
const NOTE_SEP: f32 = 12.0;
/// How far line numbers are from the text, in a section of one column and in others.
const LINE_NUMBER_GAP: f32 = 18.0;
const LINE_NUMBER_GAP_COLUMNS: f32 = 9.0;
/// The most pages added after the body for footnotes still continuing.
const MAX_NOTE_PAGES: usize = 10_000;

/// A footnote waiting for the bottom of a page: its items laid out from y = 0, and its height.
#[derive(Clone)]
struct NoteBox {
    id: u32,
    items: Vec<Placed>,
    h: f32,
    /// The rest of a note that didn't fit on an earlier page (drawn below the continuation
    /// separator).
    cont: bool,
    /// How wide it is laid out, and the list and equation numbers before it.
    width: f32,
    before: Arc<(Counters, u32)>,
    widths: Widths,
}

/// A paragraph of a note whose lines are in columns of several widths: which of the note's it is, how wide its
/// first lines are, and from which line on the others are how wide.
#[derive(Clone, Default)]
struct Widths {
    block: u32,
    first: f32,
    then: Vec<(usize, f32)>,
}

/// The vertical extent of an item laid out in a horizontal frame.
/// Columns on one page between where a page or a continuous section began and where it ended.
#[derive(Clone, Debug, Default)]
struct ColumnRegion {
    /// Lines between the columns are drawn (and there is more than one column).
    separator: bool,
    /// The left edge of the text area the column boxes are measured from.
    x: f32,
    cols: Vec<(f32, f32)>,
    /// How wide the text area is.
    width: f32,
    top: f32,
    /// The bottom margin's edge.
    bottom: f32,
    /// The page's first item placed in the region.
    start: usize,
}

impl ColumnRegion {
    fn start(s: &SectionProps, top: f32, start: usize, web: bool) -> Self {
        ColumnRegion {
            separator: !web && s.columns.separator && s.columns.count > 1,
            x: s.margin_left + s.gutter,
            cols: s.column_boxes(),
            width: s.text_width(),
            top,
            bottom: s.page_height - s.margin_bottom,
            start,
        }
    }
}

/// Text, tables and pictures of the body: what makes a column hold something.
/// Whether `it` is the line of a body paragraph that only ends a section or a page (block in `marks`).
fn is_mark(marks: &std::collections::HashSet<usize>, it: &Placed) -> bool {
    matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if path.0.len() == 1 && path.0.first().is_some_and(|b| marks.contains(&(*b as usize))))
}

/// Whether `it` is lines with a border, or with shading in another colour than `paper`, the page's.
fn is_framed(it: &Placed, pal: &kition_doc_doc::Palette, paper: Rgb) -> bool {
    let Placed::Lines { para, .. } = it else { return false };
    let mut borders = para.rp.borders.iter().flat_map(|b| [&b.top, &b.left, &b.bottom, &b.right, &b.between]).flatten();
    pal.opt(para.rp.shading.as_ref()).is_some_and(|c| c != paper) || borders.any(Border::is_visible)
}

fn region_content(it: &Placed) -> bool {
    match it {
        Placed::Lines { story, .. } => *story == StoryRef::Body,
        Placed::Cell { .. } | Placed::Image { .. } | Placed::Shape { .. } | Placed::Graphic { .. } | Placed::Object { .. } => true,
        _ => false,
    }
}

/// The left edge of an item.
fn item_left(it: &Placed) -> Option<f32> {
    match it {
        Placed::Lines { x, .. } => Some(*x),
        Placed::Cell { rect, .. }
        | Placed::Image { rect, .. }
        | Placed::Shape { rect, .. }
        | Placed::Graphic { rect, .. }
        | Placed::Object { rect, .. } => Some(rect.x),
        _ => None,
    }
}

fn v_span(it: &Placed) -> (f32, f32) {
    if let Some(r) = it.turned_bounds() {
        return (r.y, r.y + r.h);
    }
    match it {
        Placed::Lines { para, l0, l1, y, .. } => (*y, item_bottom(*y, para, *l0, *l1).unwrap_or(*y)),
        Placed::Fill { rect, .. }
        | Placed::Image { rect, .. }
        | Placed::Shape { rect, .. }
        | Placed::Graphic { rect, .. }
        | Placed::Cell { rect, .. }
        | Placed::Object { rect, .. }
        | Placed::Warp { rect, .. }
        | Placed::Flat { rect, .. }
        | Placed::Spun { rect, .. }
        | Placed::Clip { rect, .. }
        | Placed::Whole { rect, .. } => (rect.y, rect.y + rect.h),
        Placed::Rule { y0, y1, .. } => (y0.min(*y1), y0.max(*y1)),
    }
}

impl NoteBox {
    /// Lines of the note's own paragraphs, which may be split between pages (not those of its
    /// tables or text boxes).
    fn splittable(&self, it: &Placed) -> bool {
        matches!(it, Placed::Lines { story: StoryRef::Part(s), path, turn: TextDirection::Horizontal, .. } if *s == self.id && path.0.len() == 1)
    }

    /// Where the note may be split, ascending: the bottoms of its lines that have more lines
    /// below them and don't cut through a picture, table or other unsplittable item.
    fn cuts(&self) -> Vec<f32> {
        let blocked: Vec<(f32, f32)> =
            self.items.iter().filter(|it| !self.splittable(it) && !matches!(it, Placed::Fill { .. } | Placed::Rule { .. })).map(v_span).collect();
        let mut last_top = f32::MIN;
        let mut cuts = Vec::new();
        for it in &self.items {
            let Placed::Lines { para, l0, l1, y, .. } = it else { continue };
            if !self.splittable(it) {
                continue;
            }
            let Some(first) = para.lines.get(*l0) else { continue };
            for l in para.lines.get(*l0..*l1).unwrap_or(&[]) {
                last_top = last_top.max(y + l.top - first.top);
                cuts.push(y + l.top - first.top + l.height);
            }
        }
        cuts.retain(|&b| b > 0.01 && b <= last_top + 0.01 && !blocked.iter().any(|&(t, e)| t < b - 0.01 && e > b + 0.01));
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        cuts
    }

    /// The least of the note that must stay with its reference: its first line (all of it if it
    /// can't be split).
    fn first_piece(&self) -> f32 {
        self.cuts().first().copied().unwrap_or(self.h).min(self.h)
    }

    /// Split the note at line bottom `cut`: the part above (`cut` tall) and the rest, moved up to
    /// start at 0 and marked as a continuation.
    fn split(self, cut: f32) -> (NoteBox, NoteBox) {
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        for it in self.items {
            let (top, bottom) = v_span(&it);
            if bottom <= cut + 0.01 {
                head.push(it);
                continue;
            }
            if top >= cut - 0.01 {
                tail.push(it);
                continue;
            }
            match it {
                Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
                    let Some(first) = para.lines.get(l0) else { continue };
                    let ft = first.top;
                    // The first line that ends below the cut starts the tail.
                    let k = (l0..l1).find(|&k| para.lines.get(k).is_none_or(|l| y + l.top - ft + l.height > cut + 0.01)).unwrap_or(l1);
                    let ky = para.lines.get(k).map_or(y, |l| y + l.top - ft);
                    if k > l0 {
                        head.push(Placed::Lines { story, path: path.clone(), para: para.clone(), l0, l1: k, x, y, turn });
                    }
                    if k < l1 {
                        tail.push(Placed::Lines { story, path, para, l0: k, l1, x, y: ky, turn });
                    }
                }
                Placed::Fill { rect, color } => {
                    head.push(Placed::Fill { rect: Rect::new(rect.x, rect.y, rect.w, cut - rect.y), color });
                    tail.push(Placed::Fill { rect: Rect::new(rect.x, cut, rect.w, rect.y + rect.h - cut), color });
                }
                Placed::Rule { x0, y0, x1, y1, border } => {
                    head.push(Placed::Rule { x0, y0: y0.min(cut), x1, y1: y1.min(cut), border: border.clone() });
                    tail.push(Placed::Rule { x0, y0: y0.max(cut), x1, y1: y1.max(cut), border });
                }
                // Not split (cuts avoid them): stays above.
                other => head.push(other),
            }
        }
        // The rest starts at its first line (the space between paragraphs goes with the break).
        let start = tail.iter().filter(|it| matches!(it, Placed::Lines { .. })).map(|it| v_span(it).0).fold(f32::MAX, f32::min);
        let start = if start == f32::MAX { cut } else { start.max(cut) };
        for it in &mut tail {
            it.translate(0.0, -start);
            // Shading cut at the break starts at the rest's top.
            if let Placed::Fill { rect, .. } = it
                && rect.y < 0.0
            {
                rect.h = (rect.h + rect.y).max(0.0);
                rect.y = 0.0;
            }
        }
        let rest = (self.h - start).max(0.0);
        let part =
            |items, h, cont| NoteBox { id: self.id, items, h, cont, width: self.width, before: self.before.clone(), widths: self.widths.clone() };
        (part(head, cut, self.cont), part(tail, rest, true))
    }

    /// The note, or its rest, in a column `width` wide. One with a table in it keeps its width.
    fn widened(self, ctx: &mut Ctx, width: f32) -> NoteBox {
        if (self.width - width).abs() < 0.01 || self.items.iter().any(|it| matches!(it, Placed::Cell { .. })) {
            return self;
        }
        let now = (std::mem::replace(&mut ctx.counters, self.before.0.clone()), std::mem::replace(&mut ctx.eq_count, self.before.1));
        let wide = self.laid_as_wide(ctx, width);
        (ctx.counters, ctx.eq_count) = now;
        wide.unwrap_or(self)
    }

    fn laid_as_wide(&self, ctx: &mut Ctx, width: f32) -> Option<NoteBox> {
        let story = StoryRef::Part(self.id);
        let blocks = ctx.doc.parts.get(&self.id)?.blocks.clone();
        let BoxLayout { items, height, .. } = layout_box(ctx, story, &blocks, &[], width, None, 0, None, None);
        let whole = NoteBox { id: self.id, items, h: height, cont: self.cont, width, before: self.before.clone(), widths: Widths::default() };
        if !self.cont {
            return Some(whole);
        }
        // The line it goes on with.
        let (block, line) = self.items.iter().find_map(|it| match it {
            Placed::Lines { path, l0, .. } if self.splittable(it) => path.0.first().map(|block| (*block, *l0)),
            _ => None,
        })?;
        let here = |it: &Placed| self.splittable(it) && matches!(it, Placed::Lines { path, .. } if path.0.first() == Some(&block));
        let (top, bottom) = whole.items.iter().filter(|it| here(it)).map(v_span).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        if line == 0 {
            return Some(whole.split(top).1);
        }
        let Some(Block::Para(p)) = blocks.get(block as usize).map(AsRef::as_ref) else { return None };
        (ctx.counters, ctx.eq_count) = (self.before.0.clone(), self.before.1);
        let mut label = None;
        for above in blocks.iter().take(block as usize + 1) {
            if let Block::Para(p) = &**above {
                label = ctx.next_label(p);
            }
        }
        let mut widths = if self.widths.block == block && !self.widths.then.is_empty() {
            self.widths.clone()
        } else {
            Widths { block, first: self.width, then: Vec::new() }
        };
        widths.then.push((line, width));
        let pl = ctx.para_of_widths(p, widths.first, None, &[], label, &widths.then);
        let end = pl.lines.len();
        let (first, last) = (pl.lines.get(line)?, pl.lines.last()?);
        let h = last.top + last.height - first.top;
        let mut items = Vec::new();
        push_para(&mut items, story, &[block], &pl, line, end, 0.0, 0.0, width, BorderRoom::default(), (0.0, 0.0), &ctx.doc.palette());
        if !p.objects.is_empty() {
            let at = ObjFrame { page: None, col: (0.0, width), para_y: (0.0, 0.0), table_chr: None, shifts: &[] };
            let (back, front) = place_objects(ctx, story, &[block], p, &pl, (line, end), (0.0, 0.0), &at, &HashMap::new(), 0).flatten();
            items.splice(0..0, back);
            items.extend(front);
        }
        let down = h - bottom;
        items.extend(whole.items.into_iter().filter(|it| !here(it) && v_span(it).0 >= bottom - 0.01).map(|mut it| {
            it.translate(0.0, down);
            it
        }));
        Some(NoteBox { id: self.id, items, h: whole.h + down, cont: true, width, before: self.before.clone(), widths })
    }
}

impl PageBuilder<'_> {
    /// Space footnotes take at the bottom of the page.
    fn notes_h(&self) -> f32 {
        if self.notes.is_empty() { 0.0 } else { NOTE_SEP + self.notes.iter().map(|n| n.h).sum::<f32>() }
    }
    /// Where the lines of the paragraph being placed must end.
    fn foot(&self) -> f32 {
        if self.stays { f32::MAX / 4.0 } else { self.bottom }
    }
    /// The lowest bottom of the body text and tables in the current column, and of what takes no room but is
    /// there to see.
    fn body_floor(&self) -> f32 {
        let Some(pg) = self.pages.last() else { return self.top };
        pg.items
            .iter()
            .skip(self.column_items_start)
            .filter(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. } | Placed::Cell { story: StoryRef::Body, .. }))
            .filter(|it| !is_mark(&self.marks, it) || is_framed(it, &self.palette, self.paper))
            .map(|it| v_span(it).1)
            .fold(self.top, f32::max)
    }
    /// How wide the footnotes of the current column are.
    fn note_width(&self) -> f32 {
        if self.cols.len() > 1 { self.col_w() } else { self.sect.text_width() }
    }
    /// Where the text of the current column must end with `notes` at its foot too.
    fn above(&self, notes: &[NoteBox]) -> f32 {
        let gap = if self.notes.is_empty() { NOTE_SEP } else { 0.0 };
        let more = gap + notes.iter().map(|n| n.h).sum::<f32>();
        if notes.is_empty() { self.bottom } else { self.bottom.min(self.orig_bottom - self.notes_h() - more) }
    }
    /// Takes `notes` to the foot of the current column: its text ends above them.
    fn add_notes(&mut self, notes: Vec<NoteBox>) {
        self.bottom = self.above(&notes);
        self.notes.extend(notes);
    }
    /// Whether footnote `id` is at the foot of a column of the current page.
    fn has_note(&self, id: u32) -> bool {
        let at_foot = |it: &Placed| matches!(it, Placed::Lines { story, .. } if *story == StoryRef::Part(id));
        self.notes.iter().any(|n| n.id == id) || self.feet.iter().any(at_foot)
    }
    /// Starts the next column: what is left of the footnotes too long for the one before is at its foot.
    fn start_column(&mut self, ctx: &mut Ctx) {
        self.y = self.top;
        if !self.web && !self.carry.is_empty() {
            let width = self.note_width();
            let carry = std::mem::take(&mut self.carry);
            self.notes.extend(carry.into_iter().map(|note| note.widened(ctx, width)));
        }
        self.open_column();
    }
    /// The current column takes text from here to its foot.
    fn open_column(&mut self) {
        self.bottom = self.limit.min(self.orig_bottom - self.notes_h());
        self.column_items_start = self.pages.last().map_or(0, |page| page.items.len());
    }
    /// The collected footnotes go to the foot of the current column. When they don't all fit below the
    /// text (`bottom`), the note that doesn't is split at a line and its rest, with the notes after it,
    /// continues in the next column.
    fn end_column(&mut self) {
        if self.notes.is_empty() {
            return;
        }
        let total = self.notes_h();
        let (x, width) = match self.region.cols.get(self.col) {
            Some((x, w)) if self.region.cols.len() > 1 => (self.region.x + x, *w),
            _ => (self.region.x, self.region.width),
        };
        // The note area starts below the text (a page of continued notes alone: at its top).
        let area = self.bottom.max(self.body_floor());
        let fits = total <= self.orig_bottom - area + 0.01;
        let top = if fits { self.orig_bottom - total } else { area };
        let mut y = top + NOTE_SEP;
        let notes = std::mem::take(&mut self.notes);
        // A column that starts with a continued note gets a continuation separator as wide as it is.
        let cont = notes.first().is_some_and(|n| n.cont);
        let mut placed = Vec::new();
        let mut rest = notes.into_iter();
        while let Some(n) = rest.next() {
            let room = self.orig_bottom - y;
            if fits || n.h <= room + 0.01 {
                let ny = y;
                y += n.h;
                placed.push((n, ny));
                continue;
            }
            // Split at the last line that fits. The column's first note always leaves something
            // here (its first line, or all of it if it can't be split), so continuing ends.
            let first = placed.is_empty();
            let cuts = n.cuts();
            match cuts.iter().rev().find(|&&c| c <= room + 0.01).or(cuts.first().filter(|_| first)).copied() {
                Some(c) => {
                    let (head, tail) = n.split(c);
                    placed.push((head, y));
                    y += c;
                    self.carry.push(tail);
                }
                None if first => placed.push((n, y)),
                None => self.carry.push(n),
            }
            self.carry.extend(rest.by_ref());
            break;
        }
        // What the last line leaves over is above the notes.
        let down = if fits { 0.0 } else { (self.orig_bottom - y).max(0.0) };
        let len = if cont { width } else { width.min(144.0) };
        let sy = top + NOTE_SEP / 2.0 + down;
        self.feet_top = self.feet_top.min(top + down);
        self.feet.push(Placed::Rule { x0: x, y0: sy, x1: x + len, y1: sy, border: Border::single(0.5) });
        for (n, ny) in placed {
            for mut it in n.items {
                it.translate(x, ny + down);
                self.feet.push(it);
            }
        }
    }
    /// The footnotes on the current page so far stay there when columns laid out in another way go on below
    /// its text: those of a section in one column go to the foot of the first of the new columns (`lay` lays a
    /// note out as wide as it), others stay where they are, and what comes ends above them.
    fn change_columns(&mut self, sect: &SectionProps, mut lay: impl FnMut(u32, f32) -> Option<NoteBox>) {
        let cols = sect.column_boxes();
        if self.cols.len() == 1 && cols.len() > 1 && self.feet.is_empty() && self.notes.iter().all(|n| !n.cont) {
            let width = cols.first().map_or(0.0, |c| c.1);
            for note in &mut self.notes {
                if let Some(laid) = lay(note.id, width) {
                    *note = laid;
                }
            }
        } else if self.cols.len() > 1 || cols.len() > 1 {
            self.end_column();
            self.orig_bottom = self.orig_bottom.min(self.feet_top);
        }
    }
    /// The page is full or done: its footnotes join it.
    fn end_page(&mut self) {
        self.end_column();
        self.end_region(None);
        self.apply_valign();
        let feet = std::mem::take(&mut self.feet);
        self.feet_top = f32::MAX;
        if let Some(page) = self.pages.last_mut() {
            page.items.extend(feet);
        }
    }
    /// Section vertical alignment: move the page's body down (centre/bottom).
    fn apply_valign(&mut self) {
        let k = match self.page_vertical_align {
            kition_doc_doc::props::VAlign::Top => return,
            kition_doc_doc::props::VAlign::Center => 0.5,
            kition_doc_doc::props::VAlign::Bottom => 1.0,
        };
        if self.web {
            return;
        }
        let space = (self.orig_bottom.min(self.feet_top) - self.y).max(0.0) * k;
        let start = self.page_items_start;
        if let Some(pg) = self.pages.last_mut() {
            for it in pg.items.iter_mut().skip(start) {
                it.translate(0.0, space);
            }
        }
    }
    /// The wrap areas of the objects known to reach back on `page` join the page's.
    fn join_seeds(&mut self, page: usize) {
        let mut seeds: Vec<(Rect, para::Clear)> = self.seeds.values().filter(|s| s.0 == page).filter_map(|s| s.2).collect();
        seeds.sort_by(|a, b| a.0.y.total_cmp(&b.0.y).then(a.0.x.total_cmp(&b.0.x)));
        self.excl.extend(seeds);
    }

    fn new_page(&mut self, ctx: &mut Ctx, first_block: usize, body_top: f32) {
        self.end_page();
        self.excl.clear();
        self.join_seeds(self.pages.len());
        self.float_tables.clear();
        self.apart.clear();
        if self.sect.line_numbers.as_ref().is_some_and(|l| l.restart == kition_doc_doc::section::LineNumberRestart::Page) {
            self.line_no = None;
        }
        let s = self.sect;
        self.number = self.next_number.take().unwrap_or_else(|| self.number.saturating_add(1));
        let titled = self.section_start && s.title_page;
        let body_top = self.even_top.filter(|_| !titled && self.even_odd && self.number.is_multiple_of(2)).unwrap_or(body_top);
        let (w, h) = if self.web { (s.page_width, f32::MAX / 4.0) } else { (s.page_width, s.page_height) };
        let body = Rect::new(s.margin_left + s.gutter, body_top, s.text_width(), (s.page_height - s.margin_bottom - body_top).max(36.0));
        let kind = match (std::mem::take(&mut self.section_start) && s.title_page, self.even_odd && self.number.is_multiple_of(2)) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        };
        // The body ends above a footer that reaches past the bottom margin, no gap.
        let footer_top = self.footer_tops[kind];
        let body_bottom = if self.web { f32::MAX / 8.0 } else { (s.page_height - s.margin_bottom).min(footer_top).max(body_top + 36.0) };
        // Lines past the foot of the page belong to the next one: only what reaches the body counts.
        self.excl.extend(self.page_areas[kind].iter().filter(|(r, _)| r.y < body_bottom && r.y + r.h > body_top).cloned());
        let mut decor = Vec::new();
        if !self.web {
            // Page borders measured from the page's edges surround the header, footer and line
            // numbers; those measured from the text surround the body, between header and footer.
            if let Some(b) = &s.page_borders {
                let sp = |e: &Option<Border>, none: f32| e.as_ref().map_or(none, |x| x.space);
                let (x0, x1, y0, y1) = match s.page_borders_relative_to {
                    BordersFrom::Page => {
                        (sp(&b.left, 24.0), s.page_width - sp(&b.right, 24.0), sp(&b.top, 24.0), s.page_height - sp(&b.bottom, 24.0))
                    }
                    BordersFrom::Text => {
                        (body.x - sp(&b.left, 0.0), body.right() + sp(&b.right, 0.0), body_top - sp(&b.top, 0.0), body_bottom + sp(&b.bottom, 0.0))
                    }
                };
                let half = |e: &Option<Border>| borders::half(e.as_ref());
                let (from, to) = (x0 - half(&b.left), x1 + half(&b.right));
                // One line ends at the middle of those it meets, several at the far side.
                let past = |e: &Option<Border>| if e.as_ref().is_some_and(borders::several) { half(e) } else { 0.0 };
                let (head, foot) = (y0 - past(&b.top), y1 + past(&b.bottom));
                let (sides, ends) = ((b.left.as_ref(), b.right.as_ref()), (b.top.as_ref(), b.bottom.as_ref()));
                for (edge, e, a, bb, corners) in [
                    (borders::Edge::Top, &b.top, (from, y0), (to, y0), sides),
                    (borders::Edge::Bottom, &b.bottom, (from, y1), (to, y1), sides),
                    (borders::Edge::Left, &b.left, (x0, head), (x0, foot), ends),
                    (borders::Edge::Right, &b.right, (x1, head), (x1, foot), ends),
                ] {
                    let Some(e) = e.clone().filter(Border::is_visible) else { continue };
                    if borders::several(&e) {
                        let flat = matches!(edge, borders::Edge::Top | borders::Edge::Bottom);
                        let (across, along) = if flat { (a.1, (a.0, bb.0)) } else { (a.0, (a.1, bb.1)) };
                        decor.extend(borders::rules(edge, across - borders::extent(&e) / 2.0, along, corners, &e));
                    } else {
                        decor.push(Placed::Rule { x0: a.0, y0: a.1, x1: bb.0, y1: bb.1, border: e });
                    }
                }
            }
        }
        self.page_items_start = decor.len();
        self.region = ColumnRegion::start(s, body_top, decor.len(), self.web);
        self.page_vertical_align = s.vertical_align;
        self.pages.push(Page { w, h, section: self.sect_idx, number: self.number, body, first_block, items: decor, ..Default::default() });
        self.col = 0;
        self.cols = s.column_boxes();
        self.top = body_top;
        self.mid_page = false;
        self.orig_bottom = body_bottom;
        let balanced = self.balance_at.filter(|(at, _)| *at + 1 == self.pages.len());
        self.limit = balanced.map_or(f32::MAX, |(_, bottom)| bottom.max(body_top + 1.0));
        self.stays = false;
        self.start_column(ctx);
    }
    /// Ends the current page's column region: lines between its columns (Layout › Columns › Line
    /// between), each beside a column that holds something. A region
    /// the page ends runs from its top to the bottom margin; one a continuous section break ends
    /// (`Some(bottom)`), to the bottom of its tallest column.
    fn end_region(&mut self, continued: Option<f32>) {
        let region = std::mem::take(&mut self.region);
        if !region.separator {
            return;
        }
        let Some(page) = self.pages.last_mut() else { return };
        let items = page.items.get(region.start..).unwrap_or(&[]);
        let bottom = match continued {
            // The columns' text: below it, the space after their last paragraphs and the mark
            // ending the section take no part.
            Some(y) => items.iter().filter(|it| region_content(it) && !is_mark(&self.marks, it)).map(|it| v_span(it).1).reduce(f32::max).unwrap_or(y),
            None => region.bottom,
        };
        let mut rules = Vec::new();
        // (What reaches over from the column before, a table wider than that, fills no column.)
        for pair in region.cols.windows(2).take(self.col) {
            let [(ax, aw), (bx, bw)] = pair else { continue };
            let (left, right) = (region.x + bx, region.x + bx + bw);
            let filled = items.iter().filter(|it| region_content(it)).any(|it| item_left(it).is_some_and(|x| x >= left - 0.5 && x < right));
            if filled && bottom > region.top {
                // In the middle between the two, its width on the side of the first.
                let middle = if ax < bx { (ax + aw + bx) / 2.0 } else { (bx + bw + ax) / 2.0 };
                let x = region.x + middle;
                rules.push(Placed::Rule { x0: x, y0: region.top, x1: x, y1: bottom, border: Border::single(0.5) });
            }
        }
        page.items.extend(rules);
    }
    fn col_x(&self) -> f32 {
        self.sect.margin_left + self.sect.gutter + self.cols.get(self.col).map(|c| c.0).unwrap_or(0.0)
    }
    fn col_w(&self) -> f32 {
        self.cols.get(self.col).map(|c| c.1).unwrap_or_else(|| self.sect.text_width())
    }
    /// The paper left and right of the current column.
    fn margins(&self) -> (f32, f32) {
        let left = self.col_x();
        (left, self.sect.page_width - left - self.col_w())
    }
    fn at_top(&self) -> bool {
        self.y <= self.top + 0.01 && !(self.mid_page && self.cols.len() <= 1)
    }
    /// Move to the next column or page.
    fn advance(&mut self, ctx: &mut Ctx, block: usize, body_top: f32) {
        if self.col + 1 < self.cols.len() {
            self.end_column();
            self.col += 1;
            self.start_column(ctx);
        } else {
            self.new_page(ctx, block, body_top);
        }
    }
    fn page(&mut self) -> Option<&mut Page> {
        self.pages.last_mut()
    }

    /// The state of the current page, to place a section on it again (see [`balance_columns`]).
    fn snapshot(&self) -> PageSnapshot {
        let page = self.pages.len().checked_sub(1);
        PageSnapshot {
            pages: self.pages.len(),
            page: page.and_then(|i| self.pages.get(i)).cloned(),
            floats: page.and_then(|i| self.floats.get(&i)).cloned(),
            notes: self.notes.clone(),
            carry: self.carry.clone(),
            feet: self.feet.clone(),
            feet_top: self.feet_top,
            excl: self.excl.clone(),
            float_tables: self.float_tables.clone(),
            apart: self.apart.clone(),
            prev: self.prev.clone(),
            col: self.col,
            y: self.y,
            top: self.top,
            bottom: self.bottom,
            orig_bottom: self.orig_bottom,
            limit: self.limit,
            number: self.number,
            line_no: self.line_no,
            page_items_start: self.page_items_start,
            column_items_start: self.column_items_start,
            mid_page: self.mid_page,
            after_break: self.after_break,
            region: self.region.clone(),
            page_vertical_align: self.page_vertical_align,
        }
    }

    fn restore(&mut self, s: &PageSnapshot) {
        self.pages.truncate(s.pages);
        if let (Some(page), Some(last)) = (&s.page, self.pages.last_mut()) {
            *last = page.clone();
        }
        let current = s.pages.saturating_sub(1);
        self.floats.retain(|k, _| *k < current);
        if let Some(f) = &s.floats {
            self.floats.insert(current, f.clone());
        }
        self.notes = s.notes.clone();
        self.carry = s.carry.clone();
        self.feet = s.feet.clone();
        (self.feet_top, self.limit, self.column_items_start) = (s.feet_top, s.limit, s.column_items_start);
        self.excl = s.excl.clone();
        self.float_tables = s.float_tables.clone();
        self.apart = s.apart.clone();
        self.prev = s.prev.clone();
        (self.col, self.y, self.top, self.bottom, self.orig_bottom) = (s.col, s.y, s.top, s.bottom, s.orig_bottom);
        (self.number, self.line_no, self.page_items_start, self.mid_page) = (s.number, s.line_no, s.page_items_start, s.mid_page);
        self.after_break = s.after_break;
        self.region = s.region.clone();
        self.page_vertical_align = s.page_vertical_align;
    }
}

/// [`PageBuilder`] state on one page, before a section was placed there.
struct PageSnapshot {
    pages: usize,
    page: Option<Page>,
    floats: Option<Vec<Layered>>,
    notes: Vec<NoteBox>,
    carry: Vec<NoteBox>,
    feet: Vec<Placed>,
    feet_top: f32,
    excl: Vec<(Rect, para::Clear)>,
    float_tables: Vec<Rect>,
    apart: Apart,
    prev: Option<(String, bool, f32)>,
    col: usize,
    y: f32,
    top: f32,
    bottom: f32,
    orig_bottom: f32,
    limit: f32,
    number: u32,
    line_no: Option<u32>,
    page_items_start: usize,
    column_items_start: usize,
    mid_page: bool,
    after_break: bool,
    region: ColumnRegion,
    page_vertical_align: kition_doc_doc::props::VAlign,
}

/// The walk state a section's placement changes besides the page.
struct WalkSnapshot {
    counters: kition_doc_doc::numbering::Counters,
    fields: FieldCtx,
    eq_count: u32,
}

impl Ctx<'_> {
    fn snapshot(&self) -> WalkSnapshot {
        WalkSnapshot { counters: self.counters.clone(), fields: self.fields.clone(), eq_count: self.eq_count }
    }
    fn restore(&mut self, s: &WalkSnapshot) {
        self.counters = s.counters.clone();
        self.fields = s.fields.clone();
        self.eq_count = s.eq_count;
    }
}

/// Places blocks `first..=last` of a section.
///
/// A floating object may reach back into an earlier column of its page, or above its paragraph:
/// the text there wraps around it too. The page is then placed again from its first block, with the
/// object where it is ([`PageBuilder::seeds`]), up to the next such object, whose place follows
/// from where that leaves its anchor. The objects placed before it stay where they are too: only
/// their text moves. Where the object leaves its own paragraph no room on the page, the page stays
/// as it was and the paragraph starts the next one.
fn place_blocks(ctx: &mut Ctx, pb: &mut PageBuilder, first: usize, last: usize, body_top: f32) {
    // The places are known for the blocks as they lie now: a section placed again finds its own.
    pb.seeds.retain(|(block, _), _| !(first..=last).contains(block));
    pb.reach_back.retain(|(block, _), _| !(first..=last).contains(block));
    pb.standing.retain(|(block, _), _| !(first..=last).contains(block));
    let mut watched =
        !pb.web && (first..=last).any(|block| matches!(ctx.doc.body.get(block).map(AsRef::as_ref), Some(Block::Para(p)) if wraps_text(p)));
    // Where the page being filled starts: the block its first text belongs to, before its placement.
    let mut start = watched.then(|| (first, pb.snapshot(), ctx.snapshot()));
    let mut again = 0;
    let mut tried: Vec<Tried> = Vec::new();
    // The blocks that start the next page for their objects.
    let mut next_page: Vec<usize> = Vec::new();
    let mut block = first;
    while block <= last {
        let Some(b) = ctx.doc.body.get(block) else { break };
        let pages = pb.pages.len();
        let mut before = watched.then(|| (pb.snapshot(), ctx.snapshot()));
        if next_page.contains(&block) && !pb.stays {
            if pb.col + 1 < pb.cols.len() {
                pb.end_column();
                pb.col = pb.cols.len() - 1;
                pb.start_column(ctx);
            }
            pb.y = pb.foot();
        }
        match &**b {
            Block::Para(p) => place_para(ctx, pb, p, block, last, body_top),
            Block::Table(t) => place_table(ctx, pb, t, block, last, body_top),
        }
        // Objects that leave their paragraph no room on their page are on the next one.
        if let Some(at) = tried.iter().position(|tried| tried.block == block) {
            let stays = |page: usize| pb.standing.iter().any(|(key, spot)| key.0 == block && spot.0 == page);
            let left = tried.get(at).is_some_and(|tried| !stays(tried.page));
            let trial = tried.drain(at..).next();
            if let Some(trial) = trial.filter(|_| left) {
                pb.restore(&trial.before.0);
                ctx.restore(&trial.before.1);
                pb.seeds = trial.seeds;
                next_page = trial.next_page;
                next_page.push(block);
                continue;
            }
        }
        // Its objects that reach back, unless the page was placed with them where they are.
        let found: ReachBack = if watched {
            let known = |key: &(usize, usize), page: usize| pb.seeds.get(key).is_some_and(|seed| seed.0 == page);
            pb.reach_back.iter().filter(|(key, spot)| key.0 == block && !known(key, spot.0)).map(|(key, spot)| (*key, *spot)).collect()
        } else {
            ReachBack::new()
        };
        let here = found.values().next().map(|spot| spot.0);
        if pb.pages.len() > pages
            && here.is_none_or(|page| page >= pages)
            && let Some((page, walk)) = before.take()
        {
            start = Some((block, page, walk));
        }
        if let (Some(here), Some((from, page, walk))) = (here, &start) {
            if let Some(before) = before.take().filter(|_| *from < block) {
                tried.push(Tried { block, page: here, before, seeds: pb.seeds.clone(), next_page: next_page.clone() });
            }
            pb.seeds
                .extend(pb.standing.iter().filter(|(key, spot)| (*from..block).contains(&key.0) && spot.0 == here).map(|(key, spot)| (*key, *spot)));
            pb.seeds.extend(found);
            pb.restore(page);
            ctx.restore(walk);
            // The page is begun already: a section that starts on it, or goes on there.
            if pb.pages.len() > here {
                pb.join_seeds(here);
            }
            block = *from;
            again += 1;
            watched = again < MAX_PAGES_AGAIN;
            continue;
        }
        block += 1;
    }
}

/// A page being placed again for the objects of `block` that reach back on page `page`, and what was
/// known before that: the state before the block, the objects kept in place and the blocks that
/// start the next page ([`place_blocks`]).
struct Tried {
    block: usize,
    page: usize,
    before: (PageSnapshot, WalkSnapshot),
    seeds: ReachBack,
    next_page: Vec<usize>,
}

/// How many times a section's pages are placed again for objects reaching back ([`place_blocks`]).
const MAX_PAGES_AGAIN: usize = 2000;

/// Whether paragraph `p` holds a floating object that text goes around.
fn wraps_text(p: &Paragraph) -> bool {
    p.objects.iter().any(|o| floating(o).is_some_and(|(_, _, float)| !matches!(float.wrap, Wrap::Inline | Wrap::BehindText | Wrap::InFrontOfText)))
}

/// Paragraph splits on the current page (in its items from `from` on) that break the paragraph's
/// own rules: a paragraph kept together split anyway, or a one-line piece of a paragraph under
/// widow control. Splits at explicit column and page breaks are the paragraph's own.
fn broken_splits(pb: &PageBuilder, from: usize) -> usize {
    let Some(page) = pb.pages.last() else { return 0 };
    let mut pieces: HashMap<&Path, Vec<(&ParaLayout, usize, usize)>> = HashMap::new();
    for it in page.items.iter().skip(from) {
        if let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } = it {
            pieces.entry(path).or_default().push((para, *l0, *l1));
        }
    }
    let mut broken = 0;
    for parts in pieces.values().filter(|parts| parts.len() > 1) {
        for pair in parts.windows(2) {
            let [(para, a0, a1), (_, b0, b1)] = pair else { continue };
            let forced =
                a1.checked_sub(1).and_then(|k| para.lines.get(k)).is_some_and(|l| matches!(l.end, LineEnd::ColumnBreak | LineEnd::PageBreak));
            if forced {
                continue;
            }
            let single = a1.saturating_sub(*a0) == 1 || b1.saturating_sub(*b0) == 1;
            if para.rp.keep_lines || (para.rp.widow_control && para.lines.len() >= 2 && single) {
                broken += 1;
            }
        }
    }
    broken
}

/// Columns before a continuous section break are balanced: a multi-column section that ends on
/// the page it started on is placed again with the lowest column bottom that still holds it on
/// that page, so its columns end level, and the next section starts below the tallest one
/// (ECMA-376 Part 1, §17.6.22: the next section continues on the same page). The section's own
/// placement rules (keep with next, widow control, column breaks) apply at every trial bottom.
fn balance_columns(ctx: &mut Ctx, pb: &mut PageBuilder, first: usize, last: usize, body_top: f32, page: &PageSnapshot, walk: &WalkSnapshot) {
    if pb.cols.len() < 2 || pb.web {
        return;
    }
    if pb.pages.len() != page.pages {
        balance_last_page(ctx, pb, first, last, body_top, page, walk);
        return;
    }
    let items = page.page.as_ref().map_or(0, |p| p.items.len());
    let first_end = pb.first_end.unwrap_or(page.y);
    // A lower bottom may only split paragraphs as their own rules allow (as the section's
    // unbalanced placement did): never a paragraph kept together, nor leaving a single line of
    // a paragraph under widow control.
    let allowed = broken_splits(pb, items);
    let fits = |ctx: &mut Ctx, pb: &mut PageBuilder, bottom: f32| {
        pb.restore(page);
        ctx.restore(walk);
        pb.limit = bottom;
        pb.bottom = bottom.min(page.bottom);
        place_blocks(ctx, pb, first, last, body_top);
        pb.pages.len() == page.pages && broken_splits(pb, items) <= allowed
    };
    // The lowest bottom that holds the section on this page, and its first line with the space after it.
    let (mut lo, mut hi) = (first_end.min(page.bottom), page.bottom);
    for _ in 0..24 {
        if hi - lo <= BALANCE_EDGE {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if fits(ctx, pb, mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if !fits(ctx, pb, hi) {
        // Only possible if placement isn't monotonic in the bottom: place it as before.
        pb.restore(page);
        ctx.restore(walk);
        place_blocks(ctx, pb, first, last, body_top);
        return;
    }
    let own = pb.pages.last().and_then(|p| p.items.get(items..)).unwrap_or(&[]);
    let foot = balanced_foot(pb, own.iter()).max(first_end);
    end_balanced(pb, foot);
}

/// How much lower than it has to be the bottom of balanced columns may be, points: less than what the same
/// lines beside each other differ by.
const BALANCE_EDGE: f32 = 0.05;

/// Where a balanced section ends: below the tallest of its columns, which hold `items`. The spaces after
/// their last paragraphs, the line of a column break and the empty paragraph that only ends the section (see
/// `place_para`) take no room there.
fn balanced_foot<'a>(pb: &PageBuilder, items: impl Iterator<Item = &'a Placed>) -> f32 {
    let spaced = pb.prev.as_ref().map_or(0.0, |(_, _, after)| *after);
    let bottom = |it: &Placed| match it {
        Placed::Lines { para, l0, l1, y, .. } => {
            let broken = l1.checked_sub(1).and_then(|k| para.lines.get(k)).is_some_and(|l| l.end == LineEnd::ColumnBreak && l.c1 <= l.c0 + 1);
            let end = if broken { l1 - 1 } else { *l1 };
            (end > *l0).then(|| item_bottom(*y, para, *l0, end)).flatten()
        }
        _ => Some(v_span(it).1),
    };
    items.filter(|it| !is_mark(&pb.marks, it)).filter_map(bottom).fold(pb.y - spaced, f32::max)
}

/// The columns are balanced and end at `foot`: what comes goes on there.
fn end_balanced(pb: &mut PageBuilder, foot: f32) {
    pb.limit = f32::MAX;
    pb.bottom = pb.orig_bottom - pb.notes_h();
    pb.y = foot;
    if let Some(mark) = pb.mark_end.take() {
        pb.prev = Some(mark);
    }
}

/// [`balance_columns`] for a section that runs on to later pages: its last page is balanced,
/// the section placed again from its start with that page's columns ending at the lowest bottom
/// that still holds the rest of it there.
fn balance_last_page(ctx: &mut Ctx, pb: &mut PageBuilder, first: usize, last: usize, body_top: f32, page: &PageSnapshot, walk: &WalkSnapshot) {
    let target = pb.pages.len().saturating_sub(1);
    let natural = pb.bottom;
    let top = pb.top;
    let allowed = broken_splits(pb, 0);
    let fits = |ctx: &mut Ctx, pb: &mut PageBuilder, bottom: f32| {
        pb.restore(page);
        ctx.restore(walk);
        pb.balance_at = Some((target, bottom));
        place_blocks(ctx, pb, first, last, body_top);
        pb.balance_at = None;
        pb.pages.len() == target + 1 && broken_splits(pb, 0) <= allowed
    };
    let (mut lo, mut hi) = (top, natural);
    for _ in 0..24 {
        if hi - lo <= BALANCE_EDGE {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if fits(ctx, pb, mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if !fits(ctx, pb, hi) {
        pb.restore(page);
        ctx.restore(walk);
        place_blocks(ctx, pb, first, last, body_top);
        return;
    }
    let items = pb.pages.last().map_or(&[][..], |p| &p.items);
    let foot = balanced_foot(pb, items.iter().filter(|it| region_content(it)));
    end_balanced(pb, foot);
}

/// Lay out the whole document.
pub fn layout(doc: &Document, cache: &mut LayoutCache, opts: &LayoutOptions) -> DocLayout {
    // Faces added since the last layout (a font the host lent, one of the package) change how text
    // measures: its paragraphs are laid out again. Faces a layout loads itself (an installed
    // fallback) count as known once it ends.
    let fonts = kition_doc_fonts::FontDb::global().revision();
    if cache.fonts != fonts {
        cache.paras.clear();
        if let Some(peek) = cache.peek.as_mut() {
            peek.paras.clear();
        }
    }
    let laid = layout_passes(doc, cache, opts);
    cache.fonts = kition_doc_fonts::FontDb::global().revision();
    laid
}

/// [`layout`] with the paragraph cache as it is.
///
/// Footnotes numbered from the start on each page need the pages they are on, which their numbers'
/// widths can change: the pages are laid out again with the numbers they give until those hold, a
/// few times at most (then the last numbers stand, the same at the references and the notes).
fn layout_passes(doc: &Document, cache: &mut LayoutCache, opts: &LayoutOptions) -> DocLayout {
    let t0 = now_ms();
    let mut numbers = note_numbers(doc, opts.hide_deleted, &NotePages::new());
    let mut laid = layout_numbered(doc, cache, opts, &numbers);
    if numbers.is_empty() || !note_numbers::by_page(doc) {
        return laid;
    }
    for _ in 0..MAX_NOTE_NUMBER_PASSES {
        let next = note_numbers(doc, opts.hide_deleted, &footnote_pages(doc, &laid));
        if next == numbers {
            break;
        }
        numbers = next;
        laid = layout_numbered(doc, cache, opts, &numbers);
    }
    DocLayout { ms: now_ms() - t0, ..laid }
}

/// How many times the pages are laid out again for footnotes numbered from the start on each page.
const MAX_NOTE_NUMBER_PASSES: usize = 4;

/// The document laid out with its notes numbered `notes`.
fn layout_numbered(doc: &Document, cache: &mut LayoutCache, opts: &LayoutOptions, notes: &HashMap<u32, u32>) -> DocLayout {
    let t0 = now_ms();
    let env = env_hash(doc, opts);
    if env != cache.env {
        cache.paras.clear();
        cache.env = env;
    }
    cache.used.clear();
    let peek_env = env_hash(doc, &lookahead::options(opts));
    let peek = cache.peek.get_or_insert_with(Default::default);
    if peek_env != peek.env {
        peek.paras.clear();
        peek.env = peek_env;
    }
    peek.used.clear();
    let notes_hash = hash_of(&{
        let mut v: Vec<_> = notes.iter().map(|(a, b)| (*a, *b)).collect();
        v.sort();
        v
    });
    let mut ctx = Ctx {
        doc,
        cache,
        opts,
        counters: Counters::default(),
        fields: FieldCtx {
            page: 1,
            pages: 1,
            section_pages: 1,
            section: 1,
            notes: Arc::new(notes.clone()),
            title: doc.properties.title.as_str().into(),
            author: doc.properties.author.as_str().into(),
            ..Default::default()
        },
        notes_hash,
        numbers: HashMap::new(),
        eq_count: 0,
        grid_pitch: None,
        char_grid: None,
        cells: None,
        vertical: false,
        margins: None,
        gone: false,
        upright: para::Upright::default(),
        kern_marks: doc.kerns_punctuation(),
        held: para::Held::Page,
        boxes: kition_doc_doc::BoxBudget::default(),
        table_starts: HashMap::new(),
    };
    let sections = doc.sections();
    let web = opts.view != ViewMode::Print;
    let default_sect = SectionProps::default();
    let mut web_sect;
    let first_sect = match sections.first() {
        Some((_, s)) => *s,
        None => &default_sect,
    };
    let sect_ref = if web {
        web_sect = first_sect.clone();
        web_sect.page_width = opts.web_width.max(144.0);
        web_sect.margin_left = 18.0;
        web_sect.margin_right = 18.0;
        web_sect.margin_top = 18.0;
        web_sect.gutter = 0.0;
        web_sect.columns = Default::default();
        &web_sect
    } else {
        first_sect
    };
    // Turned sections are laid out on their page turned upright (see `turned_frame`).
    let frames: Vec<Option<SectionProps>> = sections.iter().map(|(_, s)| (!web).then(|| turned_frame(s)).flatten()).collect();
    let palette = doc.palette();
    let mut pb = PageBuilder {
        pages: Vec::new(),
        floats: HashMap::new(),
        sect: sect_ref,
        sect_idx: 0,
        col: 0,
        cols: Vec::new(),
        y: 0.0,
        top: 0.0,
        bottom: 0.0,
        number: 0,
        next_number: None,
        web,
        notes: Vec::new(),
        carry: Vec::new(),
        feet: Vec::new(),
        feet_top: f32::MAX,
        orig_bottom: 0.0,
        limit: f32::MAX,
        stays: false,
        prev: None,
        excl: Vec::new(),
        para_excl: Vec::new(),
        apart: Apart::default(),
        balance_at: None,
        first_end: None,
        mark_end: None,
        marks: doc
            .body
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(&***b, Block::Para(p) if (p.section.is_some() && p.text.is_empty()) || only_breaks_page(doc, p)))
            .map(|(i, _)| i)
            .collect(),
        paper: palette.opt(doc.settings.page_color.as_ref()).unwrap_or(Rgb::WHITE),
        palette,
        float_tables: Vec::new(),
        line_no: None,
        page_items_start: 0,
        column_items_start: 0,
        section_first: 0,
        next_continuous: false,
        mid_page: false,
        after_break: false,
        footer_tops: [f32::MAX; 3],
        page_areas: Default::default(),
        even_top: None,
        even_odd: doc.settings.even_odd_headers,
        section_start: false,
        region: ColumnRegion::default(),
        page_vertical_align: kition_doc_doc::props::VAlign::Top,
        seeds: HashMap::new(),
        reach_back: HashMap::new(),
        standing: HashMap::new(),
        pin_shift: HashMap::new(),
    };
    let mut block = 0usize;
    for (si, (end, sect)) in sections.iter().enumerate() {
        let frame = frames.get(si).and_then(Option::as_ref);
        let sect: &SectionProps = if web { sect_ref } else { frame.unwrap_or(sect) };
        pb.sect = sect;
        pb.sect_idx = si;
        ctx.grid_pitch = if web { None } else { sect.grid.as_ref().and_then(|grid| grid.line_pitch_points()) };
        // Characters snap to the grid by the default paragraph style's size.
        let normal = doc.styles.resolve_char_in(None, None, &CharProps::default());
        ctx.char_grid = if web { None } else { sect.grid.as_ref().and_then(|grid| grid.char_grid(normal.size)) };
        ctx.cells = if web { None } else { sect.grid.clone().map(|grid| (grid, normal.size, normal.spacing)) };
        ctx.vertical = frame.is_some();
        // A turned section's headers and footers stay upright, clear of its turned body.
        let headers = shown_set(&sections, si, |s| s.headers);
        let body_top = if web || frame.is_some() { sect.margin_top } else { body_top_for(&mut ctx, sect, headers.default) };
        let first_top = if web || frame.is_some() || !sect.title_page { body_top } else { body_top_for(&mut ctx, sect, headers.first) };
        pb.even_top =
            if web || frame.is_some() || !pb.even_odd { None } else { Some(body_top_for(&mut ctx, sect, headers.even.or(headers.default))) };
        if frame.is_some() {
            pb.footer_tops = [f32::MAX; 3];
            pb.page_areas = Default::default();
        } else if !web {
            let footers = shown_set(&sections, si, |s| s.footers);
            let shown = [
                (headers.default, footers.default),
                (headers.even.or(headers.default), footers.even.or(footers.default)),
                (headers.first, footers.first),
            ];
            pb.footer_tops = shown.map(|(_, footer)| footer_top_for(&mut ctx, sect, footer));
            for (kind, (header, footer)) in shown.into_iter().enumerate() {
                let (even, foot) = (kind == 1, pb.footer_tops[kind]);
                pb.page_areas[kind] = story_areas(&mut ctx, sect, header, sect.header, even);
                pb.page_areas[kind].extend(story_areas(&mut ctx, sect, footer, foot, even));
            }
        }
        pb.section_start = true;
        let restart = sect.page_number_start;
        if sect.line_numbers.as_ref().is_some_and(|l| l.restart == kition_doc_doc::section::LineNumberRestart::Section) {
            pb.line_no = None;
        }
        let start = if si == 0 { SectionStart::NextPage } else { start_of(&sections, si) };
        if web && si > 0 {
            // one long page
        } else if pb.pages.is_empty() || start != SectionStart::Continuous {
            if restart.is_some() {
                pb.next_number = restart;
            }
            pb.new_page(&mut ctx, block, first_top);
            if !web && matches!(start, SectionStart::EvenPage | SectionStart::OddPage) {
                let want_even = start == SectionStart::EvenPage;
                if pb.number.is_multiple_of(2) != want_even {
                    if let Some(page) = pb.pages.last_mut() {
                        page.blank = true;
                    }
                    pb.new_page(&mut ctx, block, body_top);
                }
            }
        } else if pb.y >= pb.bottom.min(pb.feet_top) - 0.01 {
            // Continuous, but the page is full: the section starts the next page.
            pb.new_page(&mut ctx, block, body_top);
        } else {
            // Continuous: new column layout below the current text.
            let y = pb.y;
            let columns = pb.cols.len().max(sect.column_boxes().len());
            pb.change_columns(sect, |id, width| note_box(&mut ctx, id, width));
            pb.end_region(Some(y));
            let start = pb.pages.last().map_or(0, |page| page.items.len());
            pb.region = ColumnRegion::start(sect, y, start, web);
            pb.cols = sect.column_boxes();
            pb.col = 0;
            pb.mid_page = pb.y > pb.pages.last().map_or(pb.y, |p| p.body.y) + 0.01;
            pb.top = pb.y;
            if columns > 1 {
                pb.open_column();
            }
        }
        let last = (*end).min(doc.body.len().saturating_sub(1));
        pb.section_first = block;
        pb.next_continuous = !web && si + 1 < sections.len() && start_of(&sections, si + 1) == SectionStart::Continuous;
        let balance = pb.next_continuous && sect.columns.count > 1;
        let before = balance.then(|| (pb.snapshot(), ctx.snapshot()));
        if block <= last {
            (pb.first_end, pb.mark_end) = (None, None);
            place_blocks(&mut ctx, &mut pb, block, last, body_top);
            if let Some((page, walk)) = &before {
                balance_columns(&mut ctx, &mut pb, block, last, body_top, page, walk);
            }
        }
        block = block.max(last + 1);
    }
    if pb.pages.is_empty() {
        pb.new_page(&mut ctx, 0, sect_ref.margin_top);
    }
    // Endnotes after the last paragraph.
    let endnotes: Vec<u32> = {
        let mut ids: Vec<(u32, u32)> = ctx
            .fields
            .notes
            .iter()
            .filter(|(id, _)| doc.parts.get(id).is_some_and(|p| p.kind == kition_doc_doc::PartKind::Endnote))
            .map(|(a, b)| (*b, *a))
            .collect();
        ids.sort();
        ids.into_iter().map(|(_, id)| id).collect()
    };
    if !web {
        place_endnotes(&mut ctx, &mut pb, endnotes, block);
    }
    pb.end_column();
    // Footnotes still continuing after the last column get more columns and pages of their own. Each takes
    // at least a line of the first note, so this ends; the cap is a backstop.
    let last_block = doc.body.len().saturating_sub(1);
    for _ in 0..MAX_NOTE_PAGES {
        if pb.carry.is_empty() {
            break;
        }
        let top = pb.top;
        pb.advance(&mut ctx, last_block, top);
        pb.end_column();
    }
    pb.carry.clear();
    pb.end_page();
    let mut pages = pb.pages;
    for (i, floats) in pb.floats {
        if let Some(page) = pages.get_mut(i) {
            stack_floats(page, floats);
        }
    }
    for page in &mut pages {
        if let Some((_, sect)) = sections.get(page.section).filter(|_| frames.get(page.section).is_some_and(Option::is_some)) {
            turn_page(page, sect);
        }
    }
    if web && let Some(p) = pages.first_mut() {
        let bottom = p
            .items
            .iter()
            .filter_map(|it| if let Placed::Lines { y, para, l0, l1, .. } = it { item_bottom(*y, para, *l0, *l1) } else { None })
            .fold(0.0f32, f32::max);
        p.h = bottom + 36.0;
    }
    if !web {
        headers_footers(&mut ctx, &mut pages, &sections);
    }
    // Evict paragraph layouts that weren't used this pass if the cache grew large.
    ctx.cache.evict();
    if let Some(peek) = ctx.cache.peek.as_mut() {
        peek.evict();
    }
    let mut index: HashMap<(StoryRef, Path), Vec<(usize, usize)>> = HashMap::new();
    for (pi, p) in pages.iter().enumerate() {
        for (ii, it) in p.items.iter().enumerate() {
            if let Placed::Lines { story, path, .. } = it {
                index.entry((*story, path.clone())).or_default().push((pi, ii));
            }
        }
    }
    DocLayout { pages, index, ms: now_ms() - t0, text_boxes: ctx.boxes.total() }
}

/// The page a turned section (`w:textDirection` on its `sectPr`) is laid out on: its page turned
/// so that its lines run across, the margins turning with it. `None` for an upright section.
fn turned_frame(s: &SectionProps) -> Option<SectionProps> {
    let mut f = s.clone();
    (f.page_width, f.page_height) = (s.page_height, s.page_width);
    // The frame's left, right, top and bottom margins: where its lines start and end, and the
    // side they stack from.
    [f.margin_left, f.margin_right, f.margin_top, f.margin_bottom] = match s.text_direction {
        TextDirection::Horizontal => return None,
        TextDirection::Down => [s.margin_top, s.margin_bottom, s.margin_right + s.gutter, s.margin_left],
        TextDirection::Up => [s.margin_bottom, s.margin_top, s.margin_left + s.gutter, s.margin_right],
    };
    f.gutter = 0.0;
    f.page_borders = None;
    Some(f)
}

/// Turn a page laid out on its section's turned frame (see [`turned_frame`]) onto the paper.
fn turn_page(page: &mut Page, sect: &SectionProps) {
    let (x, y) = match sect.text_direction {
        TextDirection::Horizontal => return,
        TextDirection::Down => (sect.page_width, 0.0),
        TextDirection::Up => (0.0, sect.page_height),
    };
    for it in &mut page.items {
        it.turn(sect.text_direction, x, y);
    }
    page.body = turn_rect(sect.text_direction, x, y, page.body);
    (page.w, page.h) = (sect.page_width, sect.page_height);
}

fn item_bottom(y: f32, para: &ParaLayout, l0: usize, l1: usize) -> Option<f32> {
    let f = para.lines.get(l0)?;
    let l = para.lines.get(l1.checked_sub(1)?)?;
    Some(y + l.top + l.height - f.top)
}

/// How section `si` starts: as it says, but on a page of its own when its paper is another than that
/// of the section it would go on below. One without a block of its own has nothing to put there.
fn start_of(sections: &[(usize, &SectionProps)], si: usize) -> SectionStart {
    let Some((end, sect)) = sections.get(si) else { return SectionStart::NextPage };
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let same = |x: &SectionProps, y: &SectionProps| near(x.page_width, y.page_width) && near(x.page_height, y.page_height);
    let before = si.checked_sub(1).and_then(|before| sections.get(before));
    let another = before.is_some_and(|(before_end, before)| before_end < end && !same(before, sect));
    if sect.start == SectionStart::Continuous && another { SectionStart::NextPage } else { sect.start }
}

/// The headers or footers (`set`) the pages of section `si` show: its own, and those of earlier sections
/// where it has none.
fn shown_set(
    sections: &[(usize, &SectionProps)],
    si: usize,
    set: impl Fn(&SectionProps) -> kition_doc_doc::section::HeaderSet,
) -> kition_doc_doc::section::HeaderSet {
    let mut shown = kition_doc_doc::section::HeaderSet::default();
    for (_, section) in sections.get(..=si).into_iter().flatten().rev() {
        let own = set(section);
        shown.default = shown.default.or(own.default);
        shown.first = shown.first.or(own.first);
        shown.even = shown.even.or(own.even);
        if shown.default.is_some() && shown.first.is_some() && shown.even.is_some() {
            break;
        }
    }
    shown
}

/// What the body of a page keeps clear of around the floating objects and tables of a header or footer
/// whose text starts at `top`.
fn story_areas(ctx: &mut Ctx, sect: &SectionProps, story: Option<u32>, top: f32, even: bool) -> Vec<(Rect, para::Clear)> {
    let Some((id, part)) = story.and_then(|id| ctx.doc.parts.get(&id).map(|part| (id, part))) else { return Vec::new() };
    let floats = part.blocks.iter().any(|block| match &**block {
        Block::Para(p) => p.objects.iter().any(|o| floating(o).is_some()),
        Block::Table(t) => t.props.float.is_some(),
    });
    if !floats {
        return Vec::new();
    }
    let blocks = part.blocks.clone();
    let origin = (sect.margin_left + sect.gutter, top);
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let frame = PageFrame { sect, origin, even };
    let laid = off_grid(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, Some(frame), None));
    (ctx.counters, ctx.eq_count) = (counters, eq_count);
    laid.areas.into_iter().map(|(r, clear)| (Rect::new(r.x + origin.0, r.y + origin.1, r.w, r.h), clear)).collect()
}

/// Where body text starts: the top margin, or below the header if it's taller.
fn body_top_for(ctx: &mut Ctx, sect: &SectionProps, header: Option<u32>) -> f32 {
    let Some(id) = header else { return sect.margin_top };
    let Some(part) = ctx.doc.parts.get(&id) else { return sect.margin_top };
    let blocks = part.blocks.clone();
    // Placed as `headers_footers` draws it, so page-relative floats wrap the same way.
    let frame = PageFrame { sect, origin: (sect.margin_left + sect.gutter, sect.header), even: false };
    let h = off_grid(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, Some(frame), None).height);
    // The body starts right below a header that reaches past the top margin, no gap.
    sect.margin_top.max(sect.header + h)
}

/// Where a section's footer starts: its height up from the footer distance (`f32::MAX` without one).
fn footer_top_for(ctx: &mut Ctx, sect: &SectionProps, footer: Option<u32>) -> f32 {
    let Some(id) = footer else { return f32::MAX };
    let Some(part) = ctx.doc.parts.get(&id) else { return f32::MAX };
    let blocks = part.blocks.clone();
    let h = off_grid(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, None, None).height);
    sect.page_height - sect.footer - h
}

/// Lay out header or footer text: a section's document grid holds its body text only.
fn off_grid<T>(ctx: &mut Ctx, lay: impl FnOnce(&mut Ctx) -> T) -> T {
    let (lines, chars) = (ctx.grid_pitch.take(), ctx.char_grid.take());
    let laid = lay(ctx);
    (ctx.grid_pitch, ctx.char_grid) = (lines, chars);
    laid
}

/// Where a box of laid-out items sits on its page, for floating objects positioned relative to
/// the page or its margins.
#[derive(Clone, Copy)]
struct PageFrame<'a> {
    sect: &'a SectionProps,
    /// Page position of the box's (0, 0); (0, 0) for body text.
    origin: (f32, f32),
    /// An even page: inside and outside alignment and margins mirror (inside is right).
    even: bool,
}

/// Room a text box that fits its text keeps beyond its widest line, so the line laid out again in
/// it never wraps.
const FIT_SLACK: f32 = 0.1;

/// How often a text box that takes its size from its text is measured again at most.
const FIT_ROUNDS: usize = 4;

/// [`layout_box`] for measuring only: the list counters and equation numbers are left as they
/// were, so a text box measured before it is laid out numbers its lists from 1.
fn measure_box(ctx: &mut Ctx, story: StoryRef, blocks: &Blocks, width: f32, depth: usize) -> BoxLayout {
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let laid = layout_box(ctx, story, blocks, &[], width, None, depth, None, None);
    (ctx.counters, ctx.eq_count) = (counters, eq_count);
    laid
}

/// The way the text of an art text shape is bent to fill it.
fn warped(o: &InlineObject) -> Option<&kition_doc_doc::drawing::Geom> {
    let InlineObject::Shape { warp: Some(warp), .. } = o else { return None };
    warp.preset_name().is_some_and(kition_office_core::warp::is_warp).then_some(warp)
}

/// The size (`w` × `h`) an object is placed at: its own, or for a text box that fits its
/// text: unwrapped (`wrap="none"` with `a:spAutoFit`), its widest line and its
/// text's height within its margins; wrapped (`a:spAutoFit` alone), its own width and its text's
/// height. An unwrapped one of a VML drawing is as wide as its widest line in any case. Art text that isn't wrapped fills a shape as wide as its widest line, whatever width the
/// shape was given.
fn placed_size(ctx: &mut Ctx, o: &InlineObject, w: f32, h: f32, depth: usize) -> (f32, f32) {
    let InlineObject::Shape { story: Some(id), text: Some(_), .. } = o else { return (w, h) };
    let frame = text_frame(o, w, h);
    let vml = matches!(o, InlineObject::Shape { vml: Some(_), .. });
    let wide = !frame.wrap && warped(o).is_some() != vml;
    let Some(blocks) =
        ctx.doc.parts.get(id).filter(|p| (frame.resize || wide) && p.kind == kition_doc_doc::PartKind::TextBox).map(|p| p.blocks.clone())
    else {
        return (w, h);
    };
    if !ctx.boxes.enter(*id) {
        return (w, h);
    }
    let [il, it, ir, ib] = frame.insets;
    let as_wide = |text: f32| grown_to(w, text, |w| text_frame(o, w, h).insets.iter().step_by(2).sum());
    let as_tall = |w: f32, text: f32| grown_to(h, text, |h| text_frame(o, w, h).insets.iter().skip(1).step_by(2).sum());
    let size = if !frame.wrap {
        // Laid out unwrapped: wide enough for any line.
        let laid = measure_box(ctx, StoryRef::Part(*id), &blocks, MAX_FIT_WIDTH, depth + 1);
        let along = widest_line(&laid.items) + FIT_SLACK;
        if frame.turn().is_turned() {
            let w = if frame.resize { as_wide(laid.height) } else { w };
            (w, as_tall(w, along))
        } else {
            let w = as_wide(along);
            (w, if frame.resize { as_tall(w, laid.height) } else { h })
        }
    } else {
        // Its outline may leave less room beside the text the taller the text makes it: then that wraps again.
        let turned = frame.turn().is_turned();
        let mut size = (w, h);
        let mut beside = if turned { it + ib } else { il + ir };
        for _ in 0..FIT_ROUNDS {
            let along = if turned { h } else { w };
            let laid = measure_box(ctx, StoryRef::Part(*id), &blocks, (along - beside).max(12.0), depth + 1);
            size = if turned { (as_wide(laid.height), h) } else { (w, as_tall(w, laid.height)) };
            let [l, t, r, b] = text_frame(o, size.0, size.1).insets;
            let now = if turned { t + b } else { l + r };
            if now <= beside + 0.01 {
                break;
            }
            beside = now;
        }
        size
    };
    ctx.boxes.leave();
    size
}

/// How large a box is, which was `size`, that takes its size from `text` between `margins`, which depend on its
/// size: as large as those it had ask for, and larger where its own leave too little room for the text.
fn grown_to(size: f32, text: f32, margins: impl Fn(f32) -> f32) -> f32 {
    let first = text + margins(size);
    let mut grown = first;
    for _ in 0..64 {
        let next = text + margins(grown);
        if next <= grown + 0.005 {
            break;
        }
        grown = next;
        if !(0.0..=MAX_OBJECT).contains(&grown) {
            return first;
        }
    }
    grown
}

/// A floating object's width from its share of an area of the page (`wp14:sizeRelH`); else
/// its stored width `w`.
fn rel_width(float: &Float, sect: Option<&SectionProps>, w: f32) -> f32 {
    let (Some(rel), Some(s)) = (float.rel_width, sect) else { return w };
    let area = match rel.from {
        Anchor::Page => s.page_width,
        Anchor::LeftMargin | Anchor::InsideMargin => s.margin_left + s.gutter,
        Anchor::RightMargin | Anchor::OutsideMargin => s.margin_right,
        _ => s.text_width(),
    };
    let width = area * rel.share;
    if width.is_finite() && width > 0.0 { width.clamp(1.0, MAX_OBJECT) } else { w }
}

/// The width of the widest laid-out line in `items`: its indent, its number and its letters,
/// wherever its alignment set them.
fn widest_line(items: &[Placed]) -> f32 {
    let mut widest = 0.0f32;
    for item in items {
        let Placed::Lines { para, l0, l1, .. } = item else { continue };
        for (k, line) in para.lines.iter().enumerate().take(*l1).skip(*l0) {
            let (mut from, mut to) = if line.vis.is_empty() {
                (line.xs.first().copied().unwrap_or(line.left), line.end_x())
            } else {
                line.vis.iter().fold((f32::MAX, f32::MIN), |(from, to), v| (from.min(v.x), to.max(v.x + v.w)))
            };
            if let Some(label) = para.label.as_ref().filter(|_| k == 0) {
                (from, to) = (from.min(label.x), to.max(label.x + label.width));
            }
            widest = widest.max(line.left.min(from).max(0.0) + to - from);
        }
    }
    widest
}

/// The width a text box that fits its text is laid out in to measure its lines, points.
const MAX_FIT_WIDTH: f32 = 4000.0;

/// A floating (not inline) picture, chart or shape: its size and placement.
fn floating(o: &InlineObject) -> Option<(f32, f32, &Float)> {
    o.frame().filter(|(_, _, float)| float.wrap != Wrap::Inline)
}

/// Where a floating object goes, in the coordinates of the box `frame` places on the page.
/// `col` is the column (or cell) left edge and width, `y0` the anchor paragraph's top. Without a
/// frame (table cells, text boxes, notes) positions relative to the page or margins fall back
/// to the box itself.
/// `ys` is the anchor paragraph's top above its space before and its first line's top: an
/// offset from the paragraph is measured from the former, wherever the spacing puts the text.
fn float_rect(frame: Option<PageFrame>, col: (f32, f32), ys: (f32, f32), w: f32, h: f32, float: &Float) -> Rect {
    let (w, h) = (w.clamp(1.0, MAX_OBJECT), h.clamp(1.0, MAX_OBJECT));
    // Each axis: the reference area's start and extent, in page coordinates.
    let even = frame.is_some_and(|f| f.even);
    let page_x = |s: &SectionProps| {
        let left = s.margin_left + s.gutter;
        let (left_area, right_area) = ((0.0, left), (s.page_width - s.margin_right, s.margin_right));
        match float.h_rel {
            Anchor::Page => Some((0.0, s.page_width)),
            Anchor::Margin => Some((left, s.text_width())),
            Anchor::LeftMargin => Some(left_area),
            Anchor::RightMargin => Some(right_area),
            // Inside is the left margin on odd pages and the right one on even pages.
            Anchor::InsideMargin => Some(if even { right_area } else { left_area }),
            Anchor::OutsideMargin => Some(if even { left_area } else { right_area }),
            _ => None,
        }
    };
    let page_y = |s: &SectionProps| match float.v_rel {
        Anchor::Page => Some((0.0, s.page_height)),
        Anchor::Margin => Some((s.margin_top, s.page_height - s.margin_top - s.margin_bottom)),
        Anchor::TopMargin | Anchor::InsideMargin => Some((0.0, s.margin_top)),
        Anchor::BottomMargin | Anchor::OutsideMargin => Some((s.page_height - s.margin_bottom, s.margin_bottom)),
        _ => None,
    };
    let hx = frame.and_then(|f| page_x(f.sect).map(|(a, e)| (a - f.origin.0, e))).unwrap_or(col);
    let y0 = if float.v_rel == Anchor::Paragraph { ys.0 } else { ys.1 };
    let vy = frame.and_then(|f| page_y(f.sect).map(|(a, e)| (a - f.origin.1, e))).unwrap_or((y0, 0.0));
    // Inside and outside alignment mirror on even pages (ECMA-376 Part 1, ST_AlignH).
    let mirrored = |align: Option<FloatAlign>| match align {
        Some(FloatAlign::Inside) if even => Some(FloatAlign::End),
        Some(FloatAlign::Outside) if even => Some(FloatAlign::Start),
        other => other,
    };
    // An object is aligned with the room it takes past its frame: that of a turned one, and that for
    // its effects. An offset is its own frame's.
    let [left, above, right, below] = float.room(w, h);
    let aligned = |area: (f32, f32), offset: f32, size: f32, (before, after): (f32, f32), align: Option<FloatAlign>| match align {
        Some(_) => align_in(area, offset, before + size + after, mirrored(align)) + before,
        None => align_in(area, offset, size, None),
    };
    let mut y = aligned(vy, float.y, h, (above, below), float.v_align);
    // An object text wraps around, positioned from its paragraph or line, that would end below
    // the page is moved up to end at the page's bottom edge, when it fits on a page; one text
    // doesn't wrap around stays where it is put, past the page if so.
    if let Some(f) = frame
        && matches!(float.v_rel, Anchor::Paragraph | Anchor::Line)
        && !matches!(float.wrap, Wrap::BehindText | Wrap::InFrontOfText)
        && h <= f.sect.page_height
    {
        y = y.min(f.sect.page_height - f.origin.1 - h);
    }
    Rect::new(aligned(hx, float.x, w, (left, right), float.h_align), y, w, h)
}

/// Where an object of `size` starts on one axis of `area` (start, extent): at `offset` from the
/// area's start, or aligned in it when `align` is set.
fn align_in((start, extent): (f32, f32), offset: f32, size: f32, align: Option<FloatAlign>) -> f32 {
    match align {
        None => start + if offset.is_finite() { offset.clamp(-31_680.0, 31_680.0) } else { 0.0 },
        Some(FloatAlign::Start | FloatAlign::Inside) => start,
        Some(FloatAlign::Center) => start + (extent - size) / 2.0,
        Some(FloatAlign::End | FloatAlign::Outside) => start + extent - size,
    }
}

/// The areas text keeps clear of around a floating object at `r` (its rectangle grown by the
/// distances from text), each with whether text may only go above and below it; none when text
/// flows over or under the object. A tight or through wrap follows the object's wrap polygon,
/// so each line keeps clear of the polygon's span over the line's height,
/// sliced finely enough to follow it.
fn wrap_areas(r: Rect, float: &Float) -> Vec<(Rect, para::Clear)> {
    if matches!(float.wrap, Wrap::Inline | Wrap::BehindText | Wrap::InFrontOfText) {
        return Vec::new();
    }
    let d = |v: f32| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 };
    let (side, top, bottom) = (d(float.dist), d(float.dist_top), d(float.dist_bottom));
    let polygon = float.wrap_polygon.filter(|_| matches!(float.wrap, Wrap::Tight | Wrap::Through) && float.spin().deg == 0.0);
    if let Some(polygon) = polygon.filter(|_| r.w > 0.0 && r.h > 0.0 && r.h.is_finite() && r.w.is_finite()) {
        // Heights and widths in shares of the frame, flips undone.
        let unflip = |v: f32, flip: bool| if flip { 1.0 - v } else { v };
        let (v_top, v_bottom) = polygon.points().iter().fold((f32::MAX, f32::MIN), |(a, b), [_, y]| {
            let y = unflip(*y, float.flip_v);
            (a.min(y), b.max(y))
        });
        // The outline keeps text clear only by its distance at the sides (a tight text box's
        // 3.6 pt above and below lets the next line's text run beside it).
        let (top, bottom) = (0.0, 0.0);
        let (y0, y1) = (r.y + v_top * r.h - top, r.y + v_bottom * r.h + bottom);
        let slices = ((y1 - y0) / POLYGON_SLICE).ceil().clamp(0.0, 8000.0) as usize;
        let mut areas = Vec::with_capacity(slices);
        for k in 0..slices {
            let s0 = y0 + k as f32 * POLYGON_SLICE;
            let s1 = (s0 + POLYGON_SLICE).min(y1);
            // The polygon within the distances above and below of the slice.
            let (a, b) = (unflip((s0 - bottom - r.y) / r.h, float.flip_v), unflip((s1 + top - r.y) / r.h, float.flip_v));
            let Some((l, rr)) = polygon.span(a.min(b), a.max(b)) else { continue };
            let (l, rr) = (unflip(l, float.flip_h), unflip(rr, float.flip_h));
            let (x0, x1) = (r.x + l.min(rr) * r.w - side, r.x + l.max(rr) * r.w + side);
            let clear = if float.wrap == Wrap::Through { para::Clear::Through { above: s0 - y0, below: y1 - s1 } } else { para::Clear::Outline };
            areas.push((Rect::new(x0, s0, x1 - x0, s1 - s0), clear));
        }
        return areas;
    }
    // A rotated object keeps text clear of its rotated bounds, and of its effects (shadows,
    // outlines: `wp:effectExtent`), a top-and-bottom text box too.
    let r = float.spin().bounds(r);
    let [el, et, er, eb] = float.effect_extent();
    let r = Rect::new(r.x - el, r.y - et, r.w + el + er, r.h + et + eb);
    let clear = if float.wrap == Wrap::TopAndBottom { para::Clear::Below } else { para::Clear::Beside };
    vec![(Rect::new(r.x - side, r.y - top, r.w + side * 2.0, r.h + top + bottom), clear)]
}

/// Height of the slices a wrap polygon is cut into (see [`wrap_areas`]), points.
const POLYGON_SLICE: f32 = 0.5;

/// The floating objects placed on a page, each by its paragraph and place in it.
#[derive(Clone, Default)]
struct Apart {
    /// Those that may not overlap another.
    kept: BTreeMap<(usize, usize), Rect>,
    free: BTreeMap<(usize, usize), Rect>,
}

impl Apart {
    fn clear(&mut self) {
        self.kept.clear();
        self.free.clear();
    }

    fn put(&mut self, key: (usize, usize), r: Rect, kept: bool) {
        let (own, other) = if kept { (&mut self.kept, &mut self.free) } else { (&mut self.free, &mut self.kept) };
        own.insert(key, r);
        other.remove(&key);
    }

    /// `r` moved off the objects it may not overlap (other than `key`'s own): every one when it may not
    /// overlap another itself (`kept`), and where the page has no such place, as for all others, those that
    /// may not. To the right of them while it ends at or before `right`, else below them, and where it is
    /// when that would put it over the end of the page at `foot`.
    fn clear_of(&self, r: Rect, kept: bool, key: (usize, usize), right: f32, foot: f32) -> Rect {
        let own = |objects: &BTreeMap<(usize, usize), Rect>| objects.iter().filter(|(k, _)| **k != key).map(|(_, o)| *o).collect::<Vec<_>>();
        let held = own(&self.kept);
        let free = if kept { own(&self.free) } else { Vec::new() };
        let of_all = || if free.is_empty() { None } else { clear_place(r, &[held.as_slice(), &free].concat(), right, foot) };
        of_all().or_else(|| clear_place(r, &held, right, foot)).unwrap_or(r)
    }
}

/// `r` moved off `others`: to the right of them while it ends at or before `right`, else below them. `None`
/// where that is over the end of the page at `foot`.
fn clear_place(r: Rect, others: &[Rect], right: f32, foot: f32) -> Option<Rect> {
    let on = |r: &Rect, o: &Rect| o.x < r.right() - 0.01 && r.x < o.right() - 0.01 && o.y < r.bottom() - 0.01 && r.y < o.bottom() - 0.01;
    let in_the_way = |r: &Rect| others.iter().find(|o| on(r, o));
    // What a page with thousands of objects in one place costs is bounded.
    let mut moves = 20_000 / others.len().max(1);
    let mut down = r;
    while moves > 0 {
        let mut beside = down;
        while let Some(o) = in_the_way(&beside).filter(|_| moves > 0) {
            moves -= 1;
            beside.x = o.right();
            if beside.right() > right + 0.01 {
                break;
            }
        }
        if in_the_way(&beside).is_none() && (beside.x == down.x || beside.right() <= right + 0.01) {
            return Some(beside);
        }
        down.y = others.iter().filter(|o| on(&down, o)).map(|o| o.bottom()).reduce(f32::min)?;
        if down.bottom() > foot + 0.01 {
            break;
        }
    }
    None
}

/// The box around wrap areas, and how text keeps clear of it.
fn wrap_bounds(areas: &[(Rect, para::Clear)]) -> Option<(Rect, para::Clear)> {
    let (first, rest) = areas.split_first()?;
    let r = rest.iter().fold(first.0, |a, (b, _)| {
        let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
        Rect::new(x0, y0, a.right().max(b.right()) - x0, a.bottom().max(b.bottom()) - y0)
    });
    Some((r, first.1))
}

/// Wrap areas relative to a paragraph whose column starts at `x0` and whose first line is at `y0`,
/// below the space that starts at `top`. `spaced`: see [`para::Exclusion::spaced`].
fn rel_exclusions(excl: &[(Rect, para::Clear)], x0: f32, (top, y0): (f32, f32), spaced: bool) -> Vec<para::Exclusion> {
    let above = (y0 - top).max(0.0);
    excl.iter()
        .map(|(r, clear)| para::Exclusion {
            top: r.y - y0,
            bottom: r.bottom() - y0,
            left: r.x - x0,
            right: r.right() - x0,
            clear: *clear,
            above,
            spaced,
            lines: para::ALL_LINES,
        })
        .filter(|e| e.bottom > -above)
        .collect()
}

/// Whether paragraph `p` keeps the space after it: not before a paragraph of its style when it has
/// none to those.
fn keeps_space_after(doc: &Document, p: &Paragraph, next: Option<&Block>) -> bool {
    let rp = doc.styles.resolve_para(&p.props);
    !rp.contextual_spacing || !matches!(next, Some(Block::Para(next)) if doc.styles.resolve_para(&next.props).style == rp.style)
}

/// How much of the room `after` paragraph `p` its shading covers: none of it before a paragraph that
/// closes up to it.
fn shaded_after(doc: &Document, p: &Paragraph, pl: &ParaLayout, next: Option<&Block>, after: f32) -> f32 {
    if (pl.rp.shading.is_some() || pl.rp.borders.is_some()) && keeps_space_after(doc, p, next) { after } else { 0.0 }
}

/// The items drawing floating object `o` at `rect` (a group: its members), turned by its own
/// spin inside `outer` (its group's, about `outer`'s centre point).
fn float_items(o: &InlineObject, rect: Rect, outer: (Spin, Point), story: StoryRef, path: &[u32], off: usize) -> Vec<Placed> {
    let own = o.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    let (ospin, oc) = outer;
    let rect = carried(rect, ospin, oc);
    let spin = own.within(ospin);
    match o {
        InlineObject::Image { media, crop, adjust, geometry, stroke, effects, .. } => vec![Placed::Image {
            rect,
            media: media.clone(),
            crop: *crop,
            adjust: adjust.clone(),
            geometry: geometry.clone(),
            stroke: stroke.clone(),
            effects: effects.clone(),
            story,
            path: Path(path.to_vec()),
            off,
            spin,
        }],
        InlineObject::Shape { kind, geometry, fill, stroke, effects, .. } => vec![Placed::Shape {
            rect: display::drawn_rect(o, rect),
            kind: *kind,
            geometry: geometry.clone(),
            fill: fill.clone(),
            stroke: stroke.clone(),
            effects: effects.clone(),
            ink: crate::display::ink_in(o, rect),
            spin,
        }],
        InlineObject::Graphic { graphic, .. } => {
            vec![Placed::Graphic { rect, graphic: graphic.clone(), story, path: Path(path.to_vec()), off, spin }]
        }
        InlineObject::Group { .. } => {
            let centre = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            group_members(o, rect).into_iter().flat_map(|(r, c)| float_items(c, r, (spin, centre), story, path, off)).collect()
        }
        _ => Vec::new(),
    }
}

/// A group's members, each with its rectangle when the group is at `rect`.
/// `rect` moved (not turned) to where `spin` about `centre` takes its centre: a group member's
/// frame inside its turned group.
fn carried(rect: Rect, spin: Spin, centre: Point) -> Rect {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let (nx, ny) = spin.apply(centre.x, centre.y, cx, cy);
    Rect::new(rect.x + nx - cx, rect.y + ny - cy, rect.w, rect.h)
}

fn group_members(o: &InlineObject, rect: Rect) -> Vec<(Rect, &InlineObject)> {
    o.group_rects(rect.x, rect.y, rect.w, rect.h).into_iter().map(|([x, y, w, h], c)| (Rect::new(x, y, w, h), c)).collect()
}

/// Paragraph `p`, laid out by `lay` among the objects placed before its own (`earlier`), and their
/// areas as it meets them: what its objects that are placed from the column need to know
/// ([`beside_line`]). `None` when it has none or nothing is in its way. `col` and `ys` as in
/// [`float_rect`].
fn lines_beside(
    ctx: &mut Ctx,
    p: &Paragraph,
    earlier: &[(Rect, para::Clear)],
    col: (f32, f32),
    ys: (f32, f32),
    lay: impl FnOnce(&mut Ctx, &[para::Exclusion]) -> Arc<ParaLayout>,
) -> Option<(Arc<ParaLayout>, Vec<para::Exclusion>)> {
    if earlier.is_empty() || !p.objects.iter().any(|o| floating(o).is_some_and(|(_, _, float)| from_column(float))) {
        return None;
    }
    let rel = rel_exclusions(earlier, col.0, ys, false);
    let pl = (!rel.is_empty()).then(|| lay(ctx, &rel))?;
    Some((pl, rel))
}

/// Whether a floating object is placed across the page from its column or its character.
fn from_column(float: &Float) -> bool {
    matches!(float.h_rel, Anchor::Column | Anchor::Character)
}

/// Where an object at `natural` goes when its line starts `aside` from the column's left edge, beside
/// an object placed before: that much further right, its column with it, on the page (`frame`).
fn beside_line(natural: Rect, (aside, frame): (f32, PageFrame), float: &Float) -> Rect {
    if aside <= 0.0 || !from_column(float) {
        return natural;
    }
    let (left, right) = (-frame.origin.0, frame.sect.page_width - frame.origin.0 - natural.w);
    Rect { x: (natural.x + aside).min(right).max(left), ..natural }
}

/// Position the floating objects anchored in `p` for a paragraph whose text starts at `y0` in
/// the current column, add their wrap areas to the page (replacing any from an earlier attempt,
/// from `excl_mark` on) and lay the paragraph out around them, with its list `label`.
fn anchor_floats(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    p: &Paragraph,
    block: usize,
    (top, y0): (f32, f32),
    excl_mark: usize,
    label: &Option<(String, Level)>,
) -> (HashMap<usize, Rect>, Arc<ParaLayout>) {
    pb.excl.truncate(excl_mark);
    ctx.fields.page = pb.number;
    let (col_x, width) = (pb.col_x(), pb.col_w());
    let mut rects = HashMap::new();
    if !pb.web {
        let frame = PageFrame { sect: pb.sect, origin: (0.0, 0.0), even: pb.number.is_multiple_of(2) };
        // An object left out of the layout (hidden, or deleted in the final text) is not placed, so
        // it takes no room either.
        let left_out = left_out_objects(ctx.doc, p, None, ctx.opts.show_hidden, ctx.opts.hide_deleted);
        // The objects placed before this paragraph's that may be beside its lines: not those of this
        // and later ones, known to reach back.
        let later: Vec<Rect> = (pb.seeds.iter())
            .filter(|((at, _), seed)| *at >= block && seed.0 + 1 == pb.pages.len())
            .filter_map(|(_, seed)| seed.2.map(|(area, _)| area))
            .collect();
        let earlier: Vec<(Rect, para::Clear)> = pb.excl.iter().filter(|(area, _)| !later.contains(area)).copied().collect();
        let aside = lines_beside(ctx, p, &earlier, (col_x, width), (top, y0), |ctx, rel| {
            ctx.margins = Some(pb.margins());
            let pl = ctx.para_labelled(p, ctx.line_width(p, width), None, rel, label.clone());
            ctx.margins = None;
            pl
        });
        for (oi, o) in p.objects.iter().enumerate() {
            let Some((w, h, float)) = floating(o) else { continue };
            if left_out(oi) {
                continue;
            }
            let w = rel_width(float, Some(pb.sect), w);
            let (w, h) = placed_size(ctx, o, w, h, 0);
            // Where it was put first, when it reached back into an earlier column of
            // this page (see `layout`).
            let pinned = pb.seeds.get(&(block, oi)).filter(|s| s.0 + 1 == pb.pages.len()).map(|s| s.1);
            // One that may not overlap others moves beside or below those it would.
            let text_right = pb.sect.page_width - pb.sect.margin_right - frame.origin.0;
            let foot = if pb.web { f32::MAX } else { pb.sect.page_height - frame.origin.1 };
            let apart = |r: Rect| pb.apart.clear_of(r, float.keep_apart, (block, oi), text_right, foot);
            let natural = apart(float_rect(Some(frame), (col_x, width), (top, y0), w, h, float));
            let beside = aside.as_ref().map(|(pl, rel)| (para::pushed_aside(pl, rel, oi, width), frame));
            let r = pinned.or_else(|| Some(apart(beside_line(natural, beside?, float)))).unwrap_or(natural);
            if r == natural {
                pb.pin_shift.remove(&(block, oi));
            } else {
                pb.pin_shift.insert((block, oi), Point::new(r.x - natural.x, r.y - natural.y));
            }
            rects.insert(oi, r);
            pb.apart.put((block, oi), r, float.keep_apart);
            pb.excl.extend(wrap_areas(r, float));
        }
    }
    let spaced = !pb.excl.is_empty() && keeps_space_after(ctx.doc, p, ctx.doc.body.get(block + 1).map(AsRef::as_ref));
    let mut rel = rel_exclusions(&pb.excl, col_x, (top, y0), spaced);
    ctx.margins = Some(pb.margins());
    let line_width = ctx.line_width(p, width);
    let pl = kept_beside::lay_out(&mut rel, line_width, |rel| ctx.para_labelled(p, line_width, None, rel, label.clone()));
    ctx.margins = None;
    pb.para_excl = rel;
    (rects, pl)
}

/// Where a paragraph's floating objects are positioned from, when they aren't placed already:
/// the box on its page, the column (left, width) and the paragraph's top. Also where offsets
/// relative to the column and paragraph start, for dragging.
#[derive(Clone, Copy)]
struct ObjFrame<'a> {
    page: Option<PageFrame<'a>>,
    col: (f32, f32),
    /// The paragraph's top above its space before, and its first line's top (see `float_rect`).
    para_y: (f32, f32),
    /// A table's character formatting under the paragraph's (see `left_out_objects`).
    table_chr: Option<&'a CharProps>,
    /// Objects kept where they were put first, by index, and how far that is from where
    /// their anchor puts them: offsets from the column and paragraph start that much further.
    shifts: &'a [(usize, Point)],
}

/// One floating object's items in a layer, with its place in the stack (`Float::z`; `None`
/// below the others) and whether it is behind the text.
#[derive(Clone)]
struct Layered {
    behind: bool,
    z: Option<i64>,
    items: Vec<Placed>,
}

/// What [`place_objects`] places: floating objects by layer and stack, and what stays with the
/// paragraph's lines (inline objects' areas and text boxes' text).
#[derive(Default)]
struct PlacedObjects {
    floats: Vec<Layered>,
    flow: Vec<Placed>,
}

impl PlacedObjects {
    /// Everything as (behind the text, in front), floats in stacking order, for a story laid
    /// out in one piece (a text box, a header).
    fn flatten(self) -> (Vec<Placed>, Vec<Placed>) {
        let (behind, mut front) = split_layers(self.floats);
        front.extend(self.flow);
        (behind, front)
    }
}

/// Floating objects' items, (behind the text, in front), each layer bottom to top: by `z`, then
/// in the order they were placed.
fn split_layers(mut floats: Vec<Layered>) -> (Vec<Placed>, Vec<Placed>) {
    floats.sort_by_key(|l| l.z.unwrap_or(i64::MIN));
    let (mut behind, mut front) = (Vec::new(), Vec::new());
    for l in floats {
        if l.behind { behind.extend(l.items) } else { front.extend(l.items) }
    }
    (behind, front)
}

/// A finished page's floating objects: those behind the text under everything else on the
/// page, those in front over it, each in stacking order.
fn stack_floats(page: &mut Page, floats: Vec<Layered>) {
    let (behind, front) = split_layers(floats);
    page.items.splice(0..0, behind);
    page.items.extend(front);
}

/// The pictures, shapes and text boxes in lines `l0..l1` of paragraph `p` (story `story`, at
/// `path`), whose lines start at (x, y): floating ones drawn, every one's area (hit testing,
/// selection) and text boxes' text. Floating rects come from `floats` (by object index) or are
/// worked out from `at`. Returns what goes behind the text, and what goes in front.
#[allow(clippy::too_many_arguments)]
fn place_objects(
    ctx: &mut Ctx,
    story: StoryRef,
    path: &[u32],
    p: &Paragraph,
    pl: &ParaLayout,
    (l0, l1): (usize, usize),
    (x, y): (f32, f32),
    at: &ObjFrame,
    floats: &HashMap<usize, Rect>,
    depth: usize,
) -> PlacedObjects {
    let mut out = PlacedObjects::default();
    let Some(fl) = pl.lines.get(l0) else { return out };
    // Objects left out of the layout (hidden, or deleted in the final text) aren't placed.
    let left_out = left_out_objects(ctx.doc, p, at.table_chr, ctx.opts.show_hidden, ctx.opts.hide_deleted);
    for li in l0..l1 {
        let Some(line) = pl.lines.get(li) else { continue };
        for k in line.c0..line.c1 {
            let Some(c) = pl.clusters.get(k) else { continue };
            let para::ClKind::Object(oi) = c.kind else { continue };
            if left_out(oi) {
                continue;
            }
            let Some(obj) = p.objects.get(oi) else { continue };
            let Some((w, h, float)) = obj.frame() else { continue };
            let floating = float.wrap != Wrap::Inline;
            let rect = if floating {
                match floats.get(&oi) {
                    Some(r) => *r,
                    None => {
                        let w = rel_width(float, at.page.map(|f| f.sect), w);
                        let (w, h) = placed_size(ctx, obj, w, h, depth);
                        float_rect(at.page, at.col, at.para_y, w, h, float)
                    }
                }
            } else {
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                let shift = pl.styles.get(c.style as usize).map_or(0.0, |st| st.shift);
                display::inline_rect_of(pl, oi, Some(obj), cx, y + (line.baseline - fl.top) - shift, c.adv, c.obj_h)
            };
            let behind_text = float.wrap == Wrap::BehindText;
            // A floating object's drawing (in its layer), its area and its text boxes' text go
            // in the stack together; an inline one's area and text stay with its line.
            let mut drawn: Vec<Placed> = Vec::new();
            let mut over: Vec<Placed> = Vec::new();
            if floating {
                drawn.extend(float_items(obj, rect, (Spin::default(), Point::default()), story, path, c.start));
            }
            let text_box = match obj {
                InlineObject::Shape { story: Some(id), .. } if ctx.doc.parts.get(id).is_some_and(|p| p.kind == kition_doc_doc::PartKind::TextBox) => {
                    Some(*id)
                }
                _ => None,
            };
            over.push(Placed::Object {
                rect,
                spin: float.spin(),
                story,
                path: Path(path.to_vec()),
                off: c.start,
                text_box,
                wrap: float.wrap,
                origin: {
                    let shift = at.shifts.iter().find(|(i, _)| *i == oi).map_or(Point::new(0.0, 0.0), |(_, d)| *d);
                    let y = if float.v_rel == Anchor::Paragraph { at.para_y.0 } else { at.para_y.1 };
                    Point::new(at.col.0 + shift.x, y + shift.y)
                },
            });
            // Its text (a group: its text boxes', each where the group's turn carries it),
            // unless the box budget says no (a box inside itself, too deep, too many).
            let centre = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let flat = flattened(obj);
            let boxes: Vec<(u32, Rect, Spin, TextFrame)> = match obj {
                InlineObject::Group { .. } => group_members(obj, rect)
                    .into_iter()
                    .filter_map(|(r, c)| {
                        c.text_box().filter(|id| ctx.doc.parts.get(id).is_some_and(|p| p.kind == kition_doc_doc::PartKind::TextBox)).map(|id| {
                            let own = c.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
                            (id, carried(r, float.spin(), centre), own.within(float.spin()), text_frame(c, r.w, r.h))
                        })
                    })
                    .collect(),
                _ => text_box.map(|id| (id, rect, float.spin(), text_frame(obj, rect.w, rect.h))).into_iter().collect(),
            };
            for (id, rect, spin, frame) in boxes {
                if !ctx.boxes.enter(id) {
                    continue;
                }
                let (rect, spin) = text_turn(rect, spin, frame.upright);
                // The text within the frame's margins, set up and down by its anchor.
                let [il, it, ir, ib] = frame.insets;
                let mut margins = Rect::new(rect.x + il, rect.y + it, (rect.w - il - ir).max(12.0), (rect.h - it - ib).max(0.0));
                let blocks = ctx.doc.parts.get(&id).map(|p| p.blocks.clone()).unwrap_or_default();
                // Text that isn't wrapped is laid out as wide as its widest line: a box that fits its
                // text takes that size (whatever its fields show now), one that doesn't keeps its own.
                // Turned text runs along the box's height, its lines stacking across the width.
                let turn = frame.turn();
                let around = std::mem::replace(&mut ctx.upright, upright_in(&frame));
                let mut width = if turn.is_turned() { margins.h.max(12.0) } else { margins.w };
                if !frame.wrap {
                    let unwrapped = measure_box(ctx, StoryRef::Part(id), &blocks, MAX_FIT_WIDTH, depth + 1);
                    width = width.max(widest_line(&unwrapped.items) + FIT_SLACK);
                    if frame.fit() && turn.is_turned() {
                        margins.h = width;
                        margins.w = margins.w.max(unwrapped.height);
                    } else if frame.fit() {
                        margins.w = width;
                        margins.h = margins.h.max(unwrapped.height);
                    }
                }
                let laid = layout_box(ctx, StoryRef::Part(id), &blocks, &[], width, None, depth + 1, None, None);
                ctx.upright = around;
                ctx.boxes.leave();
                let layer = if behind_text { &mut drawn } else { &mut over };
                // Lines that start below the margins are hidden; the rest are clipped to the box.
                let across = if turn.is_turned() { margins.w } else { margins.h };
                let fitted = fit_box(laid.items, across);
                let spare = (across - laid.height).max(0.0);
                let down = match frame.vertical_align {
                    VerticalAlign::Top => 0.0,
                    VerticalAlign::Center => spare / 2.0,
                    VerticalAlign::Bottom => spare,
                };
                let warp = warped(obj).map(|w| Placed::Warp {
                    rect: margins,
                    warp: w.clone(),
                    items: fitted.len(),
                    spin: float.spin(),
                    lines: keeps_line_room(obj),
                });
                // Only a box whose last line runs past it gets a clip.
                let clip = warp.is_none()
                    && fitted.iter().any(|it| match it {
                        Placed::Lines { para, l0, l1, y, .. } => match (para.lines.get(*l0), para.lines.get(l1.wrapping_sub(1))) {
                            (Some(first), Some(last)) => y + last.top + last.height - first.top > across + 0.5,
                            _ => false,
                        },
                        _ => false,
                    });
                // Art text turns with its own outline.
                let spun = warp.is_none() && !spin.is_identity();
                if flat {
                    layer.push(Placed::Flat { rect, items: fitted.len() + [warp.is_some(), spun, clip].into_iter().filter(|on| *on).count() });
                }
                if spun {
                    layer.push(Placed::Spun { rect, spin, text_box: id, items: fitted.len() + usize::from(clip) });
                }
                layer.extend(warp);
                if clip {
                    // Text that isn't wrapped runs past the box's sides and shows there: only the
                    // bottom clips it.
                    let rect = if frame.wrap { rect } else { Rect::new(rect.x - MAX_FIT_WIDTH, rect.y, rect.w + 2.0 * MAX_FIT_WIDTH, rect.h) };
                    layer.push(Placed::Clip { rect, items: fitted.len() });
                }
                let (x0, y0) = match turn {
                    TextDirection::Horizontal => (margins.x, margins.y),
                    TextDirection::Down => (margins.x + margins.w, margins.y),
                    TextDirection::Up => (margins.x, margins.y + margins.h),
                };
                for mut item in fitted {
                    item.translate(0.0, down);
                    item.turn(turn, x0, y0);
                    layer.push(item);
                }
            }
            // In a table cell it is marked as one: an inline one goes with its line.
            let area = if floating { float.spin().bounds(rect) } else { Rect::new(rect.x, y + line.top - fl.top, rect.w, line.height) };
            let marked = |items: Vec<Placed>| {
                let mark = (ctx.held == para::Held::Cell && !items.is_empty()).then_some(Placed::Whole { rect: area, items: items.len() });
                mark.into_iter().chain(items).collect::<Vec<_>>()
            };
            if floating {
                if behind_text {
                    out.floats.push(Layered { behind: true, z: float.z, items: marked(drawn) });
                    out.floats.push(Layered { behind: false, z: float.z, items: marked(over) });
                } else {
                    drawn.extend(over);
                    out.floats.push(Layered { behind: false, z: float.z, items: marked(drawn) });
                }
            } else {
                drawn.extend(over);
                out.flow.extend(marked(drawn));
            }
        }
    }
    out
}

/// The frame a text box's text is laid out in and how it is turned with the box, which is at `rect`
/// turned by `spin` about its centre: text is never mirrored, and a box turned upside down by a
/// flip turns its text half round. `upright` text stays level, in the box as it stands on the page:
/// one on its side is as wide as it was tall.
fn text_turn(rect: Rect, spin: Spin, upright: bool) -> (Rect, Spin) {
    if !upright {
        return (rect, Spin::new(spin.deg + if spin.flip_v { 180.0 } else { 0.0 }, false, false));
    }
    let on_its_side = (45.0..135.0).contains(&(Spin::new(spin.deg, false, false).deg % 180.0));
    let stood = Rect::new(rect.x + (rect.w - rect.h) / 2.0, rect.y + (rect.h - rect.w) / 2.0, rect.h, rect.w);
    (if on_its_side { stood } else { rect }, Spin::default())
}

/// Whether a group is printed as one picture: one of its members (at any depth) has a blurred
/// shadow, a glow or soft edges, which PDF can't draw.
fn flattened(o: &InlineObject) -> bool {
    let InlineObject::Group { children, .. } = o else { return false };
    children.iter().any(|c| match &c.obj {
        InlineObject::Shape { effects, .. } => {
            effects.shadow.as_ref().is_some_and(|s| s.blur > 0.0) || effects.glow.is_some() || effects.soft_edge.is_some()
        }
        group => flattened(group),
    })
}

/// Footnotes referenced in a paragraph laid out as `pl`: in its text, and inside its text boxes
/// (on the box's cluster), as (cluster, note id).
fn para_notes(doc: &Document, p: &Paragraph, pl: &ParaLayout) -> Vec<(usize, u32)> {
    let mut notes = pl.notes.clone();
    if p.objects.iter().any(|o| !o.text_boxes().is_empty()) {
        for (ci, c) in pl.clusters.iter().enumerate() {
            if let para::ClKind::Object(oi) = c.kind
                && let Some(o) = p.objects.get(oi)
            {
                for id in o.text_boxes() {
                    notes.extend(doc.notes_in_text_box(id).into_iter().map(|n| (ci, n)));
                }
            }
        }
    }
    notes
}

fn place_para(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, section_end: usize, body_top: f32) {
    // The empty paragraph that only ends a section takes no room: the next section continues
    // right after the text before it, or starts its new page with no blank page between, even
    // when the mark would not fit at the foot of a full page. It is
    // still laid out, where it starts, so the caret can reach it.
    if p.section.is_some() && p.text.is_empty() && ctx.doc.styles.resolve_para(&p.props).numbering.is_none() {
        // Taking no room, it never moves to another column or page. Before a section on a new
        // page it is still the paragraph the next one's space before collapses with.
        let (y, prev) = (pb.y, pb.prev.clone());
        pb.stays = true;
        place_para_lines(ctx, pb, p, block, section_end, body_top);
        pb.stays = false;
        if pb.next_continuous {
            pb.mark_end = std::mem::replace(&mut pb.prev, prev);
            pb.y = y;
        }
        pb.first_end = None;
        return;
    }
    // One that is hidden whole stays where it is too, and the next one starts there.
    let next = ctx.doc.body.get(block + 1).map(AsRef::as_ref);
    if ctx.hides(p, next, None) {
        let (y, prev, after_break) = (pb.y, pb.prev.clone(), pb.after_break);
        (pb.stays, ctx.gone) = (true, true);
        place_para_lines(ctx, pb, p, block, section_end, body_top);
        (pb.stays, ctx.gone) = (false, false);
        (pb.y, pb.prev, pb.after_break) = (y, prev, after_break);
        return;
    }
    // A paragraph holding only a page break stays at the foot of a full page rather than making
    // a blank page of its own.
    pb.stays = only_breaks_page(ctx.doc, p);
    place_para_lines(ctx, pb, p, block, section_end, body_top);
    pb.stays = false;
}

/// Whether paragraph `p` holds nothing but page breaks, and shows no number.
fn only_breaks_page(doc: &Document, p: &Paragraph) -> bool {
    !p.text.is_empty() && p.text.chars().all(|c| c == kition_doc_doc::para::PAGE_BREAK) && doc.styles.resolve_para(&p.props).numbering.is_none()
}

/// Notes which of paragraph `p`'s floating objects (placed at `rects`, from the paragraph's
/// column starting at `col_x`, column `at.1` of page `at.0 - 1`) reach back into an earlier column
/// of the page, whose text was laid out without them (see [`PageBuilder::reach_back`]).
fn note_reach_back(
    pb: &mut PageBuilder,
    p: &Paragraph,
    block: usize,
    rects: &HashMap<usize, Rect>,
    (pages, col): (usize, usize),
    (col_x, top): (f32, f32),
) {
    pb.standing.retain(|key, _| key.0 != block);
    let mut placed: Vec<(usize, Rect, Option<(Rect, para::Clear)>)> = Vec::new();
    for (oi, o) in p.objects.iter().enumerate() {
        let (Some((_, _, float)), Some(rect)) = (floating(o), rects.get(&oi)) else { continue };
        let areas = wrap_areas(*rect, float);
        let bounds = wrap_bounds(&areas);
        placed.push((oi, *rect, bounds));
        if pages > 0 && bounds.is_some() {
            // Text above an outline does not know it: only the object keeps its place.
            pb.standing.insert((block, oi), (pages - 1, *rect, bounds.filter(|_| areas.len() == 1)));
        }
    }
    let back = |area: &Rect| (col > 0 && area.x < col_x - 0.5) || area.y < top - 0.5;
    // One that reaches back keeps the paragraph's other objects where they are too.
    let reaches = pages > 0 && placed.iter().any(|(_, _, area)| area.as_ref().is_some_and(|(area, _)| back(area)));
    pb.reach_back.retain(|key, _| key.0 != block);
    if reaches {
        pb.reach_back.extend(placed.into_iter().map(|(oi, rect, area)| ((block, oi), (pages - 1, rect, area))));
    }
}

fn place_para_lines(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, section_end: usize, body_top: f32) {
    let width = pb.col_w();
    // Floating objects anchored here join the page's wrap areas before the text is laid out; if
    // the paragraph then starts somewhere else (another column or page, or contextual spacing
    // drops its space before), they are placed again there.
    let space_before = ctx.doc.styles.resolve_para(&p.props).space_before;
    let mut excl_mark = pb.excl.len();
    let guess = pb.y + space_before;
    let label = ctx.next_label(p);
    let first_equation = ctx.eq_count;
    let (mut float_rects, mut pl) = anchor_floats(ctx, pb, p, block, (pb.y, guess), excl_mark, &label);
    // The anchor paragraph's top (above and below its space before) and column the floats were
    // placed from (offsets relative to the column are measured from it, wherever the anchor's own
    // line ends up).
    let mut anchor_y = (pb.y, guess);
    let mut anchor_col = (pb.col_x(), pb.col_w());
    let mut anchor_at = (pb.pages.len(), pb.col);
    note_reach_back(pb, p, block, &float_rects, anchor_at, (anchor_col.0, anchor_y.0));
    let spot = |pb: &PageBuilder| (pb.pages.len(), pb.col);
    let placed_at = spot(pb);
    if pl.rp.page_break_before && !pb.at_top() && !pb.web {
        pb.new_page(ctx, block, body_top);
    }
    let previous = pb.prev.take();
    let at_top = pb.at_top();
    let after_break = std::mem::take(&mut pb.after_break);
    // The first paragraph of a continuous section starting mid-page: text that doesn't fit there
    // moves on, but keeping it with the next paragraph or its own lines together doesn't move it.
    let section_head = pb.mid_page && block == pb.section_first && pb.y <= pb.top + 0.01;
    let neighbors =
        (block.checked_sub(1).and_then(|index| ctx.doc.body.get(index)).map(AsRef::as_ref), ctx.doc.body.get(block + 1).map(AsRef::as_ref));
    let (before, after) = spacing_units::margins(ctx.doc, &pl.rp, neighbors, None, at_top, false);
    // At the top of a column the space before is dropped after the page's text flowed on, but a
    // section's first paragraph keeps the part of its space before beyond the space after that
    // ended the previous section.
    let starts_section = block == pb.section_first && block > 0;
    // The first paragraph after a page break that ended the paragraph before drops its space
    // before, as one that text flowed on to the page does.
    let before = if at_top && after_break && !starts_section { before.min(0.0) } else { before };
    let collapses = !at_top || starts_section;
    let before = paragraph_spacing(&pl.rp, previous.as_ref().filter(|_| collapses).map(|(s, c, a)| (s.as_str(), *c, *a)), before);
    let room = border_room(ctx.doc, &pl.rp, neighbors, None);
    let mut top = pb.y;
    pb.y += before + room.top;
    // Moved to a new column or page top (below its space before): a column start for its lines.
    let mut moved = false;
    // Kept on one page: the lines of a paragraph kept together, and those of a chain of paragraphs
    // each kept with the next. Where the chain starts decides: when it breaks at this page's end,
    // between two of its paragraphs, it starts on the next page, also when it is longer than one.
    if pl.rp.keep_lines || pl.rp.keep_next {
        let room = pb.foot() - pb.y;
        let whole = pl.height <= room + 0.01;
        let chained = pl.rp.keep_next
            && !kept_with_previous(ctx.doc, block)
            && !pl.lines.iter().any(|line| matches!(line.end, LineEnd::PageBreak | LineEnd::ColumnBreak));
        let (following, gap) = if chained && whole {
            lookahead::height(ctx, block, section_end, width, Some(&pl.rp), room - pl.height, pb.foot() - pb.top)
        } else {
            (0.0, 0.0)
        };
        // A paragraph that does not fit whole breaks between its lines, unless they are kept together.
        let mut need = if whole || pl.rp.keep_lines { pl.height + following } else { 0.0 };
        // The next paragraph starts below what this one's floats leave no room beside, with its
        // space before: a heading moves on when its text box pushes the next paragraph to the
        // next page.
        if following > gap && pb.excl.len() > excl_mark {
            let own = rel_exclusions(pb.excl.get(excl_mark..).unwrap_or(&[]), pb.col_x(), (pb.y, pb.y), false);
            let (start, rest, above) = (pl.height + gap, following - gap, (gap - pl.rp.space_after).max(0.0));
            let mut next = start;
            for _ in 0..16 {
                match para::row_spans(&own, next - above, rest + above, 0.0, 0.0, width) {
                    Err(below) if below + above > next => next = below + above,
                    _ => break,
                }
            }
            if next > start {
                need = need.max(next + rest);
            }
        }
        if need > room + 0.01 && !at_top && !section_head {
            pb.advance(ctx, block, body_top);
            top = pb.y;
            pb.y += if starts_section { before } else { pl.rp.space_before.min(0.0) };
            moved = true;
        }
    }
    // Non-wrapping floats also follow the paragraph's final top after spacing is resolved.
    if spot(pb) != placed_at || ((pb.y - guess).abs() > 0.01 && (!pb.excl.is_empty() || !float_rects.is_empty())) {
        // A new page starts with its own wrap areas (those of objects reaching back to it).
        if pb.pages.len() != placed_at.0 {
            excl_mark = pb.excl.len();
        }
        let y0 = (top, pb.y);
        (float_rects, pl) = anchor_floats(ctx, pb, p, block, y0, excl_mark, &label);
        anchor_y = y0;
        anchor_col = (pb.col_x(), pb.col_w());
        anchor_at = (pb.pages.len(), pb.col);
        note_reach_back(pb, p, block, &float_rects, anchor_at, (anchor_col.0, anchor_y.0));
    }
    // One line that objects push down to the foot of the page, where the space after it has no room,
    // keeps the space after the paragraph before clear of them too: it may have none left either.
    let gap = previous.as_ref().filter(|_| !at_top && !moved && !pb.web).map_or(0.0, |(_, _, space)| (space + before.min(0.0)).max(0.0));
    let pushed = |line: &para::Line| line.top > 0.01 && pb.y + line.top + line.height + after > pb.foot() + 0.01;
    if gap > 0.0 && pl.lines.len() == 1 && pl.lines.first().is_some_and(pushed) {
        let mut rel = std::mem::take(&mut pb.para_excl);
        rel.iter_mut().for_each(|area| area.above += gap);
        ctx.margins = Some(pb.margins());
        pl = ctx.para_labelled(p, ctx.line_width(p, pb.col_w()), None, &rel, label.clone());
        ctx.margins = None;
        pb.para_excl = rel;
    }
    // The room above its first line that its shading covers.
    let mut above = pb.y - top;
    let shaded_after = shaded_after(ctx.doc, p, &pl, neighbors.1, room.bottom + after);
    let mut n = pl.lines.len();
    let mut l0 = 0;
    // How wide the paragraph was laid out, its lines from some on as wide as other columns, and the
    // lines still to place.
    let (mut base_width, mut laid_width) = (anchor_col.1, anchor_col.1);
    let mut widths = Vec::new();
    // How far objects push down the first of the lines that go on in a column, and how much was laid out
    // anew so that the rest goes around the objects of another one.
    let (mut pushed_down, mut anew) = (0.0, 0);
    // The drop cap above the text ended a column, as a line of its own.
    let mut cap_alone = false;
    while l0 < n {
        // Leading spacing does not occupy an otherwise empty column. An oversized
        // first line must overflow here instead of manufacturing a blank page.
        let column_start = pb.at_top() || (l0 == 0 && (at_top || moved));
        // How many lines fit?
        let Some(first) = pl.lines.get(l0) else { break };
        // A paragraph's first line may start below its top (pushed down by a floating object).
        let lead = if l0 == 0 { first.top.max(0.0) } else { pushed_down };
        let mut l1 = l0;
        let mut forced_break = None;
        let mut new_notes: Vec<NoteBox> = Vec::new();
        let notes = para_notes(ctx.doc, p, &pl);
        while l1 < n {
            let Some(l) = pl.lines.get(l1) else { break };
            // Footnotes referenced on this line go to the foot of this column.
            let before_line = new_notes.len();
            if !pb.web {
                for (ci, id) in &notes {
                    if *ci >= l.c0 && *ci < l.c1 && !pb.has_note(*id) && !new_notes.iter().any(|x| x.id == *id) {
                        new_notes.extend(note_box(ctx, *id, pb.note_width()));
                    }
                }
            }
            let limit = if pb.stays { pb.foot() } else { pb.above(&new_notes) };
            // A line fits when its text ends above the limit; the room a grid or line spacing
            // adds below the text may reach into the bottom margin. A line holding a display
            // equation fits only whole.
            let display = pl.displays.iter().any(|(ci, _)| (l.c0..l.c1).contains(ci));
            let text_bottom = if display { l.top + l.height } else { (l.top + l.height).min(l.baseline + l.descent) };
            let bottom = pb.y + lead + text_bottom - first.top;
            // The paragraph's last line fits with its bottom border's room below it.
            let bottom = if l1 + 1 >= n { bottom + room.bottom } else { bottom };
            // Notes too long for the rest of the column continue in the next one: the line still
            // fits if the notes before its last one, and that one's first line, fit below it.
            // The notes then take the rest of the column.
            let split = bottom > limit + 0.01
                && bottom <= pb.limit + 0.01
                && new_notes.split_last().filter(|_| new_notes.len() > before_line).is_some_and(|(last, others)| {
                    let before: f32 = pb.notes.iter().chain(others).map(|n| n.h).sum();
                    pb.body_floor().max(bottom) + NOTE_SEP + before + last.first_piece() <= pb.orig_bottom + 0.01
                });
            if bottom > limit + 0.01 && !split && (l1 > l0 || !column_start) {
                new_notes.truncate(before_line);
                break;
            }
            l1 += 1;
            if matches!(l.end, LineEnd::PageBreak | LineEnd::ColumnBreak) && !pb.web {
                forced_break = Some(l.end);
                break;
            }
            if split {
                break;
            }
        }
        // Widow/orphan control (2-line minimum at either end).
        if forced_break.is_none() && l1 < n && pl.rp.widow_control && n >= 2 {
            if l1 - l0 == 1 && l0 == 0 && !column_start {
                l1 = l0; // orphan: move the first line to the next page
            } else if n - l1 == 1 && l1 - l0 >= 3 {
                l1 -= 1; // widow: take one more line along
            } else if n == 3 && (l0, l1) == (0, 2) && !column_start {
                l1 = l0; // neither part of three lines has two: they move on together
            }
        }
        // A row (text both sides of a floating object) stays together.
        while l1 > l0 && l1 < n && pl.lines.get(l1).is_some_and(|l| l.beside) {
            l1 -= 1;
        }
        // The letter of a drop cap stands whole beside its text, or above it at the end of a column whose
        // next one the text starts.
        if cap_alone && l0 == 0 {
            l1 = 1;
        } else if l0 == 0 && !column_start && forced_break.is_none() {
            let foot = if pb.stays { pb.foot() } else { pb.above(&[]) };
            if let Some((room, (_, lines, _))) = pl.drop_cap_room().zip(pl.drop_cap) {
                let over = pb.y + room.bottom() > foot + 0.01;
                if if pl.rp.drop_cap_height.is_some() || n < lines as usize { over } else { l1 < lines as usize } {
                    l1 = 0;
                }
            } else if l1 == 0
                && let Some(capped) = pl.with_cap_line().filter(|pl| pl.lines.first().is_some_and(|cap| pb.y + cap.height <= foot + 0.01))
            {
                (pl, n, cap_alone) = (Arc::new(capped), n + 1, true);
                continue;
            }
        }
        if l1 == l0 {
            if column_start {
                l1 = l0 + 1; // can't fit even one line on an empty page: overflow
            } else {
                pb.advance(ctx, block, body_top);
                if l0 == 0 {
                    // A section's first paragraph takes its collapsed space before to the new top.
                    let top = pb.y;
                    if starts_section {
                        pb.y += before;
                    }
                    moved = true;
                    above = pb.y - top;
                    if pb.pages.len() != anchor_at.0 {
                        excl_mark = pb.excl.len();
                    }
                    let y0 = (top, pb.y);
                    (float_rects, pl) = anchor_floats(ctx, pb, p, block, y0, excl_mark, &label);
                    anchor_y = y0;
                    anchor_col = (pb.col_x(), pb.col_w());
                    anchor_at = (pb.pages.len(), pb.col);
                    note_reach_back(pb, p, block, &float_rects, anchor_at, (anchor_col.0, anchor_y.0));
                    n = pl.lines.len();
                    (base_width, laid_width) = (pb.col_w(), pb.col_w());
                    widths.clear();
                } else {
                    pushed_down = 0.0;
                }
                continue;
            }
        }
        // Keep only the notes of the lines that are placed.
        let placed_end = pl.lines.get(l1.saturating_sub(1)).map(|l| l.c1).unwrap_or(0);
        new_notes.retain(|n| notes.iter().any(|(ci, nid)| *nid == n.id && *ci < placed_end));
        pb.add_notes(new_notes);
        let x = pb.col_x();
        let y = pb.y + lead;
        // Notes that no longer fit below the text (a long one, or the rest of one continued from
        // the page before) get what's left under it and continue on the next page.
        if !pb.notes.is_empty()
            && !pb.web
            && !pb.stays
            && let Some(placed_bottom) = item_bottom(y, &pl, l0, l1)
            && placed_bottom > pb.bottom + 0.01
        {
            pb.bottom = pb.body_floor().max(placed_bottom).min(pb.orig_bottom);
        }
        let mut items = Vec::new();
        let bottom = pl.lines.get(l1.saturating_sub(1)).map_or(y, |l| y + l.top + l.height - first.top);
        let beyond = (above + lead, shaded_after.min(pb.foot() - bottom));
        push_para(&mut items, StoryRef::Body, &[block as u32], &pl, l0, l1, x, y, laid_width, room, beyond, &ctx.doc.palette());
        // Pictures, shapes and text boxes in these lines (web view: floats placed by this piece).
        let shifts: Vec<(usize, Point)> = pb.pin_shift.iter().filter(|((b, _), _)| *b == block).map(|((_, oi), d)| (*oi, *d)).collect();
        let at = ObjFrame {
            page: Some(PageFrame { sect: pb.sect, origin: (0.0, 0.0), even: pb.number.is_multiple_of(2) }),
            col: if pb.web { (x, width) } else { anchor_col },
            para_y: if pb.web { (y, y) } else { anchor_y },
            table_chr: None,
            shifts: &shifts,
        };
        let placed = place_objects(ctx, StoryRef::Body, &[block as u32], p, &pl, (l0, l1), (x, y), &at, &float_rects, 0);
        items.extend(placed.flow);
        // Line numbers, left of the column.
        // The empty paragraph that only carries a section break has no line number.
        let section_mark = p.section.is_some() && p.text.trim().is_empty();
        if let Some(ln) = pb
            .sect
            .line_numbers
            .clone()
            .filter(|_| !pb.web && !section_mark && !ctx.gone && pl.rp.style != "Header" && p.props.suppress_line_numbers != Some(true))
            && let Some(first) = pl.lines.get(l0)
        {
            for li in l0..l1 {
                let Some(line) = pl.lines.get(li).filter(|l| !l.beside) else { continue };
                // The start value counts from a restart; a continuous section goes on from the last
                // number.
                let n = pb.line_no.unwrap_or(ln.start.saturating_sub(1)).saturating_add(1);
                pb.line_no = Some(n);
                if ln.count_by > 1 && !n.is_multiple_of(ln.count_by) {
                    continue;
                }
                let num = ctx.number_para(n);
                let w = num.lines.first().and_then(|l| l.xs.last().copied()).unwrap_or(10.0);
                let gap = if pb.cols.len() > 1 { LINE_NUMBER_GAP_COLUMNS } else { LINE_NUMBER_GAP };
                let dist = if ln.distance > 0.0 { ln.distance } else { gap };
                let ly = y + (line.top - first.top) + (line.baseline - line.top) - num.lines.first().map(|l| l.baseline).unwrap_or(10.0);
                items.push(Placed::Lines {
                    story: StoryRef::Part(u32::MAX),
                    path: Path(vec![]),
                    para: num.clone(),
                    l0: 0,
                    l1: 1,
                    x: pb.col_x() - dist - w,
                    y: ly,
                    turn: TextDirection::Horizontal,
                });
            }
        }
        if let Some(pg) = pb.page() {
            pg.items.extend(items);
        }
        if !placed.floats.is_empty() && !pb.pages.is_empty() {
            let page = pb.pages.len() - 1;
            pb.floats.entry(page).or_default().extend(placed.floats);
        }
        if let (Some(f), Some(l)) = (pl.lines.get(l0), pl.lines.get(l1 - 1)) {
            pb.y = y + (l.top + l.height - f.top);
            // The paragraphs after one shorter than its drop cap go on beside the letter.
            if (l0, l1) == (0, n)
                && !pb.web
                && let Some(room) = pl.drop_cap_room()
            {
                let area = Rect::new(x + room.x, y + room.y - f.top, room.w, room.h - 2.0 * para::CAP_EDGE);
                if area.bottom() > pb.y {
                    pb.excl.push((area, para::Clear::Beside));
                }
            }
        }
        l0 = l1;
        match forced_break {
            Some(LineEnd::PageBreak) => {
                // A page break right before the empty paragraph that ends its section, when the next
                // section starts a new page: the two make one break, the mark staying on this page
                // (no page holding only the mark).
                let mark_next = l0 >= n
                    && block + 1 == section_end
                    && !pb.next_continuous
                    && ctx.doc.body.get(block + 1).is_some_and(|b| matches!(&**b, Block::Para(q) if q.section.is_some() && q.text.trim().is_empty()));
                if mark_next {
                    pb.prev = None;
                    return;
                }
                pb.new_page(ctx, block, body_top);
                // A page break ending the paragraph leaves its space after on the page it ends.
                if l0 >= n {
                    pb.prev = None;
                    pb.after_break = true;
                    return;
                }
            }
            Some(LineEnd::ColumnBreak) => pb.advance(ctx, block, body_top),
            _ if l0 < n => pb.advance(ctx, block, body_top),
            _ => {}
        }
        // The rest runs as wide as the column it continues in (unequal columns).
        pushed_down = 0.0;
        let equations = ctx.eq_count;
        if l0 < n && !cap_alone && (pb.col_w() - laid_width).abs() > 0.01 {
            let rel = std::mem::take(&mut pb.para_excl);
            widths.push((l0, ctx.line_width(p, pb.col_w())));
            (ctx.margins, ctx.eq_count) = (Some(pb.margins()), first_equation);
            pl = ctx.para_of_widths(p, ctx.line_width(p, base_width), None, &rel, label.clone(), &widths);
            ctx.margins = None;
            pb.para_excl = rel;
            laid_width = pb.col_w();
            n = pl.lines.len();
        }
        // And around the objects that stand there.
        if l0 < n && !cap_alone && anew + pl.clusters.len() <= MOST_ANEW {
            let end = pl.lines.iter().take(l0).map(|line| line.top + line.height).fold(0.0, f32::max);
            let spaced = after > 0.0 && keeps_space_after(ctx.doc, p, neighbors.1);
            if let Some(rel) = around_next(&pb.para_excl, rel_exclusions(&pb.excl, pb.col_x(), (pb.y, pb.y), spaced), (l0, end), pb.col_w()) {
                anew += pl.clusters.len();
                (ctx.margins, ctx.eq_count) = (Some(pb.margins()), first_equation);
                let next = ctx.para_of_widths(p, ctx.line_width(p, base_width), None, &rel, label.clone(), &widths);
                ctx.margins = None;
                // Only where the lines placed already stay as they are, and the next one has room on the page.
                let starts = |pl: &ParaLayout| pl.lines.get(l0).map(|line| line.c0);
                let down = next.lines.get(l0).map_or(0.0, |line| line.top - end);
                let fits = next.lines.get(l0).is_some_and(|line| pb.y + down + line.height <= pb.foot() + 0.01);
                if starts(&next) == starts(&pl) && fits {
                    (pl, pushed_down) = (next, down.max(0.0));
                    pb.para_excl = rel;
                    n = pl.lines.len();
                }
            }
        }
        ctx.eq_count = equations;
    }
    pb.y += room.bottom + after;
    pb.prev = Some((pl.rp.style.clone(), pl.rp.contextual_spacing, after));
    if block == pb.section_first {
        pb.first_end = (n == 1 && pb.col == 0).then_some(pb.y);
    }
}

/// How many characters of one paragraph are laid out anew at most, over all the pages it goes on to: a
/// paragraph as long as a book goes around the objects of its first pages.
const MOST_ANEW: usize = 500_000;

/// What the lines of a paragraph keep clear of when those from line `from` on, which starts at `end` in its
/// own heights, go on in another column `width` wide: the lines above of `before`, those of `next`, the areas
/// in that column from its top on. `None` where nothing is in the way of those lines and nothing was.
fn around_next(before: &[para::Exclusion], next: Vec<para::Exclusion>, (from, end): (usize, f32), width: f32) -> Option<Vec<para::Exclusion>> {
    let here = next.into_iter().filter(|area| area.bottom > 0.01 && area.right > 0.0 && area.left < width).map(|area| para::Exclusion {
        top: area.top + end,
        bottom: area.bottom + end,
        lines: (from, usize::MAX),
        ..area
    });
    let here: Vec<para::Exclusion> = here.collect();
    if here.is_empty() && before.iter().all(|area| area.lines.1 <= from || area.bottom <= end + 0.01) {
        return None;
    }
    let above = before.iter().map(|area| para::Exclusion { lines: (area.lines.0, area.lines.1.min(from)), ..*area });
    Some(above.chain(here).collect())
}

/// Whether the block before `block`, a paragraph or a table's last row, is kept with it.
fn kept_with_previous(doc: &Document, block: usize) -> bool {
    block.checked_sub(1).and_then(|index| doc.body.get(index)).is_some_and(|previous| match &**previous {
        Block::Para(paragraph) => paragraph.section.is_none() && doc.styles.resolve_para(&paragraph.props).keep_next,
        Block::Table(table) => table.props.float.is_none() && table.rows.last().is_some_and(|row| lookahead::keeps_next(doc, row)),
    })
}

fn place_table(ctx: &mut Ctx, pb: &mut PageBuilder, t: &kition_doc_doc::Table, block: usize, section_end: usize, body_top: f32) {
    pb.prev = None;
    pb.after_break = false;
    let width = pb.col_w();
    let mut tl = table::layout_table(ctx, StoryRef::Body, t, &[block as u32], width, 1);
    if let Some(f) = t.props.float.filter(|_| !pb.web) {
        let outset = float_table_outset(ctx, t, &f);
        let h: f32 = tl.rows.iter().map(|r| r.height).sum();
        if h <= pb.bottom - pb.top + 0.01 && place_floating_table(pb, &tl, &f, outset) {
            take_row_notes(ctx, pb, t, 0..t.rows.len());
            return;
        }
        // Too tall for the rest of the page below its anchor: it starts where its offset puts
        // it and carries the rows that don't fit to the next page's top, still floating, the
        // text after it starting there and wrapping around them.
        if h <= pb.bottom - pb.top + 0.01 && f.v_rel == Anchor::Paragraph && f.v_align.is_none() && f.y.is_finite() {
            split_floating_table(ctx, pb, t, &tl, &f, block, body_top);
            return;
        }
        // Too tall for a page: it runs across pages like a table in the text, from its
        // own left edge.
        tl.x = float_table_x(pb, tl.width, &f, outset) - pb.col_x();
    }
    // A table in the text flow starts below the floating objects in its way.
    below_floats(pb, pb.col_x() + tl.x, pb.col_x() + tl.x + tl.width);
    let header_rows: Vec<usize> = (0..t.rows.len()).take_while(|r| t.rows.get(*r).is_some_and(|row| row.props.header)).collect();
    let place = |pb: &mut PageBuilder, row: &table::RowLayout| {
        let x = pb.col_x() + tl.x;
        pb.place_row(row, x);
    };
    // Repeats the header rows on a page the row `ri` starts or goes on on.
    let repeat_headers = |pb: &mut PageBuilder, ri: usize| {
        if !header_rows.contains(&ri) {
            for row in header_rows.iter().filter_map(|header| tl.rows.get(*header)) {
                place(pb, row);
            }
        }
    };
    let header_height: f32 = header_rows.iter().filter_map(|header| tl.rows.get(*header)).map(|row| row.height).sum();
    let in_text = t.props.float.is_none() && !pb.web;
    let keeps = |ri: usize| t.rows.get(ri).is_some_and(|row| lookahead::keeps_next(ctx.doc, row));
    // The first of rows kept together, each with the next: where they have to fit on a page.
    let first_kept: Vec<usize> = (0..t.rows.len())
        .filter(|ri| in_text && keeps(*ri) && ri.checked_sub(1).map_or_else(|| !kept_with_previous(ctx.doc, block), |above| !keeps(above)))
        .collect();
    // The merged cells whose rows are being placed.
    let mut open: Vec<merged::Open> = Vec::new();
    let next_page = |ctx: &mut Ctx, pb: &mut PageBuilder, open: &mut [merged::Open], ri: usize| {
        pb.part_merged(ctx, open);
        pb.advance(ctx, block, body_top);
        repeat_headers(pb, ri);
        let x = pb.col_x() + tl.x;
        pb.resume_merged(open, x);
    };
    for (ri, row) in tl.rows.iter().enumerate() {
        // One that may not be parted is where no page has room for all of it.
        let whole = t.rows.get(ri).is_some_and(|r| r.props.cant_split) && row.own <= pb.orig_bottom - body_top - header_height + 0.01;
        let splittable = !header_rows.contains(&ri) && !whole;
        // On a new page holding only the repeated header rows.
        let mut fresh = false;
        // Rows kept together that do not fit in the rest of the page start on the next one, unless
        // nothing but the table's header rows is above them here.
        if first_kept.contains(&ri) && !pb.at_top() && pb.y > pb.top + header_height + 0.01 {
            let kept = lookahead::kept_rows(ctx.doc, t, &tl, ri, false);
            let capacity = pb.foot() - pb.top;
            let room = pb.bottom - pb.y;
            let following = if kept.open { lookahead::height(ctx, block, section_end, width, None, room - kept.height, capacity).0 } else { 0.0 };
            if kept.height + following > room + 0.01 {
                next_page(ctx, pb, &mut open, ri);
                fresh = true;
            }
        }
        // Footnotes referenced in the row go to the foot of the column it starts in, leaving the
        // rows that much less room.
        let mut notes = row_notes(ctx, pb, t, ri);
        // What is left of the row, and its cells merged with cells below until a part of it is placed.
        let (mut rest, mut cells) = merged::apart(row, ri);
        let mut set = t.rows.get(ri).map_or(0.0, lookahead::set_height);
        // Each pass places the part of the row that fits, then breaks the page.
        for _ in 0..1000 {
            let alone = pb.at_top() || fresh;
            let left = pb.above(&notes) - pb.y;
            // The row is as tall as the cells merged down to it need, but for the space below their text.
            if rest.height <= left + 0.01 && (merged::needed(&open, ri, pb.y) <= left + 0.01 || merged::fits(ctx, &open, ri, pb.y + left)) {
                break;
            }
            // The part of a row that stays here is as tall as the height set for the row: with less
            // room, the row moves on whole.
            let too_low = !alone && (set > left + 0.01 || merged::starts_below(&cells, left));
            let split = if rest.height <= left + 0.01 {
                // Only the text merged down to it does not fit.
                let on = (splittable || alone) && !merged::is_one_piece(&open, ri, pb.y + left);
                on.then(|| (rest.grown(left - rest.height), rest.bare(4.0)))
            } else if splittable && !too_low {
                let shown = merged::shown(&open, ri, pb.y, left);
                table::part_row(&rest, table::part_height(&rest, left, alone).max(set).max(shown).min(left), alone)
            } else {
                None
            };
            match split {
                Some((part, below)) => {
                    pb.add_notes(std::mem::take(&mut notes));
                    let x = pb.col_x() + tl.x;
                    pb.open_merged(&part, std::mem::take(&mut cells), x, alone, &mut open);
                    place(pb, &part);
                    (rest, set) = (Cow::Owned(below), 0.0);
                }
                // A row that does not fit on an empty page, or under the header rows repeated
                // there, is placed anyway and runs into the bottom margin.
                None if alone => break,
                None => {}
            }
            next_page(ctx, pb, &mut open, ri);
            fresh = true;
        }
        let alone = pb.at_top() || fresh;
        pb.add_notes(notes);
        let mut more = merged::needed(&open, ri, pb.y) - rest.height;
        if merged::fits(ctx, &open, ri, pb.bottom) {
            more = more.min(pb.bottom - pb.y - rest.height);
        }
        if more > 0.01 {
            rest = Cow::Owned(rest.grown(more));
        }
        let x = pb.col_x() + tl.x;
        pb.open_merged(&rest, cells, x, alone, &mut open);
        place(pb, &rest);
        pb.close_merged(ctx, ri, &mut open);
    }
}

/// Puts the footnotes referenced in `rows` of the floating table `t`, placed on the current page, at
/// the page's foot.
fn take_row_notes(ctx: &mut Ctx, pb: &mut PageBuilder, t: &kition_doc_doc::Table, rows: std::ops::Range<usize>) {
    for ri in rows {
        let notes = row_notes(ctx, pb, t, ri);
        pb.add_notes(notes);
    }
}

/// Places the endnotes `ids` below the text, which ends with `block`: in every column they stand in with a
/// line above them. One that does not fit there goes on in the next column or page, from line to line.
fn place_endnotes(ctx: &mut Ctx, pb: &mut PageBuilder, ids: Vec<u32>, block: usize) {
    let mut ruled = false;
    for id in ids {
        let mut rest = note_of(ctx, kition_doc_doc::PartKind::Endnote, id, pb.col_w());
        while let Some(note) = rest.take() {
            let gap = if ruled { 0.0 } else { NOTE_SEP };
            let room = pb.bottom - pb.y - gap;
            let fits = note.h <= room + 0.01;
            let cuts = if fits { Vec::new() } else { note.cuts() };
            // A column always takes something, so this ends.
            let cut = cuts.iter().rev().find(|&&cut| cut <= room + 0.01).or(cuts.first().filter(|_| pb.at_top())).copied();
            let (head, tail) = match cut {
                Some(cut) => {
                    let (head, tail) = note.split(cut);
                    (Some(head), Some(tail))
                }
                None if fits || pb.at_top() => (Some(note), None),
                None => (None, Some(note)),
            };
            if let Some(head) = head {
                let (x, y) = (pb.col_x(), pb.y + gap);
                if let Some(page) = pb.page() {
                    if !ruled {
                        let (y, border) = (y - gap / 2.0, Border::single(0.5));
                        page.items.push(Placed::Rule { x0: x, y0: y, x1: x + 144.0, y1: y, border });
                    }
                    page.items.extend(head.items.into_iter().map(|mut item| {
                        item.translate(x, y);
                        item
                    }));
                }
                pb.y = y + head.h;
                ruled = true;
            }
            if tail.is_some() {
                let top = pb.top;
                pb.advance(ctx, block, top);
                ruled = false;
            }
            rest = tail.map(|note| note.widened(ctx, pb.col_w()));
        }
    }
}

/// Footnote `id` laid out `width` wide, to stand at the foot of a column; `None` when there is no such note.
fn note_box(ctx: &mut Ctx, id: u32, width: f32) -> Option<NoteBox> {
    note_of(ctx, kition_doc_doc::PartKind::Footnote, id, width)
}

/// Note `id`, of `kind`, laid out `width` wide; `None` when there is no such note.
fn note_of(ctx: &mut Ctx, kind: kition_doc_doc::PartKind, id: u32, width: f32) -> Option<NoteBox> {
    let blocks = ctx.doc.parts.get(&id).filter(|p| p.kind == kind)?.blocks.clone();
    let before = Arc::new((ctx.counters.clone(), ctx.eq_count));
    let BoxLayout { items, height: h, .. } = layout_box(ctx, StoryRef::Part(id), &blocks, &[], width, None, 0, None, None);
    Some(NoteBox { id, items, h, cont: false, width, before, widths: Widths::default() })
}

/// The footnotes referenced in row `ri` of `t` (its cells' paragraphs, their text boxes and nested
/// tables, in order) that aren't at the page's foot yet, laid out.
fn row_notes(ctx: &mut Ctx, pb: &PageBuilder, t: &kition_doc_doc::Table, ri: usize) -> Vec<NoteBox> {
    fn collect(doc: &Document, blocks: &Blocks, ids: &mut Vec<u32>, depth: usize) {
        for block in blocks {
            match &**block {
                Block::Para(p) => {
                    for o in &p.objects {
                        if let InlineObject::NoteRef { id, .. } = o {
                            ids.push(*id);
                        }
                        ids.extend(o.text_boxes().into_iter().flat_map(|id| doc.notes_in_text_box(id)));
                    }
                }
                Block::Table(t) if depth < 8 => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            collect(doc, &cell.blocks, ids, depth + 1);
                        }
                    }
                }
                Block::Table(_) => {}
            }
        }
    }
    let mut ids = Vec::new();
    if pb.web {
        return Vec::new();
    }
    for cell in t.rows.get(ri).map(|r| r.cells.as_slice()).unwrap_or(&[]) {
        collect(ctx.doc, &cell.blocks, &mut ids, 0);
    }
    let mut notes: Vec<NoteBox> = Vec::new();
    for id in ids {
        if !pb.has_note(id) && !notes.iter().any(|n| n.id == id) {
            notes.extend(note_box(ctx, id, pb.note_width()));
        }
    }
    notes
}

/// Place floating table `tl` (`w:tblpPr`): at its own position, which takes no room in the text
/// flow; the text after it wraps around it. `false`: one positioned from its anchor runs past
/// the page's foot, and is left to run on in the text flow.
fn place_floating_table(pb: &mut PageBuilder, tl: &table::TableLayout, f: &TableFloat, outset: f32) -> bool {
    let h: f32 = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    {
        let s = pb.sect;
        // The text a table anchored to it stands in: where the next paragraph starts.
        let v_area = match f.v_rel {
            Anchor::Page => (0.0, s.page_height),
            Anchor::Margin => (s.margin_top, s.text_height()),
            _ => (pb.y, 0.0),
        };
        let x = float_table_x(pb, w, f, outset);
        let r = clear_of_float_tables(Rect::new(x, align_in(v_area, f.y, h, f.v_align), w, h), f, &pb.float_tables);
        if r.bottom() > pb.bottom + 0.01 && !pb.at_top() && f.v_rel == Anchor::Paragraph {
            return false;
        }
        if let Some(pg) = pb.page() {
            let mut y = r.y;
            for row in &tl.rows {
                pg.items.extend(unmarked(row.items.iter().cloned()).map(|mut it| {
                    it.translate(r.x, y);
                    it
                }));
                y += row.height;
            }
        }
        let area = float_table_area(r, tl, f);
        pb.excl.push((area, para::Clear::Beside));
        pb.float_tables.push(area);
    }
    true
}

/// Place floating table `tl` positioned from its anchor that runs past the page's foot: the rows
/// that fit where its offset puts it, the rest at the next page's top, both floating (text wraps
/// around them); the text after it continues on the next page.
fn split_floating_table(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    t: &kition_doc_doc::Table,
    tl: &table::TableLayout,
    f: &TableFloat,
    block: usize,
    body_top: f32,
) {
    let outset = float_table_outset(ctx, t, f);
    let w = tl.width.clamp(1.0, 100_000.0);
    let mut x = float_table_x(pb, w, f, outset);
    let from = pb.y + f.y.clamp(0.0, (pb.bottom - pb.y).max(0.0));
    // The text beside the rows from `y0` down to where they end keeps clear of them.
    let beside = |pb: &mut PageBuilder, x: f32, y0: f32| {
        let area = float_table_area(Rect::new(x, y0, w, pb.y - y0), tl, f);
        pb.excl.push((area, para::Clear::Beside));
        pb.float_tables.push(area);
    };
    pb.y = from;
    let mut open: Vec<merged::Open> = Vec::new();
    // The first of the rows that are on the next page, and where the text goes on there.
    let mut second: Option<usize> = None;
    let mut after = pb.top;
    for (ri, row) in tl.rows.iter().enumerate() {
        let (mut row, cells) = merged::apart(row, ri);
        let room = pb.bottom - pb.y;
        let fits = row.height <= room + 0.01
            && (merged::needed(&open, ri, pb.y) <= room + 0.01 || merged::fits(ctx, &open, ri, pb.bottom))
            && !merged::starts_below(&cells, room);
        if second.is_none() && !fits {
            if ri > 0 {
                pb.part_merged(ctx, &mut open);
                beside(pb, x, from);
                take_row_notes(ctx, pb, t, 0..ri);
            }
            pb.advance(ctx, block, body_top);
            (after, pb.y) = (pb.y, pb.top);
            x = float_table_x(pb, w, f, outset);
            pb.resume_merged(&mut open, x);
            second = Some(ri);
        }
        let mut more = merged::needed(&open, ri, pb.y) - row.height;
        if merged::fits(ctx, &open, ri, pb.bottom) {
            more = more.min(pb.bottom - pb.y - row.height);
        }
        if more > 0.01 {
            row = Cow::Owned(row.grown(more));
        }
        pb.open_merged(&row, cells, x, second.is_some(), &mut open);
        pb.place_row(&row, x);
        pb.close_merged(ctx, ri, &mut open);
    }
    match second {
        Some(ri) => {
            let top = pb.top;
            beside(pb, x, top);
            take_row_notes(ctx, pb, t, ri..tl.rows.len());
        }
        // It fits after all, its merged text without the space below it.
        None => {
            beside(pb, x, from);
            take_row_notes(ctx, pb, t, 0..tl.rows.len());
            pb.advance(ctx, block, body_top);
            after = pb.y;
        }
    }
    pb.y = after;
}

/// The area a floating table's `x` is measured in: its start and width on the page.
fn float_table_h_area(pb: &PageBuilder, f: &TableFloat) -> (f32, f32) {
    let s = pb.sect;
    match f.h_rel {
        Anchor::Page => (0.0, s.page_width),
        Anchor::Margin => (s.margin_left + s.gutter, s.text_width()),
        _ => (pb.col_x(), pb.col_w()),
    }
}

/// A floating table's left edge on the page (`outset`: [`float_table_outset`]).
fn float_table_x(pb: &PageBuilder, w: f32, f: &TableFloat, outset: f32) -> f32 {
    align_in(float_table_h_area(pb, f), f.x, w, f.h_align) - outset
}

/// Move `pb.y` below the floating objects in the way of something spanning `x0..x1` that
/// starts there (a table in the text flow doesn't wrap around them).
fn below_floats(pb: &mut PageBuilder, x0: f32, x1: f32) {
    pb.y = below(&pb.excl, pb.y, x0, x1);
}

/// `y`, moved below the wrap areas in `excl` in the way of something spanning `x0..x1` that
/// starts there.
fn below(excl: &[(Rect, para::Clear)], mut y: f32, x0: f32, x1: f32) -> f32 {
    for _ in 0..64 {
        let in_the_way = excl.iter().filter(|(r, _)| r.y <= y + 0.01 && r.bottom() > y && r.x < x1 && r.right() > x0);
        let Some(bottom) = in_the_way.map(|(r, _)| r.bottom()).reduce(f32::max) else { break };
        y = bottom;
    }
    y
}

fn headers_footers(ctx: &mut Ctx, pages: &mut [Page], sections: &[(usize, &SectionProps)]) {
    let total = pages.len() as u32;
    // Pages per section.
    let mut per_section: HashMap<usize, u32> = HashMap::new();
    for p in pages.iter() {
        *per_section.entry(p.section).or_default() += 1;
    }
    let even_odd = ctx.doc.settings.even_odd_headers;
    let mut first_of_section: HashSet<usize> = HashSet::new();
    let mut seen = HashSet::new();
    for (i, p) in pages.iter().enumerate() {
        if !p.blank && seen.insert(p.section) {
            first_of_section.insert(i);
        }
    }
    for (i, page) in pages.iter_mut().enumerate() {
        let Some((_, sect)) = sections.get(page.section) else { continue };
        if page.blank {
            continue;
        }
        // The document grid holds body text only.
        (ctx.grid_pitch, ctx.char_grid) = (None, None);
        let pick = |set: kition_doc_doc::section::HeaderSet| -> Option<u32> {
            if sect.title_page && first_of_section.contains(&i) {
                return set.first;
            }
            if even_odd && page.number % 2 == 0 {
                return set.even.or(set.default);
            }
            set.default
        };
        let hid = pick(shown_set(sections, page.section, |s| s.headers));
        let fid = pick(shown_set(sections, page.section, |s| s.footers));
        ctx.fields.page = page.number;
        ctx.fields.page_format = sect.page_number_format;
        ctx.fields.pages = total;
        ctx.fields.section_pages = per_section.get(&page.section).copied().unwrap_or(1);
        ctx.fields.section = page.section as u32 + 1;
        let w = sect.text_width();
        let x = sect.margin_left + sect.gutter;
        if let Some(id) = hid
            && let Some(part) = ctx.doc.parts.get(&id)
        {
            let blocks = part.blocks.clone();
            let frame = PageFrame { sect, origin: (x, sect.header), even: page.number.is_multiple_of(2) };
            let mut items = layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, Some(frame), None).items;
            for it in &mut items {
                it.translate(x, sect.header);
            }
            page.header = items;
            page.header_story = Some(id);
        }
        if let Some(id) = fid
            && let Some(part) = ctx.doc.parts.get(&id)
        {
            let blocks = part.blocks.clone();
            // The footer's height fixes where it sits, which page-relative floats need.
            let h = layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, None, None).height;
            let frame = PageFrame { sect, origin: (x, sect.page_height - sect.footer - h), even: page.number.is_multiple_of(2) };
            let mut items = layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, Some(frame), None).items;
            for it in &mut items {
                it.translate(x, sect.page_height - sect.footer - h);
            }
            page.footer = items;
            page.footer_story = Some(id);
        }
    }
}

/// Is an object floating (not laid out inline)?
pub fn is_floating(o: &InlineObject) -> bool {
    o.is_floating()
}

/// Milliseconds since an arbitrary epoch (monotonic on native; the browser's clock on the web).
pub fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    // `Instant::now()` panics on wasm32-unknown-unknown, so ask the browser's clock.
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        if ms.is_finite() { ms } else { 0.0 }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_auto_paragraph_spacing;
#[cfg(test)]
mod tests_auto_spacing;
#[cfg(test)]
mod tests_bidi;
#[cfg(test)]
mod tests_box_margins;
#[cfg(test)]
mod tests_camera;
#[cfg(test)]
mod tests_cell_borders;
#[cfg(test)]
mod tests_cell_spacing;
#[cfg(test)]
mod tests_column_start;
#[cfg(test)]
mod tests_compression;
#[cfg(test)]
mod tests_control_marks;
#[cfg(test)]
mod tests_drop_cap;
#[cfg(test)]
mod tests_east_asian_justify;
#[cfg(test)]
mod tests_emphasis;
#[cfg(test)]
mod tests_equation_lines;
#[cfg(test)]
mod tests_equation_marks;
#[cfg(test)]
mod tests_field_tabs;
#[cfg(test)]
mod tests_font_slots;
#[cfg(test)]
mod tests_grid_multiples;
#[cfg(test)]
mod tests_held_breaks;
#[cfg(test)]
mod tests_keep_chain;
#[cfg(test)]
mod tests_keep_list;
#[cfg(test)]
mod tests_keep_table;
#[cfg(test)]
mod tests_kept_rows;
#[cfg(test)]
mod tests_line_end_marks;
#[cfg(test)]
mod tests_metafile_text;
#[cfg(test)]
mod tests_narrow_spaces;
#[cfg(test)]
mod tests_note_numbers;
#[cfg(test)]
mod tests_note_places;
#[cfg(test)]
mod tests_outlines;
#[cfg(test)]
mod tests_paragraph_borders;
#[cfg(test)]
mod tests_paragraph_shading;
#[cfg(test)]
mod tests_picture_grid_lines;
#[cfg(test)]
mod tests_picture_lines;
#[cfg(test)]
mod tests_raised_lines;
#[cfg(test)]
mod tests_reaching_floats;
#[cfg(test)]
mod tests_see_through_text;
#[cfg(test)]
mod tests_shown;
#[cfg(test)]
mod tests_tab_breaks;
#[cfg(test)]
mod tests_table_columns;
