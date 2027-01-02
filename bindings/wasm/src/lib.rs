//! # kition-doc-kit
//!
//! The Doc engine for Kition's in-page editor, on the Kition SDK. [`DocDocument`] implements
//! [`KitDocument`] for a Kition Doc document (Word `.docx`, Kition Doc's own lossless format) and
//! [`KitTools`] for typing in it: a click places the caret, a drag selects, typed text and editing
//! keys run Kition Doc's own commands (`text.insert`, `caret.*`, the registry's shortcuts), and
//! the caret and selection come back as engine overlays.
//!
//! Document pixels are points, with the laid-out pages stacked top to bottom on one canvas,
//! centred, on a light neutral pasteboard.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod acts;
pub mod agent;
mod aim;
mod bands;
mod blank;
mod check;
pub mod collab;
mod comments;
mod composing;
pub mod context;
mod context_menu;
mod damage;
mod describe;
mod equation_tool;
mod family;
pub mod files;
mod idle;
mod left_out;
mod live;
mod margin_guides;
mod objects;
mod own_clipboard;
mod params;
mod pasted;
mod place;
mod present;
mod settle;
mod stories;
mod table_tool;
mod text_tool;
mod words;

/// The KDM bridge this engine is built on (its model, for hosts of the headless kit).
pub use kdm_model;
/// Has this process draw with the kit's fonts, their files to come, as a page does.
pub use kition_doc_fonts::fonts_from_package;

use std::cell::{RefCell, RefMut};
use std::collections::HashMap;
use std::sync::Arc;

use kition_doc_engine::io::Opening;
use kition_doc_engine::layout::DocLayout;
use kition_doc_engine::{Selection, Session};
use kition_kit::raster::{self, Frame};
use kition_kit::tools::{KitTools, ToolInfo, ToolMods, ToolOverlay, ToolPointer, ToolRequest, ToolResponse};
use kition_kit::{KitCommand, KitDocument, MAX_RENDER_SIDE};
use serde_json::{Value, json};

/// Canvas around the pages, in points.
pub const MARGIN: f64 = 40.0;
/// Space between two pages, in points.
pub const GAP: f64 = 24.0;
/// Body blocks `inspect()` lists (the rest through `doc_query`).
const INSPECTED_BLOCKS: usize = 2000;
/// 1:1 page images kept for zoomed-out views.
const CACHED_PAGES: usize = 24;
/// At most this many keys in one `type_keys` (more than a fast typist presses while one answer
/// is on its way).
const MAX_TYPED_KEYS: usize = 4096;
/// At most this many reads in one `queries`.
const MAX_QUERIES: usize = 32;

/// Registry locations that are not menus: caret movement and editing (keys), the Quick Access
/// Toolbar, and panes this editor does not have. Their commands still run by shortcut and for
/// agents.
const NOT_MENUS: &[&str] = &["Editing", "Navigation", "Quick Access Toolbar", "Agents", "Zotero"];
const PASTEBOARD: [u8; 4] = [238, 238, 242, 255];
/// Kition Doc's brand colour (`ui.brand.light` in `kit.json`, #2b5cd9); pages are always drawn light.
pub(crate) const BRAND: [u8; 3] = [43, 92, 217];
const SELECTION: [u8; 4] = [BRAND[0], BRAND[1], BRAND[2], 64];
const CARET: [u8; 4] = [20, 20, 20, 255];

/// Where a page lies on the canvas, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PageArea {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Original package for an unchanged checkpoint. DOCX has file-local numbering and relationship IDs.
struct CheckpointFile {
    name: String,
    version: kition_doc_engine::Version,
    bytes: Vec<u8>,
}

/// One open Kition Doc document.
pub struct DocDocument {
    /// In a cell: laying out needs `&mut` (Kition Doc caches the layout per revision), and
    /// rendering and inspecting take `&self`.
    session: RefCell<Session>,
    /// The text tool's press under way, last press and pointer place (`text_tool`).
    text_tool: text_tool::TextTool,
    /// A table's border dragged or its rows or columns selected by hand (`table_tool`).
    table_tool: table_tool::TableTool,
    cache: RefCell<HashMap<usize, (u64, kition_doc_render::Rendered)>>,
    /// The font database's revision the pages in `cache` were drawn with.
    cache_fonts: std::cell::Cell<u64>,
    /// The canvas around the pages (an editor's canvas color).
    pasteboard: [u8; 4],
    /// A picture's or shape's move, resize or turn under way (`objects`).
    object_drag: Option<objects::ObjectDrag>,
    /// A pen stroke or an eraser drag under way (Draw tab, `objects`).
    ink_drag: Option<objects::InkDrag>,
    /// Whose keyboard the keys come from (the editor's `setup` says a Mac's): which command a
    /// shortcut runs, and the one the catalogue shows.
    platform: kition_doc_engine::Platform,
    /// Pages drawn as the editor shows them while editing (its `setup` turns it on): headers
    /// and footers dimmed, spelling and grammar squiggles. Otherwise they are drawn as printed,
    /// for thumbnails and agents' screenshots.
    editing: bool,
    /// The paragraphs (their tool ids) a step's `on` selected, while the call context is set:
    /// what `under` rests a step with `on` on. Cleared when the state is put back.
    context_on: Vec<String>,
    /// The part of one paragraph a step's `on` selected (`{para, start, end}`): its tool id and
    /// the range's offsets (as `select.range` counts them). The step then rests on that range of
    /// the paragraph, as a step after `select.range` does.
    context_range: Option<context::OnRange>,
    context_named: bool,
    /// The selection a step's `on` made: what the command acts on is named while it is this one.
    context_selection: Option<kition_doc_engine::Selection>,
    /// The paragraphs a step's `on` selected whole, for the command to act on them alone (`aim`).
    context_paragraphs: Option<aim::NamedParagraphs>,
    /// What the guard's questions about one run's steps found so far (see [`place::Pass`]).
    pass: place::Pass,
    /// The clipboard of the agent's call under way (`own_clipboard`): session state, never the
    /// person's.
    own_clipboard: own_clipboard::OwnClipboard,
    /// Whether an agent's step in this call set the place the next steps act on (`select.range`,
    /// a find): an agent's command that acts at the caret runs only then, or with `on`
    /// ([`agent::check`]). Cleared when the editor state is put back after a call.
    pub(crate) agent_selected: std::cell::Cell<bool>,
    validating_reread: bool,
    planning: bool,
    before_live_receive: Option<Value>,
    checkpoint_file: Option<CheckpointFile>,
    /// The format of the document's own file: a save in any other is a copy (`left_out`).
    format: String,
    /// What the document's own file was last written without (`left_out`).
    left_out: RefCell<left_out::LeftOut>,
    selection_active: bool,
    /// The chart the last `drawing.insert` made, with the selection it left: the caret after the
    /// chart (so typing follows it), where the chart is still the object at the caret and the
    /// editor shows its Chart Design until the selection moves.
    pub(crate) inserted_chart: Option<(u32, kition_doc_engine::Selection)>,
    /// The hashes of the asset bytes the document held when [`DocDocument::assets`] last looked,
    /// so unchanged pictures are not hashed again.
    asset_hashes: RefCell<Vec<(Arc<Vec<u8>>, String)>>,
    /// The entries the `.kdoc` file the document was opened from had that this build does not
    /// know, written back with it.
    kdoc_extra: Vec<(String, Vec<u8>)>,
    /// The assets that file carried itself (their hashes). The document's `.kdoc` goes on carrying
    /// those of them it names.
    kdoc_assets: std::collections::BTreeSet<String>,
    /// What an input method composes at the caret (`composing`): session state, never the
    /// document. The pages are drawn with it typed in.
    preedit: Option<composing::Preedit>,
    /// Whether a composition was taken away and no text was typed since: the editor's frame ends a
    /// composition (an empty one) before the text input types what was chosen, and that text is
    /// still the commit, a step of its own (`composing`).
    preedit_ended: bool,
    /// How many times the pages changed without the document changing (a composition shown,
    /// changed or taken away): part of the revision the canvas repaints on.
    drawn: u64,
    /// Whether the pages were last drawn for a header or footer being edited (the body faded, in
    /// the editor's look only), and how many times that changed: part of the revision too.
    look: std::cell::Cell<(bool, u64)>,
    /// `inspect()`'s body blocks and word count, for the document revision they were read at:
    /// they follow the document only, so a caret move or a selection does not list
    /// the blocks and count the words again.
    listed: RefCell<Option<Listed>>,
    /// The canvas area the last typed text changed (`damage`), for `take_damage`.
    damage: Option<kition_kit::tools::ToolDamage>,
    /// The pages drawn at the editor's zoom, in bands (`bands`).
    bands: RefCell<bands::Bands>,
    /// The person's last paste, for the paste options button (`pasted`): session state, never in
    /// the file.
    pasted: RefCell<Option<pasted::Pasted>>,
}

/// The body blocks and the word count `inspect()` gives, and what they were read for: the
/// session's revision and whether notes count.
struct Listed {
    key: (u64, bool),
    blocks: Value,
    words: usize,
}

impl DocDocument {
    /// The file the document was opened from, for one named `name` of that format, while the document is
    /// what it was then. Those bytes are a file without a password: one set since is a change to write.
    pub(crate) fn unchanged_file(&self, name: &str) -> Option<Vec<u8>> {
        let file = self.checkpoint_file.as_ref()?;
        if extension_of(name) != extension_of(&file.name) || self.encrypted() {
            return None;
        }
        self.session().version().is_ok_and(|version| version == file.version).then(|| file.bytes.clone())
    }

    /// Remembers the chart `command` inserted (`drawing.insert` of `kind: "chart"`), if it did.
    pub(crate) fn note_inserted_chart(&mut self, command: &str, params: &Value, answer: &Value) {
        let chart = command == "drawing.insert" && params.get("kind").and_then(Value::as_str) == Some("chart");
        if let Some(uid) = answer.get("id").and_then(Value::as_str).and_then(kition_doc_doc::ids::parse_shape).filter(|_| chart) {
            self.inserted_chart = Some((uid, self.session.borrow().sel.clone()));
        }
    }

    /// The chart just inserted while the caret is still where its insertion left it.
    fn chart_just_inserted(&self) -> Option<u32> {
        let (uid, sel) = self.inserted_chart.as_ref()?;
        let session = self.session.borrow();
        (session.sel == *sel && session.doc.find_shape(*uid).is_some()).then_some(*uid)
    }

    /// `params` with every position that names its paragraph by id (`{para, off}`)
    /// written as the engine reads positions.
    pub(crate) fn resolved(&self, command: &str, mut params: Value) -> Value {
        // A command runs: the guard's questions about the run before it are over.
        if self.planning {
            self.pass.executing(command, !self.context_on.is_empty());
        } else {
            self.pass.reset();
        }
        let session = self.session.borrow();
        place::resolve(&session.doc, command, &mut params);
        params
    }

