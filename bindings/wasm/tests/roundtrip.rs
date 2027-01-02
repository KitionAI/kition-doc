//! Core editing survives save and reopen: each test edits a new document only through engine
//! commands (as the editor and the agent do), checks the edit took, saves it as .docx, opens the
//! saved bytes again and compares the document before and after.
//!
//! The comparison is `file.inspect` (blocks, table cells, header and footer parts, sections)
//! plus `file.paragraph` for every body paragraph and every table cell's paragraphs. Left out
//! as volatile: `canUndo` and `canRedo` (a reopened document has no history), `properties` (save
//! stamps the core properties) and `selection` (a file does not keep the caret).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{Cursor, Read, Write};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const NAME: &str = "Round trip.docx";

fn exec(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn new_document() -> DocDocument {
    DocDocument::create(NAME, 0, 0).unwrap_or_else(|error| panic!("{error}"))
}

fn at(path: &[usize], off: usize) -> Value {
    json!({ "story": "body", "path": path, "off": off })
}

/// Selects characters `from..to` of the paragraph at `path`.
fn select(doc: &mut DocDocument, path: &[usize], from: usize, to: usize) {
    exec(doc, "select.range", json!({ "anchor": at(path, from), "focus": at(path, to) }));
}

/// Puts the caret at the end of the text of the paragraph at `path`.
fn caret(doc: &mut DocDocument, path: &[usize], off: usize) {
    exec(doc, "caret.set", json!({ "pos": at(path, off) }));
}

fn paragraph(doc: &mut DocDocument, path: &[usize]) -> Value {
    exec(doc, "file.paragraph", json!({ "path": path }))
}

/// The paths of every body paragraph and every table cell's first paragraph.
fn paragraph_paths(inspect: &Value) -> Vec<Vec<usize>> {
    let mut paths = Vec::new();
    for block in inspect["blocks"].as_array().into_iter().flatten() {
        let index = usize::try_from(block["index"].as_u64().unwrap()).unwrap();
        match block["kind"].as_str() {
            Some("paragraph") => paths.push(vec![index]),
            Some("table") => {
                for (row, cells) in block["cells"].as_array().into_iter().flatten().enumerate() {
                    for col in 0..cells.as_array().map_or(0, Vec::len) {
                        paths.push(vec![index, row, col, 0]);
                    }
                }
            }
            _ => {}
        }
    }
    paths
}

/// What a round trip must keep (see the module comment for what is left out).
fn state(doc: &mut DocDocument) -> Value {
    let mut inspect = exec(doc, "file.inspect", json!({}));
    let paragraphs: Vec<Value> = paragraph_paths(&inspect).iter().map(|path| json!({ "path": path, "details": paragraph(doc, path) })).collect();
    let object = inspect.as_object_mut().unwrap();
    for volatile in ["canUndo", "canRedo", "properties", "selection"] {
        object.remove(volatile);
    }
    json!({ "inspect": inspect, "paragraphs": paragraphs })
}

/// Saves `doc` as .docx, opens the bytes again and asserts nothing changed; answers the state.
fn assert_survives_save_and_reopen(doc: &mut DocDocument) -> Value {
    let before = state(doc);
    let bytes = doc.save(Some(NAME)).unwrap_or_else(|error| panic!("save: {error}"));
    let mut reopened = DocDocument::open(NAME, &bytes).unwrap_or_else(|error| panic!("reopen: {error}"));
    let after = state(&mut reopened);
    let mut changes = Vec::new();
    differences(&before, &after, "", &mut changes);
    assert!(changes.is_empty(), "the document changed across save and reopen:\n{}", changes.join("\n"));
    before
}

/// Each JSON pointer where `before` and `after` differ, with both values.
fn differences(before: &Value, after: &Value, at: &str, out: &mut Vec<String>) {
    match (before, after) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                differences(a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null), &format!("{at}/{key}"), out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (x, y)) in a.iter().zip(b).enumerate() {
                differences(x, y, &format!("{at}/{index}"), out);
            }
        }
        _ if before != after => out.push(format!("{at}: {before} -> {after}")),
        _ => {}
    }
}

/// The run of `paragraph` (a `file.paragraph` answer) covering character `at`.
fn run_at(paragraph: &Value, at: usize) -> Value {
    let mut start = 0;
    for run in paragraph["paragraph"]["runs"].as_array().into_iter().flatten() {
        let len = usize::try_from(run["len"].as_u64().unwrap()).unwrap();
        if at < start + len {
            return run["props"].clone();
        }
        start += len;
    }
    Value::Null
}

