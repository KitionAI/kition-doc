//! A part of a file that cannot be read is never lost without a word: the document does not open,
//! and the error names the part, or, when nothing in the document needs it, it is written back as
//! it was.

use std::io::{Read, Write};

use kition_doc_docx::{DocxError, read, write};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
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
        ("<w:r><w:t>a</w:t></w:r>", "settings", "settings.xml"),
        ("<w:r><w:t>a</w:t></w:r>", "theme", "theme/theme1.xml"),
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
    let at = whole.windows(9).position(|w| w == b"the notes").unwrap();
    let mut damaged = whole.clone();
    damaged[at] = b'T';
    refused(&damaged, "word/footnotes.xml");
    let doc = format!(r#"<w:document {NS}><w:body><w:p/></w:body></w:document>"#);
    let rels = relationships(&[("officeDocument", "word/document.xml")]);
    let parts: &[(&str, &[u8])] =
        &[("_rels/.rels", rels.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", BROKEN)];
    refused(&zip(parts), "word/_rels/document.xml.rels");
}
