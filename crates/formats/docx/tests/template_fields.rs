//! The named fields of a template (`doc.file.docx/template-fields`,
//! `wpsCustomData:docfieldStart` and `docfieldEnd`) are read as content controls and written back
//! as the file had them, around the same content; marks that are no pair stay where they were.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_doc::{Block, Document, Paragraph, Wrapper};

#[path = "sources/template_fields.rs"]
mod sources;

use sources::*;

fn read(body: &str) -> Document {
    kition_doc_docx::read(&docx(body)).unwrap()
}

/// The document read and written again.
fn written(body: &str) -> String {
    document_xml(&kition_doc_docx::write(&read(body)).unwrap())
}

fn para(d: &Document, i: usize) -> &Paragraph {
    d.body[i].as_para().unwrap()
}

fn name(w: &Wrapper) -> &str {
    w.content_control.as_ref().unwrap().name.as_deref().unwrap()
}

#[test]
fn a_template_s_fields_are_controls_around_their_content() {
    let d = read(&body());
    let runs = |i: usize| -> Vec<(String, Vec<String>)> {
        let p = para(&d, i);
        p.run_ranges().map(|(r, c)| (p.text[r].to_owned(), c.sdt.iter().map(|w| name(w).to_owned()).collect())).collect()
    };
    assert_eq!(runs(0), [("Title here".to_owned(), vec!["title".to_owned()])]);
    let in_line = [("Office", "office"), (" [", ""), ("2000", "year"), ("] ", ""), ("\u{FFFC}", "number")];
    let expected: Vec<(String, Vec<String>)> =
        in_line.iter().map(|(t, n)| ((*t).to_owned(), if n.is_empty() { vec![] } else { vec![(*n).to_owned()] })).collect();
    assert_eq!(runs(1), expected);
    // An empty field takes the formatting of the text before it.
    assert_eq!(para(&d, 1).props_of_char(para(&d, 1).len() - 3).size, Some(16.0));
    let read_only = |i: usize| para(&d, i).runs[0].props.sdt[0].content_control.as_ref().unwrap().read_only;
    assert_eq!((read_only(0), read_only(2)), (false, true));
    // Over three paragraphs: around each of them.
    let around: Vec<Vec<&str>> = (3..8)
        .map(|i| match &*d.body[i] {
            Block::Para(p) => p.wrap.iter().map(name).collect(),
            Block::Table(t) => t.wrap.iter().map(name).collect(),
        })
        .collect();
    assert_eq!(around, [vec![], vec!["body"], vec!["body"], vec!["body"], vec![]]);
    assert_eq!(para(&d, 4).text, "First.");
}

#[test]
fn a_template_s_fields_are_written_as_the_file_had_them() {
    let source = document_xml(&docx(&body()));
    let out = written(&body());
    assert_eq!(outline(&out), outline(&source));
    // Every mark is spelled as it was, with the number it had.
    for id in 0..7 {
        assert!(out.contains(&end(id)), "the end of field {id}");
    }
    for (id, name) in [(0, "title"), (1, "office"), (2, "year"), (3, "number"), (5, "cc"), (6, "body"), (7, "alone")] {
        assert!(out.contains(&start(id, name)), "the start of {name}");
    }
    assert!(out.contains("xmlns:wpsCustomData="));
    // Written once more from what was read back: the same.
    let again = document_xml(&kition_doc_docx::write(&kition_doc_docx::read(&kition_doc_docx::write(&read(&body())).unwrap()).unwrap()).unwrap());
    assert_eq!(outline(&again), outline(&source));
    // A document without any has no trace of them.
    assert!(!written(&p(&run("Plain"))).contains("wpsCustomData"));
}

