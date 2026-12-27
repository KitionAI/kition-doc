//! Writing a document over the file it was read from: what nobody changed is as the file has it.
//!
//! The package is written twice, from the document as it was read and from the document as it is.
//! A part that is the same in both is the file's, with what Kition does not read of it; one that
//! changed keeps what nobody changed in it ([`kition_office_core::original`]). For that the two
//! writings call things what the file calls them: their parts, the numbers of their notes and
//! comments and their default style ([`Names`]). New things get names and numbers that nothing in
//! the file has, whether Kition reads it or not.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kition_doc_doc::{Comment, Document, PartKind};
use kition_office_core::original::{self, File, Limits, Parts, Rules, free_name};

use crate::names::{Names, all_para_ids, para_ids, without_para_ids};
use crate::package::{
    FONT_TABLE_PART, MAX_ENTRIES, MAX_TOTAL, PEOPLE_PART, Rels, THEME_PART, VBA_PROJECT_PART, check_parts, rel_is, rels_part, rt, zip_entries,
};
use crate::write::{Beside, KeptStyles, Written, parts_of, write_as, written};
use crate::{DocxError, Flavor};

const UNPACKED: Limits = Limits { total: MAX_TOTAL, parts: MAX_ENTRIES };

/// What is wrong once anything changed: the small picture shows the first page.
const NEVER: &[&str] = &["thumbnail"];
/// What only a document with macros has.
const MACROS: &[&str] = &["vbaProject", "vbaProjectSignature", "wordVbaData", "keyMapCustomizations", "attachedToolbars"];

const MAIN: &str = "word/document.xml";
const COMMENTS: &str = "word/comments.xml";
/// The parts there is one of, by the relationship of the main part to it, and what the writer calls
/// them.
const SINGLE: &[(&str, &str)] = &[
    (rt::STYLES, "word/styles.xml"),
    (rt::NUMBERING, "word/numbering.xml"),
    (rt::SETTINGS, "word/settings.xml"),
    (rt::THEME, THEME_PART),
    (rt::FONT_TABLE, FONT_TABLE_PART),
    (rt::FOOTNOTES, "word/footnotes.xml"),
    (rt::ENDNOTES, "word/endnotes.xml"),
    (rt::COMMENTS, COMMENTS),
    (rt::COMMENTS_EX, "word/commentsExtended.xml"),
    (rt::COMMENTS_IDS, "word/commentsIds.xml"),
    (rt::COMMENTS_EXTENSIBLE, "word/commentsExtensible.xml"),
    (rt::PEOPLE, PEOPLE_PART),
    (rt::VBA_PROJECT, VBA_PROJECT_PART),
];

/// A document, and what the file it goes into calls its things.
#[derive(Clone, Copy, Debug)]
pub struct Named<'a> {
    pub doc: &'a Document,
    pub names: &'a Names,
}

