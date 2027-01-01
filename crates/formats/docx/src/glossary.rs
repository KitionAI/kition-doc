//! The passages saved with a document to be put in again, Quick Parts and AutoText: entries of the
//! glossary part of a `.docx` (ECMA-376 Part 1, section 17.12), where office programs keep them.
//!
//! A document holds that part, and the parts it leads to, as its file has them ([`KEPT_PARTS`]).
//! An entry is put into the text of the part or taken out of it, and the styles, lists and pictures
//! it needs are added beside those that are there: what anyone else keeps in the glossary (the
//! prompts of content controls, cover pages) stays as it is, byte for byte.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use kition_doc_doc::edit::Fragment;
use kition_doc_doc::{Block, Document, PartKind, StoryRef};
use quick_xml::events::Event;
use quick_xml::reader::NsReader;

use crate::Flavor;
use crate::marks::{self, element};
use crate::package::{
    ContentTypes, EMBEDDED_PARTS, EmbeddedManifest, EmbeddedPart, KEPT_PARTS, MAX_EMBEDDED_PARTS, MAX_EMBEDDED_RELS, PEOPLE_PART, Package, Rel,
    SECTION_KEPT, VBA_PROJECT_PART, VBA_RELATED, digest, rel_is, relative, rels_part, rt,
};
use crate::write::PartRels;
use crate::write::embed::{kept_roots, patch_rel_ids, rel_attr_values, set_rel_ids, tree_names};
use crate::xml::{self, El, Node};

const GLOSSARY: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";
const CT_WML: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
const MAIN: &str = "word/document.xml";
const ROOT: &str = "w:glossaryDocument";
const ENTRIES: &[&str] = &[ROOT, "w:docParts"];

/// The category a part saved here is in.
const CATEGORY: &str = "General";
/// The elements that name a style.
const NAME_A_STYLE: [&str; 8] = ["w:pStyle", "w:rStyle", "w:tblStyle", "w:basedOn", "w:next", "w:link", "w:styleLink", "w:numStyleLink"];
/// The prefixes a program that does not know them passes over ([`xml::body_ns`]).
const PASSED_OVER: [&str; 3] = ["w14", "w15", "wp14"];

/// The galleries whose entries are listed: Quick Parts and AutoText, and the one of each that
/// people fill themselves. The others hold what a program offers elsewhere, or uses itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gallery {
    QuickParts,
    AutoText,
    CustomQuickParts,
    CustomAutoText,
}

impl Gallery {
    /// Each with the name it has in the commands and the one it has in a file.
    const ALL: [(Gallery, &str, &str); 4] = [
        (Gallery::QuickParts, "quickParts", "docParts"),
        (Gallery::AutoText, "autoText", "autoTxt"),
        (Gallery::CustomQuickParts, "customQuickParts", "custQuickParts"),
        (Gallery::CustomAutoText, "customAutoText", "custAutoTxt"),
    ];

    fn names(self) -> (&'static str, &'static str) {
        Self::ALL.iter().find(|(gallery, ..)| *gallery == self).map_or(("", ""), |(_, name, in_file)| (name, in_file))
    }

    /// What the commands call it.
    pub fn name(self) -> &'static str {
        self.names().0
    }

    /// The one the commands call `name`.
    pub fn named(name: &str) -> Option<Gallery> {
        Self::ALL.iter().find(|(_, called, _)| *called == name).map(|(gallery, ..)| *gallery)
    }

    fn in_file(called: &str) -> Option<Gallery> {
        Self::ALL.iter().find(|(.., in_file)| *in_file == called).map(|(gallery, ..)| *gallery)
    }
}

/// An entry by what tells it from the others: several may have one name, each in a gallery or a
/// category of its own. Those alike in all three are taken in their order, the first one first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Saved {
    pub name: String,
    pub gallery: Gallery,
    pub category: String,
}

/// Whether what `doc` has here says if it has a glossary: not while the list of the parts it keeps,
/// which a `.kdoc` only names, has not come from who stores it.
pub fn is_known(doc: &Document) -> bool {
    doc.passthrough.get(KEPT_PARTS).is_none_or(|roots| !roots.is_empty())
}

/// The entries `doc` has, by name, each once.
pub fn list(doc: &Document) -> Result<Vec<Saved>, String> {
    let kept = Kept::of(doc)?;
    let Some(glossary) = &kept.glossary else { return Ok(Vec::new()) };
    let all: BTreeSet<Saved> = entries(&kept.text(glossary)?)?.into_iter().filter_map(|e| e.saved).collect();
    Ok(all.into_iter().collect())
}