#[test]
fn character_formatting_survives_save_and_reopen() {
    let mut doc = new_document();
    let text = "plain bold italic under strike big serif marked sup red";
    exec(&mut doc, "text.insert", json!({ "text": text }));
    let word = |name: &str| {
        let from = text.find(name).unwrap();
        (from, from + name.len())
    };
    let edits: [(&str, &str, Value); 9] = [
        ("bold", "format.bold", json!({})),
        ("italic", "format.italic", json!({})),
        ("under", "format.underline", json!({})),
        ("strike", "format.strikethrough", json!({})),
        ("big", "format.fontSize", json!({ "fontSize": 20 })),
        ("serif", "format.fontName", json!({ "fontFamily": "Georgia" })),
        ("marked", "format.highlight", json!({ "color": "yellow" })),
        ("sup", "format.superscript", json!({})),
        ("red", "format.color", json!({ "color": { "rgb": "#C00000" } })),
    ];
    for (name, command, params) in &edits {
        let (from, to) = word(name);
        select(&mut doc, &[0], from, to);
        exec(&mut doc, command, params.clone());
    }
    let details = paragraph(&mut doc, &[0]);
    let props = |name: &str| run_at(&details, word(name).0);
    assert_eq!(props("bold")["bold"], json!(true));
    assert_eq!(props("italic")["italic"], json!(true));
    assert!(props("under")["underline"].is_string() || props("under")["underline"] == json!(true), "{details}");
    assert!(props("strike").to_string().contains("strike"), "{details}");
    assert_eq!(props("big")["fontSize"], json!(20.0));
    assert!(props("serif").to_string().contains("Georgia"), "{details}");
    assert_eq!(props("marked")["highlight"], json!({ "rgb": "#FFFF00" }), "{details}");
    assert_eq!(props("sup")["baseline"], json!(0.3), "{details}");
    assert_eq!(props("red")["color"], json!({ "rgb": "#C00000" }), "{details}");
    assert_eq!(props("plain"), Value::Null);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn paragraph_formatting_survives_save_and_reopen() {
    let mut doc = new_document();
    for (index, text) in ["Centred title", "Right-aligned date", "A justified, indented paragraph with wider lines."].iter().enumerate() {
        if index > 0 {
            exec(&mut doc, "text.newParagraph", json!({}));
        }
        exec(&mut doc, "text.insert", json!({ "text": text }));
    }
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "format.alignCenter", json!({}));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "format.alignRight", json!({}));
    caret(&mut doc, &[2], 0);
    exec(&mut doc, "format.justify", json!({}));
    exec(&mut doc, "paragraph.indent", json!({}));
    exec(&mut doc, "paragraph.lineSpacing", json!({ "value": 1.5 }));
    let resolved = |doc: &mut DocDocument, block: usize| paragraph(doc, &[block])["resolved"].clone();
    assert_eq!(resolved(&mut doc, 0)["align"], json!("center"));
    assert_eq!(resolved(&mut doc, 1)["align"], json!("right"));
    let third = resolved(&mut doc, 2);
    assert_eq!(third["align"], json!("justify"), "{third}");
    assert!(third["indentLeft"].as_f64().unwrap() > 0.0, "{third}");
    assert_eq!(third["lineSpacing"].as_f64().map(|value| (value * 100.0).round()), Some(150.0), "{third}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn bulleted_and_numbered_lists_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Shopping" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "paragraph.bullets", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Apples" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Pears" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "paragraph.bullets", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Steps" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "paragraph.numbering", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "First step" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "A detail of the first step" }));
    exec(&mut doc, "paragraph.listLevel", json!({ "level": 1 }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Second step" }));
    exec(&mut doc, "paragraph.listLevel", json!({ "level": 0 }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let list = |index: usize| inspect["blocks"][index]["list"].clone();
    assert!(list(0).is_null());
    assert_eq!(list(1), list(2), "the two bullets are one list");
    assert!(list(1).is_object(), "{inspect}");
    assert!(list(4).is_object() && list(4)["list"] != list(1)["list"], "the numbered list is its own list: {inspect}");
    assert_eq!(list(5)["level"], json!(1), "{inspect}");
    assert_eq!(list(6)["level"], json!(0), "{inspect}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn heading_and_custom_styles_survive_save_and_reopen() {
    let mut doc = new_document();
    for (index, text) in ["Report", "Background", "Body text that stays Normal.", "A quoted remark."].iter().enumerate() {
        if index > 0 {
            exec(&mut doc, "text.newParagraph", json!({}));
        }
        exec(&mut doc, "text.insert", json!({ "text": text }));
    }
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "paragraph.heading2", json!({}));
    caret(&mut doc, &[3], 0);
    exec(&mut doc, "paragraph.style", json!({ "style": "Quote" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let style = |index: usize| inspect["blocks"][index]["style"].clone();
    assert_eq!(style(0), json!("Heading1"), "{inspect}");
    assert_eq!(style(1), json!("Heading2"), "{inspect}");
    assert_eq!(style(2), json!("Normal"), "{inspect}");
    assert_eq!(style(3), json!("Quote"), "{inspect}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn tables_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Prices" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "table.insert", json!({ "rows": 2, "columns": 2 }));
    let table =
        exec(&mut doc, "file.inspect", json!({}))["blocks"].as_array().unwrap().iter().position(|block| block["kind"] == json!("table")).unwrap();
    for (row, col, text) in [(0, 0, "Item"), (0, 1, "Price"), (1, 0, "Tea"), (1, 1, "3.50")] {
        caret(&mut doc, &[table, row, col, 0], 0);
        exec(&mut doc, "text.insert", json!({ "text": text }));
    }
    caret(&mut doc, &[table, 1, 1, 0], 0);
    exec(&mut doc, "table.insertRowBelow", json!({}));
    caret(&mut doc, &[table, 2, 0, 0], 0);
    exec(&mut doc, "text.insert", json!({ "text": "Coffee" }));
    caret(&mut doc, &[table, 0, 1, 0], 0);
    exec(&mut doc, "table.insertColumnRight", json!({}));
    caret(&mut doc, &[table, 0, 2, 0], 0);
    exec(&mut doc, "text.insert", json!({ "text": "Note" }));
    caret(&mut doc, &[table, 0, 0, 0], 0);
    exec(&mut doc, "format.bold", json!({}));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let block = &inspect["blocks"][table];
    assert_eq!((block["rows"].clone(), block["columns"].clone()), (json!(3), json!(3)), "{block}");
    assert_eq!(block["cells"][0], json!(["Item", "Price", "Note"]), "{block}");
    assert_eq!(block["cells"][1], json!(["Tea", "3.50", ""]), "{block}");
    assert_eq!(block["cells"][2], json!(["Coffee", "", ""]), "{block}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn headers_footers_and_page_numbers_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "A page with a header and a numbered footer." }));
    exec(&mut doc, "header.insert", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Quarterly report" }));
    exec(&mut doc, "header.close", json!({}));
    // As a page number gallery does, pageNumber.insert makes the footer the page number.
    exec(&mut doc, "footer.insert", json!({}));
    exec(&mut doc, "pageNumber.insert", json!({}));
    exec(&mut doc, "header.close", json!({}));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let part =
        |kind: &str| inspect["parts"].as_array().into_iter().flatten().find(|part| part["kind"] == json!(kind)).map(|part| part["text"].clone());
    assert_eq!(part("header"), Some(json!("Quarterly report")), "{inspect}");
    assert_eq!(part("footer"), Some(json!("1")), "{inspect}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn page_setup_survives_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Wide pages in two columns with narrow margins." }));
    exec(&mut doc, "page.size", json!({ "width": 595, "height": 842 }));
    exec(&mut doc, "page.orientation", json!({ "value": "landscape" }));
    exec(&mut doc, "page.margins", json!({ "top": 36, "bottom": 36, "left": 54, "right": 54 }));
    exec(&mut doc, "page.columns", json!({ "count": 2 }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let section = &inspect["sections"][0]["props"];
    assert_eq!(section["orientation"], json!("landscape"), "{section}");
    assert_eq!((section["pageSize"]["width"].clone(), section["pageSize"]["height"].clone()), (json!(842.0), json!(595.0)), "{section}");
    assert_eq!(
        [&section["margins"]["top"], &section["margins"]["bottom"], &section["margins"]["left"], &section["margins"]["right"]].map(Value::clone),
        [json!(36.0), json!(36.0), json!(54.0), json!(54.0)],
        "{section}"
    );
    assert_eq!(section["columns"]["count"], json!(2), "{section}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn typed_breaks_and_tabs_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Name" }));
    exec(&mut doc, "text.tab", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Value" }));
    exec(&mut doc, "text.lineBreak", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Second line of the same paragraph" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Before the break" }));
    exec(&mut doc, "text.pageBreak", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "On the next page" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let first = inspect["blocks"][0]["text"].as_str().unwrap().to_owned();
    assert!(first.contains('\t') && first.contains('\n'), "{first:?}");
    assert!(inspect["pages"].as_u64().unwrap() >= 2, "{inspect}");
    assert_survives_save_and_reopen(&mut doc);
}

// What `state` leaves out (the metadata, the theme, the settings, the revision authors, the
// notes' number formats) is compared through reads run on the document before the save and on
// the reopened one, and through the document's model as Kition Doc writes it to JSON.

/// Writes `texts` as paragraphs, one after another; an empty text leaves an empty paragraph.
fn write_paragraphs(doc: &mut DocDocument, texts: &[&str]) {
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            exec(doc, "text.newParagraph", json!({}));
        }
        if !text.is_empty() {
            exec(doc, "text.insert", json!({ "text": text }));
        }
    }
}

/// The text of every body block, in order.
fn texts(doc: &mut DocDocument) -> Vec<String> {
    let inspect = exec(doc, "file.inspect", json!({}));
    inspect["blocks"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The index of the last body block.
fn last_block(doc: &mut DocDocument) -> usize {
    texts(doc).len() - 1
}

/// Puts the caret at the end of the body paragraph at `index`.
fn caret_at_end(doc: &mut DocDocument, index: usize) {
    let inspect = exec(doc, "file.inspect", json!({}));
    let len = usize::try_from(inspect["blocks"][index]["len"].as_u64().unwrap()).unwrap();
    caret(doc, &[index], len);
}

/// Each tracked change `change.list` answers, as `[kind, author, text]`.
fn changes(doc: &mut DocDocument) -> Value {
    let list = exec(doc, "change.list", json!({}));
    Value::Array(
        list.as_array()
            .unwrap()
            .iter()
            .map(|change| Value::Array(vec![change["kind"].clone(), change["author"].clone(), change["text"].clone()]))
            .collect(),
    )
}

/// The document's whole model as Kition Doc writes it to JSON (theme, styles, settings…).
fn model(doc: &DocDocument) -> Value {
    let bytes = doc.save(Some("Model.json")).unwrap_or_else(|error| panic!("model: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("model: {error}"))
}

/// Saves `doc` as .docx and opens the bytes again; asserts that each read (a command, its
/// parameters and the JSON pointer of the part of its answer compared) answers the same on both,
/// and that the model holds the same value at each of `members`. Answers the reopened document.
fn assert_reads_survive_save_and_reopen(doc: &mut DocDocument, reads: &[(&str, Value, &str)], members: &[&str]) -> DocDocument {
    let bytes = doc.save(Some(NAME)).unwrap_or_else(|error| panic!("save: {error}"));
    let mut reopened = DocDocument::open(NAME, &bytes).unwrap_or_else(|error| panic!("reopen: {error}"));
    let mut changes = Vec::new();
    for (command, params, pointer) in reads {
        let before = exec(doc, command, params.clone());
        let after = exec(&mut reopened, command, params.clone());
        let part = |answer: &Value| answer.pointer(pointer).cloned().unwrap_or(Value::Null);
        differences(&part(&before), &part(&after), &format!("{command}{pointer}"), &mut changes);
    }
    let (before, after) = (model(doc), model(&reopened));
    for member in members {
        let value = |model: &Value| model.pointer(member).cloned().unwrap_or(Value::Null);
        assert!(!value(&before).is_null(), "the model has no {member}");
        differences(&value(&before), &value(&after), &format!("model{member}"), &mut changes);
    }
    assert!(changes.is_empty(), "the document's reads changed across save and reopen:\n{}", changes.join("\n"));
    reopened
}

#[test]
fn file_properties_author_and_protection_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Quarterly plan", "Visible secret words", "Owner notes"]);
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    caret(&mut doc, &[2], 0);
    exec(&mut doc, "paragraph.style", json!({ "style": "Heading3" }));
    let metadata = json!({ "title": "Quarterly plan", "subject": "Planning", "keywords": "plan, quarter", "category": "Internal", "comments": "Draft for review" });
    exec(&mut doc, "file.properties", json!({ "set": metadata, "custom": { "Project": "Atlas", "Reviewed": "no" } }));
    let written = exec(&mut doc, "file.properties", json!({ "custom": { "Reviewed": null } }));
    assert_eq!(written["custom"], json!({ "Project": "Atlas" }), "{written}");
    let read = exec(&mut doc, "file.properties", json!({}));
    for (name, value) in metadata.as_object().unwrap() {
        assert_eq!(&read["metadata"][name], value, "{read}");
    }
    // The user name is recorded as the author of the tracked change typed after it.
    assert_eq!(exec(&mut doc, "file.setAuthor", json!({ "name": "Mei Chen" }))["name"], json!("Mei Chen"));
    exec(&mut doc, "change.track", json!({ "value": true }));
    caret(&mut doc, &[2], 11);
    exec(&mut doc, "text.insert", json!({ "text": " added" }));
    exec(&mut doc, "change.track", json!({ "value": false }));
    assert_eq!(changes(&mut doc), json!([["insert", "Mei Chen", " added"]]));
    select(&mut doc, &[1], 8, 15);
    exec(&mut doc, "format.hidden", json!({}));
    let removed = exec(&mut doc, "file.removeHiddenContent", json!({ "remove": ["hidden"] }));
    assert_eq!(removed["found"]["hiddenText"], json!(true), "{removed}");
    assert_eq!(texts(&mut doc)[1], "Visible words");
    let accessibility = exec(&mut doc, "file.accessibility", json!({}));
    let issues: Vec<&str> = accessibility["issues"].as_array().unwrap().iter().filter_map(|issue| issue["issue"].as_str()).collect();
    assert_eq!(issues, ["Heading level skipped (Heading 3 after Heading 1)"], "{accessibility}");
    assert_eq!(exec(&mut doc, "file.compatibility", json!({})), json!({ "issues": [] }));
    // Read only refuses every later edit, so the protection comes last.
    assert_eq!(exec(&mut doc, "file.protect", json!({ "mode": "readOnly" })), json!({ "protection": "readOnly" }));
    assert!(doc.execute("text.insert", json!({ "text": "refused" })).is_err());
    let mut reopened = assert_reads_survive_save_and_reopen(
        &mut doc,
        &[
            ("file.properties", json!({}), "/metadata"),
            ("file.properties", json!({}), "/custom"),
            ("change.list", json!({}), ""),
            ("file.accessibility", json!({}), ""),
            ("file.compatibility", json!({}), ""),
        ],
        &["/settings/protection"],
    );
    let refused = reopened.execute("text.insert", json!({ "text": "refused" })).unwrap_err();
    assert!(refused.contains("protected"), "{refused}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn found_and_replaced_text_survives_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "The cat sat. The cat ran. A dog sat." }));
    caret(&mut doc, &[0], 0);
    let found = exec(&mut doc, "edit.find", json!({ "text": "cat" }));
    assert_eq!((found["count"].clone(), found["current"].clone()), (json!(2), json!(1)), "{found}");
    let all = exec(&mut doc, "edit.advancedFind", json!({ "text": "sat", "matchCase": true }));
    assert_eq!(all["count"], json!(2), "{all}");
    let one = exec(&mut doc, "edit.replace", json!({ "text": "cat", "replacement": "fox" }));
    assert_eq!(one["replaced"], json!(1), "{one}");
    let every = exec(&mut doc, "edit.replace", json!({ "text": "sat", "replacement": "stood", "all": true }));
    assert_eq!(every["replaced"], json!(2), "{every}");
    assert_eq!(texts(&mut doc), ["The fox stood. The cat ran. A dog stood."]);
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[
            ("caret.set", json!({ "pos": at(&[0], 0) }), ""),
            ("edit.find", json!({ "text": "fox", "matchCase": false }), ""),
            ("caret.set", json!({ "pos": at(&[0], 0) }), ""),
            ("edit.advancedFind", json!({ "text": "stood", "matchCase": false }), ""),
        ],
        &[],
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn themes_style_sets_and_page_background_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Annual review", "Body text of the review."]);
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    let themes = exec(&mut doc, "theme.list", json!({}));
    assert!(themes.as_array().unwrap().contains(&json!("Studio")), "{themes}");
    exec(&mut doc, "theme.set", json!({ "name": "Studio" }));
    assert_eq!(model(&doc)["theme"]["name"], json!("Studio"));
    exec(&mut doc, "theme.effects", json!({ "name": "Bold" }));
    assert_eq!(model(&doc)["theme"]["name"], json!("Studio (Bold)"));
    exec(&mut doc, "theme.colors", json!({ "name": "Gallery" }));
    assert_eq!(model(&doc)["theme"]["colors"]["accent1"], json!({ "rgb": "#222222" }));
    exec(&mut doc, "theme.fonts", json!({ "heading": "Palatino", "body": "Gill Sans" }));
    assert_eq!(model(&doc)["theme"]["fonts"], json!({ "major": { "latin": "Palatino" }, "minor": { "latin": "Gill Sans" } }));
    exec(&mut doc, "theme.styleSet", json!({ "name": "lines" }));
    let heading = paragraph(&mut doc, &[0])["resolved"].clone();
    assert_eq!(heading["borders"]["bottom"]["style"], json!("single"), "{heading}");
    exec(&mut doc, "theme.paragraphSpacing", json!({ "value": "double" }));
    let body = paragraph(&mut doc, &[1])["resolved"].clone();
    assert_eq!((body["spaceAfter"].clone(), body["lineSpacing"].clone()), (json!(8.0), json!(2.0)), "{body}");
    exec(&mut doc, "page.color", json!({ "color": { "rgb": "#FFF2CC" } }));
    assert_eq!(model(&doc)["settings"]["pageColor"], json!({ "rgb": "#FFF2CC" }));
    exec(&mut doc, "page.borders", json!({ "kind": "box", "width": 1.5, "style": "double", "color": { "rgb": "#1F4E79" }, "applyTo": "document" }));
    let section = exec(&mut doc, "file.inspect", json!({}))["sections"][0]["props"].clone();
    assert_eq!(section["pageBorders"]["top"], json!({ "color": { "rgb": "#1F4E79" }, "space": 24.0, "style": "double", "width": 1.5 }), "{section}");
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[
            ("theme.list", json!({}), ""),
            ("select.range", json!({ "anchor": at(&[0], 0), "focus": at(&[0], 6) }), ""),
            ("file.selection", json!({}), "/format/effective"),
            ("select.range", json!({ "anchor": at(&[1], 0), "focus": at(&[1], 4) }), ""),
            ("file.selection", json!({}), "/format/effective"),
        ],
        &["/theme/name", "/theme/colors", "/theme/fonts", "/styles/defaultParagraph", "/settings/pageColor"],
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn a_watermark_survives_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Annual review", "Body text of the review."]);
    exec(&mut doc, "page.watermark", json!({ "text": "CONFIDENTIAL", "color": { "rgb": "#C00000" }, "diagonal": false }));
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("file.compatibility", json!({}), "")], &["/settings/watermark"]);
    assert_eq!(model(&reopened)["settings"]["watermark"]["text"], json!("CONFIDENTIAL"));
    assert_survives_save_and_reopen(&mut doc);
    // It is the document's again, and goes as it came.
    exec(&mut reopened, "page.watermark", json!({ "remove": true }));
    let mut gone = DocDocument::open(NAME, &reopened.save(Some(NAME)).unwrap()).unwrap();
    assert_eq!(model(&gone)["settings"].get("watermark"), None);
    let parts = exec(&mut gone, "file.inspect", json!({}))["parts"].clone();
    assert!(parts.as_array().is_none_or(Vec::is_empty), "no header is left behind: {parts}");
}

#[test]
fn tracked_changes_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Alpha beta gamma delta", "Second line stays"]);
    assert_eq!(exec(&mut doc, "change.track", json!({ "value": true })), json!({ "value": true }));
    caret(&mut doc, &[0], 22);
    exec(&mut doc, "text.insert", json!({ "text": " epsilon" }));
    select(&mut doc, &[0], 6, 11);
    exec(&mut doc, "text.delete", json!({}));
    assert_eq!(changes(&mut doc), json!([["delete", "", "beta "], ["insert", "", " epsilon"]]));
    // Accept the insertion at the caret, then reject the deletion at the caret.
    caret(&mut doc, &[0], 25);
    exec(&mut doc, "change.accept", json!({}));
    assert_eq!(changes(&mut doc), json!([["delete", "", "beta "]]));
    caret(&mut doc, &[0], 8);
    exec(&mut doc, "change.reject", json!({}));
    assert_eq!(changes(&mut doc), json!([]));
    caret_at_end(&mut doc, 1);
    exec(&mut doc, "text.insert", json!({ "text": " (kept)" }));
    exec(&mut doc, "change.acceptAll", json!({}));
    assert_eq!(changes(&mut doc), json!([]));
    caret_at_end(&mut doc, 1);
    exec(&mut doc, "text.insert", json!({ "text": " (dropped)" }));
    exec(&mut doc, "change.rejectAll", json!({}));
    assert_eq!(changes(&mut doc), json!([]));
    assert_eq!(texts(&mut doc), ["Alpha beta gamma delta epsilon", "Second line stays (kept)"]);
    assert_eq!(exec(&mut doc, "file.inspect", json!({}))["trackChanges"], json!(true));
    assert_reads_survive_save_and_reopen(&mut doc, &[("change.list", json!({}), "")], &["/settings/trackChanges"]);
    assert_survives_save_and_reopen(&mut doc);
}

/// A paragraph whose words were all deleted while changes are tracked, and an empty one something was
/// typed in: the file says that the words came or went, and not the paragraphs.
#[test]
fn an_emptied_paragraph_is_still_one_in_the_file() {
    for (answer, left) in [("change.acceptAll", ["One", "", "New", "Four"]), ("change.rejectAll", ["One", "Two", "", "Four"])] {
        let mut doc = new_document();
        write_paragraphs(&mut doc, &["One", "Two", "", "Four"]);
        exec(&mut doc, "change.track", json!({ "value": true }));
        select(&mut doc, &[1], 0, 3);
        exec(&mut doc, "text.delete", json!({}));
        caret(&mut doc, &[2], 0);
        exec(&mut doc, "text.insert", json!({ "text": "New" }));
        let mut doc = DocDocument::open(NAME, &doc.save(Some(NAME)).unwrap()).unwrap();
        assert_eq!(changes(&mut doc), json!([["delete", "", "Two"], ["insert", "", "New"]]));
        exec(&mut doc, answer, json!({}));
        assert_eq!(texts(&mut doc), left, "{answer}");
    }
}

#[test]
fn notes_captions_and_contents_levels_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Body text with a footnote", "A remark for the contents", "Closing text"]);
    caret(&mut doc, &[0], 25);
    exec(&mut doc, "footnote.insert", json!({ "text": "A footnote." }));
    caret_at_end(&mut doc, 2);
    exec(&mut doc, "endnote.insert", json!({ "text": "An endnote." }));
    let notes = exec(&mut doc, "footnote.show", json!({}));
    let listed: Vec<Value> = notes.as_array().unwrap().iter().map(|note| Value::Array(vec![note["kind"].clone(), note["text"].clone()])).collect();
    assert_eq!(listed, [json!(["footnote", " A footnote."]), json!(["endnote", " An endnote."])], "{notes}");
    let formats = exec(&mut doc, "footnote.options", json!({ "footnoteFormat": "lowerRoman", "endnoteFormat": "upperLetter" }));
    assert_eq!(formats, json!({ "footnoteFormat": "lowerRoman", "endnoteFormat": "upperLetter" }));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "toc.addText", json!({ "level": 2 }));
    assert_eq!(paragraph(&mut doc, &[1])["resolved"]["outlineLevel"], json!(2));
    // Two captions numbered 1 (the second goes in above the first), then numbered again.
    caret_at_end(&mut doc, 2);
    exec(&mut doc, "caption.insert", json!({ "label": "Figure", "text": "Growth" }));
    caret_at_end(&mut doc, 0);
    exec(&mut doc, "caption.insert", json!({ "label": "Figure", "text": "Overview" }));
    assert_eq!(texts(&mut doc), ["Body text with a footnote", "Figure 1: Overview", "A remark for the contents", "Closing text", "Figure 1: Growth"]);
    exec(&mut doc, "field.updateAll", json!({}));
    assert_eq!(texts(&mut doc)[4], "Figure 2: Growth");
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[("footnote.show", json!({}), ""), ("footnote.options", json!({}), "")],
        &["/settings/footnoteFormat", "/settings/endnoteFormat"],
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn table_of_contents_removal_survives_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Introduction", "", "Body text."]);
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "toc.insert", json!({}));
    let styles = |doc: &mut DocDocument| -> Vec<String> {
        let inspect = exec(doc, "file.inspect", json!({}));
        inspect["blocks"].as_array().unwrap().iter().map(|block| block["style"].as_str().unwrap_or_default().to_owned()).collect()
    };
    assert!(styles(&mut doc).iter().any(|style| style == "TOC1"), "{:?}", texts(&mut doc));
    exec(&mut doc, "toc.remove", json!({}));
    assert_eq!(styles(&mut doc), ["Heading1", "Normal", "Normal"]);
    assert_eq!(texts(&mut doc), ["Introduction", "", "Body text."]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn citations_and_bibliography_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Shared spaces change how teams work" }));
    let chen = json!({ "tag": "Chen2021", "kind": "book", "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021", "publisher": "Harbor Books", "city": "Portland" });
    assert_eq!(exec(&mut doc, "citation.insert", json!({ "source": chen, "pages": "12" })), json!({ "tag": "Chen2021" }));
    let rivera = json!({ "tag": "Rivera2019", "author": "Rivera, Alex", "title": "Open Plans", "year": "2019", "publisher": "North Press" });
    assert_eq!(exec(&mut doc, "citation.insert", json!({ "source": rivera })), json!({ "tag": "Rivera2019" }));
    assert_eq!(texts(&mut doc), ["Shared spaces change how teams work(Chen, 2021, p. 12)(Rivera, 2019)"]);
    assert_eq!(exec(&mut doc, "citation.style", json!({ "style": "mla" })), json!({ "style": "mla" }));
    assert_eq!(texts(&mut doc), ["Shared spaces change how teams work(Chen 12)(Rivera)"]);
    caret_at_end(&mut doc, 0);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "bibliography.insert", json!({}));
    assert_eq!(
        texts(&mut doc),
        [
            "Shared spaces change how teams work(Chen 12)(Rivera)",
            "Works Cited",
            "Chen, Mei. \u{201C}Shared Spaces.\u{201D} Harbor Books, 2021.",
            "Rivera, Alex. \u{201C}Open Plans.\u{201D} North Press, 2019.",
            "",
        ]
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn bibliography_sources_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Teams share offices", "Closing"]);
    caret_at_end(&mut doc, 0);
    let chen = json!({ "tag": "Chen2021", "kind": "book", "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021", "publisher": "Harbor Books", "city": "Portland" });
    exec(&mut doc, "citation.insert", json!({ "source": chen }));
    exec(&mut doc, "citation.sources", json!({ "add": { "author": "Rivera, Alex", "title": "Open Plans", "year": "2019", "journal": "Offices" } }));
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("citation.sources", json!({}), "")], &["/sources"]);
    // The commands that need the sources work on the opened file.
    exec(&mut reopened, "citation.style", json!({ "style": "mla" }));
    caret_at_end(&mut reopened, 1);
    exec(&mut reopened, "citation.insert", json!({ "tag": "Rivera2019" }));
    assert_eq!(texts(&mut reopened), ["Teams share offices(Chen)", "Closing(Rivera)"]);
}

/// The citation style chosen is the document's: what is cited after it is opened again looks as what
/// was there, in either file.
#[test]
fn the_citation_style_survives_save_and_reopen() {
    for name in ["Offices.docx", "Offices.kdoc"] {
        let mut doc = new_document();
        write_paragraphs(&mut doc, &["Teams share offices", "Closing"]);
        caret_at_end(&mut doc, 0);
        let chen = json!({ "tag": "Chen2021", "kind": "book", "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021" });
        exec(&mut doc, "citation.insert", json!({ "source": chen }));
        exec(&mut doc, "citation.style", json!({ "style": "mla" }));
        let mut again = DocDocument::open(name, &doc.save(Some(name)).unwrap()).unwrap();
        caret_at_end(&mut again, 1);
        exec(&mut again, "citation.insert", json!({ "tag": "Chen2021", "pages": "7" }));
        assert_eq!(texts(&mut again), ["Teams share offices(Chen)", "Closing(Chen 7)"], "{name}");
    }
}

#[test]
fn figure_index_and_authority_tables_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Teams share offices. Smith v. Jones decided it.", "Closing"]);
    caret_at_end(&mut doc, 0);
    exec(&mut doc, "caption.insert", json!({ "label": "Figure", "text": "Floor plan" }));
    // The marks go in from the end of the paragraph backwards, so the offsets before them hold.
    select(&mut doc, &[0], 21, 35);
    assert_eq!(exec(&mut doc, "tableOfAuthorities.markCitation", json!({})), json!({ "entry": "Smith v. Jones" }));
    select(&mut doc, &[0], 0, 5);
    assert_eq!(exec(&mut doc, "index.markEntry", json!({})), json!({ "entry": "Teams" }));
    caret_at_end(&mut doc, 0);
    assert_eq!(exec(&mut doc, "index.markEntry", json!({ "entry": "Workplace" })), json!({ "entry": "Workplace" }));
    // Each list goes into the empty paragraph at the end, which stays after it.
    let end = last_block(&mut doc);
    caret_at_end(&mut doc, end);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "tableOfFigures.insert", json!({ "label": "Figure" }));
    let end = last_block(&mut doc);
    caret(&mut doc, &[end], 0);
    exec(&mut doc, "index.insert", json!({}));
    let end = last_block(&mut doc);
    caret(&mut doc, &[end], 0);
    exec(&mut doc, "tableOfAuthorities.insert", json!({}));
    let listed = texts(&mut doc);
    for entry in ["Figure 1: Floor plan\t1", "Index", "Teams, 1", "Workplace, 1", "Table of Authorities", "Smith v. Jones\t1"] {
        assert!(listed.iter().any(|text| text == entry), "{entry:?} in {listed:?}");
    }
    caret_at_end(&mut doc, 2);
    exec(&mut doc, "caption.insert", json!({ "label": "Figure", "text": "Elevation" }));
    exec(&mut doc, "tableOfFigures.update", json!({}));
    assert!(texts(&mut doc).iter().any(|text| text == "Figure 2: Elevation\t1"), "{:?}", texts(&mut doc));
    caret(&mut doc, &[0], 0);
    assert_eq!(exec(&mut doc, "index.markEntry", json!({ "entry": "Offices" })), json!({ "entry": "Offices" }));
    exec(&mut doc, "index.update", json!({}));
    assert!(texts(&mut doc).iter().any(|text| text == "Offices, 1"), "{:?}", texts(&mut doc));
    assert_survives_save_and_reopen(&mut doc);
}

