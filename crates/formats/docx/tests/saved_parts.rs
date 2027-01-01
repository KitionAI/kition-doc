//! The passages saved with a document, Quick Parts and AutoText, are entries of the glossary part of
//! its file: one goes in beside what is there, which stays as it is byte for byte, with the styles,
//! lists and pictures it needs, and comes out again.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Read, Write};

use kition_doc_doc::edit::Fragment;
use kition_doc_doc::para::{InlineObject, NoteKind};
use kition_doc_doc::{Block, Document, PartKind, Pos, StoryRef};
use kition_doc_docx::glossary::{self, Gallery, Saved, list, save};

const DECLARED: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n a stand-in";

/// The document: a heading, two numbered lines, a picture, a table and a last line.
fn document() -> String {
    let numbered =
        |text: &str| format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#);
    format!(
        r#"{HEAD}<w:document {DECLARED} xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Terms</w:t></w:r></w:p>{}{}<w:p><w:r><w:t xml:space="preserve">Signed </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>here</w:t></w:r><w:r><w:drawing><wp:inline><wp:extent cx="127000" cy="127000"/><wp:docPr id="1" name="Seal"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="Seal"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId9"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>Last line</w:t></w:r></w:p></w:body></w:document>"#,
        numbered("Pay on time"),
        numbered("Return the keys"),
    )
}

/// A glossary of someone else's making: a prompt, a saved part with a picture, and a cover page, with
/// odd spacing, a comment, a prefix of its own and an attribute nobody knows.
fn glossary() -> String {
    let part = |name: &str, gallery: &str, text: &str| {
        format!(
            "<w:docPart >\r\n  <w:docPartPr><w:name w:val='{name}'/><w:category><w:name w:val=\"Office\"/><w:gallery w:val=\"{gallery}\"/></w:category></w:docPartPr><w:docPartBody>{text}</w:docPartBody></w:docPart >\n"
        )
    };
    format!(
        "{HEAD}\r\n<w:glossaryDocument {DECLARED} xmlns:own=\"urn:example:own\" own:kept=\"yes\"><!-- by hand --><w:docParts>\r\n\t{}{}{}</w:docParts></w:glossaryDocument>",
        part(
            "Terms",
            "placeholder",
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="7" w:name="here"/><w:r><w:t>Click to fill</w:t></w:r><w:bookmarkEnd w:id="7"/></w:p>"#
        ),
        part(
            "Old closing",
            "docParts",
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>With thanks</w:t></w:r><w:hyperlink r:id="rId5"><w:r><w:t>, us</w:t></w:r></w:hyperlink></w:p>"#
        ),
        part("Cover", "coverPg", "<w:p><w:r><w:t>Cover</w:t></w:r></w:p>"),
    )
}

/// Its styles, where `Heading1` is no heading, and its lists.
fn glossary_styles() -> String {
    format!(
        "{HEAD}\r\n<w:styles {DECLARED}><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"Fancy prompt\"/><w:rPr><w:i/></w:rPr></w:style>\n</w:styles>"
    )
}

fn glossary_lists() -> String {
    format!(
        "{HEAD}<w:numbering {DECLARED}><w:abstractNum w:abstractNumId=\"4\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"-\"/></w:lvl></w:abstractNum><w:num w:numId=\"3\"><w:abstractNumId w:val=\"4\"/></w:num><w:numIdMacAtCleanup w:val=\"1\"/></w:numbering>"
    )
}