/// What the entry `part` holds, as a document of its own: its styles are `doc`'s own, by their
/// names, and only those and the lists it uses are with it. `None` when `doc` has no such entry.
pub fn entry(doc: &Document, part: &Saved) -> Result<Option<Document>, String> {
    let name = &part.name;
    let kept = Kept::of(doc)?;
    let Some(glossary) = kept.glossary.clone() else { return Ok(None) };
    let Some(found) = entries(&kept.text(&glossary)?)?.into_iter().find(|e| e.saved.as_ref() == Some(part)) else { return Ok(None) };
    let mut body = El { name: "w:body".into(), kids: found.body.kids, ..Default::default() };

    let theirs = Defined { styles: kept.root(rt::STYLES)?, lists: kept.root(rt::NUMBERING)? };
    let mut taken: HashSet<String> = doc.styles.styles.iter().map(|s| s.id.to_lowercase()).collect();
    let mut own = HashMap::new();
    for style in &doc.styles.styles {
        let name = if style.name.is_empty() { &style.id } else { &style.name };
        own.entry((crate::write::style_type(style.kind).to_owned(), name.to_lowercase())).or_insert_with(|| style.id.clone());
    }
    let mut ids = BTreeMap::new();
    for style in theirs.all_styles() {
        let Some(id) = style.attr("w:styleId") else { continue };
        let here = own.get(&called(style)).cloned().unwrap_or_else(|| free_id(id, &mut taken));
        ids.entry(id.to_owned()).or_insert(here);
    }
    let needed = theirs.needed(uses(&body));
    let mut styles = El { name: "w:styles".into(), ..Default::default() };
    let defaults = theirs.styles.iter().flat_map(|root| root.child("w:docDefaults"));
    let needs = |s: &&El| is_default(s) && s.attr("w:type") == Some("paragraph") || s.attr("w:styleId").is_some_and(|id| needed.styles.contains(id));
    styles.kids.extend(defaults.chain(theirs.all_styles().filter(needs)).map(|e| Node::El(e.clone())));
    let mut lists = El { name: "w:numbering".into(), ..Default::default() };
    lists.kids.extend(theirs.lists.iter().flat_map(El::els).filter(|e| theirs.is_needed(e, &needed)).map(|e| Node::El(e.clone())));
    for root in [&mut body, &mut styles, &mut lists] {
        rename(root, &ids, &BTreeMap::new());
    }

    // A package with the entry as its text. The theme and the settings are the document's where the
    // glossary has none of its own.
    let written = |e: &El| markup(e, &El::default()).map(String::into_bytes);
    let mut package = Kept { taken: kept.taken.clone(), ..Default::default() };
    for part in tree_names(&kept.manifest, &glossary) {
        let (Some(bytes), Some(info)) = (kept.bytes.get(&part), kept.manifest.parts.get(&part)) else { continue };
        package.bytes.insert(part.clone(), bytes.clone());
        package.manifest.parts.insert(part, info.clone());
    }
    let text = element("w:document", &[], vec![body]);
    package.bytes.insert(glossary.clone(), Arc::new(written(&text)?));
    let has = |kind: &str| kept.beside(kind).is_some();
    let mut beside = vec![(rt::STYLES, "styles", written(&styles)?), (rt::NUMBERING, "numbering", written(&lists)?)];
    if !has(rt::THEME) {
        beside.push((rt::THEME, "theme", crate::write::theme_xml(doc)));
    }
    if !has(rt::SETTINGS) {
        beside.push((rt::SETTINGS, "settings", crate::write::settings_xml(doc, false, false)));
    }
    for (kind, file, bytes) in beside {
        if let Some(info) = package.manifest.parts.get_mut(&glossary) {
            info.rels.retain(|r| !rel_is(&r.kind, kind));
        }
        let part = package.free(&format!("word/glossary/{file}.xml"));
        package.add(&part, bytes, "application/xml", Vec::new())?;
        package.lead(&glossary, kind, &part, false)?;
    }
    let (mut read, _, _) =
        crate::read::read_package(&package.as_package(&glossary)).map_err(|e| format!("the saved part `{name}` cannot be read: {e}"))?;
    if crate::empty_pictures(&read) > 0 {
        return Err(format!("the saved part `{name}` has a picture without its data here, so it was not put in"));
    }
    // A table is not the last thing in a part: the empty paragraph a file has after it is not the
    // text's own.
    let only_ends = |p: &kition_doc_doc::Paragraph| p.is_empty() && p.section.is_none() && p.props.formatting().is_empty();
    if let [.., before, last] = read.body.as_slice()
        && matches!(**before, Block::Table(_))
        && last.as_para().is_some_and(only_ends)
    {
        read.body.pop();
    }
    Ok(Some(read))
}

/// Keeps `content`, a passage of `doc`, as the entry `name` of `gallery`, in place of the one of that
/// name saved there before; another program's in another gallery or category stays. Answers whether
/// there was one. Refused, with nothing changed, when it has something an entry cannot hold.
pub fn save(doc: &mut Document, name: &str, gallery: Gallery, content: &Fragment) -> Result<bool, String> {
    if name.trim().is_empty() || name.chars().any(char::is_control) || !name.chars().all(xml::xml_char_ok) {
        return Err("the name of a saved part is a line of text".into());
    }
    let alone = alone(doc, content)?;
    let cannot = |why: String| format!("the selection cannot be kept as the part `{name}`: {why}");
    let bytes = crate::write::write_as(&alone, Flavor::Document).map_err(|e| cannot(e.to_string()))?;
    let package = Package::open(&bytes).map_err(|e| cannot(e.to_string()))?;
    let parsed = |part: &str| package.xml(part).map_err(|e| cannot(e.to_string()));
    let mine = Defined { styles: parsed("word/styles.xml")?, lists: parsed("word/numbering.xml")? };
    let text = parsed(MAIN)?;
    let mut body = text.as_ref().and_then(|d| d.child("w:body")).cloned().unwrap_or_default();
    body.name = "w:docPartBody".into();
    body.kids.retain(|k| !matches!(k, Node::El(e) if e.name == "w:sectPr"));
    if body.els().last().is_none_or(|e| e.name != "w:p") {
        body.kids.push(Node::El(element("w:p", &[], Vec::new())));
    }
    let mut unknown = false;
    each(&mut body, &mut |e| {
        unknown |= e.name.starts_with("?:");
        e.attrs.retain(|(k, _)| k != "w14:paraId" && k != "w14:textId");
    });
    if unknown {
        return Err(cannot("it has an object of a kind that only the file it is in can hold".into()));
    }

    let mut kept = Kept::of(doc)?;
    let glossary = kept.place(&mine)?;
    let (ids, lists) = kept.define(&glossary, &mine, uses(&body))?;
    rename(&mut body, &ids, &lists);
    kept.carry(&glossary, &package, &mut body)?;
    let part = Saved { name: name.to_owned(), gallery, category: CATEGORY.to_owned() };
    let replaced = kept.cut(&glossary, &part)?;

    let text = kept.text(&glossary)?;
    let root = parse(&text, &glossary)?;
    number(&mut body, &root);
    let val = |name: &str, val: &str| element(name, &[("w:val", val)], Vec::new());
    let (_, gallery) = gallery.names();
    let about = vec![
        val("w:name", name),
        element("w:category", &[], vec![val("w:name", CATEGORY), val("w:gallery", gallery)]),
        element("w:behaviors", &[], vec![val("w:behavior", "content")]),
        val("w:guid", &guid(&format!("{gallery}\n{name}\n{}", body.to_xml()))),
    ];
    let entry_of = element("w:docPart", &[], vec![element("w:docPartPr", &[], about), body]);
    let text = match inside(&text, ENTRIES) {
        Some(all) => all.with(&text, &[(replaced.unwrap_or(all.content.end), markup(&entry_of, &root)?)]),
        None => {
            let all = inside(&text, &[ROOT]).ok_or_else(|| unreadable(&glossary))?;
            all.with(&text, &[(all.content.end, markup(&element("w:docParts", &[], vec![entry_of]), &root)?)])
        }
    };
    kept.set_text(&glossary, &text);

    // What is kept is what was selected: read as it will be when it is put in.
    let had = std::mem::replace(&mut doc.passthrough, kept.into_parts());
    let whole = match entry(doc, &part) {
        Ok(Some(back)) => shown(&back) == shown(&alone),
        Ok(None) => false,
        Err(why) => {
            doc.passthrough = had;
            return Err(why);
        }
    };
    if !whole {
        doc.passthrough = had;
        return Err(cannot("it has something that a file does not keep as it is".into()));
    }
    Ok(replaced.is_some())
}

