//! DOCX → [`Document`].

mod chart;
mod chart_paint;
mod chart_stored;
mod diagram;
mod dml;
pub(crate) mod drawing_color;
pub(crate) mod embed;
mod indents;
pub(crate) mod math;
pub(crate) mod props;
mod repeated;
pub(crate) mod story;
mod theme_formats;
pub(crate) mod vml;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use kition_doc_doc::graphic::{Graphic, GraphicKind};
use kition_doc_doc::numbering::{AbstractNum, Level, LevelSuffix, Num};
use kition_doc_doc::para::NoteKind;
use kition_doc_doc::para::{OBJ, Wrap};
use kition_doc_doc::props::Rgb;
use kition_doc_doc::section::NumFormat;
use kition_doc_doc::styles::{Style, StyleKind, StyleSheet, TableStyleParts};
use kition_doc_doc::{Block, Blocks, Comment, Document, InlineObject, PartKind, Revision, RevisionKind, StoryRef};

use crate::names::Names;
use crate::package::{
    ContentTypes, EMBEDDED_PARTS, EmbeddedManifest, FONT_TABLE_PART, LATENT_STYLES, MAX_VBA_RELATED, PEOPLE_PART, Package, Rels, SECTION_KEPT,
    SETTINGS_KEPT, STYLES_KEPT, THEME_PART, VBA_PROJECT_PART, VBA_RELATED, rel_is, rels_part, rt,
};
use crate::units::{flag, int, on_off, tw, u32_of};
use crate::xml::El;
use crate::{DocxError, Flavor};
pub(crate) use props::PropCtx;
pub use repeated::check_repeated_body;
use story::StoryCtx;

/// Most parts (headers, notes, comments, text boxes) we create from one file.
const MAX_PARTS: usize = 50_000;
/// Most graphic work (items plus path segments, see `story::graphic_work`) built for one file's
/// charts and diagrams; later ones are left empty.
const MAX_GRAPHIC_WORK: usize = 2_000_000;

pub(crate) struct Reader<'p> {
    pkg: &'p Package,
    pub doc: Document,
    pub pc: PropCtx,
    /// The theme's fills, outlines and effects, which the styles of shapes name.
    formats: theme_formats::ThemeFormats,
    revs: HashMap<(u8, String, String), u32>,
    /// What styles and lists say of indents.
    indents: indents::Inherited,
    media_by_path: HashMap<String, String>,
    hf_by_path: HashMap<String, u32>,
    /// While a header or footer is read: the parts of those a section of it names, which are read
    /// after it, one after another.
    hf_named: Option<Vec<(String, u32)>>,
    pub footnotes: HashMap<i64, u32>,
    /// What stands among the footnotes and the endnotes beside those of the text, and the highest
    /// number there ([`Names::marks`]).
    note_marks: [Vec<(String, i64)>; 2],
    last_note: [i64; 2],
    pub endnotes: HashMap<i64, u32>,
    /// The note being read (kind, part id): its `w:footnoteRef` / `w:endnoteRef` mark is a
    /// reference to itself.
    current_note: Option<(NoteKind, u32)>,
    pub comment_map: HashMap<String, u32>,
    pub comments_ended: HashSet<u32>,
    pub bookmarks: HashMap<String, String>,
    /// Chart and diagram parts by path, parsed once.
    graphic_parts: HashMap<String, Option<Arc<El>>>,
    /// Charts and diagrams by (kind, part path, width bits, height bits), built once.
    graphics: HashMap<(GraphicKind, String, u32, u32, u32), Arc<Graphic>>,
    /// Graphic work left before charts and diagrams are left empty (see [`MAX_GRAPHIC_WORK`]).
    graphic_budget: usize,
    /// The main document part's name.
    main: String,
    /// The package's content types, read when first needed.
    content_types: Option<ContentTypes>,
    /// Parts kept for charts, diagrams and OLE objects (see `embed`), and the parts kept as the
    /// file had them because the writer does not write them ([`Reader::keep_unknown_parts`]).
    embedded: EmbeddedManifest,
    /// The last id given a content control or custom XML element kept around content.
    pub(crate) next_wrapper: u32,
    /// The addresses of the linked pictures read since they were last given to their drawing.
    links: Vec<kition_doc_doc::Wrapper>,
    /// The parts that could not be read: their relationship type and name, and why.
    unread: Vec<(&'static str, String, DocxError)>,
    /// Whether the document has marks of a comment its comments part does not have.
    pub(crate) lost_comments: bool,
    /// What was found nested too deep to be kept apart.
    pub(crate) flattened: crate::names::Flattened,
    /// The first limit that would leave content out of the document.
    content_limit: Option<String>,
}

/// The package path that internal relationship `id` points at, if it has type `kind` (an `rt`
/// constant): a hostile id can't make a chart of some other, possibly huge, part.
fn part_of(rels: &Rels, id: &str, kind: &str) -> Option<String> {
    rels.by_id(id).filter(|r| !r.external && rel_is(&r.kind, kind)).map(|r| r.target.clone())
}

/// What could not be read as the part `part`; an error that names its part already stays.
fn in_part(part: &str) -> impl Fn(DocxError) -> DocxError {
    move |e| match e {
        DocxError::Unreadable { .. } => e,
        e => DocxError::Unreadable { part: part.to_string(), why: e.to_string() },
    }
}

/// The parts written back as they were when they could not be read and the document does without
/// them ([`Reader::needs`]): a document without one has none, so there is none of the writer's in
/// its place. The others are written anew.
const KEPT_UNREAD: &[&str] = &[rt::STYLES, rt::NUMBERING, rt::FOOTNOTES, rt::ENDNOTES, rt::COMMENTS];

/// Read a `.docx` package. One with a part that cannot be read opens without it, unless the
/// document shows what it holds ([`DocxError::Unreadable`]); [`crate::read_noting`] names it.
pub fn read(bytes: &[u8]) -> Result<Document, DocxError> {
    crate::read_with_password(bytes, None)
}

/// [`crate::read_noting`] for bytes known not to be an encrypted package, with what the file calls
/// the things of the document.
pub(crate) fn read_named(bytes: &[u8]) -> Result<(Document, Vec<String>, Names), DocxError> {
    read_package(&Package::open(bytes)?)
}

