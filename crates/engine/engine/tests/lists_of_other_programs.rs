//! The lists another office program made from fields (a bibliography, an index, a table of figures): no
//! command changes them or the words beside them but the page numbers that are fields, and the answer names
//! them. Kition's own are written anew, also in a file that was saved and opened again; a bibliography that a
//! person changed by hand only when asked (`regressions/issue-lists-of-other-programs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Read, Write};
use std::sync::Arc;

use kition_doc_doc::{Block, InlineObject};
use kition_doc_engine::Session;
use serde_json::{Value, json};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const B: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

/// The start of a field up to its result.
fn begin(code: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#
    )
}

const END: &str = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;

fn field(code: &str, result: &str) -> String {
    format!("{}{}{END}", begin(code), text(result))
}

fn para(style: &str, inside: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr>{inside}</w:p>"#)
}

/// What a file is made of beside its text.
struct Made<'a> {
    /// The citation style its list of sources names.
    style: &'a str,
    /// What its two citations show.
    shown: [&'a str; 2],
}

const APA: Made<'_> =
    Made { style: r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA""#, shown: ["(Rivera, 2019)", "(Chen, 2021)"] };
const IEEE: Made<'_> = Made { style: r#"SelectedStyle="\IEEE2006OfficeOnline.xsl" StyleName="IEEE""#, shown: ["[2]", "[1, p. 4]"] };

/// The text before the lists: a heading, two citations, marked entries and a caption.
fn words(made: &Made<'_>) -> String {
    [
        para("Heading1", &text("Ports")),
        para("Normal", &[text("Ports grow "), field("CITATION Riv19 \\l 1033", made.shown[0]), field("XE \"quays\"", "")].concat()),
        para("Normal", &[text("and shrink "), field("CITATION Che21 \\l 1033", made.shown[1]), field("XE \"Tides:low\"", "")].concat()),
        para(
            "Caption",
            &[
                r#"<w:bookmarkStart w:id="1" w:name="_Toc1"/>"#,
                &text("Figure "),
                &field("SEQ Figure \\* ARABIC", "1"),
                &text(": A quay"),
                r#"<w:bookmarkEnd w:id="1"/>"#,
            ]
            .concat(),
        ),
    ]
    .concat()
}

/// A bibliography whose entries have what Kition does not write: a city, an edition, words in italics.
fn bibliography() -> String {
    let italic = |words: &str| format!(r#"<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{words}</w:t></w:r>"#);
    [
        para(
            "Bibliography",
            &[begin("BIBLIOGRAPHY"), text("Chen, M. (2021). "), italic("Shared Spaces"), text(" (2nd ed.). Portland: Harbor Books.")].concat(),
        ),
        para("Bibliography", &[text("Rivera, A. (2019). "), italic("Harbors"), text(". Portland: Harbor Books.")].concat()),
        format!("<w:p>{END}</w:p>"),
    ]
    .concat()
}

/// An index in its own order, with an entry below another one.
fn index() -> String {
    [
        para("IndexHeading", &[begin("INDEX \\h \"A\" \\c \"2\" \\z \"1033\""), text("Q")].concat()),
        para("Index1", &text("quays, 7")),
        para("IndexHeading", &text("T")),
        para("Index1", &text("Tides")),
        para("Index2", &text("low, 8")),
        para("Index1", &text("Zones, 9")),
        format!("<w:p>{END}</w:p>"),
    ]
    .concat()
}

/// A table of figures; the page number of an entry is a field of its own.
fn figures() -> String {
    let entry = |begin: String, name: &str| {
        para("TableofFigures", &[begin, text(name), "<w:r><w:tab/></w:r>".into(), field("PAGEREF _Toc1 \\h", "7")].concat())
    };
    [entry(begin("TOC \\h \\z \\c \"Figure\""), "Figure 1: A quay"), entry(String::new(), "Figure 2: A crane"), format!("<w:p>{END}</w:p>")].concat()
}

/// The lists another program made, by their words in an answer.
fn theirs() -> [(&'static str, String); 3] {
    [("bibliography", bibliography()), ("index", index()), ("tableOfFigures", figures())]
}

fn file(made: &Made<'_>, body: &str) -> Vec<u8> {
    let style = |id: &str, name: &str| format!(r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/></w:style>"#);
    let styles: String = [
        ("Heading1", "heading 1"),
        ("Caption", "caption"),
        ("TableofFigures", "table of figures"),
        ("Bibliography", "Bibliography"),
        ("IndexHeading", "index heading"),
        ("Index1", "index 1"),
        ("Index2", "index 2"),
    ]
    .map(|(id, name)| style(id, name))
    .concat()
    .replacen(r#"<w:name w:val="heading 1"/>"#, r#"<w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr>"#, 1);
    let source = |tag: &str, last: &str, first: &str, title: &str, year: &str| {
        format!(
            r#"<b:Source><b:Tag>{tag}</b:Tag><b:SourceType>Book</b:SourceType><b:Author><b:Author><b:NameList><b:Person><b:Last>{last}</b:Last><b:First>{first}</b:First></b:Person></b:NameList></b:Author></b:Author><b:Title>{title}</b:Title><b:Year>{year}</b:Year><b:City>Portland</b:City><b:Publisher>Harbor Books</b:Publisher></b:Source>"#
        )
    };
    let sources = [source("Riv19", "Rivera", "Alex", "Harbors", "2019"), source("Che21", "Chen", "Mei", "Shared Spaces", "2021")].concat();
    let kind = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="{kind}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{kind}.styles+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ),
        ("word/document.xml", format!("<w:document {W}><w:body>{body}</w:body></w:document>")),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{OFFICE}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{OFFICE}/customXml" Target="../customXml/item1.xml"/></Relationships>"#
            ),
        ),
        ("word/styles.xml", format!("<w:styles {W}>{styles}</w:styles>")),
        ("customXml/item1.xml", format!(r#"<b:Sources {} xmlns:b="{B}" xmlns="{B}">{sources}</b:Sources>"#, made.style)),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The whole file: the words and every list.
fn whole(made: &Made<'_>) -> Session {
    open(made, &[words(made), bibliography(), index(), figures()].concat())
}

fn open(made: &Made<'_>, body: &str) -> Session {
    Session::new(kition_doc_docx::read(&file(made, body)).unwrap())
}

/// The document saved as a file and opened again.
fn reopened(s: &Session) -> Session {
    Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap())
}

fn lines(s: &Session) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()
}

/// `lines` without the page numbers that end them.
fn unpaged(lines: &[String]) -> Vec<&str> {
    lines.iter().map(|line| line.rsplit_once('\t').filter(|(_, page)| page.parse::<u32>().is_ok()).map_or(line.as_str(), |(text, _)| text)).collect()
}

/// The results of the fields in `block` that show a page number.
fn pages<'a>(block: &'a mut Block) -> Vec<&'a mut String> {
    let Block::Para(p) = block else { return Vec::new() };
    let field = |object: &'a mut InlineObject| match object {
        InlineObject::Field { instr, result, .. } if instr.trim_start().starts_with("PAGEREF") => Some(result),
        _ => None,
    };
    p.objects.iter_mut().filter_map(field).collect()
}

/// `block` with no page number in such a field.
fn without_pages(block: &Block) -> Block {
    let mut block = block.clone();
    pages(&mut block).into_iter().for_each(String::clear);
    block
}

/// The paragraphs in the style `id`, as they read.
fn styled(s: &Session, id: &str) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.props.style.as_deref() == Some(id)).map(|p| p.plain_text()).collect()
}

