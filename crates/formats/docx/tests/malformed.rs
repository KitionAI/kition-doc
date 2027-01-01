//! Hostile input: every case must return `Err` or a document, never panic.

use std::io::Write;

use kition_doc_docx::{DocxError, read, write};
use proptest::prelude::*;

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn doc_zip(document_xml: &[u8]) -> Vec<u8> {
    zip(&[("_rels/.rels", ROOT_RELS.as_bytes()), ("word/document.xml", document_xml)])
}

fn sample() -> Vec<u8> {
    let mut d = kition_doc_doc::Document::from_text("Hello world\nSecond paragraph with more text\nThird");
    let t = kition_doc_doc::Table::new(2, 2, 200.0);
    d.body.insert(1, std::sync::Arc::new(kition_doc_doc::Block::Table(t)));
    write(&d).unwrap()
}

#[test]
fn random_bytes_and_empty_input() {
    assert!(matches!(read(&[]), Err(DocxError::Zip(_))));
    assert!(read(b"PK\x03\x04garbage").is_err());
    assert!(read(&[0u8; 4096]).is_err());
    let noise: Vec<u8> = (0..10_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    assert!(read(&noise).is_err());
}

#[test]
fn truncated_zip_never_panics() {
    let good = sample();
    assert!(read(&good).is_ok());
    for cut in (0..good.len()).step_by(37) {
        let _ = read(&good[..cut]);
    }
    // Flipped bytes throughout.
    for i in (0..good.len()).step_by(53) {
        let mut b = good.clone();
        b[i] ^= 0xA5;
        let _ = read(&b);
    }
}

#[test]
fn missing_or_wrong_main_part() {
    let z = zip(&[("_rels/.rels", ROOT_RELS.as_bytes()), ("word/other.xml", b"<x/>")]);
    assert!(matches!(read(&z), Err(DocxError::MissingPart(_))));
    let z = doc_zip(b"<notword/>");
    assert!(matches!(read(&z), Err(DocxError::NotWord(_))));
    let z = doc_zip(b"<w:document xmlns:w=\"x\"><unclosed");
    let _ = read(&z);
    let z = doc_zip(b"\xff\xfe<\0w\0");
    assert!(read(&z).is_err());
    // No root rels at all: falls back to word/document.xml.
    let z = zip(&[("word/document.xml", format!("<w:document {W_NS}><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>").as_bytes())]);
    let d = read(&z).unwrap();
    assert_eq!(d.plain_text(kition_doc_doc::StoryRef::Body), "ok");
}

#[test]
fn field_result_limit_counts_text_and_objects() {
    let tabs = "<w:tab/>".repeat(99_999);
    let file = |extra: &str| {
        let xml = format!(
            r#"<w:document {W_NS}><w:body><w:p><w:fldSimple w:instr="DOCPROPERTY Title">
            <w:r>{tabs}<w:t>end</w:t>{extra}</w:r></w:fldSimple></w:p></w:body></w:document>"#
        );
        doc_zip(xml.as_bytes())
    };
    let doc = read(&file("")).unwrap();
    assert_eq!(doc.plain_text(kition_doc_doc::StoryRef::Body), format!("{}end", "\t".repeat(99_999)));
    for extra in ["<w:t>more</w:t>", "<w:pgNum/>"] {
        assert!(matches!(read(&file(extra)), Err(DocxError::Limit(why)) if why.contains("field result") && why.contains("100000")));
    }
}

#[test]
fn deep_nesting_is_rejected() {
    let mut x = format!("<w:document {W_NS}><w:body>");
    for _ in 0..5_000 {
        x.push_str("<w:sdt><w:sdtContent>");
    }
    x.push_str("</w:body></w:document>");
    assert!(matches!(read(&doc_zip(x.as_bytes())), Err(DocxError::Limit(_))));
    // Nested tables just under the XML depth limit build without blowing the stack.
    let mut y = format!("<w:document {W_NS}><w:body>");
    for _ in 0..60 {
        y.push_str("<w:tbl><w:tr><w:tc>");
    }
    y.push_str("<w:p><w:r><w:t>deep</w:t></w:r></w:p>");
    for _ in 0..60 {
        y.push_str("</w:tc></w:tr></w:tbl>");
    }
    y.push_str("</w:body></w:document>");
    let d = read(&doc_zip(y.as_bytes())).unwrap();
    fn all_text(bl: &kition_doc_doc::Blocks, out: &mut String) {
        for b in bl {
            match &**b {
                kition_doc_doc::Block::Para(p) => out.push_str(&p.plain_text()),
                kition_doc_doc::Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| all_text(&c.blocks, out)),
            }
        }
    }
    let mut s = String::new();
    all_text(&d.body, &mut s);
    assert!(s.contains("deep"), "{s}");
    write(&d).unwrap();
}