/// `now` as a package of the kind `flavor`, over the one it was read from: `file`, which reads as
/// `base`. `own_properties`: what the file says of itself (its properties) is `now`'s alone, for a
/// new document made from it, and for one whose properties were taken out. With the package, the
/// names of the new file; none where the file is of a form that cannot be written over, and the
/// document was written alone.
pub fn write_over<K>(
    now: Named<'_>,
    base: Named<'_>,
    file: &File<K>,
    flavor: Flavor,
    own_properties: bool,
) -> Result<(Vec<u8>, Option<Names>), DocxError> {
    let Some(theirs) = Parts::unpack(&file.bytes, UNPACKED).ok().and_then(Theirs::of) else {
        return write_as(now.doc, flavor).map(|bytes| (bytes, None));
    };
    // What an earlier save bound to nothing is not bound there.
    let mut freed = now.names.freed.clone();
    let read = crate::bound::unbound(base.doc, &freed);
    let was = crate::bound::Was { doc: &read, file: &theirs.parts, filled: &now.names.filled };
    loop {
        let doc = crate::bound::unbound(now.doc, &freed);
        let (mut parts, names) = match theirs.over(Named { doc: &doc, ..now }, Named { doc: &read, ..base }, flavor, own_properties)? {
            Over::Same => return Ok((file.bytes.to_vec(), Some(now.names.clone()))),
            Over::Alone => return write_as(now.doc, flavor).map(|bytes| (bytes, None)),
            Over::Parts(parts, names) => (parts, names),
        };
        // What was filled in where the file shows other data of its own goes there too.
        let settled = crate::bound::settle(&parts, &doc, Some(&was));
        if settled.left.is_subset(&freed) {
            settled.data.into_iter().for_each(|(name, bytes)| parts.put(&name, bytes));
            // What the file had and keeps was opened with it already, whatever is in it.
            let as_it_was = |name: &str, bytes: &Vec<u8>| theirs.parts.get(name).is_some_and(|had| **had == *bytes);
            check_parts(parts.names().filter_map(|name| parts.get(name).map(|bytes| (name, bytes.as_slice(), as_it_was(name, bytes)))))?;
            let bytes = parts.pack().map_err(|e| DocxError::Zip(e.to_string()))?;
            return Ok((bytes, Some(Names { filled: settled.filled, freed, ..*names })));
        }
        freed.extend(settled.left);
    }
}

/// A document over the file it was read from.
enum Over {
    /// It is that file.
    Same,
    /// The file is of a form that cannot be written over.
    Alone,
    Parts(Parts, Box<Names>),
}

/// `now` as a file of it reads, written and read back once, with the names the file it was read from
/// has for its things.
pub fn reread(now: Named<'_>) -> Result<(Document, Names), DocxError> {
    let beside =
        Beside { macros: now.names.flavor.macros(), last_change: 0, last_drawing: 0, notes: [false; 2], threads: true, ids: true, styles: true };
    // The controls are others then, by other numbers.
    let free = crate::bound::unbound(now.doc, &now.names.freed);
    let written = written(&free, now.names.flavor, beside, now.names, &KeptStyles::of(&free))?;
    let (doc, _, read) = crate::read::read_named(&zip_entries(&written.entries)?)?;
    let called = |name: &str| written.stories.iter().find(|(_, own)| own == name).and_then(|(id, _)| now.names.stories.get(id)).cloned();
    let stories = read.stories.iter().filter_map(|(id, name)| Some((*id, called(name)?))).collect();
    let theirs = now.names.clone();
    let names = Names { stories, notes: read.notes, comments: read.comments, filled: BTreeSet::new(), freed: BTreeSet::new(), ..theirs };
    Ok((doc, names))
}

/// The ids of paragraphs and rows Kition gave the open document, which its file does not have.
struct Given {
    /// Those the new file has to say: another document would be given others.
    new: HashSet<u32>,
    /// The others: who reads the file gives its paragraphs the same.
    left: HashSet<u32>,
}

