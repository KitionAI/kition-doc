//! Kition Doc document model.
//!
//! A [`Document`] holds the main story (`body`) and secondary stories (`parts`: headers,
//! footers, notes, comments, text boxes). A story is a list of [`Block`]s: paragraphs and tables;
//! table cells hold block lists of their own. Blocks are `Arc`-shared, so cloning a document is
//! cheap (undo snapshots, handing a frozen copy to the renderer) and edits copy only what they
//! touch (`Arc::make_mut`).
//!
//! Positions ([`Pos`]) name a story, a [`Path`] to a paragraph and a byte offset in it. Paths
//! compare in document order.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod bidi;
pub mod color;
pub mod controls;
pub mod docprops;
pub mod drawing;
pub mod edit;
pub mod effects;
pub mod encoding;
pub mod fields;
pub mod graphic;
pub mod ids;
pub mod numbering;
pub mod outline;
pub mod para;
pub mod props;
pub mod resolve;
pub mod run_marks;
mod search;
pub mod section;
mod stored;
pub mod styles;
pub mod table;
pub mod text_look;
pub mod theme;
mod word_count;
pub mod words;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use color::{Color, ColorKept, Palette};
pub use fields::{FieldRange, ListField};
pub use numbering::{ListKind, Numbering};
pub use para::{InlineObject, Paragraph, Run, field_code_runs};
pub use props::{Align, CharProps, ContentControl, ControlKind, ControlOption, ParaProps, Rgb, Wrapper, WrapperKind};
pub use section::SectionProps;
pub use styles::{Style, StyleKind, StyleSheet};
pub use table::{Cell, Row, Table};

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum DocError {
    #[error("offset {0} is not a character boundary in the paragraph")]
    BadOffset(usize),
    #[error("no paragraph at {0}")]
    BadPath(String),
    #[error("no story {0:?}")]
    BadStory(StoryRef),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, DocError>;

/// A block in a story. (Blocks are always behind an `Arc`, so the size difference is fine.)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Block {
    /// Stored with `kind: "paragraph"`.
    #[serde(rename = "paragraph")]
    Para(Paragraph),
    Table(Table),
}

impl Block {
    pub fn as_para(&self) -> Option<&Paragraph> {
        match self {
            Block::Para(p) => Some(p),
            Block::Table(_) => None,
        }
    }
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Block::Table(t) => Some(t),
            Block::Para(_) => None,
        }
    }
}

pub type Blocks = Vec<Arc<Block>>;

/// Tables inside tables go this many levels deep: a deeper one in a file is read as its text, and
/// what goes through a document's tables goes as deep.
pub const MAX_TABLE_DEPTH: usize = 24;

/// Text boxes inside text boxes count (and show) this many levels deep.
pub const MAX_TEXT_BOX_DEPTH: usize = 4;

/// Equations are numbered from here up (`Document::assign_object_ids`), apart from the drawing
/// objects' and pictures' numbers, which a file keeps (`wp:docPr/@id`) and new ones take from 1.
pub const EQUATION_IDS: u32 = 1_000_000;

/// Bounds the work of expanding text boxes inside text boxes (layout, walks, saving), whatever a
/// document says: a box isn't expanded inside itself, nesting stops at [`MAX_TEXT_BOX_DEPTH`], and
/// an outermost box expands at most [`BoxBudget::MAX_NESTED`] boxes inside it. (A box whose
/// shapes all show that same box, or chains of boxes each showing the next many times, would
/// otherwise grow exponentially.) Outermost boxes aren't capped: their number is the document's
/// (or its pages', for headers), so the work stays linear and no box is left blank for budget.
#[derive(Debug, Default)]
pub struct BoxBudget {
    open: Vec<u32>,
    nested: usize,
    total: usize,
}

impl BoxBudget {
    /// Boxes expanded inside one outermost box.
    pub const MAX_NESTED: usize = 64;

    /// Start expanding text box story `id`; false if it mustn't be (pair a true with `leave`).
    pub fn enter(&mut self, id: u32) -> bool {
        if self.open.contains(&id) || self.open.len() >= MAX_TEXT_BOX_DEPTH {
            return false;
        }
        if self.open.is_empty() {
            self.nested = 0;
        } else if self.nested >= Self::MAX_NESTED {
            return false;
        } else {
            self.nested += 1;
        }
        self.total += 1;
        self.open.push(id);
        true
    }

    /// Done expanding the box last entered.
    pub fn leave(&mut self) {
        self.open.pop();
    }

    /// Boxes expanded so far.
    pub fn total(&self) -> usize {
        self.total
    }
}

thread_local! {
    static TOOL_ID_PASSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times [`Document::ensure_tool_ids`] went over a document on this thread (the guard
/// tests count it per command).
#[doc(hidden)]
pub fn tool_id_passes() -> u64 {
    TOOL_ID_PASSES.with(std::cell::Cell::get)
}

pub fn para_block(p: Paragraph) -> Arc<Block> {
    Arc::new(Block::Para(p))
}

/// Which story a position is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum StoryRef {
    #[default]
    Body,
    Part(u32),
}

/// Path to a paragraph: `[block]` in a story, `[block, row, cell, block]` inside a table cell,
/// three more indexes per nesting level. Lexicographic order = document order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub struct Path(pub Vec<u32>);

impl Path {
    pub fn top(i: usize) -> Path {
        Path(vec![i as u32])
    }
    /// The block index within its container.
    pub fn last(&self) -> usize {
        self.0.last().copied().unwrap_or(0) as usize
    }
    pub fn with_last(&self, i: usize) -> Path {
        let mut p = self.clone();
        if let Some(l) = p.0.last_mut() {
            *l = i as u32;
        }
        p
    }
    /// The container prefix (everything but the last index).
    pub fn parent(&self) -> &[u32] {
        self.0.split_last().map(|(_, r)| r).unwrap_or(&[])
    }
    /// Nesting depth (0 = top-level story block).
    pub fn depth(&self) -> usize {
        self.0.len().saturating_sub(1) / 3
    }
    /// The enclosing table cell (table block path, row, cell) if any.
    pub fn cell(&self) -> Option<(Path, usize, usize)> {
        if self.0.len() < 4 {
            return None;
        }
        let n = self.0.len();
        let t = Path(self.0.get(..n - 3)?.to_vec());
        Some((t, *self.0.get(n - 3)? as usize, *self.0.get(n - 2)? as usize))
    }
}

impl std::fmt::Display for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s: Vec<String> = self.0.iter().map(|i| i.to_string()).collect();
        write!(f, "{}", s.join("/"))
    }
}

/// A position in a document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub struct Pos {
    pub story: StoryRef,
    pub path: Path,
    pub off: usize,
}

impl Pos {
    pub fn new(story: StoryRef, path: Path, off: usize) -> Pos {
        Pos { story, path, off }
    }
    pub fn body(block: usize, off: usize) -> Pos {
        Pos { story: StoryRef::Body, path: Path::top(block), off }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    #[default]
    Header,
    Footer,
    Footnote,
    Endnote,
    Comment,
    TextBox,
}

/// A secondary story.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Part {
    pub kind: PartKind,
    pub blocks: Blocks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Comment {
    /// Who wrote it, as people see them (`w:author`).
    pub author: String,
    /// The writer's principal id in the shared document. An unnamed agent may also
    /// show this id as its name. A `.docx` supplies only the name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author_id: String,
    pub initials: String,
    /// ISO 8601.
    pub date: String,
    /// Reply to this comment id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<u32>,
    pub resolved: bool,
    /// `Document::parts` id of the comment text.
    pub part: u32,
    /// The `w14:paraId` of the comment's last paragraph in the file it was read from (eight hex
    /// digits), which `commentsExtended`, `commentsIds` and replies name it by; written back while
    /// it is still unique. Empty for comments made in Kition (the writer gives them one).
    #[serde(rename = "paragraphId", skip_serializing_if = "String::is_empty")]
    pub para_id: String,
    /// The comment's durable id (`w16cid:durableId` in `commentsIds.xml`, eight hex digits), which
    /// `commentsExtensible.xml` names it by. Empty when the file had none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub durable_id: String,
    /// When the comment was made, in UTC (`w16cex:dateUtc` in `commentsExtensible.xml`; `date` is
    /// the writer's local time). Empty when the file had none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date_utc: String,
    /// Its author is among the document's people (`people.xml`) as a person without an account
    /// (`w15:providerId="None"`): read so from the file, or written in Kition by someone the
    /// file does not list with an account. A save lists the author when the file does not yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_people: bool,
    /// The people the comment's text mentions (`@Name` in its text), in order. Kept in Kition's
    /// own part of a `.docx`; the text itself says `@Name` there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<Mention>,
    /// What the comment suggests its anchored text become (the first comment of a thread only).
    /// Kept in Kition's own part of a `.docx`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggest: Option<Suggestion>,
}

impl Comment {
    /// The numeric value of a valid durable id. Hex letter case does not matter.
    pub fn durable_key(&self) -> Option<u32> {
        let id = &self.durable_id;
        (id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(id, 16).ok())
            .flatten()
            .filter(|v| *v > 0 && *v < 0x8000_0000)
    }
}

/// A person a comment's text mentions: `@` and their `name` at `start` (UTF-16 units of the
/// comment's plain text, paragraphs joined by a line break), `length` units long.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Mention {
    /// Who: a principal id.
    pub person: String,
    /// The name the text shows after `@`.
    pub name: String,
    pub start: u32,
    pub length: u32,
}

impl Mention {
    /// Whether `body` (a comment's plain text) shows this mention: `@` and the name (letter case
    /// aside, KitCommon CM-C13), exactly `start` to `start + length` in UTF-16 units.
    pub fn fits(&self, body: &str) -> bool {
        let units: Vec<u16> = body.encode_utf16().collect();
        let (start, end) = (self.start as usize, self.start as usize + self.length as usize);
        !self.person.is_empty()
            && !self.name.is_empty()
            && end <= units.len()
            && units.get(start..end).is_some_and(|at| {
                String::from_utf16(at).is_ok_and(|text| text.strip_prefix('@').is_some_and(|name| name.to_lowercase() == self.name.to_lowercase()))
            })
    }
}

