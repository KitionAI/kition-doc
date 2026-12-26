//! What an agent reads with a document holds all it needs to write in it
//! (`doc.agent.observe/whole-template`): the `content` of `file.inspect` lists every paragraph with its
//! id and the formatting in effect, every table cell's paragraphs, the headers and footers, the
//! page and the named fields, and the formatting it names is what `paragraph.set` and `format.set`
//! take.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Session;
use serde_json::{Value, json};

#[path = "../../../formats/docx/tests/sources/template_fields.rs"]
mod sources;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn content(s: &mut Session) -> Value {
    run(s, "file.inspect", json!({ "text": true }))["content"].clone()
}

fn session(body: &str) -> Session {
    let mut doc = kition_doc_docx::read(&sources::docx(body)).unwrap();
    doc.ensure_para_ids();
    Session::new(doc)
}

const TITLE: &str = r#"<w:p><w:pPr><w:spacing w:line="560" w:lineRule="exact"/><w:ind w:firstLine="640"/><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="SimSun"/><w:b/><w:sz w:val="44"/></w:rPr><w:t>Title</w:t></w:r></w:p>"#;

#[test]
fn a_paragraph_is_listed_with_the_formatting_in_effect() {
    let two = r#"<w:p><w:r><w:t xml:space="preserve">plain </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r></w:p>"#;
    let mut s = session(&[TITLE, two, TITLE].concat());
    let c = content(&mut s);
    let p = &c["paragraphs"];
    assert_eq!((p[0]["index"].as_u64(), p[0]["text"].as_str()), (Some(0), Some("Title")));
    // What says nothing of its own is left out: it is a paragraph, in the document's own style.
    assert_eq!((p[0].get("kind"), p[0].get("style")), (None, None));
    assert!(p[0]["id"].as_str().unwrap().starts_with("para:"));
    // Two paragraphs that look the same name one format.
    assert_eq!(p[0]["format"], p[2]["format"]);
    let format = &c["formats"][p[0]["format"].as_str().unwrap()];
    assert_eq!(format["paragraph"], json!({ "align": "center", "indentFirstLine": 32.0, "lineSpacing": { "points": 28.0 } }));
    let text = &format["text"];
    assert_eq!((&text["fontFamily"], &text["fontFamilyEastAsian"]), (&json!("Arial"), &json!("SimSun")));
    assert_eq!((&text["fontSize"], &text["bold"], text.get("italic")), (&json!(22.0), &json!(true), None));
    // A text formatted in parts lists them.
    let runs = p[1]["runs"].as_array().unwrap();
    let at: Vec<(u64, u64)> = runs.iter().map(|r| (r["start"].as_u64().unwrap(), r["end"].as_u64().unwrap())).collect();
    assert_eq!(at, [(0, 6), (6, 10)]);
    assert_eq!(c["formats"][runs[1]["format"].as_str().unwrap()]["text"]["bold"], true);
    assert_eq!(p[0].get("runs"), None);
}

/// All of a long document is listed: the host answers its first part, and any other one asked for.
#[test]
fn every_paragraph_of_a_long_document_is_listed() {
    let mut s = session(&TITLE.repeat(2_500));
    let c = content(&mut s);
    let p = c["paragraphs"].as_array().unwrap();
    assert_eq!((p.len(), &c["total"], &p[2_499]["index"]), (2_500, &json!(2_500), &json!(2_499)));
    assert_eq!(c["formats"].as_object().unwrap().len(), 1);
}

/// Which paragraphs each page holds, so that a page can be read alone.
#[test]
fn each_page_says_which_paragraphs_it_holds() {
    let line = r#"<w:p><w:r><w:t>line</w:t></w:r></w:p>"#;
    let next = r#"<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>next page</w:t></w:r></w:p>"#;
    let mut s = session(&[line, line, next, line, next].concat());
    assert_eq!(content(&mut s)["pages"], json!([[0, 1], [2, 3], [4, 4]]));
}

/// A protected document says what it takes, in the word of `file.restrictEditing`: a form its fields.
#[test]
fn a_protected_document_says_what_it_takes() {
    let mut s = session(TITLE);
    assert_eq!(content(&mut s).get("protection"), None);
    run(&mut s, "file.restrictEditing", json!({ "mode": "forms" }));
    assert_eq!(content(&mut s)["protection"], "forms");
}

/// A bookmark has no text and no formatting to list: the paragraph's format is its text's.
#[test]
fn a_bookmark_is_no_run_of_its_own() {
    let marked = TITLE.replace("</w:pPr><w:r>", r#"</w:pPr><w:bookmarkStart w:id="0" w:name="_GoBack"/><w:bookmarkEnd w:id="0"/><w:r>"#);
    let mut s = session(&[TITLE, &marked].concat());
    let c = content(&mut s);
    assert_eq!(c["paragraphs"][1]["objects"][0]["kind"], "bookmarkStart");
    assert_eq!(c["paragraphs"][1].get("runs"), None, "{c}");
    assert_eq!(c["paragraphs"][1]["format"], c["paragraphs"][0]["format"]);
}

#[test]
fn a_format_is_written_back_as_it_is_read() {
    let mut s = session(&[TITLE, &sources::p(&sources::run("Other"))].concat());
    let c = content(&mut s);
    let format = c["formats"][c["paragraphs"][0]["format"].as_str().unwrap()].clone();
    run(&mut s, "select.range", json!({ "anchor": { "block": 1, "off": 0 }, "focus": { "block": 1, "off": 5 } }));
    run(&mut s, "paragraph.set", json!({ "props": format["paragraph"] }));
    run(&mut s, "format.set", json!({ "props": format["text"] }));
    let c = content(&mut s);
    assert_eq!(c["paragraphs"][1]["format"], c["paragraphs"][0]["format"], "{c}");
}

#[test]
fn a_table_is_listed_with_every_paragraph_of_every_cell() {
    let cell = |content: &str| format!(r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr>{content}</w:tc>"#);
    let two = [sources::p(&sources::run("One")), sources::p(&sources::run("Two"))].concat();
    let table = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:trPr><w:trHeight w:val="600"/></w:trPr>{}</w:tr></w:tbl>"#,
        cell(&two)
    );
    let mut s = session(&[table, sources::p("")].concat());
    let c = content(&mut s);
    let t = &c["paragraphs"][0];
    assert_eq!((t["kind"].as_str(), &t["columnWidths"], &t["rows"][0]["height"]), (Some("table"), &json!([50.0, 100.0]), &json!(30.0)));
    let cell = &t["rows"][0]["cells"][0];
    assert_eq!(cell["columnSpan"], 2);
    let texts: Vec<&str> = cell["paragraphs"].as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["One", "Two"]);
    assert!(cell["paragraphs"].as_array().unwrap().iter().all(|p| p["id"].as_str().unwrap().starts_with("para:") && p["format"].is_string()));
}

#[test]
fn the_page_and_the_named_fields_are_listed() {
    let mut s = session(&sources::body());
    let c = content(&mut s);
    assert_eq!(c["fields"][0], json!({ "name": "title", "valueKind": "text", "value": "Title here" }));
    assert_eq!(c["fields"][4]["readOnly"], true);
    assert_eq!(c["page"]["pageSize"], json!({ "width": 595.3, "height": 841.9 }));
    assert_eq!(c["page"]["margins"]["top"], 72.0);
    // It is written back as it is read.
    run(&mut s, "page.pageSetup", json!({ "section": c["page"] }));
    assert_eq!(content(&mut s)["page"], c["page"]);
    assert_eq!(c.get("headers"), None);
}