/// A paragraph without an id gets one from its place and its text ([`Document::ensure_para_ids`]). As
/// long as that is the one it has in the open document, nothing is written for it into a file that has
/// no ids.
fn given(now: &Document, base: Named<'_>) -> Given {
    let mut given = Given { new: HashSet::new(), left: all_para_ids(base.doc).difference(&base.names.paragraphs).copied().collect() };
    // The headers count by their place among the headers, the notes among the notes: where one came
    // or went, that of the others may be another. What stands beside the comments names their
    // paragraphs, so once anything is new there these have to say their ids.
    let of_kind = |doc: &Document, kind| doc.parts.iter().filter(|(_, part)| part.kind == kind).map(|(id, _)| *id).collect::<Vec<_>>();
    let kinds = [PartKind::Header, PartKind::Footer, PartKind::Footnote, PartKind::Endnote, PartKind::Comment, PartKind::TextBox];
    for kind in kinds {
        if given.left.is_empty() {
            return given;
        }
        let is = of_kind(now, kind);
        if is != of_kind(base.doc, kind) || (kind == PartKind::Comment && now.comments != base.doc.comments) {
            let mut ids = Vec::new();
            is.iter().filter_map(|part| now.parts.get(part)).for_each(|part| para_ids(&part.blocks, 0, &mut ids));
            given.said(ids);
        }
    }
    // The ids a reader gives those that are left, by the ones they have. A document may count its
    // parts another way than who reads the file does: there both sides are off by the same.
    let read = |doc: &Document, left: &HashSet<u32>| {
        let mut read = without_para_ids(doc, left);
        read.ensure_para_ids();
        let ids = |doc: &Document| {
            let mut out = [Vec::new(), Vec::new()];
            para_ids(&doc.body, 0, &mut out[0]);
            doc.parts.values().for_each(|part| para_ids(&part.blocks, 0, &mut out[1]));
            out
        };
        let pairs = |(is, read): (Vec<u32>, Vec<u32>)| is.into_iter().zip(read).filter(|(is, _)| left.contains(is)).collect::<Vec<_>>();
        let [body, parts] = ids(doc);
        let [read_body, read_parts] = ids(&read);
        (pairs((body, read_body)), pairs((parts, read_parts)))
    };
    let mut in_parts = Vec::new();
    base.doc.parts.values().for_each(|part| para_ids(&part.blocks, 0, &mut in_parts));
    let was: HashMap<u32, u32> =
        if in_parts.iter().any(|id| given.left.contains(id)) { read(base.doc, &given.left).1.into_iter().collect() } else { HashMap::new() };
    // One that is said may take the place of another that was given.
    for _ in 0..4 {
        let (body, parts) = read(now, &given.left);
        let others = body.into_iter().filter(|(is, read)| is != read).chain(parts.into_iter().filter(|(is, read)| was.get(is) != Some(read)));
        let others: Vec<u32> = others.map(|(is, _)| is).collect();
        if others.is_empty() {
            return given;
        }
        given.said(others);
    }
    given.new.extend(given.left.drain());
    given
}

impl Given {
    /// The file has to say those of `ids` it does not.
    fn said(&mut self, ids: Vec<u32>) {
        self.new.extend(ids.into_iter().filter(|id| self.left.remove(id)));
    }
}

/// The file a document is written over.
struct Theirs {
    parts: Parts,
    main: String,
    /// What its main part leads to.
    leads: Rels,
}

/// One writing of the document, under the names the file has.
struct Placed {
    parts: Parts,
    stories: BTreeMap<u32, String>,
    mentions: Option<String>,
    names: Names,
    comments: Vec<(u32, String)>,
}

impl Theirs {
    fn of(parts: Parts) -> Option<Theirs> {
        let main = leads(&parts, "").by_type(rt::OFFICE_DOC).filter(|lead| !lead.external)?.target.clone();
        let main = parts.spelled(&main)?.to_owned();
        let leads = leads(&parts, &main);
        Some(Theirs { parts, main, leads })
    }