/// The list's source as the window sends it back: all it has, and what `change` says.
fn sent_back(s: &mut Session, tag: &str, change: Value) -> Value {
    let list = run(s, "citation.sources", json!({}));
    let mut source = list.as_array().unwrap().iter().find(|source| source["tag"] == tag).unwrap().clone();
    source.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    json!({ "add": source })
}

/// What the answer says it left, wherever it says so.
fn left(answer: &Value) -> Vec<&str> {
    let said = answer.get("left").or_else(|| answer.as_array()?.iter().find_map(|source| source.get("left")));
    said.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// A source opened and closed with OK is the source it was: the document is as it was, with no undo step.
#[test]
fn a_source_sent_back_as_it_was_changes_nothing() {
    let mut s = whole(&APA);
    let (before, rev, steps) = (lines(&s), s.rev(), s.undo_step());
    let same = sent_back(&mut s, "Riv19", json!({}));
    let list = run(&mut s, "citation.sources", same);
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(lines(&s), before);
    assert_eq!((s.rev(), s.undo_step()), (rev, steps));
}

/// What a person does that writes citations or lists.
fn steps() -> Vec<(&'static str, Value)> {
    vec![
        ("citation.sources", json!({"title": "Harbors and Ports", "year": "2020"})),
        ("citation.style", json!({"style": "chicago"})),
        ("field.updateAll", json!({})),
        ("index.update", json!({})),
        ("tableOfFigures.update", json!({})),
        ("bibliography.insert", json!({})),
        ("index.insert", json!({})),
        ("tableOfFigures.insert", json!({})),
        ("field.insert", json!({"code": "INDEX"})),
    ]
}

/// Runs one of [`steps`]; a source is changed as its window does.
fn step(s: &mut Session, id: &str, params: &Value) -> Value {
    let params = if id == "citation.sources" { sent_back(s, "Riv19", params.clone()) } else { params.clone() };
    run(s, id, params)
}

/// Whether every block of `before` is in the text still, the very same and in the same order.
fn untouched(s: &Session, before: &[Arc<Block>]) -> bool {
    let mut now = s.doc.body.iter();
    before.iter().all(|was| now.any(|is| Arc::ptr_eq(was, is)))
}

/// The same but for the page numbers that are fields, which a run that updates the fields writes again.
fn untouched_but_pages(s: &Session, before: &[Arc<Block>]) -> bool {
    let mut now = s.doc.body.iter();
    before.iter().all(|was| now.any(|is| without_pages(was) == without_pages(is)))
}

/// A changed source is changed in its citations, and nowhere else: each other paragraph is the very same.
#[test]
fn a_changed_source_changes_its_citations_alone() {
    let mut s = whole(&APA);
    let before = s.doc.body.clone();
    let list = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports", "year": "2020"}));
    assert_eq!(left(&list), ["bibliography"]);
    assert_eq!((&list[0]["title"], &list[1]["left"]), (&json!("Harbors and Ports"), &Value::Null), "it is said of the source that changed");
    assert_eq!(s.doc.body.len(), before.len());
    for (was, is) in before.iter().zip(&s.doc.body) {
        let (was_text, text) = (was.as_para().unwrap().plain_text(), is.as_para().unwrap().plain_text());
        if was_text.starts_with("Ports grow") {
            assert_eq!(text, was_text.replace("(Rivera, 2019)", "(Rivera, 2020)"));
        } else {
            assert!(Arc::ptr_eq(was, is), "{was_text} -> {text}");
        }
    }
}

/// The numbers of a numbered style lead to the entries of a list that stays: no source's new title, no
/// update and no choice of the style it has gives a citation another one.
#[test]
fn numbers_lead_to_the_list_that_stays() {
    let numbers =
        |s: &Session| lines(s)[1..3].iter().map(|line| line.chars().filter(|c| c.is_ascii_digit()).take(1).collect()).collect::<Vec<String>>();
    for (id, params) in
        [("citation.sources", json!({"title": "Harbors and Ports"})), ("field.updateAll", json!({})), ("citation.style", json!({"style": "ieee"}))]
    {
        let mut s = whole(&IEEE);
        step(&mut s, id, &params);
        assert_eq!(numbers(&s), ["2", "1"], "{id}");
    }
}

/// No command changes a list another program made: not a letter, not its looks, not its order. Only the page
/// numbers that are fields follow where the fields are updated. The answer names those it is about and says
/// what a person can do.
#[test]
fn a_list_of_another_program_is_never_changed() {
    for (id, params) in steps() {
        let mut s = whole(&APA);
        let before = s.doc.body[4..].to_vec();
        let entries: Vec<String> = lines(&s)[4..].to_vec();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 5}}));
        for again in [false, true] {
            let answer = step(&mut s, id, &params);
            let named: &[&str] = match id {
                // The source is as it was then.
                "citation.sources" if again => &[],
                "citation.sources" | "citation.style" | "bibliography.insert" => &["bibliography"],
                "index.insert" | "field.insert" => &["index"],
                "tableOfFigures.insert" => &["tableOfFigures"],
                "field.updateAll" => &["bibliography", "index", "tableOfFiguresEntries"],
                _ => &["bibliography", "index", "tableOfFigures"],
            };
            assert_eq!(left(&answer), named, "{id}");
            let text = lines(&s);
            if id.starts_with("field.") {
                assert!(untouched_but_pages(&s, &before), "{id}: {text:#?}");
                assert!(unpaged(&text).ends_with(&unpaged(&entries)), "{id}: nothing among them: {text:#?}");
            } else {
                assert!(untouched(&s, &before), "{id}: {text:#?}");
                assert!(text.ends_with(&entries), "{id}: nothing among them: {text:#?}");
            }
        }
        let note = run(&mut s, "field.updateAll", json!({}))["note"].as_str().unwrap().to_string();
        assert!(note.contains("delete it and insert a new one"), "{note}");
        // Nor does saving it.
        let text = lines(&reopened(&s));
        assert!(unpaged(&text).ends_with(&unpaged(&entries)), "{id}: {text:#?}");
    }
}

