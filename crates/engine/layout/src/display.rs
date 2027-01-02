//! Page → draw items, shared by the raster renderer, the PDF exporter and thumbnails.

use kition_doc_doc::Palette;
use kition_doc_doc::color::Color;
use kition_doc_doc::drawing::{DrawingKind, Effects, Fill, Geom, InkStroke, Line};
use kition_doc_doc::effects::opacity;
use kition_doc_doc::graphic::{Graphic, GraphicItem, GraphicKind, PathSeg, TextAlign};
use kition_doc_doc::outline::{shaded, shaded_gradient, with_ends};
use kition_doc_doc::para::{Float, InlineObject, MAX_OBJECT};
use kition_doc_doc::props::{Border, BorderStyle, Rgb, TabLeader, TextDirection, Underline};
use kition_doc_doc::section::SectionStart;
use kition_doc_doc::text_look::EmphasisMark;
use kition_doc_doc::{Block, Document, Path, StoryRef};
use kition_doc_fonts::{BezPath, FaceRef};
use kition_doc_geom::{Rect, Spin};

use crate::letters::Letters;
use crate::math::MItem;
use crate::para::{ClKind, LineEnd, ParaLayout};
pub use crate::pen::Pen;
use crate::{Page, Placed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Solid,
    Dotted,
    Dashed,
    LongDashed,
    DotDash,
    DotDotDash,
    Double,
    Wave,
    DoubleWave,
}

impl Stroke {
    /// The lengths of its dashes and gaps in turn, for a line `width` wide; `None` for a line
    /// without gaps.
    pub fn dashes(self, width: f32) -> Option<Vec<f32>> {
        let lengths: &[f32] = match self {
            Stroke::Dotted => &[1.0, 2.0],
            Stroke::Dashed => &[4.0, 2.0],
            Stroke::LongDashed => &[9.0, 3.0],
            Stroke::DotDash => &[5.0, 2.0, 1.0, 2.0],
            Stroke::DotDotDash => &[5.0, 2.0, 1.0, 2.0, 1.0, 2.0],
            Stroke::Solid | Stroke::Double | Stroke::Wave | Stroke::DoubleWave => return None,
        };
        Some(lengths.iter().map(|v| v * width).collect())
    }
    /// How far apart the middles of the waves of a double wave `width` wide are.
    pub fn wave_gap(width: f32) -> f32 {
        (width * 2.4).max(1.6)
    }
}

/// How far a face without a bold is emboldened: the width of the stroke around its glyphs, as a
/// share of the em. At 0.03 the thin strokes of a Song face hardly told bold from regular.
pub const SYNTHETIC_BOLD: f64 = 0.05;

/// A gradient fill of a path, its colours resolved, spread over `rect`: the box of the shape the
/// path outlines (page coordinates), not the path's own bounds.
#[derive(Clone, Debug)]
pub struct PathGradient {
    pub gradient: kition_doc_doc::drawing::Gradient,
    pub rect: Rect,
}

/// A piece of what a camera shows ([`Draw::Seen`]).
#[derive(Clone, Debug)]
pub struct Seen {
    /// The part of the items in it, in their own coordinates (`None`: all of them).
    pub clip: Option<Rect>,
    /// Where that is seen: the affine map from the items' coordinates to the page's.
    pub place: [f32; 6],
}

#[derive(Clone, Debug)]
pub enum Draw {
    Glyphs {
        face: FaceRef,
        size: f32,
        /// Width of each glyph outline relative to its normal width; origins are already placed.
        horizontal_scale: f32,
        /// Glyph id, x, baseline y (page coordinates).
        glyphs: Vec<(u32, f32, f32)>,
        color: Rgb,
        alpha: f32,
        synth_bold: bool,
        synth_italic: bool,
        /// The text these glyphs show (for PDF text extraction), and the hyperlink.
        text: String,
        link: Option<String>,
        /// Byte range of `text` each glyph shows (one per glyph; a ligature's range covers all
        /// its characters). Empty when unknown: the PDF writer then guesses from the font.
        ranges: Vec<std::ops::Range<usize>>,
    },
    Fill {
        rect: Rect,
        color: Rgb,
        alpha: f32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: Rgb,
        stroke: Stroke,
        alpha: f32,
    },
    Image {
        rect: Rect,
        media: String,
        crop: kition_doc_doc::drawing::Crop,
        alpha: f32,
        /// Corrections of its pixels (its opacity is in `alpha`).
        adjust: Box<kition_doc_doc::drawing::PictureAdjust>,
        /// The outline it is cut to.
        geometry: Box<Geom>,
        /// Its line's colour and width, drawn around it.
        line: Option<(Rgb, f32)>,
        /// Its effects, their colours resolved, drawn behind it.
        effects: Box<Effects>,
    },
    Shape {
        rect: Rect,
        /// Its outline: a preset ([`kition_doc_doc::outline`]).
        geometry: Box<Geom>,
        fill: Option<Rgb>,
        /// The fill's opacity.
        fill_alpha: f32,
        stroke: Option<Rgb>,
        stroke_width: f32,
        /// Shadow, glow and soft edges, their colours resolved (drawn with
        /// [`kition_doc_doc::effects::bands`]).
        effects: Box<Effects>,
        /// A gradient fill over the outline, its colours resolved (`fill` its first colour, for
        /// what draws one).
        gradient: Option<std::sync::Arc<kition_doc_doc::drawing::Gradient>>,
        /// How the outline is drawn.
        pen: Box<Pen>,
        /// The arrowheads at the start and the end of a line.
        ends: [Option<kition_doc_doc::drawing::LineEnd>; 2],
    },
    /// An ink stroke: a line through `pts` (page points) with round ends and joins, `width`
    /// wide, in `color` at opacity `alpha`.
    Ink {
        pts: Vec<(f32, f32)>,
        color: Rgb,
        width: f32,
        alpha: f32,
    },
    /// A vector path (a chart's or diagram's polygons, slices, lines): filled, then stroked.
    Path {
        segs: Vec<PathSeg>,
        fill: Option<Rgb>,
        /// The fill's opacity.
        fill_alpha: f32,
        /// A gradient fill over the path (`fill` its first colour, for what draws one).
        gradient: Option<std::sync::Arc<PathGradient>>,
        stroke: Option<Rgb>,
        stroke_width: f32,
        /// How the stroke is drawn.
        pen: Box<Pen>,
    },
    /// An inline chart or diagram's draws, as one figure with its alt text (for tagged PDF).
    Figure {
        alt: String,
        kind: GraphicKind,
        draws: Vec<Draw>,
    },
    /// A formatting mark (¶ · → ↵) in the UI's mark colour, or in `color` (a tracked
    /// paragraph mark in its reviser's colour).
    Mark {
        x: f32,
        baseline: f32,
        size: f32,
        ch: char,
        color: Option<Rgb>,
    },
    /// Turned text (a table cell's text direction): `items` are drawn in a frame turned `turn`
    /// whose origin is page point (`x`, `y`) (see [`crate::turn_point`]).
    Turned {
        x: f32,
        y: f32,
        turn: TextDirection,
        items: Vec<Draw>,
    },
    /// `items` drawn clipped to page rectangle `rect`: a text box's text, cut off at the box's
    /// edge where a line runs past it.
    Clipped {
        rect: Rect,
        items: Vec<Draw>,
    },
    /// `items` as the camera of a 3-D rotation shows them: drawn once for each of the `pieces`.
    Seen {
        pieces: Vec<Seen>,
        items: Vec<Draw>,
    },
    /// A rotated or flipped picture, shape or chart: `items` drawn turned by `spin` about page
    /// point (`cx`, `cy`) (see [`Spin::matrix`]).
    Rotated {
        cx: f32,
        cy: f32,
        spin: Spin,
        items: Vec<Draw>,
    },
    /// A formatting-mark label (a section break's name) in the UI's mark colour, left edge at
    /// `x`, drawn with the same face as [`Draw::Mark`]. Screen only, like every mark.
    MarkText {
        x: f32,
        baseline: f32,
        size: f32,
        text: String,
    },
}

/// Bound a display-list glyph width independently of its already-positioned origins.
pub fn glyph_width_scale(scale: f32) -> f32 {
    if scale.is_finite() { scale.clamp(0.000001, 1_000_000.0) } else { 1.0 }
}

impl Draw {
    /// The affine map (a, b, c, d, e, f: x' = a·x + c·y + e, y' = b·x + d·y + f) from a frame
    /// turned `turn` with its origin at page point (`x`, `y`) to the page.
    pub fn turn_matrix(turn: TextDirection, x: f32, y: f32) -> [f32; 6] {
        match turn {
            TextDirection::Horizontal => [1.0, 0.0, 0.0, 1.0, x, y],
            TextDirection::Down => [0.0, 1.0, -1.0, 0.0, x, y],
            TextDirection::Up => [0.0, -1.0, 1.0, 0.0, x, y],
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisplayOptions {
    /// Show formatting marks (¶).
    pub marks: bool,
    /// Dim headers/footers (editing the body) or the body (editing a header/footer).
    pub dim_header: bool,
    pub dim_body: bool,
    /// Show tracked changes as markup (coloured, underlined/struck).
    pub markup: bool,
    /// Show on-screen-only marks: equation placeholders and prompts (never in print or PDF).
    pub placeholders: bool,
    /// Review › Hide Ink: leave ink strokes out (they stay in the document).
    pub hide_ink: bool,
    /// Draw the spelling and grammar squiggles the layout found (the editor's screen only,
    /// never in print).
    pub proofing: bool,
    /// Show the edges of table cells without a border (the editor's screen only, never in print).
    pub gridlines: bool,
    /// How tracked changes and comments are marked when `markup` is on (Track Changes Options).
    pub revisions: MarkupOptions,
    /// The comment ranges that run across paragraphs (found by [`page_display`] for the page it
    /// draws): each comment's id, its story and the paragraphs it starts and ends in.
    pub comment_spans: std::sync::Arc<Vec<(u32, StoryRef, Path, Path)>>,
    pub letters: LetterLook,
}

/// How much of the look of letters ([`kition_doc_doc::text_look::TextLook`]) is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LetterLook {
    #[default]
    All,
    /// Not the shadow, glow and reflection behind them: letters that are bent to fill a shape.
    // Note: bend the effects with the letters if art text with both is reported.
    Bent,
    /// Letters in one colour, without effects: letters that are turned one by one.
    // Note: turn their paths with them if vertical text with effects is reported.
    Turned,
}

/// The comment ranges of `doc` that run across paragraphs (tables included): each comment's id,
/// its story, and the paths of the paragraphs its start and its end are in.
pub fn comment_spans(doc: &Document) -> Vec<(u32, StoryRef, Path, Path)> {
    let mut ends: std::collections::HashMap<u32, (Option<(StoryRef, Path)>, Option<(StoryRef, Path)>)> = std::collections::HashMap::new();
    let stories = std::iter::once(StoryRef::Body)
        .chain(doc.parts.iter().filter(|(_, p)| p.kind != kition_doc_doc::PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)));
    for story in stories {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            for o in p.objects.iter() {
                match o {
                    InlineObject::CommentStart { id } => ends.entry(*id).or_default().0.get_or_insert_with(|| (story, path.clone())),
                    InlineObject::CommentEnd { id } => ends.entry(*id).or_default().1.get_or_insert_with(|| (story, path.clone())),
                    _ => continue,
                };
            }
        }
    }
    let mut out: Vec<(u32, StoryRef, Path, Path)> = ends
        .into_iter()
        .filter_map(|(id, ends)| match ends {
            (Some((sa, a)), Some((sb, b))) if sa == sb && a < b => Some((id, sa, a, b)),
            _ => None,
        })
        .collect();
    out.sort_by_key(|span| span.0);
    out
}

impl Default for DisplayOptions {
    /// The page as printed: nothing dimmed, no on-screen marks.
    fn default() -> Self {
        DisplayOptions {
            marks: false,
            dim_header: false,
            dim_body: false,
            markup: true,
            placeholders: false,
            hide_ink: false,
            proofing: false,
            gridlines: false,
            revisions: MarkupOptions::default(),
            comment_spans: Default::default(),
            letters: LetterLook::All,
        }
    }
}

/// An option list with stable names for commands and saved preferences.
macro_rules! named {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($(#[$vm])* $v),+ }
        impl $name {
            /// Every choice with its name, in menu order.
            pub const ALL: &'static [($name, &'static str)] = &[$(($name::$v, $s)),+];
            pub fn name(self) -> &'static str {
                Self::ALL.iter().find(|(v, _)| *v == self).map(|(_, s)| *s).unwrap_or("")
            }
            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.iter().find(|(_, n)| *n == s).map(|(v, _)| *v)
            }
        }
    };
}

named! {
    /// How inserted text is marked.
    InsertMark {
        #[default]
        Underline = "underline",
        DoubleUnderline = "doubleUnderline",
        Bold = "bold",
        Italic = "italic",
        Strikethrough = "strikethrough",
        ColorOnly = "colorOnly",
        None = "none",
    }
}

named! {
    /// How deleted text is marked.
    DeleteMark {
        #[default]
        Strikethrough = "strikethrough",
        DoubleStrikethrough = "doubleStrikethrough",
        Hidden = "hidden",
        Caret = "caret",
        Hash = "hash",
        Underline = "underline",
        ColorOnly = "colorOnly",
    }
}

named! {
    /// Where the bar beside changed lines goes.
    ChangeBar {
        #[default]
        Outside = "outside",
        Left = "left",
        Right = "right",
        None = "none",
    }
}

named! {
    /// What the markup area beside the page shows.
    BalloonMode {
        /// Deletions, formatting and comments in balloons (drawn like `CommentsAndFormatting`
        /// for now: revisions stay inline).
        Revisions = "revisions",
        /// Everything inline, no markup area.
        Inline = "inline",
        #[default]
        CommentsAndFormatting = "commentsAndFormatting",
    }
}

/// Track Changes Options: what markup shows and how revisions are drawn. A per-user preference
/// (saved with the interface settings, not the document).
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MarkupOptions {
    pub comments: bool,
    pub ink: bool,
    pub insertions_deletions: bool,
    pub formatting: bool,
    pub balloons: BalloonMode,
    pub insert_mark: InsertMark,
    /// `None` = by author.
    pub insert_color: Option<Rgb>,
    pub delete_mark: DeleteMark,
    /// `None` = by author.
    pub delete_color: Option<Rgb>,
    pub changed_lines: ChangeBar,
    /// `None` = automatic (dark grey).
    pub changed_lines_color: Option<Rgb>,
    /// Record formatting changes while tracking.
    pub track_formatting: bool,
}

impl Default for MarkupOptions {
    fn default() -> Self {
        MarkupOptions {
            comments: true,
            ink: true,
            insertions_deletions: true,
            formatting: true,
            balloons: BalloonMode::default(),
            insert_mark: InsertMark::default(),
            insert_color: None,
            delete_mark: DeleteMark::default(),
            delete_color: None,
            changed_lines: ChangeBar::default(),
            changed_lines_color: None,
            track_formatting: true,
        }
    }
}

