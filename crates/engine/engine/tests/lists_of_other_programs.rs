//! The lists another office program made from fields (a bibliography, an index, a table of figures, a
//! table of contents), whose entries are in that program's styles: a changed source, an update and a new
//! citation style write each of them once, or leave it and say so
//! (`regressions/issue-lists-of-other-programs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;

use kition_doc_doc::StoryRef;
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

/// A paragraph that ends a section of `columns` columns on the page.
fn section(style: &str, columns: u8, inside: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="{style}"/><w:sectPr><w:type w:val="continuous"/><w:cols w:num="{columns}"/></w:sectPr></w:pPr>{inside}</w:p>"#
    )
}

/// What a file is made of beside its text.
struct Made<'a> {
    /// The citation style its list of sources names.
    style: &'a str,
    /// What its two citations show.
    shown: [&'a str; 2],
    /// The entries of its bibliography.
    entries: [&'a str; 2],
}

const APA: Made<'_> = Made {
    style: r#"SelectedStyle="\APASixthEditionOfficeOnline.xsl" StyleName="APA""#,
    shown: ["(Rivera, 2019)", "(Chen, 2021)"],
    entries: ["Chen, M. (2021). Shared Spaces. Portland: Harbor Books.", "Rivera, A. (2019). Harbors. Portland: Harbor Books."],
};

/// The text before the lists: a heading, two citations, two marked entries and a caption.
fn words(made: &Made<'_>) -> String {
    [
        para("Heading1", &text("Ports")),
        para("Normal", &[text("Ports grow "), field("CITATION Riv19 \\l 1033", made.shown[0]), field("XE \"Quays\"", "")].concat()),
        para("Normal", &[text("and shrink "), field("CITATION Che21 \\l 1033", made.shown[1]), field("XE \"Tides\"", "")].concat()),
        para("Caption", &[text("Figure "), field("SEQ Figure \\* ARABIC", "1"), text(": A quay")].concat()),
    ]
    .concat()
}

/// A table of contents and a table of figures, each from its first entry to a paragraph of its own.
fn tables() -> String {
    [
        para("TOC1", &[begin("TOC \\o \"1-3\" \\h \\z \\u"), text("Ports as they were"), "<w:r><w:tab/></w:r>".into(), text("7")].concat()),
        format!("<w:p>{END}</w:p>"),
        para("TableofFigures", &[begin("TOC \\h \\z \\c \"Figure\""), text("Figure 1: A quay"), "<w:r><w:tab/></w:r>".into(), text("7")].concat()),
        format!("<w:p>{END}</w:p>"),
    ]
    .concat()
}

