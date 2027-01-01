//! What [`KitDocument::check`](kition_kit::KitDocument::check) reports on a document (Kit
//! Standard 2.0 A21): pictures whose image the document lacks, internal links and field
//! references to bookmarks that do not exist, fields whose result is an error, note references
//! without their note, headings with no text, table rows that do not fill the table's grid,
//! indents that leave a line no room, pictures without alternative text, fonts drawn with a substitute, text and watermarks with
//! characters no font has, tracked changes left in the document, a blank last page that only empty paragraphs
//! make, and what does not fit where it is (KHP A40):
//! text past its text box or its exact-height row, objects and table columns off the page, and rows
//! a page break cuts. A target names its paragraph by the id an agent names it by (`para:` and eight hex
//! digits, in the body, a table cell, a header, footer, note or text box), a picture or chart by its
//! id (`"5"`, as `image.*` and `drawing.*` take it), and, in the body, the page; a fix names them so.
//!
//! Codes: `doc.missing-media`, `doc.broken-link`, `doc.broken-reference`, `doc.field-error`,
//! `doc.missing-note`, `doc.empty-heading`, `doc.ragged-table`, `doc.wide-indent`, `doc.missing-alt-text`,
//! `doc.font-substituted`, `doc.missing-glyph`, `doc.tracked-changes`, `doc.blank-page`, `doc.text-overflow`,
//! `doc.off-page`, `doc.split-row`, and `doc.truncated` when a code is found more
//! often than [`PER_CODE`] times.

use std::collections::{BTreeMap, BTreeSet};

use kition_doc_doc::para::{InlineObject, OBJ, Paragraph};
use kition_doc_doc::props::Wrapper;
use kition_doc_doc::table::Table;
use kition_doc_doc::{Block, Blocks, Document, PartKind, Path, Pos, StoryRef};
use kition_doc_engine::layout::{DocLayout, Overflow};
use kition_kit::diagnostics::{Diagnostic, ObjectRef, Severity, Target};

/// At most this many diagnostics of one code; the rest are counted in one `doc.truncated`.
pub const PER_CODE: usize = 100;
/// At most this many characters no font has are named.
const NAMED_LETTERS: usize = 20;

/// Everything worth fixing in the document, errors first. `layout` (when given) adds the page of
/// findings in the body, and what does not fit its page or its box.
pub fn check(doc: &Document, layout: Option<&DocLayout>) -> Vec<Diagnostic> {
    let bookmarks = bookmarks(doc);
    let overflows = layout.map(|layout| layout.overflows(doc)).unwrap_or_default();
    let cut = overflows.iter().filter_map(|overflow| if let Overflow::TextBox(id) = overflow { Some(*id) } else { None }).collect();
    let mut walk =
        Walk { doc, layout, bookmarks: &bookmarks, cut, found: Found::default(), fonts: BTreeMap::new(), undrawn: Undrawn::default(), tracked: 0 };
    walk.blocks(StoryRef::Body, &doc.body, &[]);
    for (id, part) in &doc.parts {
        walk.blocks(StoryRef::Part(*id), &part.blocks, &[]);
    }
    for overflow in &overflows {
        walk.overflow(overflow);
    }
    walk.blank_end();
    let Walk { mut found, fonts, undrawn, tracked, .. } = walk;
    for (family, target) in fonts {
        found.push(
            Diagnostic::new(
                "doc.font-substituted",
                Severity::Info,
                format!("The font \"{family}\" is not available here: its text is drawn with a substitute, so lines may break differently."),
            )
            .on(target),
        );
    }
    if let Some(first) = undrawn.first {
        let some: String = undrawn.letters.iter().take(NAMED_LETTERS).collect();
        let more = undrawn.letters.len().saturating_sub(NAMED_LETTERS);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        found.push(
            Diagnostic::new(
                "doc.missing-glyph",
                Severity::Warning,
                format!("No font here has {} characters of the text (\"{some}\"{more}): each is drawn as an empty box.", undrawn.count),
            )
            .on(first),
        );
    }
    if let Some(letters) = watermark_boxes(doc) {
        found.push(Diagnostic::new(
            "doc.missing-glyph",
            Severity::Warning,
            format!("No font here has the watermark's \"{letters}\": it is drawn as an empty box."),
        ));
    }
    if tracked > 0 {
        found.push(
            Diagnostic::new(
                "doc.tracked-changes",
                Severity::Info,
                format!("{tracked} paragraphs hold tracked insertions or deletions that are not accepted or rejected yet."),
            )
            .fix("change.acceptAll", None),
        );
    }
    found.finish()
}

/// The watermark's characters that neither its font nor any other here has, each once.
fn watermark_boxes(doc: &Document) -> Option<String> {
    let watermark = doc.settings.watermark.as_ref()?;
    let charset = doc.settings.font_charset(&watermark.font);
    let face = kition_doc_fonts::word::resolve_with_charset(&watermark.font, charset, false, false).face;
    let letters: BTreeSet<char> = watermark.text.chars().filter(|c| !is_drawn(*c, &[face])).collect();
    (!letters.is_empty()).then(|| letters.into_iter().collect())
}

/// Whether text set in `faces` shows `c`: it takes no ink, or one of them, or a font that stands in, has it.
fn is_drawn(c: char, faces: &[kition_doc_fonts::FaceRef]) -> bool {
    let own = faces.first().map_or(u32::MAX, |face| face.id());
    c == OBJ
        || c.is_whitespace()
        || c.is_control()
        || takes_no_ink(c)
        || faces.iter().any(|face| face.covers(c))
        || kition_doc_fonts::FontDb::global().fallback_for(c, own).is_some()
}