#[test]
fn broken_secondary_parts_are_ignored() {
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="a" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="b" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="c" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/></Relationships>"#;
    let doc = format!("<w:document {W_NS}><w:body><w:p><w:r><w:t>body</w:t></w:r></w:p></w:body></w:document>");
    let z = zip(&[
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/styles.xml", b"\xff\xfe"),
        ("word/numbering.xml", b"<w:numbering><w:num w:numId=\"1\"><w:abstractNumId w:val=\"999\"/></w:num></w:numbering>"),
        ("word/comments.xml", b"<<<"),
    ]);
    let d = read(&z).unwrap();
    assert_eq!(d.plain_text(kition_doc_doc::StoryRef::Body), "body");
    // The unresolvable list still writes.
    write(&d).unwrap();
}

#[test]
fn many_fields_and_huge_attribute_values() {
    let mut x = format!("<w:document {W_NS}><w:body><w:p>");
    for _ in 0..200 {
        x.push_str(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#);
    }
    x.push_str(&format!(r#"<w:r><w:rPr><w:rFonts w:ascii="{}"/></w:rPr><w:t>x</w:t></w:r>"#, "F".repeat(100_000)));
    x.push_str("</w:p><w:p><w:r><w:t>later</w:t></w:r></w:p></w:body></w:document>");
    let d = read(&doc_zip(x.as_bytes())).unwrap();
    assert!(d.plain_text(kition_doc_doc::StoryRef::Body).contains("later"));
}

/// A small valid document.xml to mutate.
fn base_xml() -> String {
    format!(
        r#"<w:document {W_NS}><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="24"/></w:rPr><w:t>Hi</w:t></w:r><w:hyperlink w:anchor="x"><w:r><w:t>link</w:t></w:r></w:hyperlink><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:bookmarkStart w:id="0" w:name="x"/><w:bookmarkEnd w:id="0"/></w:p><w:tbl><w:tblPr><w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid><w:gridCol w:w="100"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:cols w:num="2"/></w:sectPr></w:body></w:document>"#
    )
}

const SNIPPETS: &[&str] = &[
    "<w:p>",
    "</w:p>",
    "<w:tbl>",
    "<w:tr>",
    "<w:tc>",
    "</w:tc>",
    r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>ADDIN ZOTERO_ITEM {}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
    r#"<w:br w:type="page"/>"#,
    r#"<w:sz w:val="-99999999999"/>"#,
    r#"<w:gridSpan w:val="0"/>"#,
    "&amp;",
    "&#0;",
    "&#xFFFF;",
    "<![CDATA[x]]>",
    "\u{FFFC}",
    r#"<w:footnoteReference w:id="1"/>"#,
    r#"<w:drawing><wp:inline/></w:drawing>"#,
    r#"<mc:AlternateContent><mc:Choice/></mc:AlternateContent>"#,
    "<w:sectPr/>",
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    #[test]
    fn mutated_document_xml_never_panics(ops in proptest::collection::vec((0u8..4, any::<prop::sample::Index>(), any::<u8>(), 0usize..SNIPPETS.len()), 0..12)) {
        let mut x = base_xml().into_bytes();
        for (k, idx, byte, snip) in ops {
            let at = idx.index(x.len() + 1);
            match k {
                0 => { if at < x.len() { x[at] = byte; } }
                1 => { x.truncate(at); }
                2 => { let s = SNIPPETS[snip].as_bytes(); let at = at.min(x.len()); x.splice(at..at, s.iter().copied()); }
                _ => { if at < x.len() { x.remove(at); } }
            }
        }
        if let Ok(d) = read(&doc_zip(&x)) {
            // Whatever we managed to read must write back and read again.
            let out = write(&d).unwrap();
            read(&out).unwrap();
        }
    }

    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = read(&bytes);
        let mut z = b"PK\x03\x04".to_vec();
        z.extend(&bytes);
        let _ = read(&z);
    }
}

/// `most` fields one in the other, each with its result, in a paragraph.
fn nested_fields(most: usize) -> String {
    let char = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let begin = format!(r#"{}<w:r><w:instrText>QUOTE </w:instrText></w:r>{}"#, char("begin"), char("separate"));
    format!("<w:p>{}<w:r><w:t>innermost</w:t></w:r>{}</w:p>", begin.repeat(most), char("end").repeat(most))
}

/// The reader says how many fields and tables it finds nested deeper than a document keeps.
#[test]
fn what_is_nested_too_deep_is_counted() {
    let of = |body: &str| {
        let xml = format!("<w:document {W_NS}><w:body>{body}</w:body></w:document>");
        let (doc, unread, names) = kition_doc_docx::read_named(&doc_zip(xml.as_bytes())).unwrap();
        assert!(unread.is_empty(), "{unread:?}");
        (doc, names.flattened())
    };
    let tables =
        |n: usize| format!("{}<w:p><w:r><w:t>innermost</w:t></w:r></w:p>{}", "<w:tbl><w:tr><w:tc>".repeat(n), "</w:tc></w:tr></w:tbl>".repeat(n));
    let count = |fields, tables| kition_doc_docx::Flattened { fields, tables };
    // As deep as it is kept: nothing to say.
    let (doc, said) = of(&nested_fields(kition_doc_docx::MAX_FIELD_DEPTH));
    assert_eq!(said, count(0, 0));
    assert!(doc.plain_text(kition_doc_doc::StoryRef::Body).contains("innermost"));
    assert_eq!(of(&tables(kition_doc_doc::MAX_TABLE_DEPTH)).1, count(0, 0));
    // Deeper: how many were not kept apart.
    let (doc, said) = of(&(nested_fields(kition_doc_docx::MAX_FIELD_DEPTH + 3) + &nested_fields(2)));
    assert_eq!(said, count(3, 0));
    assert!(doc.plain_text(kition_doc_doc::StoryRef::Body).contains("innermost"));
    assert_eq!(of(&tables(kition_doc_doc::MAX_TABLE_DEPTH + 1)).1, count(0, 1));
    let (doc, said) = of(&tables(kition_doc_doc::MAX_TABLE_DEPTH + 2));
    assert_eq!(said, count(0, 2), "a table inside one that is not kept apart is not either");
    assert!(doc.plain_text(kition_doc_doc::StoryRef::Body).contains("innermost"));
    // A control around a table takes a quarter of a level: with one around each, 19 tables are kept.
    let controlled = |n: usize| {
        let (open, close) = ("<w:sdt><w:sdtContent><w:tbl><w:tr><w:tc>".repeat(n), "</w:tc></w:tr></w:tbl></w:sdtContent></w:sdt>".repeat(n));
        format!("{open}<w:p><w:r><w:t>innermost</w:t></w:r></w:p>{close}")
    };
    let kept = |doc: &kition_doc_doc::Document| {
        let (mut depth, mut blocks) = (0, doc.body.clone());
        while let Some(kition_doc_doc::Block::Table(t)) = blocks.first().map(|b| (**b).clone()) {
            depth += 1;
            blocks = t.rows[0].cells[0].blocks.clone();
        }
        depth
    };
    let (doc, said) = of(&controlled(19));
    assert_eq!((said, kept(&doc)), (count(0, 0), 19));
    let (doc, said) = of(&controlled(21));
    assert_eq!((said, kept(&doc)), (count(0, 2), 19));
    assert!(doc.plain_text(kition_doc_doc::StoryRef::Body).contains("innermost"));
    // The text of every cell of a table read as text is there, of one merged into the cell before it too.
    let cell = |merge: &str, text: &str| format!("<w:tc><w:tcPr>{merge}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>");
    let merged = cell(r#"<w:hMerge w:val="restart"/>"#, "甲") + &cell("<w:hMerge/>", "乙");
    let (open, close) = ("<w:sdt><w:sdtContent><w:tbl><w:tr>", "</w:tr></w:tbl></w:sdtContent></w:sdt>");
    let around = (format!("{open}<w:tc>").repeat(19), format!("<w:p/></w:tc>{close}").repeat(19));
    let (doc, said) = of(&format!("{}{open}{merged}{close}{}", around.0, around.1));
    assert_eq!((said, kept(&doc)), (count(0, 1), 19));
    let text = doc.plain_text(kition_doc_doc::StoryRef::Body);
    assert!(text.contains('甲') && text.contains('乙'), "{text}");
}

/// `bytes` read on the stack a program's thread has: 1 MB in a browser.
fn on_a_small_stack(bytes: Vec<u8>) -> kition_doc_doc::Document {
    let read = move || read(&bytes).expect("read");
    std::thread::Builder::new().stack_size(1 << 20).spawn(read).expect("a thread").join().expect("the file is read")
}

/// Elements around text, one inside another as deep as a file may have them, take little of the stack:
/// around the text of a paragraph, around paragraphs, and in a run, in the body and in the innermost table.
#[test]
fn elements_as_deep_as_they_are_read_are_read_on_a_small_stack() {
    const MC: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
    // The document, its body, the paragraph, the run and its text are elements too.
    let room = 256 - 5;
    let run = "<w:r><w:t>Innermost</w:t></w:r>";
    let paragraph = format!("<w:p>{run}</w:p>");
    // What opens and closes one of them, how many elements that is, and what they are around.
    let around_text = [
        (r#"<w:ins w:id="1" w:author="A">"#, "</w:ins>", 1),
        (r#"<w:del w:id="1" w:author="A">"#, "</w:del>", 1),
        (r#"<w:smartTag w:uri="u" w:element="e">"#, "</w:smartTag>", 1),
        (r#"<w:customXml w:uri="u" w:element="e">"#, "</w:customXml>", 1),
        (r#"<w:hyperlink w:anchor="a" w:tooltip="t">"#, "</w:hyperlink>", 1),
        (r#"<w:fldSimple w:instr="QUOTE a">"#, "</w:fldSimple>", 1),
        ("<w:sdt><w:sdtPr/><w:sdtContent>", "</w:sdtContent></w:sdt>", 2),
        (r#"<mc:AlternateContent><mc:Choice Requires="w14">"#, "</mc:Choice></mc:AlternateContent>", 2),
        ("<w:r><w:ruby><w:rt/><w:rubyBase>", "</w:rubyBase></w:ruby></w:r>", 3),
        ("<w:r><w:rPr><w:b/></w:rPr><w:ruby><w:rt/><w:rubyBase>", "</w:rubyBase></w:ruby></w:r>", 3),
    ];
    let around_paragraphs = [
        (r#"<w:ins w:id="1" w:author="A">"#, "</w:ins>", 1),
        (r#"<w:smartTag w:uri="u" w:element="e">"#, "</w:smartTag>", 1),
        (r#"<w:customXml w:uri="u" w:element="e">"#, "</w:customXml>", 1),
        ("<w:sdt><w:sdtPr/><w:sdtContent>", "</w:sdtContent></w:sdt>", 2),
        (r#"<mc:AlternateContent><mc:Choice Requires="w14">"#, "</mc:Choice></mc:AlternateContent>", 2),
    ];
    let in_a_run = (r#"<mc:AlternateContent><mc:Choice Requires="w14">"#, "</mc:Choice></mc:AlternateContent>", 2);
    // In as many tables as are kept, three elements each, there is room for so many fewer.
    let tables = kition_doc_doc::MAX_TABLE_DEPTH;
    let in_tables = |inner: String| format!("{}{inner}{}", "<w:tbl><w:tr><w:tc>".repeat(tables), "</w:tc></w:tr></w:tbl>".repeat(tables));
    let nested = |(open, close, elements): (&str, &str, usize), inner: &str, room: usize| {
        let times = room / elements;
        format!("{}{inner}{}", open.repeat(times), close.repeat(times))
    };
    let of = |room: usize| {
        let mut bodies: Vec<String> = around_text.iter().map(|one| format!("<w:p>{}</w:p>", nested(*one, run, room))).collect();
        bodies.extend(around_paragraphs.iter().map(|one| nested(*one, &paragraph, room)));
        bodies.push(format!("<w:p><w:r>{}</w:r></w:p>", nested(in_a_run, "<w:t>Innermost</w:t>", room)));
        bodies
    };
    let mut bodies = of(room);
    bodies.extend(of(room - 3 * tables).into_iter().map(in_tables));
    for body in bodies {
        let xml = format!("<w:document {W_NS} {MC}><w:body>{body}</w:body></w:document>");
        let doc = on_a_small_stack(doc_zip(xml.as_bytes()));
        let said = doc.plain_text(kition_doc_doc::StoryRef::Body);
        // A field in a field's result is part of that result, which stands for it.
        assert!(said.contains("Innermost"), "{said:?}: {}", &body[..80]);
    }
}

/// Headers whose sections name one another are read one after another, each once.
#[test]
fn headers_that_name_each_other_are_read_on_a_small_stack() {
    const HEADERS: usize = 300;
    let sect = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    // Each names the next one, and the last the first.
    let rels = |to: usize| {
        let to = to % HEADERS;
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header{to}.xml"/></Relationships>"#
        )
    };
    let mut parts = vec![
        ("_rels/.rels".to_string(), ROOT_RELS.to_string()),
        ("word/document.xml".into(), format!("<w:document {W_NS}><w:body><w:p/>{sect}</w:body></w:document>")),
        ("word/_rels/document.xml.rels".into(), rels(0)),
    ];
    for i in 0..HEADERS {
        let text = format!("<w:p><w:pPr>{sect}</w:pPr><w:r><w:t>Header {i}</w:t></w:r></w:p>");
        parts.push((format!("word/header{i}.xml"), format!("<w:hdr {W_NS}>{text}</w:hdr>")));
        parts.push((format!("word/_rels/header{i}.xml.rels"), rels(i + 1)));
    }
    let entries: Vec<(&str, &[u8])> = parts.iter().map(|(name, xml)| (name.as_str(), xml.as_bytes())).collect();
    let doc = on_a_small_stack(zip(&entries));
    let headers: Vec<String> = doc
        .parts
        .iter()
        .filter(|(_, part)| part.kind == kition_doc_doc::PartKind::Header)
        .map(|(id, _)| doc.plain_text(kition_doc_doc::StoryRef::Part(*id)))
        .collect();
    let every: Vec<String> = (0..HEADERS).map(|i| format!("Header {i}")).collect();
    assert_eq!(headers, every);
    let first = doc.last_section.headers.default.expect("the document's header");
    assert_eq!(doc.plain_text(kition_doc_doc::StoryRef::Part(first)), "Header 0");
}