    /// The schemas the catalogue offers agents, read once, each with its plain parameters
    /// ([`plain_params`]).
    fn schemas(&self) -> &'static std::collections::HashMap<String, (Value, Value)> {
        static SCHEMAS: std::sync::OnceLock<std::collections::HashMap<String, (Value, Value)>> = std::sync::OnceLock::new();
        SCHEMAS.get_or_init(|| {
            self.commands()
                .into_iter()
                .filter_map(|command| {
                    let schema = command.schema?;
                    let plain = plain_params(&schema);
                    Some((command.id, (schema, plain)))
                })
                .collect()
        })
    }

    /// Refuses a parameter `command` does not take (a typo or a guessed name) before it runs,
    /// naming the one it resembles, instead of running without it (engine rule E7a).
    pub(crate) fn refuse_unknown(&self, command: &str, params: &Value) -> Result<(), String> {
        self.schemas().get(command).map_or(Ok(()), |(schema, _)| kition_kit::schema::refuse_unknown(command, schema, params))
    }

    /// Refuses an agent's plain parameter (a string, number, whole number or yes/no, with its
    /// words) given as another kind or word, which the command would read as left out
    /// (`"name": 3`) or cut (`2.5` rows), in the words of the headless gate: the check an agent's
    /// call gets there, for an agent working in the person's editor. It reads the call as the
    /// agent wrote it, before its ids are resolved to the engine's own forms (which a person's
    /// editor sends too, and which the agent's schema does not declare).
    pub(crate) fn refuse_plain(&self, command: &str, params: &Value) -> Result<(), String> {
        let Some((_, plain)) = self.schemas().get(command) else { return Ok(()) };
        let errors = params.as_object().map(|given| kition_kit::schema::param_errors(plain, given)).unwrap_or_default();
        if errors.is_empty() { Ok(()) } else { Err(kition_kit::schema::refusal(&errors)) }
    }

    /// The body's headings and the one the caret is under
    /// ([`kition_doc_engine::cmd::references::outline`]), for the editor's navigation pane.
    pub fn headings(&self) -> Value {
        kition_doc_engine::cmd::references::outline(&self.session.borrow())
    }

    fn from_session(session: Session) -> Self {
        words::install();
        Self {
            session: RefCell::new(session),
            text_tool: text_tool::TextTool::default(),
            table_tool: table_tool::TableTool::default(),
            cache: RefCell::new(HashMap::new()),
            cache_fonts: std::cell::Cell::new(0),
            pasteboard: PASTEBOARD,
            object_drag: None,
            ink_drag: None,
            platform: kition_doc_engine::Platform::Default,
            editing: false,
            context_on: Vec::new(),
            context_range: None,
            context_named: false,
            context_selection: None,
            context_paragraphs: None,
            own_clipboard: own_clipboard::OwnClipboard::default(),
            agent_selected: std::cell::Cell::new(false),
            pass: place::Pass::default(),
            validating_reread: false,
            planning: false,
            before_live_receive: None,
            checkpoint_file: None,
            format: "docx".to_owned(),
            left_out: RefCell::new(left_out::LeftOut::default()),
            selection_active: false,
            inserted_chart: None,
            asset_hashes: RefCell::new(Vec::new()),
            kdoc_extra: Vec::new(),
            kdoc_assets: Default::default(),
            preedit: None,
            preedit_ended: false,
            drawn: 0,
            look: std::cell::Cell::new((false, 0)),
            listed: RefCell::new(None),
            damage: None,
            bands: RefCell::new(bands::Bands::default()),
            pasted: RefCell::new(None),
        }
    }

    /// The body's blocks as `inspect()` lists them and the document's words, read again only when
    /// the document changed since the last time (see `listed`).
    fn listed(&self, session: &Session) -> (Value, usize) {
        let key = (session.rev(), session.prefs.count_notes);
        if let Some(listed) = self.listed.borrow().as_ref().filter(|listed| listed.key == key) {
            return (listed.blocks.clone(), listed.words);
        }
        // The body's blocks with their tool ids: what `on`, `doc_query` and a
        // write's receipt name them by, beside the index `select.range` takes.
        let blocks: Vec<Value> = session
            .doc
            .body
            .iter()
            .take(INSPECTED_BLOCKS)
            .enumerate()
            .map(|(index, block)| match &**block {
                kition_doc_engine::doc::Block::Para(p) => {
                    let text: String = p.text.chars().filter(|c| *c != kition_doc_engine::doc::para::OBJ).take(200).collect();
                    let mut listed = json!({
                        "index": index,
                        "id": p.props.para_id.map(kition_doc_doc::ids::paragraph),
                        "kind": "paragraph",
                        "style": p.props.style.as_deref().unwrap_or("Normal"),
                        "text": text,
                    });
                    agent::list_objects(&mut listed, p);
                    listed
                }
                kition_doc_engine::doc::Block::Table(t) => json!({
                    "index": index,
                    "id": t.id.map(kition_doc_doc::ids::table),
                    "kind": "table",
                    "rows": t.rows.len(),
                    // Each cell's first paragraph by row, where `select.range` puts the caret in it.
                    "cells": agent::cells_of(&t.rows),
                }),
            })
            .collect();
        let listed = Listed { key, blocks: Value::Array(blocks), words: session.word_count() };
        let answer = (listed.blocks.clone(), listed.words);
        *self.listed.borrow_mut() = Some(listed);
        answer
    }

    /// How pages are drawn: as printed, or with the editor's editing look (see `editing`).
    fn render_options(&self) -> kition_doc_render::RenderOptions {
        // Show/Hide ¶ draws the formatting marks while editing (never in print).
        let (marks, gridlines) = self.shown_marks();
        // While a header or footer is edited the body is faded instead.
        let header_footer = self.editing && self.editing_header_footer();
        let display = kition_doc_engine::layout::display::DisplayOptions {
            dim_header: self.editing && !header_footer,
            dim_body: header_footer,
            proofing: self.editing,
            marks: self.editing && marks,
            // The edges of cells without a border show while editing (never in print).
            gridlines: self.editing && gridlines,
            // Where an empty equation, or an empty slot of one, waits for typing.
            placeholders: self.editing,
            ..Default::default()
        };
        kition_doc_render::RenderOptions { display, ..Default::default() }
    }

    /// What the screen shows that is not in the document: the formatting marks (Show/Hide ¶) and the
    /// table gridlines.
    pub(crate) fn shown_marks(&self) -> (bool, bool) {
        let session = self.session.borrow();
        (session.view.marks, session.view.table_gridlines)
    }

    /// After a command ran (`marks`: `shown_marks` before it). The pages are drawn
    /// again when it turned one of them on or off (they are not part of the revision). A dialog it
    /// asked for is the person's only: an agent's call, and a served session's, opens none
    /// (programmatic calls never open dialogs), so its requests are dropped; the person's wait for
    /// the next tool answer (`respond`).
    pub(crate) fn after_run(&mut self, marks: (bool, bool)) {
        let person = self.session.borrow().undo_scope() == kition_kit::kdm::UndoScope::Person;
        if self.shown_marks() != marks {
            self.drawn = self.drawn.saturating_add(1);
        }
        if !person || files::served() {
            self.session().ui_requests.clear();
        }
    }

    fn session(&self) -> RefMut<'_, Session> {
        self.session.borrow_mut()
    }

    /// `pos` as a command takes it: its offset in Unicode scalar values of the document now.
    pub(crate) fn pos_value(&self, pos: &kition_doc_engine::doc::Pos) -> Value {
        kition_doc_engine::cmd::pos_json(&self.session.borrow().doc, pos)
    }

    fn layout(&self) -> Arc<DocLayout> {
        self.session().layout()
    }

    /// Every page's place on the canvas: stacked, each centred on the widest.
    fn areas(layout: &DocLayout) -> Vec<PageArea> {
        let widest = layout.pages.iter().map(|page| f64::from(page.w)).fold(0.0, f64::max);
        let mut y = MARGIN;
        layout
            .pages
            .iter()
            .map(|page| {
                let (w, h) = (f64::from(page.w), f64::from(page.h.min(1e6)));
                let area = PageArea { x: MARGIN + (widest - w) / 2.0, y, w, h };
                y += h + GAP;
                area
            })
            .collect()
    }

    /// The page nearest canvas height `y`.
    fn page_at(areas: &[PageArea], y: f64) -> usize {
        areas.iter().rposition(|area| y >= area.y - GAP / 2.0).unwrap_or(0)
    }

    /// Premultiplied RGBA of the canvas area at (`x`, `y`) at `scale` pixels per point.
    fn compose(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Vec<u8> {
        let mut out = self.pasteboard.repeat(width as usize * height as usize);
        let layout = self.drawn_layout();
        let session = self.session.borrow();
        let doc = self.shown_preedit().map_or(&session.doc, |preedit| &preedit.doc);
        let options = self.render_options();
        for (index, area) in Self::areas(&layout).iter().enumerate() {
            // The part of the page inside the output, in output pixels.
            let px0 = ((area.x - x) * scale).floor().max(0.0);
            let py0 = ((area.y - y) * scale).floor().max(0.0);
            let px1 = ((area.x + area.w - x) * scale).ceil().min(f64::from(width));
            let py1 = ((area.y + area.h - y) * scale).ceil().min(f64::from(height));
            if px1 <= px0 || py1 <= py0 {
                continue;
            }
            let Some(page) = layout.pages.get(index) else { continue };
            let (w, h) = ((px1 - px0) as u32, (py1 - py0) as u32);
            // Page points → canvas points → output pixels → this piece's pixels.
            let view = kurbo::Affine::translate((-px0, -py0)) * kurbo::Affine::scale(scale) * kurbo::Affine::translate((area.x - x, area.y - y));
            let rendered = kition_doc_render::render_region(doc, page, w, h, view, &options);
            blit(&mut out, width, &rendered.pixels, w, px0 as u32, py0 as u32);
        }
        out
    }

    /// Straight-alpha 1:1 pixels of the integer area (`x0`, `y0`) `w` × `h`, from cached pages.
    fn full(&self, x0: i32, y0: i32, w: u32, h: u32) -> Vec<u8> {
        let mut out = self.pasteboard.repeat(w as usize * h as usize);
        let layout = self.drawn_layout();
        // The pages as drawn: a composition shown changes them, not the document's revision.
        let revision = self.revision();
        // Faces added since the pages were drawn (a font the host lent, one of the package) change them.
        let fonts = kition_doc_fonts::FontDb::global().revision();
        if self.cache_fonts.replace(fonts) != fonts {
            self.cache.borrow_mut().clear();
        }
        for (index, area) in Self::areas(&layout).iter().enumerate() {
            let (sx, sy) = (area.x.round() as i32, area.y.round() as i32);
            let (pw, ph) = (area.w.ceil() as i32, area.h.ceil() as i32);
            let (ox0, oy0) = (sx.max(x0), sy.max(y0));
            let (ox1, oy1) = ((sx + pw).min(x0 + w as i32), (sy + ph).min(y0 + h as i32));
            if ox0 >= ox1 || oy0 >= oy1 {
                continue;
            }
            let fresh = self.cache.borrow().get(&index).is_some_and(|(rev, _)| *rev == revision);
            if !fresh {
                let Some(page) = layout.pages.get(index) else { continue };
                let session = self.session.borrow();
                let doc = self.shown_preedit().map_or(&session.doc, |preedit| &preedit.doc);
                let rendered = kition_doc_render::render_page(doc, page, 1.0, &self.render_options());
                drop(session);
                let mut cache = self.cache.borrow_mut();
                if cache.len() >= CACHED_PAGES {
                    cache.clear();
                }
                cache.insert(index, (revision, rendered));
            }
            let cache = self.cache.borrow();
            let Some((_, image)) = cache.get(&index) else { continue };
            let iw = image.width as i32;
            for row in oy0..oy1.min(sy + image.height as i32) {
                let from = (((row - sy) * iw + (ox0 - sx)) * 4) as usize;
                let to = (((row - y0) * w as i32 + (ox0 - x0)) * 4) as usize;
                let len = ((ox1.min(sx + iw) - ox0).max(0) * 4) as usize;
                if let (Some(source), Some(target)) = (image.pixels.get(from..from + len), out.get_mut(to..to + len)) {
                    target.copy_from_slice(source);
                }
            }
        }
        straight(&mut out);
        out
    }

    /// The layout the pages are drawn from: with what an input method composes typed in
    /// (`composing`), else the document's.
    fn drawn_layout(&self) -> Arc<DocLayout> {
        match self.shown_preedit() {
            Some(preedit) => preedit.layout.clone(),
            None => self.layout(),
        }
    }

    /// The caret and the selection (while an input method composes, the caret in the
    /// composition and the line under it).
    fn overlays(&self) -> Vec<ToolOverlay> {
        let layout = self.layout();
        let areas = Self::areas(&layout);
        let preedit = self.preedit_overlays();
        // A selected picture or shape shows its own frame and handles, not the text's tint.
        let object = self.selected_object().is_some();
        let session = self.session.borrow();
        let mut out = Vec::new();
        let at = |page: usize, x: f32, y: f32| areas.get(page).map(|area| (area.x + f64::from(x), area.y + f64::from(y)));
        let (a, b) = session.sel.ordered();
        if let Some(preedit) = preedit {
            out.extend(preedit);
        } else if let Some(block) = kition_doc_engine::cmd::cells::block(&session) {
            // A block of cells is shaded whole, empty cells too.
            for (page, [x0, y0, x1, y1]) in Self::block_rects(&layout, &session, &block) {
                let (Some((x0, y0)), Some((x1, y1))) = (at(page, x0, y0), at(page, x1, y1)) else { continue };
                out.push(ToolOverlay::Highlight { quad: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], color: SELECTION });
            }
        } else if !session.sel.is_collapsed() && !object {
            for (page, rect) in layout.selection_rects(&session.doc, &a, &b, session.page_hint) {
                let (Some((x0, y0)), Some((x1, y1))) = (at(page, rect.x, rect.y), at(page, rect.x + rect.w, rect.y + rect.h)) else { continue };
                out.push(ToolOverlay::Highlight { quad: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], color: SELECTION });
            }
        } else if let Some(caret) = Self::caret_of(&session, &layout).filter(|_| session.sel.is_collapsed())
            && let (Some((ax, ay)), Some((bx, by))) = (at(caret.page, caret.x, caret.top), at(caret.page, caret.x, caret.top + caret.height))
        {
            out.push(ToolOverlay::Line { ax, ay, bx, by, color: CARET, dashed: false });
        }
        drop(session);
        self.text_tool_overlays(&layout, &areas, &mut out);
        self.table_overlays(&layout, &areas, &mut out);
        margin_guides::append(&layout, &areas, &mut out);
        self.flow_overlays(&layout, &areas, &mut out);
        self.object_overlays(&areas, &mut out);
        self.ink_overlays(&areas, &mut out);
        out
    }

    fn respond(&self) -> ToolResponse {
        let status = std::mem::take(&mut self.session().status);
        // The dialogs the person's commands asked for (the engine's `ui_requests`), for
        // the editor to open: each once, in the order asked.
        let mut requests: Vec<ToolRequest> = std::mem::take(&mut self.session().ui_requests).into_iter().filter_map(dialog_request).collect();
        if !status.is_empty() {
            requests.push(ToolRequest::Status { text: status });
        }
        ToolResponse {
            requests,
            overlays: self.overlays(),
            cursor: {
                let layout = self.layout();
                self.text_cursor(&layout, &Self::areas(&layout))
            },
            // A word processor always types: editing keys and text come here.
            busy: true,
            wants_text: true,
        }
    }

    /// The registry's name for a key the host sends (`ArrowLeft` → `Left`).
    fn key_name(key: &str) -> Option<String> {
        let name = match key {
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "ArrowUp" => "Up",
            "ArrowDown" => "Down",
            "Home" | "End" | "PageUp" | "PageDown" | "Enter" | "Tab" | "Backspace" | "Delete" | "Escape" => key,
            " " => "Space",
            other if other.chars().count() == 1 => return Some(other.to_ascii_uppercase()),
            other if other.starts_with('F') && other.len() <= 3 => other,
            _ => return None,
        };
        Some(name.to_owned())
    }

    fn combo(mods: ToolMods, key: &str, shift: bool) -> String {
        let mut combo = String::new();
        if mods.command || mods.control {
            combo.push_str("Mod+");
        }
        if mods.alt {
            combo.push_str("Alt+");
        }
        if mods.shift && shift {
            combo.push_str("Shift+");
        }
        combo.push_str(key);
        combo
    }
}

