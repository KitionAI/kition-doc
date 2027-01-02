//! Paragraph layout: resolve runs, shape them into clusters, break lines (first-fit, as word
//! processors do), place tabs, list labels and alignment.

use std::collections::VecDeque;
use std::sync::Arc;

use kition_doc_doc::numbering::{Level, LevelSuffix};
use kition_doc_doc::para::{COLUMN_BREAK, InlineObject, LINE_BREAK, MAX_OBJECT, NoteKind, OBJ, PAGE_BREAK, SOFT_HYPHEN};
use kition_doc_doc::props::{Align, AlignLast, CharProps, JustifyBy, LineSpacing, ParaProps, TabAlign, TabLeader, TabStop};
use kition_doc_doc::resolve::{ResolvedChar, ResolvedPara, TextAlignment};
use kition_doc_doc::section::CharGrid;
use kition_doc_doc::{Document, Paragraph, Run};
use kition_doc_fonts::FaceRef;
use kition_office_core::math::MathJc;

use crate::fields::{FieldCtx, field_text_with};
pub use crate::two_lines::CombinedGroup;

/// A face at a size with the formatting needed to draw it.
#[derive(Clone, Debug)]
pub struct StyleRun {
    pub face: FaceRef,
    pub size: f32,
    /// Glyph width multiplier after character scale and manual group fitting.
    pub width_scale: f32,
    pub synth_bold: bool,
    pub synth_italic: bool,
    pub rc: Arc<ResolvedChar>,
    /// Line ascent/descent at this size, points.
    pub ascent: f32,
    pub descent: f32,
    /// The room the letters' shadow, glow or reflection takes above and below that, points.
    pub effects: (f32, f32),
    /// Baseline shift (superscript etc.), points, positive up, with `align`.
    pub shift: f32,
    /// How far its text stands above the baseline of a line whose text is not lined up by its
    /// baselines (`ResolvedPara::text_alignment`): that line's baseline is the edge, or the middle,
    /// its text is lined up by. 0 in any other line.
    pub align: f32,
    /// Sub-row baseline displacement for combined text, excluded from logical line metrics.
    pub row_shift: f32,
}

/// A positioned glyph inside its cluster.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub gid: u32,
    /// Offset from the cluster's x, points.
    pub dx: f32,
    pub dy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClKind {
    Text,
    Space,
    Tab,
    LineBreak,
    PageBreak,
    ColumnBreak,
    /// Inline object with its index in `Paragraph::objects`.
    Object(usize),
    /// Zero-width marker (bookmark, comment anchor) or hidden text.
    Marker,
}

/// The smallest unit of layout: a grapheme cluster (or object, tab, break).
#[derive(Clone, Debug)]
pub struct Cluster {
    pub start: usize,
    pub end: usize,
    pub adv: f32,
    pub kind: ClKind,
    /// Index into `ParaLayout::styles`.
    pub style: u16,
    /// Glyph range in `ParaLayout::glyphs`.
    pub g0: u32,
    pub g1: u32,
    /// A line may break after this cluster.
    pub break_after: bool,
    /// Height above the baseline for objects (images), points.
    pub obj_h: f32,
    /// Depth below the baseline for objects (equations), points.
    pub obj_d: f32,
    /// The cluster is a decimal separator (decimal tabs align on it).
    pub dot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    /// Wrapped (or last line).
    Wrap,
    LineBreak,
    PageBreak,
    ColumnBreak,
    /// End of paragraph.
    Para,
}

/// A laid-out line. Coordinates are relative to the paragraph's content box: x from the
/// column's left edge, y from the top of the first line.
#[derive(Clone, Debug)]
pub struct Line {
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    /// How far the line's text reaches below its baseline (its fonts' descent), points: the
    /// line's text ends at `baseline + descent`, which may be above its bottom.
    pub descent: f32,
    /// Cluster index range.
    pub c0: usize,
    pub c1: usize,
    /// x of each cluster in the line, plus the end x (len = c1 - c0 + 1).
    pub xs: Vec<f32>,
    /// For tab clusters: the leader to draw across them.
    pub leaders: Vec<(usize, TabLeader)>,
    pub end: LineEnd,
    /// Byte range of the paragraph covered by the line.
    pub start: usize,
    pub stop: usize,
    /// Left and right edges available to the line.
    pub left: f32,
    pub right: f32,
    /// The line ends at a hyphenation point: (style, glyph, advance) of the hyphen drawn there.
    pub hyphen: Option<(u16, u32, f32)>,
    /// The text continues the previous line's row on the far side of a floating object (same top
    /// and height): one row, two lines. Row counts (line numbers, keeping rows on one page) skip it.
    pub beside: bool,
    /// Bidirectional lines (right-to-left text, or any line of a right-to-left paragraph): each
    /// cluster's visual box, in cluster order (len = c1 - c0), after the Unicode Bidirectional
    /// Algorithm reordered the line. Empty for plain left-to-right lines, whose clusters sit at
    /// `xs`. Read cluster geometry through [`Line::cl_left`] and friends, which handle both.
    pub vis: Vec<VisCl>,
    /// The paragraph reads right to left (its start edge is on the right).
    pub rtl: bool,
}

/// Where a cluster of a bidirectional line is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisCl {
    /// Left edge and width, points (paragraph coordinates, like `Line::xs`).
    pub x: f32,
    pub w: f32,
    /// Embedding level after rule L1 of UAX #9 (odd = right to left).
    pub level: u8,
}

impl VisCl {
    pub fn is_rtl(&self) -> bool {
        self.level % 2 == 1
    }
    /// The edge a caret before this cluster sits at (right edge of right-to-left text).
    pub fn leading(&self) -> f32 {
        if self.is_rtl() { self.x + self.w } else { self.x }
    }
    /// The edge a caret after this cluster sits at.
    pub fn trailing(&self) -> f32 {
        if self.is_rtl() { self.x } else { self.x + self.w }
    }
}

impl Line {
    /// Left edge of cluster `k` (a paragraph cluster index on this line).
    pub fn cl_left(&self, k: usize) -> Option<f32> {
        let i = k.checked_sub(self.c0)?;
        if self.vis.is_empty() { self.xs.get(i).copied() } else { self.vis.get(i).map(|v| v.x) }
    }
    /// Right edge of cluster `k`.
    pub fn cl_right(&self, k: usize) -> Option<f32> {
        let i = k.checked_sub(self.c0)?;
        if self.vis.is_empty() { self.xs.get(i + 1).copied() } else { self.vis.get(i).map(|v| v.x + v.w) }
    }
    /// Is cluster `k` right-to-left text?
    pub fn cl_rtl(&self, k: usize) -> bool {
        k.checked_sub(self.c0).and_then(|i| self.vis.get(i)).is_some_and(VisCl::is_rtl)
    }
    /// Caret x after the line's last cluster (its logical end), hyphen included.
    pub fn end_x(&self) -> f32 {
        let h = self.hyphen.map_or(0.0, |h| h.2);
        if !self.rtl && !self.vis.is_empty() && self.vis.iter().all(|v| v.level == 0) {
            return self.xs.last().copied().unwrap_or(self.left);
        }
        match self.vis.last() {
            Some(v) if v.is_rtl() => v.x - h,
            Some(v) => v.x + v.w + h,
            None => self.xs.last().copied().unwrap_or(self.left),
        }
    }
    /// x of the line's visual end for the paragraph's direction, where its paragraph mark goes:
    /// the right edge of the rightmost cluster in a left-to-right paragraph, the left edge of the
    /// leftmost in a right-to-left one. Differs from [`Line::end_x`] when the logically last text
    /// runs the other way (Hebrew ending a left-to-right paragraph, Latin ending a right-to-left one).
    pub fn visual_end_x(&self) -> f32 {
        let end = self.end_x();
        if self.rtl { self.vis.iter().map(|v| v.x).fold(end, f32::min) } else { self.vis.iter().map(|v| v.x + v.w).fold(end, f32::max) }
    }
    /// x where the hyphen of a hyphenated line (advance `adv`) is drawn.
    pub fn hyphen_x(&self, adv: f32) -> f32 {
        match self.vis.last() {
            Some(v) if v.is_rtl() => v.x - adv,
            Some(v) => v.x + v.w,
            None => self.xs.last().copied().unwrap_or(0.0) - adv,
        }
    }
    /// Visual extents, left to right, of clusters `k0..k1`: one span on a left-to-right line,
    /// possibly several where bidirectional text splits a logical range.
    pub fn spans(&self, k0: usize, k1: usize) -> Vec<(f32, f32)> {
        let (k0, k1) = (k0.max(self.c0), k1.min(self.c1));
        if k0 >= k1 {
            return Vec::new();
        }
        if self.vis.is_empty() {
            return match (self.cl_left(k0), self.cl_left(k1).or_else(|| self.xs.last().copied())) {
                (Some(a), Some(b)) => vec![(a, b)],
                _ => Vec::new(),
            };
        }
        let mut boxes: Vec<(f32, f32)> =
            self.vis.get(k0 - self.c0..k1 - self.c0).unwrap_or(&[]).iter().filter(|v| v.w > 0.0).map(|v| (v.x, v.x + v.w)).collect();
        boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f32, f32)> = Vec::new();
        for (a, b) in boxes {
            match out.last_mut() {
                Some(last) if a <= last.1 + 0.01 => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }
}

/// The list label drawn on the first line.
#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    /// The style of its last letter (its size and spacing).
    pub style: u16,
    pub glyphs: Vec<Glyph>,
    /// Its glyphs by the style (and so the face) that shapes them: a label in a Latin font
    /// takes the letters it lacks (a full-width `．`) from a fallback face.
    pub runs: Vec<LabelRun>,
    pub x: f32,
    pub width: f32,
    /// How much earlier the text after it starts: half the opening mark the label begins with,
    /// where the paragraph compresses such marks at a line's start. The label itself stays whole.
    pub open: f32,
}

/// Glyphs of a list label in one style, and the bytes of its text they show.
#[derive(Clone, Debug)]
pub struct LabelRun {
    pub style: u16,
    pub glyphs: std::ops::Range<usize>,
    pub text: std::ops::Range<usize>,
}

/// Where a drop cap's letter hangs, from its place in the first line: how far to the left, and how far
/// below that line's baseline its own baseline and the edges of the lines it spans are. `above`: it stands
/// above the text, with no room for a line beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DropCapPlace {
    pub left: f32,
    pub baseline: f32,
    pub top: f32,
    pub bottom: f32,
    pub above: bool,
}

/// A laid-out paragraph.
#[derive(Clone, Debug)]
pub struct ParaLayout {
    pub rp: ResolvedPara,
    pub styles: Vec<StyleRun>,
    pub glyphs: Vec<Glyph>,
    pub clusters: Vec<Cluster>,
    pub lines: Vec<Line>,
    pub label: Option<Label>,
    /// Sum of line heights (without space before/after).
    pub height: f32,
    /// The lines from this one on keep clear of floating objects with the space after the paragraph.
    pub closing: usize,
    pub text_len: usize,
    /// Paragraph contains fields whose text depends on the page.
    pub has_page_fields: bool,
    /// Note references (part id) in this paragraph, by cluster index.
    pub notes: Vec<(usize, u32)>,
    /// Proofing issues: (byte start, byte end, grammar?).
    pub issues: Vec<(usize, usize, bool)>,
    /// Drop cap: (clusters at the start that form it, lines it drops, width with its gap).
    pub drop_cap: Option<(usize, u8, f32)>,
    /// Clusters after which the line may break with a hyphen (soft hyphens, auto hyphenation), sorted.
    pub hyph_after: Vec<u32>,
    /// Spaces made half an em by balanced single-byte and double-byte widths, by cluster index,
    /// sorted: they never shrink to fit a justified line.
    pub firm_spaces: Vec<u32>,
    /// Bidi embedding level of each byte of the paragraph text (UAX #9, before the per-line
    /// rule L1). Empty when the paragraph is plain left-to-right text.
    pub bidi_levels: Vec<u8>,
    /// Width of the drop cap letter itself (without the gap to the text).
    pub drop_cap_w: f32,
    /// Where the drop cap's letter hangs.
    pub drop_cap_place: DropCapPlace,
    /// Laid-out equations by object index.
    pub maths: Vec<(usize, Arc<crate::math::MathLayout>)>,
    /// The text boxes in its lines that take their text's size, by object index ([`ParaEnv::fitted`]).
    pub fitted: Vec<(usize, f32, f32)>,
    /// Uncached `EQ` fields drawn from their field codes, by object index.
    pub eq_fields: Vec<(usize, Arc<crate::math::MathLayout>)>,
    /// Display equations (on lines of their own): cluster index and justification.
    pub displays: Vec<(usize, kition_office_core::math::MathJc)>,
    /// Byte ranges of the text laid out as nothing ([`left_out`]): hidden text that is not shown,
    /// tracked deletions in the final text. Resolved as laid out, table formatting included.
    pub left_out: Vec<std::ops::Range<usize>>,
    /// The text drawn by clusters that stand for an object (field results, note numbers,
    /// equations) rather than for the paragraph's own text, by cluster index, sorted, with each of
    /// the cluster's glyphs' byte range in that text (a ligature's glyph spans its letters).
    pub shown: Vec<(usize, String, Vec<std::ops::Range<usize>>)>,
    /// Two editable sub-rows per logical group, sorted and disjoint by cluster range.
    /// Runs set across the line in vertical text (`w:eastAsianLayout w:vert`), by cluster
    /// range: the first cluster takes one em along the line, the rest none (see
    /// `display::lines`).
    /// A character standing upright on its own ([`Upright::Alone`]) is a range too, and keeps its
    /// width along the line.
    pub across: Vec<std::ops::Range<usize>>,
    /// Which characters stand upright where the text runs top to bottom.
    pub upright: Upright,
    pub combined: Vec<CombinedGroup>,
    /// Content-control marks: the byte offset of the character beside each, and the ascent and
    /// descent it gives its line ([`control_marks`]).
    pub control_marks: Vec<(usize, f32, f32)>,
}

/// What a table style gives the text of a cell: its paragraph and run formatting, with the
/// cell's conditional formatting (header row, first column…) applied. It sits between document
/// defaults and the paragraph's style (`StyleSheet::resolve_para_in`, `resolve_char_in`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellText {
    pub para: ParaProps,
    pub chr: CharProps,
}

/// Inputs that change a paragraph's layout beyond its own content.
pub struct ParaEnv<'a> {
    pub doc: &'a Document,
    /// Column width, points.
    pub width: f32,
    /// The paper left and right of the column, points: room for a drop cap in the margin (none in a
    /// table cell, a text box, a note, a header or a footer).
    pub margins: (f32, f32),
    pub label: Option<(String, Level)>,
    pub fields: &'a FieldCtx,
    pub show_hidden: bool,
    /// Leave tracked deletions out, like hidden text (the final, "No Markup" text).
    pub hide_deleted: bool,
    /// The table style's formatting for text in this paragraph's cell (`None` outside tables).
    pub table: Option<&'a CellText>,
    pub proofing: bool,
    /// Areas text must flow around (floating objects), relative to the paragraph: x from the
    /// column's left edge, y from the top of the first line.
    pub exclusions: &'a [Exclusion],
    /// Automatic equation numbers used before this paragraph.
    pub eq_number: u32,
    /// Section line grid in points (absent in web view and in ordinary table cells).
    pub grid_pitch: Option<f32>,
    /// The section's character grid.
    pub char_grid: Option<CharGrid>,
    /// The text runs top to bottom (a turned section): runs set across the line take one em.
    pub vertical: bool,
    /// Which characters stand upright where the text runs top to bottom.
    pub upright: Upright,
    /// Kerned text sets neighbouring full-width marks closer ([`Document::kerns_punctuation`]).
    pub kern_marks: bool,
    /// What holds the text.
    pub held: Held,
    /// The lines from each of these on run as wide as it says: a paragraph that goes on in columns of
    /// other widths, in order.
    pub widths: &'a [(usize, f32)],
    /// The text boxes in the lines that take their text's size, by index among the objects: how wide and
    /// how tall they are.
    pub fitted: &'a [(usize, f32, f32)],
}

/// Which characters stand upright in text that runs top to bottom; the others lie along the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Upright {
    /// East Asian characters: table cells and sections.
    #[default]
    EastAsian,
    /// Those, and a dash, digit or Latin letter standing on its own in an East Asian font: text
    /// boxes whose text direction is East Asian (a page number such as "— 3 —").
    Alone,
    /// None: the text is turned as a whole.
    None,
}

/// What holds the text being laid out. In a cell or a box no mark hangs past the edge, and breaks to
/// another page or column do not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Held {
    /// The columns of a page, a header, a footer or a note.
    #[default]
    Page,
    /// A text box.
    Box,
    /// A table cell.
    Cell,
}

/// An area text wraps around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exclusion {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub clear: Clear,
    /// The paragraph's space above its first line, which keeps clear of the area with the line.
    pub above: f32,
    /// Whether the paragraph's space after keeps clear of it too, with its last line (not where the
    /// next paragraph closes up to it).
    pub spaced: bool,
    /// The lines of the paragraph it is in the way of: from the first up to the second (see [`ALL_LINES`]).
    pub lines: (usize, usize),
}

/// Every line of a paragraph.
pub const ALL_LINES: (usize, usize) = (0, usize::MAX);

impl Exclusion {
    /// The area as the first line of its paragraph meets it, `first`, and the last one with the
    /// space `after` the paragraph. An outline is followed by the lines alone.
    pub(crate) fn met_by(&self, first: bool, after: Option<f32>) -> Exclusion {
        if self.clear.is_outline() {
            return *self;
        }
        let below = after.filter(|after| self.spaced && after.is_finite()).map_or(0.0, |after| after.max(0.0));
        let above = if first { self.above.max(0.0) } else { 0.0 };
        Exclusion { top: self.top - below, bottom: self.bottom + above, ..*self }
    }
}

/// How text keeps clear of a wrap area.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Clear {
    /// Beside it on either side (square wrapping): every line it meets.
    #[default]
    Beside,
    /// Only above and below it (top and bottom wrapping).
    Below,
    /// Beside it where it meets a line's text, not just the line (a slice of a tight or through
    /// wrap's polygon): text wrapped around an outline.
    Outline,
    /// The same around a through wrap's polygon, which reaches `above` and `below` the slice: text
    /// runs on through an outline that is inside one line of it.
    Through { above: f32, below: f32 },
}

impl Clear {
    /// Whether the area is a slice of an outline.
    pub(crate) fn is_outline(&self) -> bool {
        matches!(self, Clear::Outline | Clear::Through { .. })
    }
}

struct Builder<'a> {
    env: &'a ParaEnv<'a>,
    /// What the text of the paragraph's lines is lined up by.
    alignment: TextAlignment,
    styles: Vec<StyleRun>,
    /// Hash of a style's format → (index in `styles`, small caps), see `style`.
    style_index: std::collections::HashMap<u64, Vec<(u16, bool, bool)>>,
    glyphs: Vec<Glyph>,
    clusters: Vec<Cluster>,
    /// Bidi level per byte of the paragraph text (empty: all left to right).
    levels: Vec<u8>,
    /// Text drawn by clusters that stand for an object, by cluster index (see `ParaLayout::shown`).
    shown: Vec<(usize, String, Vec<std::ops::Range<usize>>)>,
    /// Paragraph offsets of the spaces beside Chinese, Japanese or Korean characters, sorted, when
    /// the document balances single-byte and double-byte widths: they are half an
    /// em wide (their font's ascent and descent still count).
    ea_spaces: Vec<usize>,
}

/// What a piece of text is shaped as: one face, case, script formatting and direction.
#[derive(Clone, Copy)]
struct SegKey {
    face: Option<FaceRef>,
    /// `face` draws characters the run's font (and its stand-in) lacks: the line takes that
    /// face's own height.
    filler: bool,
    small: bool,
    /// Formatted with the complex-script properties (Persian, Arabic, Hebrew…).
    complex: bool,
    east_asian: bool,
    /// In the default East Asian font, as the run names none.
    default: bool,
    /// Odd bidi level: shaped right to left.
    rtl: bool,
}

impl SegKey {
    fn same(&self, o: &SegKey) -> bool {
        self.face.map(|f| f.id()) == o.face.map(|f| f.id())
            && self.filler == o.filler
            && self.small == o.small
            && self.complex == o.complex
            && self.east_asian == o.east_asian
            && self.default == o.default
            && self.rtl == o.rtl
    }
}

