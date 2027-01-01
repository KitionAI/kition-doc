//! [`Document`] → DOCX.

mod dml;
pub(crate) mod embed;
mod math;
mod props;
mod story;

pub(crate) use props::{KEPT_RUN_PROPS, rpr};

use std::collections::{BTreeMap, HashMap, HashSet};

use kition_doc_doc::numbering::{Level, LevelSuffix};
use kition_doc_doc::para::{InlineObject, MAX_GROUP_CHILDREN};
use kition_doc_doc::props::ParaProps;
use kition_doc_doc::styles::{Style, StyleKind};
use kition_doc_doc::table::Table;
use kition_doc_doc::{Block, Blocks, Document, MAX_TABLE_DEPTH, PartKind};

use crate::names::Names;
use crate::package::{
    FONT_TABLE_PART, LATENT_STYLES, MAX_VBA_RELATED, PEOPLE_PART, SECTION_KEPT, SETTINGS_KEPT, STYLES_KEPT, THEME_PART, VBA_PROJECT_PART,
    VBA_RELATED, WRITTEN_RELS, rel_is, rt, zip_entries,
};
use crate::xml::{self, El, W};
use crate::{DocxError, Flavor};

pub use embed::parts_of_deleted_objects;

/// Relationships of one part.
#[derive(Default)]
pub struct PartRels {
    list: Vec<(String, String, String, bool)>,
    index: HashMap<(String, String, bool), String>,
}

impl PartRels {
    /// Add (or reuse) a relationship; returns its id.
    pub fn add(&mut self, kind: &str, target: &str, external: bool) -> String {
        let key = (kind.to_string(), target.to_string(), external);
        if let Some(id) = self.index.get(&key) {
            return id.clone();
        }
        let id = format!("rId{}", self.list.len() + 1);
        self.list.push((id.clone(), kind.to_string(), target.to_string(), external));
        self.index.insert(key, id.clone());
        id
    }
    /// Add a relationship with a given id (the id a kept part's markup uses); a repeated id is
    /// ignored. Not to be mixed with [`PartRels::add`] in one part.
    pub fn add_with_id(&mut self, id: &str, kind: &str, target: &str, external: bool) {
        if self.list.iter().any(|(i, ..)| i == id) {
            return;
        }
        self.list.push((id.to_string(), kind.to_string(), target.to_string(), external));
    }
    fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    fn has(&self, kind: &str) -> bool {
        self.list.iter().any(|(_, k, ..)| rel_is(k, kind))
    }
    pub(crate) fn xml(&self) -> Vec<u8> {
        let mut w = W::new();
        w.open("Relationships", &[("xmlns", "http://schemas.openxmlformats.org/package/2006/relationships")]);
        for (id, kind, target, external) in &self.list {
            if *external {
                w.empty("Relationship", &[("Id", id), ("Type", kind), ("Target", target), ("TargetMode", "External")]);
            } else {
                w.empty("Relationship", &[("Id", id), ("Type", kind), ("Target", target)]);
            }
        }
        w.close("Relationships");
        w.into_bytes()
    }
}

pub(crate) struct Writer<'d> {
    doc: &'d Document,
    /// Numbered display equations written so far (automatic numbers are written as text).
    pub(crate) eq_number: u32,
    /// Media key → file name under `word/media/`.
    media_files: BTreeMap<String, String>,
    bookmarks: HashMap<String, u32>,
    /// The id of the first bookmark.
    first_bookmark: u32,
    next_rev_id: u32,
    docpr: u32,
    /// Shapes' ids in the document, which their drawings take as ids: other drawings skip them.
    shape_ids: HashSet<u32>,
    z: u32,
    /// Note part id → file note id, in first-reference order.
    footnotes: Vec<u32>,
    endnotes: Vec<u32>,
    /// The numbers of the notes and the comments.
    names: Names,
    /// Notes (is footnote, part id) referenced with a custom mark: their text starts with the
    /// mark itself, not with the note's number.
    custom_marked: HashSet<(bool, u32)>,
    /// Header/footer part id → (file name, is footer).
    hf: Vec<(u32, String, bool)>,
    /// Paragraphs that need a `w14:paraId` (last paragraph of each comment), by address.
    para_ids: HashMap<usize, String>,
    /// Paragraph and row ids (`w14:paraId`) of the package: kept while unique, fresh otherwise.
    ids: ParaIds,
    /// A note reference mark to put at the start of the next paragraph.
    pending_mark: Option<&'static str>,
    /// The note being written (is footnote, part id): its reference to itself is the mark above.
    current_note: Option<(bool, u32)>,
    /// Writing a TOC heading: its TOC field is held back so the entries become the field's result.
    toc_hold_end: bool,
    /// The held TOC field (instruction, locked, props), opened in the first entry.
    toc_field: Option<(String, bool, kition_doc_doc::props::CharProps)>,
    /// Open the held TOC field at the start of the paragraph being written.
    toc_begin_here: bool,
    /// Close the open TOC field at the end of the paragraph being written.
    toc_end_here: bool,
    /// The template fields' marks ([`crate::doc_field`]): their numbers, and those that go at the
    /// start and at the end of the next paragraph's content.
    field_marks: crate::doc_field::Marks,
    field_starts: String,
    field_ends: String,
    /// Media keys actually referenced by a written drawing.
    used_media: std::collections::BTreeSet<String>,
    /// Bounds writing text boxes inside text boxes (as layout shows them).
    boxes: kition_doc_doc::BoxBudget,
    /// Charts, diagrams and OLE objects kept from a file: the parts they need.
    embeds: embed::EmbedWriter<'d>,
    /// The replies without a range of their own, by the comment that opens their thread: each
    /// gets its own range markers and reference where its thread's are.
    pub(crate) comment_followers: HashMap<u32, Vec<u32>>,
    /// The styles that indent in characters as they are written ([`char_indents`]).
    char_indents: HashMap<String, props::CharIndents>,
    /// The ranges some people may edit that have both ends, by id, and the ends written so far.
    permissions: HashSet<String>,
    permissions_written: HashSet<(bool, String)>,
    /// The tracked change of what is being written is written around it already.
    rev_held: bool,
}

impl Writer<'_> {
    /// The sides the style of `p` indents in characters.
    fn char_indents(&self, p: &ParaProps) -> props::CharIndents {
        let mut sides = self.char_indents.get(p.style.as_deref().unwrap_or("Normal")).copied().unwrap_or_default();
        if (sides.left || sides.first) && (p.indent_left.is_some() || p.indent_first.is_some()) {
            let bare = ParaProps { style: p.style.clone(), numbering: p.numbering, ..ParaProps::default() };
            let was = self.doc.styles.resolve_para(&bare);
            let level = was.numbering.and_then(|list| self.doc.numbering.level(list.num, list.level));
            sides.shown = Some(level.map_or([was.indent_left, was.indent_first], |level| [level.indent, -level.hanging]));
        }
        sides
    }
}

/// The ids of the ranges some people may edit that have both ends in one story.
fn permission_ranges(doc: &Document) -> HashSet<String> {
    let mut out = HashSet::new();
    for story in std::iter::once(kition_doc_doc::StoryRef::Body).chain(doc.parts.keys().map(|id| kition_doc_doc::StoryRef::Part(*id))) {
        let mut open: HashSet<String> = HashSet::new();
        for path in doc.para_paths(story) {
            for (start, xml) in doc.para(story, &path).iter().flat_map(|p| p.objects.iter().filter_map(|o| o.permission_range())) {
                let Some(id) = xml::parse(xml.as_bytes()).ok().and_then(|e| e.attr("w:id").map(str::to_string)) else { continue };
                if start {
                    open.insert(id);
                } else if open.contains(&id) {
                    out.insert(id);
                }
            }
        }
    }
    out
}

/// The replies that have no range markers of their own, by the comment that opens their thread
/// (when it has markers), in comment order.
fn comment_followers(doc: &Document) -> HashMap<u32, Vec<u32>> {
    let mut marked: HashSet<u32> = HashSet::new();
    let stories = std::iter::once(kition_doc_doc::StoryRef::Body)
        .chain(doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(id, _)| kition_doc_doc::StoryRef::Part(*id)));
    for story in stories {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            for o in &p.objects {
                if let kition_doc_doc::InlineObject::CommentStart { id } | kition_doc_doc::InlineObject::CommentEnd { id } = o {
                    marked.insert(*id);
                }
            }
        }
    }
    let root_of = |id: u32| {
        let mut at = id;
        for _ in 0..64 {
            match doc.comments.get(&at).and_then(|c| c.parent) {
                Some(parent) if parent != at && doc.comments.contains_key(&parent) => at = parent,
                _ => break,
            }
        }
        at
    };
    let mut out: HashMap<u32, Vec<u32>> = HashMap::new();
    for id in doc.comments.keys().filter(|id| !marked.contains(id)) {
        let root = root_of(*id);
        if root != *id && marked.contains(&root) {
            out.entry(root).or_default().push(*id);
        }
    }
    out
}

/// Below the first floating object a save places (`relativeHeight`), as Word counts from.
pub(crate) const STACK_BASE: u32 = 251_658_240;

/// Most bytes of kept text effects on one run (see `CharProps::text_effects`).
pub(crate) const MAX_TEXT_EFFECTS: usize = 64 * 1024;
/// Most bytes of other properties kept as XML on one object (a row's `w:tblPrEx`…).
pub(crate) const MAX_KEPT_PROPS: usize = 64 * 1024;

const CT_WML: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";

/// Write a `.docx` package of whatever `doc` holds: a character XML cannot hold is left out. A file
/// for a person is written by [`write_as`], which refuses one.
pub fn write(doc: &Document) -> Result<Vec<u8>, DocxError> {
    package(doc, Flavor::Document)
}

/// Write a package of the given flavour (`.docx`, `.docm`, `.dotx`, `.dotm`), refused when it would
/// lack a character of the document ([`crate::unwritable`]).
pub fn write_as(doc: &Document, flavor: Flavor) -> Result<Vec<u8>, DocxError> {
    refuse_unwritable(doc)?;
    package(doc, flavor)
}