impl MarkupOptions {
    /// Tracked deletions take no room: they are hidden, or insertions and deletions aren't shown.
    pub fn hides_deletions(&self) -> bool {
        !self.insertions_deletions || self.delete_mark == DeleteMark::Hidden
    }
}

/// Colour for revisions by author index.
pub fn revision_color(i: u32) -> Rgb {
    const C: [Rgb; 6] =
        [Rgb(0xB0, 0x1E, 0x8F), Rgb(0x1E, 0x6E, 0xB0), Rgb(0x2E, 0x8B, 0x3E), Rgb(0xC0, 0x5A, 0x10), Rgb(0x70, 0x3C, 0xB0), Rgb(0x0E, 0x7C, 0x86)];
    C.get(i as usize % C.len()).copied().unwrap_or(C[0])
}

fn stroke_of(u: Underline) -> Stroke {
    match u {
        Underline::Dotted | Underline::DottedThick => Stroke::Dotted,
        Underline::Dashed | Underline::DashedThick => Stroke::Dashed,
        Underline::LongDashed | Underline::LongDashedThick => Stroke::LongDashed,
        Underline::DotDash | Underline::DotDashThick => Stroke::DotDash,
        Underline::DotDotDash | Underline::DotDotDashThick => Stroke::DotDotDash,
        Underline::Double => Stroke::Double,
        Underline::Wavy | Underline::WavyThick => Stroke::Wave,
        Underline::WavyDouble => Stroke::DoubleWave,
        Underline::None | Underline::Single | Underline::Words | Underline::Thick => Stroke::Solid,
    }
}

/// `opts` with the comment ranges that run across paragraphs, where comments show and they are not
/// told yet: commented text is shaded across them.
pub fn with_comment_spans<'a>(doc: &Document, opts: &'a DisplayOptions) -> std::borrow::Cow<'a, DisplayOptions> {
    if opts.markup && opts.revisions.comments && !doc.comments.is_empty() && opts.comment_spans.is_empty() {
        std::borrow::Cow::Owned(DisplayOptions { comment_spans: std::sync::Arc::new(comment_spans(doc)), ..opts.clone() })
    } else {
        std::borrow::Cow::Borrowed(opts)
    }
}

/// Draw items for a page.
pub fn page_display(doc: &Document, page: &Page, opts: &DisplayOptions) -> Vec<Draw> {
    let opts = &*with_comment_spans(doc, opts);
    let mut out = Vec::new();
    let ha = if opts.dim_header { 0.45 } else { 1.0 };
    let ba = if opts.dim_body { 0.45 } else { 1.0 };
    placed(doc, &page.header, opts, ha, &mut out);
    placed(doc, &page.footer, opts, ha, &mut out);
    placed(doc, &page.items, opts, ba, &mut out);
    if opts.gridlines {
        for (items, alpha) in [(&page.header, ha), (&page.footer, ha), (&page.items, ba)] {
            crate::gridlines::draw(doc, items, alpha, &mut out);
        }
    }
    out.extend(change_bars(doc, page, opts, ba));
    out
}

/// The automatic colour of the bars beside changed lines.
pub const CHANGE_BAR: Rgb = Rgb(0x50, 0x50, 0x50);

/// Bars in the margin beside body lines with tracked insertions or deletions, or (when shown)
/// tracked formatting changes of their text, paragraph or paragraph mark.
pub fn change_bars(doc: &Document, page: &Page, opts: &DisplayOptions, alpha: f32) -> Vec<Draw> {
    let m = &opts.revisions;
    let mut out = Vec::new();
    if !opts.markup || !(m.insertions_deletions || m.formatting) || m.changed_lines == ChangeBar::None {
        return out;
    }
    // Outside: the left margin, or the outer one of a right-hand page with mirrored margins.
    let right = match m.changed_lines {
        ChangeBar::Right => true,
        ChangeBar::Outside => doc.settings.mirror_margins && page.number % 2 == 1,
        _ => false,
    };
    let bx = if right { page.body.right() + 9.0 } else { page.body.x - 9.0 };
    let color = m.changed_lines_color.unwrap_or(CHANGE_BAR);
    for it in &page.items {
        let Placed::Lines { story, path, para: pl, l0, l1, y, turn, .. } = it else { continue };
        if turn.is_turned() {
            continue;
        }
        let Some(first) = pl.lines.get(*l0) else { continue };
        let (text, fmt) = (m.insertions_deletions, m.formatting);
        let para = doc.para(*story, path);
        let mark_rev = para.is_some_and(|p| (text && (p.mark.ins.is_some() || p.mark.del.is_some())) || (fmt && p.mark.fmt_change.is_some()));
        // A paragraph whose own formatting changed is marked on every line.
        let para_fmt = fmt && para.is_some_and(|p| p.props.fmt_change.is_some());
        for li in *l0..*l1 {
            let Some(line) = pl.lines.get(li) else { continue };
            let changed = para_fmt
                || (line.c0..line.c1)
                    .filter_map(|k| pl.clusters.get(k).and_then(|c| pl.styles.get(c.style as usize)))
                    .any(|st| (text && (st.rc.ins.is_some() || st.rc.del.is_some())) || (fmt && st.rc.fmt.is_some()))
                || (mark_rev && line.end == LineEnd::Para);
            if changed {
                let top = y + (line.top - first.top);
                out.push(Draw::Line { x0: bx, y0: top, x1: bx, y1: top + line.height, width: 0.75, color, stroke: Stroke::Solid, alpha });
            }
        }
    }
    out
}

fn border_stroke(s: BorderStyle) -> Stroke {
    match s {
        BorderStyle::Dotted => Stroke::Dotted,
        BorderStyle::Dashed | BorderStyle::DotDash => Stroke::Dashed,
        BorderStyle::Double => Stroke::Double,
        BorderStyle::Wavy => Stroke::Wave,
        BorderStyle::WavyDouble => Stroke::DoubleWave,
        _ => Stroke::Solid,
    }
}

/// A border line from `(x0, y0)` to `(x1, y1)` (paragraph rules and character borders).
fn rule(pal: &Palette, x0: f32, y0: f32, x1: f32, y1: f32, b: &Border, alpha: f32) -> Draw {
    // (A wave down the page is one across it with its places the other way round.)
    let across = (y0 - y1).abs() < 0.01;
    let wave = if across { zigzag(x0.min(x1), x0.max(x1), y0, b) } else { zigzag(y0.min(y1), y0.max(y1), x0, b) };
    if let Some(mut segs) = wave {
        if !across {
            for seg in &mut segs {
                if let PathSeg::Move(x, y) | PathSeg::Line(x, y) = seg {
                    std::mem::swap(x, y);
                }
            }
        }
        return Draw::Path {
            segs,
            fill: None,
            fill_alpha: alpha,
            gradient: None,
            stroke: Some(pal.opt(b.color.as_ref()).unwrap_or(Rgb::BLACK)),
            stroke_width: HAIRLINE,
            pen: Box::new(crate::pen::Pen { alpha, join: kurbo::Join::Miter, ..Default::default() }),
        };
    }
    Draw::Line {
        x0,
        y0,
        x1,
        y1,
        width: if b.style == BorderStyle::Thick { b.width.max(1.5) } else { b.width.max(0.25) },
        color: pal.opt(b.color.as_ref()).unwrap_or(Rgb::BLACK),
        stroke: border_stroke(b.style),
        alpha,
    }
}

/// The width of a fine line, whatever the border's own: a dot of a printer with 600 of them an inch.
const HAIRLINE: f32 = 0.12;

/// The lines of a wavy border across the page, from `x0` to `x1` about `y`: a fine line at 45° up and
/// down, four border widths high, or two of them below each other, three widths each. `None` for any
/// other border.
fn zigzag(x0: f32, x1: f32, y: f32, b: &Border) -> Option<Vec<PathSeg>> {
    let lines = match b.style {
        BorderStyle::Wavy => 1,
        BorderStyle::WavyDouble => 2,
        _ => return None,
    };
    let height = crate::wave_height(b) / lines as f32;
    let steps = ((x1 - x0) / height).clamp(0.0, 20_000.0) as usize;
    let mut segs = Vec::with_capacity((steps + 2) * lines);
    for line in 0..lines {
        let top = y + height * (line as f32 - lines as f32 / 2.0);
        let bottom = top + height;
        segs.push(PathSeg::Move(x0, (top + bottom) / 2.0));
        // Half a stroke down, then whole ones.
        for step in 0..=steps {
            let (x, to) = (x0 + height * (step as f32 + 0.5), if step % 2 == 0 { bottom } else { top });
            if x > x1 {
                segs.push(PathSeg::Line(x1, if step % 2 == 0 { to - (x - x1) } else { to + (x - x1) }));
                break;
            }
            segs.push(PathSeg::Line(x, to));
        }
    }
    Some(segs)
}

/// Closed box around one line segment of a character-border group, widened by `space`.
// Note: border drawn outside text advance, reserve width in line breaking if overlap shows.
fn char_box(pal: &Palette, b: &Border, x0: f32, x1: f32, top: f32, bottom: f32, alpha: f32, out: &mut Vec<Draw>) {
    let (l, r) = (x0 - b.space, x1 + b.space);
    if crate::borders::several(b) && b.style != BorderStyle::Double {
        use crate::borders::{Edge, extent, rules};
        let half = extent(b) / 2.0;
        for (edge, at, along) in [
            (Edge::Top, top, (l - half, r + half)),
            (Edge::Bottom, bottom, (l - half, r + half)),
            (Edge::Left, l, (top - half, bottom + half)),
            (Edge::Right, r, (top - half, bottom + half)),
        ] {
            for line in rules(edge, at - half, along, (Some(b), Some(b)), b) {
                if let Placed::Rule { x0, y0, x1, y1, border } = line {
                    out.push(rule(pal, x0, y0, x1, y1, &border, alpha));
                }
            }
        }
        return;
    }
    out.push(rule(pal, l, top, r, top, b, alpha));
    out.push(rule(pal, l, bottom, r, bottom, b, alpha));
    // The vertical lines close the corners.
    let half = crate::borders::half(Some(b));
    out.push(rule(pal, l, top - half, l, bottom + half, b, alpha));
    out.push(rule(pal, r, top - half, r, bottom + half, b, alpha));
}

/// The draws of placed items in order.
fn placed(doc: &Document, items: &[Placed], opts: &DisplayOptions, alpha: f32, out: &mut Vec<Draw>) {
    for one in together(items) {
        one.draw(doc, opts, alpha, out);
    }
}

/// A placed item with the ones that are drawn with it: art text with the lines it bends, a box
/// that cuts off its text or a group drawn as ink with what is in them. Any other item is alone.
pub struct Together<'a> {
    pub items: &'a [Placed],
    /// The shading under each of `items`, for automatic text colour; not told for the items in a
    /// box or a group, which have their own ([`together`]).
    backgrounds: Vec<Option<Rgb>>,
}

/// `items` as they are drawn, in order. Every output goes through here, so that an item is drawn
/// the same whether the page is drawn at once or, as in a PDF with its tags, piece by piece.
pub fn together(items: &[Placed]) -> impl Iterator<Item = Together<'_>> {
    // Shading drawn so far (cell and paragraph shading come before their text): what automatic
    // text colour is drawn on.
    let mut fills: Vec<(Rect, Rgb)> = Vec::new();
    let background = |fills: &[(Rect, Rgb)], it: &Placed| match it {
        Placed::Lines { para, l0, x, y, turn, .. } => {
            // Just inside the start of its first line (a turned paragraph's frame corner).
            let at = if turn.is_turned() {
                kition_doc_geom::Point { x: *x, y: *y }
            } else {
                kition_doc_geom::Point { x: *x + 0.5, y: *y + para.lines.get(*l0).map_or(0.0, |line| line.height / 2.0) }
            };
            fills.iter().rev().find(|(rect, _)| rect.contains(at)).map(|(_, color)| *color)
        }
        _ => None,
    };
    let mut i = 0usize;
    std::iter::from_fn(move || {
        let it = items.get(i)?;
        if let Placed::Fill { rect, color } = it {
            fills.push((*rect, *color));
        }
        let end = (i + 1).saturating_add(it.inside()).min(items.len());
        let items = items.get(i..end)?;
        i = end;
        let backgrounds = match it {
            Placed::Flat { .. } | Placed::Spun { .. } | Placed::Clip { .. } => Vec::new(),
            _ => items.iter().map(|it| background(&fills, it)).collect(),
        };
        Some(Together { items, backgrounds })
    })
}

impl Together<'_> {
    /// Its draws, added to `out`.
    pub fn draw(&self, doc: &Document, opts: &DisplayOptions, alpha: f32, out: &mut Vec<Draw>) {
        let Some((it, inside)) = self.items.split_first() else { return };
        match it {
            Placed::Warp { rect, warp, spin, lines, .. } => {
                let mut flat = Vec::new();
                let opts = DisplayOptions { letters: LetterLook::Bent, ..opts.clone() };
                for (it, background) in inside.iter().zip(self.backgrounds.iter().skip(1)) {
                    item(doc, it, &opts, alpha, *background, &mut flat);
                }
                let adjust: Vec<(String, f64)> = match warp {
                    Geom::Preset { adjust, .. } => adjust.iter().map(|(k, v)| (k.clone(), *v)).collect(),
                    Geom::Custom { .. } => Vec::new(),
                };
                // Plain art text is as wide as its longest line, the sides of its letters with it.
                let preset = warp.preset_name().unwrap_or("");
                let across = (preset == "textPlain")
                    .then_some(inside)
                    .and_then(|inside| inside.iter().filter_map(line_ends).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))));
                let room = Room { across, lines: *lines && preset == "textPlain" };
                spun(*spin, *rect, warp_draws(&flat, *rect, preset, &adjust, room), out);
            }
            Placed::Flat { .. } => {
                let mut drawn = Vec::new();
                placed(doc, inside, opts, alpha, &mut drawn);
                out.extend(inked(drawn));
            }
            Placed::Spun { rect, spin, .. } => {
                let mut drawn = Vec::new();
                placed(doc, inside, opts, alpha, &mut drawn);
                spun(*spin, *rect, drawn, out);
            }
            Placed::Clip { rect, .. } => {
                let mut drawn = Vec::new();
                placed(doc, inside, opts, alpha, &mut drawn);
                out.push(Draw::Clipped { rect: *rect, items: drawn });
            }
            _ => item(doc, it, opts, alpha, self.backgrounds.first().copied().flatten(), out),
        }
    }

    /// The text of the lines art text bends, where it was laid out before it was bent and turned
    /// with it, drawn so that nothing of it is seen: what is found and copied in a file whose
    /// letters are outlines. Each line's item with its draws.
    pub fn unseen_text(&self, doc: &Document, opts: &DisplayOptions) -> Vec<(&Placed, Vec<Draw>)> {
        let Some((Placed::Warp { rect, spin, .. }, lines)) = self.items.split_first() else { return Vec::new() };
        let opts = DisplayOptions { letters: LetterLook::Bent, ..opts.clone() };
        let unseen = |it: &Placed| {
            let (mut drawn, mut out) = (Vec::new(), Vec::new());
            item(doc, it, &opts, 0.0, None, &mut drawn);
            spun(*spin, *rect, glyphs_only(drawn), &mut out);
            out
        };
        lines.iter().map(|it| (it, unseen(it))).collect()
    }
}