/// Combining marks and joiners (bidi classes NSM, BN: harakat, ZWNJ, ZWJ) belong to the
/// character before them: same font, same shaping run, so Arabic joining isn't broken.
fn is_mark(c: char) -> bool {
    use unicode_bidi::BidiClass::{BN, NSM};
    matches!(unicode_bidi::bidi_class(c), NSM | BN) && !c.is_control()
}

/// The face for `c` when what follows it asks for an emoji.
fn as_emoji(c: char, after: Option<&str>) -> Option<FaceRef> {
    after.filter(|after| after.starts_with(kition_doc_fonts::EMOJI_PRESENTATION)).and_then(|_| kition_doc_fonts::emoji_face(c))
}

/// Bidi embedding levels per byte of `text` (UAX #9 rules up to I2), or empty when the
/// paragraph is left to right and has no right-to-left characters.
pub fn bidi_levels(text: &str, rtl_para: bool) -> Vec<u8> {
    if !rtl_para && !text.chars().any(kition_doc_fonts::is_rtl) {
        return Vec::new();
    }
    let level = if rtl_para { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
    let info = unicode_bidi::ParagraphBidiInfo::new(text, Some(level));
    info.levels.iter().map(|l| l.number()).collect()
}

/// Rule L2 of UAX #9: the visual order (left to right) of items with these levels: from the
/// highest level down to the lowest odd one, reverse every run at that level or above.
pub fn visual_order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let Some(min_odd) = levels.iter().copied().filter(|l| l % 2 == 1).min() else { return order };
    let max = levels.iter().copied().max().unwrap_or(0);
    let level_at = |order: &[usize], i: usize| order.get(i).and_then(|&o| levels.get(o)).copied().unwrap_or(0);
    let mut lvl = max;
    while lvl >= min_odd {
        let mut i = 0;
        while i < order.len() {
            if level_at(&order, i) >= lvl {
                let mut j = i;
                while j < order.len() && level_at(&order, j) >= lvl {
                    j += 1;
                }
                if let Some(run) = order.get_mut(i..j) {
                    run.reverse();
                }
                i = j;
            } else {
                i += 1;
            }
        }
        if lvl == 0 {
            break;
        }
        lvl -= 1;
    }
    order
}

impl<'a> Builder<'a> {
    fn requested_font(&self, family: &str, bold: bool, italic: bool) -> kition_doc_fonts::word::Resolved {
        kition_doc_fonts::word::resolve_with_charset(family, self.env.doc.settings.font_charset(family), bold, italic)
    }

    fn east_asian_font(&self, rc: &ResolvedChar, sample: char, bold: bool, italic: bool) -> kition_doc_fonts::word::Resolved {
        let settings = &self.env.doc.settings;
        let charset = settings.font_charset(&rc.font_ea);
        let language = charset.and_then(kition_doc_fonts::word::charset_language).or(rc.lang_ea.as_deref());
        // A missing family the font table classes as a Chinese Song face is drawn as 宋体.
        let family = if kition_doc_fonts::word::declared_song(&rc.font_ea, charset, settings.font_panose(&rc.font_ea)) {
            "宋体"
        } else {
            rc.font_ea.as_str()
        };
        kition_doc_fonts::word::resolve_east_asian(family, language, sample, bold, italic)
    }

    /// Style index for a resolved char in `face` (caps-scaled `size` override for small caps).
    /// `filler`: the face draws characters the run's font lacks, at its own line height.
    fn style(&mut self, rc: &Arc<ResolvedChar>, face_override: Option<FaceRef>, small: bool, filler: bool) -> u16 {
        let r = self.requested_font(&rc.font, rc.bold, rc.italic);
        let face = face_override.unwrap_or(r.face);
        // The display list reads every run's format (link target, strike kind, underline colour,
        // baseline shift…) from its StyleRun, so runs share one only when their formats are equal.
        // Keyed by a hash of the commonly varying fields (no allocation: this runs for every shaped
        // piece), then confirmed by comparing whole formats within the bucket.
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            // (The colours are left to the comparison: a stored colour is not hashable.)
            (face.id(), small, filler, &rc.font, rc.size.to_bits(), rc.bold, rc.italic, rc.highlight).hash(&mut h);
            (rc.strike, rc.double_strike, &rc.link, rc.ins, rc.del, rc.hidden).hash(&mut h);
            h.finish()
        };
        let bucket = self.style_index.entry(key).or_default();
        // Formats that never compare equal (a NaN from a hostile file) get their own styles; a capped
        // scan keeps such a bucket from turning quadratic.
        for &(i, s, f) in bucket.iter().rev().take(64) {
            if s == small
                && f == filler
                && let Some(st) = self.styles.get(i as usize)
                && st.face.id() == face.id()
                && (Arc::ptr_eq(&st.rc, rc) || *st.rc == **rc)
            {
                return i;
            }
        }
        // A missing family with a known line height of its own takes that height, whatever face
        // stands in for it here; a face filling in characters the family lacks has its own.
        let other = face_override.is_some_and(|f| f.id() != r.face.id()) && !kition_doc_fonts::word::stands_for_math_text(&rc.font);
        let stands_for = if other { rc.font_ea.as_str() } else { rc.font.as_str() };
        let script = match rc.vert_align {
            kition_doc_doc::props::VertAlign::Baseline => 1.0,
            _ => kition_doc_fonts::word::script_scale(&face, stands_for) as f32,
        };
        let size = rc.size * script * if small { 0.8 } else { 1.0 };
        let measured = kition_doc_fonts::word::measured_line_metrics(stands_for)
            .filter(|_| !filler && kition_doc_fonts::word::resolve(stands_for, rc.bold, rc.italic).substituted)
            .map(|(a, d)| (a * face.upem, d * face.upem));
        let (a, d) = measured.unwrap_or_else(|| kition_doc_fonts::word::line_metrics(&face));
        let k = size as f64 / face.upem.max(1.0);
        // Superscript text stands as high as text of full size would, and subscript text reaches as far down.
        let full = f64::from(rc.size * (1.0 - script)) / face.upem.max(1.0);
        let raised = match rc.vert_align {
            kition_doc_doc::props::VertAlign::Baseline => 0.0,
            kition_doc_doc::props::VertAlign::Superscript => a * full,
            kition_doc_doc::props::VertAlign::Subscript => -d * full,
        } as f32;
        let align = match self.alignment {
            TextAlignment::Baseline => 0.0,
            alignment => {
                let em = face.upem.max(1.0);
                let (top, middle, bottom) = kition_doc_fonts::word::alignment_edges(&face, stands_for, (a / em, d / em));
                let above = match alignment {
                    TextAlignment::Top => -top,
                    TextAlignment::Bottom => bottom,
                    _ => -middle,
                };
                (above * size as f64) as f32
            }
        };
        // A fallback face (letters the requested font lacks) is emboldened or slanted when it has
        // no bold or italic of its own.
        let (synth_bold, synth_italic) = match face_override {
            None => (r.synth_bold, r.synth_italic),
            Some(f) => (rc.bold && f.get().weight < 600.0, rc.italic && !f.get().italic),
        };
        let (above, below) = rc.look.as_deref().map_or((0.0, 0.0), |look| crate::letters::effect_room(look, size, (a * k) as f32, (d * k) as f32));
        let st = StyleRun {
            face,
            size,
            width_scale: rc.scale / 100.0,
            synth_bold,
            synth_italic,
            rc: rc.clone(),
            ascent: (a * k) as f32,
            descent: (d * k) as f32,
            effects: (above, below),
            shift: rc.position + raised + align,
            align,
            row_shift: 0.0,
        };
        let i = self.styles.len().min(u16::MAX as usize) as u16;
        self.styles.push(st);
        self.style_index.entry(key).or_default().push((i, small, filler));
        i
    }

    /// Shape `text` (a piece of the paragraph starting at byte `base`) in one style and append clusters.
    fn shape(&mut self, text: &str, base: usize, rc: &Arc<ResolvedChar>, kind_override: Option<ClKind>) {
        self.shape_with(text, base, rc, kind_override, true);
    }

    /// The pieces of `text` ([`Builder::shape_with`]) that are each in one face and one format: their
    /// byte range, format and [`SegKey`]. `use_levels`: the paragraph's bidi levels apply from `base` on.
    fn segments(
        &self,
        text: &str,
        base: usize,
        rc: &Arc<ResolvedChar>,
        use_levels: bool,
    ) -> Vec<(std::ops::Range<usize>, Arc<ResolvedChar>, SegKey)> {
        // Complex-script characters (Persian, Arabic…) use the run's complex-script font, size,
        // bold and italic.
        let rc_cs: Option<Arc<ResolvedChar>> = text.chars().any(|c| rc.uses_complex(c)).then(|| Arc::new(rc.complex()));
        let ea_sample = text.chars().find(|c| rc.uses_east_asian(*c));
        let rc_ea = ea_sample.map(|_| Arc::new(rc.east_asian()));
        // Quotation marks, dashes and other symbols a run gives to an East Asian font it doesn't
        // name are in the default one, not in the Latin font that covers them too.
        let unnamed = rc.font_ea_left_out && !kition_doc_fonts::word::is_east_asian_family(&rc.font_ea);
        let in_default = |c: char| unnamed && is_wide_symbol(c) && rc.uses_east_asian(c);
        let rc_default = text.chars().any(in_default).then(|| {
            let family = DEFAULT_EAST_ASIAN_FONT.to_string();
            Arc::new(ResolvedChar { font: family.clone(), font_ea: family, ..(**rc).clone() })
        });
        let primary_default = rc_default.as_ref().map(|rc| self.east_asian_font(rc, '\u{4e2d}', rc.bold, rc.italic).face);
        let primary_ea = ea_sample.map(|c| {
            let requested = kition_doc_fonts::word::resolve(&rc.font_ea, rc.bold, rc.italic);
            // A missing family's stand-in is chosen for Han text as a whole, not by its first
            // character: the characters the stand-in lacks fall back one by one.
            let sample = if is_han(c) { '\u{4e2d}' } else { c };
            if requested.substituted { self.east_asian_font(rc, sample, rc.bold, rc.italic).face } else { requested.face }
        });
        let primary = self.requested_font(&rc.font, rc.bold, rc.italic).face;
        // Text in a missing math font: the signs its own face lacks are not in its stand-in either,
        // and those it has keep its line height whatever face draws them. It has no Chinese.
        let math = kition_doc_fonts::word::stands_for_math_text(&rc.font);
        let math_ea = ea_sample.is_some() && kition_doc_fonts::word::stands_for_math_text(&rc.font_ea);
        let primary_cs = rc_cs.as_ref().map(|r| self.requested_font(&r.font, r.bold, r.italic).face);
        // Split by font coverage (fallback faces), small caps case, script formatting and direction.
        let mut seg_start = 0;
        let mut cur: Option<SegKey> = None;
        let mut segs: Vec<(usize, usize, SegKey)> = Vec::new();
        for (i, c) in text.char_indices() {
            let mark = is_mark(c);
            let complex = match cur {
                Some(k) if mark => k.complex,
                _ => rc_cs.is_some() && rc.uses_complex(c),
            };
            let east_asian = !complex && if mark { cur.map_or_else(|| rc.uses_east_asian(c), |k| k.east_asian) } else { rc.uses_east_asian(c) };
            let default = east_asian && if mark { cur.is_some_and(|k| k.default) } else { in_default(c) };
            let prim = if complex {
                primary_cs.unwrap_or(primary)
            } else if default {
                primary_default.unwrap_or(primary)
            } else if east_asian {
                primary_ea.unwrap_or(primary)
            } else {
                primary
            };
            let emoji = as_emoji(c, text.get(i + c.len_utf8()..));
            let in_math = math && !complex && !east_asian;
            let own = in_math && kition_doc_fonts::word::in_math_text_face(c);
            let (face, filler) = match cur {
                Some(k) if mark => (k.face, k.filler),
                _ if emoji.is_some() => (emoji, true),
                _ if c.is_whitespace() || c.is_control() || c == SOFT_HYPHEN => (east_asian.then_some(prim), east_asian && math_ea),
                _ if prim.covers(c) && (own || !in_math) => (east_asian.then_some(prim), east_asian && math_ea),
                // Stay in the fallback face the word started in while it covers the letters; each sign
                // has its own.
                Some(SegKey { face: Some(f), filler, default: same, .. })
                    if (c.is_alphanumeric() || in_math) && f.stands_in_for(c) && same == default && (!in_math || filler != own) =>
                {
                    (Some(f), filler)
                }
                _ => {
                    let (bold, italic) = if complex { (rc.bold_cs, rc.italic_cs) } else { (rc.bold, rc.italic) };
                    let regional = east_asian.then(|| self.east_asian_font(rc, c, bold, italic).face).filter(|face| face.covers(c));
                    let symbol = || {
                        (!complex && !kition_doc_fonts::is_rtl(c))
                            .then(|| kition_doc_fonts::word::symbol_fallback(c, bold, italic))
                            .flatten()
                            .map(|r| r.face)
                    };
                    let like = |face: &FaceRef| {
                        face.id() == prim.id() || kition_doc_fonts::word::stand_ins(&rc.font_ea, true).iter().any(|name| face.get().named(name))
                    };
                    // A sign or a letter of another script the font's faces lack has one of the faces
                    // for signs before another style's face, which has a line height of its own.
                    let own_script = c.is_alphabetic() && c >= '\u{2e80}';
                    match regional {
                        Some(face) if like(&face) => (Some(face), false),
                        Some(face) => (Some(symbol().filter(|_| !own_script).unwrap_or(face)), true),
                        None => {
                            let filled = symbol()
                                .or_else(|| kition_doc_fonts::FontDb::global().fallback_styled(c, prim.id(), bold, italic).map(|f| FaceRef::of(&f)));
                            (filled, filled.is_some() && !own)
                        }
                    }
                }
            };
            let small = rc.small_caps && !rc.caps && c.is_lowercase();
            let rtl = use_levels && self.levels.get(base + i).is_some_and(|l| l % 2 == 1);
            let k = SegKey { face, filler, small, complex, east_asian, default, rtl };
            match cur {
                Some(p) if p.same(&k) => {}
                Some(p) => {
                    segs.push((seg_start, i, p));
                    seg_start = i;
                    cur = Some(k);
                }
                None => cur = Some(k),
            }
        }
        if let Some(p) = cur {
            segs.push((seg_start, text.len(), p));
        }
        segs.into_iter()
            .map(|(a, b, key)| {
                let format = if key.complex {
                    rc_cs.as_ref()
                } else if key.default {
                    rc_default.as_ref()
                } else if key.east_asian {
                    rc_ea.as_ref()
                } else {
                    None
                };
                (a..b, format.unwrap_or(rc).clone(), key)
            })
            .collect()
    }

    /// Asks for the files of the faces `text` is set in that are not here
    /// ([`kition_doc_fonts::FontFace::need_text`]), without shaping it.
    fn want_fonts(&mut self, text: &str, rc: &Arc<ResolvedChar>) {
        for (piece, rc, key) in self.segments(text, 0, rc, false) {
            let style = self.style(&rc, key.face, key.small, key.filler);
            if let (Some(style), Some(piece)) = (self.styles.get(style as usize), text.get(piece)) {
                style.face.need_text(piece.chars());
            }
        }
    }

    /// `para_text`: `text` is paragraph text at `base`, so the paragraph's bidi levels apply
    /// (false for field results and list labels, which are shaped on their own).
    fn shape_with(&mut self, text: &str, base: usize, rc: &Arc<ResolvedChar>, kind_override: Option<ClKind>, para_text: bool) {
        if text.is_empty() {
            return;
        }
        let use_levels = para_text && !self.levels.is_empty();
        for (piece, rc, key) in self.segments(text, base, rc, use_levels) {
            let Some(sub) = text.get(piece.clone()) else { continue };
            let rc = &rc;
            let small = key.small;
            let si = self.style(rc, key.face, small, key.filler);
            let Some(st) = self.styles.get(si as usize).cloned() else { continue };
            let upper = rc.caps || small;
            let map = |c: char| if upper { c.to_uppercase().next().unwrap_or(c) } else { c };
            // Text is set with each glyph's own advance: no pair kerning and no ligatures, whatever
            // the run's kerning size. Complex scripts keep their fonts' defaults (joining forms).
            let plain = [kition_doc_fonts::feature_value(b"kern", 0), kition_doc_fonts::feature_value(b"liga", 0)];
            let features: &[kition_doc_fonts::Feature] = if key.complex || key.rtl { &[] } else { &plain };
            let shaped = if use_levels {
                kition_doc_fonts::shape_run(&st.face, sub, features, map, key.rtl)
            } else {
                kition_doc_fonts::shape(&st.face, sub, features, map)
            };
            let k = st.size / st.face.upem.max(1.0) as f32;
            let hscale = rc.scale / 100.0;
            // A glyph emboldened for want of a bold face is one unit of the font wider: of the one it
            // is from, or of the Chinese font named, whatever stands in for it.
            let bolder = match rc.bold && !key.complex {
                true if key.east_asian && !key.filler => kition_doc_fonts::word::bold_widening(&rc.font_ea).map(|em| em * st.size / k),
                _ => None,
            };
            let bolder = bolder.unwrap_or(if st.synth_bold { 1.0 } else { 0.0 });
            // Group glyphs by cluster byte offset; graphemes may span several shaper clusters.
            let bounds: Vec<usize> = unicode_segmentation::UnicodeSegmentation::grapheme_indices(sub, true).map(|(i, _)| i).collect();
            let mut gi = 0usize;
            for (bi, &gs) in bounds.iter().enumerate() {
                let ge = bounds.get(bi + 1).copied().unwrap_or(sub.len());
                let g0 = self.glyphs.len() as u32;
                let mut adv = 0.0f32;
                while let Some(g) = shaped.get(gi) {
                    if g.cluster >= ge {
                        break;
                    }
                    self.glyphs.push(Glyph { gid: g.gid, dx: adv + g.x_offset as f32 * k * hscale, dy: g.y_offset as f32 * k });
                    adv += (g.x_advance as f32 + if g.x_advance > 0 { bolder } else { 0.0 }) * k * hscale;
                    gi += 1;
                }
                let g1 = self.glyphs.len() as u32;
                let s = sub.get(gs..ge).unwrap_or("");
                let ch = s.chars().next().unwrap_or(' ');
                let kind = kind_override.unwrap_or(if ch == ' ' || ch == '\u{3000}' {
                    ClKind::Space
                } else if ch == SOFT_HYPHEN {
                    ClKind::Marker
                } else {
                    ClKind::Text
                });
                // The Latin, Greek and Russian letters and quotation marks of a Chinese font that is missing are
                // as wide as in the font named, and its other symbols one em, whatever the width of
                // the stand-in's glyph: that glyph stands in the middle, a quotation mark's on the
                // side of the text it quotes.
                let em = st.size * hscale;
                let width = || {
                    let symbol = key.east_asian && is_wide_symbol(ch);
                    if key.filler
                        || key.complex
                        || adv <= 0.0
                        || s.len() != ch.len_utf8()
                        || !(symbol || ch.is_ascii() || matches!(ch, '“' | '”' | '‘' | '’') || kition_doc_fonts::word::is_full_width_letter(ch))
                    {
                        return None;
                    }
                    let measured = kition_doc_fonts::word::measured_advance(&rc.font, map(ch)).map(|width| width * em);
                    let width = measured.or((symbol && adv < em).then_some(em))?;
                    kition_doc_fonts::word::resolve(&rc.font, rc.bold, rc.italic).substituted.then_some(width)
                };
                if let Some(width) = width() {
                    let before = match ch {
                        '‘' | '“' => width - adv,
                        '’' | '”' => 0.0,
                        _ => (width - adv) / 2.0,
                    };
                    for glyph in self.glyphs.iter_mut().skip(g0 as usize) {
                        glyph.dx += before;
                    }
                    adv = width;
                }
                let adv = if kind == ClKind::Marker { 0.0 } else { adv + rc.spacing };
                self.clusters.push(Cluster {
                    start: base + piece.start + gs,
                    end: base + piece.start + ge,
                    adv,
                    kind,
                    style: si,
                    g0,
                    g1: if kind == ClKind::Marker { g0 } else { g1 },
                    break_after: false,
                    obj_h: 0.0,
                    obj_d: 0.0,
                    dot: s == "." || s == ",",
                });
            }
        }
    }

    /// Line up the paragraph's pictures by their own edges or middle, not by those of the text of
    /// their runs. `is_text`: whether an object is drawn as text is (an equation).
    fn align_pictures(&mut self, is_text: impl Fn(usize) -> bool) {
        for c in &mut self.clusters {
            let ClKind::Object(k) = c.kind else { continue };
            if c.obj_h <= 0.0 || is_text(k) {
                continue;
            }
            let Some(mut style) = self.styles.get(c.style as usize).cloned() else { continue };
            let Ok(index) = u16::try_from(self.styles.len()) else { break };
            let align = match self.alignment {
                TextAlignment::Baseline | TextAlignment::Bottom => 0.0,
                TextAlignment::Top => -c.obj_h,
                TextAlignment::Center => -c.obj_h / 2.0,
            };
            style.shift += align - style.align;
            style.align = align;
            self.styles.push(style);
            c.style = index;
        }
    }

    /// The brackets around two lines in one, in the run's East Asian font.
    fn brackets(&mut self, [open, close]: [char; 2], rc: &Arc<ResolvedChar>) -> Option<crate::two_lines::Brackets> {
        let rc = Arc::new(rc.east_asian());
        let face = self.east_asian_font(&rc, open, rc.bold, rc.italic).face;
        let style = self.style(&rc, Some(face), false, false);
        let st = self.styles.get(style as usize)?;
        let scale = st.size / st.face.upem.max(1.0) as f32 * st.width_scale;
        let glyph = |c: char| {
            let g = kition_doc_fonts::shape(&st.face, c.encode_utf8(&mut [0; 4]), &[], |c| c).into_iter().next()?;
            Some((c, g.gid, g.x_advance as f32 * scale))
        };
        Some(crate::two_lines::Brackets { style, open: glyph(open)?, close: glyph(close)? })
    }

    /// Field tabs use the paragraph's stops, including a tab before another field.
    /// Every displayed piece still belongs to the same document object range.
    fn shape_field(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        if !text.contains('\t') {
            self.shape_atomic(text, start, end, rc);
            return;
        }
        let mut from = 0;
        for (index, ch) in text.char_indices().filter(|(_, ch)| *ch == '\t') {
            if let Some(piece) = text.get(from..index).filter(|piece| !piece.is_empty()) {
                self.shape_atomic(piece, start, end, rc);
            }
            let style = self.style(rc, None, false, false);
            let g = self.glyphs.len() as u32;
            self.clusters.push(Cluster {
                start,
                end,
                adv: 0.0,
                kind: ClKind::Tab,
                style,
                g0: g,
                g1: g,
                break_after: true,
                obj_h: 0.0,
                obj_d: 0.0,
                dot: false,
            });
            from = index + ch.len_utf8();
        }
        if let Some(piece) = text.get(from..).filter(|piece| !piece.is_empty()) {
            self.shape_atomic(piece, start, end, rc);
        }
    }

    /// One editing range for an object, with a separate cluster per shaped font run.
    fn shape_atomic(&mut self, text: &str, start: usize, end: usize, rc: &Arc<ResolvedChar>) {
        let before = self.clusters.len();
        self.shape_with(text, start, rc, None, false);
        let added: Vec<Cluster> = self.clusters.drain(before..).collect();
        if added.is_empty() {
            let si = self.style(rc, None, false, false);
            let g = self.glyphs.len() as u32;
            self.clusters.push(Cluster {
                start,
                end,
                adv: 0.0,
                kind: ClKind::Marker,
                style: si,
                g0: g,
                g1: g,
                break_after: false,
                obj_h: 0.0,
                obj_d: 0.0,
                dot: false,
            });
            return;
        }
        // Never draw a fallback face's glyph ids through the first face of a field.
        // Within each font run, preserve the glyph-to-text ranges of ligatures.
        let mut first = 0;
        while let Some(head) = added.get(first) {
            let count = if head.dot { 1 } else { added.iter().skip(first).take_while(|c| c.style == head.style && !c.dot).count() };
            let group = added.get(first..first + count).unwrap_or(&[]);
            let text_start = head.start.saturating_sub(start);
            let text_end = group.last().map_or(text_start, |c| c.end.saturating_sub(start));
            let mut x = 0.0;
            let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
            for c in group {
                for g in self.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                    g.dx += x;
                }
                x += c.adv;
                let origin = start.saturating_add(text_start);
                let (a, b) = (c.start.saturating_sub(origin), c.end.saturating_sub(origin));
                if c.g1 <= c.g0 {
                    let from = ranges.last().map(|r| r.start);
                    for r in ranges.iter_mut().rev().take_while(|r| Some(r.start) == from) {
                        r.end = b;
                    }
                }
                ranges.extend((c.g0..c.g1).map(|_| a..b));
            }
            let shown = text.get(text_start..text_end).unwrap_or("").to_string();
            self.shown.push((self.clusters.len(), shown, ranges));
            self.clusters.push(Cluster {
                start,
                end,
                adv: x,
                kind: ClKind::Text,
                style: head.style,
                g0: head.g0,
                g1: group.last().map_or(head.g0, |c| c.g1),
                break_after: false,
                obj_h: 0.0,
                obj_d: 0.0,
                dot: head.dot,
            });
            first += count;
        }
    }
}