/// Copies a `w`-wide premultiplied image into `out` (`width` wide) at (`x`, `y`).
/// Commands the engine marks pure that change the document all the same: the history, opening a
/// header or footer for editing (which makes one when there is none), and the `file` commands that
/// make, open, reload, close, save, or encrypt the document (`file.autosave` saves it from then on).
const CHANGES_DOCUMENT: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "header.edit",
    "footer.edit",
    "file.new",
    "file.open",
    "file.save",
    "file.saveAs",
    "file.close",
    "file.encrypt",
    "file.versions",
    "file.autosave",
];

/// Whether running a command changes the document (the catalog's `mutates`).
fn changes_document(spec: &kition_doc_engine::CommandSpec) -> bool {
    spec.mutates || CHANGES_DOCUMENT.contains(&spec.id)
}

fn blit(out: &mut [u8], width: u32, src: &[u8], w: u32, x: u32, y: u32) {
    let row_len = w as usize * 4;
    for (row, source) in src.chunks_exact(row_len).enumerate() {
        let to = ((y as usize + row) * width as usize + x as usize) * 4;
        if let Some(target) = out.get_mut(to..to + row_len) {
            target.copy_from_slice(source);
        }
    }
}

/// Premultiplied to straight alpha, in place.
fn straight(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for channel in px.iter_mut().take(3) {
                *channel = ((u32::from(*channel) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// The extension of `name`, in lower case.
fn extension_of(name: &str) -> String {
    std::path::Path::new(name).extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Whether `name` is a `.kdoc` file (Kition Doc's own format).
fn is_kdoc(name: &str) -> bool {
    std::path::Path::new(name).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("kdoc"))
}

/// `Mod+B` (Kition Doc) as `Cmd+B` (the Kition platform, where Cmd is Control off macOS). The
/// catalogue takes one key a command: of `Mod+Y / Mod+Shift+Z` the first; the editor binds the
/// others it needs itself (`web/src/keys.ts`), and the text tool takes every one (`KitTools::key`).
fn shortcut(text: &str) -> Option<String> {
    text.split(" / ").next().filter(|first| !first.is_empty()).map(|first| first.replace("Mod+", "Cmd+"))
}

/// An engine request (`ui_requests`: `{"open": "font"}`, `{"scrollTo": "caret"}`,
/// `{"toggle": "split"}`, `{"close": true}`) as the dialog the editor opens: its name, and the
/// request's other members as its values (the paste formats, the text to paste).
fn dialog_request(request: Value) -> Option<ToolRequest> {
    let Value::Object(mut members) = request else { return None };
    let name = if let Some(Value::String(name)) = members.remove("open") {
        name
    } else if let Some(Value::String(to)) = members.remove("scrollTo") {
        members.insert("to".into(), Value::String(to));
        "scrollTo".into()
    } else if let Some(Value::String(name)) = members.remove("toggle") {
        name
    } else if members.remove("close").is_some() {
        "close".into()
    } else {
        return None;
    };
    Some(ToolRequest::Dialog { name, params: Value::Object(members) })
}

impl KitDocument for DocDocument {
    /// Opens a Word document (and the other formats Kition Doc reads).
    fn open(name: &str, bytes: &[u8]) -> Result<Self, String> {
        Self::open_with_password(name, bytes, None).map_err(|error| error.to_string())
    }

    /// The document keeps the password its file opened with: its saves write a file that opens only
    /// with it, and never one that anybody opens, until `file.encrypt` takes it away.
    fn open_with_password(name: &str, bytes: &[u8], password: Option<&str>) -> Result<Self, kition_kit::OpenError> {
        use kition_doc_engine::io::{needs_password, wrong_password};
        use kition_kit::OpenError::{PasswordIncorrect, PasswordRequired, Unreadable};
        // Kition Doc's own file: the document its content holds, same id, same objects.
        if is_kdoc(name) || kdm_model::kdoc::is_kdoc(bytes) {
            let file = kdm_model::kdoc::read(bytes).map_err(|error| Unreadable(error.to_string()))?;
            let mut session = files::session(kition_doc_engine::doc::Document::new());
            let kdoc_assets = file.assets.0.keys().cloned().collect();
            session.open_snapshot(&file.content, file.assets).map_err(|error| Unreadable(error.to_string()))?;
            session.read_from(kition_doc_engine::opened::Opened::default());
            session.dirty = false;
            // Its format, which takes no password (`file.encrypt`).
            session.path = Some(name.into());
            session.unknown_entries = file.extra.len();
            return Ok(Self { kdoc_extra: file.extra, kdoc_assets, ..Self::from_session(session).named(name) });
        }
        let Opening { doc, unread, flattened, file, encrypted } =
            kition_doc_engine::io::open_file(name, bytes, password).map_err(|message| match message {
                message if needs_password(&message) => PasswordRequired,
                message if wrong_password(&message) => PasswordIncorrect,
                message => Unreadable(message),
            })?;
        let (doc, file) = files::as_saved(name, doc, file);
        let mut session = files::session(doc);
        session.unread_parts = unread;
        session.flattened = flattened;
        session.password = password.filter(|_| encrypted).map(kition_doc_engine::io::Password::new);
        session.read_from(file.numbered_as(session.doc.clone()));
        Ok(Self::from_session(session).named(name))
    }

    fn file_encrypted(name: &str, bytes: &[u8]) -> bool {
        !is_kdoc(name) && kition_doc_engine::io::is_encrypted(bytes)
    }

    fn encrypted(&self) -> bool {
        self.session.borrow().password.is_some()
    }

    /// A file as a new document (`KitTemplates 1.0` TI1, as `file.fork` forks it): a `.kdoc`
    /// holds its document's KDM state, which gets a new internal id and no history; a Word
    /// package carries no Kition id and comes back unchanged.
    fn fork_file(bytes: &[u8], format: &str) -> Result<Vec<u8>, String> {
        if format != "kdoc" {
            return Ok(bytes.to_vec());
        }
        kition_kit::session::fork_embedded(
            bytes,
            <kdm_model::DocModel as kition_kit::session::KitModel>::schema(),
            collab::embedded_kdm_state,
            collab::replace_kdm_state,
        )
    }

    /// A new document made from a file (`KitTemplates 1.0` TF2, TI4, TI5). A `.dotx` or `.dotm`
    /// is written as a `.docx` (a `.dotm`'s macro project left out, lossy `macros_dropped`); a
    /// `.docx` stays one. In a Word package and a `.kdoc` alike the created and modified times
    /// are `now`, the revision number starts again, `author` and `title` are written into the
    /// document properties, and the comments go unless `comments` is `keep`: in a Word package
    /// with their ranges and texts, in a `.kdoc` the comment threads of its KDM state.
    fn instantiate_format(
        bytes: &[u8],
        format: &str,
        params: &kition_kit::template::InstantiateFormatParams,
    ) -> Result<kition_kit::template::InstantiatedFormat, kition_kit::template::TemplateError> {
        use kition_kit::template::{InstantiatedFormat, Lossy, TemplateError, TemplateProperties};
        let author = params.properties.author.as_deref();
        let title = params.properties.title.as_deref();
        let keep_comments = !params.comments.is_drop();
        let written = params.instantiates_as.as_deref().unwrap_or(format);
        match (format, written) {
            ("kdoc", "kdoc") => {
                let schema = <kdm_model::DocModel as kition_kit::session::KitModel>::schema();
                let bytes = if keep_comments {
                    bytes.to_vec()
                } else {
                    kition_kit::session::drop_embedded_comments(bytes, schema, collab::embedded_kdm_state, collab::replace_kdm_state)
                        .map_err(TemplateError::invalid)?
                };
                let (bytes, wrote) = kdm_model::kdoc::with_new_properties(&bytes, &params.now, author, title)
                    .map_err(|error| TemplateError::invalid(error.to_string()))?;
                let properties = TemplateProperties {
                    author: author.filter(|_| wrote.author).map(str::to_owned),
                    title: title.filter(|_| wrote.title).map(str::to_owned),
                };
                Ok(InstantiatedFormat { bytes, format: format.to_owned(), lossy: Vec::new(), properties })
            }
            ("docx" | "dotx" | "dotm", "docx") => {
                let ask = kition_doc_engine::instance::Ask { now: &params.now, author, title, keep_comments };
                let made = kition_doc_engine::instance::word_instance(bytes, format, written, ask).map_err(TemplateError::invalid)?;
                let lossy = if made.macros_dropped {
                    vec![Lossy { code: "macros_dropped".into(), detail: "The macros of the .dotm are left out: a .docx holds no macros.".into() }]
                } else {
                    Vec::new()
                };
                let properties = TemplateProperties {
                    author: author.filter(|_| made.author).map(str::to_owned),
                    title: title.filter(|_| made.title).map(str::to_owned),
                };
                Ok(InstantiatedFormat { bytes: made.bytes, format: written.to_owned(), lossy, properties })
            }
            // A web page has no place for Kition data, properties or comments of the kind asked
            // for: it comes back byte for byte (document data D2).
            ("html", "html") => Ok(InstantiatedFormat::unchanged(bytes, format)),
            _ => Err(TemplateError::unsupported(format!("Kition Doc makes no {written} document from a {format} file"))),
        }
    }

    /// A new, empty document on a page `width` × `height` points: Letter, Kition Doc's default, with no
    /// size (0 × 0). A person's New document is [`DocDocument::create_blank`].
    fn create(name: &str, width: u32, height: u32) -> Result<Self, String> {
        let mut document = kition_doc_engine::doc::Document::new();
        if (width, height) != (0, 0) {
            document.last_section = kition_doc_engine::cmd::page::new_page(width as f32, height as f32)?;
        }
        Ok(Self::new_document(name, document))
    }

    fn width(&self) -> u32 {
        let layout = self.layout();
        let widest = layout.pages.iter().map(|page| f64::from(page.w)).fold(612.0, f64::max);
        (widest + 2.0 * MARGIN).round() as u32
    }

    fn height(&self) -> u32 {
        let layout = self.layout();
        let areas = Self::areas(&layout);
        areas.last().map_or(2.0 * MARGIN + 792.0, |area| area.y + area.h + MARGIN).round() as u32
    }

    /// What is in the document: `empty` and nothing more with no text and no object in the body, else
    /// its pages and words, what could not be read of the file it was opened from or was found nested
    /// too deep in it, and the pictures its file lacks (`left_out`): an agent reads this line in the
    /// answers to an open and a save.
    fn summary(&self) -> String {
        let pages = self.layout().pages.len();
        let session = self.session.borrow();
        let blank = session.doc.body.iter().all(|block| block.as_para().is_some_and(|para| para.text.is_empty() && para.objects.is_empty()));
        if blank {
            return "empty".to_owned();
        }
        let (_, words) = self.listed(&session);
        drop(session);
        let (pages, words) = (left_out::counted(pages, "page"), left_out::counted(words, "word"));
        format!("{pages}, {words}{}{}", self.parts_not_read() + &self.nested_too_deep(), self.pictures_left_out())
    }

    fn revision(&self) -> u64 {
        // The caret moves without changing the document; the overlays follow it either way. A
        // composition shown changes the pages drawn, not the document (`composing`), and so does
        // the caret going into a header or footer or out of it in the editor (the body faded,
        // `stories`). Without the editing look the pages are the same: where the caret goes, and
        // the selection put back after an agent's step, changes nothing.
        let header_footer = self.editing && self.editing_header_footer();
        let (was, changes) = self.look.get();
        let changes = if was == header_footer { changes } else { changes.saturating_add(1) };
        self.look.set((header_footer, changes));
        self.session.borrow().rev().saturating_add(self.drawn).saturating_add(changes)
    }

    /// Never while the document is open for commenting only: comments reach the others through
    /// the KDM state, and the file is not this person's to save.
    fn dirty(&self) -> bool {
        let session = self.session.borrow();
        session.dirty && !session.comment_only()
    }

    fn render(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let (width, height) = (width.clamp(1, MAX_RENDER_SIDE), height.clamp(1, MAX_RENDER_SIDE));
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        if scale < 1.0 {
            let (x0, y0) = (x.floor() as i32, y.floor() as i32);
            let span_x = ((f64::from(width) / scale).ceil() as i32).max(1);
            let span_y = ((f64::from(height) / scale).ceil() as i32).max(1);
            return self.render_area(x0, y0, x0.saturating_add(span_x), y0.saturating_add(span_y), width, height);
        }
        if scale == 1.0 && x.fract() == 0.0 && y.fract() == 0.0 {
            return Ok(self.full(x as i32, y as i32, width, height));
        }
        let mut out = match self.banded(x, y, scale, width, height) {
            Some(out) => out,
            None => self.compose(x, y, scale, width, height),
        };
        straight(&mut out);
        Ok(out)
    }

    fn render_area(&self, x0: i32, y0: i32, x1: i32, y1: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let w = u32::try_from(x1.saturating_sub(x0).max(1)).unwrap_or(1).min(MAX_RENDER_SIDE);
        let h = u32::try_from(y1.saturating_sub(y0).max(1)).unwrap_or(1).min(MAX_RENDER_SIDE);
        let full = self.full(x0, y0, w, h);
        Ok(raster::render_area(Frame { rgba: &full, width: w, height: h }, 0, 0, w as i32, h as i32, width, height))
    }

    /// What the document's host is asked to lend (engine contract E9b): the faces its text is laid
    /// out with that are not here, each regular or bold, upright or italic, as the text is. They are
    /// the fonts the document names, or for one nobody has the first of its stand-ins the host has;
    /// what the host lent decides the next layout, so it is asked again until nothing is missing.
    /// The families the document names that the host did not list are asked for by that name: it
    /// may know them by another.
    ///
    /// A host that does not say which families it can lend is asked for every font the document
    /// names and every stand-in, any face of each. In the page the host tells before it is asked
    /// anything, so until then there is nothing to say.
    fn font_families(&self) -> Vec<kition_kit::fonts::FontUse> {
        let fonts = kition_doc_fonts::FontDb::global();
        let lendable = fonts.lendable();
        if !lendable.is_empty() {
            fonts.offer_host_fonts();
            self.session().want_fonts();
            let needed = fonts.ask_host().into_iter().map(|face| kition_kit::fonts::FontUse {
                font_family: face.family,
                weight: Some(if face.bold { 700 } else { 400 }),
                italic: Some(face.italic),
            });
            let listed: std::collections::HashSet<String> = lendable
                .iter()
                .flat_map(|(family, local_names)| std::iter::once(family).chain(local_names))
                .map(|name| name.to_lowercase())
                .collect();
            let named = kition_doc_engine::cmd::format::used_fonts(&self.session.borrow());
            let unlisted = named.into_iter().filter(|name| !listed.contains(&name.to_lowercase())).map(kition_kit::fonts::FontUse::family);
            return needed.chain(unlisted).collect();
        }
        if fonts.is_from_package() {
            return Vec::new();
        }
        let (latin, east_asian) = kition_doc_engine::cmd::format::used_font_slots(&self.session.borrow());
        let stand_ins: Vec<String> = latin
            .iter()
            .flat_map(|name| kition_doc_fonts::word::stand_ins(name, false))
            .chain(east_asian.iter().flat_map(|name| kition_doc_fonts::word::stand_ins(name, true)))
            .map(str::to_owned)
            .collect();
        let mut seen = std::collections::HashSet::new();
        latin
            .into_iter()
            .chain(east_asian)
            .chain(stand_ins)
            .filter(|name| seen.insert(name.to_lowercase()))
            .map(kition_kit::fonts::FontUse::family)
            .collect()
    }

    /// The font files the host lent, ahead of the faces Kition Doc ships under the same names
    /// (engine contract E9b).
    fn add_fonts(files: Vec<kition_kit::fonts::FontFile>) -> usize {
        kition_doc_fonts::FontDb::global().add_lent_fonts(files.into_iter().map(|file| (file.bytes, file.indices)).collect())
    }

    /// The files of the kit's own `resources/fonts/` folder the document's text needs (engine contract E9c):
    /// it is laid out as with every one of them here.
    fn package_resources(&self) -> Vec<String> {
        let fonts = kition_doc_fonts::FontDb::global();
        if !fonts.is_from_package() {
            return Vec::new();
        }
        if fonts.package_wants().is_empty() {
            self.session().want_fonts();
        }
        kition_kit::resources::paths(kition_kit::resources::FONTS, fonts.package_wants())
    }

    fn add_package_resource(path: &str, bytes: Vec<u8>) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path)
            .is_some_and(|file| kition_doc_fonts::FontDb::global().add_package_font(file, bytes) > 0)
    }

    /// The characters of the document whose fonts did not come yet: looking its text through finds them.
    fn interim_text(&self) -> Vec<kition_kit::fonts::InterimText> {
        if self.package_resources().is_empty() {
            return Vec::new();
        }
        let texts = kition_doc_fonts::FontDb::global().interim_text().into_iter();
        texts
            .map(|text| kition_kit::fonts::InterimText {
                path: format!("{}/{}", kition_kit::resources::FONTS, text.file),
                family: text.family.to_owned(),
                weight: text.weight,
                italic: text.italic,
                characters: text.characters,
            })
            .collect()
    }

    fn add_interim_glyphs(path: &str, weight: u16, glyphs: &[i32]) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path)
            .is_some_and(|file| kition_doc_fonts::FontDb::global().add_interim_glyphs(file, weight, glyphs))
    }

    /// The families the host can lend: the Font box offers them (`font.list`, group `available`),
    /// and text is drawn in them once they are lent.
    fn set_font_families(families: &[kition_kit::fonts::FontFamilyEntry]) {
        kition_doc_fonts::FontDb::global()
            .set_lendable(families.iter().map(|entry| (entry.font_family.clone(), entry.local_names.clone())).collect());
    }

    /// What is wrong with the document (KHP A21): see [`check`].
    fn check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        let layout = self.layout();
        check::check(&self.session.borrow().doc, Some(&layout))
    }

    fn execute(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.refuse_unknown(command, &params)?;
        let params = self.comment_named(command, params)?;
        self.clipboard_gate(command, &params, false)?;
        let params = self.resolved(command, params);
        self.aim(command, &params)?;
        let selection = self.session.borrow().sel.clone();
        let marks = self.shown_marks();
        let paste = self.paste_start(command, &params, None);
        let answer = self.on_clipboard_of(false, |session| session.run(command, &params)).map_err(|error| error.to_string())?;
        self.note_paste(paste);
        self.selection_active |= self.session.borrow().sel != selection || matches!(command, "select.range" | "caret.set");
        self.note_inserted_chart(command, &params, &answer);
        self.settle_preedit();
        self.after_run(marks);
        Ok(answer)
    }

    fn undo_step(&self) -> Option<u64> {
        Some(self.session.borrow().undo_step())
    }

    /// The step's selection goes with it, as with an undo's.
    fn take_back_step(&mut self, step: u64) -> Result<bool, String> {
        let marks = self.shown_marks();
        let taken = self.session().take_back_step(step);
        if taken {
            self.settle_preedit();
            self.after_run(marks);
        }
        Ok(taken)
    }

    /// The document: its pages (with where each lies on the canvas), the caret's page, words,
    /// the selection, and the history.
    fn inspect(&self) -> Result<Value, String> {
        // The selected shape or chart, for the editor's shared Shape Format and Chart Design controls.
        let selected = self.selected_object().filter(|(_, uid, _)| *uid > 0).map(|(_, uid, _)| uid).or_else(|| self.chart_just_inserted());
        let is_chart = selected.is_some_and(|uid| {
            let session = self.session.borrow();
            session
                .doc
                .find_shape(uid)
                .and_then(|p| session.doc.para_at(&p)?.object_at(p.off).cloned())
                .is_some_and(|o| matches!(o, kition_doc_engine::doc::InlineObject::Graphic { .. }))
        });
        let (shape, chart) = match selected {
            Some(uid) if is_chart => (None, Some(kition_doc_doc::ids::shape(uid))),
            Some(uid) => (Some(kition_doc_doc::ids::shape(uid)), None),
            None => (None, None),
        };
        // Every selected drawing object (the selected one, then those added with Shift), for
        // grouping.
        let shapes: Vec<String> = shape.iter().cloned().chain(self.also_selected_ids()).collect();
        let layout = self.layout();
        let areas = Self::areas(&layout);
        let pages: Vec<Value> = areas
            .iter()
            .enumerate()
            .map(|(index, area)| json!({ "index": index, "area": { "x": area.x, "y": area.y, "width": area.w, "height": area.h } }))
            .collect();
        let gesture = self.object_drag_page().is_some();
        let picture = self.picture_box(&areas);
        // What an input method composes, and where a composition starts (the editor puts the
        // input method's text input there): session state, never in the file.
        let preedit = self.preedit_info();
        let input_at = self.input_at(&layout, &areas);
        let selects_table = self.selects_table_first();
        // The person's paste just made, for the paste options button: session state.
        let pasted = self.pasted_info(&layout, &areas);
        let session = self.session.borrow();
        let caret = Self::caret_of(&session, &layout);
        let page = caret.as_ref().map_or(session.page_hint, |caret| caret.page);
        // Where the caret is on the canvas (the selection's moving end), so the editor can keep it
        // in view: session state, never in the file.
        let caret = caret.and_then(|caret| {
            let area = areas.get(caret.page)?;
            Some(json!({ "page": caret.page, "x": area.x + f64::from(caret.x), "top": area.y + f64::from(caret.top), "height": f64::from(caret.height) }))
        });
        // Whether Escape has something to cancel: a gesture, a shape chosen to draw, or a
        // selection (text or an object). The editor gives Escape to the text tool only then, so
        // an Escape with nothing to cancel is left to the host (in Focus it leaves Focus).
        let escape = gesture
            || self.text_tool.gesture.is_some()
            || session.painter.is_some()
            || session.view.draw.shape.is_some()
            || !session.sel.is_collapsed();
        // Whether the selection is the whole story (Select All, or three clicks in the selection
        // bar): the view stays where it is.
        let all = !session.sel.is_collapsed() && {
            let (a, b) = session.sel.ordered();
            a == session.doc.start_of(a.story) && b == session.doc.end_of(a.story)
        };
        // A block of whole table cells selected: editor state, read from the selection.
        let cells = kition_doc_engine::cmd::cells::block(&session).map(|block| {
            json!({
                "table": block.table.0,
                "rows": [block.rows.0, block.rows.1],
                "columns": [block.cols.0, block.cols.1],
                "count": block.cells(&session.doc).len(),
                "whole": if block.whole_table(&session.doc) { Some("table") } else if block.whole_rows(&session.doc) { Some("rows") } else { None },
            })
        });
        // The format painter held: once, or until put down (double-clicked).
        let painter = session.painter.as_ref().map(|(_, _, sticky)| if *sticky { "sticky" } else { "once" });
        let (blocks, words) = self.listed(&session);
        let fragment = session.selected_fragment();
        let selection = fragment.plain_text();
        let selected = selection.chars().count();
        Ok(json!({
            "documentRevision": session.rev(),
            "blocks": blocks,
            "pages": pages,
            "page": page,
            "caret": caret,
            "preedit": preedit,
            "inputAt": input_at,
            "words": words,
            "selected": selected,
            "findSeed": if selected <= 200 && !selection.contains('\n') { selection.as_str() } else { "" },
            // The selection's words as the status bar shows them, "selected / total":
            // counted as `file.wordCount` counts (a Chinese character or punctuation mark a word); and
            // whether they are among `words`, which may leave the text box or note they are in out.
            "selectedWords": session.words_in(&fragment),
            "selectionCounted": session.selection_counted(),
            // Where the caret is (`body`, `headerFooter`, `textBox`, `note`, `comment`), and whether an equation is
            // being edited: the editor's contextual tabs follow them.
            "story": match session.sel.focus.story {
                kition_doc_engine::doc::StoryRef::Body => "body",
                kition_doc_engine::doc::StoryRef::Part(id) => match session.doc.parts.get(&id).map(|part| part.kind) {
                    Some(kition_doc_engine::doc::PartKind::TextBox) => "textBox",
                    Some(kition_doc_engine::doc::PartKind::Footnote | kition_doc_engine::doc::PartKind::Endnote) => "note",
                    Some(kition_doc_engine::doc::PartKind::Comment) => "comment",
                    _ => "headerFooter",
                },
            },
            "equation": session.math.is_some(),
            // Whether what is typed in an equation is normal text (Equation › Normal Text).
            "equationNormalText": session.math_normal_text,
            "shape": shape,
            "shapes": shapes,
            // The selected picture: where it is on the canvas and how text wraps it.
            "picture": picture,
            "chart": chart,
            "escape": escape,
            "all": all,
            "painter": painter,
            "cells": cells,
            // What Cmd+A selects first: the table the caret is in, else everything.
            "selectsTable": selects_table,
            "pasted": pasted,
            // The commands that could only answer that there is nothing for them here: grey for a person.
            "idle": idle::commands(&session, &shapes),
            // What the forms and the menus show of what there is now.
            "now": present::values(&session),
            "canUndo": session.can_undo(),
            "canRedo": session.can_redo(),
        }))
    }

    /// The commands an agent is offered through the person's editor: those it may call
    /// ([`agent::allowed`]), as Kition's tools offer them to the headless kit's agent; the
    /// editor's own commands are not an agent's.
    fn agent_commands(&self) -> Vec<KitCommand> {
        let mut commands = self.commands();
        commands.retain(|command| crate::agent::allowed(&command.id) && !crate::files::AGENT_EXCLUDED.contains(&command.id.as_str()));
        comments::declare(&mut commands, true);
        describe::paragraph_insert(&mut commands);
        commands
    }

    fn commands(&self) -> Vec<KitCommand> {
        let mut commands: Vec<kition_kit::KitCommand> = {
            let session = self.session.borrow();
            session
                .registry
                .all()
                .iter()
                .map(|spec| {
                    let menu: Vec<String> = spec.location.split('›').map(|part| part.trim().to_owned()).filter(|part| !part.is_empty()).collect();
                    KitCommand {
                        id: spec.id.to_owned(),
                        title: spec.label.trim_end_matches('…').to_owned(),
                        menu: (!menu.is_empty() && !NOT_MENUS.contains(&menu[0].as_str())).then_some(menu),
                        shortcut: shortcut(spec.shortcut_on(self.platform)),
                        params: Some(spec.params.to_owned()),
                        mutates: changes_document(spec),
                        enabled: (spec.enabled)(&session).is_none(),
                        ..Default::default()
                    }
                    .with_kit_schema()
                })
                .collect()
        };
        // Served for a host, the kit starts no program: Read Aloud is not there (KHP A45). (The
        // editor's commands are listed: Kition's tools keep them from agents, `agent.editorOnly`.)
        if files::served() {
            commands.retain(|command| !files::AGENT_EXCLUDED.contains(&command.id.as_str()));
            describe::paragraph_insert(&mut commands);
        }
        kition_kit::files::declare(&mut commands, files::FILES);
        describe::describe(&mut commands);
        // Whoever calls a kit a host serves calls it as an agent does.
        comments::declare(&mut commands, files::served());
        for command in &mut commands {
            if let Some(schema) = command.schema.as_mut() {
                params::complete(&command.id, schema);
            }
            acts::declare(command);
        }
        commands
    }

    fn editor_state(&self) -> Value {
        let mut state = Self::state_of(&self.session.borrow());
        state["activeSelection"] = json!(self.selection_active);
        // An agent's step that selected (`select.range`, a find) holds for the call's later steps:
        // an editor runs each of an agent's steps in the agent's state, put back between them.
        state["agentSelected"] = json!(self.agent_selected.get());
        // So does what an agent's step copied: a later step of the call pastes it.
        state["agentCopied"] = json!(self.own_clipboard.at());
        state
    }

    fn restore_editor_state(&mut self, saved: &Value) -> Result<(), String> {
        // The worker restores the state it captured immediately before this batch.
        // Our import has already followed its endpoints through the change.
        if self.before_live_receive.take().as_ref() == Some(saved) {
            return Ok(());
        }
        self.restore_selection_state(saved)
    }

    fn carry_kdm_state_objects(&mut self, previous: &Self) -> Result<(), String> {
        if kition_doc_engine::io::is_word_package(&self.format) {
            let previous = previous.session.borrow();
            self.session().restore_comments(|doc| kition_doc_engine::kdm_bridge::reconcile_file_comments(&previous.doc, doc));
        }
        self.validating_reread = true;
        Ok(())
    }

    fn fork_for_premises(&self) -> Result<Self, String> {
        let mut fork = Self::from_session(self.session.borrow().fork_for_premises().map_err(|error| error.to_string())?);
        fork.planning = true;
        fork.format = self.format.clone();
        fork.selection_active = self.selection_active;
        fork.own_clipboard = self.own_clipboard.clone();
        fork.agent_selected.set(self.agent_selected.get());
        Ok(fork)
    }

    fn reconcile_reread(&mut self, fresh: &Self) -> Result<bool, String> {
        let mut state = fresh.editor_state();
        let after = fresh.session.borrow().doc.clone();
        self.session().reread_document(&after).map_err(|error| error.to_string())?;
        // A change to an unknown entry alone leaves the shared version unchanged.
        self.checkpoint_file = None;
        // What is saved next goes over the new file.
        let read = self.session.borrow().doc.clone();
        let opened = fresh.session.borrow().opened.numbered_as(read);
        // With the password that opened it: the next save writes the file under the one it has now.
        self.session().password = fresh.session.borrow().password.clone();
        self.session().read_from(opened);
        // With what else it holds now that this build does not know.
        self.kdoc_extra.clone_from(&fresh.kdoc_extra);
        self.kdoc_assets.clone_from(&fresh.kdoc_assets);
        self.session().unknown_entries = fresh.kdoc_extra.len();
        self.session().says_of_its_file_as(&fresh.session.borrow());
        // The retained KDM state follows text edits before the caret as well as paragraph moves.
        state["positions"] = Self::state_of(&self.session.borrow())["positions"].clone();
        self.restore_selection_state(&state)?;
        Ok(true)
    }

    fn set_context(&mut self, context: &kition_kit::CallContext) -> Result<(), String> {
        self.apply_context(context)
    }

    fn batch_settler(&self) -> Option<kition_kit::BatchSettler> {
        Some(settle::settler())
    }

    fn derived(&self, ids: &[Value], names: &[String]) -> Result<Vec<kition_kit::DerivedValues>, String> {
        Ok(self.derived_objects(ids, names))
    }

    fn under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        self.under_call(command, params)
    }

    /// The paragraphs among `ids` that are merged into the one before them (a Backspace at a
    /// paragraph's start): their records stay in the KDM state with a merge anchor, so text typed into
    /// one concurrently stays with it, but the document no longer shows them on their own. A write
    /// that holds one by id is refused as `deleted`.
    fn gone(&self, ids: &[Value], _changes: &[Value]) -> Result<Vec<Value>, String> {
        let session = self.session.borrow();
        let Some(kdm) = session.kdm() else { return Ok(Vec::new()) };
        let merged = kdm.merged_paragraphs();
        Ok(ids.iter().filter(|id| id.as_str().is_some_and(|id| merged.iter().any(|m| m == id))).cloned().collect())
    }

    fn under_step(&self, command: &str, params: &Value, _step: &kition_kit::PremiseStep) -> Result<Option<kition_kit::Under>, String> {
        // Prefix planning already executed earlier steps on an isolated session.
        // Read its actual selection and mode rather than predicting them again.
        if self.planning {
            self.pass.actual_state();
        }
        Ok(Some(self.under_call(command, params)?.unwrap_or_default()))
    }

    /// The session's mail merge list (Kit Process Protocol external inputs): set by a person
    /// (Select Recipients names a file or takes rows, which an agent may not run) and read by the
    /// merge commands, no stored field holds it. Its fingerprint is that of its fields and rows.
    fn external_inputs(&self) -> Result<Vec<kition_kit::ExternalInput>, String> {
        let session = self.session.borrow();
        let merge = &session.merge;
        let value = serde_json::json!([merge.kind, merge.headers, merge.rows]);
        Ok(vec![kition_kit::ExternalInput { name: acts::MERGE_SOURCE.to_owned(), fingerprint: Some(family::fingerprint_of(&value)) }])
    }

    fn covered(&self, command: &str, params: &Value, objects: &[kition_kit::CoveredAsk]) -> Result<Option<kition_kit::CoveredAt>, String> {
        self.covered_call(command, params, objects)
    }

    fn content_at(&self, ask: &kition_kit::ContentAsk, _history: &dyn kition_kit::HistoricalBlobs) -> Result<Option<bool>, String> {
        Ok(self.content_call(ask))
    }

    fn disabled_commands(&self) -> Vec<String> {
        let session = self.session.borrow();
        session.registry.all().iter().filter(|spec| (spec.enabled)(&session).is_some()).map(|spec| spec.id.to_owned()).collect()
    }

    /// The document as `.docx`, or in the format `name`'s extension asks for. A
    /// save stamps the file it writes (modified time, revision) when the document changed since
    /// it was last saved or opened; saving with nothing new writes the same bytes again (with a
    /// password, the same document: each save encrypts it anew). The
    /// stamp goes into the bytes only, never the document or its KDM state: saving is not an edit
    /// of a shared document, and the KDM state a host stores beside the file reopens with it as
    /// the same version.
    ///
    /// Served headless for agents (`files::served`), every command that changes the document
    /// stamps it as it runs (`Session::stamp_edits`): the stamp is part of the write's
    /// receipt, and the save writes the document as it is. What a write's receipt says is then
    /// exactly what the saved file holds, who last modified it included. A batch of object-model
    /// operations (no command) is not stamped.
    ///
    /// The document's own file is written whatever became of its pictures: what a person wrote is
    /// never held back by one. What it lacks is noted, for the editor and the summary to say
    /// (`left_out`), and the next save tries again. A copy that would lack a picture is refused.
    ///
    /// A document with a password is written in no format that has no place for one: everybody could
    /// read that file.
    fn save(&self, name: Option<&str>) -> Result<Vec<u8>, String> {
        let name = name.unwrap_or("document.docx");
        if self.encrypted() {
            kition_doc_engine::io::keeps_password(name)?;
        }
        let own = self.is_own_file(name);
        if let Some(bytes) = self.unchanged_file(name) {
            self.session().wrote_state();
            if own {
                self.left_out.borrow_mut().lacking = Default::default();
            }
            return Ok(bytes);
        }
        // Kition Doc's own file: the KDM state's content.
        if is_kdoc(name) {
            let bytes = self.kdoc_file()?;
            let mut session = self.session.borrow_mut();
            session.wrote_state();
            if own {
                self.left_out.borrow_mut().lacking = session.lacking();
            }
            return Ok(bytes);
        }
        // Another format holds the pictures themselves. Plain text holds none, and only a Word
        // package the parts kept verbatim.
        let (pictures, parts) = (extension_of(name) != "txt", kition_doc_engine::io::can_encrypt(name));
        if own {
            let mut lacking = if pictures { self.session().lacking() } else { Default::default() };
            if !parts {
                lacking.parts.clear();
            }
            self.left_out.borrow_mut().lacking = lacking;
        } else if pictures {
            self.session().has_its_pictures(parts).map_err(|error| error.to_string())?;
        }
        // Served, every command stamped the document as it ran (its receipt says so): the save
        // writes it as it is. Otherwise a save stamps the bytes only (see above).
        // A Word package carries no Kition identity (document-data A1).
        let doc = if files::served() { self.session.borrow_mut().saved_as_is() } else { self.session.borrow_mut().save_stamped() };
        // With the password `file.encrypt` set, a Word package opens only with it.
        let bytes = self.session.borrow().file_bytes(name, &doc);
        if bytes.is_err() {
            self.session().save_dropped();
        }
        bytes
    }

    fn mark_saved(&mut self) {
        self.session().file_saved();
    }

    fn save_dropped(&mut self) {
        self.session().save_dropped();
    }
}