/// A suggested change of a comment thread's text: its anchored text (`quote`, as it was when the
/// suggestion was made) becomes `text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Suggestion {
    pub text: String,
    pub quote: String,
    /// `accepted` or `rejected` once it was; empty while it is open.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub outcome: String,
}

/// A document's comments by id. A document is copied for every undo step and comments rarely
/// change, so the copies share one map until one of them changes it (`DerefMut` copies it then).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Comments {
    /// Keyed by the comment's local id (the bridge writes each as its own `Comment` object).
    by_id: Arc<BTreeMap<u32, Comment>>,
}

impl std::ops::Deref for Comments {
    type Target = BTreeMap<u32, Comment>;
    fn deref(&self) -> &Self::Target {
        &self.by_id
    }
}

impl std::ops::DerefMut for Comments {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.by_id)
    }
}

impl PartialEq for Comments {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.by_id, &other.by_id) || self.by_id == other.by_id
    }
}

impl std::fmt::Debug for Comments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.by_id.fmt(f)
    }
}

impl From<BTreeMap<u32, Comment>> for Comments {
    fn from(map: BTreeMap<u32, Comment>) -> Self {
        Self { by_id: Arc::new(map) }
    }
}

impl FromIterator<(u32, Comment)> for Comments {
    fn from_iter<I: IntoIterator<Item = (u32, Comment)>>(iter: I) -> Self {
        Self { by_id: Arc::new(iter.into_iter().collect()) }
    }
}

impl<'a> IntoIterator for &'a Comments {
    type Item = (&'a u32, &'a Comment);
    type IntoIter = std::collections::btree_map::Iter<'a, u32, Comment>;
    fn into_iter(self) -> Self::IntoIter {
        self.by_id.iter()
    }
}

impl<'a> IntoIterator for &'a mut Comments {
    type Item = (&'a u32, &'a mut Comment);
    type IntoIter = std::collections::btree_map::IterMut<'a, u32, Comment>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::make_mut(&mut self.by_id).iter_mut()
    }
}

impl IntoIterator for Comments {
    type Item = (u32, Comment);
    type IntoIter = std::collections::btree_map::IntoIter<u32, Comment>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.by_id).into_iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RevisionKind {
    #[default]
    Insert,
    Delete,
    Format,
}

/// A tracked change's kind, author and time. Stored as `{kind, author, created}`, `created` the
/// time it was made (ISO 8601), left out when the file gave none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Revision {
    pub kind: RevisionKind,
    pub author: String,
    #[serde(rename = "created", skip_serializing_if = "String::is_empty")]
    pub date: String,
}

/// A bibliography source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    /// Unique tag cited by CITATION fields.
    pub tag: String,
    /// What it is, one of [`Source::KINDS`].
    pub kind: String,
    /// "Last, First; Last, First"
    pub author: String,
    pub title: String,
    pub year: String,
    pub publisher: String,
    pub city: String,
    pub journal: String,
    pub volume: String,
    pub pages: String,
    pub url: String,
}

impl Source {
    /// The words `kind` takes.
    pub const KINDS: [&str; 6] = ["book", "article", "website", "report", "film", "other"];

    /// The kind of a source given without one: what is in a journal is an article, what has an
    /// address and no publisher a website, and the rest a book.
    pub fn likely_kind(&self) -> &'static str {
        if !self.journal.is_empty() {
            "article"
        } else if !self.url.is_empty() && self.publisher.is_empty() {
            "website"
        } else {
            "book"
        }
    }
}

/// A custom document property as a `.docx` types it (`docProps/custom.xml`), kept to write the
/// file back unchanged ([`docprops`]); what people and agents read is `Document::properties`'
/// `custom`. Citation managers keep their per-document preferences here (Zotero:
/// `ZOTERO_PREF_1`, `ZOTERO_PREF_2`…).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomProp {
    pub name: String,
    /// OOXML variant type: `lpwstr`, `i4`, `r8`, `bool`, `filetime`…, or `raw` when `value` is
    /// the property's XML content kept verbatim (vectors, blobs).
    pub kind: String,
    pub value: String,
}

/// `SOURCE_DATE_EPOCH` (seconds since 1970, the reproducible-builds convention), when it is set
/// to a whole number: the time a headless build uses instead of the clock, so documents it saves
/// (core properties' created and modified times, comment and revision dates, date fields) and
/// PDFs it exports are the same bytes on every run. `None` on the web, which has no environment.
pub fn source_date_epoch() -> Option<u64> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("SOURCE_DATE_EPOCH").ok().as_deref().and_then(parse_source_date_epoch)
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// A `SOURCE_DATE_EPOCH` value: a non-negative whole number of seconds, else `None` (ignored).
pub fn parse_source_date_epoch(value: &str) -> Option<u64> {
    let value = value.trim();
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())).then(|| value.parse().ok()).flatten()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub track_changes: bool,
    /// Default tab stop interval, points.
    pub default_tab: f32,
    pub even_odd_headers: bool,
    pub mirror_margins: bool,
    pub auto_hyphenation: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_color: Option<Color>,
    /// The page colour blends into a second colour across the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_gradient: Option<PageGradient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watermark: Option<Watermark>,
    pub footnote_format: section::NumFormat,
    pub endnote_format: section::NumFormat,
    /// Where footnote and endnote numbers start, in the sections that do not say.
    #[serde(skip_serializing_if = "section::NoteNumbering::is_unset")]
    pub footnote_numbering: section::NoteNumbering,
    #[serde(skip_serializing_if = "section::NoteNumbering::is_unset")]
    pub endnote_numbering: section::NoteNumbering,
    /// How citations and the bibliography are written: `apa`, `mla`, `chicago` or `ieee`. `None`
    /// when nobody chose one, or the file names another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<String>,
    /// Word compatibility mode the document is laid out in (`compatibilityMode`): 15 for Word
    /// 2013 and later, which places a table's border at the margin rather than its text and lets
    /// justified lines shrink their spaces to fit more text.
    pub compat_mode: u32,
    /// Drawing grid spacing in points, across and down (View › Gridlines); ECMA-376's default is 1/8 inch.
    /// Stored as `gridHorizontal` and `gridVertical`.
    #[serde(rename = "gridHorizontal")]
    pub grid_h: f32,
    #[serde(rename = "gridVertical")]
    pub grid_v: f32,
    /// Equation options (`m:mathPr`), when the document has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub math: Option<kition_office_core::math::MathProps>,
    /// Legacy layout options of `w:compat` the document turns on (`spaceForUL`, `useFELayout`,
    /// `balanceSingleByteDoubleByteWidth`…), by element name in file order. Kept for round trip.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub compat_flags: Vec<String>,
    /// `w:characterSpacingControl`: how East Asian punctuation is compressed
    /// (`compressPunctuation`, `compressPunctuationAndJapaneseKana`). `None` = `doNotCompress`.
    /// Stored as `punctuationCompression`.
    #[serde(rename = "punctuationCompression", skip_serializing_if = "Option::is_none")]
    pub char_spacing: Option<String>,
    /// `w:themeFontLang`: the languages the theme's fonts are picked for, stored as
    /// `themeFontLanguages`. Kept for round trip.
    #[serde(rename = "themeFontLanguages", skip_serializing_if = "Option::is_none")]
    pub theme_font_lang: Option<ThemeFontLang>,
    /// Font-table character sets, used when a declared family is unavailable.
    /// None leaves an opaque original table intact; an empty map explicitly clears its sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_charsets: Option<BTreeMap<String, u8>>,
    /// Font-table PANOSE classifications (`w:panose1`: ten bytes as twenty hex digits), used with
    /// the character sets when a declared family is unavailable. Derived from the font table kept
    /// among the document's parts, which is what is stored (`kition_doc_docx::font_panoses`).
    #[serde(skip)]
    pub font_panoses: Option<BTreeMap<String, String>>,
}

pub const MAX_FONT_DECLARATIONS: usize = 4096;

impl Settings {
    /// The PANOSE classification the font table declares for `family`.
    pub fn font_panose(&self, family: &str) -> Option<&str> {
        let panoses = self.font_panoses.as_ref()?;
        panoses
            .get(family)
            .or_else(|| panoses.iter().take(MAX_FONT_DECLARATIONS).find(|(name, _)| name.eq_ignore_ascii_case(family)).map(|(_, value)| value))
            .map(String::as_str)
    }

    pub fn font_charset(&self, family: &str) -> Option<u8> {
        let charsets = self.font_charsets.as_ref()?;
        charsets
            .get(family)
            .copied()
            .or_else(|| charsets.iter().take(MAX_FONT_DECLARATIONS).find(|(name, _)| name.eq_ignore_ascii_case(family)).map(|(_, value)| *value))
    }
}

/// The languages a document's theme fonts are picked for (`w:themeFontLang`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThemeFontLang {
    /// Latin text (`w:val`), e.g. `en-US`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latin: Option<String>,
    /// East Asian text (`w:eastAsia`), e.g. `zh-CN`; stored as `eastAsian`.
    #[serde(rename = "eastAsian", skip_serializing_if = "Option::is_none")]
    pub east_asia: Option<String>,
    /// Complex-script text (`w:bidi`), e.g. `ar-SA`; stored as `complexScript`.
    #[serde(rename = "complexScript", skip_serializing_if = "Option::is_none")]
    pub bidi: Option<String>,
}

/// Word's compatibility mode for documents that don't state one.
pub const LEGACY_COMPAT_MODE: u32 = 12;

/// The compatibility mode of documents Kition Doc creates (ECMA-376 compatibility mode 15).
pub const COMPAT_MODE_CURRENT: u32 = 15;