/// Shapes an `EQ` field's text through the paragraph's builder, each character in its code
/// run's formatting (the field's own where the code has no runs).
struct EqShaper<'s, 'a> {
    b: &'s mut Builder<'a>,
    runs: Option<&'s [Run]>,
    field: Arc<ResolvedChar>,
    /// Each code run's resolved formatting, once needed.
    resolved: Vec<Option<Arc<ResolvedChar>>>,
    resolve: &'s dyn Fn(&CharProps) -> Arc<ResolvedChar>,
    /// A Phonetic Guide's formatting for its guide text, and whether that text is being laid out.
    guide: &'s crate::eq_field::Guide,
    in_guide: bool,
}

impl EqShaper<'_, '_> {
    /// The code run holding byte `at` of the code.
    fn run_of(&self, at: usize) -> Option<usize> {
        let mut end = 0usize;
        self.runs?.iter().position(|r| {
            end = end.saturating_add(r.len);
            at < end
        })
    }

    fn rc_of(&mut self, run: Option<usize>) -> Arc<ResolvedChar> {
        let Some(i) = run else { return self.field.clone() };
        if let Some(Some(rc)) = self.resolved.get(i) {
            return rc.clone();
        }
        let Some(r) = self.runs.and_then(|runs| runs.get(i)) else { return self.field.clone() };
        let rc = (self.resolve)(&r.props);
        if let Some(slot) = self.resolved.get_mut(i) {
            *slot = Some(rc.clone());
        }
        rc
    }

    /// `text` shaped in `rc`: one glyph run per style, as a field box.
    fn shape(&mut self, text: &str, rc: &Arc<ResolvedChar>) -> crate::eq_field::EqBox {
        use crate::math::MItem;
        let b = &mut *self.b;
        let (c0, g0) = (b.clusters.len(), b.glyphs.len());
        b.shape_with(text, 0, rc, None, false);
        let clusters: Vec<Cluster> = b.clusters.drain(c0..).collect();
        let glyphs = b.glyphs.split_off(g0);
        let mut out = crate::eq_field::EqBox::default();
        let mut x = 0.0f32;
        let mut i = 0;
        while let Some(head) = clusters.get(i) {
            let group: Vec<&Cluster> = clusters.iter().skip(i).take_while(|c| c.style == head.style).collect();
            i += group.len();
            let Some(st) = b.styles.get(head.style as usize) else { continue };
            let mut placed = Vec::new();
            for c in &group {
                let (a, z) = ((c.g0 as usize).saturating_sub(g0), (c.g1 as usize).saturating_sub(g0));
                for g in glyphs.get(a..z).into_iter().flatten() {
                    placed.push((g.gid, x + g.dx, st.shift + g.dy));
                }
                x += c.adv;
            }
            let end = group.last().map_or(head.start, |c| c.end);
            let color = b.env.doc.palette().or(&st.rc.color, kition_doc_doc::props::Rgb::BLACK);
            out.a = out.a.max(st.ascent + st.shift.max(0.0));
            out.d = out.d.max(st.descent - st.shift.min(0.0));
            if !placed.is_empty() {
                out.items.push(MItem::Glyphs {
                    face: st.face,
                    size: st.size,
                    color: color.into(),
                    synth_bold: st.synth_bold,
                    synth_italic: st.synth_italic,
                    glyphs: placed,
                    text: text.get(head.start..end).unwrap_or("").to_string(),
                });
            }
        }
        out.w = x;
        out
    }
}

impl crate::eq_field::EqText for EqShaper<'_, '_> {
    fn text(&mut self, chars: &[(usize, char)]) -> crate::eq_field::EqBox {
        let mut parts = Vec::new();
        let mut i = 0;
        while let Some(&(at, _)) = chars.get(i) {
            let run = self.run_of(at);
            let piece: String = chars.iter().skip(i).take_while(|(o, _)| self.run_of(*o) == run).map(|(_, c)| *c).collect();
            i += piece.chars().count();
            let mut rc = self.rc_of(run);
            if self.in_guide && (self.guide.size.is_some() || self.guide.font.is_some()) {
                let mut g = (*rc).clone();
                if let Some(size) = self.guide.size {
                    g.size = size;
                }
                if let Some(font) = &self.guide.font {
                    g.font.clone_from(font);
                    g.font_ea.clone_from(font);
                    g.font_cs.clone_from(font);
                }
                rc = Arc::new(g);
            }
            parts.push(self.shape(&piece, &rc));
        }
        let mut out = crate::eq_field::EqBox::default();
        for p in parts {
            out.join(p);
        }
        out
    }

    fn glyph(&mut self, ch: char, at: usize, size: Option<f32>) -> crate::eq_field::EqBox {
        let run = self.run_of(at);
        let mut rc = self.rc_of(run);
        if let Some(s) = size.filter(|s| s.is_finite() && *s > 0.0) {
            let mut sized = (*rc).clone();
            sized.size = s.min(1584.0);
            rc = Arc::new(sized);
        }
        self.shape(&ch.to_string(), &rc)
    }

    fn guide(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.in_guide, on)
    }

    fn metrics(&mut self, at: usize) -> (f32, kition_doc_doc::props::Rgb) {
        let run = self.run_of(at);
        let rc = self.rc_of(run);
        let color = self.b.env.doc.palette().or(&rc.color, kition_doc_doc::props::Rgb::BLACK);
        (rc.draw_size(), color)
    }
}

/// Whether text with this formatting is left out of the layout: hidden text unless it is shown, and
/// tracked deletions in the final text. It takes no room, draws nothing and is no place to break.
pub(crate) fn left_out(rc: &ResolvedChar, show_hidden: bool, hide_deleted: bool) -> bool {
    (rc.hidden && !show_hidden) || (rc.del.is_some() && hide_deleted)
}

/// A list label's text as it is drawn: a Symbol/Wingdings bullet (U+F0B7…) without that font
/// installed, or in a face that has no glyph at the private-use code, is the standard character
/// instead, since a substitute has another glyph, or none, there.
fn drawn_label(text: &str, rc: &ResolvedChar) -> String {
    let r = kition_doc_fonts::word::resolve(&rc.font, rc.bold, rc.italic);
    let drawn = |c| match kition_doc_fonts::word::symbol_font_char(&rc.font, c) {
        Some(u) if r.substituted || !r.face.covers(c) => u,
        _ => c,
    };
    text.chars().map(drawn).collect()
}

/// Asks for the font files `p`'s text needs that are not here, as [`layout_para`] would, without
/// shaping it or breaking it into lines.
pub(crate) fn want_fonts(p: &Paragraph, env: &ParaEnv) {
    let doc = env.doc;
    let table_chr = env.table.map(|t| &t.chr);
    let resolve = |c: &CharProps| Arc::new(doc.styles.resolve_char_in(p.props.style.as_deref(), table_chr, c));
    let mut b = Builder {
        env,
        alignment: TextAlignment::Baseline,
        styles: Vec::new(),
        style_index: Default::default(),
        glyphs: Vec::new(),
        clusters: Vec::new(),
        levels: Vec::new(),
        shown: Vec::new(),
        ea_spaces: Vec::new(),
    };
    b.style(&resolve(&p.mark), None, false, false);
    if let Some((text, level)) = &env.label {
        let rc = resolve(&p.mark.clone().overlaid(&level.chr));
        b.want_fonts(&drawn_label(text, &rc), &rc);
    }
    let mut objects = p.objects.iter();
    for (range, props) in p.run_ranges() {
        let Some(text) = p.text.get(range) else { continue };
        let rc = resolve(props);
        let left_out = left_out(&rc, env.show_hidden, env.hide_deleted);
        let is_special = |c: char| matches!(c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK | OBJ | '\r');
        if left_out || text.contains(is_special) {
            b.style(&rc, None, false, false);
        }
        let here = objects.by_ref().take(text.matches(OBJ).count());
        if left_out {
            here.for_each(drop);
            continue;
        }
        for piece in text.split(is_special).filter(|piece| !piece.is_empty()) {
            b.want_fonts(piece, &rc);
        }
        if text.contains('\t') {
            for mark in doc.styles.resolve_para_in(&p.props, env.table.map(|t| &t.para)).tabs.iter().filter_map(|tab| tab.leader.char()) {
                b.want_fonts(mark.encode_utf8(&mut [0; 4]), &rc);
            }
        }
        for object in here {
            match object {
                InlineObject::Field { instr, result, code_fields, .. } => {
                    b.want_fonts(&field_text_with(instr, code_fields, result, env.fields).0, &rc);
                }
                InlineObject::NoteRef { custom, .. } => b.want_fonts(if custom.is_empty() { "1" } else { custom }, &rc),
                InlineObject::Opaque { text, .. } => b.want_fonts(text, &rc),
                // Its signs come from several fonts: those its layout finds.
                InlineObject::Equation { linear, display, math, .. } => {
                    let props = doc.settings.math.clone().unwrap_or_default();
                    crate::math::layout_equation_in(&doc.palette(), math, linear, &rc, *display, 1000.0, &props, &mut 0);
                }
                _ => {}
            }
        }
    }
}