/// [`read_named`] of a package that is open.
pub(crate) fn read_package(pkg: &Package) -> Result<(Document, Vec<String>, Names), DocxError> {
    let root_rels = pkg.rels("");
    let main = root_rels.by_type(rt::OFFICE_DOC).filter(|r| !r.external).map(|r| r.target.clone()).unwrap_or_else(|| "word/document.xml".to_string());
    let Some(root) = pkg.xml(&main)? else {
        return Err(DocxError::MissingPart(main));
    };
    if root.name != "w:document" {
        return Err(DocxError::NotWord(format!("root element is {}", root.name)));
    }
    // What the document's text refers to (its pictures, links, headers) is found through these.
    let main_rels = rels_part(&main);
    pkg.xml(&main_rels).map_err(in_part(&main_rels))?;
    let rels = pkg.rels(&main);
    let mut doc = Document::new();
    doc.body.clear();
    let mut r = Reader {
        pkg,
        doc,
        pc: PropCtx::default(),
        formats: theme_formats::ThemeFormats::default(),
        revs: HashMap::new(),
        indents: indents::Inherited::default(),
        media_by_path: HashMap::new(),
        hf_by_path: HashMap::new(),
        hf_named: None,
        footnotes: HashMap::new(),
        note_marks: Default::default(),
        last_note: [0; 2],
        endnotes: HashMap::new(),
        current_note: None,
        comment_map: HashMap::new(),
        comments_ended: HashSet::new(),
        bookmarks: HashMap::new(),
        graphic_parts: HashMap::new(),
        graphics: HashMap::new(),
        graphic_budget: MAX_GRAPHIC_WORK,
        main: main.clone(),
        content_types: None,
        embedded: EmbeddedManifest::default(),
        next_wrapper: 0,
        links: Vec::new(),
        unread: Vec::new(),
        lost_comments: false,
        flattened: Default::default(),
        content_limit: None,
    };
    r.pc.major_font = r.doc.major_font().to_owned();
    r.pc.minor_font = r.doc.minor_font().to_owned();
    let part = |t: &str| rels.by_type(t).filter(|x| !x.external).map(|x| x.target.clone());

    // Theme-language settings must be available before theme slots and styles are read.
    // Without a stated mode a document is laid out in the legacy mode (12).
    r.doc.settings.compat_mode = kition_doc_doc::LEGACY_COMPAT_MODE;
    if let Some(p) = part(rt::SETTINGS) {
        r.read_part(rt::SETTINGS, &p, Reader::read_settings);
    }
    if let Some(p) = part(rt::THEME) {
        r.read_part(rt::THEME, &p, Reader::read_theme);
    }
    // The theme colours the document's colours resolve against, to keep what a file cached
    // beside a theme colour only where the colour does not give it back.
    r.pc.palette = r.doc.palette();
    if let Some(p) = part(rt::STYLES) {
        r.read_part(rt::STYLES, &p, Reader::read_styles);
    } else {
        // Without a styles part the format's defaults apply: single line spacing and no space
        // after a paragraph (not our template's spacing).
        r.doc.styles.default_para.line_spacing = Some(kition_doc_doc::props::LineSpacing::Multiple(1.0));
        r.doc.styles.default_para.space_after = Some(0.0);
    }
    if let Some(p) = part(rt::NUMBERING) {
        r.read_part(rt::NUMBERING, &p, Reader::read_numbering);
    }
    // The comments' ids before every story that may hold their ranges (notes, headers, footers,
    // text boxes, the body): a range's markers name a comment by its id in the comments part.
    let comments = part(rt::COMMENTS);
    if let Some(p) = &comments {
        r.read_part(rt::COMMENTS, p, Reader::read_comment_ids);
        if let Some(why) = r.content_limit {
            return Err(DocxError::Limit(why));
        }
    }
    if let Some(body) = root.child("w:body") {
        r.indents.grids(body);
    }
    if let Some(p) = part(rt::FOOTNOTES) {
        r.read_part(rt::FOOTNOTES, &p, |r, p| r.read_notes(p, true));
    }
    if let Some(p) = part(rt::ENDNOTES) {
        r.read_part(rt::ENDNOTES, &p, |r, p| r.read_notes(p, false));
    }
    if let Some(p) = comments.as_ref().filter(|p| !r.unread.iter().any(|(_, part, _)| part == *p)) {
        let ext = CommentExtras { ex: part(rt::COMMENTS_EX), ids: part(rt::COMMENTS_IDS), extensible: part(rt::COMMENTS_EXTENSIBLE) };
        r.read_part(rt::COMMENTS, p, |r, p| r.read_comments(p, &ext));
    }
    // The people part (comment and revision authors' identities), verbatim while it is one; a
    // comment whose author it lists without an account is among the people.
    if let Some(p) = part(rt::PEOPLE)
        && let Some(b) = pkg.get(&p).filter(|b| crate::xml::parse(b).is_ok_and(|e| e.name == "w15:people"))
    {
        let accounts = crate::people_accounts(b);
        for c in r.doc.comments.values_mut() {
            c.in_people = accounts.get(&c.author) == Some(&false);
        }
        r.doc.passthrough.insert(PEOPLE_PART.into(), Arc::new(b.to_vec()));
    }

    if let Some(bg) = root.child("w:background").and_then(|b| b.attr("w:color")).and_then(Rgb::parse) {
        r.doc.settings.page_color = Some(bg.into());
    }
    // A background shape's gradient fill blends the page colour into a second one.
    if let Some(fill) = root.child("w:background").and_then(|b| b.child("v:background")).and_then(|b| b.child("v:fill"))
        && fill.attr("type") == Some("gradient")
        && fill.attr("on").is_none_or(|on| !matches!(on, "f" | "false"))
    {
        let percent = |v: &str| v.trim().trim_end_matches('%').trim().parse::<f32>().ok();
        r.doc.settings.page_gradient = Some(kition_doc_doc::PageGradient {
            color2: fill.attr("color2").unwrap_or("white").to_string(),
            angle: fill.attr("angle").and_then(|a| a.trim().parse().ok()).filter(|a: &f32| a.is_finite()).unwrap_or(0.0),
            focus: fill.attr("focus").and_then(percent).filter(|f| f.is_finite()).unwrap_or(0.0),
        });
    }
    if let Some(body) = root.child("w:body") {
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        r.read_blocks(&mut sc, body, &rels, &mut blocks, 0);
        r.flush_pending(&mut sc, &mut blocks);
        toc_field_to_heading(&mut blocks, &r.doc.styles);
        r.doc.body = blocks;
        if let Some(s) = body.child("w:sectPr") {
            r.doc.last_section = r.read_section(s, &rels);
            if let Some(kept) = crate::marks::section(s).and_then(|kept| crate::marks::markup(&kept)) {
                r.doc.passthrough.insert(SECTION_KEPT.into(), Arc::new(kept.into_bytes()));
            }
        }
    }

    if let Some(why) = r.content_limit {
        return Err(DocxError::Limit(why));
    }

    let core = root_rels.by_type(rt::CORE).map(|x| x.target.clone()).unwrap_or_else(|| "docProps/core.xml".into());
    r.read_part(rt::CORE, &core, Reader::read_core);
    if let Some(c) = root_rels.by_type(rt::CUSTOM) {
        r.read_part(rt::CUSTOM, &c.target, |r, p| {
            if let Some(x) = r.xml(p)? {
                r.doc.set_custom_props(crate::custom::read(&x));
            }
            Ok(())
        });
    }
    // The font table, verbatim; one that embeds fonts is kept with them, below
    // ([`Reader::keep_unknown_parts`]).
    if let Some(f) = part(rt::FONT_TABLE)
        && let Some(b) = pkg.get(&f).filter(|b| !b.is_empty() && !crate::font_table::embeds_fonts(b))
    {
        r.doc.settings.font_charsets = Some(crate::font_table::read(b));
        r.doc.passthrough.insert(FONT_TABLE_PART.into(), Arc::new(b.to_vec()));
        r.doc.settings.font_panoses = crate::font_panoses(&r.doc);
    }
    // A macro project and every part it relates to (VBA data, signatures…) ride along as opaque
    // bytes, never parsed or run, so a .docm/.dotm saved again carries exactly what the file had.
    // Only the relationships and content types are read.
    if let Some(v) = part(rt::VBA_PROJECT)
        && let Some(b) = pkg.get(&v).filter(|b| !b.is_empty())
    {
        r.doc.passthrough.insert(VBA_PROJECT_PART.into(), Arc::new(b.to_vec()));
        r.read_vba_related(&v);
    }
    // Kition's own part: who comments mention and what threads suggest (each kept while the
    // comment's text still says it). A document id an older file holds there is not read: a file
    // carries no Kition identity (document-data A1).
    let own = crate::doc_id::find_own(pkg, &rels);
    if let Some((_, bytes)) = &own {
        let by_para: HashMap<String, u32> =
            r.doc.comments.iter().filter(|(_, c)| !c.para_id.is_empty()).map(|(id, c)| (c.para_id.clone(), *id)).collect();
        for (para_id, mentions, suggest) in crate::doc_id::read_comments(bytes) {
            let Some(id) = by_para.get(&para_id).copied() else { continue };
            let body = r.doc.comments.get(&id).map(|c| r.doc.plain_text(StoryRef::Part(c.part))).unwrap_or_default();
            let root = r.doc.comments.get(&id).is_some_and(|c| c.parent.is_none());
            if let Some(c) = r.doc.comments.get_mut(&id) {
                c.mentions = mentions.into_iter().filter(|m| m.fits(&body)).collect();
                c.mentions.sort_by_key(|m| m.start);
                c.suggest = suggest.filter(|_| root);
            }
        }
    }
    // A document without what it shows does not open: a save would lose it.
    if let Some((_, part, why)) = r.unread.iter().find(|(kind, ..)| r.needs(kind)) {
        return Err(in_part(part)(why.clone()));
    }
    // Every other part the package or the document relates to, as the file had it.
    let skip: Vec<String> = own.into_iter().map(|(part, _)| part).collect();
    r.keep_unknown_parts(&root_rels, &rels, &skip);
    let by_part = |numbers: &HashMap<i64, u32>| numbers.iter().map(|(number, part)| (*part, *number)).collect();
    let names = Names {
        flavor: ContentTypes::read(pkg).of(&main).and_then(Flavor::of_content_type).unwrap_or_default(),
        stories: r.hf_by_path.iter().map(|(path, part)| (*part, path.clone())).collect(),
        notes: [by_part(&r.footnotes), by_part(&r.endnotes)],
        marks: std::mem::take(&mut r.note_marks),
        last_note: r.last_note,
        comments: r.comment_map.iter().map(|(number, id)| (*id, number.clone())).collect(),
        normal: r.pc.alias.iter().find(|(_, is)| *is == "Normal").map(|(id, _)| id.clone()),
        mentions: skip.into_iter().next(),
        flattened: r.flattened,
        ..Names::default()
    };
    if !r.embedded.parts.is_empty() {
        let manifest = r.embedded.to_bytes();
        r.doc.passthrough.insert(EMBEDDED_PARTS.into(), Arc::new(manifest));
    }
    let unread = r.not_in_the_document();
    let mut doc = r.doc;
    fold_reply_ranges(&mut doc);
    // Notes nothing refers to are never shown, and a save would not write them.
    doc.prune_notes();
    doc.ensure_nonempty();
    crate::sources::read(&mut doc);
    crate::watermark::take(&mut doc);
    plain_stacking(&mut doc);
    let names = Names {
        paragraphs: crate::names::all_para_ids(&doc),
        lists: doc.numbering.nums.iter().map(|list| (list.id, list.id)).collect(),
        definitions: doc.numbering.abstracts.iter().map(|one| (one.id, one.id)).collect(),
        ..names
    };
    Ok((doc, unread, names))
}

