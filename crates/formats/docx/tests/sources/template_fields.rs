//! A document with the named fields a template's places are marked with
//! (`wpsCustomData:docfieldStart` and `docfieldEnd`), built here: one that is a paragraph's whole
//! text, several in one paragraph, one without content, one in a table cell, one over three
//! paragraphs, one that is read-only, and marks that are no pair. Used by `template_fields.rs`
//! here and in the engine.

#![allow(dead_code, clippy::unwrap_used)]

use std::io::Write;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const DATA: &str = "http://www.wps.cn/officeDocument/2013/wpsCustomData";

fn choice(mark: &str) -> String {
    format!(r#"<mc:AlternateContent><mc:Choice Requires="wpsCustomData">{mark}</mc:Choice></mc:AlternateContent>"#)
}

/// A field's start mark as the file has it.
pub fn start(id: u32, name: &str) -> String {
    choice(&format!(r#"<wpsCustomData:docfieldStart id="{id}" docfieldname="{name}" hidden="0" print="1" readonly="0" index="{}"/>"#, id + 10))
}

/// A field's end mark as the file has it.
pub fn end(id: u32) -> String {
    choice(&format!(r#"<wpsCustomData:docfieldEnd id="{id}"/>"#))
}

pub fn run(text: &str) -> String {
    format!(r#"<w:r><w:rPr><w:sz w:val="32"/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

pub fn p(content: &str) -> String {
    format!("<w:p>{content}</w:p>")
}

/// A field around `content` in a paragraph.
pub fn field(id: u32, name: &str, content: &str) -> String {
    [start(id, name), content.to_owned(), end(id)].concat()
}

/// The document's body as the file has it.
pub fn body() -> String {
    let cell = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>{}</w:tc></w:tr></w:tbl>"#,
        p(&field(5, "cc", &run("Copy to")))
    );
    [
        p(&field(0, "title", &run("Title here"))),
        p(&[field(1, "office", &run("Office")), run(" ["), field(2, "year", &run("2000")), run("] "), field(3, "number", "")].concat()),
        p(&field(4, "sender", &run("Sender")).replace(r#"readonly="0""#, r#"readonly="1""#)),
        cell,
        p(&[start(6, "body"), run("First.")].concat()),
        p(&run("Second.")),
        p(&[run("Third."), end(6)].concat()),
        p(&[run("A mark "), start(7, "alone"), run("alone.")].concat()),
    ]
    .concat()
}

/// A package with `body`.
pub fn docx(body: &str) -> Vec<u8> {
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:mc="{MC}" xmlns:wpsCustomData="{DATA}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in [("[Content_Types].xml", types), ("_rels/.rels", rels), ("word/document.xml", &document)] {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// `word/document.xml` of a package.
pub fn document_xml(package: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut s).unwrap();
    s
}

/// What the document's paragraphs hold as the file spells it: `<name>` and `</name>` for a field's
/// marks, the text between, and `|` after each paragraph.
pub fn outline(xml: &str) -> String {
    let mut out = String::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut rest = xml;
    let attr = |tag: &str, name: &str| tag.split(&format!(" {name}=\"")).nth(1).and_then(|v| v.split('"').next()).unwrap_or("?").to_owned();
    while let Some(at) = rest.find('<') {
        let tag_end = rest[at..].find('>').unwrap() + at + 1;
        let tag = &rest[at..tag_end];
        if tag.starts_with("<wpsCustomData:docfieldStart") {
            let id = attr(tag, "id");
            assert!(!names.iter().any(|(i, _)| *i == id), "the number {id} is given twice");
            names.push((id, attr(tag, "docfieldname")));
            out.push_str(&format!("<{}>", attr(tag, "docfieldname")));
        } else if tag.starts_with("<wpsCustomData:docfieldEnd") {
            let id = attr(tag, "id");
            let name = names.iter().find(|(i, _)| *i == id).map_or("?", |(_, n)| n.as_str());
            out.push_str(&format!("</{name}>"));
        } else if tag == "</w:p>" {
            out.push('|');
        } else if tag.starts_with("<w:t>") || tag.starts_with("<w:t ") {
            let text_end = rest[tag_end..].find("</w:t>").unwrap() + tag_end;
            out.push_str(&rest[tag_end..text_end]);
        }
        rest = &rest[tag_end..];
    }
    out
}