impl KitTools for DocDocument {
    fn tools(&self) -> Vec<ToolInfo> {
        vec![ToolInfo { id: "text".into(), label: "Text".into(), shortcut: None, icon: "tool-type".into(), group: 0 }]
    }

    fn tool(&self) -> String {
        "text".into()
    }

    fn select_tool(&mut self, id: &str, _zoom: f64) -> Result<ToolResponse, String> {
        if id != "text" {
            return Err(format!("no tool {id}"));
        }
        Ok(self.respond())
    }

    fn pointer(&mut self, event: &ToolPointer) -> Result<ToolResponse, String> {
        let layout = self.layout();
        let areas = Self::areas(&layout);
        self.track_pointer(event);
        // Pictures, shapes and text box borders before the text under them (unless the text tool
        // holds a press); an object's drag stays in the coordinates of the page it started on.
        if self.text_tool.gesture.is_none() {
            let page = Self::page_at(&areas, event.y);
            if let Some((opage, oarea)) =
                self.object_drag_page().and_then(|p| areas.get(p).map(|a| (p, *a))).or_else(|| areas.get(page).map(|a| (page, *a)))
                && self.object_pointer(event, opage, event.x - oarea.x, event.y - oarea.y)?
            {
                self.settle_preedit();
                return Ok(self.respond());
            }
        }
        // A table's borders, handle and selection zones before the text in and around it.
        if self.text_tool.gesture.is_none() && self.table_pointer(event, &layout, &areas)? {
            self.settle_preedit();
            return Ok(self.respond());
        }
        self.text_pointer(event, &layout, &areas)?;
        self.settle_preedit();
        Ok(self.respond())
    }