fn file(with_glossary: bool) -> Vec<u8> {
    let ct = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
    let over = |part: &str, kind: &str| format!(r#"<Override PartName="/word/{part}.xml" ContentType="{ct}{kind}+xml"/>"#);
    let mut types = vec![over("document", "document.main"), over("styles", "styles"), over("numbering", "numbering")];
    let lead = |id: u32, kind: &str, target: &str| format!(r#"<Relationship Id="rId{id}" Type="{REL}/{kind}" Target="{target}"/>"#);
    let leads = |list: &[String]| {
        format!(r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#, list.concat())
    };
    let mut of_document = vec![lead(1, "styles", "styles.xml"), lead(2, "numbering", "numbering.xml"), lead(9, "image", "media/image1.png")];
    let styles = format!(
        r#"{HEAD}<w:styles {DECLARED}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:customStyle="1" w:styleId="Base"><w:name w:val="House"/><w:basedOn w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Base"/><w:rPr><w:sz w:val="40"/></w:rPr></w:style></w:styles>"#
    );
    let lists = format!(
        r#"{HEAD}<w:numbering {DECLARED}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperLetter"/><w:lvlText w:val="%1)"/></w:lvl></w:abstractNum><w:num w:numId="3"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="4"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let mut parts = vec![
        ("word/document.xml", document().into_bytes()),
        ("word/styles.xml", styles.into_bytes()),
        ("word/numbering.xml", lists.into_bytes()),
        ("word/media/image1.png", PICTURE.to_vec()),
        ("_rels/.rels", leads(&[lead(1, "officeDocument", "word/document.xml")]).into_bytes()),
    ];
    if with_glossary {
        types.extend([over("glossary/document", "document.glossary"), over("glossary/styles", "styles"), over("glossary/numbering", "numbering")]);
        of_document.push(lead(4, "glossaryDocument", "glossary/document.xml"));
        let link = format!(r#"<Relationship Id="rId5" Type="{REL}/hyperlink" Target="https://example.com/" TargetMode="External"/>"#);
        parts.extend([
            ("word/glossary/document.xml", glossary().into_bytes()),
            ("word/glossary/styles.xml", glossary_styles().into_bytes()),
            ("word/glossary/numbering.xml", glossary_lists().into_bytes()),
            (
                "word/glossary/_rels/document.xml.rels",
                leads(&[lead(1, "styles", "styles.xml"), lead(2, "numbering", "numbering.xml"), link]).into_bytes(),
            ),
        ]);
    }
    parts.push(("word/_rels/document.xml.rels", leads(&of_document).into_bytes()));
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="png" ContentType="image/png"/>{}</Types>"#,
        types.concat()
    );
    parts.push(("[Content_Types].xml", types.into_bytes()));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn part(package: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = Vec::new();
    zip.by_name(name).unwrap_or_else(|_| panic!("no {name}")).read_to_end(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn selected(doc: &Document, from: (usize, usize), to: (usize, usize)) -> Fragment {
    doc.copy_range(&Pos::body(from.0, from.1), &Pos::body(to.0, to.1))
}

fn text(doc: &Document) -> String {
    doc.plain_text(StoryRef::Body)
}

fn text_of(doc: &Document, name: &str) -> String {
    text(&entry(doc, name).unwrap().unwrap())
}

/// The names of the parts `doc` has, each once.
fn names(doc: &Document) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = list(doc)?.into_iter().map(|part| part.name).collect();
    names.dedup();
    Ok(names)
}

/// The part called `name`, where no other has its name.
fn called(doc: &Document, name: &str) -> Result<Option<Saved>, String> {
    let parts: Vec<Saved> = list(doc)?.into_iter().filter(|part| part.name == name).collect();
    assert!(parts.len() < 2, "{parts:?}");
    Ok(parts.into_iter().next())
}

fn entry(doc: &Document, name: &str) -> Result<Option<Document>, String> {
    called(doc, name)?.map_or(Ok(None), |part| glossary::entry(doc, &part))
}

fn remove(doc: &mut Document, name: &str) -> Result<bool, String> {
    called(doc, name)?.map_or(Ok(false), |part| glossary::remove(doc, &part))
}

/// Saved and opened again.
fn reopened(doc: &Document) -> (Vec<u8>, Document) {
    let bytes = kition_doc_docx::write(doc).unwrap();
    let read = kition_doc_docx::read(&bytes).unwrap();
    (bytes, read)
}

/// The label format of the list each paragraph of `doc` is in, and its style's name.
fn lists_and_styles(doc: &Document) -> Vec<(Option<String>, Option<String>)> {
    let list = |p: &kition_doc_doc::Paragraph| {
        let num = doc.numbering.nums.iter().find(|n| Some(n.id) == p.props.numbering.map(|n| n.num))?;
        Some(doc.numbering.abstracts.iter().find(|a| a.id == num.abstract_id)?.levels[0].text.clone())
    };
    let style = |p: &kition_doc_doc::Paragraph| doc.styles.get(p.props.style.as_deref()?).map(|s| s.name.clone());
    doc.body.iter().filter_map(|b| b.as_para()).map(|p| (list(p), style(p))).collect()
}

#[test]
fn a_part_goes_in_beside_the_others_with_what_it_needs() {
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    assert_eq!(names(&doc).unwrap(), ["Old closing"], "the prompt of a control and the cover page are no such parts");
    let content = selected(&doc, (0, 0), (3, "Signed here\u{FFFC}".len()));
    save(&mut doc, "Terms", Gallery::QuickParts, &content).unwrap();
    assert_eq!(names(&doc).unwrap(), ["Old closing", "Terms"]);

    let (bytes, mut read) = reopened(&doc);
    assert_eq!(names(&read).unwrap(), ["Old closing", "Terms"]);
    for doc in [&doc, &read] {
        let saved = entry(doc, "Terms").unwrap().unwrap();
        assert_eq!(text(&saved), "Terms\nPay on time\nReturn the keys\nSigned here");
        let lists: Vec<_> = lists_and_styles(&saved);
        let (heading, lettered) = (Some("Heading 1".to_owned()), Some("%1)".to_owned()));
        assert_eq!(lists, [(None, heading), (lettered.clone(), None), (lettered, None), (None, None)]);
        // The styles are the document's own, by their ids there; only what is used comes along.
        let ids: Vec<&str> = saved.styles.styles.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["Normal", "Heading1", "Base"]);
        assert_eq!((saved.numbering.nums.len(), saved.numbering.abstracts.len()), (1, 1));
        let last = saved.body.last().unwrap().as_para().unwrap();
        let InlineObject::Image { media, .. } = last.objects.last().unwrap() else { panic!("{last:?}") };
        assert_eq!(saved.media[media].as_slice(), PICTURE);
        assert_eq!(last.props_of_char(8).bold, Some(true));
    }

    // What was there is there as it was, before the new entry, style and list.
    let now = part(&bytes, "word/glossary/document.xml");
    let was = glossary();
    let (before, after) = was.split_at(was.find("</w:docParts>").unwrap());
    let added = now.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).unwrap_or_else(|| panic!("{now}"));
    assert!(added.starts_with("<w:docPart ") && added.ends_with("</w:docPart>") && added.matches("<w:docPart ").count() == 1, "{added}");
    assert!(added.contains(r#"<w:gallery w:val="docParts"/>"#) && added.contains(r#"<w:pStyle w:val="Heading11"/>"#), "{added}");
    assert!(added.contains(r#"<w:numId w:val="4"/>"#), "{added}");
    let (now, was) = (part(&bytes, "word/glossary/styles.xml"), glossary_styles());
    let added = now.strip_prefix(was.strip_suffix("</w:styles>").unwrap()).and_then(|rest| rest.strip_suffix("</w:styles>")).unwrap();
    assert!(
        added.contains(r#"w:styleId="Heading11""#) && added.contains(r#"<w:name w:val="heading 1"/>"#) && added.contains(r#"w:styleId="Base""#),
        "{added}"
    );
    assert!(!added.contains("w:default="), "its default style is the one it has: {added}");
    let now = part(&bytes, "word/glossary/numbering.xml");
    let order: Vec<usize> = ["w:abstractNumId=\"4\"", "w:abstractNumId=\"5\"", "<w:num w:numId=\"3\"", "w:numId=\"4\"", "<w:numIdMacAtCleanup"]
        .iter()
        .map(|what| now.find(what).unwrap_or_else(|| panic!("{what}: {now}")))
        .collect();
    assert!(order.is_sorted(), "{now}");

    // Taken out, the glossary is the one the file had.
    assert!(remove(&mut read, "Terms").unwrap());
    assert!(!remove(&mut read, "Terms").unwrap());
    assert!(!remove(&mut read, "Cover").unwrap(), "what is not listed is not deleted");
    let (bytes, read) = reopened(&read);
    assert_eq!(part(&bytes, "word/glossary/document.xml"), glossary());
    assert_eq!(names(&read).unwrap(), ["Old closing"]);
    assert!(!part(&bytes, "word/glossary/_rels/document.xml.rels").contains("image"), "its picture went with it");
}

#[test]
fn a_part_another_program_saved_reads_with_the_documents_styles() {
    let doc = kition_doc_docx::read(&file(true)).unwrap();
    let saved = entry(&doc, "Old closing").unwrap().unwrap();
    assert_eq!(text(&saved), "With thanks, us");
    let p = saved.body[0].as_para().unwrap();
    let style = saved.styles.get(p.props.style.as_deref().unwrap()).unwrap();
    assert_eq!(style.name, "Fancy prompt");
    assert!(doc.styles.get(&style.id).is_none(), "{} is another style in the document", style.id);
    assert!(entry(&doc, "Cover").unwrap().is_none());
}

#[test]
fn the_first_part_makes_a_glossary_and_a_part_of_that_name_is_replaced() {
    let mut doc = kition_doc_docx::read(&file(false)).unwrap();
    assert!(names(&doc).unwrap().is_empty());
    let content = selected(&doc, (0, 0), (0, 5));
    save(&mut doc, "closing", Gallery::AutoText, &content).unwrap();
    // A table last: the paragraph a file needs after it is not the part's.
    let content = selected(&doc, (3, 7), (5, 0));
    save(&mut doc, "closing", Gallery::AutoText, &content).unwrap();
    let (bytes, read) = reopened(&doc);
    assert_eq!(names(&read).unwrap(), ["closing"]);
    let saved = entry(&read, "closing").unwrap().unwrap();
    assert!(text(&saved).starts_with("here\nCell"), "{:?}", text(&saved));
    assert!(matches!(**saved.body.last().unwrap(), Block::Table(_)), "{:?}", saved.body);
    assert!(part(&bytes, "[Content_Types].xml").contains("document.glossary+xml"));
    assert!(part(&bytes, "word/_rels/document.xml.rels").contains("glossary/document.xml"));
    let now = part(&bytes, "word/glossary/document.xml");
    assert!(now.contains(r#"<w:gallery w:val="autoTxt"/>"#) && now.matches("<w:docPart>").count() + now.matches("<w:docPart ").count() == 1, "{now}");
    // The last one out leaves no empty list, which no program reads.
    let mut read = read;
    assert!(remove(&mut read, "closing").unwrap());
    let (bytes, mut read) = reopened(&read);
    assert!(!part(&bytes, "word/glossary/document.xml").contains("docParts"));
    let content = selected(&read, (1, 0), (1, 3));
    save(&mut read, "again", Gallery::QuickParts, &content).unwrap();
    assert_eq!(text(&entry(&reopened(&read).1, "again").unwrap().unwrap()), "Pay");
}

#[test]
fn what_a_part_cannot_hold_is_refused_and_nothing_changes() {
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    let note = doc.add_part(PartKind::Footnote, Document::from_text("See above").body);
    let Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[1]) else { panic!() };
    p.insert_object(3, InlineObject::NoteRef { kind: NoteKind::Footnote, id: note, custom: String::new() }, &Default::default()).unwrap();
    let had = doc.passthrough.clone();
    let noted = selected(&doc, (1, 0), (2, 6));
    let plain = selected(&doc, (2, 0), (2, 6));
    let mut bell = plain.clone();
    let Block::Para(p) = &mut bell.blocks[0] else { panic!() };
    p.insert_text(2, "\u{7}", &Default::default()).unwrap();
    for (name, content, why) in
        [("Noted", &noted, "a footnote"), ("Bell", &bell, "control character"), (" ", &plain, "a line of text"), ("a\nb", &plain, "a line of text")]
    {
        let refused = save(&mut doc, name, Gallery::QuickParts, content).unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert_eq!(doc.passthrough, had, "{name}");
    }
    // A glossary that cannot be read is not written over.
    doc.passthrough.insert("word/glossary/document.xml".into(), std::sync::Arc::new(Vec::new()));
    assert!(save(&mut doc, "Plain", Gallery::QuickParts, &plain).unwrap_err().contains("missing or damaged"));
    assert!(names(&doc).is_err() && entry(&doc, "Old closing").is_err() && remove(&mut doc, "Old closing").is_err());
    let old = Saved { name: "Old closing".into(), gallery: Gallery::QuickParts, category: "Office".into() };
    assert!(glossary::entry(&doc, &old).is_err() && glossary::remove(&mut doc, &old).is_err());
}

/// Saved over the file it was read from, as an open document is, the other entries and the styles of
/// the glossary are still the file's own bytes.
#[test]
fn saving_over_the_file_keeps_the_other_entries() {
    use kition_doc_docx::{Flavor, Named, read_named, write_over};
    let over = |before: &Document, names: &kition_doc_docx::Names, file: Vec<u8>, now: &Document| {
        let source = kition_office_core::original::Source::read("docx", file, ());
        let base = Named { doc: before, names };
        write_over(Named { doc: now, ..base }, base, source.file().unwrap(), Flavor::Document, false).unwrap().0
    };
    let was = file(true);
    let (before, _, called) = read_named(&was).unwrap();
    let mut now = before.clone();
    let content = selected(&now, (0, 0), (3, "Signed here\u{FFFC}".len()));
    save(&mut now, "Terms", Gallery::QuickParts, &content).unwrap();
    let saved = over(&before, &called, was, &now);
    let (head, tail) = (glossary(), "</w:docParts></w:glossaryDocument>");
    let text = part(&saved, "word/glossary/document.xml");
    assert!(text.starts_with(head.strip_suffix(tail).unwrap()) && text.ends_with(tail), "{text}");
    let (had, styles) = (glossary_styles(), part(&saved, "word/glossary/styles.xml"));
    assert!(styles.starts_with(had.strip_suffix("\n</w:styles>").unwrap()) && styles.contains(r#"w:val="heading 1""#), "{styles}");

    let (before, _, called) = read_named(&saved).unwrap();
    assert_eq!(text_of(&before, "Terms"), "Terms\nPay on time\nReturn the keys\nSigned here");
    let mut now = before.clone();
    assert!(remove(&mut now, "Terms").unwrap());
    let saved = over(&before, &called, saved, &now);
    assert_eq!(part(&saved, "word/glossary/document.xml"), glossary());
    assert_eq!(names(&kition_doc_docx::read(&saved).unwrap()).unwrap(), ["Old closing"]);
}

/// A glossary in UTF-16 stays so, with its byte-order mark.
#[test]
fn a_glossary_in_another_encoding_keeps_it() {
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    let wide = |text: &str| -> Vec<u8> { std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect() };
    let was = wide(&glossary().replace("UTF-8", "UTF-16"));
    doc.passthrough.insert("word/glossary/document.xml".into(), std::sync::Arc::new(was.clone()));
    let content = selected(&doc, (1, 0), (1, 3));
    save(&mut doc, "Short", Gallery::QuickParts, &content).unwrap();
    assert!(doc.passthrough["word/glossary/document.xml"].starts_with(&[0xFF, 0xFE]));
    assert_eq!(names(&doc).unwrap(), ["Old closing", "Short"]);
    assert!(remove(&mut doc, "Short").unwrap());
    assert_eq!(*doc.passthrough["word/glossary/document.xml"], was);
}

const GLOSSARY: &str = "word/glossary/document.xml";
/// The two entries of the passthrough that say which parts a document keeps.
const EMBEDDED_PARTS: &str = "kition-doc:embedded.parts";
const KEPT_PARTS: &str = "kition-doc:package.kept";

/// An entry another program saved as "Signature".
fn signature(gallery: &str, category: &str, text: &str) -> String {
    format!(
        "<w:docPart >\n<w:docPartPr><w:name w:val='Signature'/><w:category><w:name w:val=\"{category}\"/><w:gallery w:val=\"{gallery}\"/></w:category></w:docPartPr><w:docPartBody><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:docPartBody></w:docPart >\r\n"
    )
}

/// The document with four such entries in its glossary, and the glossary's text.
fn signed() -> (Document, String) {
    let four =
        [("autoTxt", "General", "Auto"), ("docParts", "Letters", "Letters"), ("docParts", "General", "Mine"), ("custAutoTxt", "General", "Own")];
    let four: String = four.iter().map(|(gallery, category, text)| signature(gallery, category, text)).collect();
    let text = glossary().replace("</w:docParts>", &format!("{four}</w:docParts>"));
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    doc.passthrough.insert(GLOSSARY.into(), std::sync::Arc::new(text.clone().into_bytes()));
    (doc, text)
}

fn part_of(gallery: Gallery, category: &str) -> Saved {
    Saved { name: "Signature".into(), gallery, category: category.into() }
}

/// What each part called "Signature" says.
fn signatures(doc: &Document) -> Vec<(Gallery, String, String)> {
    let all = list(doc).unwrap().into_iter().filter(|part| part.name == "Signature");
    all.map(|part| (part.gallery, part.category.clone(), text(&glossary::entry(doc, &part).unwrap().unwrap()))).collect()
}

/// Several parts may have one name, each in a gallery or a category of its own. Saving one takes the
/// place of that in its own gallery and the category saved in, where it stands; every other one is
/// there as it was, byte for byte, and each is put in and deleted for itself.
#[test]
fn saving_a_part_leaves_those_of_its_name_in_other_galleries_and_categories() {
    let (mut doc, was) = signed();
    let all = |mine: &str, auto: &str| {
        [
            (Gallery::QuickParts, "General", mine),
            (Gallery::QuickParts, "Letters", "Letters"),
            (Gallery::AutoText, "General", auto),
            (Gallery::CustomAutoText, "General", "Own"),
        ]
        .map(|(gallery, category, text)| (gallery, category.to_owned(), text.to_owned()))
    };
    assert_eq!(signatures(&doc), all("Mine", "Auto"));
    assert_eq!(names(&doc).unwrap(), ["Old closing", "Signature"]);

    let pay = selected(&doc, (1, 0), (1, 3));
    assert!(save(&mut doc, "Signature", Gallery::QuickParts, &pay).unwrap(), "there was one");
    let (bytes, mut doc) = reopened(&doc);
    assert_eq!(signatures(&doc), all("Pay", "Auto"));
    let mine = signature("docParts", "General", "Mine");
    let (before, after) = was.split_once(mine.trim_end()).unwrap();
    let now = part(&bytes, GLOSSARY);
    let new = now.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).unwrap_or_else(|| panic!("{now}"));
    assert!(new.starts_with("<w:docPart ") && new.ends_with("</w:docPart>") && new.matches("<w:docPart ").count() == 1, "{new}");

    let back = selected(&doc, (2, 0), (2, 6));
    assert!(save(&mut doc, "Signature", Gallery::AutoText, &back).unwrap());
    assert_eq!(signatures(&doc), all("Pay", "Return"));
    assert!(!save(&mut doc, "Regards", Gallery::AutoText, &back).unwrap(), "there was none");
    assert!(!save(&mut doc, "Old closing", Gallery::QuickParts, &back).unwrap(), "that of another category is not this one");
    assert_eq!(list(&doc).unwrap().iter().filter(|part| part.name == "Old closing").count(), 2);

    // Each goes alone.
    let (mut doc, was) = signed();
    for (gallery, category, text) in [(Gallery::QuickParts, "Letters", "Letters"), (Gallery::AutoText, "General", "Auto")] {
        let one = part_of(gallery, category);
        let had = String::from_utf8(doc.passthrough[GLOSSARY].to_vec()).unwrap();
        assert!(glossary::remove(&mut doc, &one).unwrap());
        assert!(glossary::entry(&doc, &one).unwrap().is_none() && !glossary::remove(&mut doc, &one).unwrap());
        let in_file = if gallery == Gallery::AutoText { "autoTxt" } else { "docParts" };
        let gone = had.replacen(signature(in_file, category, text).trim_end(), "", 1);
        assert_eq!(String::from_utf8(doc.passthrough[GLOSSARY].to_vec()).unwrap(), gone);
    }
    assert!(was.contains(&mine));
    let left: Vec<String> = signatures(&doc).into_iter().map(|(.., text)| text).collect();
    assert_eq!(left, ["Mine", "Own"]);
}

/// What a deleted part led to stays with the document that is open, so deleting one makes no room: the
/// message says what does, and that is so.
#[test]
fn a_document_with_no_room_for_a_part_says_what_makes_it() {
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    let mut manifest = String::from_utf8(doc.passthrough[EMBEDDED_PARTS].to_vec()).unwrap();
    for i in 0..5000 {
        manifest.push_str(&format!("P\tword/media/left{i}.png\timage/png\n"));
    }
    doc.passthrough.insert(EMBEDDED_PARTS.into(), std::sync::Arc::new(manifest.into_bytes()));
    let content = selected(&doc, (3, 0), (3, "Signed here\u{FFFC}".len()));
    let had = doc.passthrough.clone();
    let refused = save(&mut doc, "Seal", Gallery::QuickParts, &content).unwrap_err();
    assert!(refused.contains("until it is saved as a Word document (.docx) and that file is opened"), "{refused}");
    assert_eq!(doc.passthrough, had);
    let (_, mut doc) = reopened(&doc);
    assert!(!save(&mut doc, "Seal", Gallery::QuickParts, &content).unwrap());
    assert_eq!(text_of(&doc, "Seal"), "Signed here");
}

/// A document whose parts are only named here: which ones those are may be known or not.
#[test]
fn parts_that_are_not_here_are_no_empty_list() {
    let nothing = || std::sync::Arc::new(Vec::new());
    let mut doc = kition_doc_docx::read(&file(true)).unwrap();
    let content = selected(&doc, (1, 0), (1, 3));
    let whole = doc.passthrough.clone();
    for lacks in [KEPT_PARTS, EMBEDDED_PARTS] {
        doc.passthrough.clone_from(&whole);
        doc.passthrough.insert(lacks.into(), nothing());
        for refused in [list(&doc).unwrap_err(), save(&mut doc, "Pay", Gallery::QuickParts, &content).unwrap_err()] {
            assert!(refused.contains("Open the document in the editor, or work in a Word document (.docx)"), "{lacks}: {refused}");
        }
    }
    // The list of what the package keeps is here and has no glossary.
    let mut doc = kition_doc_docx::read(&file(false)).unwrap();
    doc.passthrough.insert(EMBEDDED_PARTS.into(), nothing());
    assert_eq!(list(&doc).unwrap(), []);
    assert!(save(&mut doc, "Pay", Gallery::QuickParts, &content).unwrap_err().contains("are not loaded here"), "what they are called is not known");
}