/// Takes the entry `part` out. Answers whether there was one.
pub fn remove(doc: &mut Document, part: &Saved) -> Result<bool, String> {
    let mut kept = Kept::of(doc)?;
    let Some(glossary) = kept.glossary.clone() else { return Ok(false) };
    if kept.cut(&glossary, part)?.is_none() {
        return Ok(false);
    }
    kept.close_list(&glossary)?;
    doc.passthrough = kept.into_parts();
    Ok(true)
}

/// `content` with the styles, lists and pictures of `doc` and nothing else of it.
fn alone(doc: &Document, content: &Fragment) -> Result<Document, String> {
    let has = |kind: PartKind| content.parts.values().any(|p| p.kind == kind);
    let refused = [
        (has(PartKind::Footnote), "a footnote"),
        (has(PartKind::Endnote), "an endnote"),
        (has(PartKind::Header) || has(PartKind::Footer), "a section break with its header or footer"),
        (!content.comments.is_empty(), "a comment"),
    ];
    if let Some((_, what)) = refused.iter().find(|(has, _)| *has) {
        return Err(format!("a saved part cannot hold {what}, and the selection has one: select without it, or take it out first"));
    }
    let mut alone = doc.clone();
    alone.body = content.blocks.iter().cloned().map(Arc::new).collect();
    alone.parts = content.parts.clone();
    alone.media.extend(content.media.clone());
    alone.comments.clear();
    alone.sources.clear();
    alone.last_section = Default::default();
    for of_the_document in [SECTION_KEPT, VBA_PROJECT_PART, VBA_RELATED, PEOPLE_PART] {
        alone.passthrough.remove(of_the_document);
    }
    if let Some((c, near)) = crate::unwritable(&alone) {
        return Err(format!("the text \"{near}\" has a control character (U+{:04X}), which a saved part cannot hold: delete it first", u32::from(c)));
    }
    if crate::empty_pictures(&alone) > 0 {
        return Err("the selection has a picture without its data here, which a saved part cannot hold".into());
    }
    Ok(alone)
}

/// The text of `doc` and of its text boxes, and how many pictures it shows.
fn shown(doc: &Document) -> (String, Vec<String>, usize) {
    let text = |story| doc.plain_text(story).trim_end().to_owned();
    let mut boxes: Vec<String> = doc.parts.iter().filter(|(_, p)| p.kind == PartKind::TextBox).map(|(id, _)| text(StoryRef::Part(*id))).collect();
    boxes.sort();
    let stories = doc.shown_stories();
    let paragraphs = stories.iter().flat_map(|s| doc.para_paths(*s).into_iter().filter_map(move |path| doc.para(*s, &path)));
    let mut pictures = 0;
    paragraphs.flat_map(|p| &p.objects).for_each(|o| o.pictures(&mut |_| pictures += 1));
    (text(StoryRef::Body), boxes, pictures)
}

/// The parts a document keeps as its file had them, as they are read and changed here.
#[derive(Default)]
struct Kept {
    bytes: BTreeMap<String, Arc<Vec<u8>>>,
    manifest: EmbeddedManifest,
    /// The glossary part, when there is one.
    glossary: Option<String>,
    /// Whether `manifest` is what the document says, and not that it is not here.
    whole: bool,
    /// The names of parts that are given, in small letters.
    taken: HashSet<String>,
    /// The parts that are only named here: who stores them has their bytes.
    named: HashSet<String>,
}

impl Kept {
    fn of(doc: &Document) -> Result<Kept, String> {
        // A part whose bytes have not come from who stores them is empty. Which parts there are is said
        // in two of them: without these a part saved now would take the place of those.
        if !is_known(doc) {
            return Err(not_here());
        }
        let whole = doc.passthrough.get(EMBEDDED_PARTS).is_none_or(|parts| !parts.is_empty());
        let manifest = doc.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
        let glossary = kept_roots(doc).into_iter().find(|(source, kind, _)| source != "/" && rel_is(kind, GLOSSARY)).map(|(.., part)| part);
        if glossary.is_some() && !whole {
            return Err(not_here());
        }
        let taken = doc.passthrough.keys().chain(manifest.parts.keys()).map(|name| name.to_lowercase()).collect();
        let named = doc.passthrough.keys().filter(|name| doc.part_not_here(name).is_some()).cloned().collect();
        Ok(Kept { bytes: doc.passthrough.clone(), manifest, glossary, whole, taken, named })
    }