/// A reply whose range is its thread's (its start beside the start of the comment that opens the
/// thread, its end beside that comment's end, with only comment markers between) has no range of
/// its own in the document: its markers are taken out, and a save writes them again beside its
/// thread's. A reply's range anywhere else is its own and stays.
fn fold_reply_ranges(doc: &mut Document) {
    use kition_doc_doc::para::OBJ;
    let root_of = |doc: &Document, id: u32| {
        let mut at = id;
        for _ in 0..64 {
            match doc.comments.get(&at).and_then(|c| c.parent) {
                Some(parent) if parent != at && doc.comments.contains_key(&parent) => at = parent,
                _ => break,
            }
        }
        at
    };
    let replies: HashMap<u32, u32> = doc.comments.keys().map(|id| (*id, root_of(doc, *id))).filter(|(id, root)| id != root).collect();
    if replies.is_empty() {
        return;
    }
    // Where each comment's markers are: (story, paragraph, byte offset), for comments with one of each.
    type At = (StoryRef, kition_doc_doc::Path, usize);
    let mut starts: HashMap<u32, Vec<At>> = HashMap::new();
    let mut ends: HashMap<u32, Vec<At>> = HashMap::new();
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body)
        .chain(doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)))
        .collect();
    for story in &stories {
        for path in doc.para_paths(*story) {
            let Some(p) = doc.para(*story, &path) else { continue };
            for off in p.object_offsets() {
                match p.object_at(off) {
                    Some(InlineObject::CommentStart { id }) => starts.entry(*id).or_default().push((*story, path.clone(), off)),
                    Some(InlineObject::CommentEnd { id }) => ends.entry(*id).or_default().push((*story, path.clone(), off)),
                    _ => {}
                }
            }
        }
    }
    let one = |m: &HashMap<u32, Vec<At>>, id: u32| m.get(&id).filter(|v| v.len() == 1).and_then(|v| v.first().cloned());
    // Only comment markers between two places of one paragraph.
    let beside = |doc: &Document, a: &At, b: &At| {
        if a.0 != b.0 || a.1 != b.1 {
            return false;
        }
        let Some(p) = doc.para(a.0, &a.1) else { return false };
        let (from, to) = if a.2 <= b.2 { (a.2, b.2) } else { (b.2, a.2) };
        p.text.get(from..to).is_some_and(|between| {
            between
                .char_indices()
                .all(|(i, c)| c == OBJ && matches!(p.object_at(from + i), Some(InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. })))
        })
    };
    let mut fold: Vec<At> = Vec::new();
    for (reply, root) in &replies {
        let (Some(rs), Some(re), Some(s), Some(e)) = (one(&starts, *root), one(&ends, *root), one(&starts, *reply), one(&ends, *reply)) else {
            continue;
        };
        if beside(doc, &rs, &s) && beside(doc, &re, &e) {
            fold.push(s);
            fold.push(e);
        }
    }
    // Last first, so the offsets still before them stay right.
    fold.sort_by(|a, b| b.cmp(a));
    for (story, path, off) in fold {
        if let Ok(p) = doc.para_mut(story, &path) {
            let _ = p.delete(off, off + OBJ.len_utf8());
        }
    }
}

/// Floating objects stacked in document order (as most files have them, and as a save writes
/// objects without a place of their own) need no place of their own: their `z` is cleared, so
/// only a stack that differs from document order is kept as such. In such a stack, the objects at
/// the places a save gives those without one ([`crate::write::STACK_BASE`] and their number in
/// document order), all below the others, have none either.
fn plain_stacking(doc: &mut Document) {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    let paths: Vec<(StoryRef, kition_doc_doc::Path)> = stories.iter().flat_map(|s| doc.para_paths(*s).into_iter().map(move |p| (*s, p))).collect();
    let mut zs: Vec<Option<i64>> = Vec::new();
    for (story, path) in &paths {
        if let Some(para) = doc.para(*story, path) {
            zs.extend(para.objects.iter().filter_map(|o| o.frame()).filter(|(_, _, f)| f.wrap != Wrap::Inline).map(|(_, _, f)| f.z));
        }
    }
    let in_order = zs.iter().all(Option::is_some) && zs.windows(2).all(|w| w[0] < w[1]);
    let next = |i: usize| i64::from(crate::write::STACK_BASE) + i as i64 + 1;
    let plain: Vec<bool> = zs.iter().enumerate().map(|(i, z)| in_order || *z == Some(next(i))).collect();
    let last = zs.iter().zip(&plain).filter(|(_, plain)| **plain).filter_map(|(z, _)| *z).max();
    if last.is_none() || zs.iter().zip(&plain).any(|(z, plain)| !plain && *z <= last) {
        return;
    }
    let mut at = 0;
    for (story, path) in &paths {
        if let Ok(para) = doc.para_mut(*story, path) {
            for o in &mut para.objects {
                let floats = o.frame().is_some_and(|(_, _, f)| f.wrap != Wrap::Inline);
                if (in_order || (floats && plain.get(at) == Some(&true)))
                    && let Some(f) = o.float_mut()
                {
                    f.z = None;
                }
                at += usize::from(floats);
            }
        }
    }
}

/// The colour map a settings part's `w:clrSchemeMapping` gives (which scheme colour `w:bg1`, `w:t1`…
/// stand for); what it does not name keeps the default. The element itself stays in the kept
/// settings XML, written back as it was.
fn color_map(el: &El) -> kition_doc_doc::ColorMap {
    use kition_kdm::color::SchemeSlot;
    // WordprocessingML names the scheme's colours as the shared slots are named (`dark1`, `accent1`,
    // `followedHyperlink`).
    let slot = |v: &str| SchemeSlot::parse(v).filter(|s| SchemeSlot::SCHEME.contains(s));
    let mut map = kition_doc_doc::ColorMap::default();
    for (attr, entry) in [
        ("w:bg1", &mut map.background1),
        ("w:t1", &mut map.text1),
        ("w:bg2", &mut map.background2),
        ("w:t2", &mut map.text2),
        ("w:accent1", &mut map.accent1),
        ("w:accent2", &mut map.accent2),
        ("w:accent3", &mut map.accent3),
        ("w:accent4", &mut map.accent4),
        ("w:accent5", &mut map.accent5),
        ("w:accent6", &mut map.accent6),
        ("w:hyperlink", &mut map.hyperlink),
        ("w:followedHyperlink", &mut map.followed_hyperlink),
    ] {
        if let Some(to) = el.attr(attr).and_then(slot) {
            *entry = to;
        }
    }
    map
}

/// The colours of a scheme (`a:clrScheme`), set on `theme` (a slot it doesn't give stays as it was).
fn apply_colors(cs: &El, theme: &mut kition_doc_doc::Theme) {
    use kition_kdm::color::SchemeSlot;
    for slot in SchemeSlot::SCHEME {
        let Some(c) = cs.child(&format!("a:{}", kition_office_core::drawingml::scheme_slot_ooxml(slot))) else { continue };
        if let Some(rgb) = c.child("a:srgbClr").and_then(|x| x.attr("val")).and_then(Rgb::parse) {
            theme.colors.set(slot, kition_kdm::color::Color::rgb(rgb.into()));
        } else if let Some(sys) = c.child("a:sysClr")
            && let Some(last) = sys.attr("lastClr").and_then(Rgb::parse)
        {
            theme.colors.set(slot, kition_kdm::color::Color::system(sys.attr("val").unwrap_or("windowText"), last.into()));
        }
    }
}

/// The theme colours a chart is drawn with: the document's, or those of its own theme (`part`, its
/// `a:themeOverride`: a chart pasted with the formatting of where it was made).
fn chart_colors(doc: &Document, part: Option<&[u8]>) -> Vec<Rgb> {
    let own = part.and_then(|b| crate::xml::parse(b).ok()).filter(|t| t.name == "a:themeOverride");
    let Some(scheme) = own.as_ref().and_then(|t| t.child("a:clrScheme")) else { return doc.theme_colors() };
    let mut theme = doc.theme.clone();
    apply_colors(scheme, &mut theme);
    kition_doc_doc::theme_colors(&theme)
}