#[test]
fn fields_that_nest_with_controls_and_tables_keep_their_ends() {
    let sdt = |content: &str| format!("<w:sdt><w:sdtPr><w:tag w:val=\"c\"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>");
    let table = |content: &str| {
        format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>{content}</w:tc></w:tr></w:tbl>"#
        )
    };
    let cases = [
        // One field in another, and two that end together.
        p(&field(0, "outer", &[run("a"), field(1, "inner", &run("b")), run("c")].concat())),
        p(&field(0, "outer", &[run("a"), field(1, "inner", &run("b"))].concat())),
        // Fields that cross.
        p(&[start(0, "a"), run("1"), start(1, "b"), run("2"), end(0), run("3"), end(1)].concat()),
        // A control in a field, a field in a control, and a field that starts in a control.
        p(&field(0, "a", &[run("1"), sdt(&run("2")), run("3")].concat())),
        p(&sdt(&[run("1"), field(0, "a", &run("2")), run("3")].concat())),
        p(&[sdt(&[run("1"), start(0, "a"), run("2")].concat()), run("3"), end(0)].concat()),
        // Paragraphs in a control, all of them and more than them in a field.
        sdt(&[p(&[start(0, "a"), run("1")].concat()), p(&[run("2"), end(0)].concat())].concat()),
        [p(&[start(0, "a"), run("0")].concat()), sdt(&p(&run("1"))), p(&[run("2"), end(0)].concat())].concat(),
        // Two fields over paragraphs, one after the other and one in the other.
        [
            p(&[start(0, "a"), run("1")].concat()),
            p(&[run("2"), end(0)].concat()),
            p(&[start(1, "b"), run("3")].concat()),
            p(&[run("4"), end(1)].concat()),
        ]
        .concat(),
        [p(&[start(0, "a"), start(1, "b"), run("1")].concat()), p(&[run("2"), end(1)].concat()), p(&[run("3"), end(0)].concat())].concat(),
        // A field whose paragraphs start and end in the middle of a line.
        [p(&[run("0"), start(0, "a"), run("1")].concat()), p(&[run("2"), end(0), run("3")].concat())].concat(),
        // A table in a field's paragraphs, and a field whose marks are in two cells.
        [p(&[start(0, "a"), run("1")].concat()), table(&p(&run("2"))), p(&[run("3"), end(0)].concat())].concat(),
        [table(&p(&[start(0, "a"), run("1")].concat())), table(&p(&[run("2"), end(0)].concat())), p("")].concat(),
    ];
    for (i, body) in cases.iter().enumerate() {
        assert_eq!(outline(&written(body)), outline(&document_xml(&docx(body))), "case {i}");
    }
}

#[test]
fn a_field_that_ends_with_a_table_ends_in_the_paragraph_after_it() {
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let body = [p(&[start(0, "a"), run("1")].concat()), table.to_owned(), p(&[end(0), run("after")].concat())].concat();
    let d = read(&body);
    assert_eq!(para(&d, 0).wrap.len(), 1);
    assert_eq!(d.body[1].as_table().unwrap().wrap.len(), 1);
    assert_eq!(para(&d, 2).wrap.len(), 0);
    let out = document_xml(&kition_doc_docx::write(&d).unwrap());
    assert_eq!(outline(&out), outline(&document_xml(&docx(&body))));
}

/// The marks of a field in tables as deep as they are read are written so that they can be read.
#[test]
fn a_field_in_the_deepest_table_is_written_as_the_file_had_it() {
    let table = |content: String| {
        format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>{content}<w:p/></w:tc></w:tr></w:tbl>"#
        )
    };
    for tables in [1, 17, kition_doc_doc::MAX_TABLE_DEPTH] {
        let body = (0..tables).fold(p(&field(0, "deep", &run("words"))), |inner, _| table(inner));
        let out = written(&body);
        assert!(out.contains("xmlns:wpsCustomData="), "in {tables} tables");
        assert!(out.contains(&start(0, "deep")) && out.contains(&end(0)), "in {tables} tables");
        let again = kition_doc_docx::read(&kition_doc_docx::write(&read(&body)).unwrap()).unwrap();
        let path = again.para_paths(kition_doc_doc::StoryRef::Body).into_iter().next().unwrap();
        let inner = again.para(kition_doc_doc::StoryRef::Body, &path).unwrap();
        assert_eq!((inner.plain_text().as_str(), name(&inner.runs[0].props.sdt[0])), ("words", "deep"), "in {tables} tables");
    }
}