    fn into_parts(mut self) -> BTreeMap<String, Arc<Vec<u8>>> {
        self.bytes.insert(EMBEDDED_PARTS.into(), Arc::new(self.manifest.to_bytes()));
        self.bytes
    }

    fn text(&self, part: &str) -> Result<String, String> {
        let missing = || if self.named.contains(part) { not_here() } else { unreadable(part) };
        let bytes = self.bytes.get(part).filter(|b| !b.is_empty()).ok_or_else(missing)?;
        // What is not read whole would not be written as it was.
        xml::decoded(bytes).filter(|text| xml::encoded_as(bytes, text) == bytes.as_slice()).map(Into::into).ok_or_else(|| unreadable(part))
    }

    fn set_text(&mut self, part: &str, text: &str) {
        let had = self.bytes.get(part).map_or(&[][..], |b| b.as_slice());
        let bytes = xml::encoded_as(had, text);
        self.bytes.insert(part.into(), Arc::new(bytes));
    }

    /// The part with the styles, the lists… of the glossary.
    fn beside(&self, kind: &str) -> Option<String> {
        let leads = &self.manifest.parts.get(self.glossary.as_deref()?)?.rels;
        leads.iter().find(|r| !r.external && rel_is(&r.kind, kind)).map(|r| r.target.clone())
    }

    fn root(&self, kind: &str) -> Result<Option<El>, String> {
        self.beside(kind).map(|part| parse(&self.text(&part)?, &part)).transpose()
    }

    /// A name for a part that nothing here has: `like`, or `like` with a number.
    fn free(&mut self, like: &str) -> String {
        let (stem, ext) = like.rsplit_once('.').unwrap_or((like, "bin"));
        let numbered = (2u32..).map(|n| format!("{stem}_{n}.{ext}"));
        std::iter::once(like.to_owned()).chain(numbered).find(|name| self.taken.insert(name.to_lowercase())).unwrap_or_default()
    }

    fn add(&mut self, part: &str, bytes: Vec<u8>, content_type: &str, rels: Vec<Rel>) -> Result<(), String> {
        if self.manifest.parts.len() >= MAX_EMBEDDED_PARTS {
            return Err(format!(
                "the document has no room for another saved part: it keeps {MAX_EMBEDDED_PARTS} parts of its pictures, charts and saved parts, and \
                 those of a deleted one until it is saved as a Word document (.docx) and that file is opened"
            ));
        }
        self.bytes.insert(part.into(), Arc::new(bytes));
        self.manifest.parts.insert(part.into(), EmbeddedPart { content_type: content_type.into(), rels });
        Ok(())
    }

    /// A relationship of `from` to `target`; answers its id.
    fn lead(&mut self, from: &str, kind: &str, target: &str, external: bool) -> Result<String, String> {
        let leads = self.manifest.parts.get_mut(from).map(|p| &mut p.rels).filter(|r| r.len() < MAX_EMBEDDED_RELS).ok_or_else(full)?;
        let last = leads.iter().filter_map(|r| r.id.strip_prefix("rId")?.parse::<u32>().ok()).max().unwrap_or(0);
        let id = format!("rId{}", last.checked_add(1).ok_or_else(no_number)?);
        leads.push(Rel { id: id.clone(), kind: kind.into(), target: target.into(), external });
        Ok(id)
    }

    /// The glossary part, with parts for its styles and lists: those there are, else new ones.
    fn place(&mut self, mine: &Defined) -> Result<String, String> {
        let root = |name: &str, kids: Vec<El>| {
            let namespaces = xml::body_ns();
            let attrs: Vec<(&str, &str)> = namespaces.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", element(name, &attrs, kids).to_xml())
        };
        let glossary = match &self.glossary {
            Some(part) => part.clone(),
            None if !self.whole => return Err(not_here()),
            None => {
                let part = self.free("word/glossary/document.xml");
                self.add(&part, root(ROOT, Vec::new()).into_bytes(), &format!("{CT_WML}document.glossary+xml"), Vec::new())?;
                let mut roots = self.bytes.get(KEPT_PARTS).map(|b| b.to_vec()).unwrap_or_default();
                roots.extend_from_slice(format!("{MAIN}\t{GLOSSARY}\t{part}\n").as_bytes());
                self.bytes.insert(KEPT_PARTS.into(), Arc::new(roots));
                self.glossary = Some(part.clone());
                part
            }
        };
        let defaults = mine.styles.iter().filter_map(|s| s.child("w:docDefaults")).cloned().collect();
        for (kind, name, file, kids) in [(rt::STYLES, "w:styles", "styles", defaults), (rt::NUMBERING, "w:numbering", "numbering", Vec::new())] {
            if self.beside(kind).is_none() {
                let part = self.free(&format!("word/glossary/{file}.xml"));
                self.add(&part, root(name, kids).into_bytes(), &format!("{CT_WML}{file}+xml"), Vec::new())?;
                self.lead(&glossary, kind, &part, false)?;
            }
        }
        Ok(glossary)
    }