/// A list stays Kition's own in either file, also one with no entries yet: an update writes them, and the
/// words right under it stay.
#[test]
fn an_empty_list_is_filled_after_save_and_reopen() {
    for name in ["Offices.docx", "Offices.kdoc"] {
        let mut doc = new_document();
        write_paragraphs(&mut doc, &["Teams share offices", "Figures:", "Closing"]);
        caret_at_end(&mut doc, 1);
        exec(&mut doc, "tableOfFigures.insert", json!({ "label": "Figure" }));
        let end = last_block(&mut doc);
        assert_eq!(texts(&mut doc)[end], "Closing");
        let mut again = DocDocument::open(name, &doc.save(Some(name)).unwrap()).unwrap();
        caret_at_end(&mut again, 0);
        exec(&mut again, "caption.insert", json!({ "label": "Figure", "text": "Floor plan" }));
        let answer = exec(&mut again, "tableOfFigures.update", json!({}));
        assert_eq!(answer.get("left"), None, "{name}: {answer}");
        let listed = texts(&mut again);
        assert_eq!(listed.iter().filter(|text| *text == "Figure 1: Floor plan\t1").count(), 1, "{name}: {listed:?}");
        assert_eq!(listed.last().unwrap(), "Closing");
    }
}

/// Either file keeps the entries of a bibliography just as Kition wrote them, so one nobody changed follows a
/// changed source once it is opened again, and one with a word in italics stays.
#[test]
fn a_bibliography_follows_after_save_and_reopen_unless_changed_by_hand() {
    let source = |title: &str| json!({ "tag": "Riv19", "author": "Rivera, Alex", "title": title, "year": "2019", "publisher": "Harbor Books" });
    for name in ["Offices.docx", "Offices.kdoc"] {
        for by_hand in [false, true] {
            let mut doc = new_document();
            write_paragraphs(&mut doc, &["Ports grow", ""]);
            caret_at_end(&mut doc, 0);
            exec(&mut doc, "citation.insert", json!({ "source": source("Harbors") }));
            caret_at_end(&mut doc, 1);
            exec(&mut doc, "bibliography.insert", json!({}));
            if by_hand {
                exec(&mut doc, "select.text", json!({ "text": "Harbors" }));
                exec(&mut doc, "format.italic", json!({}));
            }
            let mut again = DocDocument::open(name, &doc.save(Some(name)).unwrap()).unwrap();
            let answer = exec(&mut again, "citation.sources", json!({ "add": source("Harbors and Ports") }));
            let left = if by_hand { json!(["editedBibliography"]) } else { Value::Null };
            assert_eq!(answer[0]["left"], left, "{name}");
            let title = if by_hand { "Harbors" } else { "Harbors and Ports" };
            let entry = format!("Rivera, A. (2019). {title}. Harbor Books.");
            assert!(texts(&mut again).contains(&entry), "{name}: {:?}", texts(&mut again));
        }
    }
}

/// `file.encrypt`'s password is the file's: saved with nothing else changed, the document opens
/// only with it; another password takes its place; and with none again the file opens as before,
/// though it was opened with its KDM state and those bytes were kept to be written again.
#[test]
fn the_password_of_a_document_is_the_password_of_its_file() {
    use kition_doc_engine::io::{needs_password, open_bytes_with, wrong_password};

    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Kept to ourselves." }));
    let plain = doc.save(Some(NAME)).unwrap();
    let (snapshot, blobs) = (doc.snapshot().unwrap(), doc.blobs().unwrap());
    let mut doc = DocDocument::open_with_kdm_state(NAME, &plain, &snapshot, &blobs).unwrap();
    assert_eq!(doc.save(Some(NAME)).unwrap(), plain, "nothing new: the same file");

    let mut save = |password: Value| {
        exec(&mut doc, "file.encrypt", json!({ "password": password }));
        assert!(doc.dirty(), "a password is something to save");
        let bytes = doc.save(Some(NAME)).unwrap();
        doc.mark_saved();
        bytes
    };
    let opened = |bytes: &[u8], password: Option<&str>| {
        open_bytes_with(NAME, bytes, password).map(|(doc, _)| doc.plain_text(kition_doc_engine::doc::StoryRef::Body))
    };

    let first = save(json!("tide"));
    assert_eq!(opened(&first, Some("tide")).unwrap().trim(), "Kept to ourselves.");
    assert!(needs_password(&opened(&first, None).unwrap_err()));

    let second = save(json!("ebb"));
    assert_eq!(opened(&second, Some("ebb")).unwrap().trim(), "Kept to ourselves.");
    assert!(wrong_password(&opened(&second, Some("tide")).unwrap_err()));
    assert!(needs_password(&opened(&second, None).unwrap_err()));

    let none = save(Value::Null);
    assert_eq!(opened(&none, None).unwrap().trim(), "Kept to ourselves.");
}

/// A save on its way when the password changes is a save with the password before: the host takes
/// one for the document's when the revision is still the one it saved, and it is not. The same
/// password again changes nothing.
#[test]
fn a_password_set_while_a_save_is_on_its_way_is_still_to_save() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Kept to ourselves." }));
    for password in [json!("tide"), json!("ebb"), Value::Null] {
        let saving = doc.revision();
        doc.save(Some(NAME)).unwrap();
        exec(&mut doc, "file.encrypt", json!({ "password": password }));
        assert_ne!(doc.revision(), saving, "{password}: the save does not hold it");
        assert!(doc.dirty());

        let saving = doc.revision();
        doc.save(Some(NAME)).unwrap();
        exec(&mut doc, "file.encrypt", json!({ "password": password }));
        assert_eq!(doc.revision(), saving, "{password}: nothing new");
        doc.mark_saved();
        assert!(!doc.dirty());
    }
}

/// A `.kdoc` has no place for a password: `file.encrypt` says so instead of answering `encrypted`,
/// for a new one and for one opened, alone or with its KDM state. Removing a password is no error.
#[test]
fn a_format_without_a_password_refuses_one() {
    let mut new = DocDocument::create("Notes.kdoc", 0, 0).unwrap();
    exec(&mut new, "text.insert", json!({ "text": "Open to all." }));
    let bytes = new.save(Some("Notes.kdoc")).unwrap();
    let opened = DocDocument::open("Notes.kdoc", &bytes).unwrap();
    let stored = DocDocument::open_with_kdm_state("Notes.kdoc", &bytes, &new.snapshot().unwrap(), &new.blobs().unwrap()).unwrap();
    for mut doc in [new, opened, stored] {
        let refused = doc.execute("file.encrypt", json!({ "password": "tide" })).unwrap_err();
        assert!(refused.contains(".kdoc") && refused.contains(".docx"), "{refused}");
        assert_eq!(exec(&mut doc, "file.properties", json!({}))["encrypted"], false);
        assert_eq!(exec(&mut doc, "file.encrypt", json!({ "password": null }))["encrypted"], false);
    }
}

// What Insert, Equation, Picture Format, Arrange, Draw and Mailings put in a document. An object is
// read as `file.inspect` lists it: the whole object, with its size, its place and its id.

/// The objects of `kind` in the body, in order, as `file.inspect` answers them.
fn objects(doc: &mut DocDocument, kind: &str) -> Vec<Value> {
    let inspect = exec(doc, "file.inspect", json!({}));
    let blocks = inspect["blocks"].as_array().unwrap();
    blocks.iter().filter_map(|block| block["objects"].as_array()).flatten().filter(|object| object["kind"] == json!(kind)).cloned().collect()
}

/// The object of the body with the id `id` (`shape:<n>`).
fn object(doc: &mut DocDocument, id: &str) -> Value {
    let inspect = exec(doc, "file.inspect", json!({}));
    let blocks = inspect["blocks"].as_array().unwrap();
    let objects: Vec<&Value> = blocks.iter().filter_map(|block| block["objects"].as_array()).flatten().collect();
    // A chart's id is its graphic's.
    let found = objects.into_iter().find(|object| object["uid"] == json!(id) || object["graphic"]["uid"] == json!(id));
    found.cloned().unwrap_or_else(|| panic!("no object {id}: {inspect}"))
}

/// The fields of the body, as `[code, result]`.
fn fields(doc: &mut DocDocument) -> Value {
    Value::Array(objects(doc, "field").iter().map(|field| json!([field["code"], field["result"]])).collect())
}

/// Runs a command that inserts an object and puts the caret after it; answers the object's id.
fn insert_object(doc: &mut DocDocument, command: &str, params: Value) -> String {
    let answer = exec(doc, command, params);
    exec(doc, "select.collapse", json!({ "end": true }));
    answer["id"].as_str().unwrap_or_else(|| panic!("{command}: {answer}")).to_owned()
}

/// A new document with one line of text and the caret at its end.
fn one_line(text: &str) -> DocDocument {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": text }));
    doc
}

/// Takes the member `name` out of `value`, however deep.
fn forget(value: &mut Value, name: &str) {
    match value {
        Value::Object(members) => {
            members.remove(name);
            members.values_mut().for_each(|member| forget(member, name));
        }
        Value::Array(items) => items.iter_mut().for_each(|item| forget(item, name)),
        _ => {}
    }
}

/// `assert_survives_save_and_reopen` of a document with an object a file also holds the markup of,
/// kept beside the values as the member `markup`: an equation's `omml`, a chart's `kept`. An
/// object made here has none, or the one it was made from, so that member is left out the first
/// time and compared the second time, with everything else. Answers the reopened document.
fn assert_survives_with_markup(doc: &mut DocDocument, markup: &str) -> DocDocument {
    let mut reopened = DocDocument::open(NAME, &doc.save(Some(NAME)).unwrap()).unwrap();
    let (mut before, mut after) = (state(doc), state(&mut reopened));
    forget(&mut before, markup);
    forget(&mut after, markup);
    let mut changes = Vec::new();
    differences(&before, &after, "", &mut changes);
    assert!(changes.is_empty(), "the document changed across save and reopen:\n{}", changes.join("\n"));
    assert_survives_save_and_reopen(&mut reopened);
    reopened
}

/// Puts the floating object `bottom` at the bottom of the stack, and gives every one a place of
/// its own in it. A stack in the document's own order is read back without places, which says the
/// same, so `bottom` is one that gives another order.
fn stack_all(doc: &mut DocDocument, bottom: &str) {
    exec(doc, "drawing.arrange", json!({ "ids": [bottom], "order": "front" }));
    exec(doc, "drawing.arrange", json!({ "ids": [bottom], "order": "back" }));
}

