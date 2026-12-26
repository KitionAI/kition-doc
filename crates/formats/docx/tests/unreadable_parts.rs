//! A part of a file that cannot be read is never lost without a word. When the document shows what
//! the part holds, it does not open, and the error names the part. When it does without, it opens:
//! a part the writer would not write is written back as it was, and any other is named beside the
//! document.

use std::io::{Read, Write};

use kition_doc_doc::{Document, InlineObject, StoryRef};
use kition_doc_docx::{DocxError, read, read_noting, write};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
/// The namespaces of the parts beside a document's text ([`report`]).
const BESIDE: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:w16cid="http://schemas.microsoft.com/office/word/2016/wordml/cid" xmlns:w16cex="http://schemas.microsoft.com/office/word/2018/wordml/cex" xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// What is left of a part no element of which can be read.
const BROKEN: &[u8] = b"no longer a part";

fn relationships(list: &[(&str, &str)]) -> String {
    let list: String = list
        .iter()
        .enumerate()
        .map(|(i, (kind, target))| format!(r#"<Relationship Id="rId{}" Type="{REL}/{kind}" Target="{target}"/>"#, i + 1))
        .collect();
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#)
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

/// A document of one paragraph `inner` with the part `name` of type `kind` holding `bytes`.
fn with_part(inner: &str, kind: &str, name: &str, bytes: &[u8]) -> Vec<u8> {
    let doc = format!(r#"<w:document {NS}><w:body><w:p>{inner}</w:p></w:body></w:document>"#);
    zip(&[
        ("_rels/.rels", relationships(&[("officeDocument", "word/document.xml")]).as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", relationships(&[(kind, name)]).as_bytes()),
        (&format!("word/{name}"), bytes),
    ])
}

fn part(package: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut s = Vec::new();
    z.by_name(name).unwrap().read_to_end(&mut s).unwrap();
    s
}

fn refused(bytes: &[u8], part: &str) {
    match read(bytes) {
        Err(e @ DocxError::Unreadable { .. }) => assert!(e.to_string().contains(part), "{e}"),
        other => panic!("{part}: opened, or refused without naming it: {:?}", other.map(|_| "opened")),
    }
}

/// What the document needs of the part would be gone: it does not open.
#[test]
fn a_part_the_document_needs_is_named() {
    for (inner, kind, name) in [
        (r#"<w:r><w:t>a</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r>"#, "footnotes", "footnotes.xml"),
        (r#"<w:r><w:t>a</w:t></w:r><w:r><w:endnoteReference w:id="2"/></w:r>"#, "endnotes", "endnotes.xml"),
        (
            r#"<w:commentRangeStart w:id="0"/><w:r><w:t>a</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>"#,
            "comments",
            "comments.xml",
        ),
        (r#"<w:pPr><w:pStyle w:val="Quote"/></w:pPr><w:r><w:t>a</w:t></w:r>"#, "styles", "styles.xml"),
        (r#"<w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>a</w:t></w:r>"#, "numbering", "numbering.xml"),
        (r#"<w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr></w:pPr><w:r><w:t>a</w:t></w:r>"#, "header", "header1.xml"),
    ] {
        refused(&with_part(inner, kind, name, BROKEN), name);
    }
}

/// A part nothing in the document refers to is written back as it was, once, also after a second
/// save; a document that then gets such a part of its own has that one.
#[test]
fn a_part_the_document_does_without_stays() {
    for (kind, name) in [
        ("footnotes", "footnotes.xml"),
        ("endnotes", "endnotes.xml"),
        ("comments", "comments.xml"),
        ("styles", "styles.xml"),
        ("numbering", "numbering.xml"),
    ] {
        let mut doc = read(&with_part("<w:r><w:t>a</w:t></w:r>", kind, name, BROKEN)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut written = write(&doc).unwrap();
        for _ in 0..2 {
            let rels = String::from_utf8(part(&written, "word/_rels/document.xml.rels")).unwrap();
            assert_eq!(rels.matches(&format!("/{kind}\"")).count(), 1, "{name}: {rels}");
            assert_eq!(part(&written, &format!("word/{name}")), BROKEN, "{name}");
            written = write(&read(&written).unwrap()).unwrap();
        }
        if kind != "styles" {
            continue;
        }
        let kition_doc_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!("a paragraph") };
        p.props.style = Some("Heading1".into());
        p.touch();
        let written = write(&doc).unwrap();
        let rels = String::from_utf8(part(&written, "word/_rels/document.xml.rels")).unwrap();
        assert_eq!(rels.matches("/styles\"").count(), 1, "{rels}");
        assert_eq!(read(&written).unwrap().body[0].as_para().unwrap().props.style.as_deref(), Some("Heading1"));
    }
}

/// An entry of the package whose bytes are damaged is named too: skipped, the part would look as
/// if the file never had it. The same for what the document's parts relate to.
#[test]
fn a_damaged_entry_is_named() {
    let whole = with_part(r#"<w:r><w:footnoteReference w:id="2"/></w:r>"#, "footnotes", "footnotes.xml", b"<w:footnotes>the notes</w:footnotes>");
    refused(&damaged(&whole, "the notes"), "word/footnotes.xml");
    let doc = format!(r#"<w:document {NS}><w:body><w:p/></w:body></w:document>"#);
    let rels = relationships(&[("officeDocument", "word/document.xml")]);
    let parts: &[(&str, &[u8])] =
        &[("_rels/.rels", rels.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", BROKEN)];
    refused(&zip(parts), "word/_rels/document.xml.rels");
    let whole = with_part("<w:r><w:t>the text</w:t></w:r>", "styles", "styles.xml", b"<w:styles/>");
    refused(&damaged(&whole, "the text"), "word/document.xml");
    let header = r#"<w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr></w:pPr><w:r><w:t>a</w:t></w:r>"#;
    refused(&damaged(&with_part(header, "header", "header1.xml", b"<w:hdr>the header</w:hdr>"), "the header"), "word/header1.xml");
}

/// `package` with the first byte of `text` changed: the entry that holds it is no longer what its
/// checksum says.
fn damaged(package: &[u8], text: &str) -> Vec<u8> {
    let at = package.windows(text.len()).position(|w| w == text.as_bytes()).unwrap_or_else(|| panic!("no {text:?}"));
    let mut out = package.to_vec();
    out[at] = b'!';
    out
}

/// What a part of [`report`] says in it, to find it by.
fn says(name: &str) -> String {
    format!("what {name} says")
}

/// A document of a picture, a comment and the parts beside a document's text, each saying its name;
/// the parts of `broken` hold no XML.
fn report(broken: &[&str]) -> Vec<u8> {
    let xml = |name: &str, root: &str, inner: &str| format!("<{root} {NS} {BESIDE}><!--{}-->{inner}</{root}>", says(name)).into_bytes();
    let picture = r#"<w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="3" name="P" descr="the plan"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="rId1"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;
    let body = format!(
        r#"<w:body><w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Report</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p><w:p>{picture}</w:p></w:body>"#
    );
    let comment = r#"<w:comment w:id="0" w:author="A"><w:p w14:paraId="00000001"><w:r><w:t>note</w:t></w:r></w:p></w:comment>"#;
    let rels = relationships(&[
        ("image", "media/image1.png"),
        ("settings", "settings.xml"),
        ("theme", "theme/theme1.xml"),
        ("fontTable", "fontTable.xml"),
        ("comments", "comments.xml"),
        ("commentsExtended", "commentsExtended.xml"),
        ("commentsIds", "commentsIds.xml"),
        ("commentsExtensible", "commentsExtensible.xml"),
        ("header", "header9.xml"),
        ("customXml", "../customXml/item1.xml"),
    ]);
    let package = relationships(&[
        ("officeDocument", "word/document.xml"),
        ("core-properties", "docProps/core.xml"),
        ("extended-properties", "docProps/app.xml"),
        ("custom-properties", "docProps/custom.xml"),
        ("thumbnail", "docProps/thumbnail.jpeg"),
    ]);
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/></Types>"#;
    let part = |name: &str, bytes: Vec<u8>| (name.to_owned(), if broken.contains(&name) { BROKEN.to_vec() } else { bytes });
    let of = |name: &str, root: &str, inner: &str| part(name, xml(name, root, inner));
    let parts = [
        part("[Content_Types].xml", types.as_bytes().to_vec()),
        part("_rels/.rels", package.into_bytes()),
        of("word/document.xml", "w:document", &body),
        part("word/_rels/document.xml.rels", rels.into_bytes()),
        part("word/media/image1.png", says("word/media/image1.png").into_bytes()),
        of("word/settings.xml", "w:settings", ""),
        of("word/theme/theme1.xml", "a:theme", ""),
        of("word/fontTable.xml", "w:fonts", r#"<w:font w:name="Own"><w:embedRegular r:id="rId1"/></w:font>"#),
        part("word/_rels/fontTable.xml.rels", relationships(&[("font", "fonts/font1.odttf")]).into_bytes()),
        part("word/fonts/font1.odttf", says("word/fonts/font1.odttf").into_bytes()),
        of("word/comments.xml", "w:comments", comment),
        of("word/commentsExtended.xml", "w15:commentsEx", ""),
        of("word/commentsIds.xml", "w16cid:commentsIds", ""),
        of("word/commentsExtensible.xml", "w16cex:commentsExtensible", ""),
        of("word/header9.xml", "w:hdr", "<w:p/>"),
        of("customXml/item1.xml", "item", ""),
        of("docProps/core.xml", "cp:coreProperties", ""),
        of("docProps/app.xml", "Properties", ""),
        of("docProps/custom.xml", "Properties", ""),
        part("docProps/thumbnail.jpeg", says("docProps/thumbnail.jpeg").into_bytes()),
    ];
    let parts: Vec<(&str, &[u8])> = parts.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    zip(&parts)
}

/// The report's text, its comment and its picture's frame are here.
fn has_its_text(doc: &Document, what: &str) {
    assert!(doc.plain_text(StoryRef::Body).contains("Report"), "{what}: the text");
    assert_eq!(doc.comments.len(), 1, "{what}: the comment");
    let objects = doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects);
    let alts: Vec<&str> = objects.filter_map(|o| if let InlineObject::Image { alt, .. } = o { Some(alt.as_str()) } else { None }).collect();
    assert_eq!(alts, ["the plan"], "{what}: the picture's frame");
}

/// The report opened from `package`, which lacks `unread` alone, and saved: the file has what the
/// document shows, each of the parts there is one of once, and nothing in it is damaged.
fn opens_without(package: &[u8], unread: &str) {
    let (doc, named) = read_noting(package, None).unwrap_or_else(|e| panic!("{unread}: {e}"));
    assert_eq!(named, [unread]);
    has_its_text(&doc, unread);
    let written = write(&doc).unwrap();
    let (again, named) = read_noting(&written, None).unwrap_or_else(|e| panic!("{unread}: {e}"));
    assert_eq!(named, Vec::<String>::new(), "{unread}: the file written");
    has_its_text(&again, unread);
    let rels = String::from_utf8(part(&written, "word/_rels/document.xml.rels")).unwrap();
    for kind in ["settings", "theme", "comments", "commentsExtended", "commentsIds", "commentsExtensible"] {
        assert!(rels.matches(&format!("/{kind}\"")).count() <= 1, "{unread}: {kind} in {rels}");
    }
    let rels = String::from_utf8(part(&written, "_rels/.rels")).unwrap();
    for kind in ["core-properties", "extended-properties", "custom-properties"] {
        assert!(rels.matches(&format!("/{kind}\"")).count() <= 1, "{unread}: {kind} in {rels}");
    }
}

/// A damaged picture, font, thumbnail, property or any other part the document's text is shown
/// without is no reason to refuse the text: the document opens, and what is not in it is named.
#[test]
fn a_damaged_part_the_text_is_shown_without_is_named() {
    let whole = report(&[]);
    let (doc, named) = read_noting(&whole, None).unwrap();
    assert_eq!(named, Vec::<String>::new());
    assert_eq!(doc.media.len(), 1);
    has_its_text(&doc, "whole");
    for name in [
        "word/media/image1.png",
        "word/fonts/font1.odttf",
        "docProps/thumbnail.jpeg",
        "docProps/core.xml",
        "docProps/app.xml",
        "docProps/custom.xml",
        "customXml/item1.xml",
        "word/settings.xml",
        "word/theme/theme1.xml",
        "word/commentsExtended.xml",
        "word/commentsIds.xml",
        "word/commentsExtensible.xml",
        // No section names it.
        "word/header9.xml",
    ] {
        opens_without(&damaged(&whole, &says(name)), name);
    }
}

/// The same for a part that comes out whole and is no XML.
#[test]
fn a_part_that_is_not_xml_and_not_shown_is_named() {
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/_rels/fontTable.xml.rels",
        "docProps/core.xml",
        "docProps/custom.xml",
        "word/settings.xml",
        "word/theme/theme1.xml",
        "word/commentsExtended.xml",
        "word/commentsIds.xml",
        "word/commentsExtensible.xml",
    ] {
        opens_without(&report(&[name]), name);
    }
}

/// Several at once are named each once.
#[test]
fn every_part_not_read_is_named() {
    let broken = report(&["word/settings.xml"]);
    let both = damaged(&damaged(&broken, &says("word/media/image1.png")), &says("docProps/core.xml"));
    let (_, mut named) = read_noting(&both, None).unwrap();
    named.sort();
    assert_eq!(named, ["docProps/core.xml", "word/media/image1.png", "word/settings.xml"]);
}