/// Characters that only say how others are set: joiners, directions, variation selectors, tags.
fn takes_no_ink(c: char) -> bool {
    matches!(u32::from(c), 0xAD | 0x34F | 0x61C | 0x180B..=0x180F | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF | 0xE0000..=0xE0FFF)
}

/// The characters of the text no font has: how many there are, which, and where the first is.
#[derive(Default)]
struct Undrawn {
    count: usize,
    letters: BTreeSet<char>,
    first: Option<Target>,
}

/// Every bookmark name in the document.
fn bookmarks(doc: &Document) -> BTreeSet<String> {
    fn collect(blocks: &Blocks, out: &mut BTreeSet<String>) {
        for block in blocks {
            match &**block {
                Block::Para(p) => {
                    for object in &p.objects {
                        if let InlineObject::BookmarkStart { name } = object {
                            out.insert(name.clone());
                        }
                    }
                }
                Block::Table(t) => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            collect(&cell.blocks, out);
                        }
                    }
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    collect(&doc.body, &mut out);
    for part in doc.parts.values() {
        collect(&part.blocks, &mut out);
    }
    out
}

#[derive(Default)]
struct Found {
    list: Vec<Diagnostic>,
    counts: BTreeMap<String, usize>,
}

impl Found {
    fn push(&mut self, diagnostic: Diagnostic) {
        let count = self.counts.entry(diagnostic.code.clone()).or_default();
        *count += 1;
        if *count <= PER_CODE {
            self.list.push(diagnostic);
        }
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for (code, count) in &self.counts {
            if *count > PER_CODE {
                self.list.push(Diagnostic::new(
                    "doc.truncated",
                    Severity::Info,
                    format!("{} more `{code}` diagnostics are not listed.", count - PER_CODE),
                ));
            }
        }
        self.list.sort_by_key(|diagnostic| diagnostic.severity);
        self.list
    }
}

struct Walk<'a> {
    doc: &'a Document,
    layout: Option<&'a DocLayout>,
    bookmarks: &'a BTreeSet<String>,
    /// The text boxes whose text does not all show.
    cut: BTreeSet<u32>,
    found: Found,
    /// Substituted font families, with where each is first used.
    fonts: BTreeMap<String, Target>,
    /// The characters no font has.
    undrawn: Undrawn,
    /// Paragraphs with tracked insertions or deletions.
    tracked: usize,
}

