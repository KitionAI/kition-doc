//! The bibliography's sources in a `.docx` file: a custom XML part, `b:Sources` (ECMA-376 Part 1,
//! section 22.6), where office programs keep what a document's `CITATION` fields name.
//!
//! The part a file has is kept as it is while the document has the same sources. When they
//! changed, only what changed in them is written anew ([`part`]): a source says more than Kition
//! shows (editors, an edition, the day a page was read), and that stays.

use kition_doc_doc::{Document, Source};
use quick_xml::events::Event;

use crate::doc_id::CUSTOM_XML;
use crate::package::{KEPT_PARTS, rel_is};
use crate::xml::{self, El, Node, esc};

/// The bibliography's namespace, `b` in this crate's names.
pub(crate) const NAMESPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
/// The `ds:itemID` of a part made here, without the end that makes it another where one has it.
const ITEM_ID: &str = "{0D5E3A71-52C4-4B0F-8E29-";
const ITEM_ID_END: u64 = 0x6B69_7469_736F;

/// The citation styles as a file names them: Kition's word, the stylesheet office programs write
/// them with, its name and its version.
const STYLES: [[&str; 4]; 4] = [
    ["apa", r"\APASixthEditionOfficeOnline.xsl", "APA", "6"],
    ["mla", r"\MLASeventhEditionOfficeOnline.xsl", "MLA", "7"],
    ["chicago", r"\CHICAGO.XSL", "Chicago", "16"],
    ["ieee", r"\IEEE2006OfficeOnline.xsl", "IEEE", "2006"],
];
/// The names files give each of these besides its word, in small letters.
const STYLE_NAMES: [&[&str]; 4] = [
    &["apa fifth edition", "apa sixth edition", "apa seventh edition"],
    &["mla sixth edition", "mla seventh edition", "mla eighth edition", "mla ninth edition"],
    &["chicago fifteenth edition", "chicago sixteenth edition", "chicago seventeenth edition"],
    &["ieee 2006", "ieee - reference order"],
];
/// The attributes of the list of sources that name the style.
const STYLE_ATTRIBUTES: [&str; 3] = ["SelectedStyle", "StyleName", "Version"];

/// The elements that hold each text of a source ([`texts`]), the usual one first.
const ELEMENTS: [&[&str]; 8] = [
    &["b:Title", "b:InternetSiteTitle"],
    &["b:Year"],
    &["b:Publisher", "b:Institution", "b:ProductionCompany"],
    &["b:City"],
    &["b:JournalName", "b:PeriodicalTitle"],
    &["b:Volume"],
    &["b:Pages"],
    &["b:URL"],
];

/// Who made the work, each kind by its own word: the first of these a source names is its author.
/// An editor or a translator is not one, nor who the book is by that a section is in.
const MAKERS: [&str; 8] = ["b:Author", "b:Director", "b:Artist", "b:Composer", "b:Writer", "b:Inventor", "b:Interviewee", "b:Performer"];

fn texts(s: &mut Source) -> [&mut String; 8] {
    [&mut s.title, &mut s.year, &mut s.publisher, &mut s.city, &mut s.journal, &mut s.volume, &mut s.pages, &mut s.url]
}

/// The document's sources and the style of its citations as the file has them.
pub(crate) fn read(doc: &mut Document) {
    if let Some((_, _, root)) = kept(doc) {
        doc.sources = sources(&root);
        doc.settings.citation_style = style(&root).map(str::to_owned);
    }
}

/// Whether the file names a style whose results should stand until a style is chosen.
pub fn unknown_citation_style(doc: &Document) -> bool {
    doc.settings.citation_style.is_none()
        && kept(doc).is_some_and(|(_, _, root)| {
            ["StyleName", "SelectedStyle"].iter().any(|name| root.attr(name).is_some_and(|value| !value.trim().is_empty())) && style(&root).is_none()
        })
}