/// ECMA-376 §17.15.1.44/45: 180 twentieths of a point when a document doesn't say.
pub const DEFAULT_GRID: f32 = 9.0;

/// A page background blending from the page colour to a second colour (a `.docx` background's
/// gradient fill), kept as written: the second colour (`#RRGGBB`, or the page colour lightened or
/// darkened, `fill lighten(N)` / `fill darken(N)`), the angle in degrees and the focus in percent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PageGradient {
    pub color2: String,
    pub angle: f32,
    pub focus: f32,
}

impl PageGradient {
    /// The second colour against page colour `base`.
    pub fn second(&self, base: Rgb) -> Rgb {
        let spec = self.color2.trim();
        let amount = |name: &str| {
            spec.strip_prefix("fill")
                .map(str::trim)
                .and_then(|rest| rest.strip_prefix(name))
                .and_then(|rest| rest.trim().strip_prefix('('))
                .and_then(|rest| rest.split(')').next())
                .and_then(|n| n.trim().parse::<f32>().ok())
                .map(|n| n.clamp(0.0, 255.0) / 255.0)
        };
        let each = |f: &dyn Fn(u8) -> f32| Rgb(f(base.0).round() as u8, f(base.1).round() as u8, f(base.2).round() as u8);
        if let Some(k) = amount("lighten") {
            each(&|c| 255.0 - (255.0 - f32::from(c)) * k)
        } else if let Some(k) = amount("darken") {
            each(&|c| f32::from(c) * k)
        } else {
            Rgb::parse(spec.trim_start_matches('#')).unwrap_or(base)
        }
    }