/// Lay out one paragraph.
pub fn layout_para(p: &Paragraph, env: &ParaEnv) -> ParaLayout {
    let doc = env.doc;
    let mut rp = doc.styles.resolve_para_in(&p.props, env.table.map(|t| &t.para));
    // List level indents apply unless the paragraph sets its own.
    if let Some((_, lvl)) = &env.label {
        if p.props.indent_left.is_none() {
            rp.indent_left = lvl.indent;
        }
        if p.props.indent_first.is_none() {
            rp.indent_first = -lvl.hanging;
        }
    }
    if rp.drop_cap > 0 {
        // A dropped capital has a place of its own.
        rp.text_alignment = TextAlignment::Baseline;
    }
    let para_style = p.props.style.as_deref();
    let table_chr = env.table.map(|t| &t.chr);
    let resolve = |c: &CharProps| -> Arc<ResolvedChar> { Arc::new(doc.styles.resolve_char_in(para_style, table_chr, c)) };
    let levels = bidi_levels(&p.text, rp.bidi);
    let mut b = Builder {
        env,
        alignment: rp.text_alignment,
        styles: Vec::new(),
        style_index: Default::default(),
        glyphs: Vec::new(),
        clusters: Vec::new(),
        levels,
        shown: Vec::new(),
        ea_spaces: if balanced_widths(env.doc) { ea_spaces(&p.text) } else { Vec::new() },
    };
    let mark_rc = resolve(&p.mark);
    let mark_style = b.style(&mark_rc, None, false, false);
    let mut has_page_fields = false;
    let mut notes = Vec::new();
    let mut obj_index = 0usize;
    // Drop cap: the first character, sized so its capital spans `lines` lines.
    let drop_first = (rp.drop_cap > 0)
        .then(|| p.text.chars().next())
        .flatten()
        .filter(|c| !matches!(*c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK | OBJ | '\r' | ' '))
        .filter(|c| p.text.len() > c.len_utf8());
    let mut drop_cap = None;
    let mut drop_cap_w = 0.0;
    let mut maths = Vec::new();
    let mut eq_fields = Vec::new();
    let mut displays = Vec::new();
    let mut eq_counter = env.eq_number;
    let math_props = doc.settings.math.clone().unwrap_or_default();
    // The byte ranges of runs left out of the layout, in order, adjacent runs merged.
    let mut left: Vec<std::ops::Range<usize>> = Vec::new();
    let mut fit_runs = Vec::new();
    let mut combined_runs = Vec::new();
    for (range, props) in p.run_ranges() {
        let rc = resolve(props);
        if let Some(fit) = rc.fit_text {
            fit_runs.push((range.clone(), fit));
        }
        if let Some(settings) = rc.east_asian_layout {
            let pair = crate::two_lines::bracket_characters(settings.combine_brackets).filter(|_| settings.combine == Some(true));
            let brackets = pair.and_then(|pair| b.brackets(pair, &rc));
            combined_runs.push((range.clone(), settings, brackets));
        }
        let Some(text) = p.text.get(range.clone()) else { continue };
        if left_out(&rc, b.env.show_hidden, b.env.hide_deleted) {
            match left.last_mut() {
                Some(last) if last.end == range.start => last.end = range.end,
                _ => left.push(range.clone()),
            }
            let si = b.style(&rc, None, false, false);
            let g = b.glyphs.len() as u32;
            // The note of a hidden reference mark is still printed (and numbered); a deleted
            // reference is gone from the final text, note and all.
            let keeps_notes = !(rc.del.is_some() && b.env.hide_deleted);
            for (i, c) in text.char_indices() {
                let mut note = None;
                if c == OBJ {
                    if let Some(InlineObject::NoteRef { id, .. }) = p.objects.get(obj_index)
                        && keeps_notes
                    {
                        note = Some(*id);
                    }
                    obj_index += 1;
                }
                if let Some(id) = note {
                    notes.push((b.clusters.len(), id));
                }
                b.clusters.push(Cluster {
                    start: range.start + i,
                    end: range.start + i + c.len_utf8(),
                    adv: 0.0,
                    kind: ClKind::Marker,
                    style: si,
                    g0: g,
                    g1: g,
                    break_after: false,
                    obj_h: 0.0,
                    obj_d: 0.0,
                    dot: false,
                });
            }
            continue;
        }
        let mut seg = 0;
        if range.start == 0
            && let Some(c) = drop_first
            && let Some(first) = text.get(..c.len_utf8())
        {
            // The lines it spans are those of the text after it, spaced as the paragraph spaces
            // them (multiple, exact or at least, on the line grid), each a single line at least.
            let text_size = resolve(p.props_of_char(first.len())).size;
            let single = (text_size * 1.2).max(1.0);
            let spaced = line_spacing_heights(single, &rp, env.grid_pitch).0;
            let line_h = grid_line_height(spaced, &rp, env.grid_pitch).max(grid_multiple_floor(&rp, env.grid_pitch)).max(1.0);
            let lines = rp.drop_cap as f32;
            let mut big = (*rc).clone();
            // A document's drop cap carries the size the file gives it; otherwise the capital, about
            // 0.7 em tall, spans from line 1's caps to line N's baseline. (`clamp` would panic here
            // when the text itself is larger than 1000 pt.)
            big.size = if rc.size > text_size { rc.size } else { (((lines - 1.0) * line_h + text_size * 0.7) / 0.7).max(rc.size) }.min(1000.0);
            let before = b.clusters.len();
            b.shape(first, 0, &Arc::new(big), None);
            let w: f32 = b.clusters.get(before..).map(|c| c.iter().map(|c| c.adv).sum()).unwrap_or(0.0);
            let gap = rp.drop_cap_space.unwrap_or(if rp.drop_cap_in_margin { 0.0 } else { text_size * 0.3 });
            drop_cap = Some((b.clusters.len() - before, rp.drop_cap, w + gap));
            drop_cap_w = w;
            // The letter hangs beside the text; lines flow at the indent `break_lines` adds.
            for c in b.clusters.iter_mut().skip(before) {
                c.adv = 0.0;
            }
            seg = c.len_utf8();
        }
        for (i, c) in text.char_indices() {
            if i < seg {
                continue;
            }
            let special = matches!(c, '\t' | LINE_BREAK | PAGE_BREAK | COLUMN_BREAK | OBJ | '\r');
            if !special {
                continue;
            }
            if let Some(s) = text.get(seg..i) {
                b.shape(s, range.start + seg, &rc, None);
            }
            seg = i + c.len_utf8();
            let (start, end) = (range.start + i, range.start + i + c.len_utf8());
            let si = b.style(&rc, None, false, false);
            let g = b.glyphs.len() as u32;
            let push = |b: &mut Builder, kind: ClKind, adv: f32, h: f32| {
                b.clusters.push(Cluster { start, end, adv, kind, style: si, g0: g, g1: g, break_after: false, obj_h: h, obj_d: 0.0, dot: false })
            };
            match c {
                '\t' => push(&mut b, ClKind::Tab, 0.0, 0.0),
                LINE_BREAK | '\r' => push(&mut b, ClKind::LineBreak, 0.0, 0.0),
                // Text in a frame has no page or column of its own to end: in a table cell such a
                // break is nothing, in a text box it ends the line.
                PAGE_BREAK | COLUMN_BREAK if env.held == Held::Cell => push(&mut b, ClKind::Marker, 0.0, 0.0),
                PAGE_BREAK | COLUMN_BREAK if env.held == Held::Box => push(&mut b, ClKind::LineBreak, 0.0, 0.0),
                PAGE_BREAK => push(&mut b, ClKind::PageBreak, 0.0, 0.0),
                COLUMN_BREAK => push(&mut b, ClKind::ColumnBreak, 0.0, 0.0),
                _ => {
                    let k = obj_index;
                    obj_index += 1;
                    match p.objects.get(k) {
                        Some(o) if o.is_drawing() => {
                            if let Some((w, h, float)) = o.frame()
                                && float.wrap == kition_doc_doc::para::Wrap::Inline
                            {
                                let (w, h) = env.fitted.iter().find(|(i, ..)| *i == k).map_or((w, h), |(_, w, h)| (*w, *h));
                                // It keeps its size in a line or a cell narrower than it is.
                                let (w, h) = (w.clamp(1.0, MAX_OBJECT), h.clamp(1.0, MAX_OBJECT));
                                // The line makes room for effects (shadows) around the picture too, and
                                // for a turned one.
                                let [left, top, right, bottom] = float.room(w, h);
                                push(&mut b, ClKind::Object(k), w + left + right, h + top + bottom);
                            } else {
                                push(&mut b, ClKind::Object(k), 0.0, 0.0);
                            }
                        }
                        Some(InlineObject::Field { instr, result, code_runs, .. }) if result.is_empty() && crate::eq_field::is_eq(instr) => {
                            let eq = crate::eq_field::parse(instr).unwrap_or_default();
                            let ml = {
                                let runs = kition_doc_doc::field_code_runs(instr, code_runs);
                                let mut shaper = EqShaper {
                                    b: &mut b,
                                    runs,
                                    field: rc.clone(),
                                    resolved: vec![None; runs.map_or(0, <[_]>::len)],
                                    resolve: &resolve,
                                    guide: &eq.guide,
                                    in_guide: false,
                                };
                                crate::eq_field::layout(&eq, &mut shaper)
                            };
                            // Like an equation: one editing unit as wide as its drawing.
                            b.clusters.push(Cluster {
                                start,
                                end,
                                adv: ml.width,
                                kind: ClKind::Object(k),
                                style: si,
                                g0: g,
                                g1: g,
                                break_after: false,
                                obj_h: ml.ascent.max(0.01),
                                obj_d: ml.descent,
                                dot: false,
                            });
                            eq_fields.push((k, Arc::new(ml)));
                        }
                        Some(InlineObject::Field { instr, result, code_fields, .. }) => {
                            let (t, page_dep) = field_text_with(instr, code_fields, result, env.fields);
                            has_page_fields |= page_dep;
                            b.shape_field(&t, start, end, &rc);
                        }
                        Some(InlineObject::NoteRef { kind, id, custom }) => {
                            let num = if custom.is_empty() {
                                let n = env.fields.note_number(*id);
                                match kind {
                                    NoteKind::Footnote => doc.settings.footnote_format.format(n),
                                    NoteKind::Endnote => doc.settings.endnote_format.format(n),
                                }
                            } else {
                                custom.clone()
                            };
                            let mut sup = (*rc).clone();
                            sup.vert_align = kition_doc_doc::props::VertAlign::Superscript;
                            b.shape_atomic(&num, start, end, &Arc::new(sup));
                            notes.push((b.clusters.len().saturating_sub(1), *id));
                        }
                        Some(InlineObject::Equation { linear, display, math, .. }) => {
                            let avail = (env.width - rp.indent_left.max(0.0) - rp.indent_right.max(0.0)).max(12.0);
                            let ml =
                                crate::math::layout_equation_in(&doc.palette(), math, linear, &rc, *display, avail, &math_props, &mut eq_counter);
                            // The equation sets the line's height (see `equation_line_metrics`); an
                            // empty one is as tall as the text around it.
                            let (a, d) = match crate::math::text_size(&ml) {
                                // Normal text only: a line of its own font.
                                Some(_) if crate::math::is_normal_text(math) => crate::math::text_line(&ml),
                                Some(size) => {
                                    let eq = kition_doc_fonts::math::EquationLine {
                                        size: size as f64,
                                        // Its structures are spaced by their own text (see the shared layout).
                                        base: ml.em as f64,
                                        ascent: ml.ascent as f64,
                                        descent: ml.descent as f64,
                                        letters: crate::math::has_letters(math, &ml),
                                        sign: crate::math::first_sign(&ml),
                                        plain: math.nodes.iter().all(|n| matches!(n, kition_office_core::math::MNode::Run(_))),
                                    };
                                    let (a, d) = kition_doc_fonts::math::equation_line_metrics("Cambria Math", eq);
                                    (a as f32, d as f32)
                                }
                                None => b.styles.get(si as usize).map(|s| (s.ascent, s.descent)).unwrap_or((0.0, 0.0)),
                            };
                            b.clusters.push(Cluster {
                                start,
                                end,
                                adv: ml.width,
                                kind: ClKind::Object(k),
                                style: si,
                                g0: g,
                                g1: g,
                                break_after: false,
                                obj_h: ml.ascent.max(a).max(0.01),
                                obj_d: ml.descent.max(d),
                                dot: false,
                            });
                            if *display {
                                displays.push((b.clusters.len() - 1, math.jc));
                            }
                            maths.push((k, Arc::new(ml)));
                        }
                        Some(o @ InlineObject::Opaque { text, .. }) if !o.is_marker() => b.shape_atomic(text, start, end, &rc),
                        _ => push(&mut b, ClKind::Marker, 0.0, 0.0),
                    }
                }
            }
        }
        if let Some(s) = text.get(seg..) {
            b.shape(s, range.start + seg, &rc, None);
        }
    }
    // Break opportunities and hyphenation points come from the text as laid out: hidden text that is
    // not shown and, without markup, tracked deletions are left out, so a space or soft hyphen there
    // is no place to break, and words are hyphenated as they read. So are the marks of links, comments
    // and bookmarks: a word goes on over them.
    let marker =
        |c: &&Cluster| c.kind == ClKind::Marker && p.text.get(c.start..c.end).is_some_and(|text| text.starts_with(kition_doc_doc::para::OBJ));
    let mut unseen = left.clone();
    unseen.extend(b.clusters.iter().filter(marker).map(|c| c.start..c.end));
    unseen.sort_by_key(|range| range.start);
    // The text and, for each char of it, its end there and in `p.text`.
    let (text, ends): (std::borrow::Cow<str>, Vec<(usize, usize)>) = if unseen.is_empty() {
        (p.text.as_str().into(), Vec::new())
    } else {
        let (mut text, mut ends) = (String::new(), Vec::new());
        let mut next = unseen.iter().peekable();
        for (i, c) in p.text.char_indices() {
            // `unseen` is in order: skip the ranges that end here, then is `i` in the next one?
            while next.next_if(|r| r.end <= i).is_some() {}
            if next.peek().is_some_and(|r| r.start <= i) {
                continue;
            }
            text.push(c);
            ends.push((text.len(), i + c.len_utf8()));
        }
        (text.into(), ends)
    };
    // The end of a char in `text` → the same place in `p.text`.
    let to_para = |i: usize| -> Option<usize> {
        if unseen.is_empty() { Some(i) } else { ends.binary_search_by_key(&i, |e| e.0).ok().and_then(|k| ends.get(k)).map(|e| e.1) }
    };
    let mut found = crate::kinsoku::opportunities(&text);
    // Asian typography: kinsoku and breaking Latin words anywhere.
    crate::kinsoku::apply(&text, &mut found, rp.kinsoku, rp.word_wrap);
    let opps: std::collections::HashSet<usize> = found.into_iter().filter_map(to_para).collect();
    for c in &mut b.clusters {
        c.break_after = opps.contains(&c.end) || matches!(c.kind, ClKind::Object(_) | ClKind::Tab);
    }

    // List label.
    let label = env.label.as_ref().map(|(text, lvl)| {
        let lc = p.mark.clone().overlaid(&lvl.chr);
        let rc = resolve(&lc);
        let text = drawn_label(text, &rc);
        let before_c = b.clusters.len();
        let before_g = b.glyphs.len();
        b.shape_with(&text, 0, &rc, None, false);
        let mut cl: Vec<Cluster> = b.clusters.drain(before_c..).collect();
        // The spaces that end a number are as wide as the one between it and the text.
        if balanced_widths(doc) {
            for c in cl.iter_mut().rev().take_while(|c| text.get(c.start..c.end) == Some(" ")) {
                c.adv = b.styles.get(c.style as usize).map_or(c.adv, |st| number_space(st, true));
            }
        }
        // A right-to-left paragraph's label reads right to left too ("1." shows as ".1").
        if rp.bidi {
            let lv = bidi_levels(&text, true);
            let cl_lv: Vec<u8> = cl.iter().map(|c| lv.get(c.start).copied().unwrap_or(1)).collect();
            let order = visual_order(&cl_lv);
            cl = order.iter().filter_map(|&i| cl.get(i).cloned()).collect();
        }
        let mut glyphs = Vec::new();
        let mut runs: Vec<LabelRun> = Vec::new();
        let mut x = 0.0;
        let mut style = mark_style;
        for c in &cl {
            style = c.style;
            let first = glyphs.len();
            for g in b.glyphs.get(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                glyphs.push(Glyph { dx: g.dx + x, ..*g });
            }
            // Right-to-left, the clusters come in visual order: a run's text spans them all.
            match runs.last_mut() {
                Some(run) if run.style == c.style && run.glyphs.end == first => {
                    run.glyphs.end = glyphs.len();
                    run.text = run.text.start.min(c.start)..run.text.end.max(c.end);
                }
                _ => runs.push(LabelRun { style: c.style, glyphs: first..glyphs.len(), text: c.start..c.end }),
            }
            x += c.adv;
        }
        b.glyphs.truncate(before_g);
        let opens = crate::compression::openers(cl.get(..1).unwrap_or(&[]), &b.styles, &text, rp.top_line_punct);
        let open = if opens.first() == Some(&true) { cl.first().map_or(0.0, |c| c.adv / 2.0) } else { 0.0 };
        Label { text, style, glyphs, runs, x: 0.0, width: x, open }
    });

    // A space beside Chinese text, a picture in the line or another space, or opening the paragraph, with
    // single-byte and double-byte widths balanced: half an em. An ideographic space is a double-byte character and keeps its em.
    let mut firm_spaces = Vec::new();
    let balanced = balanced_widths(env.doc);
    let double_byte: Vec<bool> = b
        .clusters
        .iter()
        .map(|c| {
            let ch = p.text.get(c.start..c.end).and_then(|t| t.chars().next());
            ch == Some('\u{3000}')
                || c.kind == ClKind::Text && ch.zip(b.styles.get(c.style as usize)).is_some_and(|(ch, st)| st.rc.uses_east_asian(ch))
        })
        .collect();
    let picture: Vec<bool> = b
        .clusters
        .iter()
        .map(|c| matches!(c.kind, ClKind::Object(oi) if p.objects.get(oi).is_some_and(|o| o.frame().is_some() && !o.is_floating())))
        .collect();
    // The marks of links, bookmarks and comments are in nobody's way.
    let previous = crate::compression::previous(&b.clusters);
    let mut next = vec![None; b.clusters.len()];
    for (k, (cluster, before)) in b.clusters.iter().zip(&previous).enumerate() {
        if let Some(next) = before.and_then(|before| next.get_mut(before)).filter(|_| cluster.kind != ClKind::Marker) {
            *next = Some(k);
        }
    }
    let beside = |k: usize| {
        let beside = [previous.get(k).copied().flatten(), next.get(k).copied().flatten()];
        beside.into_iter().flatten().any(|n| [&double_byte, &picture].into_iter().any(|wide| wide.get(n) == Some(&true)))
    };
    let opening = b.clusters.iter().take_while(|c| matches!(c.kind, ClKind::Space | ClKind::Marker)).count();
    for (k, c) in b.clusters.iter_mut().enumerate() {
        if c.kind == ClKind::Space
            && balanced
            && !double_byte.get(k).copied().unwrap_or(false)
            && (k < opening || beside(k) || b.ea_spaces.binary_search(&c.start).is_ok())
            && let Some(st) = b.styles.get(c.style as usize)
        {
            c.adv = st.size * st.width_scale * 0.5;
            firm_spaces.push(k as u32);
        }
    }
    // On a character grid East Asian characters take whole grid cells, set at the cell's start.
    if let Some(CharGrid::Cells(pitch)) = env.char_grid.filter(|_| rp.snap_to_grid) {
        for c in &mut b.clusters {
            let east_asian = c.kind == ClKind::Text
                && p.text
                    .get(c.start..c.end)
                    .and_then(|t| t.chars().next())
                    .zip(b.styles.get(c.style as usize))
                    .is_some_and(|(ch, st)| st.rc.uses_east_asian(ch));
            if east_asian && c.adv > 0.0 {
                c.adv = pitch * (c.adv / pitch - 0.01).ceil().max(1.0);
            }
        }
    }
    // On a `linesAndChars` grid every character, Latin too, is wider by the grid's spacing. With
    // single-byte and double-byte widths balanced, a single-byte character takes half of it and a
    // double-byte one its own spacing twice, off a grid too.
    let added = if let Some(CharGrid::Added(space)) = env.char_grid { space } else { 0.0 };
    if added != 0.0 || balanced {
        for (k, c) in b.clusters.iter_mut().enumerate() {
            if !matches!(c.kind, ClKind::Text | ClKind::Space) || c.adv <= 0.0 {
                continue;
            }
            let Some(st) = b.styles.get(c.style as usize) else { continue };
            let own = if !balanced {
                added
            } else if firm_spaces.binary_search(&(k as u32)).is_ok() {
                added / 2.0 + st.rc.spacing * 2.0
            } else if double_byte.get(k).copied().unwrap_or(false) {
                added + st.rc.spacing
            } else {
                added / 2.0
            };
            c.adv = (c.adv + own).max(0.0);
        }
    }
    let tight = if env.kern_marks { crate::compression::tighten(&mut b.clusters, &b.styles, &p.text, &double_byte) } else { Vec::new() };
    // In vertical text a run set across the line (`w:eastAsianLayout w:vert`) takes one em
    // along it, whatever its letters.
    let mut across: Vec<std::ops::Range<usize>> = Vec::new();
    if env.vertical {
        let set_across = |c: &Cluster| {
            c.kind == ClKind::Text
                && b.styles.get(c.style as usize).is_some_and(|st| st.rc.east_asian_layout.is_some_and(|l| l.vertical == Some(true)))
        };
        let mut k = 0;
        while k < b.clusters.len() {
            if !b.clusters.get(k).is_some_and(set_across) {
                k += 1;
                continue;
            }
            let style = b.clusters.get(k).map(|c| c.style);
            let mut end = k;
            while b.clusters.get(end).is_some_and(|c| set_across(c) && Some(c.style) == style) {
                end += 1;
            }
            let size = style.and_then(|s| b.styles.get(s as usize)).map_or(10.5, |st| st.size);
            for (m, c) in b.clusters.iter_mut().enumerate().take(end).skip(k) {
                c.adv = if m == k { size } else { 0.0 };
                c.break_after = m + 1 == end && c.break_after;
            }
            across.push(k..end);
            k = end;
        }
    }
    if env.upright == Upright::Alone {
        across = alone(&b, &p.text);
    }
    if b.alignment != TextAlignment::Baseline {
        let drawn = |k: usize| maths.iter().any(|(m, _)| *m == k) || eq_fields.iter().any(|(m, _)| *m == k);
        b.align_pictures(drawn);
    }
    let mut fit = crate::fit_text::apply(&fit_runs, &mut b.styles, &mut b.glyphs, &mut b.clusters);
    let combined = if !rp.bidi && b.levels.is_empty() && drop_cap.is_none() {
        crate::two_lines::apply(&combined_runs, &rp, &mut b.styles, &mut b.glyphs, &mut b.clusters, &mut fit, &p.text)
    } else {
        Vec::new()
    };
    let mut pl = ParaLayout {
        rp,
        styles: b.styles,
        glyphs: b.glyphs,
        clusters: b.clusters,
        shown: b.shown,
        combined,
        across,
        upright: env.upright,
        lines: Vec::new(),
        label,
        height: 0.0,
        closing: usize::MAX,
        text_len: p.text.len(),
        has_page_fields,
        notes,
        issues: if env.proofing { proof_issues(p) } else { Vec::new() },
        drop_cap,
        hyph_after: Vec::new(),
        firm_spaces,
        bidi_levels: b.levels,
        drop_cap_w,
        drop_cap_place: DropCapPlace::default(),
        fitted: env.fitted.to_vec(),
        maths,
        eq_fields,
        displays,
        left_out: Vec::new(),
        control_marks: control_marks(p, resolve(&CharProps::default()).size),
    };
    pl.hyph_after = hyphenation_points(&text, to_para, &pl);
    pl.hyph_after.retain(|index| !fit.contains(*index as usize));
    pl.left_out = left;
    for k in pl.hyph_after.clone() {
        if let Some(c) = pl.clusters.get_mut(k as usize) {
            c.break_after = true;
        }
    }
    let mut auto_spacing = crate::auto_spacing::before(&pl.clusters, &pl.styles, &p.text, &pl.rp, crate::auto_spacing::Gap::of(env.doc));
    let (gaps, reach) = crate::compression::gaps(&pl.clusters, &p.text, &auto_spacing, env.doc.settings.char_spacing.as_deref());
    let squeeze = crate::compression::capacities(&pl.clusters, &pl.styles, &p.text, env.doc.settings.char_spacing.as_deref());
    let mut marks = crate::compression::Marks {
        before: crate::compression::give_before(&pl.clusters, &p.text, &squeeze),
        squeeze,
        hang: crate::compression::hangers(&pl.clusters, &pl.styles, &p.text, pl.rp.overflow_punct && env.held == Held::Page),
        gaps,
        reach,
        spaces: crate::compression::spaces(
            &pl.clusters,
            &pl.styles,
            &p.text,
            &pl.firm_spaces,
            balanced_widths(env.doc),
            env.doc.settings.char_spacing.as_deref(),
        ),
        spread: crate::compression::spreads(&pl.clusters, &pl.styles, &p.text),
        open: crate::compression::openers(&pl.clusters, &pl.styles, &p.text, pl.rp.top_line_punct),
        previous: crate::compression::previous(&pl.clusters),
        blank_from: crate::compression::blank_end(&pl.clusters, &p.text),
        tight,
    };
    // A mark set closer to the next one has no blank half left to give.
    for (squeeze, _) in marks.squeeze.iter_mut().zip(&marks.tight).filter(|(_, tight)| **tight) {
        *squeeze = 0.0;
    }
    for index in 0..pl.clusters.len() {
        if fit.contains(index) {
            if let Some(value) = marks.squeeze.get_mut(index) {
                *value = 0.0;
            }
            if let Some(value) = marks.hang.get_mut(index) {
                *value = false;
            }
            if let Some(value) = marks.gaps.get_mut(index) {
                *value = 0.0;
            }
            if let Some(value) = marks.spaces.get_mut(index) {
                *value = 0.0;
            }
            if index > 0
                && fit.internal_after(index - 1)
                && let Some(value) = auto_spacing.get_mut(index)
            {
                *value = 0.0;
            }
        }
    }
    let level = env.label.as_ref().map(|(_, l)| l);
    break_lines(&mut pl, env, mark_style, level, &auto_spacing, &marks, &fit, usize::MAX);
    crate::spacing_units::apply(&mut pl, env);
    if let Some(row) = last_row_in_the_way(&pl, env) {
        pl.closing = row;
        break_lines(&mut pl, env, mark_style, level, &auto_spacing, &marks, &fit, row);
    }
    pl
}