/// Update Fields writes the page numbers again that are fields in another program's table of figures, as it does
/// any other such field, and nothing else of the list: with them as they were, each paragraph is the one it
/// was, also in the saved file. The answer says so; of a list whose page numbers are words it does not.
#[test]
fn page_numbers_in_a_table_of_figures_of_another_program_follow() {
    let mut s = whole(&APA);
    let before = s.doc.body[4..].to_vec();
    let tail = |s: &Session| {
        let xml = document(&kition_doc_docx::write(&s.doc).unwrap());
        xml[xml.find("BIBLIOGRAPHY").unwrap()..].to_string()
    };
    let saved = tail(&s);
    for page in ["1", "2", "3"] {
        if page != "1" {
            run(&mut s, "caret.docStart", json!({}));
            run(&mut s, "page.insertBreak", json!({}));
        }
        let answer = run(&mut s, "field.updateAll", json!({}));
        assert_eq!(left(&answer), ["bibliography", "index", "tableOfFiguresEntries"]);
        assert!(answer["note"].as_str().unwrap().contains("Only the page numbers of the table of figures were updated"), "{answer}");
        let now = s.doc.body[s.doc.body.len() - before.len()..].to_vec();
        for (was, is) in before.iter().zip(now) {
            let mut is = Block::clone(&is);
            for number in pages(&mut is) {
                assert_eq!(number, page);
                *number = "7".into();
            }
            assert_eq!(**was, is);
        }
        assert_eq!(tail(&s), saved.replace(">7</w:t>", &format!(">{page}</w:t>")));
    }
    let mut s = open(&APA, &(words(&APA) + &figures().replace(&field("PAGEREF _Toc1 \\h", "7"), &text("7"))));
    let before = s.doc.body[4..].to_vec();
    let answer = run(&mut s, "field.updateAll", json!({}));
    assert_eq!(left(&answer), ["tableOfFigures"]);
    assert!(untouched(&s, &before) && !answer["note"].as_str().unwrap().contains("Only"), "{answer}");
}

