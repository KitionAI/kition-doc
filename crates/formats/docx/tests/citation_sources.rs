//! The bibliography's sources in a `.docx` file: `b:Sources`, a custom XML part, where office
//! programs keep them. A file's own part stays byte for byte until its sources change.

use std::io::{Read, Write};

use kition_doc_doc::{Document, Source};

const SOURCES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<b:Sources SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA" Version="6" xmlns:b="http://schemas.openxmlformats.org/officeDocument/2006/bibliography" xmlns="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"><b:Source><b:Tag>Che21</b:Tag><b:SourceType>Book</b:SourceType><b:Guid>{9C2C8F3A-0000-4000-8000-000000000001}</b:Guid><b:Author><b:Author><b:NameList><b:Person><b:Last>Chen</b:Last><b:First>Mei</b:First></b:Person><b:Person><b:Last>Rivera</b:Last><b:First>Alex</b:First></b:Person></b:NameList></b:Author></b:Author><b:Title>Shared Spaces</b:Title><b:Year>2021</b:Year><b:City>Portland</b:City><b:Publisher>Harbor Books</b:Publisher><b:Edition>2</b:Edition><b:RefOrder>1</b:RefOrder></b:Source></b:Sources>"#;

const PROPS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><ds:datastoreItem ds:itemID="{11111111-2222-4333-8444-555555555555}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"/></ds:schemaRefs></ds:datastoreItem>"#;

const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A file with a citation and its source, as an office program writes them.
fn file() -> Vec<u8> {
    file_with(SOURCES)
}

fn file_with(sources: &str) -> Vec<u8> {
    file_of(sources, PROPS)
}

fn file_of(sources: impl AsRef<[u8]>, props: impl AsRef<[u8]>) -> Vec<u8> {
    let body = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Teams share. </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> CITATION Che21 \p 12 \l 1033 </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:t>(Chen &amp; Rivera, 2021, p. 12)</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    );
    let entries = [
        (
            "_rels/.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="word/document.xml"/></Relationships>"#)
                .into_bytes(),
        ),
        (
            "word/document.xml",
            format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#)
                .into_bytes(),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/customXml" Target="../customXml/item1.xml"/></Relationships>"#)
                .into_bytes(),
        ),
        ("customXml/item1.xml", sources.as_ref().to_vec()),
        ("customXml/itemProps1.xml", props.as_ref().to_vec()),
        (
            "customXml/_rels/item1.xml.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/customXmlProps" Target="itemProps1.xml"/></Relationships>"#)
                .into_bytes(),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The parts of a package named `customXml/item<N>.xml`, by name.
fn items(bytes: &[u8]) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut names: Vec<String> =
        zip.file_names().filter(|name| name.starts_with("customXml/item") && !name.contains("Props")).map(str::to_owned).collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let mut text = String::new();
            zip.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
            (name, text)
        })
        .collect()
}

/// `text` in UTF-16 with its byte-order mark, the low bytes first or the high ones.
fn utf16(text: &str, low_first: bool) -> Vec<u8> {
    let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
    units.flat_map(|unit| if low_first { unit.to_le_bytes() } else { unit.to_be_bytes() }).collect()
}