/// Where a paragraph's content-control marks sit and how tall they are. The line makes room for
/// a control's start and end marks as if they were glyphs of their size (the paragraph style's
/// when the control sets none): 1.125 em above the baseline and 0.39 em below (at 10.5 to
/// 40 pt). A control around paragraphs marks its first and last paragraph's
/// ends; one around runs, its first and last character.
fn control_marks(p: &Paragraph, style_size: f32) -> Vec<(usize, f32, f32)> {
    let mut out = Vec::new();
    let mut push = |at: usize, size: Option<f32>| {
        if let Some(size) = size {
            let em = if size > 0.0 { size } else { style_size }.clamp(0.0, 1638.0);
            out.push((at, em * 1.125, em * 0.39));
        }
    };
    let last = p.text.len().saturating_sub(1);
    if let Some(m) = p.props.control {
        push(0, m.start);
        push(last, m.end);
    }
    let mut open: Option<(usize, usize, kition_doc_doc::props::ControlMarks)> = None;
    for (range, props) in p.run_ranges().map(|(r, props)| (r, props.control)).chain(std::iter::once((p.text.len()..p.text.len(), None))) {
        if let Some((_, end, m)) = &mut open
            && props == Some(*m)
            && *end == range.start
        {
            *end = range.end;
            continue;
        }
        if let Some((start, end, m)) = open.take() {
            push(start, m.start);
            push(end.saturating_sub(1).max(start), m.end);
        }
        open = props.map(|m| (range.start, range.end, m));
    }
    out
}

/// Next tab stop after `x` (column coordinates): explicit stops, the hanging-indent implicit stop,
/// then default stops.
fn next_tab(x: f32, tabs: &[TabStop], default_tab: f32, hanging_at: Option<f32>) -> TabStop {
    let mut best: Option<TabStop> = tabs.iter().copied().filter(|t| t.pos > x + 0.01).min_by(|a, b| a.pos.total_cmp(&b.pos));
    if let Some(h) = hanging_at
        && h > x + 0.01
        && best.is_none_or(|t| h < t.pos)
    {
        best = Some(TabStop { pos: h, align: TabAlign::Left, leader: TabLeader::None });
    }
    best.unwrap_or_else(|| {
        let d = if default_tab > 1.0 { default_tab } else { 36.0 };
        let n = ((x + 0.01) / d).floor() + 1.0;
        TabStop { pos: (n * d).min(1e6), align: TabAlign::Left, leader: TabLeader::None }
    })
}

fn grid_line_height(height: f32, paragraph: &ResolvedPara, pitch: Option<f32>) -> f32 {
    if !paragraph.snap_to_grid || matches!(paragraph.line_spacing, LineSpacing::Exactly(_)) {
        return height;
    }
    let Some(pitch) = pitch.filter(|pitch| pitch.is_finite() && *pitch > 0.0) else { return height };
    ((height / pitch - 0.00001).ceil() * pitch).max(height)
}

/// The least height of a gridded line, not rounded to whole rows: at a multiple, the multiple of the
/// pitch (a 2.4-line heading is 2.4 rows tall, and 1.3-line body text 1.3 rows); at
/// least a height, that height ("at least 18 pt" lines are 18 pt apart on a 15.6 pt grid);
/// 0 otherwise.
fn grid_multiple_floor(paragraph: &ResolvedPara, pitch: Option<f32>) -> f32 {
    match (paragraph.line_spacing, pitch) {
        (LineSpacing::Multiple(multiple), Some(pitch)) if paragraph.snap_to_grid && pitch.is_finite() && pitch > 0.0 && multiple.is_finite() => {
            multiple * pitch
        }
        (LineSpacing::AtLeast(minimum), Some(pitch)) if paragraph.snap_to_grid && pitch.is_finite() && pitch > 0.0 && minimum.is_finite() => {
            minimum.max(0.0)
        }
        _ => 0.0,
    }
}

/// Height before grid rounding and the text box used to center glyphs in that height.
fn line_spacing_heights(natural: f32, paragraph: &ResolvedPara, pitch: Option<f32>) -> (f32, f32) {
    match paragraph.line_spacing {
        LineSpacing::Multiple(multiple) => {
            if pitch.is_some_and(|pitch| paragraph.snap_to_grid && pitch.is_finite() && pitch > 0.0) {
                // On a document grid the multiple scales the pitch, not the text: a line takes the
                // rows its text needs or the pitch times the multiple, whichever is taller (see
                // `grid_multiple_floor`). Enlarging the line box does not scale
                // the glyph metrics used to position its baseline.
                (natural, natural)
            } else {
                let height = natural * multiple;
                (height, height)
            }
        }
        // On a line grid the text's rows are rounded and the minimum is a floor of its own
        // (`grid_multiple_floor`).
        LineSpacing::AtLeast(_) if pitch.is_some_and(|pitch| paragraph.snap_to_grid && pitch.is_finite() && pitch > 0.0) => (natural, natural),
        LineSpacing::AtLeast(minimum) => {
            let height = natural.max(minimum);
            (height, height)
        }
        LineSpacing::Exactly(height) => (height, height),
    }
}

/// Shares a justified line's `slack` between the boundaries of its East Asian characters, inline
/// objects and spaces: a boundary with a character or object on either side, and the one after a
/// space. Boundaries inside a group that keeps together (a manual run width, two lines in one) and
/// between other text (the letters of a Latin word, a word and the space after it) take nothing;
/// marks, spaces and breaks at the line's end are not content.
#[allow(clippy::too_many_arguments)]
fn spread_east_asian(
    pl: &ParaLayout,
    xs: &mut [f32],
    c0: usize,
    from: usize,
    c1: usize,
    slack: f32,
    fit: &crate::inline_groups::Groups,
    spread: &[bool],
) {
    let kind = |k: usize| pl.clusters.get(k).map(|c| c.kind);
    let mut visible: Vec<usize> = (from..c1)
        .filter(|k| kind(*k).is_some_and(|kind| !matches!(kind, ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)))
        .collect();
    while visible.last().is_some_and(|k| kind(*k) == Some(ClKind::Space) && !fit.contains(*k)) {
        visible.pop();
    }
    let takes_part = |k: usize| spread.get(k).copied().unwrap_or(false);
    let boundaries: Vec<usize> = visible
        .windows(2)
        .filter(|pair| {
            let (a, b) = (pair[0], pair[1]);
            // Only between neighbours, with nothing but marks between them.
            (a + 1..b).all(|k| kind(k) == Some(ClKind::Marker))
                && !(a..b).any(|k| fit.internal_after(k))
                && (takes_part(a) || kind(a) == Some(ClKind::Space) || takes_part(b))
        })
        .map(|pair| pair[0])
        .collect();
    share_slack(xs, c0, &boundaries, slack);
}

/// Shares `slack` equally between `boundaries`, each the cluster before one, in order: every
/// position of the line (its first cluster is `c0`) moves by the shares before it.
fn share_slack(xs: &mut [f32], c0: usize, boundaries: &[usize], slack: f32) {
    if boundaries.is_empty() {
        return;
    }
    let per = slack / boundaries.len() as f32;
    let mut count = 0;
    for (q, value) in xs.iter_mut().enumerate() {
        let k = q + c0;
        while boundaries.get(count).is_some_and(|boundary| *boundary < k) {
            count += 1;
        }
        *value += per * count as f32;
    }
}

/// The first line of the paragraph's last row when the space after the paragraph meets a floating
/// object the row itself is clear of: the row moves aside or below with its space.
fn last_row_in_the_way(pl: &ParaLayout, env: &ParaEnv) -> Option<usize> {
    let last = pl.lines.last()?;
    let (top, foot, after) = (last.top, last.top + last.height, pl.rp.space_after);
    let (lo, hi) = (pl.rp.indent_left, env.width - pl.rp.indent_right);
    env.exclusions
        .iter()
        .any(|e| {
            let met = e.met_by(false, Some(after));
            e.top >= foot - 0.01 && met.top < foot - 0.01 && met.bottom > top && met.right > lo && met.left < hi
        })
        .then(|| pl.lines.iter().position(|line| line.top == top).unwrap_or(0))
}