/// The glyph runs of `draws`, turned as they are.
fn glyphs_only(draws: Vec<Draw>) -> Vec<Draw> {
    draws
        .into_iter()
        .filter_map(|d| match d {
            Draw::Glyphs { .. } => Some(d),
            Draw::Turned { x, y, turn, items } => Some(Draw::Turned { x, y, turn, items: glyphs_only(items) }),
            Draw::Rotated { cx, cy, spin, items } => Some(Draw::Rotated { cx, cy, spin, items: glyphs_only(items) }),
            _ => None,
        })
        .collect()
}

/// Where the text of the lines `it` places starts and ends across the page.
fn line_ends(it: &Placed) -> Option<(f64, f64)> {
    let Placed::Lines { para, l0, l1, x, .. } = it else { return None };
    let lines = para.lines.get(*l0..*l1)?.iter().filter(|line| line.c1 > line.c0);
    lines
        .map(|line| (line.xs.first().copied().unwrap_or(line.left), line.end_x()))
        .map(|(start, end)| (f64::from(*x + start.min(end)), f64::from(*x + start.max(end))))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// What of its text besides the letters' ink art text stretches over its box.
#[derive(Clone, Copy, Default)]
struct Room {
    /// Where its lines start and end: their letters keep the space at their sides.
    across: Option<(f64, f64)>,
    /// The room its lines have above and below their letters.
    lines: bool,
}

/// How much of the room between its letters and its font's ascender a line of art text keeps.
const ROOM_ABOVE: f64 = 0.25;

/// The top and bottom of the lines of `flat` whose letters are in `ink`.
fn line_room(flat: &[Draw], ink: kurbo::Rect) -> (f64, f64) {
    let (mut top, mut bottom) = (ink.y0, ink.y1);
    for draw in flat {
        let Draw::Glyphs { face, size, glyphs, .. } = draw else { continue };
        let (up, down) = kition_doc_fonts::word::design_metrics(face.get());
        let k = f64::from(*size) / face.upem.max(1.0);
        for (_, _, y) in glyphs.iter().filter(|(_, _, y)| y.is_finite()) {
            top = top.min(f64::from(*y) - up * k);
            bottom = bottom.max(f64::from(*y) + down * k);
        }
    }
    (ink.y0 - (ink.y0 - top) * ROOM_ABOVE, bottom)
}

/// Art text (KitDrawing 1.3 DR26): the glyphs of `flat` (a text box's text as laid out) as
/// outlines filling `rect` with the `room` they keep, bent by `preset` at its `adjust` values with the
/// warp geometry Kition's kits share. Underlines, highlights and other marks are left out.
fn warp_draws(flat: &[Draw], rect: Rect, preset: &str, adjust: &[(String, f64)], room: Room) -> Vec<Draw> {
    // Each run's letters with how they are painted: filled in the text's colour, or (letters with
    // a look of their own, already drawn as paths) as they are.
    let runs: Vec<(Draw, Vec<BezPath>)> = flat
        .iter()
        .filter_map(|d| match d {
            Draw::Path { segs, .. } => Some((d.clone(), vec![bez_path(segs)])),
            Draw::Glyphs { alpha, .. } if *alpha <= 0.0 => None,
            Draw::Glyphs { color, alpha, .. } => Some((filled(Vec::new(), *color, *alpha), glyph_outlines(d)?.1)),
            _ => None,
        })
        .collect();
    let ink = runs.iter().flat_map(|(_, ps)| ps).map(kurbo::Shape::bounding_box).reduce(|a, b| a.union(b));
    let Some(mut ink) = ink.filter(|b| b.width() > 0.0 && b.height() > 0.0) else { return Vec::new() };
    if let Some((from, to)) = room.across.filter(|(from, to)| to > from) {
        (ink.x0, ink.x1) = (from, to);
    }
    if room.lines {
        (ink.y0, ink.y1) = line_room(flat, ink);
    }
    let (w, h) = (f64::from(rect.w).max(1.0), f64::from(rect.h).max(1.0));
    // The ink fills the box, then bends with it.
    let fit = kurbo::Affine::scale_non_uniform(w / ink.width(), h / ink.height()) * kurbo::Affine::translate(-ink.origin().to_vec2());
    let back = kurbo::Affine::translate((f64::from(rect.x), f64::from(rect.y)));
    runs.into_iter()
        .filter(|(_, ps)| !ps.is_empty())
        .map(|(mut drawn, paths)| {
            if let Draw::Path { segs, gradient, .. } = &mut drawn {
                segs.clear();
                for p in paths {
                    // A bent path comes back flattened; the plain warp keeps the letters' curves.
                    path_segs(&(back * kition_office_core::warp::warp_path_adj(preset, adjust, w, h, &(fit * &p))), segs);
                }
                // A gradient runs across the shape the letters fill.
                if let Some(g) = gradient {
                    *g = std::sync::Arc::new(PathGradient { gradient: g.gradient.clone(), rect });
                }
            }
            drawn
        })
        .collect()
}

/// A path filled in one colour.
pub(crate) fn filled(segs: Vec<PathSeg>, color: Rgb, alpha: f32) -> Draw {
    Draw::Path { segs, fill: Some(color), fill_alpha: alpha, gradient: None, stroke: None, stroke_width: 0.0, pen: Box::default() }
}

/// [`PathSeg`]s as a path.
fn bez_path(segs: &[PathSeg]) -> BezPath {
    let mut p = BezPath::new();
    let pt = |x: f32, y: f32| kurbo::Point::new(f64::from(x), f64::from(y));
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => p.move_to(pt(x, y)),
            PathSeg::Line(x, y) => p.line_to(pt(x, y)),
            PathSeg::Cubic(a, b, c, d, x, y) => p.curve_to(pt(a, b), pt(c, d), pt(x, y)),
            PathSeg::Close => p.close_path(),
        }
    }
    p
}

/// The outlines of a glyph run's glyphs where they are placed, in page points, with its colour.
/// `None` for a draw that isn't glyphs.
pub(crate) fn glyph_outlines(d: &Draw) -> Option<(Rgb, Vec<BezPath>)> {
    let Draw::Glyphs { face, size, horizontal_scale, glyphs, color, synth_italic, .. } = d else { return None };
    let db = kition_doc_fonts::FontDb::global();
    let k = f64::from(*size) / face.upem.max(1.0);
    let stretch = kurbo::Affine::scale_non_uniform(f64::from(glyph_width_scale(*horizontal_scale)), 1.0);
    let skew = if *synth_italic { kurbo::Affine::new([1.0, 0.0, -0.21, 1.0, 0.0, 0.0]) } else { kurbo::Affine::IDENTITY };
    let paths = glyphs
        .iter()
        .filter(|(_, x, y)| x.is_finite() && y.is_finite())
        .filter_map(|&(gid, x, y)| {
            let o = db.outline(face, gid);
            (!o.elements().is_empty())
                .then(|| kurbo::Affine::translate((f64::from(x), f64::from(y))) * stretch * skew * kurbo::Affine::scale(k) * &*o)
        })
        .collect();
    Some((*color, paths))
}

/// Glyph runs as filled outlines: ink that is not text (a placeholder's prompt).
fn outlined(draws: Vec<Draw>) -> Vec<Draw> {
    draws
        .iter()
        .filter_map(|d| match d {
            // Unseen letters are not ink.
            Draw::Glyphs { alpha, .. } if *alpha > 0.0 => glyph_outlines(d).map(|(color, paths)| (color, *alpha, paths)),
            _ => None,
        })
        .filter(|(_, _, paths)| !paths.is_empty())
        .map(|(color, alpha, paths)| {
            let mut segs = Vec::new();
            for p in paths {
                path_segs(&p, &mut segs);
            }
            filled(segs, color, alpha)
        })
        .collect()
}

/// `draws` with their glyph runs as filled outlines, at any depth: ink that is not text (a
/// group printed as a picture). Everything else stays as it is.
fn inked(draws: Vec<Draw>) -> Vec<Draw> {
    draws
        .into_iter()
        .filter_map(|d| match d {
            Draw::Glyphs { .. } => outlined(vec![d]).pop(),
            Draw::Turned { x, y, turn, items } => Some(Draw::Turned { x, y, turn, items: inked(items) }),
            Draw::Rotated { cx, cy, spin, items } => Some(Draw::Rotated { cx, cy, spin, items: inked(items) }),
            Draw::Clipped { rect, items } => Some(Draw::Clipped { rect, items: inked(items) }),
            Draw::Seen { pieces, items } => Some(Draw::Seen { pieces, items: inked(items) }),
            Draw::Figure { alt, kind, draws } => Some(Draw::Figure { alt, kind, draws: inked(draws) }),
            d => Some(d),
        })
        .collect()
}

/// A path's elements as [`PathSeg`]s, quadratic curves raised to cubics.
pub(crate) fn path_segs(path: &BezPath, segs: &mut Vec<PathSeg>) {
    let mut last = kurbo::Point::ZERO;
    let f = |q: kurbo::Point| (q.x as f32, q.y as f32);
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(a) => {
                segs.push(PathSeg::Move(f(a).0, f(a).1));
                last = a;
            }
            kurbo::PathEl::LineTo(a) => {
                segs.push(PathSeg::Line(f(a).0, f(a).1));
                last = a;
            }
            kurbo::PathEl::QuadTo(c, a) => {
                let (c1, c2) = (f(last + (c - last) * (2.0 / 3.0)), f(a + (c - a) * (2.0 / 3.0)));
                segs.push(PathSeg::Cubic(c1.0, c1.1, c2.0, c2.1, f(a).0, f(a).1));
                last = a;
            }
            kurbo::PathEl::CurveTo(c1, c2, a) => {
                segs.push(PathSeg::Cubic(f(c1).0, f(c1).1, f(c2).0, f(c2).1, f(a).0, f(a).1));
                last = a;
            }
            kurbo::PathEl::ClosePath => segs.push(PathSeg::Close),
        }
    }
}

/// The box of the text around cluster `k` that has its look and size, on its line: at `x`, with
/// its baseline at `base`. Spaces at the end of the line are not in it.
fn look_area(pl: &ParaLayout, line: &crate::para::Line, k: usize, x: f32, base: f32) -> Rect {
    let style = |k: usize| pl.clusters.get(k).and_then(|c| pl.styles.get(usize::from(c.style)));
    let Some(st) = style(k).filter(|st| st.rc.look.is_some()) else { return Rect::default() };
    let same = |k: usize| style(k).is_some_and(|o| o.size == st.size && o.shift == st.shift && o.rc.look == st.rc.look);
    let start = (line.c0..k).rev().take_while(|k| same(*k)).last().unwrap_or(k);
    let mut end = (k..line.c1).take_while(|k| same(*k)).last().map_or(k, |k| k + 1);
    while end == line.c1 && end > k + 1 && pl.clusters.get(end - 1).is_some_and(|c| c.kind != ClKind::Text) {
        end -= 1;
    }
    let (x0, x1) = line.spans(start, end).iter().fold((f32::MAX, f32::MIN), |(a, b), s| (a.min(s.0), b.max(s.1)));
    let base = base - st.shift - st.row_shift;
    Rect::new(x + x0, base - st.ascent, (x1 - x0).max(0.0), st.ascent + st.descent)
}

/// `background`: the shading under a paragraph's lines, for their automatic text colour.
fn item(doc: &Document, it: &Placed, opts: &DisplayOptions, alpha: f32, background: Option<Rgb>, out: &mut Vec<Draw>) {
    match it {
        Placed::Fill { rect, color } => out.push(Draw::Fill { rect: *rect, color: *color, alpha }),
        Placed::Rule { x0, y0, x1, y1, border } => out.push(rule(&doc.palette(), *x0, *y0, *x1, *y1, border, alpha)),
        Placed::Image { rect, media, crop, spin, adjust, geometry, stroke, effects, .. } => {
            spun(*spin, *rect, picture_draw(doc, *rect, media, crop, adjust, geometry, stroke, effects, alpha), out)
        }
        Placed::Shape { rect, kind, geometry, fill, stroke, effects, ink, spin } => {
            let mut items = Vec::new();
            let look = Look { kind: *kind, geometry, fill, stroke, effects: &effects_in(effects, *spin), ink };
            shape_draws(&doc.palette(), *rect, &look, opts, &mut items);
            spun(*spin, *rect, items, out)
        }
        Placed::Graphic { rect, graphic, spin, .. } => spun(*spin, *rect, graphic_draws(doc, graphic, *rect, alpha, opts.placeholders), out),
        // Drawn with the items they hold ([`Together::draw`]).
        Placed::Cell { .. }
        | Placed::Object { .. }
        | Placed::Warp { .. }
        | Placed::Flat { .. }
        | Placed::Spun { .. }
        | Placed::Clip { .. }
        | Placed::Whole { .. } => {}
        Placed::Lines { story, path, para, l0, l1, x, y, turn } if turn.is_turned() => {
            let mut items = Vec::new();
            let upright = *turn == TextDirection::Down && para.upright != crate::para::Upright::None;
            let opts = &if upright { DisplayOptions { letters: LetterLook::Turned, ..opts.clone() } } else { opts.clone() };
            lines(doc, *story, path, para, *l0, *l1, 0.0, 0.0, opts, alpha, background, &mut items);
            // Link areas are axis-aligned page rectangles: turned text gets none.
            for d in &mut items {
                if let Draw::Glyphs { link, .. } = d {
                    *link = None;
                }
            }
            if upright {
                items = upright_east_asian(items);
            }
            out.push(Draw::Turned { x: *x, y: *y, turn: *turn, items });
        }
        Placed::Lines { story, path, para, l0, l1, x, y, .. } => lines(doc, *story, path, para, *l0, *l1, *x, *y, opts, alpha, background, out),
    }
}

/// The face that draws `c` in text set in `st`: its own, or the one that stands in for it there.
fn face_with(st: &crate::para::StyleRun, c: char) -> FaceRef {
    kition_doc_fonts::face_runs(c.encode_utf8(&mut [0; 4]), st.face, st.rc.bold, st.rc.italic).first().and_then(|(_, face)| *face).unwrap_or(st.face)
}