impl Walk<'_> {
    fn blocks(&mut self, story: StoryRef, blocks: &Blocks, prefix: &[u32]) {
        for (i, block) in blocks.iter().enumerate() {
            let mut path = prefix.to_vec();
            path.push(i as u32);
            match &**block {
                Block::Para(p) => self.paragraph(story, Path(path), p),
                Block::Table(t) => self.table(story, &path, t),
            }
        }
    }

    fn table(&mut self, story: StoryRef, path: &[u32], table: &Table) {
        let cols = table.grid.len();
        for (r, row) in table.rows.iter().enumerate() {
            // A row may leave out columns at its ends (`w:gridBefore`, `w:gridAfter`).
            let filled = row.props.columns_before + row.cells.iter().map(|cell| cell.span()).sum::<usize>() + row.props.columns_after;
            if cols > 0 && filled != cols {
                let target = self.target(story, &Path(path.to_vec()));
                self.found.push(
                    Diagnostic::new(
                        "doc.ragged-table",
                        Severity::Warning,
                        format!(
                            "Row {} of a table spans {filled} of the table's {cols} columns: the row ends short of or past the table's edge.",
                            r + 1
                        ),
                    )
                    .on(target),
                );
            }
            for (c, cell) in row.cells.iter().enumerate() {
                let mut inner = path.to_vec();
                inner.extend([r as u32, c as u32]);
                self.blocks(story, &cell.blocks, &inner);
            }
        }
    }

    fn paragraph(&mut self, story: StoryRef, path: Path, p: &Paragraph) {
        let resolved = self.doc.styles.resolve_para(&p.props);
        if resolved.outline_level.is_some() && story == StoryRef::Body && !has_content(p) {
            let target = self.target(story, &path);
            self.found.push(
                Diagnostic::new(
                    "doc.empty-heading",
                    Severity::Warning,
                    "A heading has no text: it shows as an empty entry in the navigation pane and tables of contents.",
                )
                .on(target),
            );
        }

        self.wide_indent(story, &path, p);

        let mut tracked = false;
        let mut start = 0;
        for run in &p.runs {
            let range = start..start + run.len;
            start += run.len;
            tracked |= run.props.ins.is_some() || run.props.del.is_some();
            if let Some(link) = &run.props.link
                && let Some(name) = link.strip_prefix('#')
                && !self.bookmarks.contains(name)
            {
                let target = self.target_at(story, &path, range.start);
                self.found.push(
                    Diagnostic::new(
                        "doc.broken-link",
                        Severity::Error,
                        format!("A link points to the bookmark \"{name}\", which the document does not have."),
                    )
                    .on(target)
                    .fix("link.remove", None),
                );
            }
            let visible = p.text.get(range).is_some_and(|text| text.chars().any(|c| c != OBJ && !c.is_whitespace()));
            if visible {
                let font = self.doc.styles.resolve_char(p.props.style.as_deref(), &run.props).font;
                if !font.is_empty() && !self.fonts.contains_key(&font) && kition_doc_fonts::word::resolve(&font, false, false).substituted {
                    let target = self.target(story, &path);
                    self.fonts.insert(font, target);
                }
            }
            self.undrawn(story, &path, p, start - run.len..start, &run.props);
        }
        if tracked {
            self.tracked += 1;
        }

        for (k, off) in p.object_offsets().into_iter().enumerate() {
            let Some(object) = p.objects.get(k) else { break };
            self.object(story, &path, off, object);
        }
    }

    /// The characters of `range` that no font has.
    fn undrawn(&mut self, story: StoryRef, path: &Path, p: &Paragraph, range: std::ops::Range<usize>, props: &kition_doc_doc::CharProps) {
        let Some(text) = p.text.get(range).filter(|text| !text.is_ascii()) else { return };
        let look = self.doc.styles.resolve_char(p.props.style.as_deref(), props);
        let faces = [&look.font, &look.font_ea, &look.font_cs].map(|font| kition_doc_fonts::word::resolve(font, false, false).face);
        let undrawn: Vec<char> = text.chars().filter(|c| !is_drawn(*c, &faces)).collect();
        if undrawn.is_empty() {
            return;
        }
        if self.undrawn.first.is_none() {
            self.undrawn.first = Some(self.target(story, path));
        }
        self.undrawn.count += undrawn.len();
        self.undrawn.letters.extend(undrawn);
    }

    /// Indents as wide as the column the paragraph is in: its first line, or every line, has no room
    /// and its text goes past the edge or one character a line.
    fn wide_indent(&mut self, story: StoryRef, path: &Path, p: &Paragraph) {
        if !has_content(p) {
            return;
        }
        let props = self.doc.styles.effective_para(&p.props, None);
        let (left, right) = (props.indent_left.unwrap_or(0.0), props.indent_right.unwrap_or(0.0));
        let first = props.indent_first.unwrap_or(0.0).max(0.0);
        if left + first + right <= 0.0 {
            return;
        }
        let Some(width) = self.column_width(story, path) else { return };
        if left + first + right < width {
            return;
        }
        let target = self.target(story, path);
        let points = |v: f32| (f64::from(v) * 10.0).round() / 10.0;
        let given: Vec<String> = [("indentLeft", left), ("indentFirstLine", first), ("indentRight", right)]
            .into_iter()
            .filter(|(_, value)| *value > 0.0)
            .map(|(name, value)| format!("{name} {}", points(value)))
            .collect();
        self.found.push(
            Diagnostic::new(
                "doc.wide-indent",
                Severity::Warning,
                format!(
                    "A paragraph's indents ({}) leave no room for its text: the column it is in is {} points wide, and indents are points.",
                    given.join(", "),
                    points(width)
                ),
            )
            .on(target)
            .fix("paragraph.set", None),
        );
    }

    /// The width of the column the paragraph at `path` is in, points: its cell's, or its section's.
    /// None in a text box, whose width is its object's.
    fn column_width(&self, story: StoryRef, path: &Path) -> Option<f32> {
        if let Some((table, r, c)) = path.cell() {
            let table = self.doc.table(story, &table)?;
            let from = table.grid_col(r, c);
            let cell = table.rows.get(r)?.cells.get(c)?;
            let width: f32 = table.grid.iter().skip(from).take(cell.span()).sum();
            return (width > 0.0).then_some(width);
        }
        let section = match story {
            StoryRef::Body => {
                let block = path.0.first().copied()? as usize;
                self.doc.sections().into_iter().find(|(end, _)| block <= *end).map(|(_, section)| section.clone())?
            }
            StoryRef::Part(id) => {
                if self.doc.parts.get(&id)?.kind == PartKind::TextBox {
                    return None;
                }
                self.doc.last_section.clone()
            }
        };
        let columns = &section.columns;
        let count = columns.count.max(1) as f32;
        Some(if columns.widths.is_empty() {
            (section.text_width() - columns.space * (count - 1.0)) / count
        } else {
            columns.widths.iter().map(|(width, _)| *width).fold(f32::MAX, f32::min)
        })
    }

    /// The empty paragraphs at the document's end that do not fit on the page before and so make a
    /// page with nothing on it.
    fn blank_end(&mut self) {
        let Some(layout) = self.layout else { return };
        let Some((page, paths)) = layout.blank_end(self.doc) else { return };
        let Some(first) = paths.first() else { return };
        let named: Vec<String> =
            paths.iter().filter_map(|path| Some(kition_doc_doc::ids::paragraph(self.doc.para(StoryRef::Body, path)?.props.para_id?))).collect();
        let named = if named.is_empty() { String::new() } else { format!(" ({})", named.join(", ")) };
        let pages = match layout.pages.len() - page {
            1 => "a blank page: it holds".to_owned(),
            n => format!("{n} blank pages: they hold"),
        };
        let paragraphs = match paths.len() {
            1 => "an empty paragraph".to_owned(),
            n => format!("{n} empty paragraphs"),
        };
        // A document ends in a paragraph: one stays after its last table, however small.
        let after_table = first.last().checked_sub(1).and_then(|i| self.doc.body.get(i)).is_some_and(|block| matches!(&**block, Block::Table(_)));
        let holds_more = self.holds_more(&paths);
        let way = match (after_table, paths.len()) {
            (_, 1) if holds_more => {
                "A bookmark, a comment or a content control in it would go with it: give it a line spacing of 1 point, with no space before or after it."
            }
            _ if holds_more => {
                "A bookmark, a comment or a content control in them would go with them: give each a line spacing of 1 point, with no space before or after it."
            }
            (false, 1) => "Delete it.",
            (false, _) => "Delete them.",
            (true, 1) => "It has to follow the table: give it a line spacing of 1 point, with no space before or after it.",
            (true, _) => "One has to follow the table: delete the others, and give it a line spacing of 1 point, with no space before or after it.",
        };
        let target = self.target(StoryRef::Body, first);
        self.found.push(
            Diagnostic::new("doc.blank-page", Severity::Warning, format!("The document ends in {pages} only {paragraphs}{named}. {way}"))
                .on(target)
                .fix(if after_table || holds_more { "paragraph.set" } else { "paragraph.delete" }, None),
        );
    }

    /// Whether more than empty lines goes when the body paragraphs at `paths`, the document's last,
    /// are deleted: a content control, or a bookmark or a comment that is in them from end to end
    /// (`paragraph.delete` keeps one that reaches past them). Not the place of the last edit,
    /// `_GoBack`, which nobody made.
    fn holds_more(&self, paths: &[Path]) -> bool {
        let paragraphs: Vec<&Paragraph> = paths.iter().filter_map(|path| self.doc.para(StoryRef::Body, path)).collect();
        // A control that starts before them stays.
        let before = paths.first().and_then(|path| self.doc.body.get(path.last().checked_sub(1)?));
        let around: &[Wrapper] = match before.map(|block| &**block) {
            Some(Block::Para(p)) => p.wrap.as_slice(),
            Some(Block::Table(t)) => t.wrap.as_slice(),
            None => &[],
        };
        let control = |wrappers: &[Wrapper]| wrappers.iter().any(|w| w.content_control.is_some() && !around.iter().any(|a| a.id == w.id));
        let objects = || paragraphs.iter().flat_map(|p| &p.objects);
        paragraphs.iter().any(|p| control(&p.wrap) || control(&p.mark.sdt) || p.runs.iter().any(|run| control(&run.props.sdt)))
            || objects().any(|start| match start {
                InlineObject::BookmarkStart { name } if name != "_GoBack" => {
                    objects().any(|end| matches!(end, InlineObject::BookmarkEnd { name: ended } if ended == name))
                }
                InlineObject::CommentStart { id } => objects().any(|end| matches!(end, InlineObject::CommentEnd { id: ended } if ended == id)),
                _ => false,
            })
    }

    /// What does not fit its page or its cell; a text box is found where it is met ([`Walk::object`]).
    fn overflow(&mut self, overflow: &Overflow) {
        let in_cell = |walk: &Self, story: StoryRef, cell: &Path| {
            let mut first = cell.clone();
            first.0.push(0);
            walk.target(story, &first)
        };
        let found = match overflow {
            Overflow::TextBox(_) => return,
            Overflow::Cell(story, cell) => Diagnostic::new(
                "doc.text-overflow",
                Severity::Warning,
                "A table cell's text runs past its row, whose height is exact: it goes over what is below it.",
            )
            .on(in_cell(self, *story, cell))
            .fix("table.properties", None),
            Overflow::CellOffPage(story, cell) => {
                Diagnostic::new("doc.off-page", Severity::Warning, "A table is wider than its page: its columns from this cell on do not show.")
                    .on(in_cell(self, *story, cell))
                    .fix("table.properties", None)
            }
            Overflow::SplitRow(story, cell) => {
                Diagnostic::new("doc.split-row", Severity::Info, "A page break cuts a table row in two: the rest of it is on the next page.")
                    .on(in_cell(self, *story, cell))
                    .fix("table.properties", Some(serde_json::json!({ "row": { "allowSplit": false } })))
            }
            Overflow::OffPage(story, path, off) => {
                let Some(object) = self.doc.para(*story, path).and_then(|p| p.object_at(*off)) else { return };
                let target = self.object_target(*story, path, *off, object);
                let ids = object_ids(&target);
                Diagnostic::new("doc.off-page", Severity::Warning, "An object lies wholly outside its page: it does not show.")
                    .on(target)
                    .fix("drawing.transform", ids)
            }
        };
        self.found.push(found);
    }

    fn object(&mut self, story: StoryRef, path: &Path, off: usize, object: &InlineObject) {
        if object.text_boxes().iter().any(|id| self.cut.contains(id)) {
            let target = self.object_target(story, path, off, object);
            let ids = object_ids(&target);
            self.found.push(
                Diagnostic::new(
                    "doc.text-overflow",
                    Severity::Warning,
                    "A text box is too small for its text: the lines past its bottom edge are cut off or do not show.",
                )
                .on(target)
                .fix("drawing.transform", ids),
            );
        }
        match object {
            InlineObject::Image { media, alt, .. } => {
                let held = self.doc.media.get(media).is_some_and(|bytes| !bytes.is_empty());
                if !held {
                    let target = self.object_target(story, path, off, object);
                    self.found.push(
                        Diagnostic::new(
                            "doc.missing-media",
                            Severity::Error,
                            format!("A picture's image \"{media}\" is not in the document: it shows as an empty frame."),
                        )
                        .on(target),
                    );
                } else if alt.trim().is_empty() {
                    self.missing_alt(story, path, off, object);
                }
            }
            InlineObject::Graphic { alt, .. } if alt.trim().is_empty() => self.missing_alt(story, path, off, object),
            InlineObject::Field { instr, result, .. } => {
                self.field_instruction(story, path, off, instr);
                if result.trim_start().starts_with("Error!") {
                    let target = self.target_at(story, path, off);
                    self.found.push(
                        Diagnostic::new(
                            "doc.field-error",
                            Severity::Error,
                            format!("A field shows an error: \"{}\" ({}).", result.trim(), instr.trim()),
                        )
                        .on(target)
                        .fix("field.updateAll", None),
                    );
                }
            }
            InlineObject::FieldStart { instr, .. } => self.field_instruction(story, path, off, instr),
            // The note's own number in its text is a reference to itself.
            InlineObject::NoteRef { kind, id, .. } if story != StoryRef::Part(*id) && self.no_note_text(*id) => {
                let noun = match kind {
                    kition_doc_doc::para::NoteKind::Footnote => "footnote",
                    kition_doc_doc::para::NoteKind::Endnote => "endnote",
                };
                let target = self.target_at(story, path, off);
                self.found.push(
                    Diagnostic::new("doc.missing-note", Severity::Error, format!("A {noun} reference has no {noun} text in the document."))
                        .on(target),
                );
            }
            _ => {}
        }
    }

    /// REF, PAGEREF, NOTEREF, and HYPERLINK \l fields name a bookmark the document must have.
    /// Whether the document has no text for the note `id`: no note, or an empty one (as a reference
    /// whose note a Word file lacks is saved).
    fn no_note_text(&self, id: u32) -> bool {
        let text = |p: &Paragraph| p.text.chars().any(|c| c != OBJ && !c.is_whitespace());
        self.doc.parts.get(&id).is_none_or(|note| {
            note.blocks.iter().all(|block| match &**block {
                Block::Para(p) => !text(p) && p.objects.iter().all(|o| matches!(o, InlineObject::NoteRef { .. })),
                Block::Table(_) => false,
            })
        })
    }

    fn field_instruction(&mut self, story: StoryRef, path: &Path, off: usize, instr: &str) {
        let Some(name) = referenced_bookmark(instr) else { return };
        if self.bookmarks.contains(&name) {
            return;
        }
        let target = self.target_at(story, path, off);
        self.found.push(
            Diagnostic::new(
                "doc.broken-reference",
                Severity::Error,
                format!("A field refers to the bookmark \"{name}\", which the document does not have: {}", instr.trim()),
            )
            .on(target)
            .fix("field.updateAll", None),
        );
    }

    fn missing_alt(&mut self, story: StoryRef, path: &Path, off: usize, object: &InlineObject) {
        let target = self.object_target(story, path, off, object);
        let ids =
            target.object_id.as_ref().filter(|_| object.tool_uid().is_some_and(|uid| uid > 0)).map(|id| serde_json::json!({ "ids": [id.text()] }));
        self.found.push(
            Diagnostic::new("doc.missing-alt-text", Severity::Info, "A picture or chart has no alternative text: screen readers cannot describe it.")
                .on(target)
                // A picture's alternative text is its description (`drawing.format`); a chart's is
                // `image.altText`'s.
                .fix(if matches!(object, InlineObject::Image { .. }) { "drawing.format" } else { "image.altText" }, ids),
        );
    }

    /// The target of a picture or chart: its id, else its paragraph's.
    fn object_target(&self, story: StoryRef, path: &Path, off: usize, object: &InlineObject) -> Target {
        let mut target = self.target_at(story, path, off);
        if let Some(uid) = object.tool_uid().filter(|uid| *uid > 0) {
            target.object_id = Some(ObjectRef::Text(kition_doc_doc::ids::object(uid, matches!(object, InlineObject::Equation { .. }))));
        }
        target
    }

    fn target(&self, story: StoryRef, path: &Path) -> Target {
        self.target_at(story, path, 0)
    }

    fn target_at(&self, story: StoryRef, path: &Path, off: usize) -> Target {
        let named = self.doc.para(story, path).and_then(|p| p.props.para_id).map(|id| ObjectRef::Text(kition_doc_doc::ids::paragraph(id)));
        let page = match (story, self.layout) {
            (StoryRef::Body, Some(layout)) => layout.page_of(&Pos { story, path: path.clone(), off }).map(|page| kition_doc_doc::ids::page(page + 1)),
            _ => None,
        };
        // The page by its id (`page:3`), as `doc_inspect`'s `target` takes it.
        Target { object_id: named, part: page, ..Target::default() }
    }
}