/// What a theme part (`a:theme`) says the document's theme is: its name, colour scheme (a system
/// colour as the value it had, kept as a system colour too) and major and minor Latin fonts, set
/// on `theme` (what it doesn't say stays as it was).
pub(crate) fn apply_theme(t: &El, theme: &mut kition_doc_doc::Theme) {
    if let Some(n) = t.attr("name").filter(|n| !n.is_empty()) {
        theme.name = n.to_string();
    }
    let Some(el) = t.child("a:themeElements") else { return };
    if let Some(cs) = el.child("a:clrScheme") {
        apply_colors(cs, theme);
    }
    if let Some(fs) = el.child("a:fontScheme") {
        let face =
            |n: &str| fs.child(n).and_then(|f| f.child("a:latin")).and_then(|l| l.attr("typeface")).filter(|t| !t.is_empty()).map(str::to_string);
        if let Some(f) = face("a:majorFont") {
            theme.fonts.major.latin = f;
        }
        if let Some(f) = face("a:minorFont") {
            theme.fonts.minor.latin = f;
        }
    }
}

/// Word starts a TOC field in the first entry; the engine keeps it at the end of the TOC heading
/// (the paragraph holding the field marks where the TOC is). Move it there when one precedes it.
/// Only from an entry the writer knows as one: it spans the field over those.
fn toc_field_to_heading(body: &mut Blocks, styles: &StyleSheet) {
    for i in 1..body.len() {
        let heading = body[i - 1].as_para().filter(|p| p.props.style.as_deref().is_some_and(|st| styles.is_toc_heading(st)));
        let has_toc = |o: &InlineObject| matches!(o, InlineObject::Field { instr, .. } if is_toc(instr));
        if heading.is_none_or(|h| h.objects.iter().any(has_toc)) {
            continue;
        }
        let entry = body[i].as_para().filter(|p| p.props.style.as_deref().is_some_and(|st| styles.is_toc_entry(st)));
        let Some((field, props)) = entry.and_then(|p| match p.object_at(0) {
            Some(f @ InlineObject::Field { result, .. }) if result.is_empty() && has_toc(f) => Some((f.clone(), p.props_of_char(0).clone())),
            _ => None,
        }) else {
            continue;
        };
        if let Some(Block::Para(p)) = body.get_mut(i).map(Arc::make_mut) {
            let _ = p.delete(0, OBJ.len_utf8());
        }
        if let Some(Block::Para(h)) = body.get_mut(i - 1).map(Arc::make_mut) {
            let end = h.len();
            let _ = h.insert_object(end, field, &props);
        }
    }
}

fn is_toc(instr: &str) -> bool {
    instr.trim_start().get(..3).is_some_and(|k| k.eq_ignore_ascii_case("TOC"))
}

/// Built-in style names Word stores in lower case, and how the UI shows them.
pub(crate) const LOWER_NAMES: &[(&str, &str)] = &[
    ("caption", "Caption"),
    ("header", "Header"),
    ("footer", "Footer"),
    ("footnote text", "Footnote Text"),
    ("footnote reference", "Footnote Reference"),
    ("endnote text", "Endnote Text"),
    ("endnote reference", "Endnote Reference"),
    ("annotation text", "Annotation Text"),
    ("annotation reference", "Annotation Reference"),
    ("annotation subject", "Annotation Subject"),
    ("table of figures", "Table of Figures"),
    ("normal indent", "Normal Indent"),
    ("line number", "Line Number"),
    ("page number", "Page Number"),
    ("index heading", "Index Heading"),
    ("envelope address", "Envelope Address"),
    ("envelope return", "Envelope Return"),
    ("toa heading", "TOA Heading"),
    ("table of authorities", "Table of Authorities"),
];

/// File style name → display name.
pub(crate) fn ui_style_name(n: &str) -> String {
    if let Some((_, ui)) = LOWER_NAMES.iter().find(|(f, _)| *f == n) {
        return (*ui).to_string();
    }
    for (pre, ui) in [("heading ", "Heading "), ("toc ", "TOC "), ("index ", "Index ")] {
        if let Some(d) = n.strip_prefix(pre)
            && d.len() == 1
            && d.chars().all(|c| c.is_ascii_digit())
        {
            return format!("{ui}{d}");
        }
    }
    n.to_string()
}