/// Wherever a file has such a list, and whatever its field shows, it stays, and the answer says so: in one
/// paragraph, in a table, under a heading, without the field's end, or with its entries after an empty
/// field, as a file has them that was opened and saved.
#[test]
fn a_list_of_another_program_is_known_in_every_shape() {
    let entry = "Chen, M. (2021). Shared Spaces. Portland: Harbor Books.";
    let second = para("Bibliography", &text("Rivera, A. (2019). Harbors. Portland: Harbor Books."));
    let cells = |inside: &str| format!("<w:tbl><w:tr><w:tc><w:p>{}</w:p></w:tc><w:tc><w:p>{inside}</w:p></w:tc></w:tr></w:tbl>", text("[1]"));
    let own = format!(
        r#"<w:r><w:rPr><w:rStyle w:val="ListField"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r>{}"#,
        begin("BIBLIOGRAPHY").split_once("</w:r>").unwrap().1
    );
    let shapes = [
        para("Bibliography", &field("BIBLIOGRAPHY", entry)),
        [para("Bibliography", &begin("BIBLIOGRAPHY")), cells(&text(entry)), format!("<w:p>{END}</w:p>")].concat(),
        cells(&field("BIBLIOGRAPHY", entry)),
        [para("Heading1", &[text("References"), begin("BIBLIOGRAPHY"), text(entry)].concat()), second.clone(), format!("<w:p>{END}</w:p>")].concat(),
        [para("Bibliography", &(begin("BIBLIOGRAPHY") + &text(entry))), second.clone()].concat(),
        [para("Bibliography", &(field("BIBLIOGRAPHY", "") + &text(entry))), second.clone()].concat(),
        [para("Heading1", &(text("References") + &field("BIBLIOGRAPHY", ""))), para("Bibliography", &text(entry)), second.clone()].concat(),
        // A person's own style that has the name of Kition's.
        [para("Heading1", &(text("References") + &field("BIBLIOGRAPHY", ""))), para("ListEntry", &text(entry))].concat(),
        // Kition's own field, which another program filled.
        [para("Heading1", &(text("References") + &own)), para("Bibliography", &text(entry)), second.clone(), format!("<w:p>{END}</w:p>")].concat(),
        para("Heading1", &[&text("References"), &own, &text(entry), END].concat()),
    ];
    for (n, shape) in shapes.iter().enumerate() {
        let mut s = open(&APA, &[words(&APA), shape.clone(), para("Normal", &text("After."))].concat());
        for again in [false, true] {
            if again {
                s = reopened(&s);
            }
            let before = s.doc.body[4..].to_vec();
            for (id, params) in [
                ("citation.sources", json!({"title": format!("Harbors {again}")})),
                ("citation.style", json!({"style": "mla"})),
                ("field.updateAll", json!({})),
            ] {
                let answer = step(&mut s, id, &params);
                assert_eq!(left(&answer), ["bibliography"], "{n}: {id}");
                assert!(untouched(&s, &before) && s.doc.body.len() == before.len() + 4, "{n}: {id}: {:#?}", lines(&s));
            }
        }
    }
}