    /// Adds the styles and lists `used` names, and those these name, as `mine` defines them. A style
    /// the glossary has by that name stays as it is there. Answers what each is called there.
    fn define(&mut self, glossary: &str, mine: &Defined, used: Uses) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>), String> {
        let missing = || unreadable(glossary);
        let [styles_part, lists_part] = [rt::STYLES, rt::NUMBERING].map(|kind| self.beside(kind));
        let (styles_part, lists_part) = (styles_part.ok_or_else(missing)?, lists_part.ok_or_else(missing)?);
        let (styles_text, lists_text) = (self.text(&styles_part)?, self.text(&lists_part)?);
        let theirs = Defined { styles: Some(parse(&styles_text, &styles_part)?), lists: Some(parse(&lists_text, &lists_part)?) };
        let mut taken: HashSet<String> = theirs.all_styles().filter_map(|s| s.attr("w:styleId")).map(str::to_lowercase).collect();
        let defaults: BTreeSet<String> = theirs.all_styles().filter(|s| is_default(s)).map(|s| called(s).0).collect();
        let last = |name: &str, id: &str| {
            let all = theirs.lists.iter().flat_map(El::els).filter(|e| e.name == name);
            all.filter_map(|e| e.attr(id)?.parse::<u32>().ok()).max().unwrap_or(0)
        };
        let (mut next_list, mut next_definition) = (last("w:num", "w:numId"), last("w:abstractNum", "w:abstractNumId"));

        let (mut ids, mut lists, mut definitions) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let (mut new_styles, mut new_lists, mut new_definitions) = (Vec::new(), Vec::new(), Vec::new());
        let mut todo = used;
        if theirs.all_styles().next().is_none() {
            todo.styles.extend(mine.all_styles().filter(|s| is_default(s)).filter_map(|s| s.attr("w:styleId")).map(str::to_owned));
        }
        loop {
            if let Some(id) = todo.styles.pop_first() {
                let Some(style) = mine.style(&id).filter(|_| !ids.contains_key(&id)) else { continue };
                let same = theirs.all_styles().find(|s| called(s) == called(style)).and_then(|s| s.attr("w:styleId"));
                let here = same.map_or_else(|| free_id(&id, &mut taken), str::to_owned);
                if same.is_none() {
                    todo.extend(uses(style));
                    let mut style = style.clone();
                    let (kind, _) = called(&style);
                    style.attrs.retain(|(k, _)| k != "w:default" || !defaults.contains(&kind));
                    new_styles.push(style);
                }
                ids.insert(id, here);
            } else if let Some(id) = todo.lists.pop_first() {
                let Some(list) = mine.list(&id).filter(|_| !lists.contains_key(&id)) else { continue };
                next_list = next_list.checked_add(1).ok_or_else(no_number)?;
                todo.extend(uses(list));
                let mut list = list.clone();
                set(&mut list, "w:numId", &next_list.to_string());
                if let Some((was, definition)) = mine.definition(&list) {
                    let here = match definitions.get(&was) {
                        Some(here) => *here,
                        None => {
                            next_definition = next_definition.checked_add(1).ok_or_else(no_number)?;
                            todo.extend(uses(definition));
                            let mut definition = definition.clone();
                            set(&mut definition, "w:abstractNumId", &next_definition.to_string());
                            new_definitions.push(definition);
                            definitions.insert(was, next_definition);
                            next_definition
                        }
                    };
                    for kid in &mut list.kids {
                        if let Node::El(e) = kid
                            && e.name == "w:abstractNumId"
                        {
                            set(e, "w:val", &here.to_string());
                        }
                    }
                }
                new_lists.push(list);
                lists.insert(id, next_list.to_string());
            } else {
                break;
            }
        }

        let written = |all: &mut Vec<El>, root: &Option<El>| -> Result<String, String> {
            let root = root.as_ref().ok_or_else(missing)?;
            all.iter_mut().for_each(|e| rename(e, &ids, &lists));
            all.iter().map(|e| markup(e, root)).collect()
        };
        if !new_styles.is_empty() {
            let all = inside(&styles_text, &["w:styles"]).ok_or_else(|| unreadable(&styles_part))?;
            let text = all.with(&styles_text, &[(all.content.end, written(&mut new_styles, &theirs.styles)?)]);
            self.set_text(&styles_part, &text);
        }
        if !new_lists.is_empty() {
            // The definitions stand before the lists, and what ends the part after them.
            let all = inside(&lists_text, &["w:numbering"]).ok_or_else(|| unreadable(&lists_part))?;
            let after =
                |names: &[&str]| all.elements.iter().find(|(name, _)| names.contains(&name.as_str())).map_or(all.content.end, |(_, at)| at.start);
            let pieces = [
                (after(&["w:num", "w:numIdMacAtCleanup"]), written(&mut new_definitions, &theirs.lists)?),
                (after(&["w:numIdMacAtCleanup"]), written(&mut new_lists, &theirs.lists)?),
            ];
            let text = all.with(&lists_text, &pieces);
            self.set_text(&lists_part, &text);
        }
        Ok((ids, lists))
    }

    /// Brings the parts the text of `package` leads to (its pictures, its charts) beside the
    /// glossary, and names them so in `body`, which is that text.
    fn carry(&mut self, glossary: &str, package: &Package, body: &mut El) -> Result<(), String> {
        let types = ContentTypes::read(package);
        let mut named: HashMap<String, String> = HashMap::new();
        let mut ids: HashMap<String, String> = HashMap::new();
        let mut data = Vec::new();
        let mut used = Vec::new();
        rel_attr_values(body, &mut used, 0);
        // The drawing of a diagram is named in the diagram's data alone.
        for lead in package.rels(MAIN).list.into_iter().filter(|r| used.contains(&r.id) || rel_is(&r.kind, rt::DIAGRAM_DRAWING)) {
            let target = if lead.external { lead.target } else { self.copy(package, &types, &lead.target, &mut named)? };
            if rel_is(&lead.kind, rt::DIAGRAM_DATA) {
                data.push(target.clone());
            }
            ids.insert(lead.id, self.lead(glossary, &lead.kind, &target, lead.external)?);
        }
        set_rel_ids(body, &ids, 0);
        for part in data {
            if let Some(bytes) = self.bytes.get_mut(&part) {
                *bytes = Arc::new(patch_rel_ids(bytes, &ids));
            }
        }
        Ok(())
    }

    /// Copies part `root` of `from` and the parts it leads to; answers what it is called here.
    fn copy(&mut self, from: &Package, types: &ContentTypes, root: &str, named: &mut HashMap<String, String>) -> Result<String, String> {
        let mut todo = Vec::new();
        let mut name = |this: &mut Kept, part: &str, todo: &mut Vec<String>| match named.get(part) {
            Some(name) => name.clone(),
            None => {
                let new = this.free(&format!("word/glossary/{}", part.strip_prefix("word/").unwrap_or(part)));
                named.insert(part.into(), new.clone());
                todo.push(part.into());
                new
            }
        };
        let called = name(self, root, &mut todo);
        while let Some(part) = todo.pop() {
            let bytes = from.get(&part).ok_or_else(|| unreadable(&part))?.to_vec();
            let mut leads = Vec::new();
            for lead in from.rels(&part).list {
                let target = if lead.external { lead.target } else { name(self, &lead.target, &mut todo) };
                leads.push(Rel { target, ..lead });
            }
            let new = name(self, &part, &mut todo);
            self.add(&new, bytes, types.of(&part).unwrap_or("application/octet-stream"), leads)?;
        }
        Ok(called)
    }

    /// Takes the entry `part` out of the glossary's text, and out of its relationships those only the
    /// entry used; answers where it stood. The parts these led to are not written in a file any more;
    /// the document keeps them, as a chart put in from the entry may be drawn from them.
    fn cut(&mut self, glossary: &str, part: &Saved) -> Result<Option<usize>, String> {
        let mut text = self.text(glossary)?;
        let Some(went) = entries(&text)?.into_iter().find(|e| e.saved.as_ref() == Some(part)) else { return Ok(None) };
        text.replace_range(went.at.clone(), "");
        let (mut was, mut is) = (Vec::new(), Vec::new());
        rel_attr_values(&went.body, &mut was, 0);
        rel_attr_values(&parse(&text, glossary)?, &mut is, 0);
        was.retain(|id| !is.contains(id));
        if let Some(info) = self.manifest.parts.get_mut(glossary) {
            let data =
                info.rels.iter().filter(|r| was.contains(&r.id) && rel_is(&r.kind, rt::DIAGRAM_DATA)).filter_map(|r| self.bytes.get(&r.target));
            let data: Vec<String> = data.map(|bytes| String::from_utf8_lossy(bytes).into_owned()).collect();
            let drawn = |id: &str| data.iter().any(|d| d.contains(&format!("relId=\"{id}\"")));
            info.rels.retain(|r| !was.contains(&r.id) && !(rel_is(&r.kind, rt::DIAGRAM_DRAWING) && drawn(&r.id)));
        }
        self.set_text(glossary, &text);
        Ok(Some(went.at.start))
    }

    /// The list of entries is there only while it has one.
    fn close_list(&mut self, glossary: &str) -> Result<(), String> {
        let mut text = self.text(glossary)?;
        if inside(&text, ENTRIES).is_some_and(|all| all.elements.is_empty())
            && let Some((_, at)) = inside(&text, &[ROOT]).and_then(|all| all.elements.into_iter().find(|(name, _)| name == "w:docParts"))
        {
            text.replace_range(at, "");
            self.set_text(glossary, &text);
        }
        Ok(())
    }

    /// The package these parts are, with `main` as its text.
    fn as_package(&self, main: &str) -> Package {
        let mut files = BTreeMap::new();
        let mut types =
            vec![element("ct:Override", &[("PartName", &format!("/{main}")), ("ContentType", Flavor::Document.main_content_type())], Vec::new())];
        for (part, info) in &self.manifest.parts {
            let Some(bytes) = self.bytes.get(part) else { continue };
            if part != main {
                types.push(element("ct:Override", &[("PartName", &format!("/{part}")), ("ContentType", &info.content_type)], Vec::new()));
            }
            let mut rels = PartRels::default();
            for lead in &info.rels {
                let target = if lead.external { lead.target.clone() } else { relative(part, &lead.target) };
                rels.add_with_id(&lead.id, &lead.kind, &target, lead.external);
            }
            files.insert(rels_part(part), rels.xml());
            files.insert(part.clone(), bytes.to_vec());
        }
        let mut root = PartRels::default();
        root.add(rt::OFFICE_DOC, main, false);
        files.insert("_rels/.rels".into(), root.xml());
        files.insert("[Content_Types].xml".into(), marks::markup(&element("ct:Types", &[], types)).unwrap_or_default().into_bytes());
        Package::of(files)
    }
}