    /// The gradient over a `w` x `h` page from page colour `base`. It runs along the angle in the
    /// page's own proportions (corner to corner at ±45 and ±135 degrees), from the page colour to
    /// the second one, easing out as a quarter sine wave; a focus of 0 runs it the other way.
    pub fn over(&self, base: Rgb, w: f32, h: f32) -> drawing::Gradient {
        let a = self.angle.to_radians();
        let (du, dv) = (-a.sin(), -a.cos());
        let (w, h) = (w.max(1.0), h.max(1.0));
        let angle = (dv / h).atan2(du / w).to_degrees();
        let (from, to) = if self.focus < 50.0 { (self.second(base), base) } else { (base, self.second(base)) };
        let mix = |k: f32| {
            let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
            Rgb(m(from.0, to.0), m(from.1, to.1), m(from.2, to.2))
        };
        let stops = (0..10)
            .map(|i| {
                let t = i as f32 / 9.0;
                let k =
                    if self.focus < 50.0 { 1.0 - ((1.0 - t) * std::f32::consts::FRAC_PI_2).sin() } else { (t * std::f32::consts::FRAC_PI_2).sin() };
                drawing::GradientStop { pos: f64::from(t), color: mix(k).into() }
            })
            .collect();
        drawing::Gradient { stops, angle: f64::from(angle), path: None, focus: [0.5; 4], scaled: false, tile_rect: None, rotate_with_shape: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watermark {
    pub text: String,
    #[serde(rename = "fontFamily")]
    pub font: String,
    pub color: Color,
    pub diagonal: bool,
    pub semitransparent: bool,
}

impl Default for Watermark {
    fn default() -> Self {
        Watermark { text: "DRAFT".into(), font: styles::BODY_FONT.into(), color: Rgb(0xC0, 0xC0, 0xC0).into(), diagonal: true, semitransparent: true }
    }
}

impl Watermark {
    /// How far a diagonal watermark is turned, in degrees clockwise.
    pub const TURN: f32 = 315.0;

    /// The box the text is stretched to fill, width and height in points, in a text area of
    /// `area_w` by `area_h`: as wide as fits, a diagonal one with its corners on the area's sides.
    /// It goes by the number of characters and not by a font's widths, so that a document's file
    /// and its pages say the same.
    pub fn frame(&self, area_w: f32, area_h: f32) -> (f32, f32) {
        // A letter is a third as wide as the box is high, an East Asian character as wide as it
        // is high; the box is never higher than wide.
        let units: f32 = self.text.trim().chars().map(|c| if is_wide(c) { 3.0 } else { 1.0 }).sum();
        let ratio = 3.0 / units.max(3.0);
        let (area_w, area_h) = (area_w.max(1.0), area_h.max(1.0));
        let width = if self.diagonal { area_w.min(area_h) * std::f32::consts::SQRT_2 / (1.0 + ratio) } else { area_w.min(area_h / ratio) };
        (width, width * ratio)
    }

    /// How much of the watermark's colour covers what is under it.
    pub fn opacity(&self) -> f32 {
        if self.semitransparent { 0.5 } else { 1.0 }
    }
}

/// A character as wide as it is high: Chinese, Japanese and Korean, and the full-width forms.
fn is_wide(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}

pub use kition_kdm::color::SchemeSlot;
pub use kition_office_core::stored::{ColorMap, DocProps, PropValue, Theme};

/// Kition Doc's theme for new documents: "Classic", [`THEME_COLORS`], the built-in heading and
/// body fonts.
pub fn default_theme() -> Theme {
    let mut theme = Theme { name: "Classic".into(), ..Default::default() };
    for (slot, c) in SchemeSlot::SCHEME.iter().zip(THEME_COLORS) {
        theme.colors.set(*slot, kition_kdm::color::Color::rgb(c.into()));
    }
    theme.fonts.major.latin = styles::HEADING_FONT.into();
    theme.fonts.minor.latin = styles::BODY_FONT.into();
    theme
}

impl Document {
    /// The theme's twelve colours, in scheme order (dk1 lt1 dk2 lt2 accent1..6 hlink folHlink).
    pub fn theme_colors(&self) -> Vec<Rgb> {
        theme_colors(&self.theme)
    }
    /// The theme colours this document's colours resolve against (its theme and colour map).
    pub fn palette(&self) -> Palette {
        Palette::new(&self.theme, &self.color_map)
    }
    /// Sets the theme colour at `index` in scheme order.
    pub fn set_theme_color(&mut self, index: usize, c: Rgb) {
        if let Some(slot) = SchemeSlot::SCHEME.get(index) {
            self.theme.colors.set(*slot, kition_kdm::color::Color::rgb(c.into()));
        }
    }
    /// The theme's heading (major) Latin font.
    pub fn major_font(&self) -> &str {
        &self.theme.fonts.major.latin
    }
    /// The theme's body (minor) Latin font.
    pub fn minor_font(&self) -> &str {
        &self.theme.fonts.minor.latin
    }
}

/// The colours of `theme` in scheme order.
pub fn theme_colors(theme: &Theme) -> Vec<Rgb> {
    SchemeSlot::SCHEME.iter().map(|slot| theme.colors.rgb(*slot).map_or(Rgb::BLACK, Rgb::from)).collect()
}

/// Our default theme colours.
pub const THEME_COLORS: [Rgb; 12] = {
    // The default Office theme the kits share (`kition_office_core::drawingml::THEME`).
    let t = kition_office_core::drawingml::THEME;
    let mut out = [Rgb(0, 0, 0); 12];
    let mut i = 0;
    while i < 12 {
        out[i] = Rgb(t[i].0, t[i].1, t[i].2);
        i += 1;
    }
    out
};

impl Default for Settings {
    fn default() -> Self {
        Settings {
            track_changes: false,
            default_tab: 36.0,
            even_odd_headers: false,
            mirror_margins: false,
            auto_hyphenation: false,
            page_color: None,
            page_gradient: None,
            watermark: None,
            footnote_format: section::NumFormat::Decimal,
            endnote_format: section::NumFormat::LowerRoman,
            footnote_numbering: section::NoteNumbering::default(),
            endnote_numbering: section::NoteNumbering::default(),
            citation_style: None,
            protection: None,
            compat_mode: COMPAT_MODE_CURRENT,
            grid_h: DEFAULT_GRID,
            grid_v: DEFAULT_GRID,
            math: None,
            compat_flags: Vec::new(),
            char_spacing: None,
            theme_font_lang: None,
            font_charsets: None,
            font_panoses: None,
        }
    }
}

/// `Document::passthrough` key for the settings Kition Doc does not model (document variables,
/// revision save ids, the colour scheme mapping, compatibility settings, view options…), kept as
/// their XML and written back in schema order around the modelled ones. Not a package part.
pub const SETTINGS_KEPT: &str = "kition-doc:settings.kept";

/// A document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Document {
    pub body: Blocks,
    /// Properties of the last section (OOXML's body-level `w:sectPr`).
    pub last_section: SectionProps,
    pub parts: BTreeMap<u32, Part>,
    pub styles: StyleSheet,
    pub numbering: Numbering,
    pub comments: Comments,
    pub revisions: Vec<Revision>,
    pub settings: Settings,
    /// The document's properties (title, author, dates, custom properties): the shared
    /// `kition_office_core::stored::DocProps` (KitCommon CM-P1).
    pub properties: DocProps,
    /// Bibliography sources (References › Manage Sources).
    pub sources: Vec<Source>,
    /// The custom properties as the `.docx` typed them, in file order, kept while
    /// `properties.custom` would not write them back the same ([`docprops`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_props_kept: Vec<CustomProp>,
    /// The document's theme (`word/theme/theme1.xml`): its colours, fonts and format scheme, the
    /// shared Office type (`kition_office_core::stored::Theme`).
    pub theme: Theme,
    /// Which scheme colour each mapped slot stands for (`w:clrSchemeMapping`).
    pub color_map: ColorMap,
    /// Embedded media (images) by key.
    #[serde(skip)]
    pub media: BTreeMap<String, Arc<Vec<u8>>>,
    /// Source-format parts we keep verbatim for round-trip (e.g. custom XML), by part name.
    #[serde(skip)]
    pub passthrough: BTreeMap<String, Arc<Vec<u8>>>,
    /// Those of [`Document::media`] and [`Document::passthrough`] whose bytes are not here.
    #[serde(skip)]
    pub not_here: NotHere,
}

/// The pictures and the kept parts a document names and has no bytes of (the host has not handed them
/// over, or has not got them). Each is empty in the document, and here is, by its key there, what the
/// KDM state says of it: its asset reference, `mime` and a part's `rels`. It is written as that, for
/// the reference to no bytes at all would be the end of it. An entry says nothing once there are bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotHere {
    pub media: BTreeMap<String, serde_json::Value>,
    pub parts: BTreeMap<String, serde_json::Value>,
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    /// A blank document: one empty Normal paragraph, Letter, built-in styles.
    pub fn new() -> Self {
        Document {
            body: vec![para_block(Paragraph::new())],
            last_section: SectionProps::default(),
            parts: BTreeMap::new(),
            styles: StyleSheet::builtin(),
            numbering: Numbering::default(),
            comments: Comments::default(),
            revisions: Vec::new(),
            settings: Settings::default(),
            properties: DocProps::default(),
            sources: Vec::new(),
            custom_props_kept: Vec::new(),
            theme: default_theme(),
            color_map: ColorMap::default(),
            media: BTreeMap::new(),
            passthrough: BTreeMap::new(),
            not_here: NotHere::default(),
        }
    }

    /// What the KDM state says of picture `key`, whose bytes are not here ([`NotHere`]).
    pub fn picture_not_here(&self, key: &str) -> Option<&serde_json::Value> {
        self.media.get(key).filter(|bytes| bytes.is_empty()).and(self.not_here.media.get(key))
    }

    /// What the KDM state says of kept part `key`, whose bytes are not here ([`NotHere`]).
    pub fn part_not_here(&self, key: &str) -> Option<&serde_json::Value> {
        self.passthrough.get(key).filter(|bytes| bytes.is_empty()).and(self.not_here.parts.get(key))
    }

    /// A document from plain text, one paragraph per line.
    pub fn from_text(text: &str) -> Self {
        let mut d = Document::new();
        d.body = text.split('\n').map(|l| para_block(Paragraph::with_text(l.trim_end_matches('\r'), CharProps::default()))).collect();
        d.ensure_nonempty();
        d
    }

    /// Every story must hold at least one paragraph, and every cell too.
    pub fn ensure_nonempty(&mut self) {
        fn fix(bl: &mut Blocks) {
            if !bl.iter().any(|b| matches!(**b, Block::Para(_))) || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
                bl.push(para_block(Paragraph::new()));
            }
            for b in bl.iter_mut() {
                if let Block::Table(t) = &**b {
                    let needs = t
                        .rows
                        .iter()
                        .any(|r| r.cells.iter().any(|c| c.blocks.is_empty() || matches!(c.blocks.last().map(|b| &**b), Some(Block::Table(_)))));
                    if needs && let Block::Table(t) = Arc::make_mut(b) {
                        for r in &mut t.rows {
                            for c in &mut r.cells {
                                fix_cell(&mut c.blocks);
                            }
                        }
                    }
                }
            }
        }
        fn fix_cell(bl: &mut Blocks) {
            if bl.is_empty() || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
                bl.push(para_block(Paragraph::new()));
            }
        }
        fix(&mut self.body);
        for p in self.parts.values_mut() {
            if p.blocks.is_empty() {
                p.blocks.push(para_block(Paragraph::new()));
            }
        }
    }

    /// Whether kerned text sets neighbouring full-width punctuation marks closer: always, unless a
    /// `.docx`'s settings say to kern Latin text only (`w:noPunctuationKerning`).
    pub fn kerns_punctuation(&self) -> bool {
        const LATIN_ONLY: &str = "<w:noPunctuationKerning";
        let kept = self.passthrough.get(SETTINGS_KEPT).and_then(|kept| std::str::from_utf8(kept).ok()).unwrap_or("");
        let Some((_, rest)) = kept.split_once(LATIN_ONLY) else { return true };
        let attributes = rest.split('>').next().unwrap_or("");
        ["\"0\"", "\"false\"", "\"off\""].iter().any(|off| attributes.contains(off))
    }

    pub fn story(&self, s: StoryRef) -> Option<&Blocks> {
        match s {
            StoryRef::Body => Some(&self.body),
            StoryRef::Part(id) => self.parts.get(&id).map(|p| &p.blocks),
        }
    }
    pub fn story_mut(&mut self, s: StoryRef) -> Result<&mut Blocks> {
        match s {
            StoryRef::Body => Ok(&mut self.body),
            StoryRef::Part(id) => self.parts.get_mut(&id).map(|p| &mut p.blocks).ok_or(DocError::BadStory(s)),
        }
    }

    /// The block list that contains the block at `path`.
    pub fn container(&self, s: StoryRef, path: &Path) -> Option<&Blocks> {
        let mut bl = self.story(s)?;
        let parent = path.parent();
        if !parent.len().is_multiple_of(3) {
            return None;
        }
        for ch in parent.chunks(3) {
            let [b, r, c] = ch else { return None };
            let Block::Table(t) = &**bl.get(*b as usize)? else { return None };
            bl = &t.rows.get(*r as usize)?.cells.get(*c as usize)?.blocks;
        }
        Some(bl)
    }

    pub fn container_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Blocks> {
        let bad = || DocError::BadPath(path.to_string());
        let parent: Vec<u32> = path.parent().to_vec();
        if !parent.len().is_multiple_of(3) {
            return Err(bad());
        }
        let mut bl = self.story_mut(s)?;
        for ch in parent.chunks(3) {
            let [b, r, c] = ch else { return Err(bad()) };
            let blk = bl.get_mut(*b as usize).ok_or_else(bad)?;
            let Block::Table(t) = Arc::make_mut(blk) else { return Err(bad()) };
            bl = &mut t.rows.get_mut(*r as usize).ok_or_else(bad)?.cells.get_mut(*c as usize).ok_or_else(bad)?.blocks;
        }
        Ok(bl)
    }

    pub fn block(&self, s: StoryRef, path: &Path) -> Option<&Block> {
        self.container(s, path)?.get(path.last()).map(|b| &**b)
    }

    pub fn para(&self, s: StoryRef, path: &Path) -> Option<&Paragraph> {
        self.block(s, path)?.as_para()
    }
    pub fn para_at(&self, p: &Pos) -> Option<&Paragraph> {
        self.para(p.story, &p.path)
    }

    pub fn para_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Paragraph> {
        let i = path.last();
        let bl = self.container_mut(s, path)?;
        match bl.get_mut(i).map(Arc::make_mut) {
            Some(Block::Para(p)) => Ok(p),
            _ => Err(DocError::BadPath(path.to_string())),
        }
    }

    pub fn table(&self, s: StoryRef, path: &Path) -> Option<&Table> {
        self.block(s, path)?.as_table()
    }
    pub fn table_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Table> {
        let i = path.last();
        let bl = self.container_mut(s, path)?;
        match bl.get_mut(i).map(Arc::make_mut) {
            Some(Block::Table(t)) => Ok(t),
            _ => Err(DocError::BadPath(path.to_string())),
        }
    }

    /// Paths of every paragraph in a story, in document order (tables descended, depth-limited).
    pub fn para_paths(&self, s: StoryRef) -> Vec<Path> {
        let mut out = Vec::new();
        if let Some(bl) = self.story(s) {
            walk(bl, &mut Vec::new(), &mut out, 0);
        }
        out
    }

    /// First and last positions of a story.
    pub fn start_of(&self, s: StoryRef) -> Pos {
        let path = self.para_paths(s).into_iter().next().unwrap_or_else(|| Path::top(0));
        Pos { story: s, path, off: 0 }
    }
    pub fn end_of(&self, s: StoryRef) -> Pos {
        let path = self.para_paths(s).pop().unwrap_or_else(|| Path::top(0));
        let off = self.para(s, &path).map(|p| p.len()).unwrap_or(0);
        Pos { story: s, path, off }
    }

    /// The position just after the shape that owns text box story `part` (body first, then the
    /// other parts), for leaving the text box.
    pub fn text_box_anchor(&self, part: u32) -> Option<Pos> {
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().filter(|k| **k != part).map(|k| StoryRef::Part(*k)));
        for story in stories {
            for path in self.para_paths(story) {
                let Some(p) = self.para(story, &path) else { continue };
                for off in p.object_offsets() {
                    if p.object_at(off).is_some_and(|o| o.text_boxes().contains(&part)) {
                        return Some(Pos { story, path, off: off + para::OBJ.len_utf8() });
                    }
                }
            }
        }
        None
    }

    /// The next / previous paragraph path in document order.
    pub fn next_para(&self, s: StoryRef, path: &Path) -> Option<Path> {
        let all = self.para_paths(s);
        let i = all.binary_search(path).ok()?;
        all.get(i + 1).cloned()
    }
    pub fn prev_para(&self, s: StoryRef, path: &Path) -> Option<Path> {
        let all = self.para_paths(s);
        let i = all.binary_search(path).ok()?;
        i.checked_sub(1).and_then(|j| all.get(j).cloned())
    }

    /// `p` with its offset read in characters (how commands write positions; comment markers are
    /// none), as the byte offset the document keeps, where a caret stands. A position naming no
    /// paragraph is kept as it is. Two of them as a range: [`Document::text_range`].
    pub fn pos_from_scalars(&self, p: Pos) -> Pos {
        match self.para_at(&p) {
            Some(para) => {
                let off = para.byte_of_scalar(p.off);
                Pos { off: if off > para.len() { off } else { para.caret_beside_comments(off) }, ..p }
            }
            None => p,
        }
    }

    /// `a` and `b` (in either order) as the ends of the text between them: the comment markers at
    /// either end are left outside, so what is done to the text is done inside or beside a comment
    /// and never to one end of it. With no character between them both are where `b` is.
    pub fn text_range(&self, a: &Pos, b: &Pos) -> (Pos, Pos) {
        let (first, last) = if a <= b { (a, b) } else { (b, a) };
        if first.story == last.story
            && first.path == last.path
            && self.para_at(first).is_some_and(|p| p.scalar_of_byte(first.off) == p.scalar_of_byte(last.off))
        {
            return (b.clone(), b.clone());
        }
        let start = Pos { off: self.para_at(first).map_or(first.off, |p| p.after_comment_markers(first.off)), ..first.clone() };
        let end = Pos { off: self.para_at(last).map_or(last.off, |p| p.before_comment_markers(last.off)), ..last.clone() };
        if a <= b { (start, end) } else { (end, start) }
    }

    /// `p` with its byte offset counted in characters, as readouts give positions.
    pub fn pos_to_scalars(&self, p: &Pos) -> Pos {
        match self.para_at(p) {
            Some(para) => Pos { off: para.scalar_of_byte(p.off), ..p.clone() },
            None => p.clone(),
        }
    }

    /// Clamp a position into the document (valid path, char boundary).
    pub fn clamp(&self, p: &Pos) -> Pos {
        if let Some(para) = self.para_at(p) {
            return Pos { story: p.story, path: p.path.clone(), off: para.clamp(p.off) };
        }
        let story = if self.story(p.story).is_some() { p.story } else { StoryRef::Body };
        let all = self.para_paths(story);
        let path = all.iter().rev().find(|q| **q <= p.path).or(all.first()).cloned().unwrap_or_else(|| Path::top(0));
        let off = self.para(story, &path).map(|q| q.clamp(p.off)).unwrap_or(0);
        Pos { story, path, off }
    }

    /// The whole text of a story, paragraphs separated by `\n` (tables: cells by `\t`).
    pub fn plain_text(&self, s: StoryRef) -> String {
        let mut out = String::new();
        if let Some(bl) = self.story(s) {
            text_of(bl, &mut out, 0);
        }
        if out.ends_with('\n') {
            out.pop();
        }
        out
    }

    /// Section properties in effect for each top-level body block (index → section number), and
    /// the list of sections.
    pub fn sections(&self) -> Vec<(usize, &SectionProps)> {
        let mut v = Vec::new();
        for (i, b) in self.body.iter().enumerate() {
            if let Block::Para(p) = &**b
                && let Some(s) = &p.section
            {
                v.push((i, &**s));
            }
        }
        v.push((self.body.len().saturating_sub(1), &self.last_section));
        v
    }

    /// The section that contains top-level body block `block` (index into `sections()`).
    pub fn section_index_of(&self, block: usize) -> usize {
        self.sections().iter().position(|(end, _)| block <= *end).unwrap_or(0)
    }

    /// Mutable section properties for the section containing body block `block`.
    pub fn section_mut(&mut self, block: usize) -> &mut SectionProps {
        let ends: Vec<usize> = self.sections().iter().map(|(e, _)| *e).collect();
        let idx = ends.iter().position(|e| block <= *e).unwrap_or(ends.len().saturating_sub(1));
        if idx + 1 < ends.len()
            && let Some(e) = ends.get(idx)
            && let Some(Block::Para(p)) = self.body.get_mut(*e).map(Arc::make_mut)
            && let Some(s) = p.section.as_mut()
        {
            return s;
        }
        &mut self.last_section
    }

    /// Allocate a new part id and insert the part.
    pub fn add_part(&mut self, kind: PartKind, blocks: Blocks) -> u32 {
        let id = self.parts.keys().next_back().map(|k| k + 1).unwrap_or(1);
        let mut part = Part { kind, blocks };
        if part.blocks.is_empty() {
            part.blocks.push(para_block(Paragraph::new()));
        }
        self.parts.insert(id, part);
        id
    }

    /// The body, then the text boxes, footnotes and endnotes it shows (nested ones too), in
    /// document order. Headers, footers, comments and stories nothing points at aren't included.
    pub fn counted_stories(&self) -> Vec<StoryRef> {
        self.reachable(vec![StoryRef::Body], false, &|o| match o {
            InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
            o => o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
        })
    }

    /// Drop the text box stories no box shows any more (a deleted or cut box's text), nested
    /// ones too. Undo snapshots and the clipboard keep their own copies. Free for a document
    /// without text boxes; otherwise one pass over its paragraphs. Returns how many went.
    pub fn prune_text_boxes(&mut self) -> usize {
        if !self.parts.values().any(|p| p.kind == PartKind::TextBox) {
            return 0;
        }
        let roots = std::iter::once(StoryRef::Body)
            .chain(self.parts.iter().filter(|(_, p)| p.kind != PartKind::TextBox).map(|(id, _)| StoryRef::Part(*id)))
            .collect();
        let live = self.reachable(roots, false, &|o| o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect());
        let before = self.parts.len();
        self.parts.retain(|id, p| p.kind != PartKind::TextBox || live.contains(&StoryRef::Part(*id)));
        before - self.parts.len()
    }

    /// Drop the footnotes and endnotes no reference points at (from the body, headers, footers,
    /// comments, text boxes or other notes, nested ones too): they never show and are not
    /// saved. Returns how many went.
    pub fn prune_notes(&mut self) -> usize {
        let note = |k: PartKind| matches!(k, PartKind::Footnote | PartKind::Endnote);
        if !self.parts.values().any(|p| note(p.kind)) {
            return 0;
        }
        let roots = std::iter::once(StoryRef::Body)
            .chain(self.parts.iter().filter(|(_, p)| !note(p.kind) && p.kind != PartKind::TextBox).map(|(id, _)| StoryRef::Part(*id)))
            .collect();
        let live = self.reachable(roots, false, &|o| match o {
            InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
            o => o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
        });
        let before = self.parts.len();
        self.parts.retain(|id, p| !note(p.kind) || live.contains(&StoryRef::Part(*id)));
        before - self.parts.len()
    }

    /// The stories the document shows: the body, the headers and footers its sections name (those of
    /// a first or an even page too), the comments, and the text boxes and notes these lead to,
    /// nested ones too. What stays in [`Document::parts`] without a place (the footer of a section
    /// that went, a deleted text box or note, which undo brings back) is not among them.
    pub fn shown_stories(&self) -> Vec<StoryRef> {
        let named: std::collections::BTreeSet<u32> = self
            .sections()
            .into_iter()
            .flat_map(|(_, section)| [section.headers, section.footers])
            .flat_map(|set| [set.default, set.first, set.even])
            .flatten()
            .collect();
        self.stories_with(&named, false)
    }

    /// Stories visible on the page. Exclude comments, unused headers and footers, and
    /// notes and boxes reached only through deleted references.
    pub fn stories_on_pages(&self) -> Vec<StoryRef> {
        let mut used = std::collections::BTreeSet::new();
        // A section without one of its own shows the one of the section before it.
        let (mut headers, mut footers) = (section::HeaderSet::default(), section::HeaderSet::default());
        for (_, section) in self.sections() {
            for (set, own) in [(&mut headers, section.headers), (&mut footers, section.footers)] {
                set.default = own.default.or(set.default);
                set.first = own.first.or(set.first);
                set.even = own.even.or(set.even);
                used.extend(set.default);
                used.extend(set.first.filter(|_| section.title_page));
                used.extend(set.even.filter(|_| self.settings.even_odd_headers));
            }
        }
        self.stories_with(&used, true)
    }

    /// The body, optional comments, the named headers and footers, and the text boxes and notes
    /// these lead to.
    fn stories_with(&self, named: &std::collections::BTreeSet<u32>, live: bool) -> Vec<StoryRef> {
        let roots = std::iter::once(StoryRef::Body)
            .chain(
                self.parts
                    .iter()
                    .filter(|(id, part)| match part.kind {
                        PartKind::Header | PartKind::Footer => named.contains(id),
                        PartKind::Comment => !live,
                        PartKind::TextBox | PartKind::Footnote | PartKind::Endnote => false,
                    })
                    .map(|(id, _)| StoryRef::Part(*id)),
            )
            .collect();
        self.reachable(roots, live, &|o| match o {
            InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
            o => o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
        })
    }

    /// The keys in [`Document::media`] of the pictures the document shows, those in groups, charts
    /// and diagrams included. A picture deleted or replaced stays in `media` (undo brings it back)
    /// and is not among them.
    pub fn shown_media(&self) -> std::collections::BTreeSet<&str> {
        let mut out = std::collections::BTreeSet::new();
        self.shown_objects(&mut |object| {
            object.pictures(&mut |key| {
                out.insert(key);
            });
        });
        out
    }

    /// Every object of the stories the document shows ([`Document::shown_stories`]); the members of a
    /// group are in it.
    pub fn shown_objects<'a>(&'a self, f: &mut dyn FnMut(&'a InlineObject)) {
        for block in self.shown_stories().into_iter().flat_map(|story| self.story(story).into_iter().flatten()) {
            edit::each_para(block, &mut |p| p.objects.iter().for_each(&mut *f));
        }
    }

    /// Every inline object in reading order: the body's, with each text box's objects where the
    /// box is (nested boxes too, within a [`BoxBudget`]).
    pub fn objects_in_reading_order(&self, f: &mut dyn FnMut(&InlineObject)) {
        self.walk_objects(&self.body, &mut BoxBudget::default(), &mut |p, k| {
            if let Some(o) = p.objects.get(k) {
                f(o);
            }
            true
        });
    }

    /// Like [`Document::objects_in_reading_order`], with the body's block each object is in (for one
    /// in a text box, its box), its paragraph and index; `f` returns whether to go into the object's
    /// text box (false: the box is left out).
    pub fn objects_in_reading_order_at(&self, f: &mut dyn FnMut(usize, &Paragraph, usize) -> bool) {
        for (block, b) in self.body.iter().enumerate() {
            self.walk_objects(std::slice::from_ref(b), &mut BoxBudget::default(), &mut |p, k| f(block, p, k));
        }
    }

    /// The footnotes and endnotes referenced inside text box story `part` (nested boxes too), in
    /// reading order.
    pub fn notes_in_text_box(&self, part: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut budget = BoxBudget::default();
        if let Some(p) = self.parts.get(&part).filter(|p| p.kind == PartKind::TextBox)
            && budget.enter(part)
        {
            self.walk_objects(&p.blocks, &mut budget, &mut |p, k| {
                if let Some(InlineObject::NoteRef { id, .. }) = p.objects.get(k) {
                    out.push(*id);
                }
                true
            });
            budget.leave();
        }
        out
    }

    fn walk_objects(&self, blocks: &[Arc<Block>], budget: &mut BoxBudget, f: &mut dyn FnMut(&Paragraph, usize) -> bool) {
        for b in blocks {
            edit::each_para(b, &mut |p| {
                for (k, o) in p.objects.iter().enumerate() {
                    if !f(p, k) {
                        continue;
                    }
                    for id in o.text_boxes() {
                        if let Some(part) = self.parts.get(&id).filter(|p| p.kind == PartKind::TextBox)
                            && budget.enter(id)
                        {
                            self.walk_objects(&part.blocks, budget, f);
                            budget.leave();
                        }
                    }
                }
            });
        }
    }

    /// `roots`, then every story their objects lead to (`follow`: an object's story id and the
    /// part kinds that count), transitively, in the order found.
    fn reachable(&self, roots: Vec<StoryRef>, live: bool, follow: &dyn Fn(&InlineObject) -> Vec<(u32, &'static [PartKind])>) -> Vec<StoryRef> {
        let mut out = roots;
        let mut seen: std::collections::BTreeSet<StoryRef> = out.iter().copied().collect();
        let mut i = 0;
        while let Some(s) = out.get(i).copied() {
            i += 1;
            let mut found = Vec::new();
            for b in self.story(s).into_iter().flatten() {
                edit::each_para(b, &mut |p| {
                    if live && !p.objects.is_empty() && p.run_ranges().any(|(_, c)| c.del.is_some()) {
                        let mut deleted = p.run_ranges().filter_map(|(r, c)| c.del.map(|_| r)).peekable();
                        for (at, object) in p.object_offsets().into_iter().zip(&p.objects) {
                            while deleted.next_if(|r| r.end <= at).is_some() {}
                            if !deleted.peek().is_some_and(|r| r.contains(&at)) {
                                found.extend(follow(object));
                            }
                        }
                    } else {
                        found.extend(p.objects.iter().flat_map(follow));
                    }
                });
            }
            for (id, kinds) in found {
                if self.parts.get(&id).is_some_and(|p| kinds.contains(&p.kind)) && seen.insert(StoryRef::Part(id)) {
                    out.push(StoryRef::Part(id));
                }
            }
        }
        out
    }

    /// Number of paragraphs in the body (all depths).
    pub fn paragraph_count(&self) -> usize {
        self.para_paths(StoryRef::Body).len()
    }

    /// Add a media item; returns its key (deduplicated by content).
    pub fn add_media(&mut self, bytes: Vec<u8>, ext: &str) -> String {
        self.add_picture(bytes, None, ext)
    }

    /// [`Document::add_media`] of a picture whose bytes may not be here: `named` is what the KDM state
    /// says of it then ([`NotHere`]), and it is none but the picture of that reference.
    pub(crate) fn add_picture(&mut self, bytes: Vec<u8>, named: Option<&serde_json::Value>, ext: &str) -> String {
        if let Some((k, _)) = self.media.iter().find(|(k, v)| v.as_slice() == bytes.as_slice() && self.picture_not_here(k) == named) {
            return k.clone();
        }
        let n = self.media.len() + 1;
        let mut key = format!("image{n}.{ext}");
        let mut i = n;
        while self.media.contains_key(&key) {
            i += 1;
            key = format!("image{i}.{ext}");
        }
        self.media.insert(key.clone(), Arc::new(bytes));
        match named {
            Some(named) => self.not_here.media.insert(key.clone(), named.clone()),
            None => self.not_here.media.remove(&key),
        };
        key
    }

    /// Bookmark names in the body, in order.
    pub fn bookmarks(&self) -> Vec<(String, Pos)> {
        let mut out = Vec::new();
        for path in self.para_paths(StoryRef::Body) {
            if let Some(p) = self.para(StoryRef::Body, &path) {
                for off in p.object_offsets() {
                    if let Some(InlineObject::BookmarkStart { name }) = p.object_at(off) {
                        out.push((name.clone(), Pos { story: StoryRef::Body, path: path.clone(), off }));
                    }
                }
            }
        }
        out
    }
}