fn part_of(package: &[u8], name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap().by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

fn source(tag: &str, title: &str) -> Source {
    Source {
        tag: tag.into(),
        kind: "article".into(),
        author: "Okoro, Ada".into(),
        title: title.into(),
        year: "2019".into(),
        journal: "Ports".into(),
        ..Default::default()
    }
}

#[test]
fn the_sources_of_another_program_are_read_and_stay_as_they_are() {
    let d = kition_doc_docx::read(&file()).unwrap();
    assert_eq!(
        d.sources,
        [Source {
            tag: "Che21".into(),
            kind: "book".into(),
            author: "Chen, Mei; Rivera, Alex".into(),
            title: "Shared Spaces".into(),
            year: "2021".into(),
            publisher: "Harbor Books".into(),
            city: "Portland".into(),
            ..Default::default()
        }]
    );
    assert_eq!(items(&kition_doc_docx::write(&d).unwrap()), [("customXml/item1.xml".to_owned(), SOURCES.to_owned())]);
}

/// A changed list goes in the file's own part; what did not change in it is written as it was.
#[test]
fn changed_sources_are_written_in_the_files_part() {
    let mut d = kition_doc_docx::read(&file()).unwrap();
    d.sources.insert(0, source("Oko19", "Quays & <Cranes>"));
    d.sources[1].year = "2022".into();
    let bytes = kition_doc_docx::write(&d).unwrap();
    let items = items(&bytes);
    assert_eq!(items.len(), 1, "one list of sources: {items:?}");
    let kept = SOURCES.split_once("<b:Source>").unwrap().1.replace("<b:Year>2021", "<b:Year>2022");
    assert!(items[0].1.ends_with(&kept) && items[0].1.contains(r#"StyleName="APA""#), "{}", items[0].1);
    let again = kition_doc_docx::read(&bytes).unwrap();
    assert_eq!(again.sources, d.sources);
    // All taken out: the list is empty, and stays so.
    d.sources.clear();
    assert!(kition_doc_docx::read(&kition_doc_docx::write(&d).unwrap()).unwrap().sources.is_empty());
}

/// A source whose author is taken out has none after it is saved and opened, though it names a director.
#[test]
fn a_source_without_its_author_has_none_when_it_is_opened_again() {
    let authors = "</b:NameList></b:Author></b:Author>";
    let director = "</b:NameList></b:Author><b:Director><b:NameList><b:Person><b:Last>Sato</b:Last></b:Person></b:NameList></b:Director></b:Author>";
    let mut d = kition_doc_docx::read(&file_with(&SOURCES.replace(authors, director))).unwrap();
    assert_eq!(d.sources[0].author, "Chen, Mei; Rivera, Alex");
    d.sources[0].author.clear();
    let bytes = kition_doc_docx::write(&d).unwrap();
    assert!(items(&bytes)[0].1.contains("Sato"), "{}", items(&bytes)[0].1);
    assert_eq!(kition_doc_docx::read(&bytes).unwrap().sources, d.sources);
}

/// Sources given in Kition make a part of their own, beside Kition's own for comments.
#[test]
fn new_sources_are_written_and_read_back() {
    let mut d = Document::from_text("Ports grow.");
    d.sources = vec![source("Oko19", "Quays"), Source { tag: "Film".into(), kind: "film".into(), title: "Cranes".into(), ..Default::default() }];
    let bytes = kition_doc_docx::write(&d).unwrap();
    let again = kition_doc_docx::read(&bytes).unwrap();
    assert_eq!(again.sources, d.sources);
    assert_eq!(items(&kition_doc_docx::write(&again).unwrap()), items(&bytes), "a second save writes the same part");
    assert!(items(&kition_doc_docx::write(&Document::from_text("None")).unwrap()).is_empty());
}

/// The style of the citations is the list's: read from the file by its name or its stylesheet,
/// written where the file has it when another is chosen, and left as it is when it is one Kition
/// does not have.
#[test]
fn the_citation_style_is_saved_and_read_back() {
    let named = |from: &str| SOURCES.replace(r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA" Version="6""#, from);
    let mut d = kition_doc_docx::read(&file()).unwrap();
    assert_eq!(d.settings.citation_style.as_deref(), Some("apa"));
    for (word, name) in [("mla", "MLA"), ("chicago", "Chicago"), ("ieee", "IEEE"), ("apa", "APA")] {
        d.settings.citation_style = Some(word.into());
        let bytes = kition_doc_docx::write(&d).unwrap();
        let items = items(&bytes);
        assert_eq!(items.len(), 1, "{word}: {items:?}");
        assert_eq!(items[0].1.matches("StyleName=").count(), 1, "{word}: {}", items[0].1);
        assert!(items[0].1.contains(&format!(r#" StyleName="{name}""#)), "{word}: {}", items[0].1);
        assert!(items[0].1.contains("<b:Edition>2</b:Edition>"), "{word}: the sources stay");
        let again = kition_doc_docx::read(&bytes).unwrap();
        assert_eq!((again.settings.citation_style.as_deref(), &again.sources), (Some(word), &d.sources));
    }

    for (attributes, word) in [
        (r#"SelectedStyle="\MLA.XSL""#, Some("mla")),
        (r#"SelectedStyle="\IEEE.XSL" StyleName="IEEE - Reference Order""#, Some("ieee")),
        (r#"SelectedStyle="\GostName.XSL" StyleName="GOST - Name Sort""#, None),
        ("", None),
    ] {
        let file = file_with(&named(attributes));
        let mut d = kition_doc_docx::read(&file).unwrap();
        assert_eq!(d.settings.citation_style.as_deref(), word, "{attributes}");
        assert_eq!(items(&kition_doc_docx::write(&d).unwrap())[0].1, named(attributes), "nobody chose another");
        // Another source leaves the style alone.
        d.sources.push(source("Oko19", "Quays"));
        let list = items(&kition_doc_docx::write(&d).unwrap())[0].1.clone();
        assert!(attributes.split_inclusive('"').all(|piece| list.contains(piece.trim())) && list.contains("Oko19"), "{list}");
    }

    // One chosen before there is any source, in a document that was no file.
    let mut d = Document::from_text("Ports grow.");
    d.settings.citation_style = Some("mla".into());
    let again = kition_doc_docx::read(&kition_doc_docx::write(&d).unwrap()).unwrap();
    assert_eq!(again.settings.citation_style.as_deref(), Some("mla"));
}

/// Another style is three attributes: the rest of the part stays byte for byte, with what Kition does not
/// know of it.
#[test]
fn another_citation_style_changes_nothing_else_of_the_list() {
    let part = |styled: &str| {
        format!(
            "<?xml version=\"1.0\"?><!-- by hand -->\r\n<x:Sources  xmlns:x=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\" {styled} xmlns:i='http://www.w3.org/2001/XMLSchema-instance' xmlns:o=\"urn:other\" o:kept='a > b' ><x:Source i:type=\"o:Old\"><x:Tag>Che21</x:Tag><!-- kept --><o:Shelf o:row=\"3\"/></x:Source></x:Sources >\n"
        )
    };
    let mla = r#"SelectedStyle="\MLASeventhEditionOfficeOnline.xsl" StyleName='MLA' Version="7""#;
    let file = file_with(&part(r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName='APA' Version="6""#));
    let mut d = kition_doc_docx::read(&file).unwrap();
    d.settings.citation_style = Some("mla".into());
    assert_eq!(items(&kition_doc_docx::write(&d).unwrap())[0].1, part(mla));
    // One the list does not have is written after the others.
    let mut d = kition_doc_docx::read(&file_with(&part("Version='6'"))).unwrap();
    d.settings.citation_style = Some("mla".into());
    let list = items(&kition_doc_docx::write(&d).unwrap())[0].1.clone();
    let added = r#" SelectedStyle="\MLASeventhEditionOfficeOnline.xsl" StyleName="MLA""#;
    assert_eq!(list, part("Version='7'").replace("o:kept='a > b' >", &format!("o:kept='a > b'{added} >")));
}

/// So it is in a part in UTF-16, with what there is beside its sources.
#[test]
fn another_citation_style_is_written_in_the_encoding_of_the_list() {
    let list =
        SOURCES.replace("UTF-8", "UTF-16").replace("</b:Sources>", "<!-- by hand --><o:Shelf xmlns:o=\"urn:other\" row=\"\u{4e09}\"/></b:Sources>");
    let mla = |list: &str| {
        let apa = r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA" Version="6""#;
        list.replace(apa, r#"SelectedStyle="\MLASeventhEditionOfficeOnline.xsl" StyleName="MLA" Version="7""#)
    };
    let written = |bytes: &[u8]| {
        let mut d = kition_doc_docx::read(&file_of(bytes, PROPS)).unwrap();
        assert_eq!((d.settings.citation_style.as_deref(), d.sources.len()), (Some("apa"), 1));
        d.settings.citation_style = Some("mla".into());
        part_of(&kition_doc_docx::write(&d).unwrap(), "customXml/item1.xml")
    };
    for low_first in [true, false] {
        assert!(written(&utf16(&list, low_first)) == utf16(&mla(&list), low_first), "low bytes first: {low_first}");
    }
    let marked = |list: &str| [&[0xEF, 0xBB, 0xBF][..], list.as_bytes()].concat();
    assert!(written(&marked(SOURCES)) == marked(&mla(SOURCES)), "with a byte-order mark");
    // Half a character, which no reader can give back: the part is worth more than the style.
    let mut broken = utf16(&list, true);
    let at = broken.windows(2).position(|unit| unit == [0x09, 0x4E]).unwrap();
    broken.splice(at..at + 2, [0x00, 0xD8]);
    assert!(written(&broken) == broken);
}

/// A style of someone's own is none of Kition's, though its name begins as one: another can be chosen.
#[test]
fn a_style_that_begins_as_another_is_not_that_one() {
    for (sheet, name) in
        [(r"\MLAHouse.xsl", "MLAHouse"), (r"\MLA House.xsl", "MLA House"), (r"\MLAHouse.xsl", ""), (r"\MLAHouse.xsl", "MLA House Edition")]
    {
        let own = format!(r#"SelectedStyle="{sheet}" StyleName="{name}""#);
        let list = SOURCES.replace(r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA" Version="6""#, &own);
        let mut d = kition_doc_docx::read(&file_with(&list)).unwrap();
        assert_eq!(d.settings.citation_style, None, "{own}");
        d.settings.citation_style = Some("mla".into());
        let list = items(&kition_doc_docx::write(&d).unwrap())[0].1.clone();
        assert!(list.contains(r#" StyleName="MLA""#) && !list.contains("House"), "{list}");
    }
}

/// A new list of sources has an id that no other part of the file has, also where one has the usual.
#[test]
fn a_new_list_of_sources_has_an_id_of_its_own() {
    let id = |props: &str| props.split("itemID=\"").nth(1).unwrap().split('"').next().unwrap().to_owned();
    let mut d = Document::from_text("Ports grow.");
    d.sources = vec![source("Oko19", "Quays")];
    let properties = |bytes: &[u8]| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let names: Vec<String> = zip.file_names().filter(|name| name.starts_with("customXml/itemProps")).map(str::to_owned).collect();
        let mut ids = Vec::new();
        for name in names {
            let mut bytes = Vec::new();
            zip.by_name(&name).unwrap().read_to_end(&mut bytes).unwrap();
            // (Every other byte of UTF-16 is nought.)
            bytes.retain(|byte| *byte != 0);
            ids.push(id(&String::from_utf8_lossy(&bytes)));
        }
        ids
    };
    let usual = properties(&kition_doc_docx::write(&d).unwrap())[0].clone();
    let taken = PROPS.replace(&id(PROPS), &usual.to_ascii_lowercase());
    // One that says a great deal more, and one in another encoding.
    let long = taken.replace("<ds:schemaRefs>", &format!("<!--{}--><ds:schemaRefs>", " ".repeat(100_000)));
    for taken in [taken.clone().into_bytes(), long.into_bytes(), utf16(&taken.replace("UTF-8", "UTF-16"), true)] {
        let mut other = kition_doc_docx::read(&file_of("<form xmlns=\"urn:form\"/>", &taken)).unwrap();
        other.sources.clone_from(&d.sources);
        let ids = properties(&kition_doc_docx::write(&other).unwrap());
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(!ids[0].eq_ignore_ascii_case(&ids[1]), "{ids:?}");
    }
}
