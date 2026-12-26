//! A `.docx` holding what the document model does not (form fields' data, phonetic guides, emphasis
//! marks, links' tips, permission ranges, tracked rows and cells, another file's content, note
//! options) is opened, typed in and saved as a person does it: everything is still there, at its
//! place, after an edit, an undo and a redo, and by way of a `.kdoc`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Read, Write};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const BY: &str = r#"w:author="Ana" w:date="2026-01-02T03:04:05Z""#;

/// The body: a paragraph to type in, then one of each.
fn body() -> String {
    let cell = |tc_pr: &str, text: &str| format!("<w:tc><w:tcPr>{tc_pr}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>");
    let gone = r#"<w:tc><w:p><w:r><w:t xml:space="preserve">gone</w:t></w:r></w:p></w:tc>"#;
    [
        "<w:p><w:r><w:t>Type here.</w:t></w:r></w:p>".to_string(),
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Agree"/><w:enabled/><w:calcOnExit w:val="0"/><w:checkBox><w:sizeAuto/><w:default w:val="1"/></w:checkBox></w:ffData></w:fldChar></w:r><w:r><w:instrText xml:space="preserve"> FORMCHECKBOX </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#.into(),
        r#"<w:p><w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="10"/></w:rubyPr><w:rt><w:r><w:t>kan</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>BASE</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:rPr><w:em w:val="dot"/></w:rPr><w:t>marked</w:t></w:r></w:p>"#.into(),
        r#"<w:p><w:permStart w:id="7" w:edGrp="everyone"/><w:hyperlink w:anchor="there" w:tooltip="Go there" w:tgtFrame="_blank"><w:r><w:t>link</w:t></w:r></w:hyperlink><w:permEnd w:id="7"/></w:p>"#.into(),
        r#"<w:altChunk r:id="rId9"/>"#.into(),
        format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr><w:trPr><w:del w:id="4" {BY}/></w:trPr>{gone}{gone}</w:tr></w:tbl>"#,
            cell("", "one"),
            cell(&format!(r#"<w:cellIns w:id="5" {BY}/>"#), "two"),
        ),
        r#"<w:p><w:r><w:t>Last.</w:t></w:r></w:p><w:sectPr><w:footnotePr><w:numFmt w:val="lowerRoman"/><w:numRestart w:val="eachPage"/></w:footnotePr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#.into(),
    ]
    .concat()
}

/// What a written document must still say.
fn kept() -> Vec<String> {
    let mut all: Vec<String> = [
        r#"<w:name w:val="Agree"/>"#,
        "<w:checkBox>",
        "<w:rubyBase>",
        r#"<w:hps w:val="10"/>"#,
        r#"<w:em w:val="dot"/>"#,
        r#"w:tooltip="Go there""#,
        r#"w:tgtFrame="_blank""#,
        "<w:permStart ",
        "<w:permEnd ",
        "<w:altChunk ",
        r#"<w:numRestart w:val="eachPage"/>"#,
    ]
    .map(String::from)
    .to_vec();
    all.extend(["<w:del ", "<w:cellIns "].map(String::from));
    all
}

fn package() -> Vec<u8> {
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{}</w:body></w:document>"#,
        body()
    );
    let rels = |kind: &str, id: &str, target: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/></Relationships>"#
        )
    };
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in [
        ("_rels/.rels", rels("officeDocument", "rId1", "word/document.xml")),
        ("word/_rels/document.xml.rels", rels("aFChunk", "rId9", "chunk.html")),
        ("word/document.xml", document),
        ("word/chunk.html", "<p>Another file</p>".into()),
    ] {
        zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(text.as_bytes()).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn document_xml(package: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = String::new();
    z.by_name("word/document.xml").unwrap().read_to_string(&mut out).unwrap();
    out
}

fn exec(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn holds_all(when: &str, xml: &str) {
    for piece in kept() {
        assert!(xml.contains(&piece), "{when}: no {piece} in {xml}");
    }
    // Each at its place: the order of the file.
    let places: Vec<usize> =
        ["Type here", "Agree", "BASE", "marked", "Go there", "<w:altChunk ", "two", "gone", "Last."].iter().map(|w| xml.find(w).unwrap()).collect();
    assert!(places.is_sorted(), "{when}: {places:?} in {xml}");
}

#[test]
fn a_document_typed_in_keeps_what_the_model_does_not_hold() {
    let mut doc = DocDocument::open("Form.docx", &package()).unwrap();
    holds_all("opened", &document_xml(&doc.save(Some("Form.docx")).unwrap()));
    exec(&mut doc, "text.insert", json!({ "text": "Now " }));
    let typed = document_xml(&doc.save(Some("Form.docx")).unwrap());
    holds_all("typed in", &typed);
    // Inside the paragraphs that hold some of it.
    for block in [2, 3, 6] {
        exec(&mut doc, "caret.set", json!({ "pos": { "block": block, "off": 0 } }));
        exec(&mut doc, "text.insert", json!({ "text": "x" }));
    }
    holds_all("typed beside", &document_xml(&doc.save(Some("Form.docx")).unwrap()));
    for _ in 0..3 {
        exec(&mut doc, "edit.undo", json!({}));
    }
    holds_all("undone", &document_xml(&doc.save(Some("Form.docx")).unwrap()));
    exec(&mut doc, "edit.redo", json!({}));
    holds_all("redone", &document_xml(&doc.save(Some("Form.docx")).unwrap()));
    let again = DocDocument::open("Form.docx", &doc.save(Some("Form.docx")).unwrap()).unwrap();
    holds_all("opened again", &document_xml(&again.save(Some("Form.docx")).unwrap()));
    // By way of a .kdoc, with the parts it names from the host's store.
    let mut kdoc = DocDocument::open("Form.kdoc", &doc.save(Some("Form.kdoc")).unwrap()).unwrap();
    for reference in kdoc.wanted_assets() {
        assert!(kdoc.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap(), "{reference}");
    }
    holds_all("by way of a .kdoc", &document_xml(&kdoc.save(Some("Form.docx")).unwrap()));
}