fn walk(bl: &Blocks, prefix: &mut Vec<u32>, out: &mut Vec<Path>, depth: usize) {
    if depth > MAX_TABLE_DEPTH {
        return;
    }
    for (i, b) in bl.iter().enumerate() {
        walk_block(b, i, prefix, out, depth);
    }
}

/// [`walk`] of block `b`, the `i`-th of its list.
fn walk_block(b: &Block, i: usize, prefix: &mut Vec<u32>, out: &mut Vec<Path>, depth: usize) {
    prefix.push(i as u32);
    match b {
        Block::Para(_) => out.push(Path(prefix.clone())),
        Block::Table(t) => {
            for (r, row) in t.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    prefix.push(r as u32);
                    prefix.push(c as u32);
                    walk(&cell.blocks, prefix, out, depth + 1);
                    prefix.pop();
                    prefix.pop();
                }
            }
        }
    }
    prefix.pop();
}

/// The paragraph paths of `story`'s top-level blocks `first..=last` (as [`Document::para_paths`]
/// gives them for those blocks).
pub(crate) fn paths_of_blocks(bl: &Blocks, first: usize, last: usize) -> Vec<Path> {
    let mut out = Vec::new();
    let mut prefix = Vec::new();
    for (i, b) in bl.iter().enumerate().skip(first).take(last.saturating_add(1).saturating_sub(first)) {
        walk_block(b, i, &mut prefix, &mut out, 0);
    }
    out
}