/// A drop cap as it is drawn: its clusters (the line's first ones), its box in the paragraph (its
/// text's height, within the lines it spans) and how far its baseline is below its line's.
struct DropCap {
    clusters: usize,
    area: Rect,
    baseline: f32,
}

fn drop_cap(pl: &ParaLayout, line: &crate::para::Line) -> Option<DropCap> {
    let (clusters, ..) = pl.drop_cap?;
    let place = pl.drop_cap_place;
    let style = pl.styles.get(pl.clusters.get(line.c0)?.style as usize)?;
    let x = line.cl_left(line.c0)? - place.left;
    let baseline = line.baseline + place.baseline;
    let top = (baseline - style.shift - style.ascent).max(line.baseline + place.top);
    let bottom = (baseline - style.shift + style.descent).min(line.baseline + place.bottom);
    Some(DropCap { clusters, area: Rect::new(x, top, pl.drop_cap_w, (bottom - top).max(0.0)), baseline: place.baseline })
}

fn lines(
    doc: &Document,
    story: StoryRef,
    path: &Path,
    pl: &ParaLayout,
    l0: usize,
    l1: usize,
    x: f32,
    y: f32,
    opts: &DisplayOptions,
    alpha: f32,
    background: Option<Rgb>,
    out: &mut Vec<Draw>,
) {
    let Some(first) = pl.lines.get(l0) else { return };
    let pal = doc.palette();
    let para = doc.para(story, path);
    for li in l0..l1 {
        let Some(line) = pl.lines.get(li) else { continue };
        let top = y + (line.top - first.top);
        let base = top + (line.baseline - line.top);
        let bottom = top + line.height;
        // Commented text gets a soft shade (comment anchors are object markers), across every
        // paragraph a range runs over.
        if opts.markup
            && opts.revisions.comments
            && let Some(p) = para
        {
            // The ranges this paragraph starts inside of.
            let mut active: Vec<u32> =
                opts.comment_spans.iter().filter(|(_, st, a, b)| *st == story && a < path && path <= b).map(|(id, ..)| *id).collect();
            let mut open: Option<usize> = if active.is_empty() { None } else { Some(0) };
            let mut ranges = Vec::new();
            for off in p.object_offsets() {
                match p.object_at(off) {
                    Some(InlineObject::CommentStart { id }) if !active.contains(id) => {
                        if active.is_empty() {
                            open = Some(off);
                        }
                        active.push(*id);
                    }
                    Some(InlineObject::CommentEnd { id }) => match active.iter().position(|a| a == id) {
                        Some(i) => {
                            active.remove(i);
                            if active.is_empty() {
                                ranges.push((open.take().unwrap_or(0), off));
                            }
                        }
                        // An end whose start is nowhere before it: from the paragraph's start.
                        None => ranges.push((0, off)),
                    },
                    _ => {}
                }
            }
            if !active.is_empty() {
                ranges.push((open.unwrap_or(0), p.len()));
            }
            for (a, b) in ranges {
                if b <= line.start || a >= line.stop {
                    continue;
                }
                for (x0, x1) in pl.x_spans(li, a.max(line.start), b.min(line.stop)) {
                    if x1 > x0 {
                        out.push(Draw::Fill { rect: Rect::new(x + x0, top, x1 - x0, line.height), color: Rgb(0xEF, 0xE3, 0xF7), alpha });
                    }
                }
            }
        }
        // A drop cap takes no room on its line: its marks go where the letter hangs.
        let cap = if li == 0 { drop_cap(pl, line) } else { None };
        // Backgrounds first: highlight and character shading; character borders group equal adjacent borders.
        let mut open: Option<(Border, f32, f32, f32, f32)> = None;
        for k in line.c0..line.c1 {
            let (Some(c), Some(cx), Some(nx)) = (pl.clusters.get(k), line.cl_left(k), line.cl_right(k)) else { continue };
            let Some(st) = pl.styles.get(c.style as usize) else { continue };
            if c.kind == ClKind::Marker {
                continue;
            }
            let hung = cap.as_ref().filter(|cap| k < cap.clusters);
            if hung.is_some() && k > line.c0 {
                continue;
            }
            let (cx, nx) = hung.map_or((cx, nx), |cap| (cap.area.x, cap.area.right()));
            let band = hung.map(|cap| cap.area).or_else(|| crate::two_lines::cluster_box(pl, line, k));
            let band_top = band.map_or(top, |rect| top + rect.y - line.top);
            let band_bottom = band.map_or(bottom, |rect| band_top + rect.h);
            if let Some(h) = st.rc.highlight.or_else(|| pal.opt(st.rc.shading.as_ref())) {
                // A highlight ends where the line's text does: room a line grid or line spacing
                // adds below the text stays clear.
                let fill_bottom = if band.is_some() || line.descent <= 0.0 { band_bottom } else { band_bottom.min(base + line.descent) };
                let rect = Rect::new(x + cx, band_top, (nx - cx).max(0.0), (fill_bottom - band_top).max(0.0));
                out.push(Draw::Fill { rect, color: h, alpha });
            }
            let b = st.rc.border.clone();
            if let Some((ob, x0, x1, y0, y1)) = open.as_mut()
                && Some(&*ob) == b.as_ref()
                && (*y0 - band_top).abs() < 0.01
                && (*y1 - band_bottom).abs() < 0.01
            {
                // Right-to-left text grows leftwards.
                *x0 = x0.min(x + cx);
                *x1 = x1.max(x + nx);
                continue;
            }
            if let Some((ob, x0, x1, y0, y1)) = open.take() {
                char_box(&pal, &ob, x0, x1, y0, y1, alpha, out);
            }
            open = b.map(|b| (b, x + cx, x + nx, band_top, band_bottom));
        }
        if let Some((ob, x0, x1, y0, y1)) = open {
            char_box(&pal, &ob, x0, x1, y0, y1, alpha, out);
        }
        // Label.
        // Label: each run in the face that shaped it.
        if li == 0
            && let Some(lab) = &pl.label
        {
            let gx = x + lab.x;
            for run in &lab.runs {
                let (Some(st), Some(glyphs)) = (pl.styles.get(run.style as usize), lab.glyphs.get(run.glyphs.clone())) else { continue };
                out.push(Draw::Glyphs {
                    face: st.face,
                    size: st.size,
                    horizontal_scale: st.width_scale,
                    glyphs: glyphs.iter().map(|g| (g.gid, gx + g.dx, base - st.shift - st.row_shift - g.dy)).collect(),
                    color: text_color(&pal, &st.rc.color, pal.opt(st.rc.shading.as_ref()).or(st.rc.highlight).or(background)),
                    alpha: alpha * opacity(&st.rc.color),
                    synth_bold: st.synth_bold,
                    synth_italic: st.synth_italic,
                    text: lab
                        .text
                        .get(run.text.clone())
                        .unwrap_or("")
                        .chars()
                        .map(|c| kition_doc_fonts::word::symbol_font_char(&st.rc.font, c).unwrap_or(c))
                        .collect(),
                    link: None,
                    ranges: Vec::new(),
                });
            }
        }
        // Hyphen at a hyphenated line end.
        if let Some((si, gid, adv)) = line.hyphen
            && let Some(st) = pl.styles.get(si as usize)
        {
            let hx = x + line.hyphen_x(adv);
            out.push(Draw::Glyphs {
                face: st.face,
                size: st.size,
                horizontal_scale: st.width_scale,
                glyphs: vec![(gid, hx, base - st.shift - st.row_shift)],
                color: text_color(&pal, &st.rc.color, pal.opt(st.rc.shading.as_ref()).or(st.rc.highlight).or(background)),
                alpha: alpha * opacity(&st.rc.color),
                synth_bold: st.synth_bold,
                synth_italic: st.synth_italic,
                text: "-".into(),
                link: None,
                ranges: Vec::new(),
            });
        }
        // The brackets around two lines in one.
        for (style, c, gid, left) in crate::two_lines::brackets(pl, line) {
            let Some(st) = pl.styles.get(style as usize) else { continue };
            out.push(Draw::Glyphs {
                face: st.face,
                size: st.size,
                horizontal_scale: st.width_scale,
                glyphs: vec![(gid, x + left, base - st.shift)],
                color: text_color(&pal, &st.rc.color, pal.opt(st.rc.shading.as_ref()).or(st.rc.highlight).or(background)),
                alpha: alpha * opacity(&st.rc.color),
                synth_bold: st.synth_bold,
                synth_italic: st.synth_italic,
                text: c.into(),
                link: None,
                ranges: Vec::new(),
            });
        }
        // What is behind the letters: under all of them, over their shading.
        let (letters_at, mut behind) = (out.len(), Vec::new());
        // Glyph runs grouped by style.
        let mut k = line.c0;
        while k < line.c1 {
            let Some(c) = pl.clusters.get(k) else { break };
            let si = c.style;
            let Some(st) = pl.styles.get(si as usize) else {
                k += 1;
                continue;
            };
            let mut glyphs = Vec::new();
            let mut text = String::new();
            let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
            // The middles of the characters with an emphasis mark.
            let mut marked: Vec<(f32, f32)> = Vec::new();
            let run_start = k;
            // An equation's underline and strikethrough follow its own text, apart from the text beside it.
            let lined = st.rc.underline != Underline::None || st.rc.strike || st.rc.double_strike;
            let formula = |k: usize| match pl.clusters.get(k)?.kind {
                ClKind::Object(oi) if lined => pl.maths.iter().find(|(m, _)| *m == oi).map(|(_, ml)| ml),
                _ => None,
            };
            // Clusters set across the line are a run of their own.
            let set_across = pl.across.iter().find(|r| r.start == run_start);
            while k < line.c1 {
                let Some(c) = pl.clusters.get(k) else { break };
                if c.style != si || set_across.is_some_and(|r| k >= r.end) || k > run_start && pl.across.iter().any(|r| r.start == k) {
                    break;
                }
                if k > run_start && (formula(k).is_some() || formula(run_start).is_some()) {
                    break;
                }
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                if matches!(c.kind, ClKind::Text | ClKind::Space) {
                    let a = text.len();
                    // An object's cluster (a field, a note number) stands for the text it shows.
                    let mut shown = None;
                    if let Ok(i) = pl.shown.binary_search_by_key(&k, |(i, _, _)| *i)
                        && let Some((_, s, r)) = pl.shown.get(i)
                    {
                        text.push_str(s);
                        shown = Some(r);
                    } else if let Some(p) = para {
                        text.push_str(p.text.get(c.start..c.end).unwrap_or(""));
                    }
                    let b = text.len();
                    let cg = pl.glyphs.get(c.g0 as usize..c.g1 as usize).unwrap_or(&[]);
                    if st.rc.emphasis.is_some() && c.kind == ClKind::Text {
                        // A field's result is one cluster of many characters.
                        let many = shown.is_some() && cg.len() > 1;
                        let advance =
                            |g: &crate::para::Glyph| st.face.advance(g.gid) as f32 * st.size / st.face.upem.max(1.0) as f32 * st.width_scale;
                        let middles =
                            cg.iter().take(if many { cg.len() } else { 1 }).map(|g| if many { g.dx + advance(g) / 2.0 } else { c.adv / 2.0 });
                        marked.extend(middles.map(|middle| (cx + middle, base - st.shift - st.row_shift)));
                    }
                    if let Some(shown) = shown
                        && cg.len() > 1
                    {
                        // A whole field result is one cluster of many glyphs: each glyph gets the
                        // text it was shaped from (a ligature its letters), not the whole text as
                        // one ligature. Without that, a character each (the last takes any remainder).
                        let bounds: Vec<usize> = text.get(a..b).unwrap_or("").char_indices().map(|(i, _)| a + i).collect();
                        let known = shown.len() == cg.len();
                        for (n, g) in cg.iter().enumerate() {
                            let r = match shown.get(n).filter(|_| known) {
                                Some(r) => (a + r.start).min(b)..(a + r.end).min(b),
                                None => {
                                    let from = bounds.get(n).or(bounds.last()).copied().unwrap_or(a);
                                    let to = if n + 1 == cg.len() { b } else { bounds.get(n + 1).copied().unwrap_or(b) };
                                    from..to
                                }
                            };
                            glyphs.push((g.gid, cx + g.dx, base - st.shift - st.row_shift - g.dy));
                            ranges.push(r.start..r.end.max(r.start));
                        }
                        k += 1;
                        continue;
                    }
                    if cg.is_empty() {
                        // No glyph of its own (the second letter of a ligature such as لا): its
                        // text belongs to the glyphs before it.
                        let from = ranges.last().map(|r| r.start);
                        for r in ranges.iter_mut().rev().take_while(|r| Some(r.start) == from) {
                            r.end = b;
                        }
                    }
                    for g in cg {
                        glyphs.push((g.gid, cx + g.dx, base - st.shift - st.row_shift - g.dy));
                        ranges.push(a..b);
                    }
                }
                k += 1;
            }
            let run_end = k;
            let rc = &st.rc;
            let m = &opts.revisions;
            // Without markup a deletion is never drawn as ordinary text, even in a layout that
            // kept it; nor when deletions are hidden.
            if rc.del.is_some() && (!opts.markup || m.hides_deletions()) {
                continue;
            }
            let shown = opts.markup && m.insertions_deletions;
            let del = rc.del.filter(|_| shown);
            let ins = rc.ins.filter(|_| shown && del.is_none());
            let author = |r: u32| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0));
            let color = match (ins, del) {
                (Some(r), _) => m.insert_color.unwrap_or_else(|| author(r)),
                (None, Some(r)) => m.delete_color.unwrap_or_else(|| author(r)),
                _ => text_color(&pal, &rc.color, pal.opt(rc.shading.as_ref()).or(rc.highlight).or(background)),
            };
            // Its letters are as see-through as its colour; an author's colour covers.
            let ink = if ins.is_none() && del.is_none() { alpha * opacity(&rc.color) } else { alpha };
            let ins_mark = ins.map(|_| m.insert_mark);
            let del_mark = del.map(|_| m.delete_mark);
            if del_mark == Some(DeleteMark::Caret) {
                // A caret where the text was, instead of the text.
                if let Some(cx) = line.cl_left(run_start).map(|c| x + c) {
                    let h = st.size * 0.3;
                    let w = (st.size / 18.0).max(0.6);
                    out.push(Draw::Line {
                        x0: cx - h * 0.6,
                        y0: base + 1.0,
                        x1: cx,
                        y1: base + 1.0 - h,
                        width: w,
                        color,
                        stroke: Stroke::Solid,
                        alpha,
                    });
                    out.push(Draw::Line {
                        x0: cx,
                        y0: base + 1.0 - h,
                        x1: cx + h * 0.6,
                        y1: base + 1.0,
                        width: w,
                        color,
                        stroke: Stroke::Solid,
                        alpha,
                    });
                }
                continue;
            }
            if del_mark == Some(DeleteMark::Hash) {
                // Each deleted character shows as #.
                let gid = st.face.glyph_for('#');
                for g in &mut glyphs {
                    g.0 = gid;
                }
            }
            if !glyphs.is_empty() {
                let run = Draw::Glyphs {
                    face: st.face,
                    size: st.size,
                    horizontal_scale: st.width_scale,
                    glyphs,
                    color,
                    alpha: ink,
                    synth_bold: st.synth_bold || ins_mark == Some(InsertMark::Bold),
                    synth_italic: st.synth_italic || ins_mark == Some(InsertMark::Italic),
                    text,
                    link: rc.link.clone(),
                    ranges,
                };
                let letters = Letters {
                    run,
                    color,
                    alpha: ink,
                    look: rc.look.as_deref().filter(|_| ins.is_none() && del.is_none()),
                    outline: rc.text_outline,
                    ink: rc.text_blur,
                    turned: opts.letters == LetterLook::Turned || set_across.is_some(),
                    area: look_area(pl, line, run_start, x, base),
                    baseline: base - st.shift - st.row_shift,
                    palette: &pal,
                };
                if opts.letters == LetterLook::All && set_across.is_none() {
                    letters.draw_behind(&mut behind);
                }
                let along = |r: std::ops::Range<usize>| pl.clusters.get(r).unwrap_or(&[]).iter().map(|c| c.adv).sum();
                match set_across.filter(|_| rc.text_outline.is_none() && !rc.text_blur) {
                    Some(r) => {
                        let mut drawn = Vec::new();
                        letters.draw(&mut drawn);
                        out.extend(drawn.into_iter().map(|run| across_line(run, x + line.cl_left(run_start).unwrap_or(0.0), along(r.clone()))));
                    }
                    None => letters.draw(out),
                }
                if let Some(mark) = rc.emphasis {
                    crate::emphasis::draw(mark, st.size, &marked, color, ink, out);
                }
            }
            // Decorations across the run (underline skips trailing spaces of the line). Right-to-left
            // text inside a run can split it into several visual spans.
            let mut end_k = run_end;
            while end_k > run_start
                && pl.clusters.get(end_k - 1).is_some_and(|c| matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak))
                && end_k == line.c1
            {
                end_k -= 1;
            }
            let underline = match (ins_mark, del_mark) {
                (Some(InsertMark::Underline), _) | (_, Some(DeleteMark::Underline)) => Underline::Single,
                (Some(InsertMark::DoubleUnderline), _) => Underline::Double,
                _ => rc.underline,
            };
            let double = rc.double_strike || del_mark == Some(DeleteMark::DoubleStrikethrough);
            let struck = rc.strike || double || ins_mark == Some(InsertMark::Strikethrough) || del_mark == Some(DeleteMark::Strikethrough);
            let hung = cap.as_ref().filter(|cap| run_end <= cap.clusters);
            // A drop cap's underline stays off the text below it.
            let foot = hung.map_or(f32::MAX, |cap| base - line.baseline + cap.area.bottom());
            let base = hung.map_or(base, |cap| base + cap.baseline);
            let at = base - st.shift - st.row_shift;
            // Where the lines go: from, to, and the baseline and size of the text there.
            let spans: Vec<(f32, f32, f32, f32)> = match (hung, formula(run_start)) {
                _ if underline == Underline::None && !struck => Vec::new(),
                (Some(cap), _) => vec![(x + cap.area.x, x + cap.area.right(), at, st.size)],
                (_, Some(ml)) => {
                    let left = x + line.cl_left(run_start).unwrap_or(0.0);
                    text_pieces(&ml.items).into_iter().map(|(a, b, up, size)| (left + a, left + b, base - up, size)).collect()
                }
                _ => line.spans(run_start, end_k).into_iter().map(|(a, b)| (x + a, x + b, at, st.size)).collect(),
            };
            for (x0, x1, at, size) in spans.into_iter().filter(|(a, b, ..)| b > a) {
                let thick = (size / 18.0).max(0.5);
                if underline != Underline::None {
                    let uy = (at + size * 0.12).min(foot - thick);
                    let ucolor = pal.opt(rc.underline_color.as_ref()).unwrap_or(color);
                    if underline == Underline::Words && hung.is_none() && formula(run_start).is_none() {
                        for kk in run_start..end_k {
                            let Some(c) = pl.clusters.get(kk) else { continue };
                            if c.kind != ClKind::Text {
                                continue;
                            }
                            let a = x + line.cl_left(kk).unwrap_or(0.0);
                            let b = x + line.cl_right(kk).unwrap_or(a - x);
                            if a < x0 - 0.01 || b > x1 + 0.01 {
                                continue; // drawn with its own span
                            }
                            out.push(Draw::Line { x0: a, y0: uy, x1: b, y1: uy, width: thick, color: ucolor, stroke: Stroke::Solid, alpha });
                        }
                    } else {
                        let w = if underline.is_thick() { thick * 2.0 } else { thick };
                        out.push(Draw::Line { x0, y0: uy, x1, y1: uy, width: w, color: ucolor, stroke: stroke_of(underline), alpha });
                    }
                }
                if struck {
                    let sy = at - size * 0.28;
                    let stroke = if double { Stroke::Double } else { Stroke::Solid };
                    out.push(Draw::Line { x0, y0: sy, x1, y1: sy, width: thick, color, stroke, alpha });
                }
            }
        }
        out.splice(letters_at..letters_at, behind);
        // Proofing squiggles.
        for (a, b, grammar) in pl.issues.iter().filter(|_| opts.proofing) {
            if *b <= line.start || *a >= line.stop {
                continue;
            }
            for (x0, x1) in pl.x_spans(li, (*a).max(line.start), (*b).min(line.stop)) {
                if x1 - x0 < 1.0 {
                    continue;
                }
                let y = base + 2.5;
                let color = if *grammar { Rgb(0x2B, 0x57, 0xC0) } else { Rgb(0xE0, 0x24, 0x24) };
                out.push(Draw::Line {
                    x0: x + x0,
                    y0: y,
                    x1: x + x1,
                    y1: y,
                    width: 0.8,
                    color,
                    stroke: if *grammar { Stroke::Double } else { Stroke::Wave },
                    alpha,
                });
            }
        }
        // Tab leaders.
        for (k, leader) in &line.leaders {
            let (Some(c), Some(a), Some(b)) = (pl.clusters.get(*k), line.cl_left(*k), line.cl_right(*k)) else { continue };
            let Some(st) = pl.styles.get(c.style as usize) else { continue };
            let Some(ch) = leader.char() else { continue };
            let face = face_with(st, ch);
            let gid = face.glyph_for(ch);
            let adv = (face.advance(gid) as f32 * st.size / face.upem.max(1.0) as f32).max(1.0);
            // Dots step a whole tenth of a point apart, the mark's advance rounded up
            // (10.5 pt Helvetica Neue's 2.92 pt full stop 3 pt apart, 11 pt's 3.06 pt 3.1 pt apart,
            // 12 pt PingFang's 3.17 pt 3.2 pt apart).
            let adv = if matches!(leader, TabLeader::Dot | TabLeader::MiddleDot) { (adv * 10.0 - 0.001).ceil() / 10.0 } else { adv };
            // Filled from half a mark after the text, marks edge to edge, the last one
            // ending at or before the text after the tab.
            let (mut gx, end) = (x + a + adv * 0.5, x + b);
            let mut glyphs = Vec::new();
            while gx + adv <= end + 0.05 && glyphs.len() < 2000 {
                glyphs.push((gid, gx, base));
                gx += adv;
            }
            // An underscore leader is one unbroken line, in fonts whose
            // underscores don't meet too: a rule over the marks' ink, the marks kept as text.
            let rule = (*leader == TabLeader::Underscore)
                .then(|| kition_doc_fonts::math::glyph_bounds(&face, gid))
                .flatten()
                .zip(glyphs.first().zip(glyphs.last()))
                .map(|((x0, y0, x1, y1), (first, last))| {
                    let k = st.size / face.upem.max(1.0) as f32;
                    let (top, bottom) = (base - y1 * k, base - y0 * k);
                    Draw::Line {
                        x0: first.1 + x0 * k,
                        y0: (top + bottom) / 2.0,
                        x1: last.1 + x1 * k,
                        y1: (top + bottom) / 2.0,
                        width: (bottom - top).max(0.25),
                        color: text_color(&pal, &st.rc.color, None),
                        stroke: Stroke::Solid,
                        alpha,
                    }
                });
            let text: String = std::iter::repeat_n(ch, glyphs.len()).collect();
            let bytes = ch.len_utf8();
            let ranges = (0..glyphs.len()).map(|index| index * bytes..(index + 1) * bytes).collect();
            out.push(Draw::Glyphs {
                face,
                size: st.size,
                horizontal_scale: st.width_scale,
                glyphs,
                color: text_color(&pal, &st.rc.color, pal.opt(st.rc.shading.as_ref()).or(st.rc.highlight).or(background)),
                alpha: alpha * opacity(&st.rc.color),
                synth_bold: false,
                synth_italic: false,
                text,
                link: None,
                ranges,
            });
            out.extend(rule);
        }
        // Inline objects.
        for k in line.c0..line.c1 {
            let Some(c) = pl.clusters.get(k) else { continue };
            let ClKind::Object(oi) = c.kind else { continue };
            if c.obj_h <= 0.0 {
                continue;
            }
            let cx = x + line.cl_left(k).unwrap_or(0.0);
            let obj = para.and_then(|p| p.objects.get(oi));
            let style = pl.styles.get(c.style as usize);
            let rect = inline_rect_of(pl, oi, obj, cx, base - style.map_or(0.0, |st| st.shift), c.adv, c.obj_h);
            let base = base - style.map_or(0.0, |st| st.align);
            let spin = obj.and_then(InlineObject::frame).map(|(_, _, f)| f.spin()).unwrap_or_default();
            match obj {
                Some(o @ (InlineObject::Image { .. } | InlineObject::Shape { .. } | InlineObject::Group { .. })) => {
                    object_draws(doc, o, rect, Spin::default(), alpha, opts, out)
                }
                Some(InlineObject::Graphic { graphic, alt, .. }) => {
                    let mut draws = Vec::new();
                    spun(spin, rect, graphic_draws(doc, graphic, rect, alpha, opts.placeholders), &mut draws);
                    out.push(Draw::Figure { alt: alt.clone(), kind: graphic.kind, draws })
                }
                Some(InlineObject::Equation { .. }) => {
                    if let Some((_, ml)) = pl.maths.iter().find(|(k, _)| *k == oi) {
                        equation(&ml.items, cx, base, alpha, opts.placeholders, out);
                        if let Some(mark) = pl.styles.get(c.style as usize).and_then(|st| st.rc.emphasis) {
                            equation_marks(&ml.items, mark, cx, base, alpha, out);
                        }
                    }
                }
                Some(InlineObject::Field { .. }) => {
                    if let Some((_, ml)) = pl.eq_fields.iter().find(|(k, _)| *k == oi) {
                        equation(&ml.items, cx, base, alpha, opts.placeholders, out);
                    }
                }
                _ => {}
            }
        }
        // Formatting marks.
        if opts.marks {
            let msize = pl.styles.first().map(|s| s.size).unwrap_or(11.0);
            for k in line.c0..line.c1 {
                let Some(c) = pl.clusters.get(k) else { continue };
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                let nx = x + line.cl_right(k).unwrap_or(cx - x);
                let size = pl.styles.get(c.style as usize).map(|s| s.size).unwrap_or(msize);
                let arrow = if line.rtl { '←' } else { '→' };
                match c.kind {
                    ClKind::Space => {
                        out.push(Draw::Mark { x: (cx + nx) / 2.0 - size * 0.12, baseline: base - size * 0.08, size, ch: '·', color: None })
                    }
                    ClKind::Tab => {
                        out.push(Draw::Mark { x: cx + ((nx - cx) / 2.0 - size * 0.3).max(0.0), baseline: base, size, ch: arrow, color: None })
                    }
                    ClKind::LineBreak => out.push(Draw::Mark { x: cx + 1.0, baseline: base, size, ch: '↵', color: None }),
                    ClKind::PageBreak | ClKind::ColumnBreak => {
                        let label = if c.kind == ClKind::PageBreak { '⤓' } else { '⇥' };
                        out.push(Draw::Line {
                            x0: cx + 2.0,
                            y0: base - size * 0.3,
                            x1: x + line.right,
                            y1: base - size * 0.3,
                            width: 0.5,
                            color: Rgb(0x60, 0x60, 0x60),
                            stroke: Stroke::Dotted,
                            alpha,
                        });
                        out.push(Draw::Mark { x: cx + 1.0, baseline: base, size, ch: label, color: None });
                    }
                    _ => {}
                }
            }
            if line.end == LineEnd::Para {
                // The mark follows the line's visual end, past every glyph, even where the
                // logically last text runs against the paragraph's direction.
                let ex = x + line.visual_end_x();
                let size = pl.lines.first().map(|_| msize).unwrap_or(msize);
                // A right-to-left paragraph's mark sits at its end, on the left.
                let mx = if line.rtl { ex - 1.0 - size * 0.6 } else { ex + 1.0 };
                // A tracked (inserted or deleted) paragraph mark is drawn in its author's colour.
                let m = &opts.revisions;
                let color = para.filter(|_| opts.markup && m.insertions_deletions).and_then(|p| match (p.mark.ins, p.mark.del) {
                    (_, Some(r)) => Some(
                        m.delete_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    (Some(r), None) => Some(
                        m.insert_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    _ => None,
                });
                // The last paragraph of a section ends in a section break instead of a plain ¶.
                if let Some(start) = section_break_after(doc, story, path) {
                    let (x0, x1) = if line.rtl { (x + line.left, ex - 2.0) } else { (ex + 2.0, x + line.right) };
                    section_break_mark(start, x0, x1, base, size, alpha, out);
                } else {
                    out.push(Draw::Mark { x: mx, baseline: base, size, ch: '¶', color });
                }
            }
        }
        let _ = bottom;
    }
}