const RED: [u8; 4] = [200, 30, 30, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// A PNG of `size` by `size` pixels: a red square in a white margin.
fn red_square(size: u32) -> Vec<u8> {
    let margin = size / 4;
    let inside = |at: u32| (margin..size - margin).contains(&at);
    let picture = image::RgbaImage::from_fn(size, size, |x, y| image::Rgba(if inside(x) && inside(y) { RED } else { WHITE }));
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The pixels of the body's first picture in the file `doc` is saved as.
fn saved_pixels(doc: &mut DocDocument) -> image::RgbaImage {
    let media = objects(doc, "image")[0]["media"].as_str().unwrap().to_owned();
    let bytes = doc.save(Some(NAME)).unwrap();
    let (document, _) = kition_doc_engine::io::open_bytes_with(NAME, &bytes, None).unwrap();
    image::load_from_memory(&document.media[&media]).unwrap().to_rgba8()
}

/// A folder of this test's own for the files a command reads.
fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("kition-doc-roundtrip-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn inserted_pages_and_marks_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Once upon a time the harbour froze.", "A rule under this line", "Ends here", "After the blank page", ""]);
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "dropCap.set", json!({ "lines": 3 }));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "horizontalLine.insert", json!({}));
    caret_at_end(&mut doc, 1);
    exec(&mut doc, "symbol.insert", json!({ "char": "\u{A9}", "fontFamily": "Georgia" }));
    exec(&mut doc, "symbol.insert", json!({ "char": "\u{2192}" }));
    // Today's date, typed and as a field that follows the day.
    exec(&mut doc, "text.insert", json!({ "text": " " }));
    exec(&mut doc, "field.insertDateTime", json!({ "format": "yyyy" }));
    exec(&mut doc, "field.insertDateTime", json!({ "format": "MMMM yyyy", "update": true }));
    caret_at_end(&mut doc, 2);
    exec(&mut doc, "page.insertBreak", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "On the next page" }));
    exec(&mut doc, "page.insertBlank", json!({}));
    let end = last_block(&mut doc);
    caret(&mut doc, &[end], 0);
    exec(&mut doc, "signatureLine.insert", json!({ "signer": "Ada Lin", "title": "Director" }));
    exec(&mut doc, "page.insertCover", json!({ "title": "Harbour report", "subtitle": "Winter", "author": "Ada Lin", "date": "March 2031" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let block = |index: usize| inspect["blocks"][index].clone();
    let year = fields(&mut doc)[0][1].as_str().unwrap().rsplit(' ').next().unwrap().to_owned();
    assert_eq!(fields(&mut doc)[0][0], json!("DATE \\@ \"MMMM yyyy\""));
    assert!(year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()), "{year}");
    let written = texts(&mut doc);
    assert_eq!(written[..5], ["Harbour report", "Winter", "Ada Lin", "March 2031\u{C}", "Once upon a time the harbour froze."]);
    assert_eq!([block(0)["style"].clone(), block(1)["style"].clone()], [json!("Title"), json!("Subtitle")]);
    assert_eq!(block(4)["props"]["dropCap"], json!(3), "{}", block(4));
    assert_eq!(block(5)["props"]["borders"]["bottom"]["width"], json!(1.5), "{}", block(5));
    assert!(written[5].starts_with(&format!("A rule under this line\u{A9}\u{2192} {year}")), "{written:?}");
    let line = paragraph(&mut doc, &[5]);
    assert_eq!([run_at(&line, 22)["fontFamily"].clone(), run_at(&line, 23)["fontFamily"].clone()], [json!("Georgia"), Value::Null], "{line}");
    assert_eq!(written[6..9], ["Ends here\u{C}On the next page\u{C}", "\u{C}", "After the blank page"]);
    assert_eq!(written[9..12], ["X ______________________________", "Ada Lin", "Director"]);
    assert_eq!(block(10)["style"], json!("NoSpacing"), "{}", block(10));
    assert_eq!(inspect["pages"], json!(5), "the cover, the first page, the next one, the blank one and the last");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn links_bookmarks_and_fields_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Kilns", "Read the guide today", "Spot the mark", "Closing "]);
    exec(&mut doc, "file.properties", json!({ "set": { "title": "Kiln guide", "subject": "Pottery" } }));
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    select(&mut doc, &[1], 9, 14);
    exec(&mut doc, "link.insert", json!({ "url": "https://example.com/guide" }));
    select(&mut doc, &[1], 0, 4);
    exec(&mut doc, "link.insert", json!({ "url": "https://example.com/read" }));
    select(&mut doc, &[1], 0, 4);
    exec(&mut doc, "link.remove", json!({}));
    caret_at_end(&mut doc, 1);
    exec(&mut doc, "link.insert", json!({ "url": "mailto:ada@example.com", "text": " or write" }));
    let line = paragraph(&mut doc, &[1]);
    assert_eq!(line["paragraph"]["text"], json!("Read the guide today or write"));
    let link = |at: usize| run_at(&line, at)["link"].clone();
    let to = |url: &str| json!({ "kind": "url", "url": url });
    assert_eq!(
        [link(0), link(9), link(16), link(22)],
        [Value::Null, to("https://example.com/guide"), Value::Null, to("mailto:ada@example.com")],
        "{line}"
    );
    assert_eq!([run_at(&line, 0), run_at(&line, 9)["style"].clone()], [Value::Null, json!("Hyperlink")], "{line}");
    select(&mut doc, &[2], 0, 4);
    exec(&mut doc, "bookmark.insert", json!({ "name": "spot" }));
    assert_eq!(
        [objects(&mut doc, "bookmarkStart")[0]["name"].clone(), objects(&mut doc, "bookmarkEnd")[0]["name"].clone()],
        [json!("spot"), json!("spot")]
    );
    caret_at_end(&mut doc, 3);
    assert_eq!(exec(&mut doc, "crossReference.insert", json!({ "to": "bookmark", "target": "spot" })), json!({ "inserted": "Spot" }));
    assert_eq!(exec(&mut doc, "crossReference.insert", json!({ "to": "heading", "target": "Kilns" })), json!({ "inserted": "Kilns" }));
    assert_eq!(exec(&mut doc, "crossReference.insert", json!({ "to": "heading", "target": "Kilns", "show": "page" })), json!({ "inserted": "1" }));
    exec(&mut doc, "field.insert", json!({ "code": "NUMPAGES", "result": "1" }));
    exec(&mut doc, "field.insertDocProperty", json!({ "name": "title" }));
    exec(&mut doc, "field.insertDocProperty", json!({ "name": "subject" }));
    assert_eq!(
        fields(&mut doc),
        json!([
            ["REF spot \\h", "Spot"],
            ["REF _Ref000000001 \\h", "Kilns"],
            ["PAGEREF _Ref000000001 \\h", "1"],
            ["NUMPAGES", "1"],
            ["TITLE", "Kiln guide"],
            ["DOCPROPERTY subject", "Pottery"],
        ])
    );
    let mut reopened = assert_reads_survive_save_and_reopen(
        &mut doc,
        &[("crossReference.insert", json!({ "to": "bookmark" }), ""), ("crossReference.insert", json!({ "to": "heading" }), "")],
        &[],
    );
    assert_survives_save_and_reopen(&mut doc);
    // The references still find what they name.
    select(&mut reopened, &[0], 1, 6);
    exec(&mut reopened, "text.insert", json!({ "text": "Ovens" }));
    exec(&mut reopened, "field.updateAll", json!({}));
    assert_eq!(fields(&mut reopened)[1][1], json!("Ovens"));
}

#[test]
fn inserted_pictures_and_shapes_survive_save_and_reopen() {
    let mut doc = new_document();
    let art = exec(&mut doc, "artText.insert", json!({ "text": "Harbour", "warp": "textWave1" }))["id"].as_str().unwrap().to_owned();
    let last = last_block(&mut doc);
    caret_at_end(&mut doc, last);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Pictures " }));
    let picture = insert_object(&mut doc, "image.insert", json!({ "data": base64(&red_square(40)), "width": 60, "altText": "A red square" }));
    let star = insert_object(
        &mut doc,
        "shape.insert",
        json!({ "kind": "star", "width": 90, "height": 80, "fill": { "theme": "accent2" }, "stroke": { "rgb": "#1F4E79" } }),
    );
    let line = insert_object(&mut doc, "shape.insert", json!({ "kind": "line", "width": 120 }));
    let hexagon = insert_object(&mut doc, "shape.insert", json!({ "preset": "hexagon" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    let empty = exec(&mut doc, "shape.insert", json!({ "kind": "textBox", "width": 100, "height": 40 }))["id"].as_str().unwrap().to_owned();
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    let boxed = exec(&mut doc, "textBox.insert", json!({ "text": "Boxed", "width": 150, "height": 60 }))["id"].as_str().unwrap().to_owned();
    exec(&mut doc, "text.insert", json!({ "text": " words" }));
    caret(&mut doc, &[0], 0);

    let size = |object: &Value| [object["width"].clone(), object["height"].clone()];
    let seen = object(&mut doc, &picture);
    assert_eq!((size(&seen), seen["altText"].clone()), ([json!(60.0), json!(60.0)], json!("A red square")), "{seen}");
    let seen = object(&mut doc, &star);
    assert_eq!((size(&seen), seen["geometry"]["preset"].clone()), ([json!(90.0), json!(80.0)], json!("star5")), "{seen}");
    assert_eq!(
        [seen["fill"]["color"].clone(), seen["stroke"]["color"].clone()],
        [json!({ "theme": "accent2" }), json!({ "rgb": "#1F4E79" })],
        "{seen}"
    );
    let seen = object(&mut doc, &line);
    assert_eq!((size(&seen), seen["geometry"]["preset"].clone()), ([json!(120.0), json!(1.0)], json!("line")), "{seen}");
    let seen = object(&mut doc, &hexagon);
    assert_eq!((size(&seen), seen["geometry"]["preset"].clone()), ([json!(108.0), json!(72.0)], json!("hexagon")), "{seen}");
    let seen = object(&mut doc, &empty);
    assert_eq!((size(&seen), seen["kind"].clone()), ([json!(100.0), json!(40.0)], json!("textBox")), "{seen}");
    let seen = object(&mut doc, &boxed);
    assert_eq!((size(&seen), seen["kind"].clone()), ([json!(150.0), json!(60.0)], json!("textBox")), "{seen}");
    let seen = object(&mut doc, &art);
    assert_eq!((size(&seen), seen["warp"]["preset"].clone()), ([json!(360.0), json!(72.0)], json!("textWave1")), "{seen}");
    let parts = exec(&mut doc, "file.inspect", json!({}))["parts"].clone();
    let words: Vec<&str> = parts.as_array().unwrap().iter().filter_map(|part| part["text"].as_str()).collect();
    assert_eq!(words, ["Harbour", "Boxed words"], "{parts}");
    assert_eq!(saved_pixels(&mut doc).get_pixel(20, 20).0, RED);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn an_inserted_chart_survives_save_and_reopen() {
    let mut doc = one_line("Sales ");
    let chart = exec(
        &mut doc,
        "chart.insert",
        json!({
            "kind": "bar", "title": "Fish landed", "categories": ["Cod", "Herring"],
            "series": [{ "name": "2030", "values": [12, 30.5] }, { "name": "2031", "values": [15, 28] }],
            "legend": "bottom", "labels": { "value": true }, "axes": [{ "id": 1, "title": "Fish" }, { "id": 2, "title": "Tonnes", "min": 0, "max": 40 }],
            "width": 300, "height": 200,
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    exec(&mut doc, "text.insert", json!({ "text": " by year" }));
    let described = exec(&mut doc, "drawing.describe", json!({ "ids": [chart] }))["objects"][0].clone();
    assert_eq!((described["chart"]["kind"].clone(), described["chart"]["title"].clone()), (json!("bar"), json!("Fish landed")), "{described}");
    assert_eq!(described["chart"]["categories"], json!(["Cod", "Herring"]), "{described}");
    assert_eq!(described["chart"]["series"][1]["values"], json!([15.0, 28.0]), "{described}");
    assert_eq!([&described["chart"]["legend"], &described["chart"]["labels"]["value"]], [&json!("bottom"), &json!(true)], "{described}");
    let axis = |id: u32| described["chart"]["axes"].as_array().unwrap().iter().find(|axis| axis["id"] == json!(id)).unwrap().clone();
    assert_eq!([&axis(1)["title"], &axis(2)["title"], &axis(2)["max"]], [&json!("Fish"), &json!("Tonnes"), &json!(40.0)], "{described}");
    assert_eq!([described["frame"]["width"].clone(), described["frame"]["height"].clone()], [json!(300.0), json!(200.0)], "{described}");
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({ "ids": [chart] }), "")], &[]);
    assert_survives_with_markup(&mut doc, "kept");
}

#[test]
fn text_from_files_and_saved_parts_survives_save_and_reopen() {
    let folder = folder("files");
    let write = |name: &str, texts: &[&str], style: &str| {
        let mut other = new_document();
        write_paragraphs(&mut other, texts);
        caret(&mut other, &[0], 0);
        exec(&mut other, style, json!({}));
        let path = folder.join(name);
        std::fs::write(&path, other.save(Some(name)).unwrap()).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let notes = write("Notes.docx", &["Notes", "The first note"], "paragraph.heading2");
    let terms = write("Terms.docx", &["Terms", "The first term"], "paragraph.heading3");
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Kind regards", "", ""]);
    // An entry kept from the selection, put in twice.
    select(&mut doc, &[0], 0, 4);
    exec(&mut doc, "format.bold", json!({}));
    select(&mut doc, &[0], 0, 12);
    assert_eq!(exec(&mut doc, "autoText.insert", json!({ "save": "closing" })), json!({ "parts": ["closing"] }));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "autoText.insert", json!({ "insert": "closing" }));
    caret(&mut doc, &[2], 0);
    exec(&mut doc, "quickPart.insert", json!({ "insert": "closing" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insertFromFile", json!({ "path": notes }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "object.insert", json!({ "path": terms }));
    std::fs::remove_dir_all(&folder).unwrap();
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "spreadsheet.insert", json!({ "csv": "Fish,Tonnes\nCod,12\nHerring,30" }));
    let end = last_block(&mut doc);
    caret(&mut doc, &[end], 0);
    exec(&mut doc, "table.insert", json!({ "cells": [["Port", "Boats"], ["North", "4"]], "style": "Table Grid" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let blocks = inspect["blocks"].as_array().unwrap();
    let tables: Vec<&Value> = blocks.iter().filter(|block| block["kind"] == json!("table")).collect();
    assert_eq!(tables[0]["cells"], json!([["Fish", "Tonnes"], ["Cod", "12"], ["Herring", "30"]]), "{inspect}");
    assert_eq!(tables[1]["cells"], json!([["Port", "Boats"], ["North", "4"]]), "{inspect}");
    assert_eq!([tables[0]["style"].clone(), tables[1]["style"].clone()], [json!("GridTable1Light"), json!("TableGrid")], "{inspect}");
    let written = texts(&mut doc);
    assert_eq!(written[..7], ["Kind regards", "Kind regards", "Kind regards", "Notes", "The first note", "Terms", "The first term"]);
    let style = |index: usize| inspect["blocks"][index]["style"].clone();
    assert_eq!([style(3), style(5)], [json!("Heading2"), json!("Heading3")], "{inspect}");
    for index in 0..3 {
        let line = paragraph(&mut doc, &[index]);
        assert_eq!((run_at(&line, 0)["bold"].clone(), run_at(&line, 5)), (json!(true), Value::Null), "{line}");
    }
    assert_survives_save_and_reopen(&mut doc);
}

/// Saves `doc`, opens it again and asserts that the document and what `equation.get` answers at
/// each place of `equations` (a paragraph and a character of it) are the same. Answers the
/// reopened document.
fn assert_equations_survive_save_and_reopen(doc: &mut DocDocument, equations: &[(usize, usize)]) -> DocDocument {
    let mut reads = Vec::new();
    for (index, off) in equations {
        reads.push(("caret.set", json!({ "pos": at(&[*index], *off) }), ""));
        reads.push(("equation.get", json!({}), ""));
    }
    assert_reads_survive_save_and_reopen(doc, &reads, &[]);
    assert_survives_with_markup(doc, "omml")
}

/// The linear format of every equation of the body.
fn equations(doc: &mut DocDocument) -> Vec<String> {
    objects(doc, "equation").iter().map(|equation| equation["linear"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn typed_equations_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "equation.insert", json!({}));
    for text in ["x", "=", "(-b\\pm", " ", "\\sqrt", " ", "(b^2-4ac))/2a", " "] {
        exec(&mut doc, "equation.type", json!({ "text": text }));
    }
    // Enter with nothing left to build ends the equation and starts a paragraph.
    exec(&mut doc, "equation.enter", json!({}));
    exec(&mut doc, "equation.insertStructure", json!({ "id": "frac.stacked" }));
    exec(&mut doc, "equation.type", json!({ "text": "1" }));
    exec(&mut doc, "equation.move", json!({ "direction": "down" }));
    exec(&mut doc, "equation.insertSymbol", json!({ "char": "\u{3C0}" }));
    exec(&mut doc, "equation.move", json!({ "direction": "right" }));
    exec(&mut doc, "equation.insertStructure", json!({ "id": "nary.sumLimits" }));
    exec(&mut doc, "equation.type", json!({ "text": "k=1" }));
    exec(&mut doc, "equation.move", json!({ "direction": "next" }));
    exec(&mut doc, "equation.type", json!({ "text": "n" }));
    exec(&mut doc, "equation.move", json!({ "direction": "next" }));
    exec(&mut doc, "equation.type", json!({ "text": "k" }));
    let actions = exec(&mut doc, "equation.structureActions", json!({}));
    assert!(actions["actions"].as_array().unwrap().iter().any(|action| action["action"] == json!("nary.limitsSide")), "{actions}");
    exec(&mut doc, "equation.structure", json!({ "action": "nary.limitsSide" }));
    exec(&mut doc, "equation.exit", json!({}));
    exec(&mut doc, "text.newParagraph", json!({}));
    // LaTeX typed, then the unicode format again.
    assert_eq!(exec(&mut doc, "equation.inputFormat", json!({ "format": "latex" })), json!({ "format": "latex" }));
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.type", json!({ "text": "\\frac{a}{b}" }));
    exec(&mut doc, "equation.type", json!({ "text": " " }));
    assert_eq!(exec(&mut doc, "equation.inputFormat", json!({ "format": "unicode" })), json!({ "format": "unicode" }));
    exec(&mut doc, "equation.exit", json!({}));
    exec(&mut doc, "text.newParagraph", json!({}));
    // Deleted from both sides of the caret.
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.type", json!({ "text": "zy+12" }));
    exec(&mut doc, "equation.backspace", json!({}));
    exec(&mut doc, "equation.move", json!({ "direction": "home" }));
    exec(&mut doc, "equation.delete", json!({}));
    exec(&mut doc, "equation.exit", json!({ "before": true }));
    assert_eq!(equations(&mut doc), ["x=(-b\u{B1}\u{221A}(b^2-4ac))/2a", "1/\u{3C0}\u{2211}_(k=1)^n\u{2592}k", "a/b", "y+1"]);
    let sum = objects(&mut doc, "equation")[1].clone();
    assert_eq!(sum["math"]["nodes"][1]["limLoc"], json!("subSup"), "{sum}");
    let gallery = exec(&mut doc, "equation.gallery", json!({}));
    assert!(gallery["builtins"].as_array().unwrap().iter().any(|entry| entry["id"] == json!("pythagoras")));
    assert_equations_survive_save_and_reopen(&mut doc, &[(0, 0), (1, 0), (2, 0), (3, 0)]);
}

#[test]
fn normal_text_in_an_equation_survives_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.type", json!({ "text": "x" }));
    assert_eq!(exec(&mut doc, "equation.normalText", json!({ "value": true })), json!({ "normalText": true }));
    exec(&mut doc, "equation.type", json!({ "text": " if " }));
    assert_eq!(exec(&mut doc, "equation.normalText", json!({ "value": false })), json!({ "normalText": false }));
    exec(&mut doc, "equation.type", json!({ "text": "y" }));
    exec(&mut doc, "equation.exit", json!({}));
    // Each run's text and whether it is normal text.
    let runs = |doc: &mut DocDocument| -> Value {
        let equation = objects(doc, "equation")[0].clone();
        Value::Array(equation["math"]["nodes"].as_array().unwrap().iter().map(|run| json!([run["text"], run["nor"] == json!(true)])).collect())
    };
    assert_eq!(runs(&mut doc), json!([["x", false], [" if ", true], ["y", false]]));
    let mut reopened =
        assert_reads_survive_save_and_reopen(&mut doc, &[("caret.set", json!({ "pos": at(&[0], 0) }), ""), ("equation.get", json!({}), "")], &[]);
    assert_eq!(runs(&mut reopened), runs(&mut doc));
    assert_survives_save_and_reopen(&mut reopened);
}

#[test]
fn an_equations_form_and_place_survive_save_and_reopen() {
    let mut doc = one_line("See ");
    exec(&mut doc, "equation.insert", json!({ "linear": "a^2+b^2=c^2", "edit": false }));
    exec(&mut doc, "equation.edit", json!({}));
    exec(&mut doc, "equation.type", json!({ "text": "+0" }));
    exec(&mut doc, "equation.exit", json!({}));
    let next = |doc: &mut DocDocument, params: Value| {
        exec(doc, "text.newParagraph", json!({}));
        exec(doc, "equation.insert", params);
    };
    next(&mut doc, json!({ "linear": "E=mc^2", "edit": false }));
    exec(&mut doc, "equation.display", json!({ "value": false }));
    next(&mut doc, json!({ "latex": "\\frac{a}{b}", "edit": false }));
    exec(&mut doc, "equation.justify", json!({ "align": "left" }));
    next(&mut doc, json!({ "builtin": "pythagoras", "edit": false }));
    exec(&mut doc, "equation.set", json!({ "linear": "x_1^2+y" }));
    exec(&mut doc, "equation.justify", json!({ "align": "right" }));
    // A number typed after `#` goes to the margin.
    next(&mut doc, json!({ "linear": "F=ma" }));
    exec(&mut doc, "equation.type", json!({ "text": "#(1)" }));
    exec(&mut doc, "equation.enter", json!({}));
    exec(&mut doc, "equation.exit", json!({}));
    next(&mut doc, json!({ "linear": "p=mv", "edit": false }));
    exec(&mut doc, "equation.number", json!({ "value": true }));
    exec(&mut doc, "equation.number", json!({ "value": false }));
    assert_eq!(equations(&mut doc), ["a^2+b^2=c^2+0", "E=mc^2", "a/b", "x_1^2+y", "F=ma#(1)", "p=mv"]);
    let made = objects(&mut doc, "equation");
    let display: Vec<Value> = made.iter().map(|equation| equation["display"].clone()).collect();
    assert_eq!(display, [json!(false), json!(false), json!(true), json!(true), json!(true), json!(true)]);
    assert_eq!([made[2]["math"]["align"].clone(), made[3]["math"]["align"].clone()], [json!("left"), json!("right")], "{made:?}");
    assert_eq!(made[4]["math"]["nodes"][0]["kind"], json!("eqArr"), "{made:?}");
    assert_equations_survive_save_and_reopen(&mut doc, &[(0, 4), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
}

#[test]
fn a_coloured_equation_survives_save_and_reopen() {
    let mut doc = one_line("See ");
    exec(&mut doc, "equation.insert", json!({ "linear": "(a/b)+\u{221A}(c)", "edit": false }));
    // Coloured, then in another colour once it came from the file.
    for colour in ["#C00000", "#0000C0"] {
        select(&mut doc, &[0], 4, 5);
        exec(&mut doc, "format.color", json!({ "color": { "rgb": colour } }));
        doc = assert_equations_survive_save_and_reopen(&mut doc, &[(0, 4)]);
        assert_eq!(run_at(&paragraph(&mut doc, &[0]), 4)["color"], json!({ "rgb": colour }));
    }
}

/// An automatic number is saved as the number it shows: the file has no word for one that counts.
#[test]
fn numbered_equations_survive_save_and_reopen() {
    let mut doc = new_document();
    for (index, linear) in ["a=b", "c=d"].iter().enumerate() {
        if index > 0 {
            exec(&mut doc, "text.newParagraph", json!({}));
        }
        exec(&mut doc, "equation.insert", json!({ "linear": linear, "edit": false }));
        exec(&mut doc, "equation.number", json!({ "value": true }));
    }
    assert_eq!(equations(&mut doc), ["a=b#", "c=d#"]);
    let mut reopened = DocDocument::open(NAME, &doc.save(Some(NAME)).unwrap()).unwrap();
    assert_eq!(equations(&mut reopened), ["a=b#(1)", "c=d#(2)"]);
    assert_survives_save_and_reopen(&mut reopened);
}

/// An equation shown in its linear format is still one after it is opened again, and is built up
/// from there.
#[test]
fn equations_in_linear_format_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "equation.insert", json!({ "linear": "a/b+\u{221A}c", "edit": false }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "equation.insert", json!({ "linear": "x^2", "edit": false }));
    exec(&mut doc, "equation.convert", json!({ "to": "linear" }));
    let form = |doc: &mut DocDocument, index: usize| {
        caret(doc, &[index], 0);
        exec(doc, "equation.get", json!({}))["linearForm"].clone()
    };
    assert_eq!([form(&mut doc, 0), form(&mut doc, 1)], [json!(false), json!(true)]);
    assert_equations_survive_save_and_reopen(&mut doc, &[(0, 0), (1, 0)]);
    assert_eq!(exec(&mut doc, "equation.convert", json!({ "to": "linear", "all": true })), json!({ "converted": 2 }));
    let mut reopened = assert_equations_survive_save_and_reopen(&mut doc, &[(0, 0), (1, 0)]);
    exec(&mut reopened, "equation.convert", json!({ "to": "professional", "all": true }));
    let nodes = |index: usize, doc: &mut DocDocument| objects(doc, "equation")[index]["math"]["nodes"][0]["kind"].clone();
    assert_eq!([nodes(0, &mut reopened), nodes(1, &mut reopened)], [json!("frac"), json!("script")]);
    assert_equations_survive_save_and_reopen(&mut reopened, &[(0, 0), (1, 0)]);
}

/// A new document with one picture, a red square of 40 pixels shown 60 points wide, after a
/// word; answers the picture's id too.
fn picture_document() -> (DocDocument, String) {
    let mut doc = one_line("Look ");
    let id = insert_object(&mut doc, "image.insert", json!({ "data": base64(&red_square(40)), "width": 60, "altText": "A red square" }));
    (doc, id)
}

#[test]
fn a_pictures_size_crop_text_and_border_survive_save_and_reopen() {
    let (mut doc, first) = picture_document();
    exec(&mut doc, "text.insert", json!({ "text": " and " }));
    let second = insert_object(&mut doc, "image.insert", json!({ "data": base64(&red_square(40)), "width": 60 }));
    exec(&mut doc, "image.size", json!({ "ids": [first], "width": 200, "height": 120, "lockAspect": false }));
    exec(&mut doc, "image.size", json!({ "ids": [first], "scale": 0.5 }));
    exec(&mut doc, "image.crop", json!({ "ids": [first], "left": 0.125, "top": 0.25, "bottom": 0.05 }));
    exec(&mut doc, "image.altText", json!({ "ids": [first], "text": "The square, \"cropped\" & framed" }));
    exec(&mut doc, "image.border", json!({ "ids": [first], "color": { "rgb": "#1F4E79" }, "width": 2.25 }));
    exec(&mut doc, "image.size", json!({ "ids": [second], "height": 30 }));
    exec(&mut doc, "image.border", json!({ "ids": [second], "color": { "theme": "accent2" } }));
    let seen = object(&mut doc, &first);
    assert_eq!([seen["width"].clone(), seen["height"].clone()], [json!(100.0), json!(60.0)], "{seen}");
    let crop = ["left", "top", "right", "bottom"].map(|side| seen["crop"][side].as_f64().unwrap_or(0.0));
    assert_eq!(crop, [0.125, 0.25, 0.0, 0.05], "{seen}");
    assert_eq!(seen["altText"], json!("The square, \"cropped\" & framed"));
    assert_eq!((seen["stroke"]["color"].clone(), seen["stroke"]["width"].clone()), (json!({ "rgb": "#1F4E79" }), json!(2.25)), "{seen}");
    let seen = object(&mut doc, &second);
    assert_eq!([seen["width"].clone(), seen["height"].clone()], [json!(30.0), json!(30.0)], "the other side follows: {seen}");
    assert_eq!((seen["stroke"]["color"].clone(), seen["stroke"]["width"].clone()), (json!({ "theme": "accent2" }), json!(1.0)), "{seen}");
    assert_survives_save_and_reopen(&mut doc);
}

/// Artistic effects, picture styles, Remove Background, Compress and Change Picture replace the
/// picture itself: the file holds the changed pixels.
#[test]
fn changed_pixels_of_a_picture_survive_save_and_reopen() {
    // The pixels saved after `command`, of the 40 by 40 picture: red from 10 to 30, white around.
    let after = |command: &str, params: Value| {
        let (mut doc, id) = picture_document();
        let mut params = params;
        params["ids"] = json!([id]);
        let before = object(&mut doc, &id);
        exec(&mut doc, command, params);
        let seen = object(&mut doc, &id);
        assert_ne!(seen["media"], before["media"], "{command}: a new picture");
        assert_eq!([&seen["width"], &seen["altText"]], [&before["width"], &before["altText"]], "{command}: {seen}");
        assert_survives_save_and_reopen(&mut doc);
        saved_pixels(&mut doc)
    };
    let at = |picture: &image::RgbaImage, x: u32, y: u32| picture.get_pixel(x, y).0;
    let effect = |effect: &str| after("image.effects", json!({ "effect": effect }));
    let invert = effect("invert");
    assert_eq!([at(&invert, 20, 20), at(&invert, 0, 0)], [[55, 225, 225, 255], [0, 0, 0, 255]]);
    let posterize = effect("posterize");
    assert_eq!([at(&posterize, 20, 20), at(&posterize, 0, 0)], [[255, 0, 0, 255], WHITE]);
    // Blurred, the red runs into the white; sharpened, the edge is darker than the red.
    assert!((31..255).contains(&at(&effect("blur"), 10, 20)[1]));
    assert!(at(&effect("sharpen"), 10, 20)[1] < RED[1]);
    // Three blocks a side: the outer third takes the margin's white.
    let pixelate = effect("pixelate");
    assert_eq!([at(&pixelate, 11, 20), at(&pixelate, 20, 20)], [WHITE, RED]);

    let cut = after("image.removeBackground", json!({ "tolerance": 20 }));
    assert_eq!([at(&cut, 0, 0)[3], at(&cut, 9, 20)[3], at(&cut, 20, 20)[3]], [0, 0, 255]);
    assert_eq!(after("image.compress", json!({ "maxPixels": 32 })).dimensions(), (32, 32));

    let style = |style: &str| after("image.style", json!({ "style": style }));
    let framed = style("simpleFrame");
    assert_eq!((framed.dimensions(), at(&framed, 24, 24)), ((48, 48), RED));
    let framed = style("thickFrame");
    assert_eq!((framed.dimensions(), at(&framed, 0, 0), at(&framed, 3, 3)), ((60, 60), [40, 40, 40, 255], WHITE));
    let rounded = style("rounded");
    assert_eq!([at(&rounded, 0, 0)[3], at(&rounded, 20, 20)[3]], [0, 255]);
    let soft = style("softEdge");
    assert!(at(&soft, 0, 20)[3] < 100 && at(&soft, 20, 20)[3] == 255, "{:?}", at(&soft, 0, 20));
    let shadow = style("shadow");
    assert_eq!((shadow.dimensions(), at(&shadow, 20, 20)), ((48, 48), RED));
    assert!((1..=90).contains(&at(&shadow, 41, 41)[3]), "{:?}", at(&shadow, 41, 41));

    let blue = image::RgbaImage::from_pixel(8, 8, image::Rgba([20, 40, 200, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    blue.write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert_eq!(after("image.change", json!({ "data": base64(&png.into_inner()) })), blue);
}

#[test]
fn a_reset_picture_survives_save_and_reopen() {
    let (mut doc, id) = picture_document();
    let original = object(&mut doc, &id);
    exec(&mut doc, "image.crop", json!({ "ids": [id], "left": 0.25 }));
    exec(&mut doc, "image.effects", json!({ "ids": [id], "effect": "invert" }));
    exec(&mut doc, "image.style", json!({ "ids": [id], "style": "thickFrame" }));
    assert_eq!(saved_pixels(&mut doc).dimensions(), (60, 60));
    exec(&mut doc, "image.reset", json!({ "ids": [id] }));
    assert_eq!(object(&mut doc, &id), original);
    assert_eq!(saved_pixels(&mut doc), image::load_from_memory(&red_square(40)).unwrap().to_rgba8());
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn a_shapes_look_survives_save_and_reopen() {
    let mut doc = one_line("Shapes ");
    // Each command of the Shape Format tab acts on the shape just inserted, which is selected.
    let first = exec(&mut doc, "shape.insert", json!({ "kind": "rectangle", "width": 120, "height": 80 }))["id"].as_str().unwrap().to_owned();
    exec(&mut doc, "shape.change", json!({ "kind": "ellipse" }));
    exec(&mut doc, "shape.fill", json!({ "color": { "rgb": "#FFC000", "alpha": 0.5 } }));
    exec(&mut doc, "shape.outline", json!({ "color": { "theme": "accent2" }, "width": 2.25, "dash": "longDash" }));
    let effects = json!({
        "shadow": { "preset": "offsetBottom", "color": { "rgb": "#404040" }, "opacity": 0.5, "blur": 5, "distance": 4 },
        "glow": { "color": { "theme": "accent1" }, "size": 6, "opacity": 0.4 },
        "softEdge": 3,
    });
    exec(&mut doc, "shape.effects", effects);
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    let second = exec(&mut doc, "shape.insert", json!({ "kind": "star", "width": 60, "height": 60 }))["id"].as_str().unwrap().to_owned();
    exec(&mut doc, "shape.change", json!({ "preset": "hexagon" }));
    exec(&mut doc, "shape.fill", json!({ "color": null }));
    exec(&mut doc, "shape.outline", json!({ "color": { "rgb": "#C00000" }, "width": 3, "dash": "solid" }));
    exec(&mut doc, "shape.effects", json!({ "shadow": "offsetRight" }));
    exec(&mut doc, "shape.effects", json!({ "shadow": null }));
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    let third = exec(&mut doc, "shape.insert", json!({ "kind": "diamond", "width": 60, "height": 60 }))["id"].as_str().unwrap().to_owned();
    exec(&mut doc, "shape.outline", json!({ "color": null }));

    let seen = object(&mut doc, &first);
    assert_eq!(seen["geometry"]["preset"], json!("ellipse"), "{seen}");
    assert_eq!(seen["fill"]["color"], json!({ "rgb": "#FFC000", "alpha": 0.5 }), "{seen}");
    let stroke = |seen: &Value| [seen["stroke"]["color"].clone(), seen["stroke"]["width"].clone(), seen["stroke"]["dash"].clone()];
    assert_eq!(stroke(&seen), [json!({ "theme": "accent2" }), json!(2.25), json!("longDash")], "{seen}");
    let effects = &seen["effects"];
    let shadow = &effects["shadow"];
    assert_eq!([&shadow["blur"], &shadow["distance"], &shadow["angle"]].map(|number| number.as_f64().unwrap()), [5.0, 4.0, 90.0], "{seen}");
    assert_eq!(
        [&shadow["color"], &effects["glow"]["color"]],
        [&json!({ "rgb": "#404040", "alpha": 0.5 }), &json!({ "theme": "accent1", "alpha": 0.4 })]
    );
    assert_eq!([&effects["glow"]["size"], &effects["softEdge"]].map(|number| number.as_f64().unwrap()), [6.0, 3.0], "{seen}");
    let seen = object(&mut doc, &second);
    assert_eq!((seen["geometry"]["preset"].clone(), seen["fill"].clone()), (json!("hexagon"), json!({ "none": true })), "{seen}");
    assert_eq!(stroke(&seen), [json!({ "rgb": "#C00000" }), json!(3.0), Value::Null], "{seen}");
    assert!(seen["effects"]["shadow"].is_null(), "{seen}");
    let seen = object(&mut doc, &third);
    assert_eq!((seen["geometry"]["preset"].clone(), seen["stroke"]["none"].clone()), (json!("diamond"), json!(true)), "{seen}");
    let ids = json!({ "ids": [first, second, third] });
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", ids, "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

/// The objects of the body on their page, as `drawing.describe` answers them: the id, the frame
/// and how text wraps around each.
fn places(doc: &mut DocDocument) -> Vec<(String, [f64; 4], String)> {
    caret(doc, &[0], 0);
    let described = exec(doc, "drawing.describe", json!({}));
    let mut places: Vec<(String, [f64; 4], String)> = described["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|object| {
            let frame = ["x", "y", "width", "height"].map(|member| object["frame"][member].as_f64().unwrap());
            (object["id"].as_str().unwrap().to_owned(), frame, object["placement"]["wrap"].as_str().unwrap().to_owned())
        })
        .collect();
    places.sort_by(|a, b| a.0.cmp(&b.0));
    places
}

#[test]
fn wrapping_and_position_survive_save_and_reopen() {
    let mut doc = one_line("Text the objects are placed around.");
    let shape = |doc: &mut DocDocument| insert_object(doc, "shape.insert", json!({ "kind": "ellipse", "width": 60, "height": 40 }));
    // Each way text wraps, each at a place of its own.
    let wraps = ["square", "tight", "through", "topAndBottom", "behindText", "inFrontOfText"];
    let presets = ["topLeft", "top", "topRight", "left", "right", "bottomLeft"];
    let mut ids = Vec::new();
    for (wrap, preset) in wraps.iter().zip(presets) {
        let id = shape(&mut doc);
        exec(&mut doc, "arrange.wrap", json!({ "ids": [id], "wrap": wrap }));
        exec(&mut doc, "arrange.position", json!({ "ids": [id], "preset": preset }));
        exec(&mut doc, "select.collapse", json!({ "end": true }));
        ids.push(id);
    }
    let front = shape(&mut doc);
    exec(&mut doc, "arrange.bringForward", json!({ "ids": [front] }));
    exec(&mut doc, "arrange.position", json!({ "ids": [front], "x": 100, "y": 200 }));
    exec(&mut doc, "arrange.nudge", json!({ "ids": [front], "dx": 6, "dy": -2.5 }));
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    let back = shape(&mut doc);
    exec(&mut doc, "arrange.sendBackward", json!({ "ids": [back] }));
    exec(&mut doc, "arrange.position", json!({ "ids": [back], "preset": "bottomRight" }));
    exec(&mut doc, "arrange.align", json!({ "ids": [back], "value": "center" }));
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    // Moved and sized by its frame on the page, an object in line with the text floats.
    let moved = shape(&mut doc);
    exec(&mut doc, "arrange.bounds", json!({ "ids": [moved], "frame": { "x": 300, "y": 400, "width": 90, "height": 45 }, "page": 0 }));
    exec(&mut doc, "select.collapse", json!({ "end": true }));
    stack_all(&mut doc, &ids[1]);

    // The text is 468 by 648 points from (72, 72).
    let margin = json!(["margin", "margin"]);
    let expected = [(0.0, 0.0), (204.0, 0.0), (408.0, 0.0), (0.0, 304.0), (408.0, 304.0), (0.0, 608.0)];
    for ((id, wrap), (x, y)) in ids.iter().zip(wraps).zip(expected) {
        let float = object(&mut doc, id)["float"].clone();
        assert_eq!((float["wrap"].clone(), json!([float["horizontalFrom"], float["verticalFrom"]])), (json!(wrap), margin.clone()), "{float}");
        assert_eq!([float["x"].as_f64(), float["y"].as_f64()], [Some(x), Some(y)], "{wrap}: {float}");
    }
    let float = |doc: &mut DocDocument, id: &str| {
        let float = object(doc, id)["float"].clone();
        (float["wrap"].as_str().unwrap().to_owned(), float["x"].as_f64().unwrap(), float["y"].as_f64().unwrap())
    };
    assert_eq!(float(&mut doc, &front), ("inFrontOfText".to_owned(), 106.0, 197.5));
    assert_eq!(float(&mut doc, &back), ("behindText".to_owned(), 204.0, 608.0));
    let place = places(&mut doc).into_iter().find(|(id, ..)| *id == moved).unwrap();
    assert_eq!((place.1, place.2.as_str()), ([300.0, 400.0, 90.0, 45.0], "square"));
    let pane = exec(&mut doc, "arrange.selectionPane", json!({}));
    assert_eq!(pane.as_array().unwrap().len(), 9, "{pane}");
    let mut reopened =
        assert_reads_survive_save_and_reopen(&mut doc, &[("arrange.selectionPane", json!({}), ""), ("drawing.describe", json!({}), "")], &[]);
    assert_eq!(places(&mut reopened), places(&mut doc));
    assert_survives_save_and_reopen(&mut doc);

    // Wrapped where it stands, an object floats from its line; and it goes back in line.
    let mut doc = one_line("Two lines of text");
    exec(&mut doc, "text.lineBreak", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "and a shape " }));
    let id = shape(&mut doc);
    let before = places(&mut doc);
    exec(&mut doc, "arrange.wrap", json!({ "ids": [id], "wrap": "square" }));
    assert_eq!(object(&mut doc, &id)["float"]["verticalFrom"], json!("line"));
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({}), "")], &[]);
    assert_eq!(places(&mut reopened), places(&mut doc));
    assert_survives_save_and_reopen(&mut doc);
    exec(&mut doc, "arrange.wrap", json!({ "ids": [id], "wrap": "inline" }));
    assert_eq!(places(&mut doc), before);
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({}), "")], &[]);
    assert_eq!(object(&mut reopened, &id)["float"]["wrap"], json!("inline"));
}

#[test]
fn turned_objects_survive_save_and_reopen() {
    let (mut doc, picture) = picture_document();
    let shape = insert_object(&mut doc, "shape.insert", json!({ "kind": "arrow", "width": 100, "height": 50 }));
    let mirrored = insert_object(&mut doc, "shape.insert", json!({ "kind": "triangle", "width": 80, "height": 40 }));
    let boxed = insert_object(&mut doc, "shape.insert", json!({ "kind": "textBox", "width": 80, "height": 40 }));
    exec(&mut doc, "arrange.rotate", json!({ "ids": [picture], "direction": "right" }));
    exec(&mut doc, "arrange.rotation", json!({ "ids": [shape], "rotation": 30 }));
    exec(&mut doc, "arrange.rotate", json!({ "ids": [mirrored], "direction": "left" }));
    exec(&mut doc, "arrange.rotate", json!({ "ids": [mirrored], "direction": "flipHorizontal" }));
    exec(&mut doc, "arrange.rotate", json!({ "ids": [boxed], "direction": "flipVertical" }));
    exec(&mut doc, "arrange.rotation", json!({ "ids": [boxed], "rotation": 12.5, "flipH": true }));
    let spin = |doc: &mut DocDocument, id: &str| {
        let float = object(doc, id)["float"].clone();
        (float["rotation"].as_f64().unwrap_or(0.0), float["flipH"] == json!(true), float["flipV"] == json!(true))
    };
    assert_eq!(spin(&mut doc, &picture), (90.0, false, false));
    assert_eq!(spin(&mut doc, &shape), (30.0, false, false));
    assert_eq!(spin(&mut doc, &mirrored), (90.0, true, false), "a mirrored object turns the other way");
    assert_eq!(spin(&mut doc, &boxed), (12.5, true, true));
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({ "ids": [picture, shape, mirrored, boxed] }), "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn grouped_objects_survive_save_and_reopen() {
    // Two shapes at (100, 150) and (300, 200), selected one after the other and grouped.
    let group = |doc: &mut DocDocument| {
        let ids = [("roundedRectangle", 100, 150, 100, 50), ("ellipse", 300, 200, 60, 40)].map(|(kind, x, y, width, height)| {
            let id = insert_object(doc, "shape.insert", json!({ "kind": kind, "width": width, "height": height }));
            exec(doc, "arrange.bounds", json!({ "ids": [id], "frame": { "x": x, "y": y }, "page": 0 }));
            caret_at_end(doc, 0);
            id
        });
        // A third shape beside them, so the group has a place in the stack.
        let third = insert_object(doc, "shape.insert", json!({ "kind": "star", "width": 40, "height": 40 }));
        exec(doc, "arrange.bounds", json!({ "ids": [third], "frame": { "x": 200, "y": 500 }, "page": 0 }));
        exec(doc, "select.objects", json!({ "index": 0 }));
        assert!(doc.execute("arrange.group", json!({})).is_err(), "one object is no group");
        exec(doc, "select.addObject", json!({ "index": 1 }));
        exec(doc, "arrange.group", json!({}));
        (ids, third)
    };
    let mut doc = one_line("Grouped");
    let (ids, third) = group(&mut doc);
    exec(&mut doc, "arrange.nudge", json!({ "dx": 20, "dy": 10 }));
    stack_all(&mut doc, &third);
    let pane = exec(&mut doc, "arrange.selectionPane", json!({}));
    let kinds: Vec<&Value> = pane.as_array().unwrap().iter().map(|object| &object["kind"]).collect();
    assert!(kinds.len() == 2 && kinds.contains(&&json!("group")), "{pane}");
    let grouped = objects(&mut doc, "group")[0].clone();
    let members: Vec<Value> =
        grouped["children"].as_array().unwrap().iter().map(|child| json!([child["object"]["uid"], child["x"], child["y"]])).collect();
    assert_eq!(members, [json!([ids[0], 0.0, 0.0]), json!([ids[1], 200.0, 50.0])], "{grouped}");
    assert_eq!([grouped["width"].clone(), grouped["height"].clone()], [json!(260.0), json!(90.0)], "{grouped}");
    let place = places(&mut doc).into_iter().find(|(id, ..)| json!(id) == grouped["uid"]).unwrap();
    assert_eq!(place.1, [120.0, 160.0, 260.0, 90.0]);
    let mut reopened = assert_reads_survive_save_and_reopen(
        &mut doc,
        &[("arrange.selectionPane", json!({}), ""), ("drawing.describe", json!({ "ids": [ids[0], ids[1], third] }), "")],
        &[],
    );
    assert_survives_save_and_reopen(&mut doc);

    // Ungrouped, in the reopened document too, the members are where the group showed them.
    for doc in [&mut doc, &mut reopened] {
        exec(doc, "arrange.ungroup", json!({ "ids": [grouped["uid"]] }));
        assert_eq!(exec(doc, "arrange.selectionPane", json!({})).as_array().unwrap().len(), 3);
        let places = places(doc);
        let frame = |id: &str| places.iter().find(|(found, ..)| found == id).unwrap().1;
        assert_eq!([frame(&ids[0]), frame(&ids[1])], [[120.0, 160.0, 100.0, 50.0], [320.0, 210.0, 60.0, 40.0]]);
        stack_all(doc, &third);
        assert_survives_save_and_reopen(doc);
    }
}

/// Draws an object on the page of a document with one paragraph and puts the caret back at the
/// end of the text; answers the object's id.
fn draw(doc: &mut DocDocument, params: Value) -> String {
    let answer = exec(doc, "drawing.insert", params);
    caret_at_end(doc, 0);
    answer["id"].as_str().unwrap_or_else(|| panic!("{answer}")).to_owned()
}

/// What `drawing.describe` answers for the object `id`.
fn described(doc: &mut DocDocument, id: &str) -> Value {
    exec(doc, "drawing.describe", json!({ "ids": [id] }))["objects"][0].clone()
}

/// The described frame of the object `id`: its corner and its size, to a thousandth of a point.
fn frame(doc: &mut DocDocument, id: &str) -> [f64; 4] {
    let object = described(doc, id);
    ["x", "y", "width", "height"].map(|member| (object["frame"][member].as_f64().unwrap() * 1000.0).round() / 1000.0)
}

#[test]
fn drawn_objects_survive_save_and_reopen() {
    let folder = folder("drawing");
    let path = folder.join("square.png");
    std::fs::write(&path, red_square(40)).unwrap();
    let mut doc = one_line("A page of drawings.");
    let words = json!({
        "paragraphs": [
            { "align": "left", "runs": [{ "text": "Plan", "bold": true, "fontSize": 14, "color": { "rgb": "#C00000" } }, { "text": " ahead" }] },
            { "align": "right", "runs": [{ "text": "in two lines", "italic": true }] },
        ],
        "verticalAlign": "bottom",
        "insets": { "left": 9, "top": 4.5, "right": 9, "bottom": 4.5 },
    });
    let boxed = draw(
        &mut doc,
        json!({
            "kind": "textBox", "frame": { "x": 100, "y": 120, "width": 160, "height": 80 }, "placement": { "page": "page:1", "wrap": "square" },
            "fill": { "color": { "rgb": "#FFF2CC" } }, "stroke": { "color": { "rgb": "#7F6000" }, "width": 1.5 }, "text": words,
        }),
    );
    let oval = draw(
        &mut doc,
        json!({
            "geometry": { "preset": "ellipse" }, "frame": { "x": 300, "y": 120, "width": 140, "height": 70 },
            "placement": { "wrap": "inFrontOfText" }, "text": "First",
        }),
    );
    let corner = draw(
        &mut doc,
        json!({
            "geometry": { "preset": "roundRect", "adjust": { "adj": 25000 } },
            "frame": { "x": 100, "y": 300, "width": 120, "height": 60, "rotation": 90, "flipH": true }, "fill": { "none": true },
        }),
    );
    let picture = draw(
        &mut doc,
        json!({
            "kind": "picture", "picture": { "path": path.to_str().unwrap(), "description": "A red square" },
            "frame": { "x": 300, "y": 300, "width": 80 }, "placement": { "wrap": "tight" },
        }),
    );
    std::fs::remove_dir_all(&folder).unwrap();
    let art = draw(
        &mut doc,
        json!({ "kind": "textBox", "frame": { "x": 100, "y": 500, "width": 200, "height": 60 }, "text": "Harbour", "warp": "textArchUp" }),
    );
    let gone = draw(&mut doc, json!({ "geometry": { "preset": "rect" }, "frame": { "x": 400, "y": 600, "width": 50, "height": 50 } }));
    let line = draw(&mut doc, json!({ "geometry": { "preset": "line" }, "frame": { "x": 300, "y": 600, "width": 150, "height": 40 } }));

    exec(&mut doc, "drawing.transform", json!({ "ids": [oval], "dx": 20, "dy": 10, "rotateBy": 45, "flipV": true }));
    exec(&mut doc, "drawing.transform", json!({ "ids": [picture], "frame": { "x": 320, "y": 330, "width": 100, "height": 50 } }));
    exec(&mut doc, "drawing.text", json!({ "ids": [oval], "text": "Second\nThird" }));
    exec(&mut doc, "drawing.text", json!({ "ids": [art], "warp": { "preset": "textWave1", "adjust": { "adj1": 15000 } } }));
    let gradient = json!({
        "gradient": {
            "stops": [{ "position": 0, "color": { "rgb": "#FFFFFF" } }, { "position": 1, "color": { "theme": "accent1" } }],
            "angle": 45,
        }
    });
    exec(&mut doc, "drawing.format", json!({ "ids": [oval], "fill": gradient, "stroke": { "none": true } }));
    exec(&mut doc, "drawing.format", json!({ "ids": [corner], "geometry": { "preset": "hexagon" }, "placement": { "wrap": "topAndBottom" } }));
    let effects = json!({
        "shadow": { "color": { "rgb": "#404040", "alpha": 0.5 }, "blur": 5, "distance": 4, "angle": 90 },
        "glow": { "color": { "rgb": "#C00000", "alpha": 0.4 }, "size": 6 },
        "softEdge": 2,
    });
    exec(&mut doc, "drawing.format", json!({ "ids": [boxed], "effects": effects }));
    exec(&mut doc, "drawing.format", json!({ "ids": [picture], "picture": { "description": "The square, moved" } }));
    exec(&mut doc, "drawing.format", json!({ "ids": [line], "stroke": { "color": { "rgb": "#1F4E79" }, "width": 3, "dash": "dash" } }));
    exec(&mut doc, "drawing.arrange", json!({ "ids": [boxed], "order": "front" }));
    exec(&mut doc, "drawing.arrange", json!({ "ids": [line], "order": "back" }));
    exec(&mut doc, "drawing.arrange", json!({ "ids": [oval], "order": "forward" }));
    exec(&mut doc, "drawing.arrange", json!({ "ids": [art], "order": "backward" }));
    exec(&mut doc, "drawing.delete", json!({ "ids": [gone] }));

    let seen = described(&mut doc, &boxed);
    let text = &seen["text"];
    let run = &text["paragraphs"][0]["runs"][0];
    assert_eq!(
        [&run["text"], &run["bold"], &run["fontSize"], &run["color"]],
        [&json!("Plan"), &json!(true), &json!(14.0), &json!({ "rgb": "#C00000" })],
        "{seen}"
    );
    assert_eq!([&text["paragraphs"][1]["align"], &text["paragraphs"][1]["runs"][0]["italic"]], [&json!("right"), &json!(true)], "{seen}");
    let insets = ["left", "top", "right", "bottom"].map(|side| text["insets"][side].as_f64().unwrap_or(-1.0));
    assert_eq!((text["verticalAlign"].clone(), insets), (json!("bottom"), [9.0, 4.5, 9.0, 4.5]), "{seen}");
    assert_eq!([&seen["fill"]["color"], &seen["stroke"]["width"]], [&json!({ "rgb": "#FFF2CC" }), &json!(1.5)], "{seen}");
    assert_eq!((frame(&mut doc, &boxed), seen["placement"]["wrap"].clone()), ([100.0, 120.0, 160.0, 80.0], json!("square")));
    let effects = &seen["effects"];
    let numbers =
        [&effects["shadow"]["blur"], &effects["shadow"]["distance"], &effects["shadow"]["angle"], &effects["glow"]["size"], &effects["softEdge"]];
    assert_eq!(numbers.map(|number| number.as_f64().unwrap_or(-1.0)), [5.0, 4.0, 90.0, 6.0, 2.0], "{seen}");
    assert_eq!(
        [&effects["shadow"]["color"], &effects["glow"]["color"]],
        [&json!({ "rgb": "#404040", "alpha": 0.5 }), &json!({ "rgb": "#C00000", "alpha": 0.4 })]
    );

    let seen = described(&mut doc, &oval);
    assert_eq!((frame(&mut doc, &oval), seen["frame"]["rotation"].clone()), ([320.0, 130.0, 140.0, 70.0], json!(45.0)), "{seen}");
    assert_eq!([&seen["frame"]["flipV"], &seen["stroke"]["none"]], [&json!(true), &json!(true)], "{seen}");
    assert_eq!(seen["fill"]["gradient"]["stops"][1]["color"], json!({ "theme": "accent1" }), "{seen}");
    let lines: Vec<&Value> = seen["text"]["paragraphs"].as_array().unwrap().iter().map(|line| &line["runs"][0]["text"]).collect();
    assert_eq!(lines, [&json!("Second"), &json!("Third")], "{seen}");

    let seen = described(&mut doc, &corner);
    assert_eq!([&seen["geometry"]["preset"], &seen["placement"]["wrap"]], [&json!("hexagon"), &json!("topAndBottom")], "{seen}");
    assert_eq!([&seen["frame"]["rotation"], &seen["frame"]["flipH"]], [&json!(90.0), &json!(true)], "{seen}");
    let seen = described(&mut doc, &picture);
    assert_eq!((frame(&mut doc, &picture), seen["picture"]["description"].clone()), ([320.0, 330.0, 100.0, 50.0], json!("The square, moved")));
    assert_eq!(seen["placement"]["wrap"], json!("tight"), "{seen}");
    let seen = described(&mut doc, &art);
    assert_eq!(
        [&seen["text"]["warp"]["preset"], &seen["text"]["paragraphs"][0]["runs"][0]["text"]],
        [&json!("textWave1"), &json!("Harbour")],
        "{seen}"
    );
    let seen = described(&mut doc, &line);
    assert_eq!([&seen["stroke"]["width"], &seen["stroke"]["dash"]], [&json!(3.0), &json!("dash")], "{seen}");

    // Listed from the bottom of the stack to its top.
    let stack = |doc: &mut DocDocument| -> Vec<String> {
        caret(doc, &[0], 0);
        let all = exec(doc, "drawing.describe", json!({}));
        all["objects"].as_array().unwrap().iter().map(|object| object["id"].as_str().unwrap().to_owned()).collect()
    };
    let order = [&line, &corner, &oval, &art, &picture, &boxed].map(Clone::clone);
    assert_eq!(stack(&mut doc), order);
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({ "ids": order }), "")], &[]);
    assert_eq!(stack(&mut reopened), order);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn connected_shapes_survive_save_and_reopen() {
    let mut doc = one_line("Steps");
    let shape = |doc: &mut DocDocument, x: i32, y: i32| {
        draw(doc, json!({ "geometry": { "preset": "roundRect" }, "frame": { "x": x, "y": y, "width": 100, "height": 60 } }))
    };
    let (first, second, third) = (shape(&mut doc, 100, 150), shape(&mut doc, 350, 150), shape(&mut doc, 400, 350));
    let bent = json!({ "from": first, "to": second, "fromSite": 3, "toSite": 1, "geometry": { "preset": "bentConnector3" } });
    let connector = exec(&mut doc, "drawing.connect", bent)["id"].as_str().unwrap().to_owned();
    caret_at_end(&mut doc, 0);
    let ends = |doc: &mut DocDocument, id: &str| described(doc, id)["connection"].clone();
    let to = |id: &str, site: u32| json!({ "id": id, "site": site });
    assert_eq!(ends(&mut doc, &connector), json!({ "start": to(&first, 3), "end": to(&second, 1) }));
    // Its second end moved to the third shape; and a plain line joined to two shapes.
    exec(&mut doc, "drawing.reconnect", json!({ "ids": [connector], "end": "end", "to": third, "site": 1 }));
    let line = draw(&mut doc, json!({ "geometry": { "preset": "line" }, "frame": { "x": 200, "y": 500, "width": 100, "height": 40 } }));
    exec(&mut doc, "drawing.reconnect", json!({ "ids": [line], "end": "start", "to": second, "site": 2 }));
    exec(&mut doc, "drawing.reconnect", json!({ "ids": [line], "end": "end", "to": third, "site": 0 }));
    stack_all(&mut doc, &second);
    assert_eq!(ends(&mut doc, &connector), json!({ "start": to(&first, 3), "end": to(&third, 1) }));
    assert_eq!(ends(&mut doc, &line), json!({ "start": to(&second, 2), "end": to(&third, 0) }));
    assert_eq!(frame(&mut doc, &connector), [200.0, 180.0, 200.0, 200.0], "from the first shape's right side to the third one's left side");
    assert_eq!(frame(&mut doc, &line), [400.0, 210.0, 50.0, 140.0]);
    let all = json!({ "ids": [first, second, third, connector, line] });
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", all, "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
    // The connectors still follow the shape they are joined to.
    exec(&mut reopened, "drawing.transform", json!({ "ids": [third], "dy": 50 }));
    assert_eq!(frame(&mut reopened, &connector), [200.0, 180.0, 200.0, 250.0]);
    assert_eq!(frame(&mut reopened, &line), [400.0, 210.0, 50.0, 190.0]);
}

#[test]
fn drawing_groups_survive_save_and_reopen() {
    let mut doc = one_line("Groups");
    let shape = |doc: &mut DocDocument, preset: &str, x: i32| {
        draw(doc, json!({ "geometry": { "preset": preset }, "frame": { "x": x, "y": 200, "width": 80, "height": 60 }, "text": preset }))
    };
    let ids = [("ellipse", 100), ("hexagon", 220), ("diamond", 340), ("triangle", 460)].map(|(preset, x)| shape(&mut doc, preset, x));
    let group = |doc: &mut DocDocument, members: &[String]| exec(doc, "drawing.group", json!({ "ids": members }))["id"].as_str().unwrap().to_owned();
    let kept = group(&mut doc, &ids[..2]);
    let split = group(&mut doc, &ids[2..]);
    exec(&mut doc, "drawing.transform", json!({ "ids": [kept], "dy": 40 }));
    exec(&mut doc, "drawing.transform", json!({ "ids": [split], "dx": -20 }));
    assert_eq!(exec(&mut doc, "drawing.ungroup", json!({ "ids": [split] })), json!({ "ids": [ids[2], ids[3]] }));
    stack_all(&mut doc, &ids[2]);
    let seen = described(&mut doc, &kept);
    assert_eq!((seen["kind"].clone(), seen["members"].clone()), (json!("group"), json!([ids[0], ids[1]])), "{seen}");
    assert_eq!(frame(&mut doc, &kept), [100.0, 240.0, 200.0, 60.0]);
    assert_eq!([frame(&mut doc, &ids[2]), frame(&mut doc, &ids[3])], [[320.0, 200.0, 80.0, 60.0], [440.0, 200.0, 80.0, 60.0]]);
    let all = json!({ "ids": [kept, ids[0], ids[1], ids[2], ids[3]] });
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", all, "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

/// The text of the package's `word/document.xml`.
fn document_xml(package: &[u8]) -> String {
    let mut xml = String::new();
    zip::ZipArchive::new(Cursor::new(package)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    xml
}

/// The file `package` with a group as its text: `shape:1`, of `members`.
fn with_group(package: &[u8], members: &str) -> Vec<u8> {
    let body = format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="1270000"/><wp:docPr id="1" name="Plan"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="1270000" cy="1270000"/></a:xfrm></wpg:grpSpPr>{members}</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    );
    let mut parts = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..parts.len() {
        let mut part = parts.by_index(i).unwrap();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        if part.name() == "word/document.xml" {
            bytes = format!(
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#
            )
            .into_bytes();
        }
        out.start_file(part.name(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// A file's group whose shapes have no ids, most of them in groups inside it: once the file is open,
/// each has one, which `drawing.describe` lists and `drawing.ungroup` answers, and which the file has once
/// they are saved.
// regressions/issue-ungroup-unnumbered-shapes
#[test]
fn a_files_unnumbered_grouped_shapes_have_ids_once_it_is_open() {
    let shape = r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="127000" cy="127000"/></a:xfrm><a:prstGeom prst="rect"/></wps:spPr><wps:bodyPr/></wps:wsp>"#;
    let inner = format!("<wpg:grpSp>{}</wpg:grpSp>", shape.repeat(20));
    let file = with_group(&new_document().save(None).unwrap(), &format!("{}{shape}", inner.repeat(2)));
    let mut doc = DocDocument::open(NAME, &file).unwrap();
    let ids_of = |value: &Value| -> Vec<String> { serde_json::from_value(value.clone()).unwrap() };
    let group = described(&mut doc, "shape:1");
    let members = ids_of(&group["members"]);
    assert_eq!((group["kind"].clone(), members.len()), (json!("group"), 41), "{group}");
    let freed = ids_of(&exec(&mut doc, "drawing.ungroup", json!({ "ids": ["shape:1"] }))["ids"]);
    assert_eq!(freed, members, "as the group listed them");
    let named = |doc: &mut DocDocument| -> Vec<(String, String)> {
        let objects = exec(doc, "drawing.describe", json!({ "ids": freed }));
        objects["objects"].as_array().unwrap().iter().map(|o| [&o["id"], &o["kind"]].map(|v| v.as_str().unwrap().to_owned()).into()).collect()
    };
    let shapes: Vec<(String, String)> = freed.iter().map(|id| (id.clone(), "shape".to_owned())).collect();
    assert_eq!(named(&mut doc), shapes, "each names a shape of the document");
    let mut reopened = DocDocument::open(NAME, &doc.save(None).unwrap()).unwrap();
    assert_eq!(named(&mut reopened), shapes);
}

/// A document opened from a file whose group, `shape:1`, has a chart and a rectangle, both named `shape:2`.
fn chart_and_rectangle_grouped() -> DocDocument {
    let mut charted = new_document();
    exec(&mut charted, "drawing.insert", json!({ "kind": "chart", "chart": { "kind": "line" } }));
    let package = charted.save(None).unwrap();
    let xml = document_xml(&package);
    let graphic = &xml[xml.find("<a:graphic").unwrap()..xml.find("</a:graphic>").unwrap() + "</a:graphic>".len()];
    let size = r#"<a:off x="0" y="0"/><a:ext cx="635000" cy="635000"/>"#;
    let members = format!(
        r#"<wpg:graphicFrame><wpg:cNvPr id="2" name="Chart"/><wpg:cNvFrPr/><wpg:xfrm>{size}</wpg:xfrm>{graphic}</wpg:graphicFrame><wps:wsp><wps:cNvPr id="2" name="Box"/><wps:cNvSpPr/><wps:spPr><a:xfrm>{size}</a:xfrm><a:prstGeom prst="rect"/></wps:spPr><wps:bodyPr/></wps:wsp>"#
    );
    DocDocument::open(NAME, &with_group(&package, &members)).unwrap()
}

/// The kinds of the objects `ids` name.
fn kinds(doc: &mut DocDocument, ids: &Value) -> Vec<Value> {
    let objects = exec(doc, "drawing.describe", json!({ "ids": ids }));
    objects["objects"].as_array().unwrap().iter().map(|o| o["kind"].clone()).collect()
}

/// A file's group of a chart and a rectangle with one id: `drawing.ungroup` answers two, and the second is
/// the rectangle's. It was the chart's, so deleting the rectangle by it deleted the chart.
// regressions/issue-ungroup-unnumbered-shapes
#[test]
fn ungrouping_a_chart_and_a_shape_of_one_id_answers_each_its_own() {
    let mut doc = chart_and_rectangle_grouped();
    let freed = exec(&mut doc, "drawing.ungroup", json!({ "ids": ["shape:1"] }))["ids"].clone();
    assert_eq!(kinds(&mut doc, &freed), [json!("chart"), json!("shape")], "{freed}");
    exec(&mut doc, "drawing.delete", json!({ "ids": [freed[1]] }));
    assert_eq!(kinds(&mut doc, &json!([freed[0]])), [json!("chart")]);
    assert!(doc.execute("drawing.describe", json!({ "ids": [freed[1]] })).is_err(), "the rectangle is gone");
}

/// A pasted group named its chart by an id the saved file does not have: once the file was opened again, that
/// id could go to another chart as groups were ungrouped, and deleting by it deleted that one.
// regressions/issue-ungroup-unnumbered-shapes
#[test]
fn a_pasted_groups_chart_has_no_id_until_it_is_ungrouped() {
    let mut doc = chart_and_rectangle_grouped();
    select(&mut doc, &[0], 0, 1);
    exec(&mut doc, "edit.copy", json!({}));
    caret(&mut doc, &[0], 1);
    exec(&mut doc, "edit.paste", json!({}));
    let groups = |doc: &mut DocDocument| -> Vec<Value> {
        let objects = exec(doc, "drawing.describe", json!({}))["objects"].clone();
        objects.as_array().unwrap().iter().filter(|o| o["kind"] == "group").cloned().collect()
    };
    let mut told = Vec::new();
    for group in groups(&mut doc) {
        assert_eq!(kinds(&mut doc, &group["members"]), [json!("shape")], "the rectangle alone: {group}");
        told.extend(group["members"].as_array().unwrap().iter().chain([&group["id"]]).cloned());
    }
    assert_eq!(told.len(), 4, "{told:?}");
    let mut reopened = DocDocument::open(NAME, &doc.save(None).unwrap()).unwrap();
    let mut charts = Vec::new();
    for group in groups(&mut reopened) {
        let freed = exec(&mut reopened, "drawing.ungroup", json!({ "ids": [group["id"]] }))["ids"].clone();
        assert_eq!(kinds(&mut reopened, &freed), [json!("chart"), json!("shape")], "{freed}");
        charts.push(freed[0].clone());
    }
    assert!(charts.len() == 2 && charts[0] != charts[1], "{charts:?}");
    assert!(charts.iter().all(|chart| !told.contains(chart)), "{charts:?} are new, not of {told:?}");
}

#[test]
fn changed_charts_survive_save_and_reopen() {
    let mut doc = one_line("Charts ");
    let chart = exec(&mut doc, "drawing.insert", json!({ "kind": "chart", "frame": { "width": 320, "height": 200 }, "chart": { "kind": "line" } }));
    let chart = chart["id"].as_str().unwrap().to_owned();
    let change = json!({
        "ids": [chart], "kind": "column", "title": "Fish landed", "legend": "right", "categories": ["Cod", "Herring", "Sole"],
        "series": [{ "name": "2030", "values": [12, 30.5, 4], "color": { "rgb": "#1F4E79" } }, { "name": "2031", "values": [15, 28, 6] }],
        "labels": { "value": true }, "axes": [{ "id": 1, "title": "Fish" }, { "id": 2, "title": "Tonnes", "min": 0, "max": 40, "major": 10 }],
    });
    exec(&mut doc, "drawing.chart", change);
    exec(
        &mut doc,
        "drawing.chart",
        json!({ "ids": [chart], "seriesFormat": [{ "index": 1, "color": { "rgb": "#C00000" }, "trendline": { "kind": "linear" } }] }),
    );
    let seen = described(&mut doc, &chart)["chart"].clone();
    assert_eq!([&seen["kind"], &seen["title"], &seen["legend"]], [&json!("column"), &json!("Fish landed"), &json!("right")], "{seen}");
    assert_eq!((seen["categories"].clone(), seen["labels"]["value"].clone()), (json!(["Cod", "Herring", "Sole"]), json!(true)), "{seen}");
    let series = |index: usize| [&seen["series"][index]["name"], &seen["series"][index]["values"], &seen["series"][index]["color"]].map(Clone::clone);
    assert_eq!(series(0), [json!("2030"), json!([12.0, 30.5, 4.0]), json!({ "rgb": "#1F4E79" })], "{seen}");
    assert_eq!(series(1), [json!("2031"), json!([15.0, 28.0, 6.0]), json!({ "rgb": "#C00000" })], "{seen}");
    let axis = seen["axes"].as_array().unwrap().iter().find(|axis| axis["id"] == json!(2)).unwrap().clone();
    assert_eq!([&axis["title"], &axis["max"], &axis["major"]], [&json!("Tonnes"), &json!(40.0), &json!(10.0)], "{seen}");
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({ "ids": [chart] }), "")], &[]);
    assert_survives_with_markup(&mut doc, "kept");
}

/// The ink of the body: each stroke's tool, colour, width and points, by the object's id.
fn strokes(doc: &mut DocDocument) -> Vec<(String, Value)> {
    caret(doc, &[0], 0);
    let described = exec(doc, "drawing.describe", json!({}));
    let mut strokes: Vec<(String, Value)> = described["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|object| {
            let stroke = &object["ink"][0];
            let points: Vec<[f64; 2]> = stroke["points"]
                .as_array()
                .unwrap()
                .iter()
                .map(|point| [0usize, 1].map(|axis| (point[axis].as_f64().unwrap() * 100.0).round() / 100.0))
                .collect();
            (object["id"].as_str().unwrap().to_owned(), json!([stroke["tool"], stroke["color"], stroke["width"], points]))
        })
        .collect();
    strokes.sort_by_key(|(id, _)| id.clone());
    strokes
}

#[test]
fn ink_drawn_and_erased_survives_save_and_reopen() {
    let mut doc = one_line("Ink is drawn over this line.");
    let page = json!({ "page": "page:1" });
    let drawn = exec(
        &mut doc,
        "drawing.ink",
        json!({
            "placement": page,
            "strokes": [
                { "tool": "pen", "color": { "rgb": "#C00000" }, "width": 2, "points": [[100, 100], [150, 130], [200, 100]] },
                { "tool": "pencil", "color": { "rgb": "#404040" }, "width": 1, "points": [[100, 200], [200, 200]] },
                { "tool": "highlighter", "color": { "rgb": "#FFFF00" }, "width": 12, "points": [[100, 300], [300, 300]] },
                { "tool": "pen", "color": { "rgb": "#1F4E79" }, "width": 3, "points": [[100, 400], [200, 400]] },
                { "tool": "pen", "color": { "rgb": "#1F4E79" }, "width": 3, "points": [[100, 450], [200, 450]] },
            ],
        }),
    );
    let ids: Vec<String> = serde_json::from_value(drawn["ids"].clone()).unwrap();
    assert_eq!(ids.len(), 5, "{drawn}");
    // One stroke erased along a path, another at a point.
    let erased = exec(&mut doc, "drawing.erase", json!({ "placement": page, "path": [[150, 380], [150, 420]] }));
    assert_eq!(erased["erased"], json!(1), "{erased}");
    let erased = exec(&mut doc, "drawing.erase", json!({ "placement": page, "x": 150, "y": 452, "radius": 4 }));
    assert_eq!(erased["erased"], json!(1), "{erased}");
    let left = strokes(&mut doc);
    let expected = [
        json!(["pen", { "rgb": "#C00000" }, 2.0, [[100.0, 100.0], [150.0, 130.0], [200.0, 100.0]]]),
        json!(["pencil", { "rgb": "#404040" }, 1.0, [[100.0, 200.0], [200.0, 200.0]]]),
        json!(["highlighter", { "rgb": "#FFFF00" }, 12.0, [[100.0, 300.0], [300.0, 300.0]]]),
    ];
    assert_eq!(left.iter().map(|(_, stroke)| stroke.clone()).collect::<Vec<_>>(), expected, "{left:?}");
    stack_all(&mut doc, &left[2].0);
    let mut reopened =
        assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({ "ids": [left[0].0, left[1].0, left[2].0] }), "")], &[]);
    assert_eq!(strokes(&mut reopened), left);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn ink_of_each_pen_survives_save_and_reopen() {
    let mut doc = one_line("Ink is drawn over this line.");
    // A pen picked up with its colour and width draws with them; `ink.stroke` can also name them.
    let stroke = |doc: &mut DocDocument, y: u32, more: Value| {
        let mut params = json!({ "page": 0, "points": [[100, y], [200, y]] });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        exec(doc, "ink.stroke", params)["id"].as_str().unwrap().to_owned()
    };
    exec(&mut doc, "ink.pen", json!({ "color": { "rgb": "#C00000" }, "width": 2 }));
    let pen = stroke(&mut doc, 150, json!({}));
    exec(&mut doc, "ink.pencil", json!({ "color": { "rgb": "#404040" }, "width": 1.5 }));
    assert_eq!(exec(&mut doc, "ink.state", json!({})), json!({ "tool": "pencil", "color": { "rgb": "#404040" }, "width": 1.5 }));
    stroke(&mut doc, 200, json!({}));
    exec(&mut doc, "ink.highlighter", json!({ "color": { "rgb": "#00FF00" }, "width": 14 }));
    stroke(&mut doc, 250, json!({}));
    stroke(&mut doc, 300, json!({ "tool": "pen", "color": { "rgb": "#1F4E79" }, "width": 4 }));
    // Two more, erased again: by the eraser at a point and by its command.
    stroke(&mut doc, 350, json!({}));
    stroke(&mut doc, 400, json!({}));
    exec(&mut doc, "ink.eraser", json!({ "page": 0, "x": 150, "y": 350 }));
    exec(&mut doc, "ink.erase", json!({ "page": 0, "x": 150, "y": 400 }));
    // The tool in use is the editor's, not the document's.
    exec(&mut doc, "ink.eraser", json!({}));
    assert_eq!(exec(&mut doc, "ink.state", json!({}))["tool"], json!("eraser"));
    assert_eq!(exec(&mut doc, "ink.shape", json!({ "preset": "ellipse" })), json!({ "shape": "ellipse" }));
    assert_eq!(exec(&mut doc, "ink.select", json!({}))["mode"], json!("select"));
    let left = strokes(&mut doc);
    let line = |tool: &str, color: &str, width: f64, y: f64| json!([tool, { "rgb": color }, width, [[100.0, y], [200.0, y]]]);
    let expected = [
        line("pen", "#C00000", 2.0, 150.0),
        line("pencil", "#404040", 1.5, 200.0),
        line("highlighter", "#00FF00", 14.0, 250.0),
        line("pen", "#1F4E79", 4.0, 300.0),
    ];
    assert_eq!(left.iter().map(|(_, stroke)| stroke.clone()).collect::<Vec<_>>(), expected, "{left:?}");
    let wraps: Vec<String> = places(&mut doc).into_iter().map(|(_, _, wrap)| wrap).collect();
    assert_eq!(wraps, ["inFrontOfText", "inFrontOfText", "behindText", "inFrontOfText"], "a highlighter's ink goes behind the text");
    stack_all(&mut doc, &pen);
    let mut reopened = assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({}), "")], &[]);
    assert_eq!(strokes(&mut reopened), left);
    assert_survives_save_and_reopen(&mut doc);
}

/// The recipients the merge tests write to.
const RECIPIENTS: &str = "First Name,Last Name,City,Member\nAda,Lin,Porto,yes\nBen,Okoro,Lagos,no\nCleo,Marsh,Hull,yes";

#[test]
fn merge_fields_and_their_results_survive_save_and_reopen() {
    let mut doc = new_document();
    assert_eq!(exec(&mut doc, "mailMerge.start", json!({ "kind": "letters" })), json!({ "kind": "letters" }));
    let listed = exec(&mut doc, "mailMerge.recipients", json!({ "csv": RECIPIENTS }));
    assert_eq!(listed, json!({ "fields": ["First Name", "Last Name", "City", "Member"], "records": 3 }));
    exec(&mut doc, "mailMerge.addressBlock", json!({}));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "mailMerge.greetingLine", json!({}));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "See you in " }));
    exec(&mut doc, "mailMerge.insertField", json!({ "field": "City" }));
    exec(&mut doc, "mailMerge.insertField", json!({ "field": "First Name" }));
    for (rule, more) in [
        ("IF", json!({ "field": "Member", "value": "yes", "then": "Welcome back.", "else": "Join us." })),
        ("SKIPIF", json!({ "field": "Member", "value": "no" })),
        ("NEXT", json!({})),
        ("MERGEREC", json!({})),
    ] {
        let mut params = json!({ "rule": rule });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        exec(&mut doc, "mailMerge.rules", params);
    }
    let codes = [
        "ADDRESSBLOCK",
        "GREETINGLINE",
        "MERGEFIELD City",
        "MERGEFIELD \"First Name\"",
        "IF { MERGEFIELD Member } = \"yes\" \"Welcome back.\" \"Join us.\"",
        "SKIPIF { MERGEFIELD Member } = \"no\"",
        "NEXT",
        "MERGEREC",
    ];
    let results = |doc: &mut DocDocument| -> Vec<String> {
        let fields = fields(doc);
        let fields: Vec<&Value> = fields.as_array().unwrap().iter().collect();
        assert_eq!(fields.iter().map(|field| &field[0]).collect::<Vec<_>>(), codes.map(|code| json!(code)).iter().collect::<Vec<_>>());
        fields.iter().take(4).map(|field| field[1].as_str().unwrap().to_owned()).collect()
    };
    let names = ["\u{AB}AddressBlock\u{BB}", "\u{AB}GreetingLine\u{BB}", "\u{AB}City\u{BB}", "\u{AB}First Name\u{BB}"];
    assert_eq!(results(&mut doc), names);
    let matched = exec(&mut doc, "mailMerge.matchFields", json!({}));
    assert_eq!([&matched["address"]["firstName"], &matched["address"]["city"]], [&json!("First Name"), &json!("City")], "{matched}");
    assert_eq!(exec(&mut doc, "mailMerge.checkErrors", json!({})), json!({ "ok": true, "unknownFields": [], "records": 3 }));
    assert_eq!(exec(&mut doc, "mailMerge.highlightFields", json!({ "value": true })), json!({ "value": true }));
    // The list is the editor's, not the document's: chosen again, the reopened document's fields
    // find it.
    let mut reopened = DocDocument::open(NAME, &doc.save(Some(NAME)).unwrap()).unwrap();
    assert_eq!(exec(&mut reopened, "mailMerge.checkErrors", json!({}))["unknownFields"], json!(["City", "First Name"]));
    exec(&mut reopened, "mailMerge.recipients", json!({ "csv": RECIPIENTS }));
    assert_eq!(exec(&mut reopened, "mailMerge.checkErrors", json!({}))["ok"], json!(true));
    exec(&mut reopened, "mailMerge.preview", json!({ "value": true }));
    assert_eq!(results(&mut reopened)[2..], ["Porto", "Ada"]);
    assert_survives_save_and_reopen(&mut doc);

    // Each way through the records writes that record's values into the fields, and the file
    // keeps the ones shown.
    let ada = ["Ada Lin\nPorto", "Dear Ada Lin,", "Porto", "Ada"];
    let ben = ["Ben Okoro\nLagos", "Dear Ben Okoro,", "Lagos", "Ben"];
    let cleo = ["Cleo Marsh\nHull", "Dear Cleo Marsh,", "Hull", "Cleo"];
    for (command, params, answer, shown) in [
        ("mailMerge.preview", json!({ "value": true }), json!({ "preview": true, "record": 1 }), ada),
        ("mailMerge.next", json!({}), json!({ "record": 2, "of": 3 }), ben),
        ("mailMerge.findRecipient", json!({ "text": "hull" }), json!({ "record": 3 }), cleo),
        ("mailMerge.previous", json!({}), json!({ "record": 2, "of": 3 }), ben),
        ("mailMerge.preview", json!({ "value": false }), json!({ "preview": false, "record": 2 }), names),
    ] {
        assert_eq!(exec(&mut doc, command, params), answer, "{command}");
        assert_eq!(results(&mut doc), shown, "{command}");
        assert_survives_save_and_reopen(&mut doc);
    }
}