/// What a person writes in the empty line after such a list, where its field ends in the file, and in a
/// new line after its last entry is theirs: no command takes it, and it is in the file that is saved.
#[test]
fn words_written_after_a_list_stay() {
    for (word, list) in theirs() {
        for (id, params) in steps() {
            let mut s = open(&APA, &(words(&APA) + &list));
            let last = s.doc.body.len() - 1;
            run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [last], "off": 0}}));
            run(&mut s, "text.insert", json!({"text": "Written after the list."}));
            run(&mut s, "text.newParagraph", json!({}));
            run(&mut s, "text.insert", json!({"text": "And a second line."}));
            let end = s.doc.body[last - 1].as_para().unwrap().text.chars().count();
            run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [last - 1], "off": end}}));
            run(&mut s, "text.newParagraph", json!({}));
            run(&mut s, "text.insert", json!({"text": "Under the last entry."}));
            let before = lines(&s)[4..].to_vec();
            run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 5}}));
            step(&mut s, id, &params);
            for s in [&s, &reopened(&s)] {
                let text = lines(s);
                assert!(unpaged(&text).ends_with(&unpaged(&before)), "{word}: {id}: {text:#?}");
            }
        }
    }
}

/// What the answer says to do works: the list deleted, a new one is Kition's and follows.
#[test]
fn a_new_list_takes_the_place_of_a_deleted_one() {
    for ((word, list), id) in theirs().into_iter().zip(["bibliography.insert", "index.insert", "tableOfFigures.insert"]) {
        let mut s = open(&APA, &(words(&APA) + &list));
        let last = s.doc.body.len() - 2;
        let end = s.doc.body[last].as_para().unwrap().text.chars().count();
        let at = |path: usize, off: usize| json!({"story": "body", "path": [path], "off": off});
        run(&mut s, "select.range", json!({"anchor": at(4, 0), "focus": at(last, end)}));
        run(&mut s, "text.delete", json!({}));
        for (id, params) in [(id, json!({})), ("field.updateAll", json!({}))] {
            let answer = run(&mut s, id, params);
            assert_eq!(left(&answer), [""; 0], "{word}: {id}");
            assert!(!entries(&s).is_empty(), "{word}: {id}: {:#?}", lines(&s));
        }
    }
}

/// The document part of `bytes`.
fn document(bytes: &[u8]) -> String {
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    xml
}

/// The codes of the fields in `xml`, as they are.
fn codes(xml: &str) -> Vec<String> {
    let codes = xml.split("<w:instrText").skip(1).filter_map(|rest| rest.split_once('>')?.1.split_once("</w:instrText>"));
    codes.map(|(code, _)| code.trim().replace("&quot;", "\"")).collect()
}