/// The kind of section break that ends at body paragraph `path`: the start type of the section
/// that follows it. `None` for any other paragraph, and for the document's last section.
fn section_break_after(doc: &Document, story: StoryRef, path: &Path) -> Option<SectionStart> {
    if story != StoryRef::Body || path.0.len() != 1 {
        return None;
    }
    let i = *path.0.first()? as usize;
    match doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) if p.section.is_some() => {}
        _ => return None,
    }
    let secs = doc.sections();
    let k = secs.iter().position(|(end, _)| *end == i)?;
    secs.get(k + 1).map(|(_, s)| s.start)
}

/// On-screen name of a section break.
pub fn section_break_label(start: SectionStart) -> &'static str {
    match start {
        SectionStart::NextPage => "Section Break (Next Page)",
        SectionStart::Continuous => "Section Break (Continuous)",
        SectionStart::EvenPage => "Section Break (Even Page)",
        SectionStart::OddPage => "Section Break (Odd Page)",
        SectionStart::NextColumn => "Section Break (Next Column)",
    }
}

/// Width of a [`Draw::MarkText`] label.
pub fn mark_text_width(text: &str, size: f32) -> f32 {
    let face = kition_doc_fonts::word::resolve("Source Sans 3", false, false).face;
    let k = size / face.upem.max(1.0) as f32;
    text.chars().map(|c| face.advance(face.glyph_for(c)) as f32 * k).sum()
}