#[test]
fn merged_letters_survive_save_and_reopen() {
    let folder = folder("merge");
    let path = folder.join("Recipients.csv");
    std::fs::write(&path, RECIPIENTS).unwrap();
    let written = |kind: &str| {
        let mut doc = new_document();
        exec(&mut doc, "mailMerge.start", json!({ "kind": kind }));
        exec(&mut doc, "mailMerge.recipients", json!({ "path": path.to_str().unwrap() }));
        exec(&mut doc, "mailMerge.greetingLine", json!({}));
        exec(&mut doc, "text.newParagraph", json!({}));
        exec(&mut doc, "format.bold", json!({}));
        exec(&mut doc, "text.insert", json!({ "text": "City: " }));
        exec(&mut doc, "mailMerge.insertField", json!({ "field": "City" }));
        doc
    };
    let mut doc = written("letters");
    // The list edited before the merge: a person added, one taken out.
    let rows = exec(&mut doc, "mailMerge.editRecipients", json!({}));
    assert_eq!(rows["rows"][1], json!(["Ben", "Okoro", "Lagos", "no"]), "{rows}");
    let edited = json!({ "fields": rows["headers"], "rows": [rows["rows"][0], rows["rows"][2], ["Dov", "Hale", "Cork", "yes"]] });
    assert_eq!(exec(&mut doc, "mailMerge.editRecipients", edited)["records"], json!(3));
    assert_eq!(exec(&mut doc, "mailMerge.finish", json!({ "from": 2 })), json!({ "records": 2 }));
    assert_eq!(texts(&mut doc), ["Dear Cleo Marsh,", "City: Hull\u{C}", "Dear Dov Hale,", "City: Cork"]);
    assert_eq!(fields(&mut doc), json!([]));
    assert_eq!(run_at(&paragraph(&mut doc, &[1]), 7)["bold"], json!(true), "a value looks as its field did");
    assert_eq!(exec(&mut doc, "file.inspect", json!({}))["pages"], json!(2));
    assert_survives_save_and_reopen(&mut doc);

    // A directory lists its records on one page; and a merge can be written to a file.
    let mut doc = written("directory");
    let out = folder.join("Merged.docx");
    let answer = exec(&mut doc, "mailMerge.finish", json!({ "to": 2, "path": out.to_str().unwrap() }));
    assert_eq!(answer["records"], json!(2), "{answer}");
    let merged = ["Dear Ada Lin,", "City: Porto", "Dear Ben Okoro,", "City: Lagos"];
    let mut saved = DocDocument::open(NAME, &std::fs::read(&out).unwrap()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(texts(&mut saved), merged);
    assert_eq!(objects(&mut doc, "field").len(), 2, "the document itself still holds the fields");
    exec(&mut doc, "mailMerge.finish", json!({ "to": 2 }));
    assert_eq!(texts(&mut doc), merged);
    assert_eq!(exec(&mut doc, "file.inspect", json!({}))["pages"], json!(1));
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn envelopes_and_labels_survive_save_and_reopen() {
    for (size, width, height, indent) in [("envelope10", 684.0, 297.0, 287.0), ("envelopeDl", 623.6, 311.8, 262.0)] {
        let mut doc = new_document();
        let params = json!({ "delivery": "Ada Lin\n1 Harbour Road\nPorto", "return": "Kiln Works\nHull", "size": size });
        let answer = exec(&mut doc, "mailMerge.envelopes", params);
        let sides = [&answer["width"], &answer["height"]].map(|side| (side.as_f64().unwrap() * 10.0).round() / 10.0);
        assert_eq!(sides, [width, height], "{answer}");
        let written: Vec<String> = texts(&mut doc).into_iter().filter(|text| !text.is_empty()).collect();
        assert_eq!(written, ["Kiln Works", "Hull", "Ada Lin", "1 Harbour Road", "Porto"]);
        let inspect = exec(&mut doc, "file.inspect", json!({}));
        assert_eq!(inspect["sections"][0]["props"]["orientation"], json!("landscape"), "{inspect}");
        let last = last_block(&mut doc);
        assert_eq!(
            paragraph(&mut doc, &[last])["resolved"]["indentLeft"].as_f64().map(f64::round),
            Some(indent),
            "the address stands right of the middle"
        );
        assert_survives_save_and_reopen(&mut doc);
    }
    // Labels of one text, and one for each recipient.
    let mut doc = new_document();
    assert_eq!(exec(&mut doc, "mailMerge.labels", json!({ "text": "Kiln Works\nHull", "rows": 2, "columns": 3 })), json!({ "labels": 6 }));
    let label = "Kiln Works\nHull";
    assert_eq!(exec(&mut doc, "file.inspect", json!({}))["blocks"][0]["cells"], json!([[label, label, label], [label, label, label]]));
    assert_reads_survive_save_and_reopen(&mut doc, &[], &["/body"]);
    assert_survives_save_and_reopen(&mut doc);
    let mut doc = new_document();
    exec(&mut doc, "mailMerge.recipients", json!({ "csv": RECIPIENTS }));
    exec(&mut doc, "mailMerge.labels", json!({ "rows": 2, "columns": 2, "fromRecipients": true }));
    let cells = json!([["Ada Lin\nPorto", "Ben Okoro\nLagos"], ["Cleo Marsh\nHull", ""]]);
    assert_eq!(exec(&mut doc, "file.inspect", json!({}))["blocks"][0]["cells"], cells);
    assert_reads_survive_save_and_reopen(&mut doc, &[], &["/body"]);
    assert_survives_save_and_reopen(&mut doc);
}