/// The styles and lists a package defines.
#[derive(Default)]
struct Defined {
    styles: Option<El>,
    lists: Option<El>,
}

/// The styles and lists some markup names.
#[derive(Clone, Default, PartialEq)]
struct Uses {
    styles: BTreeSet<String>,
    lists: BTreeSet<String>,
}

impl Uses {
    fn extend(&mut self, more: Uses) {
        self.styles.extend(more.styles);
        self.lists.extend(more.lists);
    }
}

impl Defined {
    fn all_styles(&self) -> impl Iterator<Item = &El> {
        self.styles.iter().flat_map(|root| root.children("w:style"))
    }
    fn style(&self, id: &str) -> Option<&El> {
        self.all_styles().find(|s| s.attr("w:styleId") == Some(id))
    }
    fn list(&self, id: &str) -> Option<&El> {
        self.lists.as_ref()?.children("w:num").find(|n| n.attr("w:numId") == Some(id))
    }
    /// The definition `list` numbers by, and its id.
    fn definition(&self, list: &El) -> Option<(String, &El)> {
        let id = list.child_val("w:abstractNumId")?;
        let of = self.lists.as_ref()?.children("w:abstractNum").find(|a| a.attr("w:abstractNumId") == Some(id))?;
        Some((id.to_owned(), of))
    }
    /// What `used` names, and what that names in its turn.
    fn needed(&self, mut used: Uses) -> Uses {
        loop {
            let mut more = used.clone();
            used.styles.iter().filter_map(|id| self.style(id)).for_each(|style| more.extend(uses(style)));
            for list in used.lists.iter().filter_map(|id| self.list(id)) {
                more.extend(uses(list));
                more.extend(self.definition(list).map(|(_, of)| uses(of)).unwrap_or_default());
            }
            if more == used {
                return used;
            }
            used = more;
        }
    }
    /// Whether `e`, of the part with the lists, is one of `needed`, or none of the lists.
    fn is_needed(&self, e: &El, needed: &Uses) -> bool {
        let list = |id: &String| self.list(id).and_then(|list| list.child_val("w:abstractNumId"));
        match e.name.as_str() {
            "w:num" => e.attr("w:numId").is_some_and(|id| needed.lists.contains(id)),
            "w:abstractNum" => needed.lists.iter().any(|id| list(id).is_some() && list(id) == e.attr("w:abstractNumId")),
            _ => true,
        }
    }
}