    /// The parts of `now` over those of this file, which reads as `base` ([`write_over`]).
    fn over(&self, now: Named<'_>, base: Named<'_>, flavor: Flavor, own_properties: bool) -> Result<Over, DocxError> {
        let names = self.names_of(now, base);
        let given = given(now.doc, base);
        let known = if given.new.is_empty() { Cow::Borrowed(base.doc) } else { Cow::Owned(without_para_ids(base.doc, &given.new)) };
        // Both writings are of the file's kind: the main part says of itself which it is.
        let kind = base.names.flavor;
        let beside = self.beside(flavor.macros());
        let says_more = |comment: &Comment| comment.parent.is_some() || comment.resolved || !comment.date_utc.is_empty();
        let threads = beside.threads || now.doc.comments.values().any(says_more);
        let [was, is] = KeptStyles::of_both(&known, now.doc);
        let as_read = Beside { macros: kind.macros(), ids: false, ..beside };
        let before = self.placed(parts_of(&known, kind, as_read, base.names, &was), base.names);
        let after = self.placed(written(now.doc, kind, Beside { threads, ..beside }, &names, &is)?, &names);
        let (Some(mut before), Some(after)) = (before, after) else { return Ok(Over::Alone) };
        // A file without styles gets those of the document once anything names one it did not before.
        if self.single(rt::STYLES).is_none() && !styles_named(&after.parts).is_subset(&styles_named(&before.parts)) {
            let placed = self.placed(parts_of(&known, kind, Beside { styles: false, ..as_read }, base.names, &was), base.names);
            let Some(without) = placed else { return Ok(Over::Alone) };
            before = without;
        }
        if !own_properties && kind == flavor && before.parts.alike(&after.parts) {
            return Ok(Over::Same);
        }
        let mut own = self.unmarked_comments(&before, &after, &names, &given.new);
        if own_properties {
            own.extend(["core", "app", "custom"].map(|of| format!("docprops/{of}.xml")));
        }
        let never = [NEVER, if flavor.macros() { &[] } else { MACROS }].concat();
        let rules = Rules { never: &never, own: &own, grammar: crate::grammar::of };
        let mut parts = original::over(&self.parts, &before.parts, &after.parts, &rules);
        if kind != flavor && !parts.set_type(&self.main, flavor.main_content_type()) {
            return Ok(Over::Alone);
        }
        let is_there = |name: &String| parts.get(name).is_some();
        let next = Names {
            flavor,
            stories: after.stories.into_iter().filter(|(_, name)| is_there(name)).collect(),
            mentions: after.mentions.filter(is_there),
            taken: BTreeSet::new(),
            paragraphs: all_para_ids(now.doc).difference(&given.left).copied().collect(),
            ..after.names
        };
        Ok(Over::Parts(parts, Box::new(next)))
    }

    /// What the file calls the things of `now`, without the names of what went: a new header or
    /// comment may have the number of one that is there no more.
    fn names_of(&self, now: Named<'_>, base: Named<'_>) -> Names {
        let mut names = now.names.clone();
        let footer = |name: &str| self.leads.list.iter().any(|lead| rel_is(&lead.kind, rt::FOOTER) && lead.target.eq_ignore_ascii_case(name));
        names.stories.retain(|id, name| now.doc.parts.get(id).is_some_and(|part| (part.kind == PartKind::Footer) == footer(name)));
        let durable = |doc: &Document, id: &u32| doc.comments.get(id).map(|comment| comment.durable_id.clone()).filter(|id| !id.is_empty());
        let was: HashMap<&String, String> = base.names.comments.iter().filter_map(|(id, number)| Some((number, durable(base.doc, id)?))).collect();
        names.comments.retain(|id, number| durable(now.doc, id).is_none_or(|is| was.get(&*number).is_none_or(|was| *was == is)));
        names.taken = base.names.comments.values().cloned().collect();
        let numbering = self.single(rt::NUMBERING).and_then(|name| self.parts.get(name)).map_or(&[][..], |bytes| bytes.as_slice());
        names.number_lists(now.doc, ["w:numId", "w:abstractNumId"].map(|of| numbers(numbering, of).collect()));
        names
    }

    /// The part of the file with this relationship to its main part.
    fn single(&self, kind: &str) -> Option<&str> {
        self.leads.by_type(kind).filter(|lead| !lead.external).and_then(|lead| self.parts.spelled(&lead.target))
    }