/// Breaks the paragraph's text into lines, around the floating objects in its way. Lines from
/// `closing` on keep clear of them with the space after the paragraph below them
/// ([`last_row_in_the_way`]).
#[allow(clippy::too_many_arguments)]
fn break_lines(
    pl: &mut ParaLayout,
    env: &ParaEnv,
    mark_style: u16,
    level: Option<&Level>,
    auto_spacing: &[f32],
    marks: &crate::compression::Marks,
    fit: &crate::inline_groups::Groups,
    closing: usize,
) {
    let suffix = level.map(|l| l.suffix);
    let rp = pl.rp.clone();
    let mut width = env.width.max(12.0);
    let mut base_right = (width - rp.indent_right).max(1.0);
    let default_tab = env.doc.settings.default_tab;
    let first_left = rp.indent_left + rp.indent_first;
    // Compatibility mode 15 fits more text on a justified line by shrinking its
    // spaces, up to MAX_SPACE_SHRINK of their width; never on lines with tabs, nor with single-byte
    // and double-byte widths balanced, where the spaces of any line have their own measure.
    let shrink_spaces = rp.align == Align::Justify
        && rp.justify_by != JustifyBy::Character
        && env.doc.settings.compat_mode >= kition_doc_doc::COMPAT_MODE_CURRENT
        && !balanced_widths(env.doc);
    let hanging_at = if rp.indent_first < 0.0 { Some(rp.indent_left) } else { None };
    let n = pl.clusters.len();
    // A right-to-left paragraph is laid out from its start edge, as if mirrored: indents, tabs,
    // the list label and alignment are measured from the right. Lines are mirrored back (and
    // bidirectional text reordered) once broken; floating objects are mirrored in.
    let rtl_para = rp.bidi;
    let bidi = rtl_para || !pl.bidi_levels.is_empty();
    let mirrored: Vec<Exclusion>;
    let exclusions: &[Exclusion] = if rtl_para {
        mirrored = env.exclusions.iter().map(|e| Exclusion { left: width - e.right, right: width - e.left, ..*e }).collect();
        &mirrored
    } else {
        env.exclusions
    };
    let mut first_x0: Option<f32> = None;
    let mut hcache: Vec<(u16, u32, f32)> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut i = 0usize;
    let mut top = 0.0f32;
    let mut first = true;
    let natural_height = |pl: &ParaLayout, style: u16| pl.styles.get(style as usize).map_or(14.0, |style| style.ascent + style.descent).max(1.0);
    let line_height = |natural: f32| {
        grid_line_height(line_spacing_heights(natural, &rp, env.grid_pitch).0, &rp, env.grid_pitch).max(grid_multiple_floor(&rp, env.grid_pitch))
    };
    let natural = natural_height(pl, mark_style);
    let est_h = line_height(natural);
    // How far the tallest text of a line that starts with cluster `k` sits inside the line's height
    // (centred in it), for outlines.
    let text_pad = |pl: &ParaLayout, k: usize, width: f32| {
        let mut room = width;
        let line = pl.clusters.get(k..).unwrap_or(&[]).iter().take_while(|c| {
            room -= c.adv;
            room >= 0.0
        });
        let tallest = line.filter(|c| c.kind == ClKind::Text).map(|c| natural_height(pl, c.style)).reduce(f32::max).unwrap_or(natural);
        ((est_h - tallest) / 2.0).max(0.0)
    };
    // Where a drop cap stands: at the text's edge, or before it in the margin, on the paper.
    let cap_x = match pl.drop_cap {
        Some((_, _, dw)) if rp.drop_cap_in_margin => {
            // Its own line's indent is part of what stands on the paper.
            let room = if rtl_para { env.margins.1 } else { env.margins.0 };
            (first_left.min(rp.indent_left) - dw).max(rp.drop_cap_indent.unwrap_or(0.0) - room.max(0.0))
        }
        _ => rp.drop_cap_indent.unwrap_or(first_left.max(rp.indent_left)),
    };
    // The bottom of a drop cap whose line has a height of its own: no line that starts above it
    // passes under the letter.
    let cap_bottom = pl.drop_cap.and(rp.drop_cap_height).map(|height| top + rp.drop_cap_space_before.unwrap_or(0.0) + height);
    // A drop cap that leaves no room for a line beside it stands above the text, as high as the lines
    // it would span.
    let cap_above = pl.drop_cap.filter(|(_, _, dw)| base_right - (cap_x + dw) < MIN_SPAN).map(|(nc, dl, _)| {
        let lines = || dl as f32 * line_height(natural_height(pl, pl.clusters.get(nc).map_or(mark_style, |c| c.style)));
        cap_bottom.map_or_else(lines, |bottom| bottom - top)
    });
    top += cap_above.unwrap_or(0.0);
    // Where line `k`, from `top` on, starts: beside the drop cap while that goes on.
    let line_left = |pl: &ParaLayout, k: usize, top: f32, first: bool| {
        let own = if first { first_left } else { rp.indent_left };
        match pl.drop_cap {
            Some((_, dl, dw)) if cap_above.is_none() && cap_bottom.map_or(k < dl as usize, |bottom| top < bottom - CAP_EDGE) => {
                if rp.drop_cap_in_margin { own.max(cap_x + dw) } else { cap_x + dw }
            }
            _ => own,
        }
    };
    // The rest of the current row: spans on the far side of floating objects, left to right.
    let mut row_rest: VecDeque<(f32, f32)> = VecDeque::new();
    let mut row_first = 0usize;
    // The floating objects' areas as the current row meets them.
    let mut met: Vec<Exclusion> = Vec::with_capacity(exclusions.len());
    // Rows passed over because a word didn't fit beside a floating object.
    let mut skipped_rows = 0usize;
    loop {
        if let Some((_, w)) = env.widths.iter().rev().find(|(from, _)| lines.len() >= *from)
            && w.is_finite()
        {
            width = w.max(12.0);
            base_right = (width - rp.indent_right).max(1.0);
        }
        // A span on the far side of a floating object, with text before it on the row.
        let beside = !row_rest.is_empty() && lines.len() > row_first;
        // The first line's indent is from where the text starts, beside an object too.
        let indent = if first && pl.label.is_none() && pl.drop_cap.is_none() { (first_left - rp.indent_left).max(0.0) } else { 0.0 };
        let (left, right_edge) = if let Some((a, b)) = row_rest.pop_front() {
            (a + indent, b.max(a + indent + 12.0))
        } else {
            // Flow around floating objects: the spans beside them, or below them.
            let mut guard = 0;
            loop {
                let lo = line_left(pl, lines.len(), top, first) - indent;
                let after = (lines.len() >= closing).then_some(rp.space_after);
                met.clear();
                let here = exclusions.iter().filter(|e| (e.lines.0..e.lines.1).contains(&lines.len()));
                met.extend(here.map(|e| e.met_by(first, after)));
                match row_spans(&met, top, est_h, text_pad(pl, i, base_right - lo), lo, base_right).map(|mut spans| (spans.pop_front(), spans)) {
                    Ok((Some((a, b)), rest)) => {
                        row_rest = rest;
                        row_first = lines.len();
                        break (a + indent, b.max(a + indent + 12.0));
                    }
                    Err(below) if below > top && guard < 50 => {
                        top = below;
                        guard += 1;
                    }
                    Ok((None, _)) | Err(_) => {
                        row_first = lines.len();
                        break (lo + indent, base_right.max(lo + indent + 12.0));
                    }
                }
            }
        };
        // A word that doesn't fit the room beside a floating object isn't broken there: it goes to
        // the room on the object's far side, and where that is too narrow as well, down a row.
        let in_the_way = met.iter().any(|e| reaches(e, top) && e.top < top + est_h);
        if in_the_way && skipped_rows < 200 {
            let normal_left = line_left(pl, lines.len(), top, first);
            let narrowed = right_edge < base_right - 0.5 || left > normal_left.max(0.0) + 0.5;
            if narrowed {
                // Its punctuation gives up what it may at a line's end (as much as its largest
                // mark's), and a comma or full stop ending it hangs past the room.
                let (mut word, mut squeeze, mut hung) = (0.0f32, 0.0f32, 0.0f32);
                for (k, c) in pl.clusters.iter().enumerate().skip(i) {
                    if c.kind == ClKind::Space {
                        break;
                    }
                    word += c.adv;
                    squeeze = squeeze.max(marks.squeeze.get(k).copied().unwrap_or(0.0));
                    hung = if marks.hang.get(k).copied().unwrap_or(false) { c.adv } else { 0.0 };
                    if c.break_after {
                        break;
                    }
                }
                let word = word - squeeze - hung;
                if word > right_edge - left + 0.01 {
                    if row_rest.is_empty() {
                        top += if beside { level_row(&mut lines, row_first) } else { est_h };
                        skipped_rows += 1;
                    }
                    continue;
                }
            }
        }
        let mut x = left;
        // Label on the first line.
        if first && let Some(lab) = pl.label.as_mut() {
            // The number is aligned at the first-line indent: its left edge, centre or right edge.
            lab.x = match level.map(|l| l.align) {
                Some(Align::Center) => left - lab.width / 2.0,
                Some(Align::Right) => left - lab.width,
                _ => left,
            };
            let end = lab.x + lab.width - lab.open;
            x = match suffix.unwrap_or(LevelSuffix::Tab) {
                LevelSuffix::Tab => {
                    let t = next_tab(end, &rp.tabs, default_tab, hanging_at).pos;
                    // The level's own tab stop after the number, when it comes first.
                    match level.and_then(|l| l.tab).filter(|p| p.is_finite() && *p > end + 0.01) {
                        Some(p) if p < t => p,
                        _ => t,
                    }
                }
                LevelSuffix::Space => end + pl.styles.get(lab.style as usize).map_or(3.0, |s| number_space(s, balanced_widths(env.doc))),
                LevelSuffix::Nothing => end,
            };
        }
        // `w:topLinePunct`: an opening mark at the line's start gives up its blank left half.
        if marks.open.get(i).copied().unwrap_or(false)
            && let Some(c) = pl.clusters.get(i)
        {
            x -= if marks.tight.get(i).copied().unwrap_or(false) { c.adv } else { c.adv / 2.0 };
        }
        let line_start_x = x;
        let c0 = i;
        let mut xs: Vec<f32> = Vec::new();
        let mut leaders = Vec::new();
        let mut last_break: Option<usize> = None; // cluster index after which we may break
        let mut last_plain: Option<(usize, f32)> = None; // last non-hyphen break and the x after it
        let mut end = LineEnd::Para;
        let mut j = i;
        let mut pending_tab: Option<(usize, TabStop, f32)> = None; // tab cluster, stop, x where tab started
        let mut space_w = 0.0f32; // width of the spaces so far on this line
        // What the spaces since the last tab give up for the text after them, and each tab with
        // whether the text goes on from its stop.
        let mut space_capacity = 0.0f32;
        let mut line_tabs: Vec<(usize, bool)> = Vec::new();
        let mut punctuation_capacity = 0.0f32;
        // A line gives up at most its largest mark's capacity, however many marks share it.
        let mut punctuation_cap = 0.0f32;
        // The automatic East Asian–Latin gaps on this line and what each gives up.
        let mut line_gaps: Vec<(usize, f32)> = Vec::new();
        let mut gap_capacity = 0.0f32;
        let mut has_tab = false;
        let mut has_visible = false;
        while j < n {
            let Some(c) = pl.clusters.get(j).cloned() else { break };
            match c.kind {
                ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak => {
                    resolve_tab(pl, &mut pending_tab, &mut xs, c0, x, &mut x);
                    xs.push(x);
                    end = match c.kind {
                        ClKind::LineBreak => LineEnd::LineBreak,
                        ClKind::PageBreak => LineEnd::PageBreak,
                        _ => LineEnd::ColumnBreak,
                    };
                    j += 1;
                    // Only marks after a page or column break (bookmarks, a content control's end):
                    // they stay on the break's line rather than starting one after it.
                    if end != LineEnd::LineBreak && pl.clusters.get(j..).is_some_and(|rest| rest.iter().all(|c| c.kind == ClKind::Marker)) {
                        j = n;
                    }
                    break;
                }
                ClKind::Tab => {
                    has_tab = true;
                    resolve_tab(pl, &mut pending_tab, &mut xs, c0, x, &mut x);
                    let stop = next_tab(x, &rp.tabs, default_tab, hanging_at);
                    xs.push(x);
                    space_capacity = 0.0;
                    line_tabs.push((j, matches!(stop.align, TabAlign::Left | TabAlign::Bar | TabAlign::Clear)));
                    if stop.pos > right_edge + 0.01 && j > c0 && stop.align == TabAlign::Left {
                        // Tab past the right indent wraps (it moves to the next line).
                        if let Some(c) = pl.clusters.get_mut(j) {
                            c.adv = 0.0;
                        }
                        x = right_edge.max(x);
                        last_break = Some(j);
                        j += 1;
                        continue;
                    }
                    match stop.align {
                        TabAlign::Left | TabAlign::Bar | TabAlign::Clear => {
                            let w = (stop.pos - x).max(0.0);
                            if let Some(c) = pl.clusters.get_mut(j) {
                                c.adv = w;
                            }
                            if stop.leader != TabLeader::None {
                                leaders.push((j, stop.leader));
                            }
                            x += w;
                        }
                        _ => {
                            pending_tab = Some((j, stop, x));
                            if stop.leader != TabLeader::None {
                                leaders.push((j, stop.leader));
                            }
                        }
                    }
                    last_break = Some(j);
                    j += 1;
                    continue;
                }
                _ => {}
            }
            // A display equation sits on a line of its own.
            let is_display = pl.displays.iter().any(|(ci, _)| *ci == j);
            if is_display && (c0..j).any(|k| pl.clusters.get(k).is_some_and(|c| c.kind != ClKind::Marker)) {
                end = LineEnd::Wrap;
                break;
            }
            // Text after a right/centre tab grows leftwards into the tab's space first.
            let gap = if has_visible { auto_spacing.get(j).copied().unwrap_or(0.0) } else { 0.0 };
            let advance = c.adv + gap;
            let measured = fit.starting_width(j).map_or(advance, |width| width + gap);
            let absorbs = pending_tab.is_some_and(|(tj, stop, _)| {
                let room = pl.clusters.get(tj).map(|t| t.adv).unwrap_or(0.0);
                match stop.align {
                    TabAlign::Right | TabAlign::Decimal => room >= measured,
                    TabAlign::Center => room >= measured / 2.0 && x + measured / 2.0 <= right_edge + 0.01,
                    _ => false,
                }
            });
            let punctuation = marks.squeeze.get(j).copied().unwrap_or(0.0);
            // A closing mark may hang past the right edge when it starts inside it.
            let hangs = marks.hang.get(j).copied().unwrap_or(false) && !has_tab;
            let squeezed_gap = if gap > 0.0 { marks.gaps.get(j).copied().unwrap_or(0.0) } else { 0.0 };
            // All the marks give up what they can for what can't be parted from the text before it:
            // the rest of a word that starts inside the edge, a closing mark. Where a line may start,
            // half a character at most is brought back, but after a space whatever they can.
            let bound = marks.bound(&pl.clusters, c0, j);
            let parted = || {
                let first = marks.word_start(&pl.clusters, c0, j).filter(|first| *first < j && !marks.after_space(&pl.clusters, c0, *first))?;
                let end = xs.get(first - c0)? + pl.clusters.get(first)?.adv;
                (end > right_edge + 0.01).then_some(())
            };
            let spaced = !bound && !matches!(c.kind, ClKind::Space | ClKind::Marker) && marks.after_space(&pl.clusters, c0, j);
            let most = match bound {
                // Text whose space already starts past the edge goes to the next line.
                false if spaced && marks.space_start(&pl.clusters, c0, j).and_then(|k| xs.get(k - c0)).is_some_and(|x| *x > right_edge + 0.01) => 0.0,
                false => marks.reach_past(&pl.clusters, c0, j),
                // A word whose first letter is past the edge goes to the next line.
                true if x + measured > right_edge + 0.01 && parted().is_some() => 0.0,
                true => f32::INFINITY,
            };
            // The automatic gaps give up all they can with them; where a line may start, they do so after
            // a space, and for a part of the character on a line nothing else compresses on.
            let others = punctuation_capacity + punctuation > 0.0 || (shrink_spaces && space_w > 0.0);
            // The spaces give up what they can before all of them, and leave them the rest.
            let given = space_capacity.min(most);
            let gaps = match gap_capacity + squeezed_gap {
                gaps if bound || spaced => gaps.min(most),
                _ if others => 0.0,
                gaps => gaps.min((marks.reach.get(j).copied().unwrap_or(0.0) - given).max(0.0)),
            };
            let spaces = if shrink_spaces { space_w * MAX_SPACE_SHRINK } else { 0.0 };
            let marks_give = (punctuation_capacity + punctuation).min(most - given);
            let shrink = given + if !has_tab { marks_give + spaces + gaps } else { 0.0 };
            // A mark that hangs starts inside the edge, once the marks before it have given up what
            // they can. Where a line may start with it, it doesn't hang after another that does.
            let after_hung = !bound && j > c0 && x > right_edge + 0.01 && marks.hang.get(j - 1).copied().unwrap_or(false);
            let hangs = hangs
                && !after_hung
                && x + gap <= right_edge + if bound { punctuation_capacity + gap_capacity } else { punctuation_cap } + given + spaces + 0.01;
            let fitted = fit.contains(j);
            let inside_group = j > 0 && fit.internal_after(j - 1);
            let fits = inside_group
                || (fitted && !has_visible)
                || absorbs
                || x + measured <= right_edge + shrink + 0.01
                || hangs
                || (!fitted && matches!(c.kind, ClKind::Space | ClKind::Marker));
            if !fits && j > c0 {
                // Wrap: back up to the last break opportunity on this line.
                end = LineEnd::Wrap;
                // Hyphenate only when the plain break leaves more than the hyphenation zone empty.
                if let (Some(bk), Some((pj, px))) = (last_break, last_plain)
                    && pj >= c0
                    && pj < bk
                    && pl.hyph_after.binary_search(&(bk as u32)).is_ok()
                    && right_edge - px <= HYPHENATION_ZONE
                {
                    last_break = Some(pj);
                }
                // With no opportunity the line breaks here (a long word).
                if let Some(bk) = last_break.filter(|bk| *bk >= c0) {
                    // On the next line too the text after a tab past the edge is below it.
                    let reaches = next_tab(rp.indent_left, &rp.tabs, default_tab, hanging_at).pos <= right_edge + 0.01;
                    let kept = broken_after(pl, c0, bk, j, reaches.then_some(right_edge - line_start_x));
                    // A tab that goes to the next line with its text takes its leader along.
                    pending_tab = pending_tab.filter(|(tab, ..)| *tab < kept);
                    leaders.retain(|(tab, _)| *tab < kept);
                    has_tab = (c0..kept).any(|k| pl.clusters.get(k).is_some_and(|c| c.kind == ClKind::Tab));
                    xs.truncate(kept - c0);
                    j = kept;
                    // Recompute x for the kept clusters.
                    x = xs.last().copied().unwrap_or(line_start_x) + pl.clusters.get(kept - 1).map_or(0.0, |c| c.adv);
                }
                break;
            }
            x += gap;
            xs.push(x);
            x += c.adv;
            punctuation_capacity += punctuation;
            punctuation_cap = punctuation_cap.max(punctuation);
            if squeezed_gap > 0.0 {
                gap_capacity += squeezed_gap;
                line_gaps.push((j, squeezed_gap));
            }
            has_visible |= c.kind != ClKind::Marker;
            if c.kind == ClKind::Space && !fitted && pl.firm_spaces.binary_search(&(j as u32)).is_err() {
                space_w += c.adv;
            }
            if line_tabs.last().is_none_or(|(_, left)| *left) {
                space_capacity += marks.spaces.get(j).copied().unwrap_or(0.0);
            }
            // Decimal/center/right tab: shift pending text as it grows.
            if let Some((tj, stop, tx)) = pending_tab {
                let seg_w = x - tx;
                let shift = match stop.align {
                    TabAlign::Right => stop.pos - tx - seg_w,
                    TabAlign::Center => stop.pos - tx - seg_w / 2.0,
                    TabAlign::Decimal => {
                        // Width up to the first '.' in the segment.
                        let mut w = 0.0;
                        let mut found = false;
                        for k in tj + 1..=j {
                            let Some(cc) = pl.clusters.get(k) else { break };
                            let s = pl_text_at(cc);
                            if found {
                                break;
                            }
                            if s {
                                found = true;
                                break;
                            }
                            w += cc.adv + auto_spacing.get(k).copied().unwrap_or(0.0);
                        }
                        stop.pos - tx - if found { w } else { seg_w }
                    }
                    _ => 0.0,
                };
                let shift = shift.max(0.0);
                let old = pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
                if (shift - old).abs() > 0.001 {
                    let delta = shift - old;
                    if let Some(c) = pl.clusters.get_mut(tj) {
                        c.adv = shift;
                    }
                    let from = tj + 1 - c0;
                    for v in xs.iter_mut().skip(from) {
                        *v += delta;
                    }
                    x += delta;
                }
            }
            if is_display {
                // Markers right after it stay on its line; anything else starts a new one.
                j += 1;
                while j < n && pl.clusters.get(j).is_some_and(|c| c.kind == ClKind::Marker) {
                    xs.push(x);
                    j += 1;
                }
                end = if j >= n { LineEnd::Para } else { LineEnd::Wrap };
                break;
            }
            if c.break_after {
                let hyph = pl.hyph_after.binary_search(&(j as u32)).is_ok();
                if !hyph {
                    last_break = Some(j);
                    last_plain = Some((j, x));
                } else if x + hyphen_glyph(pl, c.style, &mut hcache).2 <= right_edge + shrink + 0.01 {
                    last_break = Some(j);
                }
            }
            j += 1;
        }
        if end == LineEnd::Para || end == LineEnd::Wrap {
            let xc = x;
            resolve_tab(pl, &mut pending_tab, &mut xs, c0, xc, &mut x);
        }
        if j >= n && end != LineEnd::Wrap && !matches!(end, LineEnd::LineBreak | LineEnd::PageBreak | LineEnd::ColumnBreak) {
            end = LineEnd::Para;
        }
        let c1 = j.max(c0);
        // Ensure progress.
        let (c1, j) = if c1 == c0 && c0 < n { (c0 + 1, c0 + 1) } else { (c1, j) };
        while xs.len() < c1 - c0 {
            let last = xs.last().copied().unwrap_or(line_start_x);
            let adv = pl.clusters.get(c0 + xs.len().saturating_sub(1)).map(|c| c.adv).unwrap_or(0.0);
            xs.push(if xs.is_empty() { line_start_x } else { last + adv });
        }
        xs.truncate(c1 - c0);
        // A line wrapped at a hyphenation point shows a hyphen after its last cluster.
        let hyphen = (end == LineEnd::Wrap && c1 > c0 && pl.hyph_after.binary_search(&((c1 - 1) as u32)).is_ok())
            .then(|| pl.clusters.get(c1 - 1).map(|c| hyphen_glyph(pl, c.style, &mut hcache)))
            .flatten();
        let end_x = match (xs.last(), c1.checked_sub(1).and_then(|k| pl.clusters.get(k))) {
            (Some(lx), Some(c)) => lx + c.adv + hyphen.map_or(0.0, |h| h.2),
            _ => line_start_x,
        };
        xs.push(end_x);
        pending_tab = None;
        let _ = pending_tab;

        // Vertical metrics.
        let (mut asc, mut desc) = (0.0f32, 0.0f32);
        // How far the line's pictures reach above and below its baseline (they sit on it, or are
        // raised or lowered).
        let (mut obj_asc, mut obj_desc) = (0.0f32, 0.0f32);
        // Whether the line holds a picture, text (letters, not only pictures, spaces and marks), and
        // an equation.
        let (mut pictured, mut texted, mut equation) = (false, false, false);
        let mut any = false;
        let dropped = pl.drop_cap.map_or(0, |d| d.0);
        // A content control's marks on the line count like text.
        let (mut mark_asc, mut mark_desc) = (0.0f32, 0.0f32);
        // The room emphasis marks take above and below the line, a share of its largest text's size.
        let (mut emphasis, mut largest) = ((0.0f32, 0.0f32), 0.0f32);
        for &(at, a, d) in &pl.control_marks {
            let here = pl.text_len == 0 || pl.clusters.get(c0..c1).into_iter().flatten().any(|c| c.start <= at && at < c.end);
            if here {
                mark_asc = mark_asc.max(a);
                mark_desc = mark_desc.max(d);
                texted = true;
            }
        }
        // A line break's font sets the height of a line holding nothing else; beside other content
        // it takes no room.
        let content = pl.clusters.get(c0..c1).into_iter().flatten().any(|c| !matches!(c.kind, ClKind::Marker | ClKind::LineBreak));
        // A blank line at the paragraph's end is as tall as the paragraph mark, whatever the size
        // of its spaces and tabs.
        let blank = c0 >= marks.blank_from && c1 == pl.clusters.len();
        for (k, c) in pl.clusters.get(c0..c1).into_iter().flatten().enumerate() {
            // A floating object's anchor takes no room on its line: the font of the run holding it
            // doesn't make the line taller.
            let floating_anchor = matches!(c.kind, ClKind::Object(_)) && c.obj_h == 0.0 && c.adv == 0.0;
            if blank || c.kind == ClKind::Marker || floating_anchor || c0 + k < dropped || (content && c.kind == ClKind::LineBreak) {
                continue;
            }
            if let Some(st) = pl.styles.get(c.style as usize) {
                let (a, d) = if matches!(c.kind, ClKind::Object(_)) && c.obj_h > 0.0 {
                    if pl.eq_fields.iter().any(|(k, _)| c.kind == ClKind::Object(*k)) {
                        // An `EQ` field's drawing, and the field's own run around it.
                        equation = true;
                        (c.obj_h.max(st.ascent) + st.align, c.obj_d.max(st.descent) - st.align)
                    } else if pl.maths.iter().any(|(k, _)| c.kind == ClKind::Object(*k)) {
                        // An equation is text: its ascent and descent count like the text's.
                        equation = true;
                        (c.obj_h + st.align + st.effects.0, c.obj_d - st.align + st.effects.1)
                    } else {
                        // A picture takes its own room only: up to its top, and as far below the
                        // baseline as it is lowered. The font of its run counts through the run's
                        // text, not through the picture.
                        pictured = true;
                        obj_asc = obj_asc.max((c.obj_h + st.shift).max(0.0));
                        obj_desc = obj_desc.max((-st.shift).max(0.0));
                        continue;
                    }
                } else {
                    texted |= c.kind == ClKind::Text;
                    // A character border's line stands above and below the text.
                    let border = st.rc.border.as_ref().filter(|b| b.is_visible()).map_or(0.0, |b| b.width.clamp(0.0, 100.0));
                    // Raised or lowered text moves its whole box: lowered text reaches less far up.
                    let (above, below) = st.effects;
                    ((st.ascent + above + st.shift).max(0.0) + border, (st.descent + below - st.shift).max(0.0) + border)
                };
                let marks = st.rc.emphasis.map_or((0.0, 0.0), crate::emphasis::room);
                emphasis = (emphasis.0.max(marks.0), emphasis.1.max(marks.1));
                largest = largest.max(st.size);
                asc = asc.max(a);
                desc = desc.max(d);
                any = true;
            }
        }
        if !any || (asc == 0.0 && desc == 0.0) {
            // A line without text is as tall as what ends it: the line break after its pictures, or
            // the paragraph's mark. Pictures the next line follows have neither.
            let ending = match end {
                _ if !pictured => Some(mark_style),
                LineEnd::LineBreak => c1.checked_sub(1).and_then(|k| pl.clusters.get(k)).map(|c| c.style),
                LineEnd::Para => Some(mark_style),
                _ => None,
            };
            if let Some(st) = ending.and_then(|style| pl.styles.get(style as usize)) {
                asc = st.ascent + st.align;
                desc = st.descent - st.align;
            }
        }
        asc = asc.max(mark_asc);
        desc = desc.max(mark_desc);
        if first
            && let Some(lab) = &pl.label
            && let Some(st) = pl.styles.get(lab.style as usize)
        {
            let (a, d) = (st.ascent + st.align, st.descent - st.align);
            (asc, desc) = (asc.max(a), desc.max(d));
        }
        // The marks stand outside the line's text, whatever its sizes.
        let emphasis = (emphasis.0 * largest, emphasis.1 * largest);
        (asc, desc) = (asc + emphasis.0, desc + emphasis.1);
        let exact = matches!(rp.line_spacing, LineSpacing::Exactly(_));
        let gridded = rp.snap_to_grid && env.grid_pitch.is_some_and(|pitch| pitch.is_finite() && pitch > 0.0);
        // The room the line's text takes, and the room its content takes. Beside text, pictures
        // reach up from the baseline and the text's descent stays below it. Pictures alone take
        // their own height, with no descent below them: the line is no less tall than its mark,
        // which on a line grid counts up to its ascent.
        let natural = asc + desc;
        let (above, below) = if pictured && !texted && !equation {
            let tall = (obj_asc + obj_desc).max(if gridded { asc } else { natural });
            let above = obj_asc.max(asc.min(tall - obj_desc));
            (above, tall - above)
        } else {
            (asc.max(obj_asc), desc.max(obj_desc))
        };
        let tall = above + below;
        // Line spacing scales the text's height, never a picture's: a multiple adds its share of
        // the text's height to a line its pictures make taller. On a line grid the rows come from
        // the content, and the spacing is a floor of its own (`grid_multiple_floor`).
        let spaced = match rp.line_spacing {
            LineSpacing::Exactly(height) => height,
            LineSpacing::AtLeast(minimum) if !gridded => tall.max(minimum),
            LineSpacing::Multiple(multiple) if !gridded => tall + natural * (multiple - 1.0),
            _ => tall,
        };
        // A line grid spaces a line holding an inline picture, chart or diagram like a text line:
        // it takes whole grid rows.
        // Emphasis marks the rows of its text have no room for are added to them.
        let marked = if gridded { (emphasis.0 + emphasis.1).min(spaced) } else { 0.0 };
        let text_rows = grid_line_height(spaced - marked, &rp, env.grid_pitch);
        let rows = if spaced <= text_rows + 0.01 { text_rows } else { text_rows + marked };
        let height = rows.max(grid_multiple_floor(&rp, env.grid_pitch));
        let baseline = if exact && texted && rp.text_alignment != TextAlignment::Baseline {
            // Lined up otherwise than by its baselines, in the middle of an exact line.
            top + (height - tall) / 2.0 + above
        } else if exact && texted {
            // An exact line's baseline is four fifths down, whatever its font or size.
            top + height * 0.8
        } else if matches!(rp.line_spacing, LineSpacing::Multiple(_)) && !gridded {
            // Off a line grid, the room multiple line spacing adds goes below the text: the baseline
            // sits one ascent below the line's top. Of the room a multiple below one takes away, four
            // fifths are above the baseline, all of it in a line with nothing below.
            let taken = (tall - spaced).max(0.0);
            top + above - (taken - (taken * 0.2).min(below))
        } else if matches!(rp.line_spacing, LineSpacing::AtLeast(m) if gridded && m > rows + 0.01) {
            // A gridded line held open by its "at least" height keeps its text at the bottom, as off
            // the grid.
            top + height - below
        } else {
            // In the middle of the rows. Nothing is below a line of only pictures: the room the rows
            // add there may reach into the bottom margin.
            top + spaced - below + (height - spaced) / 2.0
        };
        let desc = below;

        // Alignment / justification (trailing spaces hang).
        let mut content_end = xs.last().copied().unwrap_or(line_start_x);
        for k in (c0..c1).rev() {
            if fit.contains(k) {
                break;
            }
            match pl.clusters.get(k).map(|c| c.kind) {
                Some(ClKind::Space) | Some(ClKind::Marker) | Some(ClKind::LineBreak) | Some(ClKind::PageBreak) | Some(ClKind::ColumnBreak) => {
                    content_end = xs.get(k - c0).copied().unwrap_or(content_end);
                }
                _ => break,
            }
        }
        // A closing mark that hangs past the right edge with a space after it leaves the text before
        // it to reach the edge, every character taking the same share, however the paragraph is
        // aligned; with more text right after it the line keeps its natural places from the left
        // edge on.
        let (mut to_edge, mut natural) = (None, false);
        let spaces_from = match line_tabs.iter().rev().find(|(tab, _)| *tab < c1) {
            Some((tab, left)) => left.then_some(tab + 1),
            None => Some(c0),
        };
        let hung = (c0..c1).rev().find(|k| !matches!(pl.clusters.get(*k).map(|c| c.kind), Some(ClKind::Space | ClKind::Marker)));
        if let Some(k) = hung.filter(|k| marks.hang.get(*k).copied().unwrap_or(false) && !has_tab)
            && let Some(start) = xs.get(k - c0).copied()
            && content_end > right_edge + 0.01
        {
            let next = (k + 1..c1).map(|k| pl.clusters.get(k).map(|c| c.kind)).find(|kind| *kind != Some(ClKind::Marker));
            // The marks of the line give up their blank halves first, its own too, and the spaces
            // what they can. When that isn't enough, the text before it ends at the edge and the mark
            // hangs whole.
            let give = |values: &[f32], end: usize| values.get(c0..end).unwrap_or(&[]).iter().sum::<f32>();
            let most = give(&marks.squeeze, c1) + give(&marks.spaces, k);
            if most <= 0.0 || content_end - right_edge > most + 0.01 {
                to_edge = (end == LineEnd::Wrap && next == Some(Some(ClKind::Space))).then_some(k);
                natural = to_edge.is_none();
                let mut over = crate::compression::apply_spaces(marks, c0..k, spaces_from, &mut xs, start, start - right_edge, 0.0);
                over += crate::compression::apply(marks, c0..k, None, &mut xs, start - right_edge - over);
                // The line's end has moved already.
                let end = xs.len().saturating_sub(1);
                for position in xs.iter_mut().take(end).skip(k - c0) {
                    *position -= over;
                }
                line_gaps.retain(|(gap, _)| *gap < k);
                over += crate::compression::apply_gaps(&line_gaps, c0, &mut xs, start - right_edge - over);
                if to_edge.is_some() {
                    content_end = (start - over).min(content_end);
                }
            }
        }
        // A mark that ends the line gives up its blank half, then the spaces give way, then the other marks.
        let ends = |kind: ClKind| matches!(kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak);
        let last = (c0..c1).rev().find(|k| pl.clusters.get(*k).is_some_and(|c| !ends(c.kind)));
        let last = last.filter(|k| to_edge.is_none() && !has_tab && marks.before.get(*k) != Some(&true));
        if !natural {
            let blank = last.and_then(|k| marks.squeeze.get(k)).copied().unwrap_or(0.0);
            content_end -= crate::compression::apply_spaces(marks, c0..c1, spaces_from, &mut xs, content_end, content_end - right_edge, blank);
        }
        if !has_tab && !natural {
            content_end -= crate::compression::apply(marks, c0..c1, last, &mut xs, content_end - right_edge);
            line_gaps.retain(|(k, _)| *k < c1);
            content_end -= crate::compression::apply_gaps(&line_gaps, c0, &mut xs, content_end - right_edge);
        }
        let slack = right_edge - content_end;
        let last_tab = (c0..c1).rev().find(|k| pl.clusters.get(*k).is_some_and(|c| c.kind == ClKind::Tab));
        let align_from = last_tab.map(|k| k + 1).unwrap_or(c0);
        let display = pl.displays.iter().find(|(ci, _)| *ci >= c0 && *ci < c1).map(|d| d.1);
        // A justified paragraph's last line (and a line before a break) is aligned as `alignLast`
        // says, or spread with the others when it is `justify`.
        let last_line = rp.align == Align::Justify && end != LineEnd::Wrap;
        let shift = match (display, rp.align) {
            (Some(MathJc::Left), _) => 0.0,
            (Some(MathJc::Right), _) => slack,
            (Some(_), _) => slack / 2.0,
            (None, _) if to_edge.is_some() || natural => 0.0,
            (None, Align::Center) => slack / 2.0,
            (None, Align::Right) => slack,
            (None, Align::Justify) if last_line => match rp.align_last {
                Some(AlignLast::Center) => slack / 2.0,
                Some(AlignLast::Right) => slack,
                _ => 0.0,
            },
            _ => 0.0,
        };
        if shift > 0.0 && slack > 0.0 {
            // A centred or right aligned line moves whole, with the tab stops it was set at.
            let from = if display.is_some() { align_from } else { c0 };
            for v in xs.iter_mut().skip(from - c0) {
                *v += shift;
            }
            // The number goes with its text, unless a tab in the text holds the line's start.
            if first
                && from == c0
                && let Some(lab) = pl.label.as_mut()
            {
                lab.x += shift;
            }
        }
        let justify = display.is_none() && !natural && rp.align == Align::Justify && (!last_line || rp.align_last == Some(AlignLast::Justify));
        let by_character = rp.justify_by == JustifyBy::Character;
        // A line that only fits with shrunk spaces is shrunk, the last line of the paragraph too.
        let shrink = display.is_none() && shrink_spaces && !natural && slack < 0.0 && last_tab.is_none();
        if shrink {
            shrink_line_spaces(pl, &mut xs, c0, c1, content_end, slack, fit);
        } else if let Some(mark) = to_edge.filter(|_| display.is_none()) {
            let boundaries: Vec<usize> =
                (c0..mark).filter(|k| !fit.internal_after(*k) && pl.clusters.get(*k).is_some_and(|c| c.kind != ClKind::Marker)).collect();
            share_slack(&mut xs, c0, &boundaries, slack.max(0.0));
        } else if justify && slack > 0.0 {
            // Spaces inside the content (after the last tab).
            let spaces: Vec<usize> = (align_from..c1)
                .filter(|k| {
                    !fit.contains(*k)
                        && pl.clusters.get(*k).is_some_and(|c| c.kind == ClKind::Space)
                        && xs.get(k - c0).copied().unwrap_or(f32::MAX) < content_end - 0.01
                })
                .collect();
            // Chinese, Japanese and Korean text spreads all along the line, spaces or not; in other
            // text the spaces take it all.
            let east_asian = (align_from..c1).any(|k| {
                marks.spread.get(k).copied().unwrap_or(false) && pl.clusters.get(k).is_some_and(|c| matches!(c.kind, ClKind::Text | ClKind::Space))
            });
            if !by_character && (spaces.is_empty() || east_asian) {
                spread_east_asian(pl, &mut xs, c0, align_from, c1, slack, fit, &marks.spread);
            } else if by_character || spaces.is_empty() {
                if by_character {
                    if (align_from..c1).any(|k| fit.contains(k)) {
                        let boundaries: Vec<usize> = (align_from..c1.saturating_sub(1)).filter(|k| !fit.internal_after(*k)).collect();
                        share_slack(&mut xs, c0, &boundaries, slack);
                    } else {
                        let cnt = (c1 - align_from).saturating_sub(1).max(1) as f32;
                        let per = slack / cnt;
                        for (q, v) in xs.iter_mut().enumerate().skip(align_from - c0) {
                            let k = (q + c0 - align_from) as f32;
                            *v += per * k.min(cnt);
                        }
                    }
                }
            } else {
                let per = slack / spaces.len() as f32;
                let mut add = 0.0;
                let mut si = 0;
                for k in align_from..c1 {
                    if let Some(v) = xs.get_mut(k - c0) {
                        *v += add;
                    }
                    if spaces.get(si) == Some(&k) {
                        add += per;
                        si += 1;
                    }
                }
                if let Some(v) = xs.last_mut() {
                    *v += add;
                }
            }
        }
        let start = pl.clusters.get(c0).map(|c| c.start).unwrap_or(pl.text_len);
        let stop = if c1 > c0 { pl.clusters.get(c1 - 1).map(|c| c.end).unwrap_or(pl.text_len) } else { start };
        if first_x0.is_none() {
            first_x0 = xs.first().copied();
        }
        let mut line = Line {
            top,
            height,
            baseline,
            descent: desc,
            c0,
            c1,
            xs,
            leaders,
            end,
            start,
            stop,
            left,
            right: right_edge,
            hyphen,
            beside,
            vis: Vec::new(),
            rtl: rtl_para,
        };
        if bidi {
            reorder_line(pl, &mut line, width);
        }
        crate::two_lines::position(pl, &mut line);
        lines.push(line);
        first = false;
        i = j;
        // Text that wrapped continues on the row's far side; anything else ends the row.
        if end != LineEnd::Wrap || i >= n {
            row_rest.clear();
        }
        if row_rest.is_empty() {
            top += level_row(&mut lines, row_first);
        }
        if i >= n {
            // A paragraph ending with a line break gets an empty last line; one ending with a
            // page break keeps its mark on the break's line.
            if matches!(end, LineEnd::LineBreak | LineEnd::ColumnBreak) {
                let (asc, desc) = pl.styles.get(mark_style as usize).map(|s| (s.ascent + s.align, s.descent - s.align)).unwrap_or((10.0, 3.0));
                let natural = asc + desc;
                let (spaced, unsnapped) = line_spacing_heights(natural, &rp, env.grid_pitch);
                let h = grid_line_height(spaced, &rp, env.grid_pitch).max(grid_multiple_floor(&rp, env.grid_pitch));
                let x0 = rp.indent_left;
                let (x0, left, right) = if rtl_para { (width - x0, width - base_right, width - x0) } else { (x0, x0, base_right) };
                lines.push(Line {
                    top,
                    height: h,
                    baseline: if matches!(rp.line_spacing, LineSpacing::Exactly(_)) {
                        top + h * 0.8
                    } else {
                        top + unsnapped - desc + (h - unsnapped) / 2.0
                    },
                    descent: desc,
                    c0: n,
                    c1: n,
                    xs: vec![x0],
                    leaders: Vec::new(),
                    end: LineEnd::Para,
                    start: pl.text_len,
                    stop: pl.text_len,
                    left,
                    right,
                    hyphen: None,
                    beside: false,
                    vis: Vec::new(),
                    rtl: rtl_para,
                });
                top += h;
            }
            break;
        }
        if lines.len() > 200_000 {
            break;
        }
    }
    // Hang the drop cap from the first line's caps down to line N's baseline, left of the text, or
    // above it where the lines it spans would be.
    if let Some((nc, dl, dw)) = pl.drop_cap
        && let (Some(l0), Some(ln)) = (lines.first(), lines.get((dl as usize).min(lines.len()).saturating_sub(1)))
    {
        let short = cap_above.is_none() && lines.len() < dl as usize;
        // The letter's baseline in an exact line of its own, four fifths down.
        let own = cap_bottom.zip(rp.drop_cap_height).map(|(bottom, height)| (bottom - height, bottom));
        let dy = if let Some((from, to)) = own {
            from + (to - from) * 0.8 - l0.baseline
        } else if let Some(room) = cap_above {
            // Its baseline as in a line of that exact height, clear of the text below.
            room * 0.8 - l0.baseline
        } else if short {
            (dl as f32 - 1.0) * l0.height
        } else {
            ln.baseline - l0.baseline
        };
        let dx = first_x0.unwrap_or(0.0) - cap_x;
        let dx = if rp.drop_cap_in_margin || cap_above.is_some() { dx } else { dw.min(dx) };
        // Toward the start edge: left, or right (and from the letter's right edge) when mirrored.
        let dx = if rtl_para { pl.drop_cap_w - dx } else { dx };
        let (from, to) = if let Some((from, to)) = own {
            top = top.max(to);
            (from, to)
        } else if let Some(room) = cap_above {
            (0.0, room)
        } else if short {
            top = top.max(l0.top + l0.height * dl as f32);
            (l0.top, l0.top + l0.height * dl as f32)
        } else {
            (l0.top, ln.top + ln.height)
        };
        let (top, bottom) = (from - l0.baseline, to - l0.baseline);
        pl.drop_cap_place = DropCapPlace { left: dx, baseline: dy, top, bottom, above: cap_above.is_some() };
        for c in pl.clusters.get(..nc).unwrap_or(&[]).to_vec() {
            for g in pl.glyphs.get_mut(c.g0 as usize..c.g1 as usize).into_iter().flatten() {
                g.dy -= dy;
                g.dx -= dx;
            }
        }
    }
    if rtl_para && let Some(lab) = pl.label.as_mut() {
        lab.x = width - lab.x - lab.width;
    }
    pl.height = top;
    pl.lines = lines;
}