/// The citation style a file names, by its name or else by its stylesheet; `None` for one Kition
/// does not have, which stays in the file as it is until another is chosen.
fn style(root: &El) -> Option<&'static str> {
    let says = |name: &str| root.attr(name).map(|text| text.trim().to_ascii_lowercase()).filter(|text| !text.is_empty());
    let file = |path: &str| path.rsplit(['\\', '/']).next().map(str::to_ascii_lowercase);
    let name = says("StyleName");
    let sheet = says("SelectedStyle").as_deref().and_then(file);
    let is = |([word, own, ..], names): &(&[&str; 4], &&[&str])| match &name {
        // The whole name: a style of someone's own begins and ends as it likes.
        Some(name) => name.as_str() == *word || names.contains(&name.as_str()),
        None => sheet.is_some() && (sheet == file(own) || sheet == Some(format!("{word}.xsl"))),
    };
    STYLES.iter().zip(&STYLE_NAMES).find(is).map(|([word, ..], _)| *word)
}

/// The part to write when the document's sources or its citation style are not the ones its file had:
/// the name of the file's part to put it in, if it has one, and its bytes. Another style alone is written
/// in the part as it is, or not at all where that cannot be: it is not worth what else is in there.
pub(crate) fn part(doc: &Document) -> Option<(Option<String>, Vec<u8>)> {
    let (name, bytes, root) = match kept(doc) {
        Some((name, bytes, root)) => (Some(name), bytes, root),
        None => (None, &[][..], El { name: "b:Sources".into(), ..Default::default() }),
    };
    let chosen = doc.settings.citation_style.as_deref().filter(|word| style(&root) != Some(word));
    let chosen = chosen.and_then(|word| STYLES.iter().find(|[name, ..]| *name == word));
    if sources(&root) == doc.sources {
        let [_, named @ ..] = chosen?;
        if name.is_some() {
            let bytes = restyled(bytes, named);
            if bytes.is_none() {
                log::warn!("docx: the citation style cannot be written in the file's list of sources, which stays as it is");
            }
            return Some((name, bytes?));
        }
    }
    let mut old: Vec<&El> = root.els().filter(|e| e.name == "b:Source").collect();
    let mut out = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<b:Sources"#, "\n");
    if let Some([_, named @ ..]) = chosen {
        for (name, value) in STYLE_ATTRIBUTES.iter().zip(named) {
            out.push_str(&format!(r#" {name}="{value}""#));
        }
    }
    let replaced = |name: &str| chosen.is_some() && STYLE_ATTRIBUTES.contains(&name);
    for (name, value) in root.attrs.iter().filter(|(name, _)| !name.contains(':') && !replaced(name)) {
        out.push_str(&format!(r#" {name}="{}""#, esc(value)));
    }
    out.push_str(&format!(r#" xmlns:b="{NAMESPACE}" xmlns="{NAMESPACE}">"#));
    for source in &doc.sources {
        let at = old.iter().position(|e| text(e, &["b:Tag"]) == source.tag);
        let element = match at {
            Some(at) => old.remove(at).clone(),
            None => El {
                name: "b:Source".into(),
                kids: vec![Node::El(leaf("b:Tag", &source.tag)), Node::El(leaf("b:SourceType", type_of(source)))],
                ..Default::default()
            },
        };
        out.push_str(&with(element, source).to_xml());
    }
    // One no citation can name: nothing took it out.
    for element in old.into_iter().filter(|e| source(e).is_none()) {
        out.push_str(&element.to_xml());
    }
    out.push_str("</b:Sources>");
    Some((name, out.into_bytes()))
}

/// The part `bytes` with the citation style `named`, in the encoding it is in and with all else as it is.
fn restyled(bytes: &[u8], named: &[&str; 3]) -> Option<Vec<u8>> {
    let text = xml::decoded(bytes)?;
    let encoded = |text: &str| -> Vec<u8> {
        match bytes {
            [0xFF, 0xFE, ..] => std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect(),
            [0xFE, 0xFF, ..] => std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_be_bytes).collect(),
            [0xEF, 0xBB, 0xBF, ..] => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
            _ => text.as_bytes().to_vec(),
        }
    };
    // What is not read whole would not be written as it was.
    let text = Some(text).filter(|text| encoded(text) == bytes)?;
    styled(&text, named).map(|text| encoded(&text))
}

/// The part `text` with the citation style `named` in the first element's tag, and all else as it is.
/// `None` where that is no tag of a part with sources.
fn styled(text: &str, named: &[&str; 3]) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(text);
    let (from, to) = loop {
        let from = usize::try_from(reader.buffer_position()).ok()?;
        match reader.read_event().ok()? {
            Event::Start(_) | Event::Empty(_) => break (from, usize::try_from(reader.buffer_position()).ok()?),
            Event::Eof => return None,
            _ => {}
        }
    };
    let tag = text.get(from..to)?;
    let mut end = tag.strip_suffix("/>").or(tag.strip_suffix('>'))?.trim_end().len();
    let mut out = tag.to_owned();
    // The attributes, from the last to the first, so that the places before stay.
    let mut own = Vec::new();
    let mut at = tag.find(char::is_whitespace).unwrap_or(end);
    while let Some(equals) = tag.get(at..end).and_then(|rest| rest.find('=')) {
        let name = tag.get(at..at + equals)?.trim();
        let value = tag.get(at + equals + 1..end)?;
        let open = value.find(['"', '\''])?;
        let quote = value.get(open..)?.chars().next()?;
        let start = at + equals + 1 + open + 1;
        at = start + tag.get(start..end)?.find(quote)?;
        own.push((name, start..at));
        at += 1;
    }
    for (name, range) in own.iter().rev() {
        if let Some((_, value)) = STYLE_ATTRIBUTES.iter().zip(named).find(|(own, _)| *own == name) {
            let value = esc(value);
            end = end + value.len() - range.len();
            out.replace_range(range.clone(), &value);
        }
    }
    let missing = STYLE_ATTRIBUTES.iter().zip(named).filter(|(name, _)| !own.iter().any(|(own, _)| own == *name));
    out.insert_str(end, &missing.map(|(name, value)| format!(r#" {name}="{}""#, esc(value))).collect::<String>());
    Some([text.get(..from)?, &out, text.get(to..)?].concat())
}

/// The properties part of a part made here, by an id that none of the `others`, the XML parts in the
/// package, has.
pub(crate) fn props_xml<'a>(others: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    let taken: Vec<String> = others.filter_map(crate::bound::store_id).filter(|id| !id.is_empty()).collect();
    let mut ids = (ITEM_ID_END..).map(|end| format!("{ITEM_ID}{end:012X}}}"));
    let id = ids.find(|id| !taken.iter().any(|taken| taken.eq_ignore_ascii_case(id))).unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>{}<ds:datastoreItem ds:itemID="{id}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="{NAMESPACE}"/></ds:schemaRefs></ds:datastoreItem>"#,
        "\n"
    )
    .into_bytes()
}

/// The file's part that holds sources, among those kept as it had them: its name, its bytes and what
/// they say.
fn kept(doc: &Document) -> Option<(String, &[u8], El)> {
    let parts = doc.passthrough.get(KEPT_PARTS)?;
    String::from_utf8_lossy(parts).lines().find_map(|line| {
        let mut fields = line.split('\t').skip(1);
        let (kind, part) = (fields.next()?, fields.next()?);
        let bytes = doc.passthrough.get(part).filter(|_| rel_is(kind, CUSTOM_XML))?.as_slice();
        let root = xml::parse(bytes).ok()?;
        (root.name == "b:Sources").then(|| (part.to_owned(), bytes, root))
    })
}

fn sources(root: &El) -> Vec<Source> {
    root.els().filter(|e| e.name == "b:Source").filter_map(source).collect()
}

/// A source as Kition has it; `None` for one without a tag.
fn source(e: &El) -> Option<Source> {
    let tag = text(e, &["b:Tag"]);
    if tag.is_empty() {
        return None;
    }
    let mut out = Source { tag, kind: kind_of(&text(e, &["b:SourceType"])).into(), author: author(e), ..Default::default() };
    for (names, value) in ELEMENTS.iter().zip(texts(&mut out)) {
        *value = text(e, names);
    }
    Some(out)
}

/// The text of the first of `names` that has some.
fn text(e: &El, names: &[&str]) -> String {
    names.iter().filter_map(|name| e.child(name)).map(|c| c.text().trim().to_owned()).find(|t| !t.is_empty()).unwrap_or_default()
}

fn leaf(name: &str, text: &str) -> El {
    El { name: name.into(), kids: vec![Node::Text(text.into())], ..Default::default() }
}

/// `e` saying what `source` does; what it says already stays as it is written.
fn with(mut e: El, source: &Source) -> El {
    let Some(mut was) = self::source(&e) else { return e };
    if was.kind != source.kind {
        set(&mut e, &["b:SourceType"], type_of(source));
    }
    if was.author != source.author {
        set_author(&mut e, &source.author);
    }
    for ((names, was), is) in ELEMENTS.iter().zip(texts(&mut was)).zip(texts(&mut source.clone())) {
        if *was != *is {
            set(&mut e, names, is);
        }
    }
    e
}

/// Puts `value` where [`text`] finds it; takes the elements out for none.
fn set(e: &mut El, names: &[&str], value: &str) {
    if value.is_empty() {
        e.kids.retain(|kid| !matches!(kid, Node::El(c) if names.contains(&c.name.as_str())));
        return;
    }
    let shown = names.iter().find(|name| e.child(name).is_some_and(|c| !c.text().trim().is_empty())).or(names.first());
    let Some(name) = shown else { return };
    let new = leaf(name, value);
    let old = e.kids.iter_mut().find_map(|kid| match kid {
        Node::El(c) if c.name == *name => Some(c),
        _ => None,
    });
    match old {
        Some(old) => *old = new,
        None => e.kids.push(Node::El(new)),
    }
}

/// The one of a source's `roles` that is its author.
fn maker(roles: &El) -> Option<&El> {
    MAKERS.iter().find_map(|name| roles.child(name))
}

/// The authors, `Last, First; Last, First`: persons, or the name of an organisation.
fn author(e: &El) -> String {
    let Some(role) = e.child("b:Author").and_then(maker) else { return String::new() };
    let Some(names) = role.child("b:NameList") else { return text(role, &["b:Corporate"]) };
    let person = |p: &El| {
        let first = [text(p, &["b:First"]), text(p, &["b:Middle"])].join(" ");
        [text(p, &["b:Last"]).as_str(), first.trim()].iter().filter(|name| !name.is_empty()).copied().collect::<Vec<_>>().join(", ")
    };
    names.els().filter(|e| e.name == "b:Person").map(person).filter(|name| !name.is_empty()).collect::<Vec<_>>().join("; ")
}

/// Writes the authors anew. Who edited or translated the work stays. Without an author, one more who
/// made it (the director beside a writer) stays too: an empty author says that he is not the author.
fn set_author(e: &mut El, authors: &str) {
    let people = authors.split(';').map(str::trim).filter(|name| !name.is_empty()).map(|name| {
        let (last, first) = name.split_once(',').unwrap_or((name, ""));
        let names = [("b:Last", last.trim()), ("b:First", first.trim())];
        let kids = names.into_iter().filter(|(_, name)| !name.is_empty()).map(|(tag, name)| Node::El(leaf(tag, name))).collect();
        Node::El(El { name: "b:Person".into(), kids, ..Default::default() })
    });
    let people: Vec<Node> = people.collect();
    let at = e.kids.iter().position(|kid| matches!(kid, Node::El(c) if c.name == "b:Author"));
    let mut roles = match at.map(|at| e.kids.remove(at)) {
        Some(Node::El(roles)) => roles,
        _ => El { name: "b:Author".into(), ..Default::default() },
    };
    // The role `author` reads, such as a film's director; the author's when there is none yet.
    let role = maker(&roles).map_or_else(|| "b:Author".to_owned(), |role| role.name.clone());
    roles.kids.retain(|kid| !matches!(kid, Node::El(c) if c.name == role));
    if !people.is_empty() {
        let names = El { name: "b:NameList".into(), kids: people, ..Default::default() };
        roles.kids.insert(0, Node::El(El { name: role, kids: vec![Node::El(names)], ..Default::default() }));
    } else if maker(&roles).is_some() {
        roles.kids.insert(0, Node::El(El { name: "b:Author".into(), ..Default::default() }));
    }
    if roles.els().next().is_some() {
        e.kids.insert(at.unwrap_or(e.kids.len()), Node::El(roles));
    }
}

/// The kind of source a file's type is.
fn kind_of(source_type: &str) -> &'static str {
    match source_type {
        "Book" | "BookSection" => "book",
        "JournalArticle" | "ArticleInAPeriodical" => "article",
        "InternetSite" | "DocumentFromInternetSite" | "ElectronicSource" => "website",
        "Report" => "report",
        "Film" => "film",
        _ => "other",
    }
}

/// The type a file gives a source.
fn type_of(source: &Source) -> &'static str {
    let kind = if source.kind.is_empty() { source.likely_kind() } else { source.kind.as_str() };
    match kind {
        "book" => "Book",
        "article" => "JournalArticle",
        "website" => "InternetSite",
        "report" => "Report",
        "film" => "Film",
        _ => "Misc",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(xml: &str) -> El {
        xml::parse(format!(r#"<b:Source xmlns:b="{NAMESPACE}">{xml}</b:Source>"#).as_bytes()).unwrap()
    }

    /// Every text of a source is read from what it was written to, new or changed or taken out.
    #[test]
    fn a_source_reads_back_as_it_was_written() {
        let full = Source {
            tag: "Chen2021".into(),
            kind: "article".into(),
            author: "Chen, Mei; van der Berg, Jan; Harbor Commission".into(),
            title: "Shared <Spaces> & Places".into(),
            year: "2021".into(),
            publisher: "Harbor Books".into(),
            city: "Portland".into(),
            journal: "Cities".into(),
            volume: "12".into(),
            pages: "4-9".into(),
            url: "https://example.com/a?b=1&c=2".into(),
        };
        let bare = Source { tag: "Chen2021".into(), kind: "book".into(), ..Default::default() };
        let element = |s: &Source| with(parsed(&format!("<b:Tag>{}</b:Tag><b:SourceType>Misc</b:SourceType>", s.tag)), s);
        for (from, to) in [(&bare, &full), (&full, &bare), (&full, &full)] {
            assert_eq!(source(&element(from)).as_ref(), Some(from));
            assert_eq!(source(&with(element(from), to)).as_ref(), Some(to));
        }
    }

    /// A change of one text leaves everything else a source says, also what Kition does not show.
    #[test]
    fn a_change_leaves_the_rest_of_a_source() {
        let old = parsed(concat!(
            "<b:Tag>Riv19</b:Tag><b:SourceType>BookSection</b:SourceType><b:Guid>{1}</b:Guid>",
            "<b:Author><b:Author><b:NameList><b:Person><b:Last>Rivera</b:Last><b:Middle>B.</b:Middle><b:First>Alex</b:First></b:Person></b:NameList></b:Author>",
            "<b:Editor><b:NameList><b:Person><b:Last>Okoro</b:Last></b:Person></b:NameList></b:Editor></b:Author>",
            "<b:Title>Harbors</b:Title><b:Edition>2</b:Edition>"
        ));
        let read = source(&old).unwrap();
        assert_eq!((read.kind.as_str(), read.author.as_str(), read.title.as_str()), ("book", "Rivera, Alex B.", "Harbors"));
        assert_eq!(with(old.clone(), &read), old, "nothing changed");
        let titled = with(old.clone(), &Source { title: "Ports".into(), ..read.clone() });
        assert_eq!(titled.to_xml(), old.to_xml().replace("Harbors", "Ports"));
        let named = with(old.clone(), &Source { author: "Rivera, Ana".into(), ..read }).to_xml();
        assert!(named.contains("<b:First>Ana</b:First>") && named.contains("Okoro") && !named.contains("Alex"), "{named}");
        // An organisation, and a film's director.
        let who = |xml: &str| source(&parsed(&format!("<b:Tag>T</b:Tag><b:Author>{xml}</b:Author>"))).unwrap().author;
        assert_eq!(who("<b:Author><b:Corporate>Harbor Commission</b:Corporate></b:Author>"), "Harbor Commission");
        assert_eq!(
            who("<b:Director><b:NameList><b:Person><b:Last>Sato</b:Last><b:First>Yu</b:First></b:Person></b:NameList></b:Director>"),
            "Sato, Yu"
        );
    }

    /// A source with an editor or a translator and no author has none until it is given one, which
    /// leaves them; a film's director is changed in place, whoever else is named before.
    #[test]
    fn an_author_never_takes_the_place_of_an_editor() {
        let role = |name: &str, last: &str| format!("<b:{name}><b:NameList><b:Person><b:Last>{last}</b:Last></b:Person></b:NameList></b:{name}>");
        let of = |roles: &str| parsed(&format!("<b:Tag>T</b:Tag><b:Title>Harbors</b:Title><b:Author>{roles}</b:Author>"));
        let given = |e: &El, author: &str| with(e.clone(), &Source { author: author.into(), ..source(e).unwrap() });

        let edited = of(&[role("Editor", "Okoro"), role("Translator", "Lind"), role("BookAuthor", "Vega")].concat());
        assert_eq!(source(&edited).unwrap().author, "");
        let named = given(&edited, "Rivera");
        assert_eq!(source(&named).unwrap().author, "Rivera");
        for kept in ["Okoro", "Lind", "Vega", "Rivera"] {
            assert!(named.to_xml().contains(&format!("<b:Last>{kept}</b:Last>")), "{kept}: {}", named.to_xml());
        }
        assert_eq!(given(&named, "").to_xml(), edited.to_xml());

        let film = of(&[role("Editor", "Okoro"), role("Director", "Sato")].concat());
        assert_eq!(source(&film).unwrap().author, "Sato");
        let film = given(&film, "Ito").to_xml();
        assert!(
            film.contains("<b:Director><b:NameList><b:Person><b:Last>Ito</b:Last>") && film.contains("Okoro") && !film.contains("Sato"),
            "{film}"
        );
    }

    /// A source whose author is taken out has none, also when others made the work too: they stay, and
    /// none of them becomes the author. One given later is the author.
    #[test]
    fn a_source_without_its_author_has_no_other() {
        let role = |name: &str, last: &str| format!("<b:{name}><b:NameList><b:Person><b:Last>{last}</b:Last></b:Person></b:NameList></b:{name}>");
        let given = |e: &El, author: &str| with(e.clone(), &Source { author: author.into(), ..source(e).unwrap() });
        for (first, others) in [("Author", ["Director", "Performer"]), ("Director", ["Writer", "Artist"]), ("Composer", ["Performer", "Editor"])] {
            let roles = [role(first, "Rivera"), role(others[0], "Sato"), role(others[1], "Okoro")].concat();
            let made = parsed(&format!("<b:Tag>T</b:Tag><b:Author>{roles}</b:Author>"));
            assert_eq!(source(&made).unwrap().author, "Rivera", "{first}");
            let cleared = given(&made, "");
            let saved = cleared.to_xml();
            assert_eq!(source(&cleared).unwrap().author, "", "{saved}");
            assert!(saved.contains("Sato") && saved.contains("Okoro") && !saved.contains("Rivera"), "{saved}");
            let named = given(&cleared, "Lind");
            assert_eq!(source(&named).unwrap().author, "Lind", "{}", named.to_xml());
            assert!(named.to_xml().contains("Sato") && named.to_xml().contains("Okoro"), "{}", named.to_xml());
        }
    }
}
