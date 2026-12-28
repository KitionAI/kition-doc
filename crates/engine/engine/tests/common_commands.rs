//! The common commands of KitCommon 1.0 (Kition platform `sets/common.md` section 3): `file.export`
//! takes `pages` by number from 1 and refuses a parameter that does not apply to the format;
//! `file.print` answers the pages as one PDF, `copies` times; `file.properties` reads the facts and
//! the metadata and changes the metadata only with `set`; `file.render` answers a page as a
//! picture; `edit.find` answers how many matches and the one shown, `backward` the one before;
//! `edit.replace` with `all` replaces every match; `view.zoom` takes `zoom`, a ratio; a comment thread's
//! anchor is one structure, and `comment.move` gives it another place.

use base64::Engine as _;
use kition_doc_engine::Session;
use kition_doc_engine::doc::{Block, Document, InlineObject, Pos, PropValue, Source, StoryRef, Table};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn bytes(answer: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap_or_default()).unwrap_or_default()
}

/// Three pages: page breaks after the first and the second paragraph.
fn three_pages() -> Session {
    let mut s = Session::new(Document::new());
    for (i, text) in ["One cat here.", "Two cats there.", "A cat again."].iter().enumerate() {
        if i > 0 {
            run(&mut s, "page.insertBreak", json!({}));
        }
        run(&mut s, "text.insert", json!({ "text": text }));
    }
    s
}

#[test]
fn save_copy_returns_the_working_document_and_preserves_the_session() {
    let mut s = three_pages();
    let before = (s.rev(), s.path.clone(), s.dirty, s.sel.clone());
    let answer = run(&mut s, "file.saveCopy", json!({}));
    assert_eq!(answer["extension"], "docx");
    let copy = kition_doc_engine::io::open_bytes("copy.docx", &bytes(&answer)).unwrap();
    assert_eq!(copy.word_count(), s.doc.word_count());
    assert_eq!(copy.paragraph_count(), s.doc.paragraph_count());
    assert_eq!((s.rev(), s.path.clone(), s.dirty, s.sel.clone()), before);
    assert!(s.run("file.saveCopy", &json!({"path": "copy.docx"})).is_err());
}

/// A copy is not the file: one made after a save, before the host said that reached the file, is not what
/// the next save goes over.
#[test]
fn a_copy_made_during_a_save_is_not_the_file() {
    let file = run(&mut Session::new(Document::from_text("One")), "file.saveCopy", json!({}))["data"].clone();
    for (command, params) in [("file.export", json!({ "format": "docx" })), ("file.saveCopy", json!({}))] {
        let mut s = Session::new(Document::new());
        run(&mut s, "file.open", json!({ "path": "Letter.docx", "data": file }));
        run(&mut s, "edit.replace", json!({ "text": "One", "replacement": "Two", "all": true }));
        s.file_bytes("Letter.docx", &s.doc).unwrap();
        run(&mut s, "edit.replace", json!({ "text": "Two", "replacement": "Three", "all": true }));
        let copy = kition_doc_engine::io::open_bytes("copy.docx", &bytes(&run(&mut s, command, params))).unwrap();
        assert_eq!(copy.plain_text(StoryRef::Body), "Three");
        s.opened.saved();
        assert_eq!(s.opened.reads().unwrap().plain_text(StoryRef::Body), "Two", "{command}");
    }
}

/// A character no Word document can hold is not left out of one without a word: no file is written, and
/// the refusal names the character and the words it is in. A page break is no such character.
#[test]
fn a_control_character_is_not_left_out_of_a_word_document() {
    for (command, params) in [("file.export", json!({ "format": "docx" })), ("file.saveCopy", json!({}))] {
        let mut s = Session::new(Document::from_text("The quay\u{1}wall"));
        let refused = s.run(command, &params).unwrap_err().to_string();
        assert!(refused.contains("U+0001") && refused.contains("The quay") && refused.contains("no file was written"), "{command}: {refused}");
        run(&mut s, "edit.selectAll", json!({}));
        run(&mut s, "text.insert", json!({ "text": "The quay wall" }));
        let whole = kition_doc_engine::io::open_bytes("copy.docx", &bytes(&run(&mut s, command, params))).unwrap();
        assert_eq!(whole.plain_text(StoryRef::Body), "The quay wall");
    }
    assert!(bytes(&run(&mut three_pages(), "file.export", json!({ "format": "docx" }))).starts_with(b"PK"));
}