    fn key(&mut self, key: &str, mods: ToolMods, zoom: f64) -> Result<ToolResponse, String> {
        let marks = self.shown_marks();
        // Backspace, Delete and Enter edit the text as typing does: the area they change.
        self.damage = None;
        let plain = !mods.command && !mods.control && !mods.alt && !mods.shift;
        let before = (plain && matches!(key, "Backspace" | "Delete" | "Enter") && self.preedit.is_none()).then(|| (self.layout(), self.revision()));
        let answer = self.key_press(key, mods, zoom);
        self.settle_preedit();
        self.after_run(marks);
        if let Some((before, revision)) = before.filter(|_| answer.is_ok() && self.preedit.is_none() && self.shown_marks() == marks) {
            self.typing_damage(&before, revision);
        }
        answer
    }

    fn text(&mut self, text: &str, _zoom: f64) -> Result<ToolResponse, String> {
        // The pages as they were drawn, for the area the text changes (none while an input method
        // composes: its text is drawn from a layout of its own).
        self.damage = None;
        let before = self.preedit.is_none().then(|| (self.layout(), self.revision()));
        self.typed(text)?;
        if let Some((before, revision)) = before.filter(|_| self.preedit.is_none()) {
            self.typing_damage(&before, revision);
        }
        Ok(self.respond())
    }