/// The object a target names, as the drawing commands take it.
fn object_ids(target: &Target) -> Option<serde_json::Value> {
    let id = target.object_id.as_ref()?.text();
    kition_doc_doc::ids::parse_shape(&id).map(|_| serde_json::json!({ "ids": [id] }))
}

/// Text or a drawing besides the paragraph's anchors (bookmarks, comment marks, fields' ends).
fn has_content(p: &Paragraph) -> bool {
    if p.text.chars().any(|c| c != OBJ && !c.is_whitespace()) {
        return true;
    }
    p.objects.iter().any(|object| object.is_drawing() || matches!(object, InlineObject::Equation { .. } | InlineObject::Field { .. }))
}

/// The bookmark a field instruction refers to: `REF name`, `PAGEREF name`, `NOTEREF name`, or
/// `HYPERLINK \l "name"`; `None` for other fields.
fn referenced_bookmark(instr: &str) -> Option<String> {
    let words = split_words(instr);
    let (first, rest) = words.split_first()?;
    match first.to_ascii_uppercase().as_str() {
        "REF" | "PAGEREF" | "NOTEREF" => rest.first().filter(|name| !name.starts_with('\\')).cloned(),
        "HYPERLINK" => rest.iter().position(|word| word.eq_ignore_ascii_case("\\l")).and_then(|i| rest.get(i + 1)).cloned(),
        _ => None,
    }
}