/// So it is with all else a person wrote that the file says: a source of the bibliography, a property of
/// the document, a link's address, a style's name, in a table too. There a page break is one that is lost,
/// and in what a field shows it is a page break.
#[test]
fn a_control_character_beside_the_text_is_not_left_out_either() {
    type Put = fn(&mut Document, &str);
    fn first(doc: &mut Document) -> &mut kition_doc_engine::doc::Paragraph {
        let block = doc.body.iter_mut().map(std::sync::Arc::make_mut);
        let paragraph = block.map(|block| match block {
            Block::Para(p) => p,
            Block::Table(t) => match std::sync::Arc::make_mut(&mut t.rows[0].cells[0].blocks[0]) {
                Block::Para(p) => p,
                Block::Table(_) => panic!("a paragraph"),
            },
        });
        paragraph.into_iter().next().unwrap()
    }
    let places: [(&str, Put); 6] = [
        ("a source", |doc, text| doc.sources.push(Source { tag: "Quay".into(), title: text.into(), ..Default::default() })),
        ("a property", |doc, text| doc.properties.title = text.into()),
        ("a property of its own", |doc, text| _ = doc.properties.custom.insert("Quay".into(), PropValue::Text(text.into()))),
        ("a link", |doc, text| first(doc).runs[0].props.link = Some(text.into())),
        ("a bookmark", |doc, text| {
            let name = InlineObject::BookmarkStart { name: text.into() };
            _ = first(doc).insert_object(0, name, &Default::default());
        }),
        ("a style", |doc, text| doc.styles.get_mut("Normal").unwrap().name = text.into()),
    ];
    for table in [false, true] {
        for (place, put) in &places {
            for c in ['\u{1}', '\u{FFFE}', '\u{C}'] {
                let mut doc = Document::from_text("The quay wall");
                if table {
                    let mut around = Table::new(1, 1, 100.0);
                    around.rows[0].cells[0].blocks = std::mem::take(&mut doc.body);
                    doc.body = vec![std::sync::Arc::new(Block::Table(around))];
                    doc.ensure_nonempty();
                }
                put(&mut doc, &format!("Old{c}Harbour"));
                let mut s = Session::new(doc);
                let refused = s.run("file.export", &json!({ "format": "docx" })).unwrap_err().to_string();
                assert!(refused.contains(&format!("U+{:04X}", u32::from(c))) && refused.contains("OldHarbour"), "{place}: {refused}");
            }
        }
    }
    let mut doc = Document::from_text("Page ");
    let shown = |result: &str| InlineObject::Field {
        instr: "QUOTE".into(),
        result: result.into(),
        locked: false,
        code_runs: Vec::new(),
        code_fields: Vec::new(),
    };
    first(&mut doc).insert_object(5, shown("one\u{C}two"), &Default::default()).unwrap();
    let exported = bytes(&run(&mut Session::new(doc), "file.export", json!({ "format": "docx" })));
    let read = kition_doc_engine::io::open_bytes("copy.docx", &exported).unwrap();
    assert!(read.plain_text(StoryRef::Body).contains("one\u{C}two"), "{:?}", read.plain_text(StoryRef::Body));
}

#[test]
fn export_takes_pages_and_refuses_what_does_not_apply_to_the_format() {
    let mut s = three_pages();
    let rev = s.rev();
    let whole = bytes(&run(&mut s, "file.export", json!({ "format": "pdf" })));
    let two = bytes(&run(&mut s, "file.export", json!({ "format": "pdf", "pages": "2-3" })));
    assert!(whole.starts_with(b"%PDF-") && two.starts_with(b"%PDF-"));
    assert!(two.len() < whole.len(), "two pages of three make a smaller file");
    let png = run(&mut s, "file.export", json!({ "format": "png", "pages": "3", "scale": 1 }));
    assert!(bytes(&png).starts_with(b"\x89PNG"));
    assert_eq!((png["pixelWidth"].as_u64(), png["pixelHeight"].as_u64()), (Some(612), Some(792)), "a Letter page at 1 pixel per point");
    // Without `pages`, a PNG is the page the caret is on.
    run(&mut s, "caret.docStart", json!({}));
    let first = run(&mut s, "file.export", json!({ "format": "png", "scale": 1 }));
    assert_eq!(first["pixelWidth"].as_u64(), Some(612));
    for (params, why) in [
        (json!({ "format": "pdf", "scale": 2 }), "scale is PNG's"),
        (json!({ "format": "png", "pages": "1-2" }), "a PNG is one page"),
        (json!({ "format": "pdf", "pages": "4" }), "no page 4"),
        (json!({ "format": "pdf", "pages": "x" }), "no page range"),
        (json!({ "format": "pdf", "path": "out.pdf" }), "the engine writes no file"),
        (json!({}), "a format is required"),
    ] {
        assert!(s.run("file.export", &params).is_err(), "{why}: {params}");
    }
    assert_eq!(s.rev(), rev, "exporting changes nothing");
}