fn text_of(bl: &Blocks, out: &mut String, depth: usize) {
    if depth > MAX_TABLE_DEPTH {
        return;
    }
    for b in bl {
        match &**b {
            Block::Para(p) => {
                out.push_str(&p.plain_text());
                out.push('\n');
            }
            Block::Table(t) => {
                for row in &t.rows {
                    let mut cells = Vec::new();
                    for c in &row.cells {
                        let mut s = String::new();
                        text_of(&c.blocks, &mut s, depth + 1);
                        cells.push(s.trim_end_matches('\n').replace('\n', " "));
                    }
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

impl Document {
    /// Every drawing object (shape, text box, chart: [`InlineObject::object_uid`]) in every story
    /// (body, headers, footers, notes, text boxes, comment texts), with where it is.
    pub fn shapes(&self) -> Vec<(Pos, &InlineObject)> {
        let mut out = Vec::new();
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().map(|k| StoryRef::Part(*k)));
        for story in stories {
            for path in self.para_paths(story) {
                let Some(para) = self.para(story, &path) else { continue };
                for (o, off) in para.objects.iter().zip(para.object_offsets()) {
                    if o.object_uid().is_some() {
                        out.push((Pos { story, path: path.clone(), off }, o));
                    }
                }
            }
        }
        out
    }

    /// Where the drawing object with id `uid` is.
    pub fn find_shape(&self, uid: u32) -> Option<Pos> {
        if uid == 0 {
            return None;
        }
        self.shapes().into_iter().find(|(_, o)| o.object_uid() == Some(uid)).map(|(p, _)| p)
    }

    /// Gives every paragraph and table row a unique `w14:paraId` (the stable id
    /// tools name it by, written into the file on save). In story order (the body, then each part
    /// by id; inside a table each row before its cells), the first holder of a valid id keeps it;
    /// a paragraph or row without one, or repeating an earlier one (the second half of a split, a
    /// paste, a copy), gets a fresh id. A fresh id is derived from the item's place in its story and
    /// its text and probed upward past every id in use, so the same document always gets the same ids
    /// and two writers adding different paragraphs rarely pick the same one. A header, note or comment
    /// is known by its kind and its place among those of its kind, so a paragraph more in the text
    /// gives none in them another id. Answers whether it changed anything.
    pub fn ensure_para_ids(&mut self) -> bool {
        let paragraphs = self.ensure_paragraph_and_row_ids();
        let tables = self.ensure_table_ids();
        paragraphs || tables
    }

    /// Gives every table without an id, or with an id an earlier table (in story order) already
    /// has, its own: its first row's id when no table has that, else the next free one above it.
    /// A table keeps its id when rows are added above it or removed. Answers whether it changed
    /// anything.
    pub fn ensure_table_ids(&mut self) -> bool {
        use std::collections::HashSet;
        fn needs(blocks: &[Arc<Block>], depth: usize, seen: &mut HashSet<u32>) -> bool {
            blocks.iter().any(|b| match &**b {
                Block::Para(_) => false,
                Block::Table(t) if depth < MAX_TABLE_DEPTH => {
                    t.id.is_none_or(|v| !seen.insert(v)) || t.rows.iter().any(|r| r.cells.iter().any(|c| needs(&c.blocks, depth + 1, seen)))
                }
                Block::Table(_) => false,
            })
        }
        fn fix(blocks: &mut Blocks, depth: usize, seen: &mut HashSet<u32>) -> bool {
            let mut changed = false;
            for b in blocks.iter_mut() {
                if !matches!(&**b, Block::Table(_)) || depth >= MAX_TABLE_DEPTH {
                    continue;
                }
                let mut probe = seen.clone();
                if !needs(std::slice::from_ref(b), depth, &mut probe) {
                    *seen = probe;
                    continue;
                }
                if let Block::Table(t) = Arc::make_mut(b) {
                    if t.id.is_none_or(|v| seen.contains(&v)) {
                        let mut v = t.rows.first().and_then(|r| r.props.para_id).filter(|v| *v > 0 && *v < 0x8000_0000).unwrap_or(0x1000_0000);
                        while seen.contains(&v) {
                            v = if v + 1 >= 0x8000_0000 { 0x1000_0000 } else { v + 1 };
                        }
                        t.id = Some(v);
                        changed = true;
                    }
                    if let Some(v) = t.id {
                        seen.insert(v);
                    }
                    for r in &mut t.rows {
                        for c in &mut r.cells {
                            changed |= fix(&mut c.blocks, depth + 1, seen);
                        }
                    }
                }
            }
            changed
        }
        let mut seen = HashSet::new();
        let mut changed = fix(&mut self.body, 0, &mut seen);
        for part in self.parts.values_mut() {
            changed |= fix(&mut part.blocks, 0, &mut seen);
        }
        changed
    }

    fn ensure_paragraph_and_row_ids(&mut self) -> bool {
        use std::collections::HashSet;
        fn valid(id: Option<u32>) -> Option<u32> {
            id.filter(|v| *v > 0 && *v < 0x8000_0000)
        }
        /// Walks `blocks` collecting ids in order; `fix` paths (block index chains) need a fresh one.
        fn walk(blocks: &Blocks, depth: usize, held: &mut HashSet<u32>, used: &mut HashSet<u32>, missing: &mut usize) {
            for b in blocks {
                match &**b {
                    Block::Para(p) => match valid(p.props.para_id) {
                        Some(v) if used.insert(v) => {
                            held.insert(v);
                        }
                        _ => *missing += 1,
                    },
                    Block::Table(t) if depth < MAX_TABLE_DEPTH => {
                        for r in &t.rows {
                            match valid(r.props.para_id) {
                                Some(v) if used.insert(v) => {
                                    held.insert(v);
                                }
                                _ => *missing += 1,
                            }
                            for c in &r.cells {
                                walk(&c.blocks, depth + 1, held, used, missing);
                            }
                        }
                    }
                    Block::Table(_) => {}
                }
            }
        }
        fn fresh(used: &mut HashSet<u32>, seed: u64) -> u32 {
            let mut v = 0x1000_0000u32 | ((seed as u32) & 0x0FFF_FFFF);
            loop {
                if v >= 0x8000_0000 || v == 0 {
                    v = 0x1000_0000;
                }
                if used.insert(v) {
                    return v;
                }
                v += 1;
            }
        }
        fn seed_of(story: u64, index: usize, text: &str) -> u64 {
            // FNV-1a: deterministic across processes and platforms.
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in story.to_le_bytes().iter().chain((index as u64).to_le_bytes().iter()).chain(text.as_bytes()) {
                h ^= u64::from(*byte);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            h ^ (h >> 32)
        }
        /// Whether a row or paragraph of `t` lacks an id or repeats one in `seen` (which it extends).
        fn table_needs(t: &table::Table, depth: usize, seen: &mut HashSet<u32>) -> bool {
            fn blocks_need(blocks: &Blocks, depth: usize, seen: &mut HashSet<u32>) -> bool {
                blocks.iter().any(|b| match &**b {
                    Block::Para(p) => valid(p.props.para_id).is_none_or(|v| !seen.insert(v)),
                    Block::Table(t) if depth < MAX_TABLE_DEPTH => table_needs(t, depth, seen),
                    Block::Table(_) => false,
                })
            }
            t.rows
                .iter()
                .any(|r| valid(r.props.para_id).is_none_or(|v| !seen.insert(v)) || r.cells.iter().any(|c| blocks_need(&c.blocks, depth + 1, seen)))
        }
        /// How many rows and paragraphs `t` holds (the fresh-id counter's steps).
        fn table_items(t: &table::Table, depth: usize) -> usize {
            fn blocks_items(blocks: &Blocks, depth: usize) -> usize {
                blocks
                    .iter()
                    .map(|b| match &**b {
                        Block::Para(_) => 1,
                        Block::Table(t) if depth < MAX_TABLE_DEPTH => table_items(t, depth),
                        Block::Table(_) => 0,
                    })
                    .sum()
            }
            t.rows.iter().map(|r| 1 + r.cells.iter().map(|c| blocks_items(&c.blocks, depth + 1)).sum::<usize>()).sum()
        }
        fn fix(blocks: &mut Blocks, depth: usize, story: u64, seen: &mut HashSet<u32>, used: &mut HashSet<u32>, counter: &mut usize) -> bool {
            let mut changed = false;
            for b in blocks.iter_mut() {
                let needs = |id: Option<u32>, seen: &HashSet<u32>| valid(id).is_none_or(|v| seen.contains(&v));
                match &**b {
                    Block::Para(p) => {
                        *counter += 1;
                        if needs(p.props.para_id, seen) {
                            let v = fresh(used, seed_of(story, *counter, &p.text));
                            if let Block::Para(p) = Arc::make_mut(b) {
                                p.props.para_id = Some(v);
                            }
                            changed = true;
                            seen.insert(v);
                        } else if let Some(v) = valid(p.props.para_id) {
                            seen.insert(v);
                        }
                    }
                    Block::Table(t) if depth < MAX_TABLE_DEPTH => {
                        // Copy the table only when one of its rows or paragraphs needs an id.
                        let mut probe = seen.clone();
                        if !table_needs(t, depth, &mut probe) {
                            *seen = probe;
                            *counter += table_items(t, depth);
                            continue;
                        }
                        if let Block::Table(t) = Arc::make_mut(b) {
                            for r in &mut t.rows {
                                *counter += 1;
                                if needs(r.props.para_id, seen) {
                                    let v = fresh(used, seed_of(story, *counter, "row"));
                                    r.props.para_id = Some(v);
                                    seen.insert(v);
                                } else if let Some(v) = valid(r.props.para_id) {
                                    seen.insert(v);
                                }
                                for c in &mut r.cells {
                                    fix(&mut c.blocks, depth + 1, story, seen, used, counter);
                                }
                            }
                        }
                        changed = true;
                    }
                    Block::Table(_) => {}
                }
            }
            changed
        }
        let mut held = HashSet::new();
        let mut used = HashSet::new();
        let mut missing = 0usize;
        walk(&self.body, 0, &mut held, &mut used, &mut missing);
        for part in self.parts.values() {
            walk(&part.blocks, 0, &mut held, &mut used, &mut missing);
        }
        if missing == 0 {
            return false;
        }
        // Every id in use anywhere is taken; `seen` follows story order for first-keeps.
        let mut used: HashSet<u32> = held;
        let mut seen = HashSet::new();
        let mut changed = fix(&mut self.body, 0, 0, &mut seen, &mut used, &mut 0);
        let mut of_kind = [0u64; 6];
        for part in self.parts.values_mut() {
            let kind = part.kind as usize;
            let place = of_kind.get_mut(kind).map_or(0, |count| {
                *count += 1;
                *count
            });
            changed |= fix(&mut part.blocks, 0, ((kind as u64 + 1) << 32) | place, &mut seen, &mut used, &mut 0);
        }
        changed
    }

    /// Gives every comment a unique durable id (`w16cid:durableId`, eight hex digits below
    /// 0x80000000), its tool id, which the writer keeps in `commentsIds.xml`. In
    /// comment order, the first holder of a valid id keeps it; a comment without one, or repeating
    /// an earlier one, gets one derived from what it is (its paragraph id, author, date and text)
    /// and probed upward past every id in use, so one file always reads with the same ids and two
    /// KDM states give a comment they both got the same one. Answers whether it changed anything.
    pub fn ensure_comment_ids(&mut self) -> bool {
        // Every comment with a durable id of its own, none twice (nearly always): nothing to do.
        let mut used = std::collections::HashSet::new();
        let fine = self.comments.values().all(|c| c.durable_key().is_some_and(|v| used.insert(v)));
        if fine {
            return false;
        }
        let mut changed = false;
        for (id, durable) in self.comment_durable_ids() {
            if let Some(c) = self.comments.get_mut(&id)
                && c.durable_id != durable
            {
                c.durable_id = durable;
                changed = true;
            }
        }
        changed
    }

    /// The durable id every comment has or gets ([`Self::ensure_comment_ids`]), as eight hex
    /// digits: what a session gives it and what a save writes for it (`commentsIds.xml`).
    pub fn comment_durable_ids(&self) -> BTreeMap<u32, String> {
        let mut used: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let mut out: BTreeMap<u32, String> = BTreeMap::new();
        let mut missing: Vec<u32> = Vec::new();
        for (id, c) in &self.comments {
            match c.durable_key() {
                Some(v) if used.insert(v) => {
                    out.insert(*id, c.durable_id.clone());
                }
                _ => missing.push(*id),
            }
        }
        for id in missing {
            let Some(c) = self.comments.get(&id) else { continue };
            let text = self.plain_text(StoryRef::Part(c.part));
            // FNV-1a of what the comment is.
            let mut hash: u32 = 0x811c_9dc5;
            for part in [c.para_id.as_str(), c.author.as_str(), c.date.as_str(), text.as_str()] {
                for byte in part.as_bytes().iter().chain([0u8].iter()) {
                    hash ^= u32::from(*byte);
                    hash = hash.wrapping_mul(0x0100_0193);
                }
            }
            let mut v = (hash & 0x7FFF_FFFF).max(1);
            while !used.insert(v) {
                v = if v >= 0x7FFF_FFFE { 1 } else { v + 1 };
            }
            out.insert(id, format!("{v:08X}"));
        }
        out
    }

    /// Each part's name, the end of its tool id (`part:<name>`), from what a save and a
    /// reread keep (part numbers do not survive them: a reread numbers the parts it finds in its
    /// own order): a header or footer by the section that names it (from 1, in body order) and
    /// its slot (`header-1-default`, `footer-2-first`, `header-1-even`; the first section naming
    /// a part names it); a footnote or endnote by its place among the references to notes of its
    /// kind, in story order (`footnote-1`); a text box by its shape's number (`textbox-7`); a
    /// comment's text by the comment's durable id (`comment-0A1B2C3D`). A part nothing names has
    /// none.
    pub fn part_names(&self) -> BTreeMap<u32, String> {
        let mut out: BTreeMap<u32, String> = BTreeMap::new();
        let sections = self.body.iter().filter_map(|b| b.as_para().and_then(|p| p.section.as_deref())).chain(std::iter::once(&self.last_section));
        for (n, section) in sections.enumerate() {
            for (set, kind) in [(&section.headers, "header"), (&section.footers, "footer")] {
                for (slot, part) in [("default", set.default), ("first", set.first), ("even", set.even)] {
                    if let Some(part) = part {
                        out.entry(part).or_insert_with(|| format!("{kind}-{}-{slot}", n + 1));
                    }
                }
            }
        }
        let mut notes = [0usize; 2];
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().map(|k| StoryRef::Part(*k)));
        for story in stories {
            for path in self.para_paths(story) {
                let Some(para) = self.para(story, &path) else { continue };
                for o in &para.objects {
                    match o {
                        InlineObject::NoteRef { kind, id, .. } if !out.contains_key(id) => {
                            let (slot, name) = match kind {
                                para::NoteKind::Footnote => (0, "footnote"),
                                para::NoteKind::Endnote => (1, "endnote"),
                            };
                            notes[slot] += 1;
                            out.insert(*id, format!("{name}-{}", notes[slot]));
                        }
                        InlineObject::Shape { story: Some(part), uid, .. } if *uid > 0 => {
                            out.entry(*part).or_insert_with(|| format!("textbox-{uid}"));
                        }
                        _ => {}
                    }
                }
            }
        }
        for c in self.comments.values().filter(|c| !c.durable_id.is_empty()) {
            out.entry(c.part).or_insert_with(|| format!("comment-{}", c.durable_id));
        }
        out.retain(|id, _| self.parts.contains_key(id));
        out
    }

    /// Every tool id a kit's session keeps: paragraphs' and rows' ids
    /// ([`Self::ensure_para_ids`]), comments' durable ids ([`Self::ensure_comment_ids`]), and the
    /// numbers of drawing objects, pictures and equations ([`Self::assign_object_ids`]). Answers
    /// whether it changed anything.
    pub fn ensure_tool_ids(&mut self) -> bool {
        TOOL_ID_PASSES.with(|n| n.set(n.get().wrapping_add(1)));
        let paragraphs = self.ensure_para_ids();
        let mut comment_paragraphs = false;
        // Only the comments whose paragraph id is not written yet are changed (the map, shared
        // with the undo steps' copies, is copied only then).
        let stale: Vec<(u32, u32)> = self
            .comments
            .iter()
            .filter_map(|(cid, comment)| {
                let id = self.parts.get(&comment.part)?.blocks.iter().rev().find_map(|block| block.as_para())?.props.para_id?;
                // As eight upper-case hex digits, compared without writing them out.
                let written = comment.para_id.len() == 8
                    && comment.para_id.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
                    && u32::from_str_radix(&comment.para_id, 16) == Ok(id);
                (!written).then_some((*cid, id))
            })
            .collect();
        for (cid, id) in stale {
            if let Some(comment) = self.comments.get_mut(&cid) {
                comment.para_id = format!("{id:08X}");
                comment_paragraphs = true;
            }
        }
        let comments = self.ensure_comment_ids();
        let objects = self.assign_object_ids();
        paragraphs || comment_paragraphs || comments || objects
    }

    /// Whether some story holds a numbered object ([`InlineObject::tool_uid`]).
    fn has_numbered(&self) -> bool {
        self.any_object(|o| o.tool_uid().is_some())
    }

    /// Whether some paragraph of some story holds an inline object `f` holds true of, found
    /// without listing every paragraph's path.
    pub fn any_object(&self, f: impl Fn(&InlineObject) -> bool) -> bool {
        fn any(blocks: &Blocks, f: &dyn Fn(&InlineObject) -> bool, depth: usize) -> bool {
            depth <= MAX_TABLE_DEPTH
                && blocks.iter().any(|b| match &**b {
                    Block::Para(p) => p.objects.iter().any(f),
                    Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).any(|c| any(&c.blocks, f, depth + 1)),
                })
        }
        any(&self.body, &f, 0) || self.parts.values().any(|p| any(&p.blocks, &f, 0))
    }

    /// The numbered objects ([`InlineObject::tool_uid`]: drawing objects, pictures, equations) of
    /// every story, in story order.
    pub fn numbered(&self) -> Vec<(Pos, &InlineObject)> {
        let mut out = Vec::new();
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().map(|k| StoryRef::Part(*k)));
        for story in stories {
            for path in self.para_paths(story) {
                let Some(para) = self.para(story, &path) else { continue };
                for (o, off) in para.objects.iter().zip(para.object_offsets()) {
                    if o.tool_uid().is_some() {
                        out.push((Pos { story, path: path.clone(), off }, o));
                    }
                }
            }
        }
        out
    }

    /// Gives every drawing object and picture without an id, or with an id an earlier one (in
    /// story order) already has, a free id (Kit Harness Protocol `KitDrawing
    /// 1.0` DR2: copies get new ids; a file's `wp:docPr/@id` repeated is repaired the same way on
    /// every read). The shapes and pictures of a group get one the same way, after the drawings in the
    /// text, whose ids stay. Equations, which OMML keeps no id for, are numbered by their place among the
    /// document's equations: the k-th is [`EQUATION_IDS`] + k (past any number a drawing has), so
    /// one file reads with the same numbers every time and the document in memory has the
    /// numbers its save reads back with; but a save leaves a part of the file nobody changed as it was,
    /// so an id given here to a drawing in one is given again on reading, and may be another then.
    /// Answers whether it changed anything.
    pub fn assign_object_ids(&mut self) -> bool {
        // Nothing numbered anywhere (most documents): nothing to look at.
        if !self.has_numbered() {
            return false;
        }
        let numbered: Vec<(Pos, u32, bool)> =
            self.numbered().into_iter().filter_map(|(p, o)| o.tool_uid().map(|u| (p, u, matches!(o, InlineObject::Equation { .. })))).collect();
        // Those of the members of groups, which a new id does not take either.
        let members = self.shapes().into_iter().flat_map(|(_, o)| match o {
            InlineObject::Group { children, .. } => children.iter().filter_map(|c| c.obj.tool_uid()).collect(),
            _ => Vec::new(),
        });
        let drawn = || numbered.iter().filter(|(_, _, eq)| !eq);
        // Reserve even the ids that appear later, including drawings in the equation range.
        let reserved: std::collections::HashSet<_> = numbered.iter().map(|(_, u, _)| *u).chain(members).collect();
        let mut next = reserved.iter().copied().filter(|u| *u < EQUATION_IDS).max().unwrap_or(0);
        let mut seen = std::collections::HashSet::<u32>::new();
        let mut fresh = |seen: &mut std::collections::HashSet<u32>| loop {
            next = next.checked_add(1).unwrap_or(1);
            if !reserved.contains(&next) && seen.insert(next) {
                break next;
            }
        };
        let mut wanted: Vec<(Pos, u32)> = Vec::new();
        for (pos, uid, _) in drawn() {
            if *uid != 0 && seen.insert(*uid) {
                continue;
            }
            wanted.push((pos.clone(), fresh(&mut seen)));
        }
        // The members of groups after them: an id that two have is the drawing's in the text, which a
        // connector may name. A chart without an id stays so: it gets one when it is ungrouped, and until
        // then the frames that show one chart share what is drawn.
        let mut in_groups: Vec<(Pos, Vec<(usize, u32)>)> = Vec::new();
        for (pos, o) in self.shapes() {
            let InlineObject::Group { children, .. } = o else { continue };
            let mut ids = Vec::new();
            for (at, child) in children.iter().enumerate() {
                let has_its_own = match (child.obj.tool_uid(), &child.obj) {
                    (None, _) | (Some(0), InlineObject::Graphic { .. }) => true,
                    (Some(uid), _) => uid != 0 && seen.insert(uid),
                };
                if !has_its_own {
                    ids.push((at, fresh(&mut seen)));
                }
            }
            if !ids.is_empty() {
                in_groups.push((pos, ids));
            }
        }
        let mut k = EQUATION_IDS;
        for (pos, uid, _) in numbered.iter().filter(|(_, _, eq)| *eq) {
            k = k.saturating_add(1);
            while seen.contains(&k) && k < u32::MAX {
                k = k.saturating_add(1);
            }
            seen.insert(k);
            if *uid != k {
                wanted.push((pos.clone(), k));
            }
        }
        let mut changed = false;
        for (pos, ids) in in_groups {
            if let Ok(para) = self.para_mut(pos.story, &pos.path)
                && let Some(InlineObject::Group { children, .. }) = para.object_at_mut(pos.off)
            {
                let mut was = BTreeMap::new();
                for (at, uid) in ids {
                    if let Some(child) = children.get_mut(at) {
                        was.entry(child.obj.tool_uid().unwrap_or(0)).or_insert(uid);
                        child.obj.set_tool_uid(uid);
                    }
                }
                // A connector in the group stays with the member it is glued to.
                let now: std::collections::HashSet<u32> = children.iter().filter_map(|c| c.obj.tool_uid()).collect();
                was.retain(|id, _| *id > 0 && !now.contains(id));
                for child in children.iter_mut() {
                    if let InlineObject::Shape { connection: Some(c), .. } = &mut child.obj {
                        for (id, _) in [&mut c.start, &mut c.end].into_iter().flatten() {
                            *id = was.get(id).copied().unwrap_or(*id);
                        }
                    }
                }
                para.touch();
                changed = true;
            }
        }
        for (pos, uid) in wanted {
            if let Ok(para) = self.para_mut(pos.story, &pos.path)
                && let Some(o) = para.object_at_mut(pos.off)
            {
                o.set_tool_uid(uid);
                para.touch();
                changed = true;
            }
        }
        changed
    }
}