fn refuse_unwritable(doc: &Document) -> Result<(), DocxError> {
    crate::unwritable(doc).map_or(Ok(()), |(c, near)| Err(DocxError::Unwritable { code: u32::from(c), near }))
}

/// Refuses a group of more members than a file is opened with, wherever in the document it is:
/// written, it could not be opened again.
fn refuse_large_groups(doc: &Document) -> Result<(), DocxError> {
    let large = |o: &InlineObject| matches!(o, InlineObject::Group { children, .. } if children.len() > MAX_GROUP_CHILDREN);
    if doc.any_object(large) {
        return Err(DocxError::Limit(format!(
            "a drawing group of more than {MAX_GROUP_CHILDREN} members could not be opened again, so no file was written. Ungroup it, and group its members in smaller groups."
        )));
    }
    Ok(())
}

/// Refuses tables nested deeper than a file is opened with, in whichever story they are: written,
/// what is in the deeper ones would be gone.
fn refuse_deep_tables(doc: &Document) -> Result<(), DocxError> {
    fn too_deep(blocks: &Blocks, depth: usize) -> Option<&Table> {
        let mut tables = blocks.iter().filter_map(|b| b.as_table());
        if depth >= MAX_TABLE_DEPTH { tables.next() } else { tables.find_map(|t| cells(t).find_map(|inside| too_deep(inside, depth + 1))) }
    }
    fn cells(table: &Table) -> impl Iterator<Item = &Blocks> {
        table.rows.iter().flat_map(|row| &row.cells).map(|cell| &cell.blocks)
    }
    /// The first words in `table`.
    fn words(table: &Table) -> Option<String> {
        cells(table).flatten().find_map(|block| match &**block {
            Block::Para(p) => Some(p.plain_text().trim().chars().take(40).collect()).filter(|text: &String| !text.is_empty()),
            Block::Table(t) => words(t),
        })
    }
    let Some(table) = doc.shown_stories().into_iter().filter_map(|s| doc.story(s)).find_map(|blocks| too_deep(blocks, 0)) else { return Ok(()) };
    let named = words(table).map_or_else(String::new, |text| format!(" (\"{text}\")"));
    Err(DocxError::Limit(format!(
        "a table inside {MAX_TABLE_DEPTH} other tables{named} could not be opened again, so no file was written. Move it out of the tables it is in."
    )))
}

/// The ids of `o` and of its members, when it is a group (0: not given yet).
fn tool_ids(o: &InlineObject) -> impl Iterator<Item = u32> {
    let members = if let InlineObject::Group { children, .. } = o { children.as_slice() } else { &[] };
    o.tool_uid().into_iter().chain(members.iter().filter_map(|c| c.obj.tool_uid()))
}

fn package(doc: &Document, flavor: Flavor) -> Result<Vec<u8>, DocxError> {
    refuse_large_groups(doc)?;
    refuse_deep_tables(doc)?;
    let alone = Beside { macros: flavor.macros(), last_change: 0, last_drawing: 0, notes: [false; 2], threads: true, ids: true, styles: true };
    let entries = |doc: &Document| parts_of(doc, flavor, alone, &Names::default(), &KeptStyles::of(doc)).entries;
    let mut parts = entries(doc);
    // A bound control that shows something else than its data does would be shown with that.
    let left = crate::bound::settle(&parts, doc, None).left;
    if !left.is_empty() {
        parts = entries(&crate::bound::unbound(doc, &left));
    }
    zip_entries(&parts)
}

/// What the writer goes by beside the document: what the file it is written over has. With nothing
/// but `macros` and `threads` it is a package of its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Beside {
    /// The macro project is written.
    pub(crate) macros: bool,
    /// Tracked changes and bookmarks get ids after this one.
    pub(crate) last_change: u32,
    /// Drawings get ids after this one.
    pub(crate) last_drawing: u32,
    /// The parts with the footnotes and with the endnotes are there anyhow, for the lines above the
    /// notes: they are written with those of the file ([`Names::marks`]), also where there are no
    /// notes.
    pub(crate) notes: [bool; 2],
    /// Comments get the parts that say which is an answer, which is resolved and when it was written.
    pub(crate) threads: bool,
    /// In a document whose paragraphs have ids, one without an id gets one.
    pub(crate) ids: bool,
    /// The part with the styles is written.
    pub(crate) styles: bool,
}

/// The parts of a package, and which of them hold what.
pub(crate) struct Written {
    /// Name and bytes of each part, with the parts' relationships and content types.
    pub(crate) entries: Vec<(String, Vec<u8>)>,
    /// The part each header and footer is in.
    pub(crate) stories: Vec<(u32, String)>,
    /// The numbers of the notes and the comments.
    pub(crate) names: Names,
    /// The `w14:paraId` of the last paragraph of each comment.
    pub(crate) comments: Vec<(u32, String)>,
    /// The part with what comments mention and suggest.
    pub(crate) mentions: Option<String>,
    /// The parts carried along from a file under the names they have there: charts and what they
    /// are drawn from, the macro project's, those the document has no place for.
    pub(crate) kept: HashSet<String>,
}

/// The parts of a package of the given flavour, with the numbers `names` gives notes and comments and
/// the styles that are written as a file had them.
pub(crate) fn written(doc: &Document, flavor: Flavor, beside: Beside, names: &Names, kept: &KeptStyles) -> Result<Written, DocxError> {
    refuse_unwritable(doc)?;
    refuse_large_groups(doc)?;
    refuse_deep_tables(doc)?;
    Ok(parts_of(doc, flavor, beside, names, kept))
}

/// Also used for the old document when comparing parts. Only the new one has to be writable.
pub(crate) fn parts_of(doc: &Document, flavor: Flavor, beside: Beside, names: &Names, kept: &KeptStyles) -> Written {
    props::with_palette(doc.palette(), || write_package(doc, flavor, beside, names, kept))
}