/// Saved, each field is there with its code and its end, also where the file had lost the end of a list's.
#[test]
fn saving_keeps_the_field_of_every_list() {
    for (word, list) in theirs() {
        let no_end = list.replace(&format!("<w:p>{END}</w:p>"), "");
        for body in [list, no_end] {
            let body = words(&APA) + &body;
            let s = open(&APA, &body);
            let xml = document(&kition_doc_docx::write(&s.doc).unwrap());
            assert_eq!(codes(&xml), codes(&body), "{word}");
            let ends = |kind: &str| xml.matches(&format!(r#"w:fldCharType="{kind}""#)).count();
            assert_eq!((ends("begin"), ends("end")), (codes(&body).len(), codes(&body).len()), "{word}");
            assert_eq!(lines(&reopened(&s)), lines(&s), "{word}");
        }
    }
}

/// Sources in a style Kition does not have keep what their citations show, and the answer says so. Once a
/// style is chosen they follow; the list of another program stays.
#[test]
fn an_unknown_style_keeps_what_is_shown_and_the_answer_says_so() {
    let mut s = whole(&Made { style: r#"SelectedStyle="\House.xsl" StyleName="House""#, ..APA });
    let before = lines(&s);
    let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
    assert_eq!((lines(&s), left(&answer)), (before.clone(), vec!["citationStyle", "bibliography"]));
    assert!(answer[0]["note"].as_str().unwrap().contains("citation.style"), "{answer}");
    let answer = run(&mut s, "field.updateAll", json!({}));
    let text = lines(&s);
    assert_eq!((unpaged(&text), left(&answer)), (unpaged(&before), vec!["citationStyle", "bibliography", "index", "tableOfFiguresEntries"]));
    let answer = run(&mut s, "citation.style", json!({"style": "mla"}));
    assert_eq!(left(&answer), ["bibliography"]);
    assert!(lines(&s)[1].contains("(Rivera)"), "{:?}", lines(&s));
    assert_eq!(lines(&s)[3..], text[3..]);
}

/// The entries of the lists Kition wrote.
fn entries(s: &Session) -> Vec<String> {
    styled(s, "ListEntry")
}

/// A list Kition wrote is its own, also after the file was saved and opened again: each command writes it
/// anew, once. One that was empty is too, with words right under it.
#[test]
fn a_list_kition_wrote_is_written_anew_also_after_saving() {
    for id in ["bibliography.insert", "index.insert", "tableOfFigures.insert", "tableOfAuthorities.insert"] {
        let mut s = open(&APA, &(words(&APA) + &para("Normal", "")));
        run(&mut s, "caret.docEnd", json!({}));
        if id == "tableOfAuthorities.insert" {
            run(&mut s, "tableOfAuthorities.markCitation", json!({"entry": "Smith v. Jones"}));
            run(&mut s, "text.newParagraph", json!({}));
        }
        let answer = run(&mut s, id, json!({}));
        assert_eq!(left(&answer), [""; 0], "{id}");
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "text.insert", json!({"text": "Written after the list."}));
        let was = entries(&s);
        assert!(!was.is_empty(), "{id}: {:#?}", lines(&s));
        for _ in 0..2 {
            s = reopened(&s);
            step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports", "year": "2020"}));
            let answer = run(&mut s, "field.updateAll", json!({}));
            assert_eq!(left(&answer), [""; 0], "{id}");
            let now = entries(&s);
            assert_eq!(now.len(), was.len(), "{id}: {now:?}");
            assert_eq!(now.iter().any(|line| line == "Rivera, A. (2020). Harbors and Ports. Harbor Books."), id == "bibliography.insert", "{now:?}");
            assert_eq!(lines(&s).last().unwrap(), "Written after the list.");
        }
    }
    // A file saved before the fields of such lists were marked has the entries right after the field.
    let mut s = open(&APA, &(words(&APA) + &para("Normal", "")));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "bibliography.insert", json!({}));
    for block in &mut s.doc.body {
        if let Block::Para(p) = Arc::make_mut(block) {
            p.runs.iter_mut().for_each(|run| _ = run.props.style.take_if(|style| style == "ListField"));
        }
    }
    s = reopened(&s);
    let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
    assert_eq!((left(&answer), entries(&s).len()), (vec![], 2));
    assert!(entries(&s)[1].contains("Harbors and Ports"), "{:?}", entries(&s));
    // With nothing marked yet, an index has its heading only.
    for field in [false, true] {
        let mut s = open(&APA, &[para("Normal", &text("Ports grow.")), para("Normal", "")].concat());
        run(&mut s, "caret.docEnd", json!({}));
        if field {
            run(&mut s, "field.insert", json!({"code": "INDEX"}));
            run(&mut s, "text.newParagraph", json!({}));
        } else {
            run(&mut s, "index.insert", json!({}));
        }
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "text.insert", json!({"text": "Written right under it."}));
        assert_eq!(s.typing_props().style, None, "what is written is no field");
        s = reopened(&s);
        run(&mut s, "select.text", json!({"text": "Ports"}));
        run(&mut s, "index.markEntry", json!({}));
        let answer = run(&mut s, "index.update", json!({}));
        assert_eq!((left(&answer), entries(&s)), (vec![], vec!["P".to_string(), "Ports, 1".to_string()]));
        assert_eq!(lines(&s).last().unwrap(), "Written right under it.");
    }
}

/// Kition's own list beside another program's: the one is written, the other stays.
#[test]
fn each_list_is_known_beside_the_other() {
    let mut s = whole(&APA);
    let before = s.doc.body[4..].to_vec();
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "bibliography.insert", json!({}));
    for (id, params) in [("citation.sources", json!({"title": "Harbors and Ports"})), ("citation.style", json!({"style": "apa"}))] {
        let answer = step(&mut s, id, &params);
        assert_eq!(left(&answer), ["bibliography"], "{id}");
        assert_eq!(entries(&s), ["Chen, M. (2021). Shared Spaces. Harbor Books.", "Rivera, A. (2019). Harbors and Ports. Harbor Books."]);
        assert!(untouched(&s, &before[..before.len() - 1]), "{:#?}", lines(&s));
    }
}