fn uses(e: &El) -> Uses {
    let mut used = Uses::default();
    if let Some(val) = e.attr("w:val").filter(|v| !v.is_empty()) {
        if NAME_A_STYLE.contains(&e.name.as_str()) {
            used.styles.insert(val.to_owned());
        } else if e.name == "w:numId" && val != "0" {
            used.lists.insert(val.to_owned());
        }
    }
    e.els().for_each(|kid| used.extend(uses(kid)));
    used
}

/// `e` naming each style and list as `styles` and `lists` call it.
fn rename(e: &mut El, styles: &BTreeMap<String, String>, lists: &BTreeMap<String, String>) {
    each(e, &mut |e| {
        let (attr, called) = match e.name.as_str() {
            "w:style" => ("w:styleId", styles),
            "w:numId" => ("w:val", lists),
            name if NAME_A_STYLE.contains(&name) => ("w:val", styles),
            _ => return,
        };
        for (_, v) in e.attrs.iter_mut().filter(|(k, _)| k == attr) {
            if let Some(new) = called.get(v) {
                v.clone_from(new);
            }
        }
    });
}

fn each(e: &mut El, f: &mut dyn FnMut(&mut El)) {
    f(e);
    for kid in &mut e.kids {
        if let Node::El(kid) = kid {
            each(kid, f);
        }
    }
}

fn set(e: &mut El, name: &str, value: &str) {
    for (_, v) in e.attrs.iter_mut().filter(|(k, _)| k == name) {
        value.clone_into(v);
    }
}

fn is_default(style: &El) -> bool {
    style.attr("w:default").is_some_and(|v| v == "1" || v == "true")
}

/// What tells a style from the others, whatever its id is: its kind and its name.
fn called(style: &El) -> (String, String) {
    let name = style.child_val("w:name").or_else(|| style.attr("w:styleId")).unwrap_or_default();
    (style.attr("w:type").unwrap_or("paragraph").to_owned(), name.to_lowercase())
}

/// `id`, or `id` with a number, that is not among `taken`.
fn free_id(id: &str, taken: &mut HashSet<String>) -> String {
    let numbered = (1u32..).map(|n| format!("{id}{n}"));
    std::iter::once(id.to_owned()).chain(numbered).find(|id| taken.insert(id.to_lowercase())).unwrap_or_default()
}

/// Gives the marks and drawings in `body` numbers that none in the glossary has.
fn number(body: &mut El, glossary: &El) {
    fn last(e: &El, of: &dyn Fn(&El) -> Option<u32>) -> Option<u32> {
        of(e).max(e.els().filter_map(|kid| last(kid, of)).max())
    }
    let ranges = |e: &El| e.attrs.iter().find(|(k, _)| k == "w:id")?.1.parse().ok();
    let drawings = |e: &El| e.attrs.iter().find(|(k, _)| k == "id").filter(|_| e.name == "wp:docPr")?.1.parse().ok();
    let after = [last(glossary, &ranges), last(glossary, &drawings)].map(|last| last.map_or(0, |last| last.saturating_add(1)));
    each(body, &mut |e| {
        let is = [ranges(e), drawings(e)];
        for ((is, after), name) in is.into_iter().zip(after).zip(["w:id", "id"]) {
            if let Some(is) = is {
                set(e, name, &is.saturating_add(after).to_string());
            }
        }
    });
}