    /// What the writer goes by for this file.
    fn beside(&self, macros: bool) -> Beside {
        let xml = || self.parts.names().filter(|name| name.ends_with(".xml")).filter_map(|name| self.parts.get(name));
        let last = |attribute: &str| last_before_a_gap(xml().flat_map(|bytes| numbers(bytes, attribute)).collect());
        Beside {
            macros,
            last_change: last("w:id"),
            last_drawing: last("id"),
            notes: [rt::FOOTNOTES, rt::ENDNOTES].map(|kind| self.single(kind).is_some()),
            threads: self.single(rt::COMMENTS_EX).is_some(),
            ids: true,
            styles: true,
        }
    }

    /// The parts of `written` called what the file calls them; a new one takes a name nothing in the
    /// file has. `None` where that cannot be.
    fn placed(&self, written: Written, names: &Names) -> Option<Placed> {
        let mut parts = Parts::default();
        for (name, bytes) in written.entries {
            let own = !written.kept.contains(&name) && name.starts_with("word/") && name.ends_with(".xml");
            let bytes = if own { with_lists(with_normal(bytes, &name, names.normal.as_deref()), names) } else { bytes };
            parts.put(&name, bytes);
        }
        // What each is called now, and the file's parts that are given.
        let mut called: BTreeMap<String, String> = BTreeMap::new();
        let mut given: BTreeSet<String> = BTreeSet::new();
        let mut give = |was: &str, is: &str| {
            if parts.get(was).is_some() && given.insert(is.to_ascii_lowercase()) {
                called.insert(was.to_owned(), is.to_owned());
            }
        };
        give(MAIN, &self.main);
        for (kind, name) in SINGLE {
            if let Some(is) = self.single(kind) {
                give(name, is);
            }
        }
        for (story, name) in &written.stories {
            if let Some(is) = names.stories.get(story).and_then(|is| self.parts.spelled(is)) {
                give(name, is);
            }
        }
        if let (Some(name), Some(is)) = (&written.mentions, names.mentions.as_ref().and_then(|is| self.parts.spelled(is))) {
            give(name, is);
            if let (Some(name), Some(is)) = (props_of(&parts, name), props_of(&self.parts, is)) {
                give(&name, &is);
            }
        }
        // The others: the file's of the same bytes, whatever that calls it.
        let mut of_length: HashMap<usize, Vec<&str>> = HashMap::new();
        for name in self.parts.names().filter(|name| !of_package(name)) {
            of_length.entry(self.parts.get(name).map_or(0, |bytes| bytes.len())).or_default().push(name);
        }
        for name in parts.names().filter(|name| !of_package(name)).map(str::to_owned).collect::<Vec<_>>() {
            if called.contains_key(&name) {
                continue;
            }
            let bytes = parts.get(&name)?;
            let free = |is: &str| !given.contains(&is.to_ascii_lowercase());
            let same = self.parts.get(&name).is_some_and(|theirs| theirs == bytes || written.kept.contains(&name));
            let is = if same && free(&name) {
                name.clone()
            } else if let Some(is) =
                of_length.get(&bytes.len()).and_then(|names| names.iter().find(|is| free(is) && self.parts.get(is) == Some(bytes)))
            {
                (*is).to_owned()
            } else {
                free_name(&name, |is| self.parts.get(is).is_none() && free(is))
            };
            given.insert(is.to_ascii_lowercase());
            called.insert(name, is);
        }
        let is = |name: &str| called.get(name).cloned().unwrap_or_else(|| name.to_owned());
        Some(Placed {
            stories: written.stories.iter().map(|(story, name)| (*story, is(name))).collect(),
            mentions: written.mentions.as_deref().map(is),
            parts: parts.renamed(&called)?,
            names: written.names,
            comments: written.comments,
        })
    }

