//! Comments in WordprocessingML (ISO/IEC 29500-1 §17.13.4, and the parts [MS-DOCX] adds:
//! `commentsExtended`, `commentsIds`, `commentsExtensible`, `people`): hand-written packages,
//! written for these tests from the specifications.

use std::io::{Read, Write};

use kition_doc_doc::para::NoteKind;
use kition_doc_doc::{Document, InlineObject, PartKind, StoryRef};

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

/// A package of `parts` (name, content).
fn zip(parts: &[(&str, String)]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(text.as_bytes()).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

/// The main document's relationships: (id, type under the OOXML relationships namespace, target).
fn rels(list: &[(&str, &str, &str)]) -> String {
    let mut s = String::from(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, ty, target) in list {
        s.push_str(&format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}" Target="{target}"/>"#
        ));
    }
    s.push_str("</Relationships>");
    s
}

fn document(body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W_NS}><w:body>{body}</w:body></w:document>"#)
}

/// A part's text from a package.
fn part(bytes: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entry = zip.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    Some(text)
}

/// One comment by `author` saying `text`, with id `id`.
fn comment(id: u32, author: &str, text: &str) -> String {
    format!(
        r#"<w:comment w:id="{id}" w:author="{author}" w:initials="X" w:date="2026-05-04T10:00:00Z"><w:p><w:r><w:annotationRef/></w:r><w:r><w:t>{text}</w:t></w:r></w:p></w:comment>"#
    )
}

/// The comment anchors (`(comment, is start)`) in the paragraphs of a story, in order.
fn anchors(d: &Document, story: StoryRef) -> Vec<(u32, bool)> {
    let mut out = Vec::new();
    for path in d.para_paths(story) {
        let Some(p) = d.para(story, &path) else { continue };
        for o in &p.objects {
            match o {
                InlineObject::CommentStart { id } => out.push((*id, true)),
                InlineObject::CommentEnd { id } => out.push((*id, false)),
                _ => {}
            }
        }
    }
    out
}

/// The story of the first note of `kind` the body refers to.
fn note_story(d: &Document, kind: NoteKind) -> StoryRef {
    for path in d.para_paths(StoryRef::Body) {
        for o in d.para(StoryRef::Body, &path).map(|p| p.objects.clone()).unwrap_or_default() {
            if let InlineObject::NoteRef { kind: k, id, .. } = o
                && k == kind
            {
                return StoryRef::Part(id);
            }
        }
    }
    panic!("no {kind:?} referred to")
}

/// A document whose footnote, endnote and header each hold a comment's range (comments 1, 2 and
/// 3), and whose body holds comment 0's.
fn notes_and_header_with_comments() -> Vec<u8> {
    let note = |tag: &str, id: u32, c: u32| {
        format!(
            r#"<w:{tag} w:id="{id}"><w:p><w:r><w:{tag}Ref/></w:r><w:r><w:t xml:space="preserve"> See </w:t></w:r><w:commentRangeStart w:id="{c}"/><w:r><w:t>this</w:t></w:r><w:commentRangeEnd w:id="{c}"/><w:r><w:commentReference w:id="{c}"/></w:r></w:p></w:{tag}>"#
        )
    };
    let footnotes = format!(r#"<w:footnotes {W_NS}>{}</w:footnotes>"#, note("footnote", 1, 1));
    let endnotes = format!(r#"<w:endnotes {W_NS}>{}</w:endnotes>"#, note("endnote", 1, 2));
    let header = format!(
        r#"<w:hdr {W_NS}><w:p><w:commentRangeStart w:id="3"/><w:r><w:t>Head</w:t></w:r><w:commentRangeEnd w:id="3"/><w:r><w:commentReference w:id="3"/></w:r></w:p></w:hdr>"#
    );
    let comments = format!(
        r#"<w:comments {W_NS}>{}{}{}{}</w:comments>"#,
        comment(0, "Ann", "Body"),
        comment(1, "Ann", "Footnote"),
        comment(2, "Ben", "Endnote"),
        comment(3, "Ben", "Header")
    );
    let body = r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Text</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r><w:r><w:footnoteReference w:id="1"/></w:r><w:r><w:endnoteReference w:id="1"/></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rId4"/></w:sectPr>"#;
    zip(&[
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document(body)),
        (
            "word/_rels/document.xml.rels",
            rels(&[
                ("rId1", "footnotes", "footnotes.xml"),
                ("rId2", "endnotes", "endnotes.xml"),
                ("rId3", "comments", "comments.xml"),
                ("rId4", "header", "header1.xml"),
            ]),
        ),
        ("word/footnotes.xml", footnotes),
        ("word/endnotes.xml", endnotes),
        ("word/header1.xml", header),
        ("word/comments.xml", comments),
    ])
}

/// The header story of the document's last section.
fn header_story(d: &Document) -> StoryRef {
    let id = d.parts.iter().find(|(_, p)| p.kind == PartKind::Header).map(|(id, _)| *id).unwrap_or_else(|| panic!("no header"));
    StoryRef::Part(id)
}

#[test]
fn comment_ranges_in_notes_and_headers_are_read_and_written() {
    let d = kition_doc_docx::read(&notes_and_header_with_comments()).unwrap();
    assert_eq!(d.comments.len(), 4);
    assert_eq!(anchors(&d, StoryRef::Body), [(0, true), (0, false)]);
    assert_eq!(anchors(&d, note_story(&d, NoteKind::Footnote)), [(1, true), (1, false)], "a footnote keeps its comment's range");
    assert_eq!(anchors(&d, note_story(&d, NoteKind::Endnote)), [(2, true), (2, false)], "an endnote keeps its comment's range");
    assert_eq!(anchors(&d, header_story(&d)), [(3, true), (3, false)], "a header keeps its comment's range");

    let written = kition_doc_docx::write(&d).unwrap();
    for (name, id) in [("word/footnotes.xml", 1), ("word/endnotes.xml", 2)] {
        let xml = part(&written, name).unwrap_or_else(|| panic!("{name} written"));
        for tag in ["commentRangeStart", "commentRangeEnd", "commentReference"] {
            assert!(xml.contains(&format!(r#"<w:{tag} w:id="{id}"/>"#)), "{name}: {tag} of comment {id}: {xml}");
        }
    }
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(anchors(&again, note_story(&again, NoteKind::Footnote)).len(), 2);
    assert_eq!(anchors(&again, note_story(&again, NoteKind::Endnote)).len(), 2);
    assert_eq!(anchors(&again, header_story(&again)).len(), 2);
}
