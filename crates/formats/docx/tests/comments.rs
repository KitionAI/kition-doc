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

/// The value of attribute `name` in each `<tag …>` element of `xml`, in order.
fn attrs(xml: &str, tag: &str, name: &str) -> Vec<String> {
    xml.split(&format!("<{tag} "))
        .skip(1)
        .map(|e| {
            let e = e.split('>').next().unwrap_or("");
            e.split(&format!(" {name}=\""))
                .nth(1)
                .or_else(|| e.strip_prefix(&format!("{name}=\"")))
                .and_then(|r| r.split('"').next())
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

/// A document with a thread made in Kition on "beta": Ann Lee's comment and Bo's reply, each with
/// its local and UTC times.
fn thread_made_here() -> Document {
    let mut d = Document::new();
    d.body = vec![kition_doc_doc::para_block(kition_doc_doc::Paragraph::with_text("Alpha beta", Default::default()))];
    let props = Default::default();
    d.insert_object(&kition_doc_doc::Pos::body(0, 10), InlineObject::CommentEnd { id: 0 }, &props).unwrap();
    d.insert_object(&kition_doc_doc::Pos::body(0, 6), InlineObject::CommentStart { id: 0 }, &props).unwrap();
    let text = |d: &mut Document, t: &str| {
        d.add_part(PartKind::Comment, vec![kition_doc_doc::para_block(kition_doc_doc::Paragraph::with_text(t, Default::default()))])
    };
    let part = text(&mut d, "Why beta?");
    d.comments.insert(
        0,
        kition_doc_doc::Comment {
            author: "Ann Lee".into(),
            initials: "AL".into(),
            date: "2026-05-04T18:30:00Z".into(),
            date_utc: "2026-05-04T10:30:00Z".into(),
            part,
            in_people: true,
            ..Default::default()
        },
    );
    let part = text(&mut d, "Because.");
    d.comments.insert(
        1,
        kition_doc_doc::Comment {
            author: "Bo".into(),
            initials: "B".into(),
            date: "2026-05-04T18:31:00Z".into(),
            date_utc: "2026-05-04T10:31:00Z".into(),
            parent: Some(0),
            part,
            in_people: true,
            ..Default::default()
        },
    );
    d
}

#[test]
fn a_thread_made_here_fills_every_comment_part() {
    let written = kition_doc_docx::write(&thread_made_here()).unwrap();
    let comments = part(&written, "word/comments.xml").unwrap();
    assert_eq!(attrs(&comments, "w:comment", "w:id"), ["0", "1"]);
    assert_eq!(attrs(&comments, "w:comment", "w:author"), ["Ann Lee", "Bo"]);
    assert_eq!(attrs(&comments, "w:comment", "w:initials"), ["AL", "B"]);
    assert_eq!(attrs(&comments, "w:comment", "w:date"), ["2026-05-04T18:30:00Z", "2026-05-04T18:31:00Z"], "w:date is the local time");
    assert_eq!(comments.matches("<w:annotationRef/>").count(), 2);
    let para_ids = attrs(&comments, "w:p", "w14:paraId");
    assert_eq!(para_ids.len(), 2);

    let ext = part(&written, "word/commentsExtended.xml").unwrap();
    assert_eq!(attrs(&ext, "w15:commentEx", "w15:paraId"), para_ids);
    assert_eq!(attrs(&ext, "w15:commentEx", "w15:paraIdParent"), ["", para_ids[0].as_str()], "the reply names its thread's comment");
    assert_eq!(attrs(&ext, "w15:commentEx", "w15:done"), ["0", "0"]);

    let ids = part(&written, "word/commentsIds.xml").expect("every comment has a durable id");
    assert_eq!(attrs(&ids, "w16cid:commentId", "w16cid:paraId"), para_ids);
    let durable = attrs(&ids, "w16cid:commentId", "w16cid:durableId");
    assert!(durable.iter().all(|d| d.len() == 8 && u32::from_str_radix(d, 16).is_ok_and(|v| v < 0x8000_0000)), "{durable:?}");
    assert_ne!(durable[0], durable[1]);
    let extensible = part(&written, "word/commentsExtensible.xml").expect("every comment has its UTC time");
    assert_eq!(attrs(&extensible, "w16cex:commentExtensible", "w16cex:durableId"), durable);
    assert_eq!(attrs(&extensible, "w16cex:commentExtensible", "w16cex:dateUtc"), ["2026-05-04T10:30:00Z", "2026-05-04T10:31:00Z"]);

    let people = part(&written, "word/people.xml").expect("the authors are the document's people");
    assert_eq!(attrs(&people, "w15:person", "w15:author"), ["Ann Lee", "Bo"]);
    assert_eq!(attrs(&people, "w15:presenceInfo", "w15:providerId"), ["None", "None"]);
    assert_eq!(attrs(&people, "w15:presenceInfo", "w15:userId"), ["Ann Lee", "Bo"]);

    let rels = part(&written, "word/_rels/document.xml.rels").unwrap();
    let types = part(&written, "[Content_Types].xml").unwrap();
    for (rel, ct) in [
        ("2006/relationships/comments", "comments+xml"),
        ("2011/relationships/commentsExtended", "commentsExtended+xml"),
        ("2016/09/relationships/commentsIds", "commentsIds+xml"),
        ("2018/08/relationships/commentsExtensible", "commentsExtensible+xml"),
        ("2011/relationships/people", "people+xml"),
    ] {
        assert!(rels.contains(rel), "{rel}: {rels}");
        assert!(types.contains(ct), "{ct}: {types}");
    }

    let again = kition_doc_docx::read(&written).unwrap();
    let (a, b) = (&again.comments[&0], &again.comments[&1]);
    assert_eq!((a.date.as_str(), a.date_utc.as_str()), ("2026-05-04T18:30:00Z", "2026-05-04T10:30:00Z"));
    assert_eq!((b.date_utc.as_str(), b.parent), ("2026-05-04T10:31:00Z", Some(0)));
    assert_eq!((a.durable_id.as_str(), b.durable_id.as_str()), (durable[0].as_str(), durable[1].as_str()));
}

#[test]
fn a_reread_keeps_outside_changes_to_the_people_part() {
    use kition_doc_docx::{PEOPLE_PART, read, reconcile_people, write};

    let mut before = thread_made_here();
    let mut first = before.clone();
    first.comments.remove(&1);
    let original = part(&write(&first).unwrap(), PEOPLE_PART).unwrap();
    before.passthrough.insert(PEOPLE_PART.into(), std::sync::Arc::new(original.into_bytes()));

    let saved = write(&before).unwrap();
    let mut again = read(&saved).unwrap();
    let mut outside = again.clone();
    assert!(reconcile_people(&before, &mut again));
    assert_eq!(again.passthrough[PEOPLE_PART], before.passthrough[PEOPLE_PART]);
    assert_eq!(part(&write(&again).unwrap(), PEOPLE_PART), part(&saved, PEOPLE_PART));

    let edited = part(&saved, PEOPLE_PART).unwrap().replace("providerId=\"None\"", "providerId=\"AD\"");
    outside.passthrough.insert(PEOPLE_PART.into(), std::sync::Arc::new(edited.clone().into_bytes()));
    assert!(!reconcile_people(&before, &mut outside));
    assert_eq!(outside.passthrough[PEOPLE_PART].as_slice(), edited.as_bytes());
}

#[test]
fn a_new_author_joins_the_people_the_file_lists() {
    let w15 = r#"xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#;
    let people = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w15:people {w15}><w15:person w15:author="Ann Lee"><w15:presenceInfo w15:providerId="AD" w15:userId="S::ann@example.com::1"/></w15:person></w15:people>"#
    );
    let mut d = thread_made_here();
    d.passthrough.insert("word/people.xml".into(), std::sync::Arc::new(people.clone().into_bytes()));
    let written = kition_doc_docx::write(&d).unwrap();
    let out = part(&written, "word/people.xml").unwrap();
    assert_eq!(attrs(&out, "w15:person", "w15:author"), ["Ann Lee", "Bo"], "a listed author is not listed twice");
    assert_eq!(attrs(&out, "w15:presenceInfo", "w15:providerId"), ["AD", "None"], "the file's person as it was");
    assert!(out.starts_with(people.trim_end_matches("</w15:people>")), "{out}");

    // Comments read from a file add no one: their authors are listed as the file lists them.
    let mut read = d.clone();
    for c in read.comments.values_mut() {
        c.in_people = false;
    }
    let out = part(&kition_doc_docx::write(&read).unwrap(), "word/people.xml").unwrap();
    assert_eq!(out, people);
}

/// The comment markers of `xml` in order: (`rs` start, `re` end, `ref` reference, comment id).
fn markers(xml: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<w:comment") {
        rest = &rest[at + 10..];
        let kind = if rest.starts_with("RangeStart ") {
            "rs"
        } else if rest.starts_with("RangeEnd ") {
            "re"
        } else if rest.starts_with("Reference ") {
            "ref"
        } else {
            continue;
        };
        let id = rest.split("w:id=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_string();
        out.push((kind, id));
    }
    out
}

#[test]
fn a_reply_has_its_own_range_where_its_thread_has() {
    let written = kition_doc_docx::write(&thread_made_here()).unwrap();
    let body = part(&written, "word/document.xml").unwrap();
    let m = |k: &'static str, id: &str| (k, id.to_string());
    assert_eq!(markers(&body), [m("rs", "0"), m("rs", "1"), m("re", "0"), m("ref", "0"), m("re", "1"), m("ref", "1")]);
    // Read back, the reply's range is its thread's: the document shows the thread's alone, and a
    // save writes the reply's beside it again.
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(anchors(&again, StoryRef::Body), [(0, true), (0, false)]);
    assert_eq!(again.comments[&1].parent, Some(0));
    let twice = part(&kition_doc_docx::write(&again).unwrap(), "word/document.xml").unwrap();
    assert_eq!(markers(&twice), markers(&body));
}

#[test]
fn a_reply_with_a_range_elsewhere_keeps_it() {
    let w15 = r#"xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#;
    let comments = format!(
        r#"<w:comments {W_NS}><w:comment w:id="0" w:author="Ann" w:initials="A"><w:p w14:paraId="00000011"><w:r><w:t>Root</w:t></w:r></w:p></w:comment><w:comment w:id="1" w:author="Bo" w:initials="B"><w:p w14:paraId="00000012"><w:r><w:t>Reply</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let ext = format!(
        r#"<w15:commentsEx {w15}><w15:commentEx w15:paraId="00000011" w15:done="0"/><w15:commentEx w15:paraId="00000012" w15:paraIdParent="00000011" w15:done="0"/></w15:commentsEx>"#
    );
    let body = r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Alpha </w:t></w:r><w:commentRangeStart w:id="1"/><w:r><w:t>beta</w:t></w:r><w:commentRangeEnd w:id="1"/><w:r><w:commentReference w:id="1"/></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2011/relationships/commentsExtended" Target="commentsExtended.xml"/></Relationships>"#;
    let bytes = zip(&[
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document(body)),
        ("word/_rels/document.xml.rels", rels.into()),
        ("word/comments.xml", comments),
        ("word/commentsExtended.xml", ext),
    ]);
    let d = kition_doc_docx::read(&bytes).unwrap();
    assert_eq!(d.comments[&1].parent, Some(0));
    assert_eq!(anchors(&d, StoryRef::Body), [(0, true), (1, true), (1, false), (0, false)], "the reply's own range");
    let m = |k: &'static str, id: &str| (k, id.to_string());
    let written = part(&kition_doc_docx::write(&d).unwrap(), "word/document.xml").unwrap();
    assert_eq!(markers(&written), [m("rs", "0"), m("rs", "1"), m("re", "1"), m("ref", "1"), m("re", "0"), m("ref", "0")]);
}

#[test]
fn a_comment_is_among_the_people_as_the_people_part_lists_its_author() {
    let w15 = r#"xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#;
    let people = format!(
        r#"<w15:people {w15}><w15:person w15:author="Ann"><w15:presenceInfo w15:providerId="None" w15:userId="Ann"/></w15:person><w15:person w15:author="Ben"><w15:presenceInfo w15:providerId="AD" w15:userId="S::ben@example.com::2"/></w15:person></w15:people>"#
    );
    let comments =
        format!(r#"<w:comments {W_NS}>{}{}{}</w:comments>"#, comment(0, "Ann", "One"), comment(1, "Ben", "Two"), comment(2, "Cy", "Three"));
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2011/relationships/people" Target="people.xml"/></Relationships>"#;
    let bytes = zip(&[
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document("<w:p><w:r><w:t>Text</w:t></w:r></w:p>")),
        ("word/_rels/document.xml.rels", rels.into()),
        ("word/comments.xml", comments),
        ("word/people.xml", people.clone()),
    ]);
    let d = kition_doc_docx::read(&bytes).unwrap();
    let among: Vec<bool> = d.comments.values().map(|c| c.in_people).collect();
    assert_eq!(among, [true, false, false], "listed without an account; with one; not listed");
    // Saved again, the people part is the file's: no one is added for comments read from it.
    assert_eq!(part(&kition_doc_docx::write(&d).unwrap(), "word/people.xml").as_deref(), Some(people.as_str()));
}

/// A package whose people part lists `people` (author, provider), with comments by `commenters`
/// and a tracked insertion by `reviser`.
fn with_people(people: &[(&str, &str)], commenters: &[&str], reviser: &str) -> Vec<u8> {
    let w15 = r#"xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#;
    let persons: String = people
        .iter()
        .map(|(author, provider)| {
            format!(r#"<w15:person w15:author="{author}"><w15:presenceInfo w15:providerId="{provider}" w15:userId="{author}"/></w15:person>"#)
        })
        .collect();
    let comments: String = commenters.iter().enumerate().map(|(i, author)| comment(i as u32, author, "Note")).collect();
    let body = format!(
        r#"<w:p><w:r><w:t>Text </w:t></w:r><w:ins w:id="90" w:author="{reviser}" w:date="2026-05-04T10:00:00Z"><w:r><w:t>added</w:t></w:r></w:ins></w:p>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/><Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2011/relationships/people" Target="people.xml"/></Relationships>"#;
    zip(&[
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document(&body)),
        ("word/_rels/document.xml.rels", rels.into()),
        ("word/comments.xml", format!(r#"<w:comments {W_NS}>{comments}</w:comments>"#)),
        ("word/people.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w15:people {w15}>{persons}</w15:people>"#)),
    ])
}

/// [MS-DOCX] 2.5.3.5: a `w15:person` names the author of at least one comment or revision. A save
/// leaves out a person the file listed who no longer writes anything (their last comment deleted),
/// and keeps those who write a comment or a tracked change.
#[test]
fn the_people_part_lists_only_authors_of_comments_or_revisions() {
    let bytes = with_people(&[("Ann", "None"), ("Gone", "None"), ("Rev", "AD"), ("Bo", "None")], &["Ann", "Bo"], "Rev");
    let mut d = kition_doc_docx::read(&bytes).unwrap();
    let out = part(&kition_doc_docx::write(&d).unwrap(), "word/people.xml").unwrap();
    assert_eq!(attrs(&out, "w15:person", "w15:author"), ["Ann", "Rev", "Bo"], "{out}");
    // Bo's only comment deleted: Bo is no longer among the people.
    let bo = d.comments.iter().find(|(_, c)| c.author == "Bo").map(|(id, _)| *id).unwrap();
    d.comments.remove(&bo);
    let out = part(&kition_doc_docx::write(&d).unwrap(), "word/people.xml").unwrap();
    assert_eq!(attrs(&out, "w15:person", "w15:author"), ["Ann", "Rev"], "{out}");
    // No one left: no people part.
    let bytes = with_people(&[("Gone", "None")], &["Ann"], "Ann");
    let d = kition_doc_docx::read(&bytes).unwrap();
    assert_eq!(part(&kition_doc_docx::write(&d).unwrap(), "word/people.xml"), None);
}

/// [MS-DOCX] 2.5.3.6: `w15:providerId` is `None`, `AD` or `Windows Live`. A person the file lists
/// with another provider is saved as a person without an account (`None`), the rest of it as it
/// was.
#[test]
fn a_person_with_an_unknown_presence_provider_is_saved_without_one() {
    let bytes = with_people(&[("Ann", "Other Service"), ("Ben", "AD"), ("Cy", "Windows Live")], &["Ann", "Ben", "Cy"], "Ann");
    let d = kition_doc_docx::read(&bytes).unwrap();
    let out = part(&kition_doc_docx::write(&d).unwrap(), "word/people.xml").unwrap();
    assert_eq!(attrs(&out, "w15:person", "w15:author"), ["Ann", "Ben", "Cy"], "{out}");
    assert_eq!(attrs(&out, "w15:presenceInfo", "w15:providerId"), ["None", "AD", "Windows Live"], "{out}");
    assert_eq!(attrs(&out, "w15:presenceInfo", "w15:userId"), ["Ann", "Ben", "Cy"], "{out}");
}

/// The custom XML parts of a package: (name, text).
fn custom_parts(bytes: &[u8]) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = zip.file_names().filter(|n| n.starts_with("customXml/item") && !n.contains("Props")).map(str::to_owned).collect();
    names
        .into_iter()
        .map(|n| {
            let mut text = String::new();
            zip.by_name(&n).unwrap().read_to_string(&mut text).unwrap();
            (n, text)
        })
        .collect()
}

/// Who a comment mentions and what a thread suggests have no place in OOXML: the text says
/// "@Name" and the comments part is standard; Kition's own custom XML part keeps them, by the
/// comment's paragraph id, with no document id and no user id (a mention by its name only). Read
/// back, they are the comments' again, a mention's name standing for the person; a mention the
/// text no longer says is dropped, and an entry no comment has is ignored.
#[test]
fn mentions_and_suggestions_ride_in_kitions_own_part() {
    let mut d = thread_made_here();
    let edit = |d: &mut Document, id: u32, text: &str| {
        let part = d.comments[&id].part;
        d.parts.get_mut(&part).unwrap().blocks = vec![kition_doc_doc::para_block(kition_doc_doc::Paragraph::with_text(text, Default::default()))];
    };
    edit(&mut d, 0, "Why beta, @Bo & <Cy>?");
    let mention = |person: &str, name: &str, start: u32| kition_doc_doc::Mention {
        person: person.into(),
        name: name.into(),
        start,
        length: name.encode_utf16().count() as u32 + 1,
    };
    d.comments.get_mut(&0).unwrap().mentions = vec![mention("user:bo", "Bo & <Cy>", 10)];
    d.comments.get_mut(&0).unwrap().suggest =
        Some(kition_doc_doc::Suggestion { text: "delta \"x\"\nnext".into(), quote: "beta".into(), outcome: String::new() });
    edit(&mut d, 1, "Because, @Ann Lee.");
    d.comments.get_mut(&1).unwrap().mentions = vec![mention("user:ann", "Ann Lee", 9)];

    let written = kition_doc_docx::write(&d).unwrap();
    let comments = part(&written, "word/comments.xml").unwrap();
    assert!(comments.contains("Why beta, @Bo &amp; &lt;Cy&gt;?"), "the text says the mention: {comments}");
    assert!(!comments.contains("mention"), "nothing of Kition's in the comments part: {comments}");
    let own = custom_parts(&written);
    assert_eq!(own.len(), 1, "{own:?}");
    assert!(own[0].1.contains("urn:kition:doc:1") && !own[0].1.contains("<docId>"), "{}", own[0].1);
    let types = part(&written, "[Content_Types].xml").unwrap();
    assert!(types.contains("customXmlProperties+xml"), "{types}");

    assert!(!own[0].1.contains("user:bo") && !own[0].1.contains("user:ann") && !own[0].1.contains("person="), "no user id: {}", own[0].1);

    // Read back, a mention's name stands for the person until the comments part gives the id back.
    let by_name = |mentions: &[kition_doc_doc::Mention]| -> Vec<kition_doc_doc::Mention> {
        mentions.iter().map(|m| kition_doc_doc::Mention { person: m.name.clone(), ..m.clone() }).collect()
    };
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(again.comments[&0].mentions, by_name(&d.comments[&0].mentions));
    assert_eq!(again.comments[&0].suggest, d.comments[&0].suggest);
    assert_eq!(again.comments[&1].mentions, by_name(&d.comments[&1].mentions));
    assert_eq!(again.comments[&1].suggest, None);
    // Saved again, one part of Kition's, not two.
    let twice = kition_doc_docx::write(&again).unwrap();
    assert_eq!(custom_parts(&twice).len(), 1);
    assert!(!custom_parts(&twice)[0].1.contains("<docId>"));

    // The text changed where Kition's part was not kept up (another program's edit): the mention
    // it no longer says is dropped.
    let mut edited = again.clone();
    edit(&mut edited, 1, "Because.");
    edited.comments.get_mut(&1).unwrap().para_id = again.comments[&1].para_id.clone();
    let mut kept = edited.clone();
    kept.comments.get_mut(&1).unwrap().mentions = d.comments[&1].mentions.clone();
    let reread = kition_doc_docx::read(&kition_doc_docx::write(&kept).unwrap()).unwrap();
    assert!(reread.comments[&1].mentions.is_empty(), "the text no longer says @Ann Lee");
    assert_eq!(reread.comments[&0].mentions, by_name(&d.comments[&0].mentions));
}