    fn preedit(&mut self, text: &str, cursor: u32, _zoom: f64) -> Option<Result<ToolResponse, String>> {
        self.set_preedit(text, cursor as usize);
        Some(Ok(self.respond()))
    }

    /// The area the last typed text changed; everything after any other event.
    fn take_damage(&mut self) -> Option<kition_kit::tools::ToolDamage> {
        self.damage.take()
    }

    fn state(&mut self, _x: f64, _y: f64, _mods: ToolMods, _zoom: f64) -> ToolResponse {
        self.respond()
    }
}

impl DocDocument {
    /// Text typed or chosen in an input method, into the document (the text tool's `text`).
    fn typed(&mut self, text: &str) -> Result<(), String> {
        // What an input method chose ends its composition, a step of its own (`composing`).
        let committed = self.commit_preedit();
        // In Read Mode typing changes nothing, and says nothing either (the bar under the ribbon says why).
        let reading = self.session.borrow().read_mode_refuses("text.insert");
        if !reading && !text.is_empty() && text.chars().all(|c| !c.is_control()) {
            // In an equation the text goes into it.
            if !self.type_in_equation(text)? {
                // Typed on a selected picture, the text goes in before it and the picture stays (an
                // agent's `text.insert` replaces the selection as before).
                self.caret_before_selected_picture();
                self.session().run("text.insert", &json!({ "text": text })).map_err(|error| error.to_string())?;
            }
        }
        if committed {
            self.session().close_typing();
        }
        Ok(())
    }

    /// The area an edit of the text changed since the pages laid out `before` (at `revision`), for
    /// `take_damage`; the bands it does not reach are kept.
    fn typing_damage(&mut self, before: &DocLayout, revision: u64) {
        self.damage = damage::between(before, &self.layout());
        if let Some(damage) = &self.damage {
            self.carry_bands(revision, damage);
        }
    }

    /// Keys typed while the editor was still waiting for the engine's answer to the one before:
    /// each character goes in as it would have from its own key,
    /// one `text.insert` each, so AutoCorrect, AutoFormat and the undo steps are those of typing
    /// them one by one, but the pages are laid out and drawn once, after the last (the editor
    /// sends the last key as the text tool's text, whose answer carries the caret).
    pub fn type_keys(&mut self, text: &str) -> Result<(), String> {
        let mut buffer = [0u8; 4];
        for key in text.chars().take(MAX_TYPED_KEYS) {
            self.typed(key.encode_utf8(&mut buffer))?;
        }
        Ok(())
    }

    /// Several of the editor's own reads at once: `list` is a
    /// JSON array of `[command, params]`, each a command that changes nothing (`format.state`,
    /// `view.state`, `style.list`, ...). Answers a JSON array with each one's result in the same
    /// place, `null` where it failed or would change the document. Asked through the editor's own
    /// call (`invoke`), it reads `inspect()` none of the times the commands one by one did.
    pub fn queries(&mut self, list: &str) -> String {
        let asked: Vec<Value> = serde_json::from_str::<Value>(list).ok().and_then(|value| value.as_array().cloned()).unwrap_or_default();
        let answers: Vec<Value> = asked.iter().take(MAX_QUERIES).map(|ask| self.query(ask).unwrap_or(Value::Null)).collect();
        Value::Array(answers).to_string()
    }

    fn query(&mut self, ask: &Value) -> Option<Value> {
        let command = ask.get(0)?.as_str()?;
        let params = ask.get(1).cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
        let pure = self.session.borrow().registry.get(command).is_some_and(|spec| !changes_document(spec));
        if !pure {
            return None;
        }
        self.execute(command, params).ok()
    }

    /// Whether a list command (`paragraph.bullets`, `paragraph.numbering`, `paragraph.multilevel`)
    /// chosen in the editor takes the list off, as every selected paragraph is in it already: the
    /// editor then runs it with `off`. An agent's call always makes the list.
    pub fn list_chosen_again(&self, command: &str, params: &Value) -> bool {
        kition_doc_engine::cmd::para::list_chosen_again(&self.session.borrow(), command, params)
    }