impl Reader<'_> {
    /// Keep the parts the VBA project at `project` relates to, with their relationship types and
    /// content types (see [`VBA_RELATED`]). Parts outside `word/`, relationship parts, the project
    /// itself and missing targets are skipped (logged); at most [`MAX_VBA_RELATED`] are kept.
    fn read_vba_related(&mut self, project: &str) {
        let pkg = self.pkg;
        let types = self.content_types.get_or_insert_with(|| ContentTypes::read(pkg));
        let mut manifest = String::new();
        let mut kept = 0usize;
        for rel in self.pkg.rels(project).list.iter().filter(|r| !r.external) {
            // Part names compare case-insensitively (OPC): `/WORD/x` names the part the writer
            // stores as `word/x`.
            let target = rel.target.as_str();
            let path = match (target.get(..5), target.get(5..)) {
                (Some(dir), Some(rest)) if dir.eq_ignore_ascii_case("word/") => format!("word/{rest}"),
                _ => target.to_string(),
            };
            let path = path.as_str();
            let ct = types.of(path).unwrap_or("application/octet-stream");
            let usable = path.strip_prefix("word/").is_some_and(|t| !t.is_empty())
                && !path.to_ascii_lowercase().ends_with(".rels")
                && !path.eq_ignore_ascii_case(project)
                && !path.eq_ignore_ascii_case(VBA_PROJECT_PART)
                && ![rel.kind.as_str(), path, ct].iter().any(|f| f.is_empty() || f.contains(['\t', '\r', '\n']));
            if !usable {
                log::warn!("docx: not carrying VBA-related part {path:?}");
                continue;
            }
            let Some(bytes) = self.pkg.get(path) else {
                log::warn!("docx: VBA-related part {path} is missing; keeping the project without it");
                continue;
            };
            if kept >= MAX_VBA_RELATED {
                log::warn!("docx: more than {MAX_VBA_RELATED} VBA-related parts; the rest are dropped");
                break;
            }
            kept += 1;
            manifest.push_str(&format!("{}\t{path}\t{ct}\n", rel.kind));
            self.doc.passthrough.entry(path.to_string()).or_insert_with(|| Arc::new(bytes.to_vec()));
        }
        if !manifest.is_empty() {
            self.doc.passthrough.insert(VBA_RELATED.into(), Arc::new(manifest.into_bytes()));
        }
    }

    fn xml(&self, path: &str) -> Result<Option<El>, DocxError> {
        self.pkg.xml(path)
    }

    /// The part `path` of relationship type `kind`, parsed, for a part read together with it: one
    /// that cannot be read is in [`Reader::unread`].
    fn xml_beside(&mut self, kind: &'static str, path: &str) -> Option<El> {
        match self.xml(path) {
            Ok(x) => x,
            Err(e) => {
                log::warn!("docx: unreadable part {path}: {e}");
                self.unread.push((kind, path.to_string(), e));
                None
            }
        }
    }

    /// Reads the part `path` of relationship type `kind`; one that cannot be read is in
    /// [`Reader::unread`].
    fn read_part(&mut self, kind: &'static str, path: &str, read: impl FnOnce(&mut Self, &str) -> Result<(), DocxError>) {
        if let Err(e) = read(self, path) {
            log::warn!("docx: unreadable part {path}: {e}");
            self.unread.push((kind, path.to_string(), e));
        }
    }

    /// The parts of the file that could not be read and that the document does not carry either
    /// (one of [`KEPT_UNREAD`] is written back as it was), by name.
    fn not_in_the_document(&self) -> Vec<String> {
        let unread = self.unread.iter().map(|(_, part, _)| part.as_str()).filter(|part| !self.doc.passthrough.contains_key(*part));
        let mut names: Vec<String> = Vec::new();
        for name in self.pkg.damaged().chain(self.pkg.malformed_records()).chain(unread) {
            let name = name.trim_start_matches('/');
            if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                names.push(name.to_string());
            }
        }
        names
    }

    /// Whether the document read shows what a part of relationship type `kind` holds.
    fn needs(&self, kind: &str) -> bool {
        let doc = &self.doc;
        let paras = || {
            let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().copied().map(StoryRef::Part));
            stories.flat_map(|s| doc.para_paths(s).into_iter().filter_map(move |p| doc.para(s, &p)))
        };
        let missing = |note: NoteKind| {
            paras().any(|p| {
                p.objects.iter().any(|o| matches!(o, InlineObject::NoteRef { kind, id, .. } if *kind == note && !doc.parts.contains_key(id)))
            })
        };
        match kind {
            rt::STYLES => crate::write::names_a_style(doc),
            // A list of its own, or of its style.
            rt::NUMBERING => paras().any(|p| doc.styles.resolve_para(&p.props).numbering.is_some()),
            rt::FOOTNOTES => missing(NoteKind::Footnote),
            rt::ENDNOTES => missing(NoteKind::Endnote),
            rt::COMMENTS => self.lost_comments,
            // One is read when a section names it.
            rt::HEADER | rt::FOOTER => true,
            // The settings, the theme, the properties and what a part beside the comments says of
            // them (which are replies, which are resolved): the document shows its text without.
            _ => false,
        }
    }

    pub fn revision(&mut self, kind: RevisionKind, e: &El) -> u32 {
        let author = e.attr("w:author").unwrap_or("").chars().take(256).collect::<String>();
        let date = e.attr("w:date").unwrap_or("").chars().take(64).collect::<String>();
        let k = match kind {
            RevisionKind::Insert => 0,
            RevisionKind::Delete => 1,
            RevisionKind::Format => 2,
        };
        let key = (k, author.clone(), date.clone());
        if let Some(i) = self.revs.get(&key) {
            return *i;
        }
        let i = self.doc.revisions.len() as u32;
        self.doc.revisions.push(Revision { kind, author, date });
        self.revs.insert(key, i);
        i
    }

    /// Media key for an image relationship (loads the bytes once).
    pub fn media_for(&mut self, rels: &Rels, id: &str) -> Option<String> {
        let rel = rels.by_id(id)?;
        if rel.external {
            return None;
        }
        if let Some(k) = self.media_by_path.get(&rel.target) {
            return Some(k.clone());
        }
        let bytes = self.pkg.get(&rel.target)?;
        let base: String =
            rel.target.rsplit('/').next().unwrap_or("image").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
        let base = if base.is_empty() || base.starts_with('.') { format!("image{base}") } else { base };
        let mut key = base.clone();
        let mut n = 1;
        while self.doc.media.contains_key(&key) {
            n += 1;
            key = match base.rsplit_once('.') {
                Some((stem, ext)) => format!("{stem}_{n}.{ext}"),
                None => format!("{base}_{n}"),
            };
        }
        self.doc.media.insert(key.clone(), Arc::new(bytes.to_vec()));
        self.media_by_path.insert(rel.target.clone(), key.clone());
        Some(key)
    }

    /// The media name of a picture whose image the package lacks: `name`, told apart from the
    /// images it holds.
    pub fn missing_media(&self, name: &str) -> String {
        let mut name = if name.is_empty() { "image".to_owned() } else { name.to_owned() };
        while self.doc.media.contains_key(&name) || self.pkg.get(&format!("word/media/{name}")).is_some() {
            name.insert_str(0, "missing-");
        }
        name
    }

    /// A chart or diagram part, parsed once however often it's referenced (`None` when unreadable).
    fn graphic_part(&mut self, path: &str) -> Option<Arc<El>> {
        if let Some(p) = self.graphic_parts.get(path) {
            return p.clone();
        }
        let p = self.xml(path).ok().flatten().map(Arc::new);
        self.graphic_parts.insert(path.to_string(), p.clone());
        p
    }

    fn limit(&mut self, what: &str, max: usize, unit: &str) {
        self.content_limit.get_or_insert_with(|| format!("{what} has more than {max} {unit}"));
    }

    fn parts_full(&mut self, kind: &str) -> bool {
        if self.doc.parts.len() < MAX_PARTS {
            return false;
        }
        self.content_limit.get_or_insert_with(|| format!("cannot read another {kind}. The document already has {MAX_PARTS} parts"));
        true
    }

    pub fn load_header_footer(&mut self, path: &str, footer: bool) -> Option<u32> {
        if let Some(id) = self.hf_by_path.get(path) {
            return Some(*id);
        }
        if self.parts_full(if footer { "footer" } else { "header" }) {
            return None;
        }
        // Reserve the id first: a (malformed) header can name itself.
        let kind = if footer { PartKind::Footer } else { PartKind::Header };
        let id = self.doc.add_part(kind, Blocks::new());
        self.hf_by_path.insert(path.to_string(), id);
        // So can one name another, that one the next, and so on: none is read inside another.
        if let Some(named) = &mut self.hf_named {
            named.push((path.to_string(), id));
            return Some(id);
        }
        self.hf_named = Some(Vec::new());
        self.read_header_footer(path, id);
        while let Some((path, id)) = self.hf_named.as_mut().and_then(Vec::pop) {
            self.read_header_footer(&path, id);
        }
        self.hf_named = None;
        Some(id)
    }

    /// Reads the content of the header or footer `id` from the part `path`.
    fn read_header_footer(&mut self, path: &str, id: u32) {
        let root = match self.xml(path) {
            Ok(Some(r)) => r,
            Ok(None) => return,
            Err(e) => {
                let footer = self.doc.parts.get(&id).is_some_and(|part| part.kind == PartKind::Footer);
                self.unread.push((if footer { rt::FOOTER } else { rt::HEADER }, path.to_string(), e));
                return;
            }
        };
        let rels = self.pkg.rels(path);
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        self.read_blocks(&mut sc, &root, &rels, &mut blocks, 0);
        self.flush_pending(&mut sc, &mut blocks);
        if let Some(p) = self.doc.parts.get_mut(&id)
            && !blocks.is_empty()
        {
            p.blocks = blocks;
        }
    }

    fn read_theme(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(t) = self.xml(path)? else { return Ok(()) };
        apply_theme(&t, &mut self.doc.theme);
        self.pc.major_font = self.doc.major_font().to_owned();
        self.pc.minor_font = self.doc.minor_font().to_owned();
        self.formats = theme_formats::ThemeFormats::read(&t);
        self.pc.theme_fonts = crate::theme_fonts::read(&t, self.doc.settings.theme_font_lang.as_ref());
        // The part itself, to write back while the theme is unchanged (not when it relates to
        // other parts, which would not travel with it, nor when it is the one written from the
        // settings anyway).
        if t.name == "a:theme"
            && self.pkg.rels(path).list.is_empty()
            && let Some(b) = self.pkg.get(path).filter(|b| !b.is_empty() && **b != crate::write::generated_theme(&self.doc.theme))
        {
            self.doc.passthrough.insert(THEME_PART.into(), Arc::new(b.to_vec()));
        }
        Ok(())
    }

    fn read_styles(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        // The default paragraph style must be called `Normal` in our model.
        let has_normal = root.children("w:style").any(|s| s.attr("w:styleId") == Some("Normal"));
        if !has_normal
            && let Some(def) = root
                .children("w:style")
                .find(|s| s.attr("w:type") == Some("paragraph") && s.attr("w:default").is_some_and(|v| v == "1" || v == "true"))
            && let Some(id) = def.attr("w:styleId")
        {
            self.pc.alias.insert(id.to_string(), "Normal".into());
        }
        let mut sheet = StyleSheet::empty();
        if let Some(ls) = root.child("w:latentStyles").and_then(embed::standalone_xml) {
            self.doc.passthrough.insert(LATENT_STYLES.into(), Arc::new(ls.into_bytes()));
        }
        if let Some(dd) = root.child("w:docDefaults") {
            if let Some(r) = dd.child("w:rPrDefault").and_then(|d| d.child("w:rPr")) {
                sheet.default_chr = self.pc.rpr(r);
            }
            if let Some(p) = dd.child("w:pPrDefault").and_then(|d| d.child("w:pPr")) {
                sheet.default_para = self.pc.ppr(p).0;
            }
        }
        if sheet.default_chr.size.is_none() {
            sheet.default_chr.size = Some(10.0);
        }
        let defaults = root.child("w:docDefaults").and_then(|d| d.child("w:pPrDefault")).and_then(|d| d.child("w:pPr"));
        let defaults = defaults.map(|p| indents::Indents::of(p, &sheet.default_para)).unwrap_or_default();
        let mut given: HashMap<String, indents::Indents> = HashMap::new();
        // The styles as the file has them, by their place in the sheet.
        let mut as_found: Vec<(usize, El)> = Vec::new();
        for s in root.children("w:style").take(10_000) {
            let Some(raw_id) = s.attr("w:styleId").filter(|i| !i.is_empty()) else { continue };
            let id = self.pc.style_id(raw_id);
            if sheet.get(&id).is_some() {
                continue;
            }
            let kind = match s.attr("w:type").unwrap_or("paragraph") {
                "character" => StyleKind::Character,
                "table" => StyleKind::Table,
                "numbering" => StyleKind::Numbering,
                _ => StyleKind::Paragraph,
            };
            let name = s.child_val("w:name").map(ui_style_name).unwrap_or_else(|| id.clone());
            let r = |n: &str| s.child_val(n).filter(|v| !v.is_empty()).map(|v| self.pc.style_id(v));
            let mut st = Style {
                id: id.clone(),
                name,
                kind,
                based_on: r("w:basedOn").filter(|b| *b != id),
                next: r("w:next"),
                linked: r("w:link"),
                priority: s.child_val("w:uiPriority").and_then(u32_of),
                quick: flag(s, "w:qFormat").unwrap_or(false),
                hidden: flag(s, "w:semiHidden").unwrap_or(false) || flag(s, "w:hidden").unwrap_or(false),
                builtin: !s.attr("w:customStyle").is_some_and(|v| v == "1" || v == "true"),
                ..Default::default()
            };
            if let Some(p) = s.child("w:pPr") {
                st.para = self.pc.ppr(p).0;
                given.insert(id.clone(), indents::Indents::of(p, &st.para));
            }
            if let Some(rp) = s.child("w:rPr") {
                st.chr = self.pc.rpr(rp);
            }
            if kind == StyleKind::Table {
                let parts = self.table_style_parts(s, &mut st);
                st.table = (parts != TableStyleParts::default()).then_some(parts);
            }
            // The style as the file has it, naming styles by the ids they read as (the default
            // paragraph style is `Normal`).
            let mut own = s.clone();
            for (_, v) in own.attrs.iter_mut().filter(|(k, _)| k == "w:styleId") {
                *v = id.clone();
            }
            for c in own.kids.iter_mut() {
                if let crate::xml::Node::El(c) = c
                    && matches!(c.name.as_str(), "w:basedOn" | "w:next" | "w:link")
                {
                    for (k, v) in c.attrs.iter_mut() {
                        if k == "w:val" && !v.is_empty() {
                            *v = self.pc.style_id(v);
                        }
                    }
                }
            }
            as_found.push((sheet.styles.len(), own));
            sheet.styles.push(st);
        }
        // Indents in characters, once the styles' font sizes are known.
        self.indents.styles(&mut sheet, defaults, &given);
        let mut kept: Vec<(u64, String)> = Vec::new();
        let mut kept_bytes = 0usize;
        for (at, own) in as_found {
            let Some(st) = sheet.styles.get(at) else { continue };
            let ours = crate::write::style_markup(st, self.doc.palette());
            // Only what says more than the writer would (a file Kition Doc wrote keeps nothing).
            let same = crate::xml::parse(format!("<x {}>{ours}</x>", crate::xml::declarations()).as_bytes())
                .ok()
                .and_then(|x| x.els().next().map(El::to_xml))
                .is_some_and(|x| x == own.to_xml());
            if !same
                && let Some(xml) = embed::standalone_xml(&own)
                && kept_bytes + xml.len() <= crate::package::MAX_KEPT_RECORDS / 2
            {
                kept_bytes += xml.len();
                kept.push((crate::package::digest(&ours), xml));
            }
        }
        if !kept.is_empty() {
            self.doc.passthrough.insert(STYLES_KEPT.into(), Arc::new(crate::package::kept_records_to_bytes(&kept)));
        }
        self.doc.styles = sheet;
        Ok(())
    }

    /// A table style's table-level formatting and conditional formats. The `wholeTable` region
    /// applies to every cell, so its paragraph and run properties go to the style's own (`st`).
    fn table_style_parts(&self, s: &El, st: &mut Style) -> TableStyleParts {
        let mut t = TableStyleParts::default();
        if let Some(tp) = s.child("w:tblPr") {
            if let Some(b) = tp.child("w:tblBorders") {
                t.borders = Some(self.pc.borders(b));
            }
            if let Some(shd) = tp.child("w:shd") {
                let (fill, kept) = self.pc.shading(shd);
                t.fill = fill;
                if let Some(k) = kept {
                    t.fills_kept.insert("fill".into(), k);
                }
            }
            t.cell_insets = tp.child("w:tblCellMar").map(props::margins);
            t.band_size = tp.child_val("w:tblStyleRowBandSize").and_then(u32_of).filter(|n| *n > 0).map(|n| n.min(1000));
        }
        for c in s.children("w:tblStylePr").take(64) {
            let (fill, fill_kept) = c.child("w:tcPr").and_then(|p| p.child("w:shd")).map_or((None, None), |shd| self.pc.shading(shd));
            let field = match c.attr("w:type") {
                Some("wholeTable") if fill.is_some() => Some("fill"),
                Some("firstRow") => Some("headerFill"),
                Some("band1Horz") => Some("bandFill"),
                Some("firstCol") => Some("firstColFill"),
                Some("lastCol") => Some("lastColFill"),
                Some("lastRow") => Some("totalFill"),
                Some("band1Vert") => Some("colBandFill"),
                _ => None,
            };
            if let Some(field) = field {
                match fill_kept {
                    Some(k) => t.fills_kept.insert(field.into(), k),
                    None => t.fills_kept.remove(field),
                };
            }
            let cell_borders = c.child("w:tcPr").and_then(|p| p.child("w:tcBorders")).map(|b| self.pc.borders(b));
            let chr = c.child("w:rPr").map(|r| self.pc.rpr(r)).unwrap_or_default();
            match c.attr("w:type") {
                Some("wholeTable") => {
                    if let Some(p) = c.child("w:pPr") {
                        st.para.overlay(&self.pc.ppr(p).0);
                    }
                    st.chr.overlay(&chr);
                    if fill.is_some() {
                        t.fill = fill;
                    }
                    if let Some(b) = c.child("w:tblPr").and_then(|p| p.child("w:tblBorders")) {
                        t.borders = Some(self.pc.borders(b));
                    }
                }
                Some("firstRow") => {
                    t.header_fill = fill;
                    t.header_chr = chr;
                    t.header_borders = cell_borders;
                }
                Some("band1Horz") => {
                    t.band_fill = fill;
                    t.band_chr = chr;
                    t.band_borders = cell_borders;
                }
                Some("firstCol") => {
                    t.first_col_chr = chr;
                    t.first_col_fill = fill;
                    t.first_col_borders = cell_borders;
                }
                Some("lastCol") => {
                    t.last_col_chr = chr;
                    t.last_col_fill = fill;
                    t.last_col_borders = cell_borders;
                }
                Some("lastRow") => {
                    t.total_chr = chr;
                    t.total_fill = fill;
                    // The top rule is kept on its own (as built-in styles have it); the other edges
                    // are the region's borders.
                    t.total_border_top = cell_borders.clone().and_then(|b| b.top);
                    t.total_borders = cell_borders.map(|b| kition_doc_doc::props::Borders { top: None, ..b }).filter(|b| *b != Default::default());
                }
                Some("band1Vert") => {
                    t.col_band_fill = fill;
                    t.col_band_chr = chr;
                    t.col_band_borders = cell_borders;
                }
                _ => {}
            }
        }
        t
    }

    fn read_numbering(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let normal = self.doc.styles.resolve_char(None, &kition_doc_doc::props::CharProps::default()).size;
        let mut abstracts = Vec::new();
        let mut links: Vec<(u32, String)> = Vec::new();
        for a in root.children("w:abstractNum").take(10_000) {
            let Some(id) = a.attr("w:abstractNumId").and_then(u32_of) else { continue };
            let mut levels: Vec<Level> = (0..9).map(default_level).collect();
            let mut given: Vec<indents::Indents> = levels.iter().map(|level| indents::Indents::of_level(level.indent, level.hanging)).collect();
            for l in a.children("w:lvl") {
                let i = l.attr("w:ilvl").and_then(u32_of).unwrap_or(0) as usize;
                if let (Some(slot), Some(given)) = (levels.get_mut(i), given.get_mut(i)) {
                    (*slot, *given) = self.level(l, i, normal);
                }
            }
            self.indents.levels.insert(id, given);
            if let Some(link) = a.child_val("w:numStyleLink") {
                links.push((id, link.to_string()));
            }
            abstracts.push(AbstractNum { id, name: a.child_val("w:name").map(str::to_string), levels });
        }
        let mut nums = Vec::new();
        for n in root.children("w:num").take(10_000) {
            let (Some(id), Some(abs)) = (n.attr("w:numId").and_then(u32_of), n.child_val("w:abstractNumId").and_then(u32_of)) else { continue };
            let (mut start_overrides, mut level_overrides) = (Vec::new(), Vec::new());
            for o in n.children("w:lvlOverride").take(9) {
                let lvl = o.attr("w:ilvl").and_then(u32_of).unwrap_or(0).min(8) as u8;
                if let Some(s) = o.child_val("w:startOverride").and_then(u32_of) {
                    start_overrides.push((lvl, s));
                } else if let Some(s) = o.child("w:lvl").and_then(|l| l.child_val("w:start")).and_then(u32_of) {
                    start_overrides.push((lvl, s));
                }
                // A whole level definition replaces the abstract list's for this list.
                if let Some(l) = o.child("w:lvl") {
                    let (mut own, given) = self.level(l, lvl as usize, normal);
                    self.indents.own_levels.insert((id, lvl), given);
                    // One with no start of its own counts from its definition's.
                    let of = abstracts.iter().find(|a: &&AbstractNum| a.id == abs).and_then(|a| a.levels.get(lvl as usize));
                    if let Some(of) = of.filter(|_| l.child("w:start").is_none()) {
                        own.start = of.start;
                    }
                    level_overrides.push((lvl, own));
                }
            }
            nums.push(Num { id, abstract_id: abs, start_overrides, level_overrides });
        }
        // Abstracts that only link to a numbering style take that style's list levels.
        for (aid, style) in links {
            let num = self.doc.styles.get(&self.pc.style_id(&style)).and_then(|s| s.para.numbering).map(|n| n.num);
            let src = num.and_then(|n| nums.iter().find(|x: &&Num| x.id == n)).map(|x| x.abstract_id);
            let levels = src.filter(|s| *s != aid).and_then(|s| abstracts.iter().find(|a: &&AbstractNum| a.id == s)).map(|a| a.levels.clone());
            if let (Some(levels), Some(a)) = (levels, abstracts.iter_mut().find(|a| a.id == aid)) {
                a.levels = levels;
                if let Some(given) = src.and_then(|src| self.indents.levels.get(&src)).cloned() {
                    self.indents.levels.insert(aid, given);
                }
            }
        }
        self.doc.numbering.abstracts = abstracts;
        self.doc.numbering.nums = nums;
        Ok(())
    }

    /// The level `l`, and its indents as it gives them. `normal`: the size of the default paragraph
    /// style's text.
    fn level(&self, l: &El, i: usize, normal: f32) -> (Level, indents::Indents) {
        let mut lv = default_level(i);
        if let Some(s) = l.child_val("w:start").and_then(u32_of) {
            lv.start = s;
        }
        if let Some(f) = l.child_val("w:numFmt") {
            lv.format = NumFormat::from_ooxml(f);
        }
        lv.text = l.child_val("w:lvlText").map(|t| t.chars().take(64).collect()).unwrap_or_default();
        if let Some(j) = l.child_val("w:lvlJc") {
            lv.align = props::align(j);
        }
        // One that gives no indent has none: its paragraphs keep their style's.
        let ind = l.child("w:pPr").and_then(|p| p.child("w:ind"));
        let twips = |name: &str| ind.and_then(|ind| tw(ind, name));
        let first = twips("w:hanging").map(|v| -v).or_else(|| twips("w:firstLine"));
        let given = indents::Indents::in_chars(ind, [twips("w:left").or_else(|| twips("w:start")), None, first]);
        let [left, _, first] = given.points(normal, normal);
        (lv.indent, lv.hanging) = (left, if first == 0.0 { 0.0 } else { -first });
        if let Some(r) = l.child("w:rPr") {
            lv.chr = self.pc.rpr(r);
        }
        lv.suffix = match l.child_val("w:suff") {
            Some("space") => LevelSuffix::Space,
            Some("nothing") => LevelSuffix::Nothing,
            _ => LevelSuffix::Tab,
        };
        lv.legal = flag(l, "w:isLgl").unwrap_or(false);
        let restart = l.child_val("w:lvlRestart").and_then(int);
        lv.restart = restart.is_none_or(|v| v != 0);
        lv.restart_after = restart.filter(|v| (1..=9).contains(v)).map(|v| v as u8);
        // The tab stop after the number ("num" tab in the level's paragraph properties).
        lv.tab = l
            .child("w:pPr")
            .and_then(|p| p.child("w:tabs"))
            .and_then(|t| t.children("w:tab").find(|t| t.attr("w:val") == Some("num")))
            .and_then(|t| tw(t, "w:pos"))
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-1584.0, 1584.0));
        lv.style = l.child_val("w:pStyle").filter(|s| !s.is_empty()).map(|s| self.pc.style_id(s));
        (lv, given)
    }

    fn read_settings(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let kept = crate::settings::kept(&root);
        if !kept.is_empty() {
            self.doc.passthrough.insert(SETTINGS_KEPT.into(), Arc::new(kept.into_bytes()));
        }
        if let Some(mapping) = root.child("w:clrSchemeMapping") {
            self.doc.color_map = color_map(mapping);
        }
        let s = &mut self.doc.settings;
        for k in root.els() {
            match k.name.as_str() {
                "w:compat" => {
                    // Only Word's own setting: another `w:uri` names a different application's.
                    let mode = k
                        .children("w:compatSetting")
                        .find(|c| {
                            c.attr("w:name") == Some("compatibilityMode")
                                && c.attr("w:uri").is_none_or(|u| u == "http://schemas.microsoft.com/office/word")
                        })
                        .and_then(|c| c.attr("w:val"));
                    if let Some(m) = mode.and_then(u32_of) {
                        s.compat_mode = m.clamp(11, 99);
                    }
                    // The legacy layout options turned on, by name.
                    s.compat_flags = k
                        .els()
                        .filter(|c| c.name != "w:compatSetting" && on_off(c))
                        .filter_map(|c| c.name.strip_prefix("w:"))
                        .filter(|n| !n.is_empty() && n.len() <= 64 && n.chars().all(|ch| ch.is_ascii_alphanumeric()))
                        .take(64)
                        .map(str::to_string)
                        .collect();
                }
                "w:characterSpacingControl" => {
                    s.char_spacing =
                        k.attr("w:val").filter(|v| matches!(*v, "compressPunctuation" | "compressPunctuationAndJapaneseKana")).map(str::to_string);
                }
                "w:themeFontLang" => {
                    let lang = |a: &str| k.attr(a).filter(|v| !v.is_empty() && v.len() < 64).map(str::to_string);
                    let l = kition_doc_doc::ThemeFontLang { latin: lang("w:val"), east_asia: lang("w:eastAsia"), bidi: lang("w:bidi") };
                    s.theme_font_lang = (l != kition_doc_doc::ThemeFontLang::default()).then_some(l);
                }
                "w:trackRevisions" => s.track_changes = on_off(k),
                "w:defaultTabStop" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        s.default_tab = v.clamp(1.0, 1584.0);
                    }
                }
                "w:evenAndOddHeaders" => s.even_odd_headers = on_off(k),
                "w:drawingGridHorizontalSpacing" | "w:drawingGridVerticalSpacing" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        let v = v.clamp(0.5, 1584.0);
                        if k.name == "w:drawingGridHorizontalSpacing" { s.grid_h = v } else { s.grid_v = v }
                    }
                }
                "m:mathPr" => s.math = Some(math::read_math_pr(k)),
                "w:mirrorMargins" => s.mirror_margins = on_off(k),
                "w:autoHyphenation" => s.auto_hyphenation = on_off(k),
                "w:footnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.footnote_format = NumFormat::from_ooxml(f);
                    }
                    s.footnote_numbering = props::note_numbering(k);
                }
                "w:endnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.endnote_format = NumFormat::from_ooxml(f);
                    }
                    s.endnote_numbering = props::note_numbering(k);
                }
                "w:documentProtection" => {
                    let enforced = k.attr("w:enforcement").is_some_and(|v| !matches!(v, "0" | "false" | "off"));
                    if enforced && let Some(e) = k.attr("w:edit") {
                        s.protection = Some(e.to_string());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn read_notes(&mut self, path: &str, foot: bool) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let rels = self.pkg.rels(path);
        let tag = if foot { "w:footnote" } else { "w:endnote" };
        let at = usize::from(!foot);
        for n in root.children(tag) {
            let Some(fid) = n.attr("w:id").and_then(int) else { continue };
            if let Some(last) = self.last_note.get_mut(at) {
                *last = fid.max(*last);
            }
            if let Some(kind) = n.attr("w:type").filter(|kind| *kind != "normal") {
                if let Some(marks) = self.note_marks.get_mut(at) {
                    marks.push((kind.to_owned(), fid));
                }
                continue;
            }
            if self.parts_full(if foot { "footnote" } else { "endnote" }) {
                break;
            }
            // Reserve the id first: the note's own reference mark points at it.
            let (pk, kind) = if foot { (PartKind::Footnote, NoteKind::Footnote) } else { (PartKind::Endnote, NoteKind::Endnote) };
            let id = self.doc.add_part(pk, Blocks::new());
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.current_note = Some((kind, id));
            self.read_blocks(&mut sc, n, &rels, &mut blocks, 0);
            self.flush_pending(&mut sc, &mut blocks);
            self.current_note = None;
            if let Some(p) = self.doc.parts.get_mut(&id)
                && !blocks.is_empty()
            {
                p.blocks = blocks;
            }
            if foot {
                self.footnotes.insert(fid, id);
            } else {
                self.endnotes.insert(fid, id);
            }
        }
        Ok(())
    }

    /// Each comment's id in the document, by its id in the comments part (the first of ids the
    /// part repeats): what the stories' range markers name.
    fn read_comment_ids(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let mut next_id = 0u32;
        let mut taken: HashSet<u32> = HashSet::new();
        for (index, c) in root.children("w:comment").enumerate() {
            if index == MAX_PARTS {
                self.limit("the document", MAX_PARTS, "comments");
                break;
            }
            let file_id = c.attr("w:id").unwrap_or("").to_string();
            if self.comment_map.contains_key(&file_id) {
                continue;
            }
            let id = match file_id.parse::<u32>() {
                Ok(v) if !taken.contains(&v) => v,
                _ => {
                    while taken.contains(&next_id) {
                        next_id += 1;
                    }
                    next_id
                }
            };
            taken.insert(id);
            self.comment_map.insert(file_id, id);
        }
        Ok(())
    }

    fn read_comments(&mut self, path: &str, ext: &CommentExtras) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let rels = self.pkg.rels(path);
        let mut by_para: HashMap<String, u32> = HashMap::new();
        let mut entries: BTreeMap<u32, Comment> = BTreeMap::new();
        let mut read: HashSet<String> = HashSet::new();
        for c in root.children("w:comment") {
            let file_id = c.attr("w:id").unwrap_or("").to_string();
            let Some(id) = self.comment_map.get(&file_id).copied() else { continue };
            if !read.insert(file_id.clone()) {
                continue;
            }
            if self.parts_full("comment") {
                break;
            }
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.read_blocks(&mut sc, c, &rels, &mut blocks, 0);
            self.flush_pending(&mut sc, &mut blocks);
            let part = self.doc.add_part(PartKind::Comment, blocks);
            if let Some(pid) = c.children("w:p").last().and_then(|p| p.attr("w14:paraId")) {
                by_para.insert(pid.to_string(), id);
            }
            entries.insert(
                id,
                Comment {
                    author: c.attr("w:author").unwrap_or("").to_string(),
                    initials: c.attr("w:initials").unwrap_or("").to_string(),
                    date: c.attr("w:date").unwrap_or("").to_string(),
                    parent: None,
                    resolved: false,
                    part,
                    para_id: c.children("w:p").last().and_then(|p| p.attr("w14:paraId")).filter(|p| is_long_hex(p)).unwrap_or("").to_string(),
                    ..Comment::default()
                },
            );
        }
        if let Some(ext) = &ext.ex
            && let Some(x) = self.xml_beside(rt::COMMENTS_EX, ext)
        {
            for e in x.els().filter(|e| e.local() == "commentEx") {
                let Some(cid) = e.attr("w15:paraId").and_then(|p| by_para.get(p)).copied() else { continue };
                let parent = e.attr("w15:paraIdParent").and_then(|p| by_para.get(p)).copied().filter(|p| *p != cid);
                let done = e.attr("w15:done").is_some_and(|v| v == "1" || v == "true");
                if let Some(c) = entries.get_mut(&cid) {
                    c.parent = parent;
                    c.resolved = done;
                }
            }
        }
        // Durable ids (commentsIds, by paragraph id) and UTC dates (commentsExtensible, by durable id).
        let mut by_durable: HashMap<String, u32> = HashMap::new();
        if let Some(ids) = &ext.ids
            && let Some(x) = self.xml_beside(rt::COMMENTS_IDS, ids)
        {
            for e in x.els().filter(|e| e.local() == "commentId") {
                let Some(cid) = e.attr("w16cid:paraId").and_then(|p| by_para.get(p)).copied() else { continue };
                let Some(durable) = e.attr("w16cid:durableId").filter(|d| is_long_hex(d)) else { continue };
                if by_durable.contains_key(durable) {
                    continue;
                }
                if let Some(c) = entries.get_mut(&cid).filter(|c| c.durable_id.is_empty()) {
                    c.durable_id = durable.to_string();
                    by_durable.insert(durable.to_string(), cid);
                }
            }
        }
        if let Some(extensible) = &ext.extensible
            && let Some(x) = self.xml_beside(rt::COMMENTS_EXTENSIBLE, extensible)
        {
            for e in x.els().filter(|e| e.local() == "commentExtensible") {
                let Some(cid) = e.attr("w16cex:durableId").and_then(|d| by_durable.get(d)).copied() else { continue };
                if let (Some(c), Some(utc)) = (entries.get_mut(&cid), e.attr("w16cex:dateUtc")) {
                    c.date_utc = utc.to_string();
                }
            }
        }
        self.doc.comments = entries.into();
        Ok(())
    }

    fn read_core(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let c = &mut self.doc.properties;
        for k in root.els() {
            let t = k.text().trim().to_string();
            match k.name.as_str() {
                "dc:title" => c.title = t,
                "dc:subject" => c.subject = t,
                "dc:creator" => c.author = t,
                "cp:keywords" => c.keywords = t,
                "dc:description" => c.description = t,
                "cp:lastModifiedBy" => c.last_modified_by = t,
                "cp:revision" => c.revision = u32_of(&t).unwrap_or(0),
                "dcterms:created" => c.created = t,
                "dcterms:modified" => c.modified = t,
                "cp:category" => c.category = t,
                _ => {}
            }
        }
        Ok(())
    }
}

