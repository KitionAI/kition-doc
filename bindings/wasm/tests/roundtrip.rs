//! Core editing survives save and reopen: each test edits a new document only through engine
//! commands (as the editor and the agent do), checks the edit took, saves it as .docx, opens the
//! saved bytes again and compares the document before and after.
//!
//! The comparison is `file.inspect` (blocks, table cells, header and footer parts, sections)
//! plus `file.paragraph` for every body paragraph and every table cell's paragraphs. Left out
//! as volatile: `canUndo` and `canRedo` (a reopened document has no history), `properties` (save
//! stamps the core properties) and `selection` (a file does not keep the caret).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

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

// Inserted objects, pictures, shapes, equations, drawing objects, ink and mail merge. `state`
// reads each picture's media key, not its bytes; the HTML export embeds the bytes, so the picture
// tests compare those too.

/// A PNG `size` pixels square, as base64: a white border, a blue square inside it and one red
/// pixel in the middle.
fn png(size: u32) -> String {
    let picture = image::RgbaImage::from_fn(size, size, |x, y| {
        if x < 2 || y < 2 || x + 2 >= size || y + 2 >= size {
            image::Rgba([255, 255, 255, 255])
        } else if x == size / 2 && y == size / 2 {
            image::Rgba([200, 30, 30, 255])
        } else {
            image::Rgba([40, 90, 200, 255])
        }
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes.into_inner())
}

/// A 6 × 4 PNG of one green, as base64.
fn green_png() -> String {
    let picture = image::RgbaImage::from_pixel(6, 4, image::Rgba([20, 160, 60, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes.into_inner())
}

/// Selects the object at character `off` of the paragraph at `path` (an object is one character).
fn select_object(doc: &mut DocDocument, path: &[usize], off: usize) {
    select(doc, path, off, off + 1);
}

/// The objects of the body paragraph at `index`, as `file.inspect` reports them.
fn objects(doc: &mut DocDocument, index: usize) -> Value {
    exec(doc, "file.inspect", json!({}))["blocks"][index]["objects"].clone()
}

/// The text of each story that is not the body (text boxes, headers…), as `file.inspect` reports it.
fn part_texts(doc: &mut DocDocument) -> Vec<String> {
    let inspect = exec(doc, "file.inspect", json!({}));
    inspect["parts"].as_array().unwrap().iter().map(|part| part["text"].as_str().unwrap_or_default().to_owned()).collect()
}

/// Each picture's bytes as the HTML export embeds them (its `data:` URI), in document order.
fn pictures(doc: &DocDocument) -> Vec<String> {
    let bytes = doc.save(Some("Pictures.html")).unwrap_or_else(|error| panic!("pictures: {error}"));
    let html = String::from_utf8_lossy(&bytes).into_owned();
    html.split("src=\"data:").skip(1).map(|rest| rest.split('"').next().unwrap_or_default().to_owned()).collect()
}

/// Saves `doc` as .docx, opens the bytes again and asserts the pictures' bytes are the same.
fn assert_pictures_survive_save_and_reopen(doc: &DocDocument) {
    let bytes = doc.save(Some(NAME)).unwrap_or_else(|error| panic!("save: {error}"));
    let reopened = DocDocument::open(NAME, &bytes).unwrap_or_else(|error| panic!("reopen: {error}"));
    assert_eq!(pictures(doc), pictures(&reopened), "the pictures' bytes changed across save and reopen");
}

#[test]
fn cover_page_and_page_breaks_survive_save_and_reopen() {
    let mut doc = new_document();
    exec(&mut doc, "text.insert", json!({ "text": "Body of the report." }));
    exec(&mut doc, "page.insertCover", json!({ "title": "Field Report", "subtitle": "Spring survey", "author": "Mei Chen", "date": "2026-04-01" }));
    assert_eq!(texts(&mut doc), ["Field Report", "Spring survey", "Mei Chen", "2026-04-01\u{c}", "Body of the report."]);
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    assert_eq!((inspect["blocks"][0]["style"].clone(), inspect["blocks"][1]["style"].clone()), (json!("Title"), json!("Subtitle")), "{inspect}");
    caret_at_end(&mut doc, 4);
    exec(&mut doc, "page.insertBreak", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Second page" }));
    exec(&mut doc, "page.insertBlank", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "After the blank page" }));
    assert_eq!(texts(&mut doc)[4..], ["Body of the report.\u{c}Second page\u{c}", "After the blank page\u{c}"]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn inserted_pictures_shapes_text_boxes_and_tables_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Objects", "", "", ""]);
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "image.insert", json!({ "data": png(16), "width": 48, "altText": "A blue square" }));
    caret(&mut doc, &[2], 0);
    exec(
        &mut doc,
        "shape.insert",
        json!({ "kind": "ellipse", "width": 90, "height": 60, "fill": { "rgb": "#FFC000" }, "stroke": { "rgb": "#7F6000" } }),
    );
    caret(&mut doc, &[3], 0);
    exec(&mut doc, "textBox.insert", json!({ "text": "Boxed", "width": 160, "height": 60 }));
    // The caret goes into the new box.
    exec(&mut doc, "text.insert", json!({ "text": " words" }));
    assert_eq!(part_texts(&mut doc), ["Boxed words"]);
    caret_at_end(&mut doc, 3);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "table.insert", json!({ "rows": 2, "columns": 2, "cells": [["Item", "Price"], ["Tea", "3.50"]], "style": "GridTable1Light" }));
    caret(&mut doc, &[5], 0);
    exec(&mut doc, "spreadsheet.insert", json!({ "csv": "Item,Cost\nPaper,12\nInk,30" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let object = |index: usize| inspect["blocks"][index]["objects"][0].clone();
    assert_eq!(
        [&object(1)["kind"], &object(1)["altText"], &object(1)["width"], &object(1)["media"]].map(Value::clone),
        [json!("image"), json!("A blue square"), json!(48.0), json!("image1.png")],
        "{inspect}"
    );
    assert_eq!(
        [&object(2)["kind"], &object(2)["geometry"]["preset"], &object(2)["fill"], &object(2)["stroke"]["color"]].map(Value::clone),
        [json!("shape"), json!("ellipse"), json!({ "color": { "rgb": "#FFC000" } }), json!({ "rgb": "#7F6000" })],
        "{inspect}"
    );
    assert_eq!(
        [&object(3)["kind"], &object(3)["width"], &object(3)["height"]].map(Value::clone),
        [json!("textBox"), json!(160.0), json!(60.0)],
        "{inspect}"
    );
    let table =
        |index: usize| [&inspect["blocks"][index]["kind"], &inspect["blocks"][index]["style"], &inspect["blocks"][index]["cells"]].map(Value::clone);
    assert_eq!(table(4), [json!("table"), json!("GridTable1Light"), json!([["Item", "Price"], ["Tea", "3.50"]])], "{inspect}");
    assert_eq!(table(5), [json!("table"), json!("GridTable1Light"), json!([["Item", "Cost"], ["Paper", "12"], ["Ink", "30"]])], "{inspect}");
    assert_eq!(pictures(&doc).len(), 1);
    assert_pictures_survive_save_and_reopen(&doc);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn links_bookmarks_cross_references_fields_and_symbols_survive_save_and_reopen() {
    let mut doc = new_document();
    let lines = [
        "Methods",
        "The method text.",
        "See ",
        "See the site: ",
        "Linked words here and plain words",
        "Date: ",
        "Fixed date: ",
        "Page ",
        "Title: ",
        "Copyright ",
    ];
    write_paragraphs(&mut doc, &lines);
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "paragraph.heading1", json!({}));
    select(&mut doc, &[1], 4, 10);
    exec(&mut doc, "bookmark.insert", json!({ "name": "method" }));
    caret(&mut doc, &[2], 4);
    assert_eq!(exec(&mut doc, "crossReference.insert", json!({})), json!(["Methods"]));
    assert_eq!(
        exec(&mut doc, "crossReference.insert", json!({ "to": "heading", "target": "Methods", "show": "text" })),
        json!({ "inserted": "Methods" })
    );
    exec(&mut doc, "text.insert", json!({ "text": " and " }));
    assert_eq!(
        exec(&mut doc, "crossReference.insert", json!({ "to": "bookmark", "target": "method", "show": "text" })),
        json!({ "inserted": "method" })
    );
    caret(&mut doc, &[3], 14);
    exec(&mut doc, "link.insert", json!({ "url": "https://example.com/page", "text": "Example" }));
    select(&mut doc, &[4], 0, 12);
    exec(&mut doc, "link.insert", json!({ "url": "mailto:someone@example.com" }));
    select(&mut doc, &[4], 0, 6);
    exec(&mut doc, "link.remove", json!({}));
    caret(&mut doc, &[5], 6);
    exec(&mut doc, "field.insertDateTime", json!({ "format": "yyyy-MM-dd", "update": true }));
    caret(&mut doc, &[6], 12);
    exec(&mut doc, "field.insertDateTime", json!({ "format": "MMMM d, yyyy" }));
    caret(&mut doc, &[7], 5);
    exec(&mut doc, "field.insert", json!({ "code": "PAGE", "result": "1" }));
    exec(&mut doc, "file.properties", json!({ "set": { "title": "Field Report", "subject": "Survey" } }));
    caret(&mut doc, &[8], 7);
    exec(&mut doc, "field.insertDocProperty", json!({ "name": "title" }));
    exec(&mut doc, "text.insert", json!({ "text": " / " }));
    exec(&mut doc, "field.insertDocProperty", json!({ "name": "subject" }));
    caret(&mut doc, &[9], 10);
    exec(&mut doc, "symbol.insert", json!({ "char": "©" }));
    exec(&mut doc, "symbol.insert", json!({ "char": "→", "fontFamily": "Segoe UI Symbol" }));
    exec(&mut doc, "text.insert", json!({ "text": " 2026" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let block = |index: usize| inspect["blocks"][index].clone();
    let codes = |index: usize| -> Vec<Value> {
        block(index)["objects"].as_array().unwrap().iter().map(|o| json!([o["kind"], o["code"], o["result"]])).collect()
    };
    let marks = |index: usize| -> Vec<Value> { block(index)["objects"].as_array().unwrap().iter().map(|o| json!([o["kind"], o["name"]])).collect() };
    assert_eq!(marks(1), [json!(["bookmarkStart", "method"]), json!(["bookmarkEnd", "method"])], "{inspect}");
    // The reference to the heading goes through a hidden bookmark on it.
    let hidden = block(0)["objects"][0]["name"].as_str().unwrap().to_owned();
    assert!(hidden.starts_with("_Ref"), "{inspect}");
    assert_eq!(block(2)["text"], json!("See Methods and method"));
    assert_eq!(codes(2), [json!(["field", format!("REF {hidden} \\h"), "Methods"]), json!(["field", "REF method \\h", "method"])], "{inspect}");
    assert_eq!(
        block(3)["runs"],
        json!([{ "start": 14, "end": 21, "props": { "link": { "kind": "url", "url": "https://example.com/page" }, "style": "Hyperlink" } }])
    );
    assert_eq!(
        block(4)["runs"],
        json!([{ "start": 6, "end": 12, "props": { "link": { "kind": "url", "url": "mailto:someone@example.com" }, "style": "Hyperlink" } }])
    );
    let today = block(5)["objects"][0]["result"].as_str().unwrap().to_owned();
    assert!(today.len() == 10 && today.as_bytes()[4] == b'-' && today.as_bytes()[7] == b'-', "{today}");
    assert_eq!(codes(5), [json!(["field", "DATE \\@ \"yyyy-MM-dd\"", today])]);
    // Without `update`, the date is plain text ("December 18, 2026"), not a field.
    let fixed = block(6)["text"].as_str().unwrap().to_owned();
    assert!(fixed.starts_with("Fixed date: ") && fixed.ends_with(&format!(", {}", &today[..4])), "{fixed}");
    assert_eq!(block(6)["objects"], Value::Null, "{fixed}");
    assert_eq!(codes(7), [json!(["field", "PAGE", "1"])]);
    assert_eq!(block(8)["text"], json!("Title: Field Report / Survey"));
    assert_eq!(codes(8), [json!(["field", "TITLE", "Field Report"]), json!(["field", "DOCPROPERTY subject", "Survey"])]);
    assert_eq!(block(9)["text"], json!("Copyright ©→ 2026"));
    assert_eq!(block(9)["runs"], json!([{ "start": 11, "end": 12, "props": { "fontFamily": "Segoe UI Symbol" } }]));
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[("crossReference.insert", json!({ "to": "heading" }), ""), ("crossReference.insert", json!({ "to": "bookmark" }), "")],
        &[],
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn art_text_quick_parts_signature_lines_and_horizontal_lines_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Poster", ""]);
    exec(&mut doc, "artText.insert", json!({ "text": "Grand Opening", "warp": "textArchUp" }));
    assert_eq!(part_texts(&mut doc), ["Grand Opening"]);
    let art = objects(&mut doc, 0)[0].clone();
    assert_eq!(
        [&art["kind"], &art["warp"]["preset"], &art["fill"], &art["width"], &art["height"]].map(Value::clone),
        [json!("textBox"), json!("textArchUp"), json!({ "none": true }), json!(360.0), json!(72.0)],
        "{art}"
    );
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "text.insert", json!({ "text": "Kind regards, Mei" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "Letter body." }));
    exec(&mut doc, "text.newParagraph", json!({}));
    select(&mut doc, &[1], 0, 17);
    assert_eq!(exec(&mut doc, "quickPart.insert", json!({ "save": "Closing" })), json!({ "parts": ["Closing"] }));
    caret(&mut doc, &[3], 0);
    exec(&mut doc, "quickPart.insert", json!({ "insert": "Closing" }));
    select(&mut doc, &[2], 0, 6);
    exec(&mut doc, "autoText.insert", json!({ "save": "Opener" }));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "autoText.insert", json!({ "insert": "Opener" }));
    assert_eq!(texts(&mut doc), ["Poster", "LetterKind regards, Mei", "Letter body.", "Kind regards, Mei"]);
    caret_at_end(&mut doc, 3);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "signatureLine.insert", json!({ "signer": "Mei Chen", "title": "Director" }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let signature: Vec<Value> = (4..7).map(|index| json!([inspect["blocks"][index]["text"], inspect["blocks"][index]["style"]])).collect();
    assert_eq!(
        signature,
        [json!(["X ______________________________", "NoSpacing"]), json!(["Mei Chen", "NoSpacing"]), json!(["Director", "NoSpacing"])],
        "{inspect}"
    );
    caret(&mut doc, &[2], 0);
    exec(&mut doc, "horizontalLine.insert", json!({}));
    let props = exec(&mut doc, "file.inspect", json!({}))["blocks"][2]["props"].clone();
    assert_eq!(props["borders"], json!({ "bottom": { "space": 0.0, "style": "single", "width": 1.5 } }), "{props}");
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn picture_size_crop_alt_text_and_border_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Before the picture", "", "After"]);
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "image.insert", json!({ "data": png(16), "width": 48, "altText": "A blue square" }));
    // The new picture is selected, and each command below changes it.
    exec(&mut doc, "image.size", json!({ "width": 60, "height": 30, "lockAspect": false }));
    exec(&mut doc, "image.crop", json!({ "left": 0.1, "top": 0.05, "right": 0.2, "bottom": 0.15 }));
    exec(&mut doc, "image.altText", json!({ "text": "A blue square in a white frame" }));
    exec(&mut doc, "image.border", json!({ "color": { "rgb": "#C00000" }, "width": 2.5 }));
    let picture = objects(&mut doc, 1)[0].clone();
    assert_eq!((picture["width"].clone(), picture["height"].clone()), (json!(60.0), json!(30.0)), "{picture}");
    assert_eq!(picture["crop"], json!({ "left": 0.1, "top": 0.05, "right": 0.2, "bottom": 0.15 }), "{picture}");
    assert_eq!(picture["altText"], json!("A blue square in a white frame"), "{picture}");
    assert_eq!(picture["stroke"], json!({ "color": { "rgb": "#C00000" }, "width": 2.5 }), "{picture}");
    assert_pictures_survive_save_and_reopen(&doc);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn adjusted_and_changed_pictures_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Pictures", "", "", "", "", "", ""]);
    let original = format!("image/png;base64,{}", png(64));
    // One picture per paragraph, each changed by one command while it is selected.
    let edits: [(&str, Value); 5] = [
        ("image.effects", json!({ "effect": "invert" })),
        ("image.removeBackground", json!({ "tolerance": 30 })),
        ("image.compress", json!({ "maxPixels": 32 })),
        ("image.style", json!({ "style": "thickFrame" })),
        ("image.change", json!({ "data": green_png() })),
    ];
    for (index, (command, params)) in edits.iter().enumerate() {
        caret(&mut doc, &[index + 1], 0);
        exec(&mut doc, "image.insert", json!({ "data": png(64), "width": 48 }));
        exec(&mut doc, command, params.clone());
    }
    // Reset Picture undoes an adjustment and a crop.
    caret(&mut doc, &[6], 0);
    exec(&mut doc, "image.insert", json!({ "data": png(64), "width": 48 }));
    exec(&mut doc, "image.effects", json!({ "effect": "posterize" }));
    exec(&mut doc, "image.crop", json!({ "left": 0.1 }));
    assert_ne!(objects(&mut doc, 6)[0]["media"], json!("image1.png"));
    exec(&mut doc, "image.reset", json!({}));
    let reset = objects(&mut doc, 6)[0].clone();
    assert_eq!((reset["media"].clone(), reset["crop"].clone()), (json!("image1.png"), Value::Null), "{reset}");
    let bytes = pictures(&doc);
    assert_eq!(bytes.len(), 6);
    for (index, (command, _)) in edits.iter().enumerate() {
        assert_ne!(objects(&mut doc, index + 1)[0]["media"], json!("image1.png"), "{command}");
        assert_ne!(bytes[index], original, "{command} changes the picture's pixels");
    }
    assert_eq!(bytes[4], format!("image/png;base64,{}", green_png()), "image.change");
    assert_eq!(bytes[5], original, "image.reset");
    assert_pictures_survive_save_and_reopen(&doc);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn shape_fill_outline_effects_and_geometry_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Before the shape", "", "After the shape"]);
    caret(&mut doc, &[1], 0);
    exec(
        &mut doc,
        "shape.insert",
        json!({ "kind": "ellipse", "width": 90, "height": 60, "fill": { "rgb": "#FFC000" }, "stroke": { "rgb": "#7F6000" } }),
    );
    // The new shape is selected, and each command below changes it.
    exec(&mut doc, "shape.fill", json!({ "color": { "rgb": "#70AD47" } }));
    exec(&mut doc, "shape.outline", json!({ "color": { "rgb": "#203864" }, "width": 3, "dash": "dash" }));
    exec(
        &mut doc,
        "shape.effects",
        json!({ "shadow": "offsetBottomRight", "glow": { "color": { "rgb": "#FFC000" }, "size": 8, "opacity": 0.6 }, "softEdge": 4 }),
    );
    exec(&mut doc, "shape.change", json!({ "kind": "star" }));
    let shape = objects(&mut doc, 1)[0].clone();
    assert_eq!(shape["fill"], json!({ "color": { "rgb": "#70AD47" } }), "{shape}");
    assert_eq!(shape["stroke"], json!({ "color": { "rgb": "#203864" }, "dash": "dash", "width": 3.0 }), "{shape}");
    assert_eq!(
        shape["effects"],
        json!({
            "glow": { "color": { "alpha": 0.6, "rgb": "#FFC000" }, "size": 8.0 },
            "shadow": { "angle": 45.0, "blur": 4.0, "color": { "alpha": 0.4, "rgb": "#000000" }, "distance": 3.0, "rotateWithShape": false },
            "softEdge": 4.0
        }),
        "{shape}"
    );
    assert_eq!(shape["geometry"]["preset"], json!("star5"), "{shape}");
    assert_survives_save_and_reopen(&mut doc);
}

const RECIPIENTS: &str = "FirstName,LastName,Company,Address,City,State,PostalCode\nAda,Lovelace,Engines Ltd,1 Analytical Way,London,LN,10001\nAlan,Turing,Bletchley,2 Park Road,Bletchley,BK,20002\n";

/// A letter with an address block, a greeting line, two merge fields and three rules, with
/// `RECIPIENTS` as its data source.
fn merge_letter() -> DocDocument {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["", "", "Hello ", "Thanks."]);
    assert_eq!(exec(&mut doc, "mailMerge.start", json!({ "kind": "letters" })), json!({ "kind": "letters" }));
    let fields = json!(["FirstName", "LastName", "Company", "Address", "City", "State", "PostalCode"]);
    assert_eq!(exec(&mut doc, "mailMerge.recipients", json!({ "csv": RECIPIENTS })), json!({ "fields": fields, "records": 2 }));
    caret(&mut doc, &[0], 0);
    exec(&mut doc, "mailMerge.addressBlock", json!({}));
    caret(&mut doc, &[1], 0);
    exec(&mut doc, "mailMerge.greetingLine", json!({}));
    caret(&mut doc, &[2], 6);
    exec(&mut doc, "mailMerge.insertField", json!({ "field": "FirstName" }));
    exec(&mut doc, "text.insert", json!({ "text": " from " }));
    exec(&mut doc, "mailMerge.insertField", json!({ "field": "Company" }));
    caret(&mut doc, &[3], 7);
    exec(
        &mut doc,
        "mailMerge.rules",
        json!({ "rule": "IF", "field": "City", "value": "London", "then": " See you soon.", "else": " Safe travels." }),
    );
    exec(&mut doc, "mailMerge.rules", json!({ "rule": "SKIPIF", "field": "State", "value": "XX" }));
    exec(&mut doc, "mailMerge.rules", json!({ "rule": "MERGEREC" }));
    doc
}

#[test]
fn merge_fields_and_previewed_records_survive_save_and_reopen() {
    let mut doc = merge_letter();
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let codes: Vec<Value> = inspect["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|block| block["objects"].as_array().cloned().unwrap_or_default())
        .map(|object| object["code"].clone())
        .collect();
    assert_eq!(
        codes,
        [
            json!("ADDRESSBLOCK"),
            json!("GREETINGLINE"),
            json!("MERGEFIELD FirstName"),
            json!("MERGEFIELD Company"),
            json!("IF { MERGEFIELD City } = \"London\" \" See you soon.\" \" Safe travels.\""),
            json!("SKIPIF { MERGEFIELD State } = \"XX\""),
            json!("MERGEREC"),
        ],
        "{inspect}"
    );
    assert_eq!(texts(&mut doc), ["«AddressBlock»", "«GreetingLine»", "Hello «FirstName» from «Company»", "Thanks."]);
    assert_eq!(exec(&mut doc, "mailMerge.highlightFields", json!({ "value": true })), json!({ "value": true }));
    let check = exec(&mut doc, "mailMerge.checkErrors", json!({}));
    assert_eq!(check, json!({ "ok": true, "records": 2, "unknownFields": [] }));
    let matched = exec(&mut doc, "mailMerge.matchFields", json!({}));
    assert_eq!(
        (matched["address"]["firstName"].clone(), matched["address"]["postal"].clone()),
        (json!("FirstName"), json!("PostalCode")),
        "{matched}"
    );
    // The recipient list belongs to the session: the same list is selected in both documents
    // before the reads that use it.
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[
            ("mailMerge.recipients", json!({ "csv": RECIPIENTS }), ""),
            ("mailMerge.editRecipients", json!({}), ""),
            ("mailMerge.matchFields", json!({}), ""),
            ("mailMerge.checkErrors", json!({}), ""),
        ],
        &[],
    );
    assert_eq!(exec(&mut doc, "mailMerge.preview", json!({ "value": true })), json!({ "preview": true, "record": 1 }));
    assert_eq!(
        texts(&mut doc)[..3],
        ["Ada Lovelace\nEngines Ltd\n1 Analytical Way\nLondon, LN 10001", "Dear Ada Lovelace,", "Hello Ada from Engines Ltd"]
    );
    assert_eq!(exec(&mut doc, "mailMerge.next", json!({})), json!({ "of": 2, "record": 2 }));
    assert_eq!(texts(&mut doc)[1], "Dear Alan Turing,");
    assert_eq!(exec(&mut doc, "mailMerge.previous", json!({})), json!({ "of": 2, "record": 1 }));
    assert_eq!(texts(&mut doc)[1], "Dear Ada Lovelace,");
    assert_eq!(exec(&mut doc, "mailMerge.findRecipient", json!({ "text": "turing" })), json!({ "record": 2 }));
    assert_eq!(
        texts(&mut doc),
        ["Alan Turing\nBletchley\n2 Park Road\nBletchley, BK 20002", "Dear Alan Turing,", "Hello Alan from Bletchley", "Thanks."]
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn merged_letters_survive_save_and_reopen() {
    let mut doc = merge_letter();
    assert_eq!(exec(&mut doc, "mailMerge.finish", json!({})), json!({ "records": 2 }));
    assert_eq!(
        texts(&mut doc),
        [
            "Ada Lovelace\nEngines Ltd\n1 Analytical Way\nLondon, LN 10001",
            "Dear Ada Lovelace,",
            "Hello Ada from Engines Ltd",
            "Thanks. See you soon.1\u{c}",
            "Alan Turing\nBletchley\n2 Park Road\nBletchley, BK 20002",
            "Dear Alan Turing,",
            "Hello Alan from Bletchley",
            "Thanks. Safe travels.2",
        ]
    );
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn mailing_labels_survive_save_and_reopen() {
    let mut doc = new_document();
    assert_eq!(exec(&mut doc, "mailMerge.labels", json!({ "rows": 2, "columns": 2, "text": "Mei Chen\n5 Harbor St" })), json!({ "labels": 4 }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    let label = json!("Mei Chen\n5 Harbor St");
    assert_eq!(inspect["blocks"][0]["cells"], json!([[label, label], [label, label]]), "{inspect}");
    assert_survives_save_and_reopen(&mut doc);
    let mut doc = new_document();
    exec(&mut doc, "mailMerge.recipients", json!({ "csv": RECIPIENTS }));
    assert_eq!(exec(&mut doc, "mailMerge.labels", json!({ "rows": 1, "columns": 2, "fromRecipients": true })), json!({ "labels": 2 }));
    let inspect = exec(&mut doc, "file.inspect", json!({}));
    assert_eq!(
        inspect["blocks"][0]["cells"],
        json!([["Ada Lovelace\nEngines Ltd\n1 Analytical Way\nLondon, LN 10001", "Alan Turing\nBletchley\n2 Park Road\nBletchley, BK 20002"]]),
        "{inspect}"
    );
    assert_survives_save_and_reopen(&mut doc);
}

/// Three paragraphs with a rectangle and an ellipse in the middle one, floated by
/// `arrange.position` at exact offsets from the margins; answers the shapes' ids.
fn positioned_shapes() -> (DocDocument, String, String) {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["First paragraph of the page.", "", "Third paragraph with more words to wrap around the shapes."]);
    caret(&mut doc, &[1], 0);
    let rectangle = exec(&mut doc, "shape.insert", json!({ "kind": "rectangle", "width": 80, "height": 50 }))["id"].as_str().unwrap().to_owned();
    select_object(&mut doc, &[1], 0);
    exec(&mut doc, "arrange.position", json!({ "preset": "topLeft", "x": 36, "y": 24 }));
    caret(&mut doc, &[1], 1);
    let ellipse = exec(&mut doc, "shape.insert", json!({ "kind": "ellipse", "width": 60, "height": 60 }))["id"].as_str().unwrap().to_owned();
    select_object(&mut doc, &[1], 1);
    exec(&mut doc, "arrange.position", json!({ "preset": "topLeft", "x": 216, "y": 60 }));
    let floats: Vec<Value> = objects(&mut doc, 1)
        .as_array()
        .unwrap()
        .iter()
        .map(|object| json!([object["float"]["horizontalFrom"], object["float"]["verticalFrom"], object["float"]["x"], object["float"]["y"]]))
        .collect();
    assert_eq!(floats, [json!(["margin", "margin", 36.0, 24.0]), json!(["margin", "margin", 216.0, 60.0])]);
    (doc, rectangle, ellipse)
}

#[test]
fn arranged_shapes_survive_save_and_reopen() {
    let (mut doc, _, _) = positioned_shapes();
    let float = |doc: &mut DocDocument, index: usize| objects(doc, 1)[index]["float"].clone();
    select_object(&mut doc, &[1], 0);
    exec(&mut doc, "arrange.wrap", json!({ "wrap": "tight" }));
    assert_eq!(float(&mut doc, 0)["wrap"], json!("tight"));
    exec(&mut doc, "arrange.nudge", json!({ "dx": 6, "dy": -2 }));
    assert_eq!((float(&mut doc, 0)["x"].clone(), float(&mut doc, 0)["y"].clone()), (json!(42.0), json!(22.0)));
    exec(&mut doc, "arrange.align", json!({ "value": "right" }));
    assert_eq!((float(&mut doc, 0)["x"].clone(), float(&mut doc, 0)["y"].clone()), (json!(388.0), json!(22.0)));
    exec(&mut doc, "arrange.sendBackward", json!({}));
    assert_eq!(float(&mut doc, 0)["wrap"], json!("behindText"));
    select_object(&mut doc, &[1], 1);
    exec(&mut doc, "arrange.bringForward", json!({}));
    assert_eq!(float(&mut doc, 1)["wrap"], json!("inFrontOfText"));
    // A shape in line with the text, rotated and flipped.
    caret_at_end(&mut doc, 2);
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "shape.insert", json!({ "kind": "ellipse", "width": 90, "height": 60 }));
    select_object(&mut doc, &[3], 0);
    exec(&mut doc, "arrange.rotate", json!({ "direction": "right" }));
    assert_eq!(objects(&mut doc, 3)[0]["float"]["rotation"], json!(90.0));
    // Flipping a turned shape mirrors its angle too.
    exec(&mut doc, "arrange.rotate", json!({ "direction": "flipHorizontal" }));
    let inline = objects(&mut doc, 3)[0]["float"].clone();
    assert_eq!([&inline["wrap"], &inline["rotation"], &inline["flipH"]].map(Value::clone), [json!("inline"), json!(270.0), json!(true)], "{inline}");
    caret(&mut doc, &[0], 0);
    let pane = exec(&mut doc, "arrange.selectionPane", json!({}));
    assert_eq!(pane.as_array().unwrap().len(), 3, "{pane}");
    assert_reads_survive_save_and_reopen(&mut doc, &[("arrange.selectionPane", json!({}), "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn formatted_turned_and_deleted_drawings_survive_save_and_reopen() {
    let (mut doc, rectangle, ellipse) = positioned_shapes();
    let object = |doc: &mut DocDocument, index: usize| objects(doc, 1)[index].clone();
    exec(
        &mut doc,
        "drawing.format",
        json!({ "ids": [rectangle], "fill": { "color": { "rgb": "#70AD47" } }, "stroke": { "color": { "rgb": "#203864" }, "width": 2, "dash": "dash" }, "geometry": { "preset": "roundRect" } }),
    );
    let formatted = object(&mut doc, 0);
    assert_eq!(
        [&formatted["fill"], &formatted["stroke"], &formatted["geometry"]["preset"]].map(Value::clone),
        [json!({ "color": { "rgb": "#70AD47" } }), json!({ "color": { "rgb": "#203864" }, "dash": "dash", "width": 2.0 }), json!("roundRect")],
        "{formatted}"
    );
    exec(&mut doc, "drawing.transform", json!({ "ids": [rectangle], "rotateBy": 90 }));
    exec(&mut doc, "drawing.transform", json!({ "ids": [rectangle], "flipH": true }));
    let turned = object(&mut doc, 0)["float"].clone();
    assert_eq!(
        [&turned["rotation"], &turned["flipH"], &turned["x"], &turned["y"]].map(Value::clone),
        [json!(90.0), json!(true), json!(36.0), json!(24.0)],
        "{turned}"
    );
    assert_eq!(exec(&mut doc, "drawing.delete", json!({ "ids": [ellipse] })), json!({ "deleted": 1 }));
    assert_eq!(objects(&mut doc, 1).as_array().unwrap().len(), 1);
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({}), "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn reordered_drawings_survive_save_and_reopen() {
    let (mut doc, rectangle, ellipse) = positioned_shapes();
    let z_order = |doc: &mut DocDocument, index: usize| objects(doc, 1)[index]["float"]["zOrder"].as_u64().unwrap();
    // The rectangle comes first in the document, so bringing it to the front changes the stack.
    exec(&mut doc, "drawing.arrange", json!({ "ids": [rectangle], "order": "front" }));
    assert!(z_order(&mut doc, 0) > z_order(&mut doc, 1));
    exec(&mut doc, "drawing.arrange", json!({ "ids": [ellipse], "order": "back" }));
    assert!(z_order(&mut doc, 0) > z_order(&mut doc, 1));
    // `drawing.describe` describes the selected drawings when there are any, and a file keeps no
    // selection, so the caret goes back into the text first.
    caret(&mut doc, &[0], 0);
    assert_reads_survive_save_and_reopen(&mut doc, &[("drawing.describe", json!({}), "")], &[]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn drawn_shapes_and_text_boxes_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Inline: "]);
    caret(&mut doc, &[0], 8);
    exec(&mut doc, "drawing.insert", json!({ "kind": "shape", "geometry": { "preset": "triangle" }, "frame": { "width": 40, "height": 30 } }));
    let shape = objects(&mut doc, 0)[0].clone();
    assert_eq!(
        [&shape["kind"], &shape["geometry"]["preset"], &shape["width"], &shape["height"]].map(Value::clone),
        [json!("shape"), json!("triangle"), json!(40.0), json!(30.0)],
        "{shape}"
    );
    caret(&mut doc, &[0], 0);
    assert_survives_save_and_reopen(&mut doc);
    // A second drawing in the same document loses its stacking order (see the pull request), so
    // the text box gets a document of its own.
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Inline: "]);
    caret(&mut doc, &[0], 8);
    exec(&mut doc, "drawing.insert", json!({ "kind": "textBox", "frame": { "width": 120, "height": 40 }, "text": "Inside the box" }));
    let text_box = objects(&mut doc, 0)[0].clone();
    assert_eq!(
        [&text_box["kind"], &text_box["width"], &text_box["height"]].map(Value::clone),
        [json!("textBox"), json!(120.0), json!(40.0)],
        "{text_box}"
    );
    assert_eq!(part_texts(&mut doc), ["Inside the box"]);
    caret(&mut doc, &[0], 0);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn erased_ink_survives_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["First paragraph of text.", "Second paragraph of text."]);
    let tools = |doc: &mut DocDocument| -> Vec<Value> {
        let objects = objects(doc, 1);
        objects.as_array().map(|list| list.iter().map(|object| json!([object["kind"], object["ink"][0]["tool"]])).collect()).unwrap_or_default()
    };
    // The pens belong to the session; the strokes are drawn with them.
    exec(&mut doc, "ink.pen", json!({ "color": { "rgb": "#2E75B6" }, "width": 3 }));
    exec(&mut doc, "ink.stroke", json!({ "page": 0, "points": [[100, 100], [200, 100]] }));
    exec(&mut doc, "ink.highlighter", json!({}));
    exec(&mut doc, "ink.stroke", json!({ "page": 0, "points": [[100, 300], [250, 300]] }));
    assert_eq!(tools(&mut doc).len(), 2);
    exec(&mut doc, "ink.select", json!({}));
    exec(&mut doc, "ink.erase", json!({ "page": 0, "x": 150, "y": 101 }));
    assert_eq!(tools(&mut doc), [json!(["ink", "highlighter"])]);
    exec(&mut doc, "ink.eraser", json!({ "page": 0, "x": 175, "y": 300 }));
    assert_eq!(tools(&mut doc), Vec::<Value>::new());
    let strokes = json!([{ "tool": "pencil", "color": { "rgb": "#404040" }, "width": 1, "points": [[100, 100], [200, 110]] }]);
    exec(&mut doc, "drawing.ink", json!({ "placement": { "page": "page:1" }, "strokes": strokes }));
    assert_eq!(tools(&mut doc), [json!(["ink", "pencil"])]);
    assert_eq!(exec(&mut doc, "drawing.erase", json!({ "placement": { "page": "page:1" }, "path": [[150, 90], [150, 120]] }))["erased"], json!(1));
    assert_eq!(tools(&mut doc), Vec::<Value>::new());
    assert_eq!(texts(&mut doc), ["First paragraph of text.", "Second paragraph of text."]);
    assert_survives_save_and_reopen(&mut doc);
}

#[test]
fn empty_and_removed_equations_survive_save_and_reopen() {
    let mut doc = new_document();
    write_paragraphs(&mut doc, &["Before", ""]);
    caret(&mut doc, &[1], 0);
    // An equation left empty is removed by Backspace or Delete.
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.backspace", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "After backspace" }));
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.delete", json!({}));
    exec(&mut doc, "text.insert", json!({ "text": "After delete" }));
    assert_eq!(texts(&mut doc), ["Before", "After backspace", "After delete"]);
    assert_eq!((objects(&mut doc, 1), objects(&mut doc, 2)), (Value::Null, Value::Null));
    // An empty equation that is left is kept.
    exec(&mut doc, "text.newParagraph", json!({}));
    exec(&mut doc, "equation.insert", json!({}));
    exec(&mut doc, "equation.exit", json!({}));
    let equation = objects(&mut doc, 3)[0].clone();
    assert_eq!(
        [&equation["kind"], &equation["display"], &equation["linear"]].map(Value::clone),
        [json!("equation"), json!(true), json!("")],
        "{equation}"
    );
    assert_reads_survive_save_and_reopen(
        &mut doc,
        &[
            ("caret.set", json!({ "pos": at(&[3], 0) }), ""),
            ("equation.edit", json!({}), ""),
            ("equation.structureActions", json!({}), ""),
            ("equation.exit", json!({}), ""),
            ("equation.gallery", json!({}), ""),
        ],
        &[],
    );
    caret(&mut doc, &[0], 0);
    assert_survives_save_and_reopen(&mut doc);
}