    /// Whether Cmd+A selects the table the caret is in (not yet the whole table selected).
    fn selects_table_first(&self) -> bool {
        let session = self.session.borrow();
        let Some((table, ..)) = session.sel.focus.path.cell() else { return false };
        session.doc.table(session.sel.focus.story, &table).is_some()
            && !kition_doc_engine::cmd::cells::block(&session).is_some_and(|block| block.whole_table(&session.doc))
            && session.column_segments().is_none()
            && session.math.is_none()
    }

    /// A key for the text tool (see `KitTools::key`).
    fn key_press(&mut self, key: &str, mods: ToolMods, _zoom: f64) -> Result<ToolResponse, String> {
        if self.object_key(key, mods)? {
            return Ok(self.respond());
        }
        // Escape drops a press under way (the text stays put), then puts down the format painter.
        if key == "Escape" && (self.cancel_table_gesture() || self.cancel_text_gesture() || self.session().painter.take().is_some()) {
            return Ok(self.respond());
        }
        let Some(name) = Self::key_name(key) else { return Ok(self.respond()) };
        // In an equation the editing keys and the arrows are its own.
        if self.equation_key(&name, mods)? {
            return Ok(self.respond());
        }
        let plain = !mods.command && !mods.control && !mods.alt && !mods.shift;
        // Backspace at the start of the paragraph after a table changes nothing (the
        // command, an agent's, still steps into the last cell).
        if name == "Backspace" && plain && kition_doc_engine::cmd::text::backspace_enters_table(&self.session.borrow()) {
            return Ok(self.respond());
        }
        // Cmd+A in a table selects the table first, all at the second (an
        // agent's edit.selectAll is the whole story still).
        if name == "A" && (mods.command || mods.control) && !mods.alt && !mods.shift && self.selects_table_first() {
            self.session().run("table.selectTable", &json!({})).map_err(|error| error.to_string())?;
            return Ok(self.respond());
        }
        // Tab at the start of a paragraph gives it a first-line indent of two characters (the
        // command, an agent's, still inserts a tab character); the next Backspace there takes it away.
        if name == "Tab" && plain && !self.session.borrow().read_mode_refuses("paragraph.set") {
            let indent = kition_doc_engine::cmd::text::tab_indents_first_line(&self.session.borrow());
            if let Some(indent) = indent {
                self.session().run("paragraph.set", &json!({ "props": { "indentFirstLine": indent } })).map_err(|error| error.to_string())?;
                return Ok(self.respond());
            }
        }
        // Backspace just after an inline picture selects it first, the next deletes it (the
        // command, an agent's, still deletes it at once).
        if name == "Backspace" && plain && self.select_picture_before_caret() {
            return Ok(self.respond());
        }
        let registry = self.session.borrow().registry.clone();
        if let Some(spec) = registry.by_shortcut_on(&Self::combo(mods, &name, true), self.platform) {
            // In Read Mode a key that edits does nothing (moving and selecting still go).
            let edits = spec.mutates || self.session.borrow().blanks(spec.id);
            if edits && self.session.borrow().read_mode_refuses(spec.id) {
                return Ok(self.respond());
            }
            // The Bullets key is a switch, as the button is.
            let params = if self.list_chosen_again(spec.id, &json!({})) { json!({ "off": true }) } else { json!({}) };
            self.session().run(spec.id, &params).map_err(|error| error.to_string())?;
        } else if mods.shift
            && let Some(spec) = registry.by_shortcut_on(&Self::combo(mods, &name, false), self.platform)
            && spec.id.starts_with("caret.")
        {
            // Shift extends caret movement.
            self.session().run(spec.id, &json!({ "extend": true })).map_err(|error| error.to_string())?;
        } else if name == "Escape" {
            let mut session = self.session();
            let focus = session.sel.focus.clone();
            session.sel = Selection::caret(focus);
        }
        Ok(self.respond())
    }
}

kition_kit::export_kit_document!(DocDocument as "DocDocument");
kition_kit::export_comment_members!(__kition_kit_export::WebDocument as "DocDocument");
kition_kit::export_kit_tools!(DocDocument as "DocDocument");

impl DocDocument {
    /// Opens the document for commenting only (a commenter of a shared document, the Kit UI
    /// protocol's `document.comments`): the engine refuses every edit of the content (typing,
    /// commands, the file commands that change it) and writes only comment threads (Kition platform
    /// rule M23). The caret and selections still move, so a comment can go on a selection.
    pub fn set_comment_only(&mut self, comment_only: bool) {
        self.session().set_comment_only(comment_only);
    }

    /// Makes every comment an object of the KDM state now (the KDM state made if there is none),
    /// as a comment command does before it runs. A read-only session's editor asks it when it
    /// opens: its comments are named by those objects' ids (`thread:<id>`), and in a read-only
    /// session a command that makes a KDM state is refused as an edit, `comment.list` too.
    pub fn hold_comments(&mut self) -> Result<(), String> {
        self.session().hold_comments().map_err(|error| error.to_string())
    }

    /// The person the host signed in (principal id and display name): the comments a person's
    /// commands write are theirs, whatever the call names, and their own comments are the ones
    /// they may edit (an agent's call still names who writes).
    pub fn set_comment_identity(&mut self, principal: &str, name: &str) {
        self.session().host_comment_identity = Some((principal.to_owned(), name.to_owned()));
    }

    /// Draws pages with the editor's editing look (headers and footers dimmed, spelling and
    /// grammar squiggles) instead of as printed. Only the kit's own editor turns it on.
    pub fn set_editing(&mut self, editing: bool) {
        self.editing = editing;
        self.cache.borrow_mut().clear();
        self.bands.borrow_mut().clear();
    }

    /// The keys come from a Mac's keyboard (the editor's `setup` on a Mac): ⌘← and ⌘→ go to the
    /// ends of the line, ⌥← and ⌥→ a word (`CommandSpec::mac_shortcut`).
    pub fn set_mac(&mut self, mac: bool) {
        self.platform = if mac { kition_doc_engine::Platform::Mac } else { kition_doc_engine::Platform::Default };
    }

    /// The canvas around the pages in `#rrggbb` (the editor's canvas color).
    pub fn set_backdrop(&mut self, color: &str) -> Result<(), String> {
        let hex = color.trim().trim_start_matches('#');
        let channel = |at: usize| hex.get(at..at + 2).and_then(|part| u8::from_str_radix(part, 16).ok());
        match (hex.len(), channel(0), channel(2), channel(4)) {
            (6, Some(r), Some(g), Some(b)) => {
                self.pasteboard = [r, g, b, 255];
                Ok(())
            }
            _ => Err(format!("{color} is not a #rrggbb color")),
        }
    }
}

/// Doc's own additions to the exported class, for its embedded editor.
/// The parameters of `schema` (a `ParameterSchemaSpec`) that take one plain value, a string, a
/// number, a whole number or yes/no, each with only its type and its words (`enum`): what every
/// agent's call is checked against before it runs ([`DocDocument::refuse_plain`]). Ranges are
/// left out (a command keeps a value in its documented range), and so is `required` (the command
/// says what it needs).
fn plain_params(schema: &Value) -> Value {
    let Some(params) = schema.as_object() else { return json!({}) };
    let plain: serde_json::Map<String, Value> = params
        .iter()
        .filter_map(|(name, node)| {
            let kind = node.get("type").and_then(Value::as_str).filter(|kind| matches!(*kind, "string" | "number" | "integer" | "boolean"))?;
            let mut only = json!({ "type": kind });
            if let Some(words) = node.get("enum") {
                only["enum"] = words.clone();
            }
            if let Some(description) = node.get("description") {
                only["description"] = description.clone();
            }
            Some((name.clone(), only))
        })
        .collect();
    Value::Object(plain)
}

#[cfg(target_arch = "wasm32")]
pub mod web {
    use kition_kit::wasm_bindgen::prelude::*;
    use serde_json::json;

    use crate::__kition_kit_export::WebDocument;

    fn error(message: String) -> JsError {
        JsError::new(&message)
    }

    /// An origin in the KDM's commit form, the JSON array `[kind, principal, label]`.
    fn origin_of(origin: &str) -> Result<kition_doc_engine::Origin, JsError> {
        kition_doc_engine::Origin::decode(origin).ok_or_else(|| error(format!("origin is not [kind, principal, label]: {origin}")))
    }

    /// The person's language, as the page or the worker the engine runs in tells it.
    fn language() -> String {
        let read = |target: &JsValue, key: &str| js_sys::Reflect::get(target, &JsValue::from_str(key)).ok();
        read(&js_sys::global(), "navigator")
            .and_then(|navigator| read(&navigator, "language"))
            .and_then(|language| language.as_string())
            .unwrap_or_default()
    }

    /// The blank document a person starts (a host's New document), as a `DocDocument`
    /// (`DocDocument::create_blank`). `DocDocument.create` makes the one for agents and scripts.
    /// Takes `create`'s arguments.
    #[wasm_bindgen(js_name = createBlankDocument, wasm_bindgen = kition_kit::wasm_bindgen)]
    pub fn create_blank_document(name: &str, _width: u32, _height: u32) -> WebDocument {
        WebDocument(crate::DocDocument::create_blank(name, &language()))
    }

    #[wasm_bindgen(js_class = "DocDocument", wasm_bindgen = kition_kit::wasm_bindgen)]
    impl WebDocument {
        #[wasm_bindgen(js_name = commandScopes)]
        pub fn command_scopes(&mut self, command: &str, params: &str) -> Result<String, JsError> {
            let params = serde_json::from_str(params).map_err(|e| error(e.to_string()))?;
            self.0.command_scopes(command, params).map(|scopes| json!(scopes).to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = agentCommandScopes)]
        pub fn agent_command_scopes(&mut self, command: &str, params: &str) -> Result<String, JsError> {
            let params = serde_json::from_str(params).map_err(|e| error(e.to_string()))?;
            self.0.agent_command_scopes(command, params).map(|scopes| json!(scopes).to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = inputScopes)]
        pub fn input_scopes(&mut self, name: &str, args: &str) -> Result<String, JsError> {
            let args: Vec<serde_json::Value> = serde_json::from_str(args).map_err(|e| error(e.to_string()))?;
            self.0.input_scopes(name, &args).map(|scopes| json!(scopes).to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = pointerScopes)]
        pub fn pointer_scopes(&self, x: f64, y: f64, zoom: f64) -> String {
            json!(self.0.pointer_scopes(x, y, zoom)).to_string()
        }

        #[wasm_bindgen(js_name = objectPlaces)]
        pub fn object_places(&self, ids: &str) -> Result<String, JsError> {
            let ids: Vec<String> = serde_json::from_str(ids).map_err(|e| error(e.to_string()))?;
            Ok(json!(self.0.object_places(&ids)).to_string())
        }

        /// The canvas around the pages in `#rrggbb` (the editor's canvas color).
        #[wasm_bindgen(js_name = setBackdrop)]
        pub fn set_backdrop(&mut self, color: &str) -> Result<(), JsError> {
            self.0.set_backdrop(color).map_err(error)
        }

        /// Draws pages with the editor's editing look (see `DocDocument::set_editing`).
        #[wasm_bindgen(js_name = setEditing)]
        pub fn set_editing(&mut self, editing: bool) {
            self.0.set_editing(editing);
        }

        /// The keys come from a Mac's keyboard (see `DocDocument::set_mac`).
        #[wasm_bindgen(js_name = setMac)]
        pub fn set_mac(&mut self, mac: bool) {
            self.0.set_mac(mac);
        }

        /// The host's identity for comment commands that omit their author.
        #[wasm_bindgen(js_name = setCommentIdentity)]
        pub fn set_comment_identity(&mut self, principal: String, name: String) {
            self.0.set_comment_identity(&principal, &name);
        }

        /// Opens the document for commenting only (see `DocDocument::set_comment_only`).
        #[wasm_bindgen(js_name = setCommentOnly)]
        pub fn set_comment_only(&mut self, comment_only: bool) {
            self.0.set_comment_only(comment_only);
        }