    /// The part with the comments, where it must be Kition's own: who answers whom and what is
    /// resolved is said beside it of the comments by the ids of their paragraphs, which the file's
    /// does not have for all of them.
    fn unmarked_comments(&self, before: &Placed, now: &Placed, names: &Names, said: &HashSet<u32>) -> BTreeSet<String> {
        let Some(name) = self.single(rt::COMMENTS) else { return BTreeSet::new() };
        let beside = [rt::COMMENTS_EX, rt::COMMENTS_IDS].map(|kind| {
            let written = SINGLE.iter().find(|(of, _)| *of == kind).map(|(_, name)| *name).unwrap_or_default();
            self.single(kind).unwrap_or(written).to_owned()
        });
        let differs = beside.iter().chain(&now.mentions).any(|name| before.parts.get(name) != now.parts.get(name));
        let theirs = self.parts.get(name).map(|bytes| String::from_utf8_lossy(bytes)).unwrap_or_default();
        let marked = |paragraph: &str| u32::from_str_radix(paragraph, 16).is_ok_and(|id| said.contains(&id)) || theirs.contains(paragraph);
        let unmarked = |(comment, paragraph): &(u32, String)| names.comments.contains_key(comment) && !marked(paragraph);
        if differs && now.comments.iter().any(unmarked) { BTreeSet::from([name.to_ascii_lowercase()]) } else { BTreeSet::new() }
    }
}

/// Whether a part belongs to the package and not to the document: its properties, its records.
fn of_package(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".rels") || name == "[content_types].xml" || name.starts_with("docprops/")
}

/// The part with the properties of a part with custom XML.
fn props_of(parts: &Parts, name: &str) -> Option<String> {
    let props = leads(parts, name).by_type(crate::doc_id::CUSTOM_XML_PROPS).filter(|lead| !lead.external)?.target.clone();
    parts.spelled(&props).map(str::to_owned)
}

/// What the part `name` leads to; the package itself where that is empty.
fn leads(parts: &Parts, name: &str) -> Rels {
    let root = parts.get(&rels_part(name)).and_then(|bytes| crate::xml::parse(bytes).ok());
    root.map(|root| Rels::of(&root, name)).unwrap_or_default()
}

/// The part `name` as written, with the file's id of the default paragraph style where the writer
/// says `Normal`.
fn with_normal(bytes: Vec<u8>, name: &str, normal: Option<&str>) -> Vec<u8> {
    let Some(normal) = normal.filter(|_| name.starts_with("word/") && name.ends_with(".xml")) else { return bytes };
    let Ok(text) = std::str::from_utf8(&bytes) else { return bytes };
    let id = crate::xml::esc(normal);
    let mut out = Cow::Borrowed(text);
    for (before, after) in [
        ("<w:pStyle w:val=\"", "\"/>"),
        ("<w:basedOn w:val=\"", "\"/>"),
        ("<w:next w:val=\"", "\"/>"),
        ("<w:link w:val=\"", "\"/>"),
        (" w:styleId=\"", "\""),
    ] {
        let ours = format!("{before}Normal{after}");
        if out.contains(&ours) {
            out = Cow::Owned(out.replace(&ours, &format!("{before}{id}{after}")));
        }
    }
    match out {
        Cow::Borrowed(_) => bytes,
        Cow::Owned(text) => text.into_bytes(),
    }
}

/// The part as written, with the numbers the file has for lists and their definitions where the
/// document has its own.
fn with_lists(bytes: Vec<u8>, names: &Names) -> Vec<u8> {
    let differs = |numbers: &BTreeMap<u32, u32>| numbers.iter().any(|(own, theirs)| own != theirs);
    if !differs(&names.lists) && !differs(&names.definitions) {
        return bytes;
    }
    let Ok(mut text) = String::from_utf8(bytes.clone()) else { return bytes };
    for (before, numbers) in [
        ("<w:numId w:val=\"", &names.lists),
        ("<w:num w:numId=\"", &names.lists),
        ("<w:abstractNumId w:val=\"", &names.definitions),
        ("<w:abstractNum w:abstractNumId=\"", &names.definitions),
    ] {
        let mut pieces = text.split(before);
        let mut out = pieces.next().unwrap_or_default().to_owned();
        for piece in pieces {
            out.push_str(before);
            let (own, rest) = piece.split_at(piece.find('"').unwrap_or(0));
            match own.parse().ok().and_then(|own: u32| numbers.get(&own)) {
                Some(theirs) => out.push_str(&theirs.to_string()),
                None => out.push_str(own),
            }
            out.push_str(rest);
        }
        text = out;
    }
    text.into_bytes()
}