/// A section break mark between `x0` and `x1`: a dotted double rule with the break's name centred
/// in it (just the name when there is no room for the rule).
fn section_break_mark(start: SectionStart, x0: f32, x1: f32, base: f32, size: f32, alpha: f32, out: &mut Vec<Draw>) {
    let text = section_break_label(start);
    let lsize = (size * 0.8).clamp(6.0, 11.0);
    let w = mark_text_width(text, lsize);
    let gap = lsize * 0.4;
    let mid = base - size * 0.3;
    let color = Rgb(0x60, 0x60, 0x60);
    if x1 - x0 <= w + 4.0 * gap {
        out.push(Draw::MarkText { x: x0, baseline: base, size: lsize, text: text.into() });
        return;
    }
    let tx = (x0 + x1 - w) / 2.0;
    for (a, b) in [(x0, tx - gap), (tx + w + gap, x1)] {
        for y in [mid - 1.2, mid + 1.2] {
            out.push(Draw::Line { x0: a, y0: y, x1: b, y1: y, width: 0.5, color, stroke: Stroke::Dotted, alpha });
        }
    }
    out.push(Draw::MarkText { x: tx, baseline: mid + lsize * 0.33, size: lsize, text: text.into() });
}

/// The pieces of an equation's text, those side by side on one baseline and of one size together, as
/// (from, to, how far the baseline is above the equation's, size).
fn text_pieces(items: &[MItem]) -> Vec<(f32, f32, f32, f32)> {
    let mut pieces: Vec<(f32, f32, f32, f32)> = items
        .iter()
        .filter_map(|it| {
            let MItem::Glyphs { face, size, glyphs, text, .. } = it else { return None };
            let (_, _, up) = *glyphs.first().filter(|_| !text.trim().is_empty())?;
            let end = |(gid, x, _): &(u32, f32, f32)| x + face.advance(*gid) as f32 * size / face.upem.max(1.0) as f32;
            Some((glyphs.iter().map(|g| g.1).reduce(f32::min)?, glyphs.iter().map(end).reduce(f32::max)?, up, *size))
        })
        .collect();
    pieces.sort_by(|a, b| (a.2, a.3, a.0).partial_cmp(&(b.2, b.3, b.0)).unwrap_or(std::cmp::Ordering::Equal));
    pieces.dedup_by(|next, last| {
        // The room around an operator is part of the text; another structure between them is not.
        let joined = (next.2 - last.2).abs() < 0.01 && (next.3 - last.3).abs() < 0.01 && next.0 - last.1 < next.3 * 0.4;
        if joined {
            last.1 = last.1.max(next.1);
        }
        joined
    });
    pieces
}

/// An equation's glyphs and rules with its origin at (`x`, `base`).
fn equation(items: &[MItem], x: f32, base: f32, alpha: f32, screen: bool, out: &mut Vec<Draw>) {
    for it in items {
        match it {
            MItem::Glyphs { face, size, color, synth_bold, synth_italic, glyphs, text } => out.push(Draw::Glyphs {
                face: *face,
                size: *size,
                horizontal_scale: 1.0,
                glyphs: glyphs.iter().map(|(g, gx, gy)| (*g, x + gx, base - gy)).collect(),
                color: (*color).into(),
                alpha,
                synth_bold: *synth_bold,
                synth_italic: *synth_italic,
                text: text.clone(),
                link: None,
                // Equation text maps back through the font (no per-glyph ranges from the math layout).
                ranges: Vec::new(),
            }),
            MItem::Rect { x: rx, y, w, h, color } => {
                out.push(Draw::Fill { rect: Rect::new(x + rx, base - y - h, *w, *h), color: (*color).into(), alpha })
            }
            MItem::Line { x0, y0, x1, y1, width, color, dotted } => out.push(Draw::Line {
                x0: x + x0,
                y0: base - y0,
                x1: x + x1,
                y1: base - y1,
                width: *width,
                color: (*color).into(),
                stroke: if *dotted { Stroke::Dotted } else { Stroke::Solid },
                alpha,
            }),
            MItem::ScreenOnly(inner) => {
                if screen {
                    equation(std::slice::from_ref(inner), x, base, alpha, screen, out);
                }
            }
        }
    }
}

/// The emphasis marks by the characters of an equation drawn by [`equation`], its brackets left out.
fn equation_marks(items: &[MItem], mark: EmphasisMark, x: f32, base: f32, alpha: f32, out: &mut Vec<Draw>) {
    for it in items {
        let MItem::Glyphs { face, size, color, glyphs, text, .. } = it else { continue };
        if text.chars().all(|c| "()[]{}|‖⟨⟩⌊⌋⌈⌉".contains(c)) {
            continue;
        }
        let half = |gid: u32| face.advance(gid) as f32 * size / face.upem.max(1.0) as f32 / 2.0;
        let places: Vec<(f32, f32)> = glyphs.iter().map(|(gid, gx, gy)| (x + gx + half(*gid), base - gy)).collect();
        crate::emphasis::draw(mark, *size, &places, (*color).into(), alpha, out);
    }
}

/// The draws of a chart or diagram's items inside `rect` (page coordinates). The items were built
/// for the size `g.w` × `g.h` (0: `rect`'s own size), so they are scaled to `rect`; strokes and text
/// by the mean of the two scales.
fn graphic_draws(doc: &Document, g: &Graphic, rect: Rect, alpha: f32, prompts: bool) -> Vec<Draw> {
    let (sx, sy) = (scale_of(rect.w, g.w), scale_of(rect.h, g.h));
    let k = (sx + sy) / 2.0;
    let inside = |r: &[f32; 4]| Rect::new(rect.x + r[0] * sx, rect.y + r[1] * sy, r[2] * sx, r[3] * sy);
    let mut out = Vec::with_capacity(g.items.len());
    let pal = doc.palette();
    // A chart's lines end round where they do not say how.
    let pen = |line: &Line, rect: Rect| {
        let pen = Pen::of(line, rect, &pal);
        if g.kind == GraphicKind::Chart && line.cap.is_none() { Pen { cap: kurbo::Cap::Round, ..pen } } else { pen }
    };
    for it in &g.items {
        match it {
            GraphicItem::Shape { rect: r, geometry, fill, stroke, effects } => out.push(Draw::Shape {
                rect: inside(r),
                geometry: Box::new(geometry.clone()),
                fill: kition_doc_doc::drawing::fill_rgb(fill, &pal),
                fill_alpha: kition_doc_doc::drawing::fill_alpha(fill),
                stroke: kition_doc_doc::drawing::line_rgb(stroke, &pal),
                stroke_width: kition_doc_doc::drawing::line_width(stroke) * k,
                effects: Box::new(kition_doc_doc::effects::resolved(effects, &pal)),
                gradient: kition_doc_doc::drawing::fill_gradient(fill, &pal).map(std::sync::Arc::new),
                pen: Box::new(pen(stroke, inside(r))),
                ends: [stroke.head, stroke.tail],
            }),
            GraphicItem::Path { segs, fill, stroke, effects } if kition_doc_doc::effects::drawn(effects) => {
                let Some(area) = path_box(segs) else { continue };
                let own = GraphicItem::Shape {
                    rect: [area.x, area.y, area.w, area.h],
                    geometry: Geom::Custom { paths: vec![custom_path(segs, area, *fill != Fill::None)], source: None },
                    fill: fill.clone(),
                    stroke: stroke.clone(),
                    effects: effects.clone(),
                };
                out.extend(graphic_draws(doc, &Graphic { items: vec![own], source: None, chart: None, ..*g }, rect, alpha, prompts));
            }
            GraphicItem::Path { segs, fill, stroke, .. } => {
                let segs = page_segs(segs, |x, y| (rect.x + x * sx, rect.y + y * sy));
                // A gradient runs across what it fills: a bar, a slice, an area.
                let area = path_box(&segs);
                let gradient = kition_doc_doc::drawing::fill_gradient(fill, &pal)
                    .zip(area)
                    .map(|(gradient, rect)| std::sync::Arc::new(PathGradient { gradient, rect }));
                let pen = Box::new(pen(stroke, area.unwrap_or(rect)));
                out.push(Draw::Path {
                    segs,
                    fill: kition_doc_doc::drawing::fill_rgb(fill, &pal),
                    fill_alpha: kition_doc_doc::drawing::fill_alpha(fill),
                    gradient,
                    stroke: kition_doc_doc::drawing::line_rgb(stroke, &pal),
                    stroke_width: kition_doc_doc::drawing::line_width(stroke) * k,
                    pen,
                })
            }
            // An empty placeholder's prompt shows on screen only, never in print.
            GraphicItem::Text { prompt: true, .. } if !prompts => {}
            GraphicItem::Text { rect: r, .. } => out.extend(text_glyphs(doc, inside(r), it, alpha, k)),
            GraphicItem::Image { rect: r, media } => out.push(Draw::Image {
                rect: inside(r),
                media: media.clone(),
                crop: kition_doc_doc::drawing::NO_CROP,
                alpha,
                adjust: Box::default(),
                geometry: Box::new(kition_doc_doc::drawing::rect()),
                line: None,
                effects: Box::default(),
            }),
        }
    }
    out
}

/// `segs`, in the box `area`, as the outline of a shape.
fn custom_path(segs: &[PathSeg], area: Rect, filled: bool) -> kition_doc_doc::drawing::CustomPath {
    let at = |x: f32, y: f32| format!("{} {}", x - area.x, y - area.y);
    let step = |seg: &PathSeg| match *seg {
        PathSeg::Move(x, y) => format!("M {}", at(x, y)),
        PathSeg::Line(x, y) => format!("L {}", at(x, y)),
        PathSeg::Cubic(a, b, c, d, x, y) => format!("C {} {} {}", at(a, b), at(c, d), at(x, y)),
        PathSeg::Close => "Z".to_owned(),
    };
    let d = segs.iter().map(step).collect::<Vec<_>>().join(" ");
    kition_doc_doc::drawing::CustomPath { width: area.w.into(), height: area.h.into(), d, filled, stroked: true, shade: None }
}

/// Scale from the size `built` points a graphic's items were made for to `len` points; 1 when
/// the built size is unknown (0).
fn scale_of(len: f32, built: f32) -> f32 {
    if built.is_finite() && built > 0.0 && len.is_finite() { (len / built).max(0.0) } else { 1.0 }
}

/// The box around the points of `segs` (a curve's control points among them); `None` for none.
fn path_box(segs: &[PathSeg]) -> Option<Rect> {
    let points = segs.iter().flat_map(|s| match *s {
        PathSeg::Move(x, y) | PathSeg::Line(x, y) => vec![(x, y)],
        PathSeg::Cubic(x1, y1, x2, y2, x, y) => vec![(x1, y1), (x2, y2), (x, y)],
        PathSeg::Close => Vec::new(),
    });
    let b = points.fold(None, |b: Option<[f32; 4]>, (x, y)| {
        let [x0, y0, x1, y1] = b.unwrap_or([x, y, x, y]);
        Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
    })?;
    Some(Rect::new(b[0], b[1], b[2] - b[0], b[3] - b[1]))
}

/// Path segments mapped to page coordinates by `map`, cleaned for the rasterizer and PDF: a segment
/// with a non-finite number is dropped, and so is anything before a move (or after a broken one).
fn page_segs(segs: &[PathSeg], map: impl Fn(f32, f32) -> (f32, f32)) -> Vec<PathSeg> {
    let fin = |p: (f32, f32)| p.0.is_finite() && p.1.is_finite();
    let mut out = Vec::with_capacity(segs.len());
    let mut open = false;
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => {
                let p = map(x, y);
                open = fin(p);
                if open {
                    out.push(PathSeg::Move(p.0, p.1));
                }
            }
            PathSeg::Line(x, y) => {
                let p = map(x, y);
                if open && fin(p) {
                    out.push(PathSeg::Line(p.0, p.1));
                }
            }
            PathSeg::Cubic(a, b, c, d, e, f) => {
                let (p1, p2, p3) = (map(a, b), map(c, d), map(e, f));
                if open && fin(p1) && fin(p2) && fin(p3) {
                    out.push(PathSeg::Cubic(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1));
                }
            }
            PathSeg::Close => {
                if open {
                    out.push(PathSeg::Close);
                }
                open = false;
            }
        }
    }
    out
}

/// The box shape `o`, laid out at `rect`, is drawn in: `rect`, which is at least a point wide and
/// high, but as flat as a line of no height or width is, so a level line is drawn level.
pub(crate) fn drawn_rect(o: &InlineObject, rect: Rect) -> Rect {
    match o {
        InlineObject::Shape { geometry, w, h, .. } if kition_doc_doc::drawing::is_line(geometry) => {
            let side = |own: f32, laid: f32| if own <= 0.0 && laid <= 1.0 { 0.0 } else { laid };
            Rect { w: side(*w, rect.w), h: side(*h, rect.h), ..rect }
        }
        _ => rect,
    }
}

/// What a shape is drawn from: its stored look.
struct Look<'a> {
    kind: DrawingKind,
    geometry: &'a Geom,
    fill: &'a Fill,
    stroke: &'a Line,
    effects: &'a Effects,
    /// Its ink, the points in `rect`'s own coordinates from its top-left corner.
    ink: &'a [InkStroke],
}