/// The parts that extend `comments.xml`, by path.
struct CommentExtras {
    ex: Option<String>,
    ids: Option<String>,
    extensible: Option<String>,
}

/// An eight-digit hexadecimal id (`w14:paraId`, `w16cid:durableId`).
pub(crate) fn is_long_hex(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A valid `w14:paraId`: eight hexadecimal digits, above 0 and below 0x80000000 (MS-DOCX).
pub(crate) fn para_id(s: &str) -> Option<u32> {
    if !is_long_hex(s) {
        return None;
    }
    u32::from_str_radix(s, 16).ok().filter(|v| *v > 0 && *v < 0x8000_0000)
}

fn default_level(i: usize) -> Level {
    Level { indent: 36.0 * (i as f32 + 1.0), text: String::new(), ..Level::default() }
}

/// Chart part `xml` (a `c:chartSpace`) as the shared stored chart, its values inline; `None` when
/// it cannot be read.
pub use chart_stored::stored_chart;

/// A chart's part as made or read: its kept part (one made in Kition Doc), else the read part
/// its source names. `None` for a graphic that is not a chart or whose part was not kept.
fn chart_base(doc: &kition_doc_doc::Document, g: &kition_doc_doc::graphic::Graphic) -> Option<String> {
    if let Some(xml) = g.chart.as_ref().and_then(|c| c.kept.xml.clone()) {
        return Some(xml);
    }
    let src = g.source.as_ref()?;
    let r = src.refs.iter().find(|r| !r.external && r.kind == crate::package::rt::CHART)?;
    Some(String::from_utf8_lossy(doc.passthrough.get(&r.target)?).into_owned())
}

/// What stored chart `g` describes, when that is not what its part `base` says: the description
/// its part is patched to. `None` when the part says it (a chart left alone).
fn chart_change(g: &kition_doc_doc::graphic::Graphic, base: &str) -> Option<kition_office_core::chart::ChartSpec> {
    let spec = kition_office_core::chart::ChartSpec::try_from(g.chart.as_deref()?).ok()?;
    (kition_office_core::chart::codec::read(base).ok().as_ref() != Some(&spec)).then_some(spec)
}

/// A chart's part (`c:chartSpace`) as it is now: its made or read part, patched to what its stored
/// chart describes where that differs. `None` for a graphic that is not a chart or whose part was
/// not kept.
pub fn chart_part(doc: &kition_doc_doc::Document, g: &kition_doc_doc::graphic::Graphic) -> Option<String> {
    let base = chart_base(doc, g)?;
    match chart_change(g, &base) {
        Some(spec) => Some(kition_office_core::chart::codec::patch(&base, &spec).unwrap_or(base)),
        None => Some(base),
    }
}

/// Whether chart `g` was made or changed in Kition Doc: its part is written from it (a chart
/// left alone is written back as read).
pub fn chart_edited(doc: &kition_doc_doc::Document, g: &kition_doc_doc::graphic::Graphic) -> bool {
    let Some(chart) = g.chart.as_deref() else { return false };
    chart.kept.xml.is_some() || chart_base(doc, g).is_some_and(|base| chart_change(g, &base).is_some())
}

/// How Kition Doc draws chart `g` with part `xml` (its `c:chartSpace` as it is now) at `w` × `h`
/// points: the items of a chart edited or made in it, as of one read from a file. The stored
/// chart's members the part does not say for it (`percentStacked`) are drawn as stored.
pub fn chart_part_items(doc: &Document, g: &Graphic, xml: &str, w: f32, h: f32) -> Vec<kition_doc_doc::graphic::GraphicItem> {
    let theme = chart_colors(doc, chart_theme_part(doc, g).as_deref().map(Vec::as_slice));
    crate::xml::parse(xml.as_bytes()).map(|space| chart::chart_items(&space, g.chart.as_deref(), &theme, w, h)).unwrap_or_default()
}

/// The kept theme part chart `g` was read with, when it has its own.
fn chart_theme_part(doc: &Document, g: &Graphic) -> Option<Arc<Vec<u8>>> {
    use crate::package::rt;
    let chart = g.source.as_ref()?.refs.iter().find(|r| !r.external && r.kind == rt::CHART)?;
    let manifest = crate::package::EmbeddedManifest::parse(doc.passthrough.get(crate::package::EMBEDDED_PARTS)?);
    let theme = manifest.parts.get(&chart.target)?.rels.iter().find(|r| !r.external && crate::package::rel_is(&r.kind, rt::THEME_OVERRIDE))?;
    doc.passthrough.get(&theme.target).cloned()
}