impl ParaLayout {
    /// The room its drop cap takes beside the text, from the paragraph's top: the letter and the gap to
    /// the text, as high as the lines it spans or as its own line. `None` without one, or with the letter
    /// above the text.
    pub(crate) fn drop_cap_room(&self) -> Option<crate::Rect> {
        let ((_, _, width), place, line) = (self.drop_cap?, self.drop_cap_place, self.lines.first()?);
        if place.above {
            return None;
        }
        let letter = line.cl_left(line.c0)? - place.left;
        let left = if line.rtl { letter - (width - self.drop_cap_w) } else { letter };
        Some(crate::Rect::new(left, line.baseline + place.top, width, place.bottom - place.top))
    }

    /// The paragraph with the drop cap that stands above its text as a line of its own, for the letter to
    /// end a page whose next one the text starts. `None` where the letter is beside the text, and for a
    /// numbered paragraph, whose number is beside its first line.
    pub(crate) fn with_cap_line(&self) -> Option<ParaLayout> {
        let ((clusters, ..), place) = (self.drop_cap?, self.drop_cap_place);
        let first = self.lines.first().filter(|line| place.above && !line.rtl && line.vis.is_empty() && self.label.is_none())?;
        let (c0, c1) = (first.c0, first.c0 + clusters);
        let letter = self.clusters.get(c0..c1).filter(|_| c1 < first.c1)?;
        let (x, stop) = (first.cl_left(c0)? - place.left, letter.last()?.end);
        let mut cap = first.clone();
        cap.top = 0.0;
        cap.height = first.baseline + place.bottom;
        cap.baseline = first.baseline + place.baseline;
        cap.descent = letter.iter().filter_map(|c| self.styles.get(c.style as usize)).map(|style| style.descent).fold(0.0, f32::max);
        (cap.c1, cap.stop, cap.end, cap.hyphen) = (c1, stop, LineEnd::Wrap, None);
        cap.xs = letter.iter().map(|_| x).chain([x + self.drop_cap_w]).collect();
        cap.leaders.clear();
        let glyphs: Vec<std::ops::Range<usize>> = letter.iter().map(|c| c.g0 as usize..c.g1 as usize).collect();
        let mut out = self.clone();
        for range in glyphs {
            for glyph in out.glyphs.get_mut(range).into_iter().flatten() {
                glyph.dx += place.left;
                glyph.dy += place.baseline;
            }
        }
        if let Some(text) = out.lines.first_mut() {
            (text.c0, text.start) = (c1, stop);
            text.xs.drain(..clusters.min(text.xs.len()));
        }
        out.lines.insert(0, cap);
        (out.drop_cap, out.drop_cap_place) = (None, DropCapPlace::default());
        Some(out)
    }
}

/// Finish a broken line of a bidirectional paragraph: resolve each cluster's level for the line
/// (UAX #9 rule L1), order the clusters visually (rule L2) and give each its box. `line.xs`
/// arrive in logical order measured from the paragraph's start edge (mirrored for a
/// right-to-left paragraph); afterwards `line.vis` holds the boxes and `xs` their left edges.
fn reorder_line(pl: &ParaLayout, line: &mut Line, width: f32) {
    let rtl_para = line.rtl;
    if rtl_para {
        let (l, r) = (line.left, line.right);
        line.left = width - r;
        line.right = width - l;
    }
    let (c0, c1) = (line.c0, line.c1);
    let n = c1.saturating_sub(c0);
    if n == 0 {
        if rtl_para {
            line.xs = line.xs.iter().map(|x| width - x).collect();
        }
        return;
    }
    let para_level = u8::from(rtl_para);
    let mut levels: Vec<u8> = (c0..c1).map(|k| pl.clusters.get(k).and_then(|c| pl.bidi_levels.get(c.start)).copied().unwrap_or(para_level)).collect();
    // L1: tabs and breaks, and the whitespace before them or at the end of the line, take the
    // paragraph level (so trailing spaces stay at the line's end edge).
    let mut trailing = true;
    for (i, k) in (c0..c1).enumerate().rev() {
        let kind = pl.clusters.get(k).map(|c| c.kind);
        let reset = match kind {
            Some(ClKind::Tab | ClKind::LineBreak) => {
                trailing = true;
                true
            }
            Some(ClKind::Space | ClKind::PageBreak | ClKind::ColumnBreak | ClKind::Marker) => trailing,
            _ => {
                trailing = false;
                false
            }
        };
        if reset && let Some(v) = levels.get_mut(i) {
            *v = para_level;
        }
    }
    if !rtl_para && levels.iter().all(|l| *l == 0) {
        return; // A left-to-right line of a paragraph with right-to-left text elsewhere.
    }
    let order = visual_order(&levels);
    let hyph = line.hyphen.map_or(0.0, |h| h.2);
    let mut w: Vec<f32> = (0..n).map(|i| line.xs.get(i + 1).zip(line.xs.get(i)).map_or(0.0, |(b, a)| b - a)).collect();
    if let Some(last) = w.last_mut() {
        *last -= hyph;
    }
    let total: f32 = w.iter().sum();
    let x0 = line.xs.first().copied().unwrap_or(0.0);
    let mut x = if rtl_para { width - x0 - total } else { x0 };
    let mut vis = vec![VisCl { x: 0.0, w: 0.0, level: para_level }; n];
    for &i in &order {
        if let (Some(v), Some(wi), Some(l)) = (vis.get_mut(i), w.get(i), levels.get(i)) {
            *v = VisCl { x, w: *wi, level: *l };
            x += *wi;
        }
    }
    line.vis = vis;
    let end = line.end_x();
    line.xs = line.vis.iter().map(|v| v.x).chain(std::iter::once(end)).collect();
}

/// Make the lines of the row that starts with line `first` as tall as the tallest of them: the
/// row's height.
fn level_row(lines: &mut [Line], first: usize) -> f32 {
    let row = lines.get_mut(first..).unwrap_or_default();
    let h = row.iter().map(|l| l.height).fold(0.0f32, f32::max);
    for l in row {
        l.baseline += h - l.height;
        l.height = h;
    }
    h
}

/// How much of a line beside a drop cap is to be above the letter's bottom, points.
pub(crate) const CAP_EDGE: f32 = 0.05;

/// How far below an object text goes around the next row starts, points.
const ROW_EDGE: f32 = 0.05;

/// Whether the object of `e` is in the way of a row at `top`, by where it ends: also where it only touches it.
fn reaches(e: &Exclusion, top: f32) -> bool {
    let edge = if e.clear == Clear::Beside { ROW_EDGE / 2.0 } else { 0.0 };
    e.bottom + edge > top
}

/// Narrowest span text flows into beside a floating object, points. An empty paragraph goes
/// beside a floating table in a 21.3pt gap but not in an 18.6pt one.
const MIN_SPAN: f32 = 20.0;

/// How close a through outline's edge and the edge of a line's text are to be taken as one, points.
const OUTLINE_EDGE: f32 = 0.01;

/// The spans of a row at `top` (about `h` tall) between `lo` and `hi` that text can use around
/// the exclusions, left to right (Square wrapping uses both sides of an object). `Err(y)`: none
/// here, try again at `y` (below what's in the way).
pub(crate) fn row_spans(exclusions: &[Exclusion], top: f32, h: f32, pad: f32, lo: f32, hi: f32) -> Result<VecDeque<(f32, f32)>, f32> {
    // An outline meets the row's text: `pad` in from its top and bottom.
    let pad = pad.clamp(0.0, h / 2.0);
    let band = |e: &Exclusion| if e.clear.is_outline() { pad } else { 0.0 };
    // Text runs through an outline that starts and ends inside its height.
    let through = |e: &Exclusion| {
        let Clear::Through { above, below } = e.clear else { return false };
        e.top - above > top + pad + OUTLINE_EDGE && e.bottom + below < top + h - pad - OUTLINE_EDGE
    };
    let meets = |e: &Exclusion| reaches(e, top + band(e)) && e.top < top + h - band(e) && e.right > lo && e.left < hi;
    let here: Vec<&Exclusion> = exclusions.iter().filter(|e| meets(e) && !through(e)).collect();
    if here.is_empty() {
        return Ok(VecDeque::from([(lo, hi)]));
    }
    if let Some(below) = here.iter().filter(|e| e.clear == Clear::Below).map(|e| e.bottom).reduce(f32::max) {
        return Err(below);
    }
    // A line doesn't start exactly where a through outline does.
    if here.iter().any(|e| matches!(e.clear, Clear::Through { above, .. } if (e.top - above - top - pad).abs() <= OUTLINE_EDGE)) {
        return Err(top + h);
    }
    let mut spans = vec![(lo, hi)];
    for e in &here {
        // Spans too narrow are left out at once: an outline is many slices, and splitting what is
        // left of a span at each of them would double the spans at every slice.
        spans = spans
            .into_iter()
            .flat_map(|(a, b)| if e.right <= a || e.left >= b { [(a, b), (b, b)] } else { [(a, e.left.min(b)), (e.right.max(a), b)] })
            .filter(|(a, b)| b - a >= MIN_SPAN)
            .collect();
    }
    if spans.is_empty() {
        // Nothing wide enough: the line goes below the first object that ends (its text below an
        // outline's).
        let below = |e: &&Exclusion| if e.clear == Clear::Beside { e.bottom + ROW_EDGE } else { e.bottom - band(e) };
        return Err(here.iter().map(below).reduce(f32::min).unwrap_or(top));
    }
    Ok(spans.into())
}

