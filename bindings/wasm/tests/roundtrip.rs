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