        /// Makes every comment an object of the KDM state now (see `DocDocument::hold_comments`).
        #[wasm_bindgen(js_name = holdComments)]
        pub fn hold_comments(&mut self) -> Result<(), JsError> {
            self.0.hold_comments().map_err(|error| JsError::new(&error))
        }

        // Kition phase 3e, Task 3: the collaboration members (engine contract 2). Shapes mirror
        // `kition-sdk`'s `session::web` (`export_kit_session!` does not apply here; see
        // `crate::collab`).

        pub fn version(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.version().map_err(error)
        }

        #[wasm_bindgen(js_name = exportChanges)]
        pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.export_changes(since).map_err(error)
        }

        #[wasm_bindgen(js_name = importChanges)]
        pub fn import_changes(&mut self, bytes: &[u8]) -> Result<String, JsError> {
            self.0.import_changes(bytes).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        pub fn snapshot(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.snapshot().map_err(error)
        }

        pub fn undo(&mut self) -> Result<String, JsError> {
            self.0.undo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(error)
        }

        pub fn redo(&mut self) -> Result<String, JsError> {
            self.0.redo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = canUndo)]
        pub fn can_undo(&self) -> bool {
            self.0.can_undo()
        }

        #[wasm_bindgen(js_name = canRedo)]
        pub fn can_redo(&self) -> bool {
            self.0.can_redo()
        }

        /// `origin` is the KDM's commit form, the JSON array `[kind, principal, label]`; `published`
        /// says the parameters are in the form the kit's tools list (a host's step from the tools).
        #[wasm_bindgen(js_name = executeAs)]
        pub fn execute_as(&mut self, command: &str, params: &str, origin: &str, published: Option<bool>) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(error)?;
            let origin = origin_of(origin)?;
            kition_kit::dispatch::in_page(origin.kind, published.unwrap_or(false), || self.0.execute_as(command, params, &origin))
                .map(|value| value.to_string())
                .map_err(error)
        }

        /// The blobs a change needs: none (an empty bundle); pictures are the host's assets.
        pub fn blobs(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.blobs().map_err(error)
        }

        /// Takes a peer's blobs: only an empty bundle (changes carry none).
        #[wasm_bindgen(js_name = addBlobs)]
        pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), JsError> {
            self.0.add_blobs(bytes).map_err(error)
        }

        /// The blobs newly needed since `since`: none, an empty bundle.
        #[wasm_bindgen(js_name = blobsSince)]
        pub fn blobs_since(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.blobs_since(since).map_err(error)
        }

        /// The document as a file named `name`, in that name's format (`.kdoc`, `.docx`, ...),
        /// for a copy the editor writes beside it (File › Save as Kition Document, Export › Word
        /// Document). The document stays as it is.
        #[wasm_bindgen(js_name = bytesAs)]
        pub fn bytes_as(&self, name: &str) -> Result<Vec<u8>, JsError> {
            self.0.copy_as(name).map_err(error)
        }

        /// What a file of the document lacks, as JSON `{"pictures", "pages", "parts", "names"}`
        /// ([`crate::DocDocument::lacking`]): of the document as it is, or with `written` of its own
        /// file as last written. `refused`: the references, as JSON, the host's store did not take.
        /// With `of`, references as JSON too, what of the document as it is is one of those alone.
        pub fn lacking(&self, refused: &str, written: bool, of: Option<String>) -> String {
            let references = |json: &str| serde_json::from_str::<Vec<String>>(json).unwrap_or_default();
            match of {
                Some(of) => self.0.lacking_of(&references(&of)),
                None => self.0.lacking(&references(refused), written),
            }
            .to_string()
        }

        /// The parts of the file the document was opened from that could not be read and are not in
        /// it, as JSON: their names (a damaged file).
        #[wasm_bindgen(js_name = unreadParts)]
        pub fn unread_parts(&self) -> String {
            serde_json::to_string(&self.0.unread_parts()).unwrap_or_default()
        }

        /// What was found nested too deep to be kept apart in that file, as JSON: `{"fields", "tables"}`,
        /// how many of each.
        pub fn flattened(&self) -> String {
            self.0.flattened().to_string()
        }

        /// The document's headings and the one the caret is under, as JSON (the navigation pane).
        pub fn headings(&self) -> String {
            self.0.headings().to_string()
        }

        /// Every asset the document names, as JSON `[{"ref", "mime"}]`: the editor keeps each in
        /// the host's store.
        pub fn assets(&self) -> String {
            self.0.assets().to_string()
        }

        /// The bytes of the asset `reference` names, when the document holds them (else empty).
        #[wasm_bindgen(js_name = assetBytes)]
        pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
            self.0.asset_bytes(reference)
        }

        /// The references of the assets the document shows whose bytes the engine was not
        /// given, as JSON: the editor reads them from the host's store.
        #[wasm_bindgen(js_name = wantedAssets)]
        pub fn wanted_assets(&self) -> String {
            serde_json::to_string(&self.0.wanted_assets()).unwrap_or_else(|_| "[]".into())
        }

        /// Gives the engine an asset's bytes read from the host's store; not an edit. Answers
        /// whether what the document shows changed.
        #[wasm_bindgen(js_name = addAsset)]
        pub fn add_asset(&mut self, reference: &str, bytes: &[u8]) -> Result<bool, JsError> {
            self.0.add_asset(reference, bytes).map_err(error)
        }

        #[wasm_bindgen(js_name = kdmResets)]
        pub fn kdm_resets(&self) -> u32 {
            self.0.kdm_resets()
        }

        /// `model/describe` (the object model, `KitObjectModel 1.0`) as JSON text, through the
        /// change exchange `kition-doc` serves it with headless ([`crate::collab`]). A failure's
        /// message is the error's JSON (`{"code", "index", "message"}`).
        #[wasm_bindgen(js_name = modelDescribe)]
        pub fn model_describe(&mut self) -> Result<String, JsError> {
            kition_kit::session::model::Exchange::new()
                .describe(&mut self.0)
                .map(|answer| answer.to_string())
                .map_err(|failure| error(failure.to_json().to_string()))
        }

        /// `model/batch`: the request and the answer as JSON text, one undo step; a failure's
        /// message is the error's JSON (`{"code", "index", "message"}`).
        #[wasm_bindgen(js_name = modelBatch)]
        pub fn model_batch(&mut self, request: &str) -> Result<String, JsError> {
            let request: serde_json::Value = serde_json::from_str(request).map_err(|failure| {
                error(json!({ "code": "invalid-op", "index": null, "message": format!("the batch is not JSON: {failure}") }).to_string())
            })?;
            kition_kit::session::model::Exchange::new()
                .batch(&mut self.0, &request, false)
                .map(|answer| answer.to_string())
                .map_err(|failure| error(failure.to_json().to_string()))
        }

        /// A draft's changes taken in as one undo step, recorded with `origin` (`[kind, principal,
        /// label]`): `{"damage", "summary"}`. A refusal fails with the KDM's message.
        #[wasm_bindgen(js_name = mergeChanges)]
        pub fn merge_changes(&mut self, changes: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = origin_of(origin)?;
            self.0.merge_changes(changes, &origin).map(|answer| answer.to_string()).map_err(error)
        }

        /// What merging a draft's changes would change now, as `StateDiff` JSON; changes nothing.
        #[wasm_bindgen(js_name = compareChanges)]
        pub fn compare_changes(&self, changes: &[u8]) -> Result<String, JsError> {
            self.0.compare_changes(changes).map(|answer| answer.to_string()).map_err(error)
        }

        /// Writes the state a snapshot holds over the document as one change of `origin`;
        /// answers the damage JSON.
        #[wasm_bindgen(js_name = restoreState)]
        pub fn restore_state(&mut self, snapshot: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = origin_of(origin)?;
            self.0.restore_state(snapshot, &origin).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        /// An agent's reply (JSON text) with its object ids named as the tool interface names them.
        #[wasm_bindgen(js_name = modelReply)]
        pub fn model_reply(&self, value: &str) -> Result<String, JsError> {
            self.0.model_reply(value).map_err(error)
        }

        /// What changed since the version `since` (a receipt): `{"changes": StateDiff}`, or
        /// `{"changes": null, "unavailable"}` when the KDM state's log does not hold it.
        #[wasm_bindgen(js_name = changesSince)]
        pub fn changes_since(&self, since: &[u8]) -> String {
            self.0.changes_since(since).to_string()
        }

        /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm_state`
        /// capability); a KDM state that does not open is ignored and the file opens plainly.
        /// `fileUnchanged`: the file is as it was when the KDM state was stored, so the KDM state's
        /// comments (a commenter's among them) stay.
        #[wasm_bindgen(js_name = openWithKdmState)]
        pub fn open_with_kdm_state(
            name: &str,
            bytes: &[u8],
            snapshot: &[u8],
            blobs: &[u8],
            file_unchanged: Option<bool>,
        ) -> Result<WebDocument, JsError> {
            crate::DocDocument::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, file_unchanged == Some(true)).map(Self).map_err(error)
        }

        /// Whether the document has made its KDM state yet (it makes one on the first shared
        /// edit).
        #[wasm_bindgen(getter, js_name = hasKdmState)]
        pub fn has_kdm_state(&self) -> bool {
            self.0.has_kdm_state()
        }

        /// The KDM state's own document id, for the Kit UI protocol's `kdm_state/info` message.
        /// `undefined` before the document has made a KDM state yet.
        #[wasm_bindgen(getter, js_name = docId)]
        pub fn doc_id(&self) -> Option<String> {
            self.0.doc_id()
        }

        /// Keys typed while the editor waited for the engine, each as its own key (see
        /// `DocDocument::type_keys`); the editor sends the last one as the text tool's text.
        #[wasm_bindgen(js_name = typeKeys)]
        pub fn type_keys(&mut self, text: &str) -> Result<(), JsError> {
            self.0.type_keys(text).map_err(error)
        }

        /// The editor's reads at once: a JSON array of `[command, params]` in, of their results out
        /// (see `DocDocument::queries`).
        pub fn queries(&mut self, list: &str) -> String {
            self.0.queries(list)
        }

        /// Whether the list command `command` with `params` (JSON), chosen in the editor, takes the
        /// list off (see `DocDocument::list_chosen_again`).
        #[wasm_bindgen(js_name = listChosenAgain)]
        pub fn list_chosen_again(&self, command: &str, params: &str) -> Result<bool, JsError> {
            let params = kition_kit::parse_params(params).map_err(error)?;
            Ok(self.0.list_chosen_again(command, &params))
        }

        /// The paste options button's choice: the person's last paste again with `command` and
        /// `params` (JSON) in its place, one undo step (see `DocDocument::repaste`).
        pub fn repaste(&mut self, command: &str, params: &str) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(error)?;
            self.0.repaste(command, params).map(|answer| answer.to_string()).map_err(error)
        }

        /// What an input method composes at the caret (`text`, its cursor `cursor` characters in),
        /// shown without changing the document; empty text takes it away. Answers whether it
        /// shows (see `DocDocument::set_preedit`).
        #[wasm_bindgen(js_name = setPreedit)]
        pub fn set_preedit(&mut self, text: &str, cursor: u32) -> bool {
            self.0.set_preedit(text, cursor as usize)
        }

        /// A right-click at canvas point (`x`, `y`), or for the selection as it is when either is
        /// not a number (Shift+F10): see `DocDocument::context_menu`. Answers its JSON.
        #[wasm_bindgen(js_name = contextMenu)]
        pub fn context_menu(&mut self, x: f64, y: f64, zoom: f64) -> Result<String, JsError> {
            let point = (x.is_finite() && y.is_finite()).then_some((x, y));
            let answer = self.0.context_menu(point, zoom).map(|answer| answer.to_string()).map_err(error);
            self.0.settle_preedit();
            answer
        }
    }
}

pub use describe::NO_OUTPUT;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_equation;