/// The draws of a shape at `rect`: its outline, custom paths without effects as paths, or an ink stroke
/// (left out under Review › Hide Ink); its colours resolved through `pal`.
fn shape_draws(pal: &kition_doc_doc::Palette, rect: Rect, look: &Look, opts: &DisplayOptions, out: &mut Vec<Draw>) {
    use kition_doc_doc::drawing as dr;
    if look.kind == DrawingKind::Ink {
        if opts.hide_ink {
            return;
        }
        for s in look.ink {
            let pts = s.points.iter().map(|p| (rect.x + p[0] as f32, rect.y + p[1] as f32)).collect();
            let width = s.width as f32;
            let width = if width.is_finite() { width.clamp(0.25, 200.0) } else { 0.75 };
            out.push(Draw::Ink { pts, color: dr::ink_rgb(s), width, alpha: s.tool.alpha() as f32 });
        }
        return;
    }
    let fill = dr::fill_rgb(look.fill, pal);
    let stroke = dr::line_rgb(look.stroke, pal);
    let width = dr::line_width(look.stroke);
    if let Geom::Custom { paths, .. } = look.geometry
        && !kition_doc_doc::effects::drawn(look.effects)
    {
        let width = if width.is_finite() { width.clamp(0.0, 200.0) } else { 0.75 };
        let gradient = dr::fill_gradient(look.fill, pal).map(|gradient| std::sync::Arc::new(PathGradient { gradient, rect }));
        let pen = Box::new(Pen::of(look.stroke, rect, pal));
        for p in paths {
            let path = dr::path_outline(p, rect.x, rect.y, rect.w, rect.h);
            let mode = p.fill_mode();
            let (fill, stroke) = (fill.filter(|_| p.filled).map(|c| shaded(c, mode)), stroke.filter(|_| p.stroked));
            if path.elements().is_empty() || fill.is_none() && stroke.is_none() {
                continue;
            }
            let gradient = gradient.clone().filter(|_| fill.is_some()).map(|g| match p.shade {
                Some(_) => std::sync::Arc::new(PathGradient { gradient: shaded_gradient(&g.gradient, mode), rect }),
                None => g,
            });
            let as_segs = |path: &BezPath| {
                let mut segs = Vec::new();
                path_segs(path, &mut segs);
                segs
            };
            let draw = |path: &BezPath, fill, gradient, stroke| Draw::Path {
                segs: as_segs(path),
                fill,
                fill_alpha: dr::fill_alpha(look.fill),
                gradient,
                stroke,
                stroke_width: width,
                pen: pen.clone(),
            };
            let ends = |c| (c, with_ends(&path, f64::from(width.max(0.25)), look.stroke.head, look.stroke.tail));
            match stroke.map(ends).filter(|(_, (_, heads))| !heads.is_empty()) {
                // The line stops short of its arrowheads; what it fills does not.
                Some((color, (shaft, heads))) => {
                    out.extend(fill.map(|_| draw(&path, fill, gradient, None)));
                    out.push(draw(&shaft, None, None, stroke));
                    out.extend(heads.iter().map(|head| filled(as_segs(head), color, dr::line_alpha(look.stroke))));
                }
                None => out.push(draw(&path, fill, gradient, stroke)),
            }
        }
        return;
    }
    out.push(Draw::Shape {
        rect,
        geometry: Box::new(look.geometry.clone()),
        fill,
        fill_alpha: dr::fill_alpha(look.fill),
        stroke,
        stroke_width: width,
        effects: Box::new(kition_doc_doc::effects::resolved(look.effects, pal)),
        gradient: dr::fill_gradient(look.fill, pal).map(std::sync::Arc::new),
        pen: Box::new(Pen::of(look.stroke, rect, pal)),
        ends: [look.stroke.head, look.stroke.tail],
    });
}

/// A picture's draws at `rect`: the picture with its opacity, its line's colour and width, and its
/// effects (none for a picture that may have see-through pixels), colours resolved; then a
/// metafile's lines of text.
#[allow(clippy::too_many_arguments)]
fn picture_draw(
    doc: &Document,
    rect: Rect,
    media: &str,
    crop: &kition_doc_doc::drawing::Crop,
    adjust: &kition_doc_doc::drawing::PictureAdjust,
    geometry: &Geom,
    stroke: &Line,
    effects: &Effects,
    alpha: f32,
) -> Vec<Draw> {
    use kition_doc_doc::drawing as dr;
    let pal = doc.palette();
    let turned = effects.raw3d.as_deref();
    let effects = dr::picture_effects(effects, doc.media.get(media).map(|m| m.as_slice()));
    let alpha = alpha * dr::picture_alpha(adjust);
    let image = Draw::Image {
        rect,
        media: media.to_string(),
        crop: *crop,
        alpha,
        adjust: Box::new(adjust.clone()),
        geometry: Box::new(geometry.clone()),
        line: dr::line_rgb(stroke, &pal).map(|c| (c, dr::line_width(stroke))),
        effects: Box::new(kition_doc_doc::effects::resolved(&effects, &pal)),
    };
    let mut out = vec![image];
    out.extend(metafile_text_draws(doc, rect, crop, media, alpha));
    crate::camera::seen(out, rect, turned)
}

/// How the shadow `s` of a shape or a picture at `rect` is drawn: the map from its silhouette to where that
/// falls, the bands of its blur, and how much a band grows the silhouette across and down for each of
/// its points (the blur is not scaled with the shadow). Without a fill only the outline casts it.
pub fn shadow_look(s: &kition_office_core::stored::Shadow, rect: Rect, filled: bool) -> (kurbo::Affine, Vec<(f32, f32)>, (f64, f64)) {
    use kition_doc_doc::effects as fx;
    let (blur, opacity) = (s.blur as f32, fx::opacity(&s.color));
    let (across, down) = (s.sx.abs().clamp(0.01, 100.0), s.sy.abs().clamp(0.01, 100.0));
    let bands = if filled {
        fx::shadow_bands((rect.w * across as f32, rect.h * down as f32), blur, opacity)
    } else {
        fx::bands(-blur / 2.0, blur / 2.0, opacity)
    };
    (crate::letters::shadow_place(s, rect), bands, (1.0 / across, 1.0 / down))
}

pub fn seg_path(segs: &[PathSeg]) -> BezPath {
    let mut p = BezPath::new();
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => p.move_to((x as f64, y as f64)),
            PathSeg::Line(x, y) => p.line_to((x as f64, y as f64)),
            PathSeg::Cubic(a, b, c, d, e, f) => p.curve_to((a as f64, b as f64), (c as f64, d as f64), (e as f64, f as f64)),
            PathSeg::Close => p.close_path(),
        }
    }
    p
}

/// One line of a `GraphicItem::Text` in `r`, shaped in its font (the document's body font when
/// unset), letters it lacks (Chinese in a chart titled in Calibri) in a fallback face as body text
/// takes them, aligned horizontally and centred vertically, at its size times `k`: one draw per
/// face. Empty when there is nothing to draw, or the item's rectangle or size isn't a finite number
/// (a degenerate scale: `r` itself is always finite, as [`Rect::new`] makes it). A placeholder's
/// prompt is drawn as outlines.
fn text_glyphs(doc: &Document, r: Rect, it: &GraphicItem, alpha: f32, k: f32) -> Vec<Draw> {
    let GraphicItem::Text { rect, text, size, color, bold, align, font, prompt, runs } = it else { return Vec::new() };
    let size = *size * k;
    if !rect.iter().chain([&size]).all(|v| v.is_finite()) {
        return Vec::new();
    }
    let family = font.as_deref().filter(|f| !f.is_empty()).unwrap_or(doc.minor_font());
    let size = size.clamp(1.0, 400.0);
    let line = LineStyle { family, size, bold: *bold, italic: false, x_scale: 1.0, color: *color, alpha };
    let start = |width: f32, ascent: f32, descent: f32| {
        let x = match align {
            TextAlign::Left => r.x,
            TextAlign::Center => r.x + (r.w - width) / 2.0,
            TextAlign::Right => r.x + r.w - width,
        };
        (x, r.y + r.h / 2.0 + (ascent - descent) / 2.0)
    };
    let out = if runs.is_empty() { line_draws(doc, text, &line, start) } else { run_draws(doc, runs, &line, start) };
    if *prompt { outlined(out) } else { out }
}

/// A raised or lowered run's letters against the size of its line, outside the body.
const RAISED_SIZE: f32 = 2.0 / 3.0;

/// [`line_draws`] for a line whose `runs` are marked each its own way; what they do not say is as `line` has it.
fn run_draws(
    doc: &Document,
    runs: &[kition_office_core::stored::Run],
    line: &LineStyle,
    place: impl FnOnce(f32, f32, f32) -> (f32, f32),
) -> Vec<Draw> {
    use kition_office_core::stored::Strikethrough;
    // The runs from a pen at 0 on a baseline at 0, and how far they reach.
    let (mut out, mut pen, mut ascent, mut descent) = (Vec::new(), 0.0_f32, 0.0_f32, 0.0_f32);
    for run in runs {
        let props = &run.props;
        let shift = props.baseline.unwrap_or(0.0) as f32;
        let size = if shift == 0.0 { line.size } else { (line.size * RAISED_SIZE).max(1.0) };
        let up = shift * line.size;
        let style = LineStyle { size, bold: props.bold.unwrap_or(line.bold), italic: props.italic.unwrap_or(line.italic), ..*line };
        let from = pen;
        out.extend(line_draws(doc, run.content(), &style, |width, a, d| {
            pen += width;
            if shift == 0.0 {
                (ascent, descent) = (ascent.max(a), descent.max(d));
            }
            (from, -up)
        }));
        let mut rule = |y: f32, width: f32, stroke: Stroke| {
            out.push(Draw::Line { x0: from, y0: y, x1: pen, y1: y, width, color: line.color, stroke, alpha: line.alpha });
        };
        let thick = (size / 18.0).max(0.5);
        // Both have the same words.
        let underline = props.underline.and_then(|u| Underline::parse(u.name())).unwrap_or_default();
        if underline != Underline::None {
            rule(size * 0.12 - up, if underline.is_thick() { thick * 2.0 } else { thick }, stroke_of(underline));
        }
        match props.strikethrough {
            Some(Strikethrough::Single) => rule(-size * 0.28 - up, thick, Stroke::Solid),
            Some(Strikethrough::Double) => rule(-size * 0.28 - up, thick, Stroke::Double),
            Some(Strikethrough::None) | None => {}
        }
    }
    if ascent + descent == 0.0 {
        ascent = line.size;
    }
    let (x, y) = place(pen, ascent, descent);
    for draw in &mut out {
        match draw {
            Draw::Glyphs { glyphs, .. } => glyphs.iter_mut().for_each(|g| (g.1, g.2) = (g.1 + x, g.2 + y)),
            Draw::Line { x0, y0, x1, y1, .. } => (*x0, *y0, *x1, *y1) = (*x0 + x, *y0 + y, *x1 + x, *y1 + y),
            _ => {}
        }
    }
    out
}

/// How a line of text outside the body is set: its font, size in points, width scale and colour.
#[derive(Clone, Copy)]
struct LineStyle<'a> {
    family: &'a str,
    size: f32,
    bold: bool,
    italic: bool,
    x_scale: f32,
    color: Rgb,
    alpha: f32,
}

/// One line of `text` shaped in its font (letters it lacks in a fallback face, as body text takes
/// them): one draw per face. `place` takes the line's width and its font's ascent and descent (in
/// points) and gives where it starts and its baseline.
fn line_draws(doc: &Document, text: &str, line: &LineStyle, place: impl FnOnce(f32, f32, f32) -> (f32, f32)) -> Vec<Draw> {
    let LineStyle { family, size, bold, italic, x_scale, color, alpha } = *line;
    let resolved = kition_doc_fonts::word::resolve_with_charset(family, doc.settings.font_charset(family), bold, italic);
    let primary = resolved.face;
    let runs = kition_doc_fonts::face_runs(text, primary, bold, italic);
    let (ascent, descent) = kition_doc_fonts::word::line_metrics(primary.get());
    let em = size / primary.get().upem.max(1.0) as f32;
    let shaped: Vec<_> = runs
        .iter()
        .filter_map(|(run, f)| {
            let face = f.unwrap_or(primary);
            let part = text.get(run.clone())?;
            let glyphs = kition_doc_fonts::shape(face.get(), part, &[], |c| c);
            let k = size / face.get().upem.max(1.0) as f32;
            (!glyphs.is_empty()).then_some((face, f.is_none(), part, glyphs, k))
        })
        .collect();
    let width: f32 = shaped.iter().map(|(_, _, _, glyphs, k)| glyphs.iter().map(|g| g.x_advance as f32 * k * x_scale).sum::<f32>()).sum();
    let (mut pen, baseline) = place(width, ascent as f32 * em, descent as f32 * em);
    let mut out = Vec::with_capacity(shaped.len());
    for (face, own, part, glyphs, k) in shaped {
        let mut placed = Vec::with_capacity(glyphs.len());
        for g in &glyphs {
            placed.push((g.gid, pen + g.x_offset as f32 * k * x_scale, baseline - g.y_offset as f32 * k));
            pen += g.x_advance as f32 * k * x_scale;
        }
        out.push(Draw::Glyphs {
            face,
            size,
            horizontal_scale: x_scale,
            glyphs: placed,
            color,
            alpha,
            // A fallback face is emboldened when it has no bold of its own, as in body text.
            synth_bold: if own { resolved.synth_bold } else { bold && face.get().weight < 600.0 },
            synth_italic: own && resolved.synth_italic,
            text: part.to_string(),
            link: None,
            ranges: Vec::new(),
        });
    }
    out
}

/// The document's watermark as it is drawn on a page.
#[derive(Clone, Debug)]
pub struct WatermarkDraw {
    /// Its text cut by the face that draws it, each part shaped.
    pub parts: Vec<(FaceRef, String, Vec<kition_doc_fonts::ShapedGlyph>)>,
    /// From the text set one point high, its first letter's pen at the origin and y down, to the
    /// page: the ink fills the watermark's box in the middle of the text area.
    pub place: kurbo::Affine,
    pub color: Rgb,
    pub alpha: f32,
}

/// The watermark on `page`: what the screen, a picture of the page and a PDF draw, and where a
/// `.docx` file puts it. `None` without one, with no letter to draw, or on a blank page inserted
/// before a section, which shows no header either.
pub fn watermark(doc: &Document, page: &Page) -> Option<WatermarkDraw> {
    let watermark = doc.settings.watermark.as_ref().filter(|_| !page.blank)?;
    let parts = watermark_text(doc, watermark);
    let ink = watermark_ink(&parts)?;
    // A page of a view without pages is as long as its text: the watermark is at its top.
    let area = Rect { h: page.body.h.min(2000.0), ..page.body };
    let (w, h) = watermark.frame(area.w, area.h);
    let turn = if watermark.diagonal { f64::from(kition_doc_doc::Watermark::TURN).to_radians() } else { 0.0 };
    let place = kurbo::Affine::translate((f64::from(area.x + area.w / 2.0), f64::from(area.y + area.h / 2.0)))
        * kurbo::Affine::rotate(turn)
        * kurbo::Affine::scale_non_uniform(f64::from(w) / ink.width(), f64::from(h) / ink.height())
        * kurbo::Affine::translate(-ink.center().to_vec2());
    Some(WatermarkDraw { parts, place, color: doc.palette().or(&watermark.color, Rgb(0xC0, 0xC0, 0xC0)), alpha: watermark.opacity() })
}

/// The watermark's text, letters its font lacks in a fallback face, as body text takes them.
fn watermark_text(doc: &Document, watermark: &kition_doc_doc::Watermark) -> Vec<(FaceRef, String, Vec<kition_doc_fonts::ShapedGlyph>)> {
    let font = &watermark.font;
    let primary = kition_doc_fonts::word::resolve_with_charset(font, doc.settings.font_charset(font), false, false).face;
    let text: String = watermark.text.chars().take(200).collect();
    let runs = kition_doc_fonts::face_runs(&text, primary, false, false);
    runs.into_iter()
        .filter_map(|(run, face)| {
            let (face, part) = (face.unwrap_or(primary), text.get(run)?);
            Some((face, part.to_owned(), kition_doc_fonts::shape(&face, part, &[], |c| c)))
        })
        .collect()
}