#[test]
fn print_answers_the_pages_as_one_pdf_copies_times() {
    let mut s = three_pages();
    let once = run(&mut s, "file.print", json!({}));
    assert_eq!(once["mime"], "application/pdf");
    let one = bytes(&run(&mut s, "file.print", json!({ "pages": "2" })));
    let twice = bytes(&run(&mut s, "file.print", json!({ "pages": "2", "copies": 2 })));
    assert!(one.starts_with(b"%PDF-") && twice.starts_with(b"%PDF-"));
    assert!(twice.len() > one.len(), "two copies hold the page twice");
    assert!(s.run("file.print", &json!({ "copies": 0 })).is_err());
}

#[test]
fn properties_read_facts_and_metadata_and_change_metadata_only_with_set() {
    let mut s = three_pages();
    let rev = s.rev();
    let read = run(&mut s, "file.properties", json!({}));
    let facts = read["facts"].as_array().cloned().unwrap_or_default();
    let fact = |label: &str| facts.iter().find(|f| f["label"] == label).map(|f| f["value"].clone());
    assert_eq!(fact("Pages"), Some(json!(3)));
    assert!(fact("Words").is_some_and(|w| w.as_u64().unwrap_or(0) >= 9));
    assert_eq!(read["metadata"]["title"], "");
    assert_eq!(s.rev(), rev, "a read changes nothing");
    run(&mut s, "file.properties", json!({ "set": { "title": "Cats", "author": "Ana" } }));
    let read = run(&mut s, "file.properties", json!({}));
    assert_eq!((read["metadata"]["title"].as_str(), read["metadata"]["author"].as_str()), (Some("Cats"), Some("Ana")));
    assert!(s.run("file.properties", &json!({ "set": { "colour": "red" } })).is_err(), "no such metadata");
    assert!(s.run("file.properties", &json!({ "set": { "title": 5 } })).is_err(), "metadata are strings");
}

#[test]
fn render_answers_a_page_as_a_picture() {
    let mut s = three_pages();
    let page = run(&mut s, "file.render", json!({ "target": { "id": "page:2" }, "maxSize": 200 }));
    let png = base64::engine::general_purpose::STANDARD.decode(page["png"].as_str().unwrap_or_default()).unwrap_or_default();
    assert!(png.starts_with(b"\x89PNG"), "{page}");
    assert_eq!(page["page"], 2);
    assert!(page["pixelWidth"].as_u64().unwrap_or(0) <= 200 && page["pixelHeight"].as_u64().unwrap_or(0) <= 200);
    assert!(s.run("file.render", &json!({ "target": { "id": "page:9" } })).is_err());
    // A page is named by its id alone (`{"id": "page:2"}`): its number, bare or as a member, is refused.
    for bare in [json!("2"), json!(2), json!("page:2"), json!({ "page": 2 })] {
        assert!(s.run("file.render", &json!({ "target": bare })).is_err(), "{bare}");
    }
}

#[test]
fn find_counts_the_matches_and_goes_back_and_on() {
    let mut s = Session::new(Document::new());
    run(&mut s, "file.setText", json!({ "text": "one cat, two cats, a cat" }));
    run(&mut s, "caret.docStart", json!({}));
    let found = run(&mut s, "edit.find", json!({ "text": "cat" }));
    assert_eq!((found["count"].as_u64(), found["current"].as_u64()), (Some(3), Some(1)));
    // A longer query from the same place keeps the match being typed.
    let longer = run(&mut s, "edit.find", json!({ "text": "cats" }));
    assert_eq!((longer["count"].as_u64(), longer["current"].as_u64()), (Some(1), Some(1)));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "edit.find", json!({ "text": "cat" }));
    assert_eq!(run(&mut s, "edit.find", json!({ "text": "cat" }))["current"], 2, "the same search again: the next match");
    assert_eq!(run(&mut s, "edit.find", json!({ "text": "cat" }))["current"], 3);
    assert_eq!(run(&mut s, "edit.find", json!({ "text": "cat", "backward": true }))["current"], 2, "backward: the one before");
    let none = run(&mut s, "edit.find", json!({ "text": "dog" }));
    assert_eq!((none["count"].as_u64(), none["current"].as_u64()), (Some(0), Some(0)));
    let all = run(&mut s, "edit.replace", json!({ "text": "cat", "replacement": "dog", "all": true }));
    assert_eq!((all["replaced"].as_u64(), all["count"].as_u64()), (Some(3), Some(0)));
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body).trim_end(), "one dog, two dogs, a dog");
}