/// A bibliography in its controls, under a heading.
fn bibliography(made: &Made<'_>) -> String {
    let [first, second] = made.entries.map(text);
    let entries = [para("Bibliography", &(begin("BIBLIOGRAPHY") + &first)), para("Bibliography", &second), format!("<w:p>{END}</w:p>")].concat();
    let inner = format!(r#"<w:sdt><w:sdtPr><w:id w:val="11"/><w:bibliography/></w:sdtPr><w:sdtContent>{entries}</w:sdtContent></w:sdt>"#);
    let gallery = r#"<w:docPartObj><w:docPartGallery w:val="Bibliographies"/><w:docPartUnique/></w:docPartObj>"#;
    let heading = para("Heading1", &text("References"));
    format!(r#"<w:sdt><w:sdtPr><w:id w:val="12"/>{gallery}</w:sdtPr><w:sdtContent>{heading}{inner}</w:sdtContent></w:sdt>"#)
}

/// An index in two columns: the sections before it and around it end in its own paragraphs.
fn index() -> String {
    [
        section("Normal", 1, &begin("INDEX \\c \"2\" \\z \"1033\"")),
        para("Index1", &text("Quays, 7")),
        section("Index1", 2, &text("Tides, 8")),
        para("Normal", &[END, &text("The end.")].concat()),
    ]
    .concat()
}

fn file(made: &Made<'_>, body: &str) -> Vec<u8> {
    let style = |id: &str, name: &str| format!(r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/></w:style>"#);
    let styles: String = [
        ("Heading1", "heading 1"),
        ("Caption", "caption"),
        ("TOC1", "toc 1"),
        ("TableofFigures", "table of figures"),
        ("Bibliography", "Bibliography"),
        ("Index1", "index 1"),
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
    open(made, &[words(made), tables(), bibliography(made), index()].concat())
}

fn open(made: &Made<'_>, body: &str) -> Session {
    Session::new(kition_doc_docx::read(&file(made, body)).unwrap())
}

fn lines(s: &Session) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()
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

/// A changed source is changed where it is: in its citations and in the bibliography, which is there once
/// and looks as it did. All other paragraphs are the very same.
#[test]
fn a_changed_source_changes_its_citations_and_the_bibliography_alone() {
    let mut s = whole(&APA);
    let before = s.doc.body.clone();
    let changed = sent_back(&mut s, "Riv19", json!({"title": "Harbors and Ports", "year": "2020"}));
    let list = run(&mut s, "citation.sources", changed);
    assert_eq!(left(&list), [""; 0]);
    let entries = ["Chen, M. (2021). Shared Spaces. Harbor Books.", "Rivera, A. (2020). Harbors and Ports. Harbor Books."];
    assert_eq!(styled(&s, "Bibliography"), entries);
    assert_eq!(s.doc.body.len(), before.len());
    for (n, (was, is)) in before.iter().zip(&s.doc.body).enumerate() {
        let (was_text, text) = (was.as_para().unwrap().plain_text(), is.as_para().unwrap().plain_text());
        if was_text.starts_with("Ports grow") {
            assert_eq!(text, was_text.replace("(Rivera, 2019)", "(Rivera, 2020)"));
        } else if !entries.contains(&text.as_str()) {
            assert!(std::sync::Arc::ptr_eq(was, is), "paragraph {n} is not touched: {was_text} -> {text}");
        }
    }
    let after = lines(&s);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(
        s.doc.body.iter().map(|b| b.as_para().unwrap().plain_text()).collect::<Vec<_>>(),
        before.iter().map(|b| b.as_para().unwrap().plain_text()).collect::<Vec<_>>()
    );
    run(&mut s, "edit.redo", json!({}));
    // Saved, it is one field around the entries, in its controls: the next change finds it too.
    let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
    assert_eq!(lines(&s), after);
    let again = sent_back(&mut s, "Che21", json!({"title": "Shared Places"}));
    run(&mut s, "citation.sources", again);
    assert_eq!(styled(&s, "Bibliography"), ["Chen, M. (2021). Shared Places. Harbor Books.", entries[1]]);
}

/// A numbered style counts in its own order, which a source's new title does not change: each citation
/// keeps its number, and the bibliography has the same.
#[test]
fn a_changed_source_keeps_every_number() {
    let made = Made {
        style: r#"SelectedStyle="\IEEE2006OfficeOnline.xsl" StyleName="IEEE""#,
        shown: ["[2]", "[1]"],
        entries: ["[1] M. Chen, Shared Spaces, Portland: Harbor Books, 2021.", "[2] A. Rivera, Harbors, Portland: Harbor Books, 2019."],
    };
    let mut s = whole(&made);
    let changed = sent_back(&mut s, "Riv19", json!({"title": "Harbors and Ports"}));
    run(&mut s, "citation.sources", changed);
    let text = lines(&s);
    assert!(text[1].contains("[2]") && text[2].contains("[1]"), "{text:?}");
    let entries = styled(&s, "Bibliography");
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(
        entries[0].starts_with("[1] M. Chen") && entries[1].starts_with("[2] A. Rivera") && entries[1].contains("Harbors and Ports"),
        "{entries:?}"
    );
}

/// An update and a new citation style write each list once, in the styles and the columns it had.
#[test]
fn an_update_writes_each_list_once() {
    for (id, params, all) in [
        ("field.updateAll", json!({}), true),
        ("index.update", json!({}), true),
        ("tableOfFigures.update", json!({}), true),
        // The index and the tables have nothing of it.
        ("citation.style", json!({"style": "chicago"}), false),
    ] {
        let (index, figures) =
            if all { (["Quays, 1", "Tides, 1"], ["Figure 1: A quay\t1"]) } else { (["Quays, 7", "Tides, 8"], ["Figure 1: A quay\t7"]) };
        let mut s = whole(&APA);
        for _ in 0..2 {
            let answer = run(&mut s, id, params.clone());
            assert_eq!(left(&answer), [""; 0], "{id}");
            let text = lines(&s);
            let once = |word: &str| assert_eq!(text.iter().filter(|line| line.contains(word)).count(), 1, "{id}: {word}: {text:#?}");
            once("Shared Spaces");
            once("Harbors");
            assert_eq!(styled(&s, "Bibliography").len(), 2, "{id}: {text:#?}");
            assert_eq!(styled(&s, "Index1"), index, "{id}: {text:#?}");
            assert_eq!(styled(&s, "TableofFigures"), figures, "{id}: {text:#?}");
            assert_eq!(styled(&s, "ListEntry"), [""; 0], "{id}: {text:#?}");
            assert_eq!(text.last().unwrap(), "The end.");
            let columns: Vec<_> = s.doc.body.iter().filter_map(|b| b.as_para()?.section.as_ref()).map(|section| section.columns.count).collect();
            assert_eq!(columns, [1, 2], "{id}");
            if id == "field.updateAll" {
                assert_eq!(styled(&s, "TOC1"), ["Ports\t1", "References\t1"], "{text:#?}");
            }
        }
    }
}

/// A list whose end nobody can tell, and one that another program makes from more than Kition does, stay as
/// they are, and the answer says which.
#[test]
fn a_list_that_cannot_be_written_whole_stays_and_the_answer_says_so() {
    let [first, second] = APA.entries.map(text);
    // A field that does not end.
    let open_end = [words(&APA), para("Bibliography", &(begin("BIBLIOGRAPHY") + &first)), para("Bibliography", &second)].concat();
    // The place of a list and its entries after it, as a file has them that was saved without the field's end.
    let no_end = [words(&APA), para("Bibliography", &(field("BIBLIOGRAPHY", "") + &first)), para("Bibliography", &second)].concat();
    let below = [
        words(&APA),
        para("Heading1", &(text("References") + &field("BIBLIOGRAPHY", ""))),
        para("Bibliography", &first),
        para("Bibliography", &second),
    ]
    .concat();
    for body in [open_end, no_end, below] {
        let mut s = open(&APA, &body);
        let before = lines(&s);
        let answer = run(&mut s, "field.updateAll", json!({}));
        assert_eq!((lines(&s), left(&answer)), (before.clone(), vec!["bibliography"]));
        assert!(answer["note"].as_str().unwrap().contains("insert it again"), "{answer}");
        let changed = sent_back(&mut s, "Riv19", json!({"title": "Harbors and Ports"}));
        let answer = run(&mut s, "citation.sources", changed);
        assert_eq!((lines(&s), left(&answer)), (before, vec!["bibliography"]));
        assert_eq!(answer[0]["title"], "Harbors and Ports");
    }
    // An entry below another one, which Kition would write beside it.
    let nested = [words(&APA).replace("Quays", "Tides:low"), index()].concat();
    let mut s = open(&APA, &nested);
    let before = lines(&s);
    let answer = run(&mut s, "index.update", json!({}));
    assert_eq!((lines(&s), left(&answer)), (before, vec!["index"]));
    // A figure whose caption is not in the style of captions, which a new table would leave out.
    let plain = para("Normal", &[text("Figure "), field("SEQ Figure \\* ARABIC", "2"), text(": A crane")].concat());
    let mut s = open(&APA, &[words(&APA), plain, tables()].concat());
    let figures = styled(&s, "TableofFigures");
    let answer = run(&mut s, "tableOfFigures.update", json!({}));
    assert_eq!((styled(&s, "TableofFigures"), left(&answer)), (figures, vec!["tableOfFigures"]));
}

/// Sources in a style Kition does not have keep what their citations and their list show, and the answer
/// says so.
#[test]
fn an_unknown_style_keeps_what_is_shown_and_the_answer_says_so() {
    let mut s = whole(&Made { style: r#"SelectedStyle="\House.xsl" StyleName="House""#, ..APA });
    let before = lines(&s);
    let changed = sent_back(&mut s, "Riv19", json!({"title": "Harbors and Ports"}));
    let answer = run(&mut s, "citation.sources", changed);
    assert_eq!((lines(&s), left(&answer)), (before.clone(), vec!["citationStyle"]));
    assert!(answer[0]["note"].as_str().unwrap().contains("citation.style"), "{answer}");
    // An update asks for the rest as well, which follows; a style that is chosen takes them all.
    let answer = run(&mut s, "field.updateAll", json!({}));
    assert_eq!((styled(&s, "Index1"), left(&answer)), (vec!["Quays, 1".to_string(), "Tides, 1".to_string()], vec!["citationStyle"]));
    assert_eq!(styled(&s, "Bibliography"), APA.entries);
    let answer = run(&mut s, "citation.style", json!({"style": "apa"}));
    assert_eq!(left(&answer), [""; 0]);
    assert!(styled(&s, "Bibliography")[1].contains("Harbors and Ports"), "{:?}", styled(&s, "Bibliography"));
}

/// A list is written anew in whatever a file has it in: one paragraph, a table, or from its heading on.
#[test]
fn a_list_is_found_in_every_shape_it_has() {
    let [first, second] = APA.entries.map(text);
    let one = para("Bibliography", &field("BIBLIOGRAPHY", APA.entries[0]));
    let cells = |entry: &str| format!("<w:tr><w:tc><w:p>{}</w:p></w:tc><w:tc><w:p>{entry}</w:p></w:tc></w:tr>", text("[1]"));
    let table =
        [para("Bibliography", &begin("BIBLIOGRAPHY")), format!("<w:tbl>{}{}</w:tbl>", cells(&first), cells(&second)), format!("<w:p>{END}</w:p>")]
            .concat();
    let headed =
        [para("Heading1", &[text("References"), begin("BIBLIOGRAPHY"), first.clone()].concat()), para("Bibliography", &[&second, END].concat())]
            .concat();
    for body in [one, table, headed] {
        let mut s = open(&APA, &[words(&APA), body, para("Normal", &text("After."))].concat());
        for title in ["Harbors and Ports", "Harbors Once More"] {
            let changed = sent_back(&mut s, "Riv19", json!({ "title": title }));
            let answer = run(&mut s, "citation.sources", changed);
            assert_eq!(left(&answer), [""; 0]);
            let text = lines(&s);
            let entries: Vec<&String> = text.iter().filter(|line| line.contains("Harbor Books")).collect();
            assert_eq!(entries.len(), 2, "{text:#?}");
            assert!(entries[0].ends_with("Chen, M. (2021). Shared Spaces. Harbor Books.") && entries[1].contains(title), "{text:#?}");
            assert!(s.doc.body.iter().all(|b| b.as_table().is_none()) && text.last().unwrap() == "After.", "{text:#?}");
            assert_eq!(s.doc.field_ranges(StoryRef::Body).len(), 1, "one field around them");
        }
    }
}

/// What a person wrote in the entries of an index stays when a source or the citation style changes, or
/// another list or field is put in: none of them asks for the index.
#[test]
fn hand_edits_of_an_index_stay_until_it_is_updated() {
    let mut s = open(&APA, &words(&APA));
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

/// A table of contents that has no heading begins in its first entry, which an update writes too; one
/// whose entries look like any paragraph is left, and said to be.
#[test]
fn a_table_of_contents_is_there_once() {
    let contents = |style: &str| {
        let entry = |begin: String, name: &str| para(style, &[begin, text(name), "<w:r><w:tab/></w:r>".into(), text("7")].concat());
        [entry(begin("TOC \\o \"1-3\" \\h \\z \\u"), "Ports as they were"), entry(String::new(), "Quays as they were"), format!("<w:p>{END}</w:p>")]
            .concat()
    };
    let mut s = open(&APA, &(contents("TOC1") + &words(&APA)));
    for id in ["field.updateAll", "toc.update", "toc.insert"] {
        let answer = run(&mut s, id, json!({}));
        assert_eq!((styled(&s, "TOC1"), left(&answer)), (vec!["Ports\t1".to_string()], vec![]), "{id}");
    }
    run(&mut s, "toc.remove", json!({}));
    assert_eq!(styled(&s, "TOC1"), [""; 0]);
    let mut s = open(&APA, &(contents("Normal") + &words(&APA)));
    let before = lines(&s);
    for id in ["field.updateAll", "toc.update", "toc.insert", "toc.remove"] {
        let answer = run(&mut s, id, json!({}));
        assert_eq!((lines(&s), left(&answer)), (before.clone(), vec!["tableOfContents"]), "{id}");
    }
}