/// The bounds of the letters' ink, the text set one point high.
fn watermark_ink(parts: &[(FaceRef, String, Vec<kition_doc_fonts::ShapedGlyph>)]) -> Option<kurbo::Rect> {
    let db = kition_doc_fonts::FontDb::global();
    let mut ink: Option<kurbo::Rect> = None;
    let mut x = 0.0;
    for (face, _, glyphs) in parts {
        let k = 1.0 / face.upem.max(1.0);
        for g in glyphs {
            let outline = db.outline(face, g.gid);
            if !outline.elements().is_empty() {
                let at = kurbo::Affine::translate((x + f64::from(g.x_offset) * k, -f64::from(g.y_offset) * k)) * kurbo::Affine::scale(k);
                let bounds = at.transform_rect_bbox(kurbo::Shape::bounding_box(&*outline));
                ink = Some(ink.map_or(bounds, |all| all.union(bounds)));
            }
            x += f64::from(g.x_advance) * k;
        }
    }
    ink.filter(|b| b.is_finite() && b.width() > 0.0 && b.height() > 0.0)
}

/// The lines of text of a metafile picture (an EMF's text records) drawn in `rect` with `crop`, in
/// the document's fonts, so they show, can be found and are text in a PDF. Nothing for any other
/// picture.
fn metafile_text_draws(doc: &Document, rect: Rect, crop: &kition_doc_doc::drawing::Crop, media: &str, alpha: f32) -> Vec<Draw> {
    let Some(bytes) = doc.media.get(media) else { return Vec::new() };
    if !kition_doc_metafile::has_text(bytes) {
        return Vec::new();
    }
    let Ok(picture) = kition_doc_metafile::parse_text(bytes) else { return Vec::new() };
    let target = kurbo::Rect::new(f64::from(rect.x), f64::from(rect.y), f64::from(rect.x + rect.w), f64::from(rect.y + rect.h));
    let mut out = Vec::new();
    for t in picture.place_texts(target, crop.map(|v| v as f32)) {
        let family = if t.family.is_empty() { doc.minor_font() } else { t.family.as_str() };
        // A cell height is the font's ascent plus descent.
        let size = if t.cell {
            let face = kition_doc_fonts::word::resolve(family, t.bold, t.italic).face;
            let (ascent, descent) = kition_doc_fonts::word::line_metrics(face.get());
            let cell = (ascent + descent) as f32 / face.get().upem.max(1.0) as f32;
            if cell > 0.0 { t.height / cell } else { t.height }
        } else {
            t.height
        };
        let [red, green, blue, _] = t.color;
        let line = LineStyle {
            family,
            size: size.clamp(0.5, 1000.0),
            bold: t.bold,
            italic: t.italic,
            x_scale: t.x_scale,
            color: Rgb(red, green, blue),
            alpha,
        };
        let draws = line_draws(doc, &t.text, &line, |width, ascent, descent| {
            let x = match t.align {
                kition_doc_metafile::TextAlign::Left => t.x,
                kition_doc_metafile::TextAlign::Center => t.x - width / 2.0,
                kition_doc_metafile::TextAlign::Right => t.x - width,
            };
            let baseline = match t.anchor {
                kition_doc_metafile::TextAnchor::Top => t.y + ascent,
                kition_doc_metafile::TextAnchor::Baseline => t.y,
                kition_doc_metafile::TextAnchor::Bottom => t.y - descent,
            };
            (x, baseline)
        });
        // The angle turns the line counterclockwise about its reference point.
        if t.angle == 0.0 {
            out.extend(draws);
        } else {
            out.push(Draw::Rotated { cx: t.x, cy: t.y, spin: Spin::new(-t.angle, false, false), items: draws });
        }
    }
    out
}

fn author_index(doc: &Document, author: &str) -> u32 {
    let mut seen: Vec<&str> = Vec::new();
    for r in &doc.revisions {
        if !seen.contains(&r.author.as_str()) {
            seen.push(&r.author);
        }
    }
    seen.iter().position(|a| *a == author).unwrap_or(0) as u32
}

/// A text colour resolved through the document's theme; the automatic colour is black, or white
/// on a dark background.
pub fn text_color(pal: &Palette, c: &Color, background: Option<Rgb>) -> Rgb {
    pal.text(c, background)
}

/// `items` turned by `spin` about the centre of `rect` (as they are, unturned).
fn spun(spin: Spin, rect: Rect, items: Vec<Draw>, out: &mut Vec<Draw>) {
    if spin.is_identity() {
        out.extend(items);
    } else {
        out.push(Draw::Rotated { cx: rect.x + rect.w / 2.0, cy: rect.y + rect.h / 2.0, spin, items });
    }
}

/// A picture, shape or group drawn in `rect` (its unturned frame), turned by its own spin about
/// the rect's centre; a group's members are turned inside it. `outer` is the spin it is already
/// drawn inside (its group's). Nothing for anything else.
fn object_draws(doc: &Document, o: &InlineObject, rect: Rect, outer: Spin, alpha: f32, opts: &DisplayOptions, out: &mut Vec<Draw>) {
    let own = o.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    match o {
        InlineObject::Image { media, crop, adjust, geometry, stroke, effects, .. } => {
            spun(own, rect, picture_draw(doc, rect, media, crop, adjust, geometry, stroke, effects, alpha), out)
        }
        InlineObject::Shape { kind, geometry, fill, stroke, effects, .. } => {
            let effects = effects_in(effects, own.within(outer));
            let ink = ink_in(o, rect);
            let look = Look { kind: *kind, geometry, fill, stroke, effects: &effects, ink: &ink };
            let mut items = Vec::new();
            shape_draws(&doc.palette(), drawn_rect(o, rect), &look, opts, &mut items);
            spun(own, rect, items, out)
        }
        InlineObject::Group { .. } => {
            let mut members = Vec::new();
            for ([x, y, w, h], c) in o.group_rects(rect.x, rect.y, rect.w, rect.h) {
                object_draws(doc, c, Rect::new(x, y, w, h), own.within(outer), alpha, opts, &mut members);
            }
            spun(own, rect, members, out)
        }
        // A chart or diagram member of a group.
        InlineObject::Graphic { graphic, alt, .. } => {
            let mut draws = Vec::new();
            spun(own, rect, graphic_draws(doc, graphic, rect, alpha, opts.placeholders), &mut draws);
            out.push(Draw::Figure { alt: alt.clone(), kind: graphic.kind, draws })
        }
        _ => {}
    }
}

/// A shape's `effects` as drawn turned by `spin` (all the turns it is drawn inside): glows and
/// soft edges turn with the shape, and so does a shadow's offset when it rotates with the shape
/// (`rotWithShape`); one that doesn't keeps its direction on the page, so its angle is turned back.
pub(crate) fn effects_in(effects: &Effects, spin: Spin) -> Effects {
    let mut e = effects.clone();
    if let Some(s) = e.shadow.as_mut().filter(|s| !s.rotate_with_shape && !spin.is_identity()) {
        let a = (s.angle as f32).to_radians();
        let (dx, dy) = spin.unapply(0.0, 0.0, a.cos(), a.sin());
        s.angle = f64::from(kition_doc_geom::normalize_degrees(dy.atan2(dx).to_degrees()));
    }
    e
}

/// An ink object's strokes with their points in `rect`'s coordinates from its top-left corner
/// (its stored points are in its own `w` × `h` frame, which `rect` may scale, as a group does).
pub fn ink_in(o: &InlineObject, rect: Rect) -> Vec<InkStroke> {
    let InlineObject::Shape { kind: DrawingKind::Ink, ink, w, h, .. } = o else { return Vec::new() };
    let scale = |to: f32, from: f32| if from > 0.0 && (to / from).is_finite() { f64::from(to / from) } else { 1.0 };
    let (sx, sy) = (scale(rect.w, *w), scale(rect.h, *h));
    ink.iter().map(|s| InkStroke { points: s.points.iter().map(|p| [p[0] * sx, p[1] * sy, p[2]]).collect(), ..s.clone() }).collect()
}

/// Where inline object `obj` is drawn, given its cluster's box (`adv` × `obj_h` standing on the
/// baseline at `cx`): inside the room kept for its effects.
/// A rotated one's unrotated frame, where that stands in the room it takes.
pub(crate) fn inline_rect(obj: Option<&InlineObject>, cx: f32, base: f32, adv: f32, obj_h: f32) -> Rect {
    let frame = obj.and_then(InlineObject::frame);
    let [l, t, r, b] = frame.map_or([0.0; 4], |(_, _, float)| float.effect_extent());
    let room = Rect::new(cx + l, base - obj_h + t, (adv - l - r).max(0.0), (obj_h - t - b).max(0.0));
    let Some((w, h, float)) = frame.filter(|(_, _, f)| f.rot != 0.0) else { return room };
    turned_rect(float, (w, h), cx, base - obj_h)
}

/// [`inline_rect`] of object `index` of the paragraph laid out as `pl`, in which a text box may take its text's
/// size.
#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_rect_of(pl: &ParaLayout, index: usize, obj: Option<&InlineObject>, cx: f32, base: f32, adv: f32, obj_h: f32) -> Rect {
    let fitted = pl.fitted.iter().find(|(k, ..)| *k == index).map(|(_, w, h)| (*w, *h));
    match (fitted, obj.and_then(InlineObject::frame)) {
        (Some(size), Some((_, _, float))) if float.rot != 0.0 => turned_rect(float, size, cx, base - obj_h),
        _ => inline_rect(obj, cx, base, adv, obj_h),
    }
}

/// The frame, before it is turned, of an object `w` x `h` whose room starts at (`x`, `y`).
fn turned_rect(float: &Float, (w, h): (f32, f32), x: f32, y: f32) -> Rect {
    let (w, h) = (kition_doc_geom::finite(w).clamp(1.0, MAX_OBJECT), kition_doc_geom::finite(h).clamp(1.0, MAX_OBJECT));
    let [left, top, ..] = float.room(w, h);
    Rect::new(x + left, y + top, w, h)
}

/// Characters that stand upright in vertical (top-to-bottom) text, a table
/// cell's vertical text included: Chinese and Japanese characters, their punctuation and full-width forms,
/// and Hangul. Latin letters and digits lie on their side.
fn stands_upright(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF // Hangul jamo
        | 0x2E80..=0x2FDF // CJK radicals, Kangxi radicals
        | 0x3000..=0x303F // CJK symbols and punctuation
        | 0x3040..=0x30FF // hiragana, katakana
        | 0x3100..=0x31FF // bopomofo, Hangul compatibility jamo, kana extensions
        | 0x3200..=0x33FF // enclosed CJK, compatibility
        | 0x3400..=0x4DBF // CJK extension A
        | 0x4E00..=0x9FFF // CJK unified ideographs
        | 0xA960..=0xA97F // Hangul jamo extended A
        | 0xAC00..=0xD7FF // Hangul syllables, jamo extended B
        | 0xF900..=0xFAFF // CJK compatibility ideographs
        | 0xFE30..=0xFE4F // CJK compatibility forms
        | 0xFF01..=0xFF60 // full-width forms
        | 0xFFE0..=0xFFE6 // full-width signs
        | 0x20000..=0x3134F // CJK extensions B-G
    )
}

/// Text in a cell turned top-to-bottom, with the characters that stand upright in vertical text
/// (see [`stands_upright`]) turned back a quarter about the middle of their em box, each its own
/// run; the rest stays in its runs, lying along the line.
/// A run set across a vertical line (`w:eastAsianLayout w:vert`): its letters side by side,
/// squeezed into one em, turned back a quarter about the middle of the room it takes along the line
/// (`along`, from `x`) so they read across the column.
fn across_line(run: Draw, x: f32, along: f32) -> Draw {
    let Draw::Glyphs { face, size, horizontal_scale, mut glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges } = run else {
        return run;
    };
    let k = size / face.upem.max(1.0) as f32 * horizontal_scale;
    let natural: f32 = glyphs.iter().map(|(gid, _, _)| face.advance(*gid) as f32 * k).sum();
    let squeeze = if natural > size { size / natural } else { 1.0 };
    let base = glyphs.first().map_or(0.0, |g| g.2);
    let mut gx = x + (along - natural * squeeze) / 2.0;
    for g in &mut glyphs {
        let adv = face.advance(g.0) as f32 * k * squeeze;
        (g.1, g.2) = (gx, base);
        gx += adv;
    }
    let run =
        Draw::Glyphs { face, size, horizontal_scale: horizontal_scale * squeeze, glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges };
    // The em box stands from 0.88 em above the baseline to 0.12 em below it (as upright letters').
    Draw::Rotated { cx: x + along / 2.0, cy: base - 0.38 * size, spin: Spin::new(270.0, false, false), items: vec![run] }
}

fn upright_east_asian(items: Vec<Draw>) -> Vec<Draw> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Draw::Glyphs { face, size, horizontal_scale, glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges } = item else {
            out.push(item);
            continue;
        };
        let upright = |i: usize| ranges.get(i).and_then(|r| text.get(r.clone())).is_some_and(|t| t.chars().next().is_some_and(stands_upright));
        if ranges.len() != glyphs.len() || !(0..glyphs.len()).any(upright) {
            out.push(Draw::Glyphs { face, size, horizontal_scale, glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges });
            continue;
        }
        let k = size / face.upem.max(1.0) as f32;
        let run = |picked: Vec<usize>| {
            let mut sub = String::new();
            let mut sub_ranges = Vec::with_capacity(picked.len());
            for &i in &picked {
                let piece = ranges.get(i).and_then(|r| text.get(r.clone())).unwrap_or_default();
                sub_ranges.push(sub.len()..sub.len() + piece.len());
                sub.push_str(piece);
            }
            Draw::Glyphs {
                face,
                size,
                horizontal_scale,
                glyphs: picked.iter().filter_map(|&i| glyphs.get(i).copied()).collect(),
                color,
                alpha,
                synth_bold,
                synth_italic,
                text: sub,
                link: link.clone(),
                ranges: sub_ranges,
            }
        };
        let lying: Vec<usize> = (0..glyphs.len()).filter(|i| !upright(*i)).collect();
        if !lying.is_empty() {
            out.push(run(lying));
        }
        for (i, &(gid, gx, gy)) in glyphs.iter().enumerate() {
            if !upright(i) {
                continue;
            }
            let adv = face.advance(gid) as f32 * k * horizontal_scale;
            // The em box stands from 0.88 em above the baseline to 0.12 em below it.
            let (cx, cy) = (gx + adv / 2.0, gy - 0.38 * size);
            out.push(Draw::Rotated { cx, cy, spin: Spin::new(270.0, false, false), items: vec![run(vec![i])] });
        }
    }
    out
}