/// How far from the column's left edge the line of object `oi`'s anchor starts for the floating
/// objects it is beside, `exclusions`, in a column `width` wide. 0 where it isn't beside one.
pub(crate) fn pushed_aside(pl: &ParaLayout, exclusions: &[Exclusion], oi: usize, width: f32) -> f32 {
    let Some(k) = pl.clusters.iter().position(|c| c.kind == ClKind::Object(oi)).filter(|_| !pl.rp.bidi) else { return 0.0 };
    let Some((index, line)) = pl.lines.iter().enumerate().find(|(_, line)| (line.c0..line.c1).contains(&k)) else { return 0.0 };
    let met: Vec<Exclusion> = exclusions.iter().map(|e| e.met_by(index == 0, None)).collect();
    let Ok(spans) = row_spans(&met, line.top, line.height, 0.0, 0.0, width) else { return 0.0 };
    spans.iter().rev().find(|(from, _)| *from <= line.left + 0.01).map_or(0.0, |(from, _)| *from)
}

/// The default hyphenation zone (0.25"), points.
const HYPHENATION_ZONE: f32 = 18.0;

/// How much of their width the spaces of a justified line may give up to fit more text: a tenth
/// (in compatibility mode 15, lines of 7 and 14 spaces take back 10 % of them but not 11 %).
const MAX_SPACE_SHRINK: f32 = 0.1;

/// Take `-slack` (an overflow) out of the line's inner spaces, in proportion to their widths and
/// never more than [`MAX_SPACE_SHRINK`] of them. Trailing spaces hang and are left alone.
fn shrink_line_spaces(pl: &ParaLayout, xs: &mut [f32], c0: usize, c1: usize, content_end: f32, slack: f32, fit: &crate::inline_groups::Groups) {
    let spaces: Vec<(usize, f32)> = (c0..c1)
        .filter_map(|k| {
            if fit.contains(k) {
                return None;
            }
            let c = pl.clusters.get(k).filter(|c| c.kind == ClKind::Space && pl.firm_spaces.binary_search(&(k as u32)).is_err())?;
            (xs.get(k - c0).copied().unwrap_or(f32::MAX) < content_end - 0.01).then_some((k, c.adv))
        })
        .collect();
    let total: f32 = spaces.iter().map(|s| s.1).sum();
    if total <= 0.0 || !slack.is_finite() {
        return;
    }
    let ratio = (-slack / total).clamp(0.0, MAX_SPACE_SHRINK);
    let mut take = 0.0;
    let mut next = spaces.iter().peekable();
    for k in c0..c1 {
        if let Some(v) = xs.get_mut(k - c0) {
            *v -= take;
        }
        if let Some((_, adv)) = next.next_if(|s| s.0 == k) {
            take += adv * ratio;
        }
    }
    if let Some(v) = xs.last_mut() {
        *v -= take;
    }
}

/// The hyphen glyph and advance in a style (cached per paragraph).
fn hyphen_glyph(pl: &ParaLayout, style: u16, cache: &mut Vec<(u16, u32, f32)>) -> (u16, u32, f32) {
    if let Some(h) = cache.iter().find(|h| h.0 == style) {
        return *h;
    }
    let h = pl
        .styles
        .get(style as usize)
        .and_then(|st| {
            let g = kition_doc_fonts::shape(&st.face, "-", &[], |c| c).into_iter().next()?;
            let k = st.size / st.face.upem.max(1.0) as f32 * st.rc.scale / 100.0;
            Some((style, g.gid, g.x_advance as f32 * k))
        })
        .unwrap_or((style, 0, 0.0));
    cache.push(h);
    h
}

/// Clusters after which a line may end with a hyphen: the soft hyphens, found in `text`, the
/// paragraph as laid out (without what the layout leaves out, [`left_out`]); `to_para` maps the
/// end of a char there to the paragraph's text.
fn hyphenation_points(text: &str, to_para: impl Fn(usize) -> Option<usize>, pl: &ParaLayout) -> Vec<u32> {
    // Only soft hyphens: there is no automatic hyphenation, so the document setting
    // (`Settings::auto_hyphenation`, kept and saved) doesn't break words.
    let bytes: Vec<usize> = text.char_indices().filter(|(_, c)| *c == SOFT_HYPHEN).map(|(i, c)| i + c.len_utf8()).collect();
    let mut bytes: Vec<usize> = bytes.into_iter().filter_map(to_para).collect();
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes.sort_unstable();
    let mut out: Vec<u32> = pl
        .clusters
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.kind, ClKind::Text | ClKind::Marker) && bytes.binary_search(&c.end).is_ok())
        .map(|(i, _)| i as u32)
        .collect();
    out.dedup();
    out
}

fn pl_text_at(c: &Cluster) -> bool {
    c.dot
}

/// The end of the line from `c0` whose text at `j` doesn't fit, `bk` being the last cluster a line
/// may break after. A tab goes to the next line with the text that doesn't fit after it, if its stop
/// there is inside the `room` of a line. Where that line starts with the tab, the text goes below it,
/// unless it is a word wider than a line, which is cut.
fn broken_after(pl: &ParaLayout, c0: usize, bk: usize, j: usize, room: Option<f32>) -> usize {
    let is = |k: usize, kind: ClKind| pl.clusters.get(k).is_some_and(|c| c.kind == kind);
    let Some(room) = room.filter(|_| is(bk, ClKind::Tab)) else { return bk + 1 };
    if (c0..bk).any(|k| !is(k, ClKind::Marker)) {
        return bk;
    }
    let word = pl.clusters.get(bk + 1..).unwrap_or_default();
    let word = word.get(..word.iter().position(|c| c.break_after).map_or(word.len(), |end| end + 1)).unwrap_or_default();
    if word.len() > 1 && word.iter().map(|c| c.adv).sum::<f32>() > room { j } else { bk + 1 }
}

fn resolve_tab(pl: &mut ParaLayout, pending: &mut Option<(usize, TabStop, f32)>, xs: &mut [f32], c0: usize, x: f32, xo: &mut f32) {
    // Finish a centre/right/decimal tab: its text (possibly empty) ends at `x`.
    let Some((tj, stop, tx)) = pending.take() else { return };
    let seg = x - tx - pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
    let old = pl.clusters.get(tj).map(|c| c.adv).unwrap_or(0.0);
    let want = match stop.align {
        TabAlign::Right => stop.pos - tx - seg,
        TabAlign::Decimal => {
            let end = c0.saturating_add(xs.len()).min(pl.clusters.len());
            let point = (tj.saturating_add(1)..end).find(|&index| pl.clusters.get(index).is_some_and(|c| c.dot));
            point.and_then(|index| xs.get(index.saturating_sub(c0))).map_or(stop.pos - tx - seg, |point| old + stop.pos - point)
        }
        TabAlign::Center => stop.pos - tx - seg / 2.0,
        _ => return,
    }
    .max(0.0);
    let delta = want - old;
    if delta.abs() > 0.001 {
        if let Some(c) = pl.clusters.get_mut(tj) {
            c.adv = want;
        }
        for v in xs.iter_mut().skip(tj + 1 - c0) {
            *v += delta;
        }
        *xo += delta;
    }
}

impl ParaLayout {
    /// Takes the room of its lines and spacing, and the number, borders, shading and page break it would
    /// show, away from a paragraph that is hidden whole or only closes a cell: only its place in the text is left.
    pub(crate) fn take_no_room(&mut self) {
        self.label = None;
        (self.rp.space_before, self.rp.space_after) = (0.0, 0.0);
        (self.rp.borders, self.rp.shading) = (None, None);
        (self.rp.page_break_before, self.rp.keep_next, self.rp.keep_lines) = (false, false, false);
        for line in &mut self.lines {
            (line.top, line.height, line.baseline, line.descent) = (0.0, 0.0, 0.0, 0.0);
        }
        self.height = 0.0;
    }

    /// x of byte offset `off` within line `li` (clamped to the line).
    pub fn x_of(&self, li: usize, off: usize) -> Option<f32> {
        let l = self.lines.get(li)?;
        if !l.vis.is_empty() {
            return self.x_of_bidi(l, off);
        }
        for k in l.c0..l.c1 {
            let c = self.clusters.get(k)?;
            if off <= c.start {
                return l.xs.get(k - l.c0).copied();
            }
            if off < c.end {
                return l.xs.get(k - l.c0).copied();
            }
        }
        l.xs.last().copied()
    }
    /// The line holding offset `off` (a position at a wrap point belongs to the next line).
    pub fn line_of(&self, off: usize) -> usize {
        // Several displayed field pieces may share one object range across lines.
        // Its leading caret belongs to the first piece, its trailing caret to the
        // next source cluster (or the paragraph's last line at its end).
        let cluster = self.clusters.partition_point(|c| c.end <= off);
        self.lines.iter().position(|line| (line.c0..line.c1).contains(&cluster)).unwrap_or_else(|| self.lines.len().saturating_sub(1))
    }
    /// Caret x on a bidirectional line: the leading edge of the cluster after `off` (the right
    /// edge of right-to-left text), except where `off` leaves an embedded run (the cluster before
    /// it has the higher level), which keeps the caret at that run's trailing edge, so each
    /// visual boundary of the common mixed cases has its own offset.
    fn x_of_bidi(&self, l: &Line, off: usize) -> Option<f32> {
        let k = (l.c0..l.c1).find(|&k| self.clusters.get(k).is_some_and(|c| off < c.end || off <= c.start));
        let Some(k) = k else { return Some(crate::two_lines::end_caret(self, l, off).unwrap_or_else(|| l.end_x())) };
        let c = self.clusters.get(k)?;
        let here = l.vis.get(k - l.c0)?;
        if off > c.start || k == l.c0 {
            return Some(here.leading());
        }
        let prev = l.vis.get(k - 1 - l.c0)?;
        Some(if prev.level > here.level { prev.trailing() } else { here.leading() })
    }

    /// Visual extents, left to right, of the text between byte offsets `from..to` on line `li`
    /// (one span unless bidirectional text splits the range).
    pub fn x_spans(&self, li: usize, from: usize, to: usize) -> Vec<(f32, f32)> {
        let Some(l) = self.lines.get(li) else { return Vec::new() };
        if l.vis.is_empty() {
            return match (self.x_of(li, from), self.x_of(li, to)) {
                (Some(a), Some(b)) => vec![(a, b)],
                _ => Vec::new(),
            };
        }
        let ks: Vec<usize> = (l.c0..l.c1).filter(|&k| self.clusters.get(k).is_some_and(|c| c.start < to && c.end > from)).collect();
        match (ks.first(), ks.last()) {
            (Some(&a), Some(&b)) => l.spans(a, b + 1),
            _ => Vec::new(),
        }
    }

    /// Caret offsets a click or arrow key can reach on line `li`: each cluster start and the line
    /// end, except after a line-ending break or past a wrapped line's trailing space.
    pub fn line_offsets(&self, li: usize) -> Vec<usize> {
        let Some(l) = self.lines.get(li) else { return Vec::new() };
        let mut v: Vec<usize> = (l.c0..l.c1).filter_map(|k| self.clusters.get(k).map(|c| c.start)).collect();
        let last_break =
            l.c1 > l.c0 && self.clusters.get(l.c1 - 1).is_some_and(|c| matches!(c.kind, ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak));
        let wrapped = l.c1 > l.c0 && l.end == LineEnd::Wrap && self.lines.get(li + 1).is_some();
        if !last_break && !wrapped || l.c1 == l.c0 {
            v.push(l.stop);
        }
        v.dedup();
        v
    }

    /// Byte offset closest to x on line `li`.
    pub fn off_at_x(&self, li: usize, x: f32) -> usize {
        let Some(l) = self.lines.get(li) else { return self.text_len };
        if !l.vis.is_empty() {
            let mut best = (l.start, f32::MAX);
            for off in self.line_offsets(li) {
                let d = self.x_of(li, off).map_or(f32::MAX, |cx| (cx - x).abs());
                if d < best.1 {
                    best = (off, d);
                }
            }
            return best.0;
        }
        let mut best = l.start;
        let mut bestd = f32::MAX;
        for k in l.c0..=l.c1 {
            let Some(cx) = l.xs.get(k - l.c0) else { break };
            let off = if k < l.c1 { self.clusters.get(k).map(|c| c.start).unwrap_or(l.stop) } else { l.stop };
            // Don't place the caret after a line-ending break or wrap-trailing space on a wrapped line.
            if k == l.c1 && k > l.c0 {
                let lastc = self.clusters.get(k - 1);
                if lastc.is_some_and(|c| matches!(c.kind, ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak)) {
                    continue;
                }
                if l.end == LineEnd::Wrap && self.lines.get(li + 1).is_some() {
                    continue;
                }
            }
            let d = (cx - x).abs();
            if d < bestd {
                bestd = d;
                best = off;
            }
        }
        best
    }
    /// Line ascent/descent of the paragraph mark (for empty paragraphs and caret height).
    pub fn caret_metrics(&self, li: usize) -> (f32, f32) {
        let Some(l) = self.lines.get(li) else { return (10.0, 3.0) };
        // In a line without room, as high as its text, from the line on down.
        if l.height == 0.0 {
            return (0.0, self.styles.first().map_or(13.0, |s| s.ascent + s.descent));
        }
        (l.baseline - l.top, l.top + l.height - l.baseline)
    }
}

/// Spelling and grammar issues in a paragraph (skipping "do not check" and hidden runs).
fn proof_issues(p: &Paragraph) -> Vec<(usize, usize, bool)> {
    if p.text.trim().is_empty() || p.text.len() > 100_000 {
        return Vec::new();
    }
    let text = proof_text(p);
    let skip = |a: usize, b: usize| {
        p.run_ranges().any(|(r, c)| r.start < b && a < r.end && (c.no_proof == Some(true) || c.hidden == Some(true) || c.link.is_some()))
    };
    let mut v: Vec<(usize, usize, bool)> =
        kition_doc_proof::check_spelling(&text).into_iter().filter(|i| !skip(i.start, i.end)).map(|i| (i.start, i.end, false)).collect();
    v.extend(kition_doc_proof::check_grammar(&text).into_iter().filter(|i| !skip(i.start, i.end)).map(|i| (i.start, i.end, true)));
    v
}

/// Text for proofing with the same byte offsets: inline objects and tracked deletions become
/// U+0001 bytes (neither words nor spaces).
pub fn proof_text(p: &kition_doc_doc::Paragraph) -> String {
    let mut out = String::with_capacity(p.text.len());
    for (i, c) in p.text.char_indices() {
        let deleted = c == kition_doc_doc::para::OBJ || p.props_of_char(i).del.is_some();
        if deleted {
            for _ in 0..c.len_utf8() {
                out.push('\u{1}');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The document balances single-byte and double-byte widths.
pub(crate) fn balanced_widths(doc: &Document) -> bool {
    doc.settings.compat_flags.iter().any(|f| f == "balanceSingleByteDoubleByteWidth")
}

/// The run is in a font for East Asian text: the one named, whatever stands in for it, or the one
/// it is drawn in.
fn in_east_asian_font(st: &StyleRun) -> bool {
    st.face.glyph_for('\u{4e00}') != 0 || kition_doc_fonts::word::is_east_asian_family(&st.rc.font)
}

/// The width of the space between a number and its text: the space of the number's font, or, with
/// single-byte and double-byte widths balanced, half an em in every font.
fn number_space(st: &StyleRun, balanced: bool) -> f32 {
    let em = st.size * st.width_scale;
    if balanced {
        return em * 0.5;
    }
    // (A missing Chinese font's space, as in its text.)
    if let Some(width) = kition_doc_fonts::word::measured_advance(&st.rc.font, ' ')
        && kition_doc_fonts::word::resolve(&st.rc.font, st.rc.bold, st.rc.italic).substituted
    {
        return em * width;
    }
    match st.face.glyph_for(' ') {
        0 => em * 0.25,
        gid => st.face.advance(gid) as f32 / st.face.upem.max(1.0) as f32 * em,
    }
}

/// The characters that stand upright on their own in an East Asian text box ([`Upright::Alone`]),
/// each a cluster range: a dash between spaces, and a digit or Latin letter with no other
/// half-width character beside it. Longer numbers, words and dashes joined to text lie along the
/// line, where they can be read.
fn alone(b: &Builder, text: &str) -> Vec<std::ops::Range<usize>> {
    let shown = |k: usize| -> Option<&str> {
        let c = b.clusters.get(k).filter(|c| c.kind == ClKind::Text)?;
        match b.shown.iter().find(|(i, _, _)| *i == k) {
            Some((_, s, _)) => Some(s.as_str()),
            None => text.get(c.start..c.end),
        }
    };
    let beside = |k: usize| [k.checked_sub(1).and_then(shown).and_then(|s| s.chars().next_back()), shown(k + 1).and_then(|s| s.chars().next())];
    (0..b.clusters.len())
        .filter(|&k| {
            let mut chars = shown(k).unwrap_or("").chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return false };
            let stands = match c {
                '\u{2013}'..='\u{2015}' => beside(k).iter().all(Option::is_none),
                _ => c.is_ascii_alphanumeric() && !beside(k).iter().flatten().any(char::is_ascii_graphic),
            };
            let style = b.clusters.get(k).and_then(|c| b.styles.get(c.style as usize));
            stands && style.is_some_and(in_east_asian_font)
        })
        .map(|k| k..k + 1)
        .collect()
}

/// Byte offsets of the spaces beside a Han, kana or Hangul character or another space in `text`,
/// sorted: every space of a run of two or more is half an em, between Latin letters too (in
/// Helvetica Neue, Times New Roman and Arial alike).
fn ea_spaces(text: &str) -> Vec<usize> {
    let cjk = |c: char| matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x20000..=0x3ffff);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let balanced = |c: char| c == ' ' || cjk(c);
    chars
        .iter()
        .enumerate()
        .filter(|(k, (_, c))| {
            *c == ' '
                && (k.checked_sub(1).and_then(|j| chars.get(j)).is_some_and(|(_, p)| balanced(*p))
                    || chars.get(k + 1).is_some_and(|(_, n)| balanced(*n)))
        })
        .map(|(_, (i, _))| *i)
        .collect()
}

/// The font of East Asian text that names none.
const DEFAULT_EAST_ASIAN_FONT: &str = "SimSun";

/// Quotation marks, dashes, ellipses and other symbols that are a character wide in an East Asian
/// font and narrower in a Latin one.
fn is_wide_symbol(c: char) -> bool {
    matches!(u32::from(c), 0xa1..=0xff | 0x2010..=0x2027 | 0x2100..=0x2bff)
}

/// A CJK unified ideograph (the base block and extensions A and B).
pub(crate) fn is_han(c: char) -> bool {
    matches!(u32::from(c), 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x20000..=0x2A6DF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_that_widens_slice_by_slice_leaves_one_span_a_side() {
        // Forty slices of an outline in one row, each wider than the last: together they leave the
        // text two sides. (Splitting what was left of a span at every slice made 2^40 of them, and
        // memory ran out.)
        let outline: Vec<Exclusion> = (0..40)
            .map(|k| {
                let (top, grown) = (k as f32 * 0.5, k as f32);
                Exclusion {
                    top,
                    bottom: top + 0.5,
                    left: 140.0 - grown,
                    right: 260.0 + grown,
                    clear: Clear::Outline,
                    above: 0.0,
                    spaced: false,
                    lines: ALL_LINES,
                }
            })
            .collect();
        assert_eq!(row_spans(&outline, 0.0, 20.0, 0.0, 0.0, 400.0), Ok(VecDeque::from([(0.0, 101.0), (299.0, 400.0)])));
        // Two outlines with room between them leave three.
        let beside = outline.iter().map(|e| Exclusion { left: e.left + 400.0, right: e.right + 400.0, ..*e });
        let both: Vec<Exclusion> = outline.iter().copied().chain(beside).collect();
        assert_eq!(row_spans(&both, 0.0, 20.0, 0.0, 0.0, 800.0), Ok(VecDeque::from([(0.0, 101.0), (299.0, 501.0), (699.0, 800.0)])));
    }
}
