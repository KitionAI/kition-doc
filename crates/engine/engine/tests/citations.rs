//! The citations another office program made, wherever the document has them, and those it says are
//! not to be updated (`regressions/issue-citations-of-other-programs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;

use kition_doc_doc::{InlineObject, StoryRef};
use kition_doc_engine::Session;
use serde_json::{Value, json};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A citation as an office program writes one, in a control of its own; `begin` has the attributes of
/// the field's start.
fn citation(code: &str, begin: &str) -> String {
    format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="7"/><w:citation/></w:sdtPr><w:sdtContent><w:r><w:fldChar w:fldCharType="begin"{begin}/></w:r><w:r><w:instrText xml:space="preserve"> CITATION {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>(as it was)</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:sdtContent></w:sdt>"#
    )
}

/// A file with a locked citation and one that is not in its text, and one in a footnote.
fn file() -> Vec<u8> {
    let body = format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Ports grow </w:t></w:r>{}<w:r><w:footnoteReference w:id="1"/></w:r></w:p><w:p><w:r><w:t xml:space="preserve">and shrink </w:t></w:r>{}</w:p>"#,
        citation("Riv19 \\l 1033", r#" w:fldLock="1""#),
        citation("Riv19 \\l 1033", "")
    );
    let note = format!(r#"<w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r>{}</w:p></w:footnote>"#, citation("Che21 \\p 12 \\l 1033", ""));
    let parts = [
        (
            "_rels/.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        ("word/document.xml", format!("<w:document {W}><w:body>{body}</w:body></w:document>")),
        (
            "word/_rels/document.xml.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/footnotes" Target="footnotes.xml"/></Relationships>"#),
        ),
        ("word/footnotes.xml", format!("<w:footnotes {W}>{note}</w:footnotes>")),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// What the document's citations show: those of the text, then the note's.
fn citations(s: &Session) -> Vec<String> {
    let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|id| StoryRef::Part(*id)));
    let paragraphs = stories.flat_map(|story| s.doc.para_paths(story).into_iter().map(move |path| (story, path)));
    let objects = paragraphs.filter_map(|(story, path)| s.doc.para(story, &path)).flat_map(|p| &p.objects);
    let shown = |object: &InlineObject| match object {
        InlineObject::Field { instr, result, .. } if instr.contains("CITATION") => Some(result.clone()),
        _ => None,
    };
    objects.filter_map(shown).collect()
}

/// A new style and an update of the fields reach the citations in the notes too, whose sources are in
/// the bibliography, and leave a locked citation and a locked bibliography as they are.
#[test]
fn a_style_reaches_the_notes_and_leaves_locked_fields() {
    let mut s = Session::new(kition_doc_docx::read(&file()).unwrap());
    for (tag, author, title, year) in
        [("Che21", "Chen, Mei", "Shared Spaces", "2021"), ("Riv19", "Rivera, Alex", "Harbors", "2019"), ("Oko20", "Okoro, Ada", "Tides", "2020")]
    {
        run(&mut s, "citation.sources", json!({ "add": { "tag": tag, "author": author, "title": title, "year": year } }));
    }
    assert_eq!(citations(&s), ["(as it was)"; 3]);
    run(&mut s, "citation.style", json!({ "style": "chicago" }));
    assert_eq!(citations(&s), ["(as it was)", "(Rivera 2019)", "(Chen 2021, 12)"]);
    run(&mut s, "citation.style", json!({ "style": "apa" }));
    run(&mut s, "field.updateAll", json!({}));
    assert_eq!(citations(&s)[..2], ["(as it was)", "(Rivera, 2019)"]);
    assert!(citations(&s)[2].starts_with("(Chen, 2021"), "{:?}", citations(&s));

    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "bibliography.insert", json!({}));
    let list = |s: &Session| s.doc.plain_text(StoryRef::Body);
    let made = list(&s);
    assert!(made.contains("Shared Spaces") && made.contains("Harbors") && !made.contains("Tides"), "the sources cited: {made}");
    for block in &mut s.doc.body {
        let kition_doc_doc::Block::Para(p) = std::sync::Arc::make_mut(block) else { continue };
        for object in &mut p.objects {
            if let InlineObject::Field { instr, locked, .. } = object {
                *locked |= instr.contains("BIBLIOGRAPHY");
            }
        }
    }
    let entries =
        |text: String| text.lines().filter(|line| line.contains("Shared Spaces") || line.contains("Harbors")).map(str::to_owned).collect::<Vec<_>>();
    run(&mut s, "citation.style", json!({ "style": "ieee" }));
    assert_eq!(entries(list(&s)), entries(made));
}

#[test]
fn updating_fields_waits_for_a_known_citation_style() {
    let mut s = Session::new(kition_doc_docx::read(&file()).unwrap());
    run(&mut s, "citation.sources", json!({"add":{"tag":"Riv19","author":"Rivera, Alex","title":"Harbors","year":"2019"}}));
    let mut doc = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
    let sources = doc.passthrough.values_mut().find(|part| part.windows(10).any(|w| w == b"<b:Sources")).unwrap();
    let named = std::str::from_utf8(sources).unwrap().replacen("<b:Sources", r#"<b:Sources StyleName="House""#, 1);
    *sources = std::sync::Arc::new(named.into_bytes());
    let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
    run(&mut s, "field.updateAll", json!({}));
    assert_eq!(citations(&s), ["(as it was)"; 3]);
    run(&mut s, "citation.style", json!({"style":"chicago"}));
    assert_eq!(citations(&s)[1], "(Rivera 2019)");
}