/// A text with two citations and, at its end, the bibliography Kition writes of them in this style.
fn with_bibliography(made: &Made<'_>, style: &str) -> Session {
    let mut s = open(made, &(words(made) + &para("Normal", "")));
    if style != "ieee" || made.shown[0].starts_with('(') {
        run(&mut s, "citation.style", json!({ "style": style }));
    }
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "bibliography.insert", json!({}));
    s
}

/// A bibliography Kition wrote that nobody changed follows a changed source, in every style and also after the
/// file was saved and opened again. Its numbers are those the citations show.
#[test]
fn an_untouched_bibliography_follows_its_sources() {
    for (made, style) in [(&APA, "apa"), (&APA, "mla"), (&APA, "chicago"), (&APA, "ieee"), (&IEEE, "ieee")] {
        for saved in [false, true] {
            let mut s = with_bibliography(made, style);
            if saved {
                s = reopened(&s);
            }
            let was = entries(&s);
            run(&mut s, "index.update", json!({}));
            assert_eq!(entries(&s), was, "{style}");
            for title in ["Harbors and Ports", "Harbors Once More"] {
                let answer = step(&mut s, "citation.sources", &json!({ "title": title }));
                assert_eq!(left(&answer), [""; 0], "{style}");
                let shown = was.iter().map(|line| line.replace("Harbors", title)).collect::<Vec<_>>();
                assert_eq!(entries(&s), shown, "{style}");
            }
            if made.shown[0] == "[2]" {
                assert!(was[0].starts_with("[1] M. Chen") && was[1].starts_with("[2] A. Rivera"), "{was:?}");
            }
        }
    }
}

/// Which paragraph is the last entry of a list Kition wrote.
fn last_entry(s: &Session) -> usize {
    s.doc.body.iter().rposition(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("ListEntry"))).unwrap()
}

/// The end of body paragraph `n`, as the caret takes it.
fn end_of(s: &Session, n: usize) -> Value {
    json!({"story": "body", "path": [n], "off": s.doc.body[n].as_para().unwrap().text.chars().count()})
}