#[test]
fn zoom_takes_a_percentage() {
    let mut s = Session::new(Document::new());
    assert_eq!(run(&mut s, "view.zoom", json!({ "zoom": 1.5 }))["zoom"], 1.5);
    assert!(s.run("view.zoom", &json!({ "zoom": 9 })).is_err());
    run(&mut s, "view.zoomToActual", json!({}));
    assert_eq!(s.view.zoom, 1.0);
    run(&mut s, "view.zoomToFit", json!({}));
    assert_eq!(s.view.fit, "onePage");
}

#[test]
fn a_thread_has_one_anchor_structure_and_moves() {
    let mut s = Session::new(Document::new());
    run(&mut s, "file.setText", json!({ "text": "alpha beta gamma" }));
    run(&mut s, "select.range", json!({ "anchor": Pos::body(0, 6), "focus": Pos::body(0, 10) }));
    let id = run(&mut s, "comment.add", json!({ "body": "Why beta?", "name": "Ana", "author": "user:ana" }))["id"].clone();
    let list = run(&mut s, "comment.list", json!({}));
    let anchor = list[0]["anchor"].clone();
    assert_eq!(anchor["quote"], "beta");
    assert_eq!(anchor["page"], "page:1", "the page by its part id, from 1");
    assert!(anchor.get("object").is_none() && anchor["ids"].as_array().is_some_and(|ids| !ids.is_empty()));
    assert_eq!((list[0]["comments"][0]["author"].as_str(), list[0]["comments"][0]["name"].as_str()), (Some("user:ana"), Some("Ana")));
    // Given the anchor of another word, the thread moves there.
    run(&mut s, "select.text", json!({ "text": "gamma" }));
    let gamma = run(&mut s, "comment.anchor", json!({}));
    run(&mut s, "comment.move", json!({ "id": id, "anchor": gamma }));
    assert_eq!(run(&mut s, "comment.list", json!({}))[0]["anchor"]["quote"], "gamma");
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body).trim_end(), "alpha beta gamma", "the text is as it was");
    // A thread on an anchor, and the filters.
    run(&mut s, "comment.add", json!({ "body": "And alpha", "anchor": { "ids": ["doc:body"], "quote": "alpha" } }));
    let list = run(&mut s, "comment.list", json!({}));
    assert_eq!(list.as_array().map(Vec::len), Some(2));
    assert_eq!(list[0]["anchor"]["quote"], "alpha", "in document order");
    assert_eq!(
        (list[0]["comments"][0]["author"].as_str(), list[0]["comments"][0]["name"].as_str()),
        (Some("person:local"), Some("")),
        "no host or author"
    );
    run(&mut s, "comment.resolve", json!({ "id": id }));
    assert_eq!(run(&mut s, "comment.list", json!({ "resolved": false })).as_array().map(Vec::len), Some(1));
    assert_eq!(run(&mut s, "comment.list", json!({ "author": "Ana" })).as_array().map(Vec::len), Some(1));
}

#[test]
fn text_input_refuses_unwritable_characters_before_editing() {
    for (command, params) in [
        ("text.insert", json!({"text":"a\u{fffe}b"})),
        ("edit.paste", json!({"text":"a\u{fffe}b"})),
        ("edit.pasteText", json!({"text":"a\u{fffe}b"})),
        ("edit.pasteSpecial", json!({"as":"text","text":"a\u{fffe}b"})),
        ("edit.pasteSpecial", json!({"as":"html","html":"<p>a\u{fffe}b</p>"})),
        ("table.insert", json!({"cells":[["a\u{fffe}b"]]})),
        ("textBox.insert", json!({"text":"a\u{fffe}b"})),
        ("footnote.insert", json!({"text":"a\u{fffe}b"})),
        ("header.insert", json!({"text":"a\u{fffe}b"})),
        ("paragraph.insert", json!({"after":0,"text":"a\u{fffe}b"})),
        ("paragraph.text", json!({"index":0,"text":"a\u{fffe}b"})),
        ("file.setText", json!({"text":"a\u{fffe}b"})),
        ("file.compare", json!({"text":"a\u{fffe}b"})),
        ("edit.replace", json!({"text":"old","replacement":"a\u{fffe}b","all":true})),
    ] {
        let mut s = Session::new(Document::from_text("old old"));
        run(&mut s, "edit.selectAll", json!({}));
        let before = (s.rev(), s.sel.clone());
        let error = s.run(command, &params).unwrap_err().to_string();
        assert!(error.contains("U+FFFE"), "{command}: {error}");
        assert_eq!((s.rev(), s.sel.clone()), before, "{command}");
        assert_eq!(s.doc.plain_text(StoryRef::Body), "old old");
    }
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({"text":"a\tb\u{b}c\u{c}d\u{e}🌲"}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "a\tb\nc\u{c}d\u{e}🌲");
}