/// The styles the text, its tables and paragraphs name, by their ids.
fn styles_named(parts: &Parts) -> BTreeSet<&str> {
    let texts = parts.names().filter(|name| name.ends_with(".xml") && !name.ends_with("styles.xml")).filter_map(|name| parts.get(name));
    let mut out = BTreeSet::new();
    for text in texts.filter_map(|bytes| std::str::from_utf8(bytes).ok()) {
        for of in ["<w:pStyle w:val=\"", "<w:rStyle w:val=\"", "<w:tblStyle w:val=\""] {
            out.extend(text.match_indices(of).filter_map(|(at, _)| text.get(at + of.len()..)?.split('"').next()));
        }
    }
    out
}

/// The numbers a part gives in the attribute `name`.
fn numbers<'a>(bytes: &'a [u8], name: &'a str) -> impl Iterator<Item = u32> + 'a {
    let text = std::str::from_utf8(bytes).unwrap_or_default();
    text.match_indices(name).filter_map(move |(at, _)| {
        text.get(..at)?.ends_with(|c: char| c.is_ascii_whitespace()).then_some(())?;
        let value = text.get(at + name.len()..)?.trim_ascii_start().strip_prefix('=')?.trim_ascii_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = value.get(1..)?;
        value.get(..value.find(quote).filter(|end| *end <= 10)?)?.parse().ok()
    })
}

/// The number after which a million are free: the highest in nearly every file, and where a program
/// gave numbers at random the lowest that leaves such a gap.
fn last_before_a_gap(numbers: BTreeSet<u32>) -> u32 {
    const GAP: u32 = 1_000_000;
    let mut last = 0;
    for number in numbers {
        if number.saturating_sub(last) > GAP {
            break;
        }
        last = number;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_numbers_follow_those_of_the_file() {
        let text = br#"<w:p w:id="7"/><w:ins w:id = '12' w:author="4"/><x id="900000000"/><x w:id="-1"/><x id="rId4"/>"#;
        assert_eq!(last_before_a_gap(numbers(text, "w:id").collect()), 12);
        assert_eq!(last_before_a_gap(numbers(text, "id").collect()), 0, "far below one given at random");
        assert_eq!(last_before_a_gap(BTreeSet::new()), 0);
    }

    #[test]
    fn lists_are_numbered_as_the_file_has_them() {
        let names = Names { lists: BTreeMap::from([(1, 7), (7, 8)]), definitions: BTreeMap::from([(1, 9)]), ..Names::default() };
        let part =
            br#"<w:abstractNum w:abstractNumId="1"/><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:numId w:val="7"/><w:numId w:val="0"/>"#;
        let is = String::from_utf8(with_lists(part.to_vec(), &names)).unwrap();
        let own =
            r#"<w:abstractNum w:abstractNumId="9"/><w:num w:numId="7"><w:abstractNumId w:val="9"/></w:num><w:numId w:val="8"/><w:numId w:val="0"/>"#;
        assert_eq!(is, own);
    }

    #[test]
    fn the_default_style_is_called_what_the_file_calls_it() {
        let part = br#"<w:pStyle w:val="Normal"/><w:style w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:t>"Normal"</w:t>"#.to_vec();
        let is = String::from_utf8(with_normal(part.clone(), "word/styles.xml", Some("a"))).unwrap();
        assert_eq!(is, r#"<w:pStyle w:val="a"/><w:style w:styleId="a"><w:name w:val="Normal"/></w:style><w:t>"Normal"</w:t>"#);
        assert_eq!(with_normal(part.clone(), "word/styles.xml", None), part);
    }
}