/// Field instruction words; a quoted word keeps its spaces.
fn split_words(instr: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = instr.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let word: String = chars.by_ref().take_while(|c| *c != '"').collect();
            words.push(word);
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            words.push(word);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kition_doc_doc::para::{InlineObject, OBJ, Paragraph, Run};
    use kition_doc_doc::props::{CharProps, ParaProps};
    use kition_doc_doc::table::Table;
    use kition_doc_doc::{Block, Document, Part, PartKind};
    use kition_kit::diagnostics::check_diagnostics;

    use super::*;

    fn para(text: &str) -> Arc<Block> {
        Arc::new(Block::Para(Paragraph::with_text(text, CharProps::default())))
    }

    /// A paragraph whose U+FFFC characters are `objects` (`Paragraph::with_text` drops them).
    fn with_objects(text: &str, objects: Vec<InlineObject>) -> Arc<Block> {
        let mut p = Paragraph::new();
        p.text = text.into();
        p.runs = vec![Run { len: text.len(), props: CharProps::default() }];
        p.objects = objects;
        Arc::new(Block::Para(p))
    }

    /// What `check` finds besides fonts this machine lacks (the default body font may be one).
    fn found(doc: &Document) -> Vec<Diagnostic> {
        let found = check(doc, None);
        check_diagnostics(&found).expect("valid diagnostics");
        found.into_iter().filter(|d| d.code != "doc.font-substituted").collect()
    }

    fn codes(doc: &Document) -> Vec<String> {
        found(doc).into_iter().map(|d| d.code).collect()
    }

    fn image(media: &str, alt: &str) -> InlineObject {
        InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media: media.into(),
            w: 10.0,
            h: 10.0,
            alt: alt.into(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        }
    }

    fn field(instr: &str, result: &str) -> InlineObject {
        InlineObject::Field { instr: instr.into(), result: result.into(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() }
    }

    #[test]
    fn a_plain_document_has_nothing_to_report() {
        let mut doc = Document::new();
        doc.body = vec![para("Hello world.")];
        assert!(found(&doc).is_empty());
    }

    #[test]
    fn pictures_without_their_image_or_alt_text() {
        let mut doc = Document::new();
        doc.media.insert("img1".into(), Arc::new(vec![1, 2, 3]));
        let text = format!("{OBJ}{OBJ}");
        doc.body = vec![with_objects(&text, vec![image("gone", "A chart"), image("img1", "")])];
        doc.ensure_tool_ids();
        let found = found(&doc);
        assert_eq!(found.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["doc.missing-media", "doc.missing-alt-text"]);
        // Each names its picture by the id the picture commands take, and the fix names it so.
        let Block::Para(p) = &*doc.body[0] else { panic!("a paragraph") };
        let ids: Vec<String> = p
            .objects
            .iter()
            .map(|o| {
                o.tool_uid()
                    .filter(|uid| *uid > 0)
                    .map_or_else(|| kition_doc_doc::ids::paragraph(p.props.para_id.unwrap_or(0)), kition_doc_doc::ids::shape)
            })
            .collect();
        assert_eq!(found[0].target.object_id.as_ref().map(ObjectRef::text), Some(ids[0].clone()));
        assert_eq!(found[0].target.path, None);
        assert_eq!(found[1].target.object_id.as_ref().map(ObjectRef::text), Some(ids[1].clone()));
        // A picture's alternative text is its description: `drawing.format {ids, picture: {description}}`.
        assert_eq!(found[1].fix.as_ref().map(|f| f.command.as_str()), Some("drawing.format"));
    }

    #[test]
    fn links_and_references_to_missing_bookmarks() {
        let mut doc = Document::new();
        let mut linked = Paragraph::with_text("see there", CharProps::default());
        linked.runs[0].props.link = Some("#nowhere".into());
        let mut kept = Paragraph::with_text("ok", CharProps::default());
        kept.runs[0].props.link = Some("#intro".into());
        let marks = format!("{OBJ}Intro");
        let fields = format!("{OBJ}{OBJ}{OBJ}");
        doc.body = vec![
            with_objects(&marks, vec![InlineObject::BookmarkStart { name: "intro".into() }]),
            Arc::new(Block::Para(linked)),
            Arc::new(Block::Para(kept)),
            with_objects(
                &fields,
                vec![field("REF intro \\h", "Intro"), field(" PAGEREF _Toc123 \\h ", "4"), field("HYPERLINK \\l \"lost one\"", "here")],
            ),
        ];
        let found = found(&doc);
        let codes: Vec<_> = found.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(codes, ["doc.broken-link", "doc.broken-reference", "doc.broken-reference"]);
        assert!(found[1].message.contains("_Toc123"));
        assert!(found[2].message.contains("lost one"));
    }

    #[test]
    fn fields_that_show_an_error() {
        let mut doc = Document::new();
        let text = format!("{OBJ}");
        doc.body = vec![with_objects(&text, vec![field("SEQ Figure", "Error! No sequence specified.")])];
        let found = found(&doc);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "doc.field-error");
        assert_eq!(found[0].severity, Severity::Error);
        assert_eq!(found[0].fix.as_ref().map(|f| f.command.as_str()), Some("field.updateAll"));
    }

    #[test]
    fn note_references_without_their_note() {
        let mut doc = Document::new();
        doc.parts.insert(5, Part { kind: PartKind::Footnote, blocks: vec![para("The note.")] });
        let text = format!("A{OBJ}B{OBJ}");
        let note = |id| InlineObject::NoteRef { kind: kition_doc_doc::para::NoteKind::Footnote, id, custom: String::new() };
        doc.body = vec![with_objects(&text, vec![note(5), note(9)])];
        assert_eq!(codes(&doc), ["doc.missing-note"]);
    }

    #[test]
    fn headings_with_no_text() {
        let mut doc = Document::new();
        let mut empty = Paragraph::new();
        empty.props = ParaProps { style: Some("Heading1".into()), ..ParaProps::default() };
        let mut titled = Paragraph::with_text("Results", CharProps::default());
        titled.props = ParaProps { style: Some("Heading1".into()), ..ParaProps::default() };
        doc.body = vec![Arc::new(Block::Para(empty)), Arc::new(Block::Para(titled)), para("")];
        assert_eq!(codes(&doc), ["doc.empty-heading"]);
    }

    #[test]
    fn table_rows_that_do_not_fill_the_grid() {
        let mut doc = Document::new();
        let mut table = Table::new(2, 3, 300.0);
        table.rows[1].cells.pop();
        doc.body = vec![Arc::new(Block::Table(table)), para("")];
        let found = found(&doc);
        assert_eq!(found.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["doc.ragged-table"]);
        assert!(found[0].message.contains("Row 2"));
    }

    /// A row that leaves out columns at its ends, as a file's own letterhead table does, fills the
    /// grid with them.
    #[test]
    fn table_rows_that_leave_columns_out_at_their_ends() {
        let mut doc = Document::new();
        let mut table = Table::new(2, 4, 300.0);
        table.rows[1].cells.truncate(2);
        (table.rows[1].props.columns_before, table.rows[1].props.columns_after) = (1, 1);
        doc.body = vec![Arc::new(Block::Table(table.clone())), para("")];
        assert_eq!(codes(&doc), Vec::<String>::new());
        table.rows[1].props.columns_after = 0;
        doc.body = vec![Arc::new(Block::Table(table)), para("")];
        assert!(found(&doc)[0].message.contains("spans 3 of the table's 4 columns"), "{:?}", found(&doc));
    }

    /// The paragraphs of a blank last page are not to be deleted when something in them would go too:
    /// a whole bookmark or comment, a content control. One that starts before them stays.
    #[test]
    fn a_blank_page_whose_paragraphs_hold_more() {
        use kition_doc_doc::props::{ContentControl, LineSpacing};
        use kition_doc_engine::layout::{LayoutCache, LayoutOptions, layout};
        // Six lines of 20 points fill the page; two empty paragraphs follow.
        let blank = |change: &dyn Fn(&mut [Paragraph])| -> Diagnostic {
            let mut lines: Vec<Paragraph> = (0..8).map(|i| Paragraph::with_text(if i < 6 { "Text" } else { "" }, CharProps::default())).collect();
            for p in &mut lines {
                p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
                (p.props.space_before, p.props.space_after, p.props.widow_control) = (Some(0.0), Some(0.0), Some(false));
            }
            change(&mut lines);
            let mut doc = Document::new();
            doc.last_section.page_height = 140.0;
            (doc.last_section.margin_top, doc.last_section.margin_bottom) = (10.0, 10.0);
            doc.body = lines.into_iter().map(|p| Arc::new(Block::Para(p))).collect();
            let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
            let found = check(&doc, Some(&laid));
            found.iter().find(|d| d.code == "doc.blank-page").cloned().unwrap_or_else(|| panic!("{found:?}"))
        };
        let put = |p: &mut Paragraph, object: InlineObject| p.insert_object(p.len(), object, &CharProps::default()).unwrap();
        let bookmark = |name: &str| (InlineObject::BookmarkStart { name: name.into() }, InlineObject::BookmarkEnd { name: name.into() });
        let fix = |found: &Diagnostic| found.fix.as_ref().unwrap().command.clone();
        let control = Wrapper { id: 1, xml: "<w:sdt/>".into(), content_control: Some(Box::new(ContentControl::default())) };

        for found in [
            blank(&|lines| {
                let (start, end) = bookmark("total");
                put(&mut lines[6], start);
                put(&mut lines[7], end);
            }),
            blank(&|lines| {
                put(&mut lines[7], InlineObject::CommentStart { id: 4 });
                put(&mut lines[7], InlineObject::CommentEnd { id: 4 });
            }),
            blank(&|lines| lines[6].wrap = vec![control.clone()]),
        ] {
            assert!(found.message.contains("would go with them") && !found.message.contains("Delete"), "{}", found.message);
            assert_eq!(fix(&found), "paragraph.set");
        }
        for found in [
            blank(&|_| ()),
            blank(&|lines| {
                let (start, end) = bookmark("all");
                put(&mut lines[0], start);
                put(&mut lines[7], end);
            }),
            blank(&|lines| {
                let (start, end) = bookmark("_GoBack");
                put(&mut lines[7], start);
                put(&mut lines[7], end);
            }),
            blank(&|lines| lines.iter_mut().skip(5).for_each(|p| p.wrap = vec![control.clone()])),
        ] {
            assert!(found.message.ends_with("Delete them."), "{}", found.message);
            assert_eq!(fix(&found), "paragraph.delete");
        }
    }

    /// Indents wider than the text area: 640 points where 640 twentieths (32 points) were meant.
    #[test]
    fn indents_that_leave_no_room() {
        let mut doc = Document::new();
        let indented = |first: f32| {
            let mut p = Paragraph::with_text("Body text", CharProps::default());
            p.props.indent_first = Some(first);
            Arc::new(Block::Para(p))
        };
        doc.body = vec![indented(32.0), indented(640.0)];
        let wide = found(&doc);
        assert_eq!(wide.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["doc.wide-indent"]);
        assert!(wide[0].message.contains("indentFirstLine 640") && wide[0].message.contains("468 points wide"), "{}", wide[0].message);
        assert_eq!(wide[0].fix.as_ref().map(|f| f.command.as_str()), Some("paragraph.set"));
        // In a cell its own width counts.
        let mut table = Table::new(1, 3, 300.0);
        table.rows[0].cells[1].blocks = vec![indented(120.0)];
        table.rows[0].cells[2].blocks = vec![indented(32.0)];
        doc.body = vec![Arc::new(Block::Table(table)), para("")];
        let cell = found(&doc);
        assert!(cell.len() == 1 && cell[0].message.contains("100 points wide"), "{cell:?}");
    }

    #[test]
    fn fonts_drawn_with_a_substitute() {
        let mut doc = Document::new();
        let props = CharProps { font: Some("No Such Font Family 42".into()), ..CharProps::default() };
        doc.body =
            vec![Arc::new(Block::Para(Paragraph::with_text("Body", props.clone()))), Arc::new(Block::Para(Paragraph::with_text("More", props)))];
        let found = check(&doc, None);
        assert_eq!(found.iter().filter(|d| d.code == "doc.font-substituted").count(), 1);
        assert!(found.iter().any(|d| d.code == "doc.font-substituted" && d.message.contains("No Such Font Family 42")));
    }

    /// A character no font has is reported; one a fallback face draws is not.
    #[test]
    fn a_watermark_with_a_character_no_font_has() {
        let mut doc = Document::new();
        doc.body = vec![para("Body")];
        let mut says = |text: &str| {
            doc.settings.watermark = Some(kition_doc_doc::Watermark { text: text.into(), ..Default::default() });
            check(&doc, None).into_iter().filter(|d| d.code == "doc.missing-glyph").map(|d| d.message).collect::<Vec<_>>()
        };
        assert_eq!(says("DRAFT 1"), Vec::<String>::new());
        // U+0378 is no character of any script.
        let found = says("DRAFT \u{378}\u{378}");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("\"\u{378}\""), "{found:?}");
        if kition_doc_fonts::FontDb::global().has_family("Droid Sans Fallback") {
            assert_eq!(says("\u{673a}\u{5bc6}"), Vec::<String>::new());
        }
    }

    /// Text of the document with such characters is counted, and the first paragraph named.
    #[test]
    fn text_with_characters_no_font_has() {
        let mut doc = Document::new();
        doc.body = vec![para("Body \u{200d}\u{fe0f}"), para("a\u{378}b\u{378}"), para("\u{379}")];
        let found: Vec<_> = check(&doc, None).into_iter().filter(|d| d.code == "doc.missing-glyph").collect();
        let [one] = &found[..] else { panic!("{found:?}") };
        assert!(one.message.contains("No font here has 3 characters") && one.message.contains("\"\u{378}\u{379}\""), "{one:?}");
        doc.body.truncate(1);
        assert!(!check(&doc, None).iter().any(|d| d.code == "doc.missing-glyph"));
    }

    #[test]
    fn tracked_changes_left_in_the_document() {
        let mut doc = Document::new();
        let mut p = Paragraph::with_text("added", CharProps::default());
        p.runs[0].props.ins = Some(0);
        doc.revisions.push(Default::default());
        doc.body = vec![Arc::new(Block::Para(p))];
        let found = found(&doc);
        assert_eq!(found.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["doc.tracked-changes"]);
        assert_eq!(found[0].fix.as_ref().map(|f| f.command.as_str()), Some("change.acceptAll"));
    }

    #[test]
    fn a_code_found_too_often_is_truncated() {
        let mut doc = Document::new();
        doc.body = (0..PER_CODE + 5)
            .map(|_| {
                let mut p = Paragraph::with_text("x", CharProps::default());
                p.runs[0].props.link = Some("#missing".into());
                Arc::new(Block::Para(p))
            })
            .collect();
        let found = found(&doc);
        assert_eq!(found.iter().filter(|d| d.code == "doc.broken-link").count(), PER_CODE);
        let last = found.last().expect("truncated");
        assert_eq!(last.code, "doc.truncated");
        assert!(last.message.starts_with("5 more"));
    }

    #[test]
    fn field_words_keep_quoted_spaces() {
        assert_eq!(referenced_bookmark("REF  name \\h"), Some("name".into()));
        assert_eq!(referenced_bookmark("HYPERLINK \"https://x\" \\l \"a b\""), Some("a b".into()));
        assert_eq!(referenced_bookmark("HYPERLINK \"https://x\""), None);
        assert_eq!(referenced_bookmark("PAGE"), None);
    }
}