/// An id for an entry, from what it says.
fn guid(of: &str) -> String {
    let (a, b) = (digest(of), digest(&format!("{of}\n")));
    format!("{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFF, (b >> 48) & 0xFFF, b & 0xFFFF_FFFF_FFFF)
}

/// An entry of the glossary: where it stands in the part, and what it holds.
struct Entry {
    /// `None` for one that is not listed.
    saved: Option<Saved>,
    at: Range<usize>,
    body: El,
}

fn entries(text: &str) -> Result<Vec<Entry>, String> {
    let root = xml::parse(text.as_bytes()).map_err(|e| format!("the parts saved with the document cannot be read: {e}"))?;
    let all = root.child("w:docParts").into_iter().flat_map(|all| all.children("w:docPart"));
    let places = inside(text, ENTRIES).map(|all| all.elements).unwrap_or_default().into_iter().filter(|(name, _)| name == "w:docPart");
    let of = |(entry, (_, at)): (&El, (String, Range<usize>))| {
        let about = entry.child("w:docPartPr");
        let name = about.and_then(|a| a.child_val("w:name")).filter(|name| !name.is_empty());
        let category = about.and_then(|a| a.child("w:category"));
        let gallery = category.and_then(|c| Gallery::in_file(c.child_val("w:gallery")?));
        let category = category.and_then(|c| c.child_val("w:name")).unwrap_or_default();
        Entry {
            saved: name.zip(gallery).map(|(name, gallery)| Saved { name: name.to_owned(), gallery, category: category.to_owned() }),
            at,
            body: entry.child("w:docPartBody").cloned().unwrap_or_default(),
        }
    };
    Ok(all.zip(places).map(of).collect())
}

/// What is directly inside an element of a part's text.
struct Inside {
    /// The element itself when it closes itself (`<w:docParts/>`).
    closed: Option<Range<usize>>,
    content: Range<usize>,
    elements: Vec<(String, Range<usize>)>,
}

/// Inside the element at `path` of `text`, the root first. `None` when it has no such element.
fn inside(text: &str, path: &[&str]) -> Option<Inside> {
    let mut reader = NsReader::from_str(text);
    reader.config_mut().check_end_names = false;
    let (mut depth, mut matched) = (0usize, 0usize);
    let mut content = None;
    let mut open = None;
    let mut elements = Vec::new();
    loop {
        let from = usize::try_from(reader.buffer_position()).ok()?;
        let (name, event) = {
            let (namespace, event) = reader.read_resolved_event().ok()?;
            let name = match &event {
                Event::Start(e) | Event::Empty(e) => xml::canonical(&namespace, e.local_name().as_ref()),
                _ => String::new(),
            };
            (name, event)
        };
        let to = usize::try_from(reader.buffer_position()).ok()?;
        match event {
            Event::Start(_) => {
                if content.is_some() {
                    if depth == path.len() {
                        open = Some((name, from));
                    }
                } else if depth == matched && path.get(depth) == Some(&name.as_str()) {
                    matched += 1;
                    content = (matched == path.len()).then_some(to);
                }
                depth += 1;
            }
            Event::Empty(_) => {
                if content.is_some() {
                    if depth == path.len() {
                        elements.push((name, from..to));
                    }
                } else if depth == matched && matched + 1 == path.len() && path.get(depth) == Some(&name.as_str()) {
                    return Some(Inside { closed: Some(from..to), content: to..to, elements });
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1)?;
                if let Some(start) = content {
                    if depth == path.len() {
                        elements.extend(open.take().map(|(name, at)| (name, at..to)));
                    } else if depth + 1 == path.len() {
                        return Some(Inside { closed: None, content: start..from, elements });
                    }
                } else {
                    matched = matched.min(depth);
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

impl Inside {
    /// `text` with each of `pieces`, in order, put in at its place.
    fn with(&self, text: &str, pieces: &[(usize, String)]) -> String {
        if let Some(tag) = &self.closed {
            let part = |range: (usize, usize)| text.get(range.0..range.1).unwrap_or_default();
            let (before, after) = (part((0, tag.start)), part((tag.end, text.len())));
            let open = part((tag.start, tag.end)).trim_end_matches('>').trim_end_matches('/').trim_end();
            let name = open.trim_start_matches('<').split(char::is_whitespace).next().unwrap_or_default();
            let all: String = pieces.iter().map(|(_, piece)| piece.as_str()).collect();
            return format!("{before}{open}>{all}</{name}>{after}");
        }
        let mut out = text.to_owned();
        for (at, piece) in pieces.iter().rev() {
            out.insert_str(*at, piece);
        }
        out
    }
}

/// `e` as markup for a part whose root is `root`: it declares the prefixes it uses, and that a
/// program may pass over the newer ones where the root does not say so.
fn markup(e: &El, root: &El) -> Result<String, String> {
    let mut known = Vec::new();
    marks::prefixes(e, &mut known, 0);
    let mut used: Vec<&str> = known;
    fn required<'a>(e: &'a El, out: &mut Vec<&'a str>) {
        out.extend(e.attr("Requires").into_iter().flat_map(str::split_whitespace));
        e.els().for_each(|kid| required(kid, out));
    }
    required(e, &mut used);
    let said: Vec<&str> = root.attr("mc:Ignorable").into_iter().flat_map(str::split_whitespace).collect();
    let pass: Vec<&str> = PASSED_OVER.into_iter().filter(|p| used.contains(p) && !said.contains(p)).collect();
    if !pass.is_empty() {
        used.push("mc");
    }
    let body = e.to_xml();
    let rest = body.get(1 + e.name.len()..).ok_or("an empty element")?;
    let mut out = format!("<{}", e.name);
    for (prefix, uri) in xml::NAMESPACES.iter().chain(xml::OTHER_NAMESPACES).filter(|(p, _)| *p != "xml" && used.contains(p)) {
        out.push_str(&format!(" xmlns:{prefix}=\"{}\"", xml::esc(uri)));
    }
    if !pass.is_empty() {
        out.push_str(&format!(" mc:Ignorable=\"{}\"", pass.join(" ")));
    }
    out.push_str(rest);
    Ok(out)
}

fn parse(text: &str, part: &str) -> Result<El, String> {
    xml::parse(text.as_bytes()).map_err(|_| unreadable(part))
}

fn unreadable(part: &str) -> String {
    format!("the parts saved with the document cannot be read: {part} is missing or damaged")
}

fn not_here() -> String {
    "the parts saved with the document are not loaded here: a .kdoc only names them, and the app it is edited in stores them. Open the \
     document in the editor, or work in a Word document (.docx), which holds its parts itself"
        .into()
}

fn full() -> String {
    format!(
        "the document has no room for another saved part: those it has lead to as many pictures, charts and links as they can \
         ({MAX_EMBEDDED_RELS}). Delete one that has some first"
    )
}

/// A file may number a list or a relationship with the last number there is.
fn no_number() -> String {
    "the saved parts of the document use the last number there is for what they need, so this file takes no more of them".into()
}