/// [`written`], with the document's theme colours in place for its colours.
fn write_package(doc: &Document, flavor: Flavor, beside: Beside, names: &Names, kept_styles: &KeptStyles) -> Written {
    // A range field must be whole in the file: drop markers that lost their partner in editing.
    let balanced;
    let doc = if doc.has_unbalanced_field_ranges() {
        let mut d = doc.clone();
        d.balance_field_ranges();
        balanced = d;
        &balanced
    } else {
        doc
    };
    let marked = crate::watermark::in_headers(doc);
    let doc = marked.as_ref().unwrap_or(doc);
    let mut names = names.clone();
    names.number_comments(doc);
    let mut wr = Writer {
        eq_number: 0,
        doc,
        media_files: BTreeMap::new(),
        bookmarks: HashMap::new(),
        first_bookmark: if beside.last_change == 0 { 0 } else { beside.last_change.saturating_add(1) },
        next_rev_id: beside.last_change,
        docpr: beside.last_drawing,
        shape_ids: doc.numbered().into_iter().flat_map(|(_, o)| tool_ids(o)).filter(|u| *u > 0).collect(),
        z: STACK_BASE,
        footnotes: Vec::new(),
        endnotes: Vec::new(),
        names,
        custom_marked: HashSet::new(),
        hf: Vec::new(),
        para_ids: HashMap::new(),
        ids: ParaIds::default(),
        pending_mark: None,
        current_note: None,
        toc_hold_end: false,
        toc_field: None,
        toc_begin_here: false,
        toc_end_here: false,
        field_marks: crate::doc_field::Marks::of(doc),
        field_starts: String::new(),
        field_ends: String::new(),
        used_media: Default::default(),
        boxes: kition_doc_doc::BoxBudget::default(),
        embeds: embed::EmbedWriter::new(doc),
        comment_followers: comment_followers(doc),
        char_indents: char_indents(doc, kept_styles),
        permissions: permission_ranges(doc),
        permissions_written: HashSet::new(),
        rev_held: false,
    };
    wr.assign_media();
    wr.embeds.reserve_media(wr.media_files.values());
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut overrides: Vec<(String, String)> = Vec::new();
    let mut rels = PartRels::default();

    // Comments get paragraph ids before any story is written: the ids they were read with while
    // those stay unique, fresh ones otherwise.
    let mut comment_paras: Vec<(u32, String)> = Vec::new();
    wr.ids = ParaIds::of(doc);
    wr.ids.fresh &= beside.ids;
    {
        let mut kept: HashMap<u32, u32> = HashMap::new();
        for (cid, c) in &doc.comments {
            // Never one another story's paragraph holds.
            if let Some(v) = long_hex(&c.para_id)
                && !wr.ids.outside.contains(&v)
                && wr.ids.used.insert(v)
            {
                kept.insert(*cid, v);
            }
        }
        for (cid, c) in &doc.comments {
            if let Some(part) = doc.parts.get(&c.part)
                && let Some(last) = part.blocks.iter().rev().find_map(|b| b.as_para())
            {
                let v = kept.get(cid).copied().unwrap_or_else(|| wr.ids.fresh_id());
                let pid = format!("{v:08X}");
                wr.para_ids.insert(last as *const _ as usize, pid.clone());
                comment_paras.push((*cid, pid));
            }
        }
    }

    // Body.
    let mut w = W::new();
    let mut ns = xml::body_ns();
    ns.extend(wr.field_marks.declaration());
    let ns_refs: Vec<(&str, &str)> = ns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    w.open("w:document", &ns_refs);
    if let Some(c) = &doc.settings.page_color {
        match &doc.settings.page_gradient {
            Some(g) => {
                w.open("w:background", &[("w:color", &props::color_val(c))]);
                w.open("v:background", &[("id", "_x0000_s1025")]);
                let (angle, focus) = (format!("{}", g.angle), format!("{}%", g.focus));
                w.empty("v:fill", &[("type", "gradient"), ("on", "t"), ("color2", &g.color2), ("angle", &angle), ("focus", &focus)]);
                w.close("v:background");
                w.close("w:background");
            }
            None => w.empty("w:background", &[("w:color", &props::color_val(c))]),
        }
    }
    w.open("w:body", &[]);
    wr.blocks(&mut w, &doc.body, &mut rels, true, 0);
    let last = doc.last_section.clone();
    let kept = doc.passthrough.get(SECTION_KEPT).and_then(|kept| xml::parse(kept).ok());
    wr.sectpr(&mut w, &last, kept.as_ref(), &mut rels);
    w.close("w:body");
    w.close("w:document");
    let body = w.into_bytes();

    // Headers and footers (discovered while writing sections).
    let mut done = 0;
    while let Some((id, file, footer)) = wr.hf.get(done).cloned() {
        done += 1;
        let mut prels = PartRels::default();
        let mut w = W::new();
        let tag = if footer { "w:ftr" } else { "w:hdr" };
        w.open(tag, &ns_refs);
        let blocks: Blocks = doc.parts.get(&id).map(|p| p.blocks.clone()).unwrap_or_default();
        wr.blocks(&mut w, &blocks, &mut prels, false, 0);
        w.close(tag);
        push_part(
            &mut entries,
            &mut overrides,
            &format!("word/{file}"),
            w.into_bytes(),
            &format!("{CT_WML}{}+xml", if footer { "footer" } else { "header" }),
            prels,
        );
    }

    // Notes (references were collected from the body and headers).
    for (foot, theirs) in [true, false].into_iter().zip(beside.notes) {
        let ids = if foot { wr.footnotes.clone() } else { wr.endnotes.clone() };
        if ids.is_empty() && !theirs {
            continue;
        }
        let (root, tag, file) = if foot { ("w:footnotes", "w:footnote", "footnotes.xml") } else { ("w:endnotes", "w:endnote", "endnotes.xml") };
        let mut prels = PartRels::default();
        let mut w = W::new();
        w.open(root, &ns_refs);
        let own = [("separator", -1), ("continuationSeparator", 0)].map(|(kind, id)| (kind.to_owned(), id)).to_vec();
        let marks = if theirs { wr.names.marks.get(usize::from(!foot)).cloned().unwrap_or_default() } else { own };
        for (kind, id) in &marks {
            w.open(tag, &[("w:type", kind), ("w:id", &id.to_string())]);
            w.open("w:p", &[]);
            w.open("w:pPr", &[]);
            w.empty("w:spacing", &[("w:after", "0"), ("w:line", "240"), ("w:lineRule", "auto")]);
            w.close("w:pPr");
            if let Some(line) = [("separator", "w:separator"), ("continuationSeparator", "w:continuationSeparator")].iter().find(|(of, _)| of == kind)
            {
                w.open("w:r", &[]);
                w.empty(line.1, &[]);
                w.close("w:r");
            }
            w.close("w:p");
            w.close(tag);
        }
        let mut k = 0;
        while let Some(pid) = (if foot { &wr.footnotes } else { &wr.endnotes }).get(k).copied() {
            k += 1;
            let nid = wr.names.note(pid, foot).to_string();
            w.open(tag, &[("w:id", &nid)]);
            let blocks: Blocks = doc.parts.get(&pid).map(|p| p.blocks.clone()).unwrap_or_default();
            wr.note_blocks(&mut w, &blocks, &mut prels, foot, pid);
            w.close(tag);
        }
        w.close(root);
        let kind = if foot { rt::FOOTNOTES } else { rt::ENDNOTES };
        rels.add(kind, file, false);
        push_part(
            &mut entries,
            &mut overrides,
            &format!("word/{file}"),
            w.into_bytes(),
            &format!("{CT_WML}{}+xml", if foot { "footnotes" } else { "endnotes" }),
            prels,
        );
    }

    // Comments.
    if !doc.comments.is_empty() {
        let mut prels = PartRels::default();
        let mut w = W::new();
        w.open("w:comments", &ns_refs);
        for (cid, c) in &doc.comments {
            let id = wr.comment_number(*cid);
            let mut a = vec![("w:id", id.as_str()), ("w:author", c.author.as_str())];
            if !c.date.is_empty() {
                a.push(("w:date", c.date.as_str()));
            }
            a.push(("w:initials", c.initials.as_str()));
            w.open("w:comment", &a);
            let blocks: Blocks = doc.parts.get(&c.part).map(|p| p.blocks.clone()).unwrap_or_default();
            wr.pending_mark = Some("w:annotationRef");
            wr.blocks(&mut w, &blocks, &mut prels, false, 0);
            wr.pending_mark = None;
            w.close("w:comment");
        }
        w.close("w:comments");
        rels.add(rt::COMMENTS, "comments.xml", false);
        push_part(&mut entries, &mut overrides, "word/comments.xml", w.into_bytes(), &format!("{CT_WML}comments+xml"), prels);
    }
    if !doc.comments.is_empty() && beside.threads {
        let mut w = W::new();
        w.open(
            "w15:commentsEx",
            &[
                ("xmlns:w15", "http://schemas.microsoft.com/office/word/2012/wordml"),
                ("xmlns:mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
                ("mc:Ignorable", "w15"),
            ],
        );
        let para_of: HashMap<u32, &String> = comment_paras.iter().map(|(c, p)| (*c, p)).collect();
        let pid_of = |cid: u32| para_of.get(&cid).map(|p| (*p).clone());
        for (cid, c) in &doc.comments {
            let Some(pid) = pid_of(*cid) else { continue };
            let done = if c.resolved { "1" } else { "0" };
            match c.parent.and_then(pid_of) {
                Some(parent) => w.empty("w15:commentEx", &[("w15:paraId", &pid), ("w15:paraIdParent", &parent), ("w15:done", done)]),
                None => w.empty("w15:commentEx", &[("w15:paraId", &pid), ("w15:done", done)]),
            }
        }
        w.close("w15:commentsEx");
        rels.add(rt::COMMENTS_EX, "commentsExtended.xml", false);
        push_part(
            &mut entries,
            &mut overrides,
            "word/commentsExtended.xml",
            w.into_bytes(),
            &format!("{CT_WML}commentsExtended+xml"),
            PartRels::default(),
        );

        // Durable ids (commentsIds) and UTC dates (commentsExtensible): every comment gets an
        // entry (kept ids while unique, fresh ones for comments made since), so the parts name the
        // same comments as comments.xml.
        {
            // Kept while valid and unique, else derived from what the comment is, as a session
            // gives them (`Document::comment_durable_ids`: a comment's tool id).
            let durable = doc.comment_durable_ids();
            let mut ids = W::new();
            ids.open(
                "w16cid:commentsIds",
                &[
                    ("xmlns:mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
                    ("xmlns:w16cid", "http://schemas.microsoft.com/office/word/2016/wordml/cid"),
                    ("mc:Ignorable", "w16cid"),
                ],
            );
            let mut ext = W::new();
            ext.open(
                "w16cex:commentsExtensible",
                &[
                    ("xmlns:mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
                    ("xmlns:w16cex", "http://schemas.microsoft.com/office/word/2018/wordml/cex"),
                    ("mc:Ignorable", "w16cex"),
                ],
            );
            for (cid, c) in &doc.comments {
                let Some(pid) = pid_of(*cid) else { continue };
                let Some(d) = durable.get(cid) else { continue };
                ids.empty("w16cid:commentId", &[("w16cid:paraId", &pid), ("w16cid:durableId", d)]);
                if c.date_utc.is_empty() {
                    ext.empty("w16cex:commentExtensible", &[("w16cex:durableId", d)]);
                } else {
                    ext.empty("w16cex:commentExtensible", &[("w16cex:durableId", d), ("w16cex:dateUtc", &c.date_utc)]);
                }
            }
            ids.close("w16cid:commentsIds");
            ext.close("w16cex:commentsExtensible");
            rels.add(rt::COMMENTS_IDS, "commentsIds.xml", false);
            push_part(
                &mut entries,
                &mut overrides,
                "word/commentsIds.xml",
                ids.into_bytes(),
                &format!("{CT_WML}commentsIds+xml"),
                PartRels::default(),
            );
            rels.add(rt::COMMENTS_EXTENSIBLE, "commentsExtensible.xml", false);
            push_part(
                &mut entries,
                &mut overrides,
                "word/commentsExtensible.xml",
                ext.into_bytes(),
                &format!("{CT_WML}commentsExtensible+xml"),
                PartRels::default(),
            );
        }
    }
    // The people part, as the file had it (it names authors, not comments, so edits keep it
    // valid), with the authors of comments written in Kition it does not list yet.
    if let Some(people) = people_xml(doc, &body, &entries) {
        rels.add(rt::PEOPLE, "people.xml", false);
        push_part(&mut entries, &mut overrides, "word/people.xml", people, &format!("{CT_WML}people+xml"), PartRels::default());
    }

    // A styles part that could not be read stays as it was while no text names a style.
    if beside.styles && (names_a_style(doc) || !embed::kept_roots(doc).iter().any(|(_, kind, _)| rel_is(kind, rt::STYLES))) {
        rels.add(rt::STYLES, "styles.xml", false);
        push_part(
            &mut entries,
            &mut overrides,
            "word/styles.xml",
            styles_xml(doc, &kept_styles.markup, &wr.char_indents),
            &format!("{CT_WML}styles+xml"),
            PartRels::default(),
        );
    }
    if !doc.numbering.nums.is_empty() || !doc.numbering.abstracts.is_empty() {
        rels.add(rt::NUMBERING, "numbering.xml", false);
        push_part(&mut entries, &mut overrides, "word/numbering.xml", numbering_xml(doc), &format!("{CT_WML}numbering+xml"), PartRels::default());
    }
    rels.add(rt::SETTINGS, "settings.xml", false);
    push_part(
        &mut entries,
        &mut overrides,
        "word/settings.xml",
        settings_xml(doc, !wr.footnotes.is_empty() && !beside.notes[0], !wr.endnotes.is_empty() && !beside.notes[1]),
        &format!("{CT_WML}settings+xml"),
        PartRels::default(),
    );
    rels.add(rt::THEME, "theme/theme1.xml", false);
    push_part(
        &mut entries,
        &mut overrides,
        "word/theme/theme1.xml",
        theme_xml(doc),
        "application/vnd.openxmlformats-officedocument.theme+xml",
        PartRels::default(),
    );

    // Retain the original table verbatim unless its modeled character sets changed. One that embeds
    // fonts is written with them, among the kept parts.
    let kept_table = embed::kept_roots(doc).into_iter().find(|(_, kind, _)| rel_is(kind, rt::FONT_TABLE)).map(|(_, _, part)| part);
    let table = kept_table.as_deref().unwrap_or(FONT_TABLE_PART);
    let fonts = crate::font_table::write(doc.settings.font_charsets.as_ref(), doc.passthrough.get(table).map(|bytes| bytes.as_slice()));
    if let Some(fonts) = fonts.clone().filter(|_| kept_table.is_none()) {
        rels.add(rt::FONT_TABLE, "fontTable.xml", false);
        push_part(&mut entries, &mut overrides, FONT_TABLE_PART, fonts, &format!("{CT_WML}fontTable+xml"), PartRels::default());
    }

    // Media referenced by some drawing (orphan parts would make the package suspect).
    let mut media_types: BTreeMap<String, &str> = BTreeMap::new();
    for (key, file) in &wr.media_files {
        if !wr.used_media.contains(key) {
            continue;
        }
        if let Some(bytes) = doc.media.get(key) {
            let ext = file.rsplit('.').next().unwrap_or("bin").to_ascii_lowercase();
            media_types.insert(ext, content_type_for(file));
            entries.push((format!("word/media/{file}"), bytes.to_vec()));
        }
    }

    // The parts a file had that this writer does not write (custom XML data, a glossary…), byte
    // for byte, related from where the file related them.
    let mut kept_root: Vec<(String, String)> = Vec::new();
    let mut kept_written = HashSet::new();
    for (source, kind, part) in embed::kept_roots(doc) {
        // A signature is of the file as it was.
        if kind.contains("digital-signature") {
            continue;
        }
        // A part that could not be read gives way to the one written now.
        let written = source != "/" && WRITTEN_RELS.iter().any(|t| rel_is(&kind, t)) && rels.has(&kind);
        if written || entries.iter().any(|(name, _)| name.eq_ignore_ascii_case(&part)) {
            continue;
        }
        let Some(name) = wr.embeds.kept_tree(&part, &mut kept_written) else { continue };
        if source == "/" {
            kept_root.push((kind, name));
        } else {
            rels.add(&kind, &crate::package::relative("word/document.xml", &name), false);
        }
    }
    if let (Some(table), Some(fonts)) = (kept_table, fonts)
        && let Some((_, bytes, ..)) = wr.embeds.parts.iter_mut().find(|(name, ..)| *name == table)
    {
        *bytes = fonts;
    }

    // What Kition keeps of comments beside OOXML's (mentions by name, suggestions): Kition's own
    // custom XML part, under a name no kept part has. No document id and no user id (A1, CM-C13).
    let extras: Vec<(&str, &kition_doc_doc::Comment)> = comment_paras
        .iter()
        .filter_map(|(cid, pid)| doc.comments.get(cid).filter(|c| !c.mentions.is_empty() || c.suggest.is_some()).map(|c| (pid.as_str(), c)))
        .collect();
    let mut own: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if !extras.is_empty() {
        own.push((crate::doc_id::part_xml(&extras), crate::doc_id::props_xml()));
    }
    // The bibliography's sources, when they are not as the file had them: in its own part, else in a new one.
    if let Some((kept, bytes)) = crate::sources::part(doc) {
        match wr.embeds.parts.iter_mut().find(|(name, ..)| kept.as_deref() == Some(name.as_str())) {
            Some((_, old, ..)) => *old = bytes,
            None => {
                let is_xml = |name: &str| name.to_ascii_lowercase().ends_with(".xml");
                let others = wr.embeds.parts.iter().filter(|(name, ..)| is_xml(name)).map(|(_, bytes, ..)| bytes.as_slice());
                own.push((bytes, crate::sources::props_xml(others)));
            }
        }
    }
    let free =
        (1u32..).filter(|n| !wr.embeds.is_taken(&format!("customXml/item{n}.xml")) && !wr.embeds.is_taken(&format!("customXml/itemProps{n}.xml")));
    let mut mentions = None;
    for (n, (part, props)) in free.zip(own) {
        let mut item_rels = PartRels::default();
        item_rels.add(crate::doc_id::CUSTOM_XML_PROPS, &format!("itemProps{n}.xml"), false);
        let item = format!("customXml/item{n}.xml");
        if !extras.is_empty() {
            mentions.get_or_insert_with(|| item.clone());
        }
        if !item_rels.is_empty() {
            entries.push((format!("customXml/_rels/item{n}.xml.rels"), item_rels.xml()));
        }
        entries.push((item.clone(), part));
        push_part(&mut entries, &mut overrides, &format!("customXml/itemProps{n}.xml"), props, crate::doc_id::CT_ITEM_PROPS, PartRels::default());
        rels.add(crate::doc_id::CUSTOM_XML, &crate::package::relative("word/document.xml", &item), false);
    }

    // Parts of charts, diagrams and OLE objects kept from a file, as the objects written need them.
    let mut kept = HashSet::new();
    for (name, bytes, ct, prels) in std::mem::take(&mut wr.embeds.parts) {
        kept.insert(name.clone());
        push_part(&mut entries, &mut overrides, &name, bytes, &ct, prels);
    }

    // The macro project and the parts it relates to (VBA data, signatures…), verbatim. A
    // macro-free package can't hold them (Word drops them too).
    if let Some(vba) = doc.passthrough.get(VBA_PROJECT_PART).filter(|b| !b.is_empty()) {
        if beside.macros {
            let mut vba_rels = PartRels::default();
            let manifest = doc.passthrough.get(VBA_RELATED).map(|m| String::from_utf8_lossy(m).into_owned()).unwrap_or_default();
            let mut written: Vec<String> = Vec::new();
            for line in manifest.lines().take(MAX_VBA_RELATED) {
                let mut f = line.split('\t');
                let (Some(kind), Some(path), Some(ct), None) = (f.next(), f.next(), f.next(), f.next()) else { continue };
                let Some(target) = path.strip_prefix("word/").filter(|t| !t.is_empty()) else { continue };
                let Some(bytes) = doc.passthrough.get(path) else { continue };
                let ours = written.iter().any(|w| w.eq_ignore_ascii_case(path));
                // Never shadow a part this writer produces (a hostile relationship may point at one).
                let clash = path.eq_ignore_ascii_case("word/document.xml")
                    || path.eq_ignore_ascii_case(VBA_PROJECT_PART)
                    || path.to_ascii_lowercase().ends_with(".rels")
                    || entries.iter().any(|(n, _)| n.eq_ignore_ascii_case(path));
                if clash && !ours {
                    continue;
                }
                // A relative reference whose first segment has a colon would read as a URI scheme.
                let target = if target.split('/').next().is_some_and(|seg| seg.contains(':')) { format!("./{target}") } else { target.to_string() };
                vba_rels.add(kind, &target, false);
                if !ours {
                    push_part(&mut entries, &mut overrides, path, bytes.to_vec(), ct, PartRels::default());
                    written.push(path.to_string());
                    kept.insert(path.to_string());
                }
            }
            rels.add(rt::VBA_PROJECT, "vbaProject.bin", false);
            push_part(&mut entries, &mut overrides, VBA_PROJECT_PART, vba.to_vec(), "application/vnd.ms-office.vbaProject", vba_rels);
        } else {
            log::warn!("docx: {flavor:?} can't hold macros; the VBA project is left out");
        }
    }

    // Main part goes first in the zip after content types.
    entries.insert(0, ("word/document.xml".into(), body));
    overrides.insert(0, ("/word/document.xml".into(), flavor.main_content_type().into()));
    entries.insert(1, ("word/_rels/document.xml.rels".into(), rels.xml()));

    // Package-level parts.
    let mut root = PartRels::default();
    root.add(rt::OFFICE_DOC, "word/document.xml", false);
    root.add(rt::CORE, "docProps/core.xml", false);
    root.add(rt::APP, "docProps/app.xml", false);
    for (kind, name) in &kept_root {
        root.add(kind, name, false);
    }
    entries.push(("docProps/core.xml".into(), core_xml(doc)));
    overrides.push(("/docProps/core.xml".into(), "application/vnd.openxmlformats-package.core-properties+xml".into()));
    entries.push(("docProps/app.xml".into(), app_xml(doc)));
    overrides.push(("/docProps/app.xml".into(), "application/vnd.openxmlformats-officedocument.extended-properties+xml".into()));
    let custom = doc.custom_props();
    if !custom.is_empty() {
        root.add(rt::CUSTOM, "docProps/custom.xml", false);
        entries.push(("docProps/custom.xml".into(), crate::custom::write(&custom)));
        overrides.push(("/docProps/custom.xml".into(), "application/vnd.openxmlformats-officedocument.custom-properties+xml".into()));
    }
    entries.insert(0, ("_rels/.rels".into(), root.xml()));

    // Content types.
    let mut w = W::new();
    w.open("Types", &[("xmlns", "http://schemas.openxmlformats.org/package/2006/content-types")]);
    w.empty("Default", &[("Extension", "rels"), ("ContentType", "application/vnd.openxmlformats-package.relationships+xml")]);
    w.empty("Default", &[("Extension", "xml"), ("ContentType", "application/xml")]);
    for (ext, ct) in &media_types {
        if ext != "xml" && ext != "rels" {
            w.empty("Default", &[("Extension", ext), ("ContentType", ct)]);
        }
    }
    for (part, ct) in &overrides {
        w.empty("Override", &[("PartName", part), ("ContentType", ct)]);
    }
    w.close("Types");
    entries.insert(0, ("[Content_Types].xml".into(), w.into_bytes()));

    let stories = wr.hf.iter().map(|(part, file, _)| (*part, format!("word/{file}"))).collect();
    Written { entries, stories, names: wr.names, comments: comment_paras, mentions, kept }
}

/// The people part (`w15:people`, [MS-DOCX]): the file's, as it was, with a `w15:person` for each
/// author of a comment among the people ([`kition_doc_doc::Comment::in_people`]) it does not list. A new person has no account the file
/// could name, so it is listed as a person without one: `w15:providerId="None"` and its name as
/// `w15:userId`. A person of the file's who writes no comment or tracked change in the package
/// (`body` and the parts in `entries`) any more is left out (2.5.3.5), and one with a presence
/// provider [MS-DOCX] does not allow is listed without an account (2.5.3.6). `None` when there is no
/// one to list.
fn people_xml(doc: &Document, body: &[u8], entries: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    let kept = doc.passthrough.get(PEOPLE_PART).filter(|b| !b.is_empty());
    with_comment_authors(doc, kept.map(|b| b.as_slice()), |b| {
        let parts: Vec<std::borrow::Cow<'_, str>> = std::iter::once(body)
            .chain(entries.iter().filter(|(name, _)| name.starts_with("word/") && name.ends_with(".xml")).map(|(_, b)| b.as_slice()))
            .map(String::from_utf8_lossy)
            .collect();
        kept_people(&String::from_utf8_lossy(b), |author| writes_in(&parts, author))
    })
}

/// A save adds the authors listed by the comments to the file's people part.
/// Keep the original part on reread only if both documents would add exactly
/// those bytes. An outside change to an account or other markup stays in the part.
pub fn reconcile_people(before: &Document, read: &mut Document) -> bool {
    let was = before.passthrough.get(PEOPLE_PART);
    let Some(now) = read.passthrough.get(PEOPLE_PART) else { return false };
    if was == Some(now) || was.is_some_and(|b| b.is_empty()) {
        return false;
    }
    let matches = |doc| {
        let generated = with_comment_authors(doc, was.map(|b| b.as_slice()), |b| String::from_utf8_lossy(b).into_owned());
        generated.as_deref() == Some(now.as_slice())
    };
    if !matches(before) || !matches(read) {
        return false;
    }
    if let Some(bytes) = was {
        read.passthrough.insert(PEOPLE_PART.into(), bytes.clone());
    } else {
        read.passthrough.remove(PEOPLE_PART);
    }
    true
}

fn with_comment_authors(doc: &Document, kept: Option<&[u8]>, keep: impl FnOnce(&[u8]) -> String) -> Option<Vec<u8>> {
    let listed: HashSet<String> = kept.map(|b| crate::people_accounts(b).into_keys().collect()).unwrap_or_default();
    let mut new: Vec<&str> = Vec::new();
    for c in doc.comments.values().filter(|c| c.in_people && !c.author.is_empty()) {
        if !listed.contains(&c.author) && !new.contains(&c.author.as_str()) {
            new.push(&c.author);
        }
    }
    let kept = kept.map(keep);
    let kept = kept.filter(|text| text.contains("<w15:person") || !new.is_empty());
    if new.is_empty() {
        return kept.map(String::into_bytes);
    }
    let mut persons = String::new();
    for author in new {
        let name = xml::esc(author);
        persons.push_str(&format!(r#"<w15:person w15:author="{name}"><w15:presenceInfo w15:providerId="None" w15:userId="{name}"/></w15:person>"#));
    }
    let Some(kept) = kept else {
        return Some(
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<w15:people xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" mc:Ignorable="w15">{persons}</w15:people>"#,
                "\r\n"
            )
            .into_bytes(),
        );
    };
    // Into the file's part, before its end tag (or in place of a root that closes itself).
    if let Some(at) = kept.rfind("</w15:people>") {
        return Some(format!("{}{persons}{}", &kept[..at], &kept[at..]).into_bytes());
    }
    let open = kept.find("<w15:people")?;
    let close = open + kept[open..].find("/>")?;
    Some(format!("{}>{persons}</w15:people>{}", &kept[..close], &kept[close + 2..]).into_bytes())
}

/// The presence providers a `w15:presenceInfo` may name ([MS-DOCX] 2.5.3.6).
const PRESENCE_PROVIDERS: [&str; 3] = ["None", "AD", "Windows Live"];

/// The file's people part `text` as it was, without the `w15:person`s whose author does not
/// `write` anything, and with `w15:providerId="None"` for a provider [`PRESENCE_PROVIDERS`] lacks.
fn kept_people(text: &str, write: impl Fn(&str) -> bool) -> String {
    let Ok(root) = xml::parse(text.as_bytes()) else { return text.to_owned() };
    // (kept, with an allowed provider) of each person, in order.
    let persons: Vec<(bool, bool)> = root
        .children("w15:person")
        .map(|p| {
            let provider = p.child("w15:presenceInfo").and_then(|info| info.attr("w15:providerId"));
            (p.attr("w15:author").is_some_and(&write), provider.is_none_or(|p| PRESENCE_PROVIDERS.contains(&p)))
        })
        .collect();
    let spans = person_spans(text);
    if spans.len() != persons.len() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for ((start, end), (kept, allowed)) in spans.into_iter().zip(persons) {
        out.push_str(&text[from..start]);
        if kept {
            let element = &text[start..end];
            out.push_str(&if allowed { element.to_owned() } else { without_provider(element) });
        }
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

/// Where each `w15:person` element of a people part is in its text: (start, end) in bytes.
fn person_spans(text: &str) -> Vec<(usize, usize)> {
    const OPEN: &str = "<w15:person";
    const CLOSE: &str = "</w15:person>";
    let mut spans = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find(OPEN) {
        let start = at + found;
        let after = start + OPEN.len();
        at = after;
        if !text[after..].starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let Some(tag_end) = text[after..].find('>').map(|i| after + i) else { break };
        let end = if text[..tag_end].ends_with('/') {
            tag_end + 1
        } else {
            match text[tag_end..].find(CLOSE) {
                Some(i) => tag_end + i + CLOSE.len(),
                None => break,
            }
        };
        spans.push((start, end));
        at = end;
    }
    spans
}

/// A `w15:person` element with its `w15:providerId` attribute's value replaced by `None`.
fn without_provider(element: &str) -> String {
    let name = "w15:providerId=";
    let Some(at) = element.find(name) else { return element.to_owned() };
    let value = &element[at + name.len()..];
    let Some(quote) = value.chars().next().filter(|q| *q == '"' || *q == '\'') else { return element.to_owned() };
    let Some(len) = value[1..].find(quote) else { return element.to_owned() };
    format!("{}{name}{quote}None{quote}{}", &element[..at], &value[len + 2..])
}

/// Whether `author` writes a comment or a tracked change in `parts`: some element of theirs has
/// `w:author` set to their name, as Kition writes it or with only `&`, `<` and the quote escaped.
fn writes_in(parts: &[std::borrow::Cow<'_, str>], author: &str) -> bool {
    let full = xml::esc(author);
    let least = author.replace('&', "&amp;").replace('<', "&lt;");
    let forms = [
        format!("w:author=\"{full}\""),
        format!("w:author=\"{}\"", least.replace('"', "&quot;")),
        format!("w:author='{}'", least.replace('\'', "&apos;")),
    ];
    parts.iter().any(|part| forms.iter().any(|form| part.contains(form.as_str())))
}

fn push_part(entries: &mut Vec<(String, Vec<u8>)>, overrides: &mut Vec<(String, String)>, path: &str, bytes: Vec<u8>, ct: &str, rels: PartRels) {
    if !rels.is_empty() {
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        entries.push((format!("{dir}/_rels/{file}.rels"), rels.xml()));
    }
    entries.push((path.to_string(), bytes));
    overrides.push((format!("/{path}"), ct.to_string()));
}

/// Content type by file extension (or sniffed name).
fn content_type_for(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Guess an image extension from magic bytes.
fn sniff(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        "tiff"
    } else if bytes.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) {
        "wmf"
    } else if bytes.get(40..44) == Some(b" EMF") {
        "emf"
    } else if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        "svg"
    } else {
        "bin"
    }
}

impl Writer<'_> {
    fn assign_media(&mut self) {
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (key, bytes) in &self.doc.media {
            let clean: String = key.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(80).collect();
            let has_known_ext = clean.rsplit_once('.').is_some_and(|(s, _)| !s.is_empty()) && content_type_for(&clean) != "application/octet-stream";
            let mut base = if has_known_ext && !clean.starts_with('.') {
                clean
            } else {
                let stem = clean.trim_matches('.');
                let stem = if stem.is_empty() { "image" } else { stem };
                format!("{stem}.{}", sniff(bytes))
            };
            let (stem, ext) = base.rsplit_once('.').map(|(s, e)| (s.to_string(), e.to_string())).unwrap_or((base.clone(), "bin".into()));
            let mut i = 1;
            while used.contains(&base.to_ascii_lowercase()) || self.embeds.is_taken(&format!("word/media/{base}")) {
                i += 1;
                base = format!("{stem}_{i}.{ext}");
            }
            used.insert(base.to_ascii_lowercase());
            self.media_files.insert(key.clone(), base);
        }
    }

    fn next_docpr(&mut self) -> String {
        self.docpr += 1;
        while self.shape_ids.contains(&self.docpr) {
            self.docpr += 1;
        }
        self.docpr.to_string()
    }

    fn bookmark_id(&mut self, name: &str) -> String {
        let n = self.first_bookmark.saturating_add(self.bookmarks.len() as u32);
        self.bookmarks.entry(name.to_string()).or_insert(n).to_string()
    }

    fn note_id(&mut self, part: u32, foot: bool) -> String {
        let list = if foot { &mut self.footnotes } else { &mut self.endnotes };
        if !list.contains(&part) {
            list.push(part);
        }
        self.names.note(part, foot).to_string()
    }

    fn comment_number(&self, id: u32) -> String {
        self.names.comments.get(&id).cloned().unwrap_or_else(|| id.to_string())
    }

    fn hf_rel(&mut self, part: u32, footer: bool, rels: &mut PartRels) -> Option<String> {
        let kind = self.doc.parts.get(&part)?.kind;
        if !matches!(kind, PartKind::Header | PartKind::Footer) {
            return None;
        }
        let file = match self.hf.iter().find(|(p, _, f)| *p == part && *f == footer) {
            Some((_, f, _)) => f.clone(),
            None => {
                let n = self.hf.iter().filter(|(_, _, f)| *f == footer).count() + 1;
                let f = format!("{}{n}.xml", if footer { "footer" } else { "header" });
                self.hf.push((part, f.clone(), footer));
                f
            }
        };
        Some(rels.add(if footer { rt::FOOTER } else { rt::HEADER }, &file, false))
    }

    /// The `w14:paraId` of a paragraph being written: a comment's last paragraph has its own,
    /// others keep theirs while unique; in a document whose paragraphs have ids, the rest (new
    /// paragraphs, copies) get fresh ones.
    fn take_para_id(&mut self, p: &kition_doc_doc::Paragraph) -> Option<String> {
        if let Some(id) = self.para_ids.get(&(p as *const _ as usize)) {
            return Some(id.clone());
        }
        self.ids.take(p.props.para_id)
    }

    /// The `w14:paraId` of a table row, as [`Writer::take_para_id`].
    pub(crate) fn take_row_id(&mut self, r: &kition_doc_doc::table::Row) -> Option<String> {
        self.ids.take(r.props.para_id)
    }

    /// Whether `p` holds a reference to the note being written.
    fn holds_own_ref(&self, p: &kition_doc_doc::Paragraph) -> bool {
        let Some((foot, id)) = self.current_note else { return false };
        p.objects.iter().any(|o| match o {
            kition_doc_doc::InlineObject::NoteRef { kind, id: nid, .. } => *nid == id && (*kind == kition_doc_doc::para::NoteKind::Footnote) == foot,
            _ => false,
        })
    }

    /// Note stories: the first paragraph starts with the note's own reference mark.
    fn note_blocks(&mut self, w: &mut W, blocks: &Blocks, rels: &mut PartRels, foot: bool, part: u32) {
        let numbered = !self.custom_marked.contains(&(foot, part));
        self.pending_mark = numbered.then_some(if foot { "w:footnoteRef" } else { "w:endnoteRef" });
        self.current_note = Some((foot, part));
        self.blocks(w, blocks, rels, false, 0);
        self.current_note = None;
        self.pending_mark = None;
    }
}

/// An eight-digit hexadecimal id below 0x80000000 (`w14:paraId`, `w16cid:durableId`).
fn long_hex(s: &str) -> Option<u32> {
    if !crate::read::is_long_hex(s) {
        return None;
    }
    u32::from_str_radix(s, 16).ok().filter(|v| *v > 0 && *v < 0x8000_0000)
}

/// Paragraph and row ids while writing a package (`w14:paraId`, unique in the package).
#[derive(Default)]
struct ParaIds {
    /// Ids written so far (comments' first).
    used: HashSet<u32>,
    /// Ids the document's paragraphs and rows hold: fresh ids avoid them.
    held: HashSet<u32>,
    /// The ids of `held` outside comments.
    outside: HashSet<u32>,
    /// Where the search for a fresh id goes on.
    next: u32,
    /// Paragraphs without a (usable) id get a fresh one.
    fresh: bool,
}

impl ParaIds {
    /// The ids `doc` holds, in every story.
    fn of(doc: &Document) -> ParaIds {
        fn walk(blocks: &Blocks, held: &mut HashSet<u32>, depth: usize) {
            for b in blocks {
                match &**b {
                    kition_doc_doc::Block::Para(p) => held.extend(p.props.para_id),
                    kition_doc_doc::Block::Table(t) if depth < MAX_TABLE_DEPTH => {
                        for r in &t.rows {
                            held.extend(r.props.para_id);
                            for c in &r.cells {
                                walk(&c.blocks, held, depth + 1);
                            }
                        }
                    }
                    kition_doc_doc::Block::Table(_) => {}
                }
            }
        }
        let mut held = HashSet::new();
        walk(&doc.body, &mut held, 0);
        for part in doc.parts.values().filter(|p| p.kind != PartKind::Comment) {
            walk(&part.blocks, &mut held, 0);
        }
        // Comments always have ids (the writer gives them some): only the other stories' say
        // whether the document's paragraphs have ids.
        let fresh = !held.is_empty();
        let outside = held.clone();
        for part in doc.parts.values().filter(|p| p.kind == PartKind::Comment) {
            walk(&part.blocks, &mut held, 0);
        }
        ParaIds { used: HashSet::new(), held, outside, next: 0x1000_0000, fresh }
    }

    /// `kept` while valid and unused; otherwise a fresh id when the document's paragraphs have
    /// ids, none when they don't.
    fn take(&mut self, kept: Option<u32>) -> Option<String> {
        if let Some(v) = kept.filter(|v| *v > 0 && *v < 0x8000_0000)
            && self.used.insert(v)
        {
            return Some(format!("{v:08X}"));
        }
        self.fresh.then(|| format!("{:08X}", self.fresh_id()))
    }

    /// An id neither written nor held by the document. (One held is skipped without being
    /// marked written: the paragraph holding it is written after and keeps it.)
    fn fresh_id(&mut self) -> u32 {
        loop {
            let v = self.next;
            self.next = if v >= 0x7FFF_FFFE { 1 } else { v + 1 };
            if !self.held.contains(&v) && self.used.insert(v) {
                return v;
            }
        }
    }
}

/// Built-in names Word keeps in lower case in styles.xml.
fn file_style_name(name: &str) -> String {
    if let Some((f, _)) = crate::read::LOWER_NAMES.iter().find(|(_, ui)| ui.eq_ignore_ascii_case(name)) {
        return (*f).to_string();
    }
    for (pre, f) in [("Heading ", "heading "), ("TOC ", "toc "), ("Index ", "index ")] {
        if let Some(d) = name.strip_prefix(pre)
            && d.len() == 1
            && d.chars().all(|c| c.is_ascii_digit())
        {
            return format!("{f}{d}");
        }
    }
    name.to_string()
}

/// The styles a file has, as they are written there.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeptStyles {
    /// The markup of those that are written so, by the style's id.
    markup: HashMap<String, El>,
    /// Those the writer writes itself and which are merged with the file's: what that says of
    /// indents holds.
    beside: HashMap<String, El>,
}

impl KeptStyles {
    /// For `doc` in a package of its own.
    pub(crate) fn of(doc: &Document) -> Self {
        KeptStyles { markup: kept_styles(doc), beside: HashMap::new() }
    }

    /// For a document as it was read and as it is, whose two writings are compared: a style that
    /// changed is written by the same hand in both.
    pub(crate) fn of_both(base: &Document, now: &Document) -> [Self; 2] {
        let [mut was, mut is] = [base, now].map(Self::of);
        let find = |doc: &Document, id: &str| doc.styles.styles.iter().find(|style| style.id == id).map(|style| style.para.clone());
        let indents = |para: &ParaProps| [para.indent_left, para.indent_right, para.indent_first];
        let changed: Vec<String> = was.markup.keys().filter(|id| !is.markup.contains_key(*id)).cloned().collect();
        for id in changed {
            let Some(there) = find(now, &id) else { continue };
            let Some(markup) = was.markup.remove(&id) else { continue };
            if find(base, &id).is_some_and(|para| indents(&para) == indents(&there)) {
                is.beside.insert(id.clone(), markup.clone());
            }
            was.beside.insert(id, markup);
        }
        is.markup.retain(|id, _| was.markup.contains_key(id) || find(base, id).is_none());
        [was, is]
    }

    fn get(&self, id: &str) -> Option<&El> {
        self.markup.get(id).or_else(|| self.beside.get(id))
    }
}

/// The file's own markup of each style the writer would still write the same, by the style's id.
fn kept_styles(doc: &Document) -> HashMap<String, El> {
    let kept = doc.passthrough.get(STYLES_KEPT).map(|b| crate::package::kept_records(b)).unwrap_or_default();
    let styles: HashMap<&str, &Style> = doc.styles.styles.iter().map(|st| (st.id.as_str(), st)).collect();
    let same = |(d, x): (u64, &str)| {
        let e = crate::xml::parse(x.as_bytes()).ok().filter(|e| e.name == "w:style")?;
        let st = styles.get(e.attr("w:styleId")?)?;
        let still = e.attr("w:type").unwrap_or("paragraph") == style_type(st.kind) && d == crate::package::digest(&style_markup(st, doc.palette()));
        still.then(|| (st.id.clone(), e))
    };
    kept.into_iter().filter_map(same).collect()
}

/// The styles that indent in characters as the file will have them, each with the sides, its own or
/// those of a style it is based on. Only the markup kept from a file says characters: a style the
/// writer writes has its indents in twips.
fn char_indents(doc: &Document, kept: &KeptStyles) -> HashMap<String, props::CharIndents> {
    // What a style says of a side itself: `Some(false)` where it turns the characters off.
    let of_file = |e: &El, names: [&str; 2]| {
        let ind = e.child("w:pPr")?.child("w:ind")?;
        names.iter().find_map(|name| ind.attr(name)).map(|v| v.trim().parse::<f64>().is_ok_and(|v| v != 0.0))
    };
    type Sides = [Option<bool>; 3];
    let own: HashMap<&str, (Option<&str>, Sides)> = doc
        .styles
        .styles
        .iter()
        .map(|st| {
            let sides = match kept.get(&st.id) {
                Some(e) => [["w:leftChars", "w:startChars"], ["w:rightChars", "w:endChars"], ["w:hangingChars", "w:firstLineChars"]]
                    .map(|names| of_file(e, names)),
                None => [st.para.indent_left, st.para.indent_right, st.para.indent_first].map(|v| v.map(|_| false)),
            };
            (st.id.as_str(), (st.based_on.as_deref(), sides))
        })
        .collect();
    if !own.values().any(|(_, sides)| sides.contains(&Some(true))) {
        return HashMap::new();
    }
    let mut out = HashMap::new();
    for id in own.keys() {
        let mut sides: Sides = [None; 3];
        let mut at = Some(*id);
        for _ in 0..64 {
            let Some((base, says)) = at.and_then(|id| own.get(id)) else { break };
            for (side, says) in sides.iter_mut().zip(says) {
                *side = side.or(*says);
            }
            at = *base;
        }
        let [left, right, first] = sides.map(|side| side == Some(true));
        if left || right || first {
            out.insert((*id).to_string(), props::CharIndents { left, right, first, shown: None });
        }
    }
    out
}

fn styles_xml(doc: &Document, kept: &HashMap<String, El>, char_indents: &HashMap<String, props::CharIndents>) -> Vec<u8> {
    let s = &doc.styles;
    let mut w = W::new();
    let ns = xml::body_ns();
    let ns_refs: Vec<(&str, &str)> = ns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    w.open("w:styles", &ns_refs);
    w.open("w:docDefaults", &[]);
    w.open("w:rPrDefault", &[]);
    w.open("w:rPr", &[]);
    props::rpr_inner(&mut w, &s.default_chr);
    w.close("w:rPr");
    w.close("w:rPrDefault");
    w.open("w:pPrDefault", &[]);
    w.open("w:pPr", &[]);
    props::ppr_inner(&mut w, &s.default_para, false, None, props::CharIndents::default());
    w.close("w:pPr");
    w.close("w:pPrDefault");
    w.close("w:docDefaults");
    // The file's latent styles, as it had them.
    if let Some(ls) = doc.passthrough.get(LATENT_STYLES).and_then(|b| crate::xml::parse(b).ok()).filter(|e| e.name == "w:latentStyles") {
        w.raw(&ls.to_xml());
    }
    for st in &s.styles {
        match kept.get(&st.id) {
            Some(e) => w.raw(&e.to_xml()),
            None => {
                let mut base = st.based_on.as_deref().and_then(|id| char_indents.get(id)).copied().unwrap_or_default();
                if base.left || base.first {
                    let was = s.resolve_para(&ParaProps { style: st.based_on.clone(), ..ParaProps::default() });
                    base.shown = Some([was.indent_left, was.indent_first]);
                }
                w.raw(&style_markup_on(st, doc.palette(), base));
            }
        }
    }
    w.close("w:styles");
    w.into_bytes()
}

/// What the writer writes for style `st` (a `w:style` element).
pub(crate) fn style_markup(st: &Style, palette: kition_doc_doc::Palette) -> String {
    style_markup_on(st, palette, props::CharIndents::default())
}

/// [`style_markup`] of a style based on one that indents the sides `base` in characters.
fn style_markup_on(st: &Style, palette: kition_doc_doc::Palette, base: props::CharIndents) -> String {
    props::with_palette(palette, || {
        let mut w = W::default();
        style_xml(&mut w, st, base);
        w.s
    })
}

pub(crate) fn style_type(kind: StyleKind) -> &'static str {
    match kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
        StyleKind::Table => "table",
        StyleKind::Numbering => "numbering",
    }
}

fn style_xml(w: &mut W, st: &Style, base: props::CharIndents) {
    let ty = style_type(st.kind);
    let is_default = matches!(
        (st.kind, st.id.as_str()),
        (StyleKind::Paragraph, "Normal")
            | (StyleKind::Character, "DefaultParagraphFont")
            | (StyleKind::Table, "TableNormal")
            | (StyleKind::Numbering, "NoList")
    );
    let mut a = vec![("w:type", ty), ("w:styleId", st.id.as_str())];
    if is_default {
        a.push(("w:default", "1"));
    }
    if !st.builtin {
        a.push(("w:customStyle", "1"));
    }
    w.open("w:style", &a);
    w.val("w:name", &file_style_name(if st.name.is_empty() { &st.id } else { &st.name }));
    if let Some(b) = &st.based_on {
        w.val("w:basedOn", b);
    }
    if let Some(b) = &st.next {
        w.val("w:next", b);
    }
    if let Some(b) = &st.linked {
        w.val("w:link", b);
    }
    if let Some(p) = st.priority {
        w.val("w:uiPriority", &p.to_string());
    }
    if st.hidden {
        w.empty("w:semiHidden", &[]);
        w.empty("w:unhideWhenUsed", &[]);
    }
    if st.quick {
        w.empty("w:qFormat", &[]);
    }
    if !st.para.is_empty() && st.kind != StyleKind::Character {
        w.open("w:pPr", &[]);
        props::ppr_inner(w, &st.para, false, None, base);
        w.close("w:pPr");
    }
    if props::has_rpr(&st.chr) && st.kind != StyleKind::Numbering {
        w.open("w:rPr", &[]);
        props::rpr_inner(w, &st.chr);
        w.close("w:rPr");
    }
    if let Some(t) = &st.table {
        if t.borders.is_some() || t.cell_insets.is_some() || t.band_size.is_some() {
            w.open("w:tblPr", &[]);
            if let Some(n) = t.band_size {
                w.val("w:tblStyleRowBandSize", &n.clamp(1, 1000).to_string());
            }
            if let Some(b) = &t.borders {
                props::borders(w, "w:tblBorders", b, Some("w:insideH"), &[]);
            }
            if let Some(m) = &t.cell_insets {
                props::margins(w, "w:tblCellMar", m);
            }
            w.close("w:tblPr");
        }
        // One conditional formatting region (ECMA-376 §17.7.6): run properties, then cell borders
        // and shading.
        let cond = |w: &mut W,
                    ty: &str,
                    chr: &kition_doc_doc::CharProps,
                    fill: Option<&kition_doc_doc::Color>,
                    fill_field: &str,
                    borders: Option<&kition_doc_doc::props::Borders>| {
            if !props::has_rpr(chr) && fill.is_none() && borders.is_none() {
                return;
            }
            w.open("w:tblStylePr", &[("w:type", ty)]);
            if props::has_rpr(chr) {
                w.open("w:rPr", &[]);
                props::rpr_inner(w, chr);
                w.close("w:rPr");
            }
            if fill.is_some() || borders.is_some() {
                w.open("w:tcPr", &[]);
                if let Some(bs) = borders {
                    props::borders(w, "w:tcBorders", bs, Some("w:insideH"), &[]);
                }
                if let Some(f) = fill {
                    props::shd(w, f, t.fills_kept.get(fill_field));
                }
                w.close("w:tcPr");
            }
            w.close("w:tblStylePr");
        };
        cond(w, "wholeTable", &kition_doc_doc::CharProps::default(), t.fill.as_ref(), "fill", None);
        cond(w, "firstRow", &t.header_chr, t.header_fill.as_ref(), "headerFill", t.header_borders.as_ref());
        // The total row's borders, its top edge falling back to the built-in top rule.
        let total_borders = match (t.total_borders.clone(), t.total_border_top.clone()) {
            (Some(mut b), top) => {
                b.top = b.top.or(top);
                Some(b)
            }
            (None, top) => top.map(|b| kition_doc_doc::props::Borders { top: Some(b), ..Default::default() }),
        };
        cond(w, "lastRow", &t.total_chr, t.total_fill.as_ref(), "totalFill", total_borders.as_ref());
        cond(w, "firstCol", &t.first_col_chr, t.first_col_fill.as_ref(), "firstColFill", t.first_col_borders.as_ref());
        cond(w, "lastCol", &t.last_col_chr, t.last_col_fill.as_ref(), "lastColFill", t.last_col_borders.as_ref());
        cond(w, "band1Vert", &t.col_band_chr, t.col_band_fill.as_ref(), "colBandFill", t.col_band_borders.as_ref());
        cond(w, "band1Horz", &t.band_chr, t.band_fill.as_ref(), "bandFill", t.band_borders.as_ref());
    }
    w.close("w:style");
}

fn numbering_xml(doc: &Document) -> Vec<u8> {
    let mut w = W::new();
    let ns = xml::body_ns();
    let ns_refs: Vec<(&str, &str)> = ns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    w.open("w:numbering", &ns_refs);
    for a in &doc.numbering.abstracts {
        w.open("w:abstractNum", &[("w:abstractNumId", &a.id.to_string())]);
        w.val("w:multiLevelType", if a.levels.len() > 1 { "multilevel" } else { "singleLevel" });
        if let Some(n) = &a.name {
            w.val("w:name", n);
        }
        for (i, l) in a.levels.iter().take(9).enumerate() {
            write_level(&mut w, i, l, true);
        }
        w.close("w:abstractNum");
    }
    for n in &doc.numbering.nums {
        w.open("w:num", &[("w:numId", &n.id.to_string())]);
        w.val("w:abstractNumId", &n.abstract_id.to_string());
        for lvl in 0..9u8 {
            let start = n.start_overrides.iter().find(|(l, _)| (*l).min(8) == lvl).map(|(_, s)| *s);
            let level = n.level_overrides.iter().find(|(l, _)| (*l).min(8) == lvl).map(|(_, l)| l);
            if start.is_none() && level.is_none() {
                continue;
            }
            w.open("w:lvlOverride", &[("w:ilvl", &lvl.to_string())]);
            if let Some(start) = start {
                w.val("w:startOverride", &start.to_string());
            }
            if let Some(level) = level {
                // A start of its own would count anew: without one the list goes on with the others
                // of its definition.
                write_level(&mut w, lvl as usize, level, start.is_some());
            }
            w.close("w:lvlOverride");
        }
        w.close("w:num");
    }
    w.close("w:numbering");
    w.into_bytes()
}

/// One `w:lvl` (list level `i`).
fn write_level(w: &mut W, i: usize, l: &Level, start: bool) {
    w.open("w:lvl", &[("w:ilvl", &i.to_string())]);
    if start {
        w.val("w:start", &l.start.to_string());
    }
    w.val("w:numFmt", l.format.ooxml());
    if !l.restart {
        w.val("w:lvlRestart", "0");
    } else if let Some(k) = l.restart_after.filter(|k| (1..=9).contains(k)) {
        w.val("w:lvlRestart", &k.to_string());
    }
    if let Some(s) = &l.style {
        w.val("w:pStyle", s);
    }
    if l.legal {
        w.empty("w:isLgl", &[]);
    }
    match l.suffix {
        LevelSuffix::Tab => {}
        LevelSuffix::Space => w.val("w:suff", "space"),
        LevelSuffix::Nothing => w.val("w:suff", "nothing"),
    }
    w.val("w:lvlText", &l.text);
    w.val("w:lvlJc", props::align_val(l.align));
    w.open("w:pPr", &[]);
    if let Some(t) = l.tab.filter(|t| t.is_finite()) {
        w.open("w:tabs", &[]);
        w.empty("w:tab", &[("w:val", "num"), ("w:pos", &crate::units::twips(t.clamp(-1584.0, 1584.0)))]);
        w.close("w:tabs");
    }
    let ind = crate::units::twips(l.indent);
    if l.hanging >= 0.0 {
        w.empty("w:ind", &[("w:left", &ind), ("w:hanging", &crate::units::twips(l.hanging))]);
    } else {
        w.empty("w:ind", &[("w:left", &ind), ("w:firstLine", &crate::units::twips(-l.hanging))]);
    }
    w.close("w:pPr");
    props::rpr(w, &l.chr);
    w.close("w:lvl");
}

pub(crate) fn settings_xml(doc: &Document, footnotes: bool, endnotes: bool) -> Vec<u8> {
    let s = &doc.settings;
    let mut w = W::new();
    let ns = xml::body_ns();
    let ns_refs: Vec<(&str, &str)> = ns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    w.open("w:settings", &ns_refs);
    w.empty("w:zoom", &[("w:percent", "100")]);
    if s.page_color.is_some() {
        w.empty("w:displayBackgroundShape", &[]);
    }
    if s.mirror_margins {
        w.empty("w:mirrorMargins", &[]);
    }
    if s.track_changes {
        w.empty("w:trackRevisions", &[]);
    }
    if let Some(p) = &s.protection {
        w.empty("w:documentProtection", &[("w:edit", p), ("w:enforcement", "1")]);
    }
    w.val("w:defaultTabStop", &crate::units::twips(s.default_tab.clamp(1.0, 1584.0)));
    if s.auto_hyphenation {
        w.empty("w:autoHyphenation", &[]);
    }
    if s.even_odd_headers {
        w.empty("w:evenAndOddHeaders", &[]);
    }
    for (tag, v) in [("w:drawingGridHorizontalSpacing", s.grid_h), ("w:drawingGridVerticalSpacing", s.grid_v)] {
        if v.is_finite() && (v - kition_doc_doc::DEFAULT_GRID).abs() > 0.01 {
            w.val(tag, &crate::units::twips(v.clamp(0.5, 1584.0)));
        }
    }
    w.val("w:characterSpacingControl", s.char_spacing.as_deref().unwrap_or("doNotCompress"));
    for (tag, fmt, numbering, used, el) in [
        ("w:footnotePr", s.footnote_format, s.footnote_numbering, footnotes, "w:footnote"),
        ("w:endnotePr", s.endnote_format, s.endnote_numbering, endnotes, "w:endnote"),
    ] {
        w.open(tag, &[]);
        w.val("w:numFmt", fmt.ooxml());
        story::note_numbering(&mut w, numbering);
        if used {
            w.empty(el, &[("w:id", "-1")]);
            w.empty(el, &[("w:id", "0")]);
        }
        w.close(tag);
    }
    w.open("w:compat", &[]);
    for flag in &s.compat_flags {
        w.empty(&format!("w:{flag}"), &[]);
    }
    let mode = doc.settings.compat_mode.clamp(11, 15).to_string();
    w.empty("w:compatSetting", &[("w:name", "compatibilityMode"), ("w:uri", "http://schemas.microsoft.com/office/word"), ("w:val", &mode)]);
    w.close("w:compat");
    if let Some(m) = &s.math {
        math::math_pr(&mut w, m);
    }
    if let Some(l) = &s.theme_font_lang {
        let attrs: Vec<(&str, &str)> = [("w:val", &l.latin), ("w:eastAsia", &l.east_asia), ("w:bidi", &l.bidi)]
            .into_iter()
            .filter_map(|(a, v)| v.as_deref().map(|v| (a, v)))
            .collect();
        w.empty("w:themeFontLang", &attrs);
    }
    w.close("w:settings");
    match doc.passthrough.get(SETTINGS_KEPT) {
        Some(kept) => crate::settings::merge(w.into_bytes(), kept),
        None => w.into_bytes(),
    }
}

/// Whether any text or table of the document names a style.
pub(crate) fn names_a_style(doc: &Document) -> bool {
    fn any(blocks: &Blocks) -> bool {
        blocks.iter().any(|b| match &**b {
            Block::Para(p) => p.props.style.is_some() || p.mark.style.is_some() || p.runs.iter().any(|r| r.props.style.is_some()),
            Block::Table(t) => t.props.style.is_some() || t.rows.iter().flat_map(|r| &r.cells).any(|c| any(&c.blocks)),
        })
    }
    any(&doc.body) || doc.parts.values().any(|p| any(&p.blocks))
}

pub(crate) fn theme_xml(doc: &Document) -> Vec<u8> {
    // The file's own theme part while the document's theme is still what it says.
    if let Some(kept) = doc.passthrough.get(THEME_PART)
        && let Ok(t) = crate::xml::parse(kept)
        && t.name == "a:theme"
    {
        let mut read = doc.theme.clone();
        crate::read::apply_theme(&t, &mut read);
        if read == doc.theme {
            return kept.to_vec();
        }
    }
    generated_theme(&doc.theme)
}

/// The theme part written from the document's theme (name, colours, Latin fonts).
pub(crate) fn generated_theme(theme: &kition_doc_doc::Theme) -> Vec<u8> {
    use kition_kdm::color::SchemeSlot;
    let mut w = W::new();
    let name = if theme.name.is_empty() { "Classic" } else { theme.name.as_str() };
    w.open("a:theme", &[("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("name", name)]);
    w.open("a:themeElements", &[]);
    w.open("a:clrScheme", &[("name", name)]);
    for slot in SchemeSlot::SCHEME {
        let n = kition_office_core::drawingml::scheme_slot_ooxml(slot);
        let c = theme.colors.rgb(slot).map_or(kition_doc_doc::Rgb::BLACK, kition_doc_doc::Rgb::from);
        w.open(&format!("a:{n}"), &[]);
        // A system colour is written as one, with the value it had (it then reads back as written).
        match theme.colors.get(slot).map(|c| &c.base) {
            Some(kition_kdm::color::ColorBase::System { name, last }) => {
                w.empty("a:sysClr", &[("val", name), ("lastClr", &kition_doc_doc::Rgb::from(*last).hex())])
            }
            _ => w.empty("a:srgbClr", &[("val", &c.hex())]),
        }
        w.close(&format!("a:{n}"));
    }
    w.close("a:clrScheme");
    w.open("a:fontScheme", &[("name", name)]);
    for (tag, face) in [("a:majorFont", &theme.fonts.major.latin), ("a:minorFont", &theme.fonts.minor.latin)] {
        w.open(tag, &[]);
        w.empty("a:latin", &[("typeface", face)]);
        w.empty("a:ea", &[("typeface", "")]);
        w.empty("a:cs", &[("typeface", "")]);
        w.close(tag);
    }
    w.close("a:fontScheme");
    // A minimal format scheme (three entries per list, as the schema requires).
    w.open("a:fmtScheme", &[("name", name)]);
    w.open("a:fillStyleLst", &[]);
    for _ in 0..3 {
        w.raw("<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>");
    }
    w.close("a:fillStyleLst");
    w.open("a:lnStyleLst", &[]);
    for width in ["6350", "12700", "19050"] {
        w.raw(&format!(
            "<a:ln w=\"{width}\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:prstDash val=\"solid\"/><a:miter lim=\"800000\"/></a:ln>"
        ));
    }
    w.close("a:lnStyleLst");
    w.open("a:effectStyleLst", &[]);
    for _ in 0..3 {
        w.raw("<a:effectStyle><a:effectLst/></a:effectStyle>");
    }
    w.close("a:effectStyleLst");
    w.open("a:bgFillStyleLst", &[]);
    for _ in 0..3 {
        w.raw("<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>");
    }
    w.close("a:bgFillStyleLst");
    w.close("a:fmtScheme");
    w.close("a:themeElements");
    w.empty("a:objectDefaults", &[]);
    w.empty("a:extraClrSchemeLst", &[]);
    w.close("a:theme");
    w.into_bytes()
}

fn core_xml(doc: &Document) -> Vec<u8> {
    let c = &doc.properties;
    let mut w = W::new();
    w.open(
        "cp:coreProperties",
        &[
            ("xmlns:cp", "http://schemas.openxmlformats.org/package/2006/metadata/core-properties"),
            ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
            ("xmlns:dcterms", "http://purl.org/dc/terms/"),
            ("xmlns:dcmitype", "http://purl.org/dc/dcmitype/"),
            ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
        ],
    );
    for (tag, v) in [
        ("dc:title", &c.title),
        ("dc:subject", &c.subject),
        ("dc:creator", &c.author),
        ("cp:keywords", &c.keywords),
        ("dc:description", &c.description),
        ("cp:lastModifiedBy", &c.last_modified_by),
        ("cp:category", &c.category),
    ] {
        if !v.is_empty() {
            w.leaf(tag, &[], v);
        }
    }
    if c.revision > 0 {
        w.leaf("cp:revision", &[], &c.revision.to_string());
    }
    for (tag, v) in [("dcterms:created", &c.created), ("dcterms:modified", &c.modified)] {
        if !v.is_empty() {
            w.leaf(tag, &[("xsi:type", "dcterms:W3CDTF")], v);
        }
    }
    w.close("cp:coreProperties");
    w.into_bytes()
}

fn app_xml(doc: &Document) -> Vec<u8> {
    let mut w = W::new();
    w.open(
        "Properties",
        &[
            ("xmlns", "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"),
            ("xmlns:vt", "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"),
        ],
    );
    w.leaf("Application", &[], "Kition Doc");
    w.leaf("Words", &[], &doc.word_count().to_string());
    w.leaf("Paragraphs", &[], &doc.paragraph_count().to_string());
    w.leaf("DocSecurity", &[], "0");
    w.close("Properties");
    w.into_bytes()
}