/// What a person changed in the entries of such a bibliography stays when a source changes: not a paragraph of
/// it is another one, and the answer says so. An update asks for it, and writes it anew.
#[test]
fn a_bibliography_changed_by_hand_stays_until_it_is_updated() {
    type Edit = fn(&mut Session);
    let edits: [(&str, Edit); 5] = [
        ("words in italics", |s| {
            run(s, "select.text", json!({"text": "Shared Spaces"}));
            run(s, "format.italic", json!({}));
        }),
        ("a word put right", |s| {
            run(s, "select.text", json!({"text": "Spaces"}));
            run(s, "text.insert", json!({"text": "Places"}));
        }),
        ("a comment", |s| {
            run(s, "select.text", json!({"text": "Spaces"}));
            run(s, "comment.add", json!({"body": "Check", "name": "Ann"}));
        }),
        ("a line under the last entry", |s| {
            let end = end_of(s, last_entry(s));
            run(s, "caret.set", json!({ "pos": end }));
            run(s, "text.newParagraph", json!({}));
            run(s, "text.insert", json!({"text": "Read in spring."}));
        }),
        ("an entry taken out", |s| {
            let last = last_entry(s);
            let range = json!({"anchor": end_of(s, last - 1), "focus": end_of(s, last)});
            run(s, "select.range", range);
            run(s, "text.delete", json!({}));
        }),
    ];
    for style in ["apa", "ieee"] {
        for (what, edit) in edits {
            for saved in [false, true] {
                let mut s = with_bibliography(&APA, style);
                let was = entries(&s);
                let written = s.doc.body.clone();
                edit(&mut s);
                assert_ne!(s.doc.body, written, "setup: {what}");
                if saved {
                    s = reopened(&s);
                }
                let before = s.doc.body[3..].to_vec();
                let comments = s.doc.comments.len();
                let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
                assert!(untouched(&s, &before) && s.doc.body.len() == before.len() + 3, "{style}, {what}: {:#?}", lines(&s));
                assert_eq!((left(&answer), s.doc.comments.len()), (vec!["editedBibliography"], comments), "{style}, {what}");
                let note = answer[0]["note"].as_str().unwrap();
                assert!(note.contains("changed by hand") && note.contains("field.updateAll"), "{note}");
                // The same as it was is no change, and says nothing.
                let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
                assert_eq!(left(&answer), [""; 0], "{style}, {what}");
                let answer = run(&mut s, "field.updateAll", json!({}));
                assert_eq!(left(&answer), [""; 0], "{style}, {what}");
                assert_eq!(entries(&s), was.iter().map(|line| line.replace("Harbors", "Harbors and Ports")).collect::<Vec<_>>(), "{style}, {what}");
            }
        }
    }
    // Of a source that is not in it there is nothing to follow.
    let mut s = with_bibliography(&APA, "apa");
    edits[0].1(&mut s);
    run(&mut s, "citation.sources", json!({"add": {"tag": "Mos18", "author": "Moss, Ann", "title": "Tides", "year": "2018"}}));
    let before = s.doc.body.clone();
    let changed = sent_back(&mut s, "Mos18", json!({"title": "High Tides"}));
    let answer = run(&mut s, "citation.sources", changed);
    assert!(untouched(&s, &before) && left(&answer).is_empty(), "{answer}");
    // One that was out of date before stays too: the entry it lacks may be one that a person took out.
    let mut s = with_bibliography(&APA, "apa");
    let was = entries(&s);
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "citation.insert", json!({"source": {"tag": "Mos18", "author": "Moss, Ann", "title": "Tides", "year": "2018"}}));
    let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
    assert_eq!((left(&answer), entries(&s)), (vec!["editedBibliography"], was));
    // Of two each is taken for itself.
    let mut s = with_bibliography(&APA, "apa");
    edits[0].1(&mut s);
    let before = s.doc.body[3..=last_entry(&s)].to_vec();
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "bibliography.insert", json!({"title": "Further Reading"}));
    let answer = step(&mut s, "citation.sources", &json!({"title": "Harbors and Ports"}));
    assert_eq!(left(&answer), ["editedBibliography"]);
    assert!(untouched(&s, &before), "{:#?}", lines(&s));
    assert_eq!(entries(&s).iter().filter(|line| line.contains("Harbors and Ports")).count(), 1, "{:#?}", lines(&s));
}

/// What a person wrote in the entries of an index stays when a source or the citation style changes, or
/// another list or field is put in: none of them asks for the index.
#[test]
fn hand_edits_of_an_index_stay_until_it_is_updated() {
    let mut s = open(&APA, &words(&APA).replace("quays", "Quays"));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "index.insert", json!({}));
    run(&mut s, "select.text", json!({"text": "Quays, 1"}));
    run(&mut s, "text.insert", json!({"text": "Quays, see Tides"}));
    let changed = sent_back(&mut s, "Riv19", json!({"title": "Harbors and Ports"}));
    run(&mut s, "citation.sources", changed);
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "bibliography.insert", json!({}));
    run(&mut s, "citation.style", json!({"style": "mla"}));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "field.insert", json!({"code": "NUMPAGES"}));
    let text = lines(&s);
    assert!(text.iter().any(|line| line == "Quays, see Tides"), "{text:#?}");
    assert!(text.iter().any(|line| line.contains("Harbors and Ports")), "{text:#?}");
    run(&mut s, "index.update", json!({}));
    let text = lines(&s);
    assert!(text.iter().any(|line| line == "Quays, 1") && !text.iter().any(|line| line == "Quays, see Tides"), "{text:#?}");
}
