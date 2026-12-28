//! A command never answers OK for something it did not do (K12): a parameter in a form it does not
//! read is refused before anything changes, naming the parameter, what was given and the form to
//! send, instead of being dropped, read by position, read as the caret's or read as left out.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn document() -> DocDocument {
    let mut doc = DocDocument::create("Document.docx", 64, 36).unwrap();
    doc.execute("text.insert", json!({ "text": "Hello world" })).unwrap();
    doc
}

/// `doc` refuses `command` with `params`, the error saying each of `words`, and its file is
/// unchanged.
fn refused(doc: &mut DocDocument, command: &str, params: Value, words: &[&str]) -> String {
    let before = doc.save(None).unwrap();
    let error = match doc.execute(command, params.clone()) {
        Ok(answer) => panic!("{command} {params} answered {answer}"),
        Err(error) => error,
    };
    for word in words {
        assert!(error.contains(word), "{command} {params}: {error:?} does not say {word}");
    }
    assert_eq!(doc.save(None).unwrap(), before, "{command} {params} changed the document");
    error
}

fn paragraph(doc: &mut DocDocument) -> Value {
    doc.execute("paragraph.dialog", json!({ "path": [0] })).unwrap()["props"].clone()
}

#[test]
fn an_old_paragraph_member_is_refused_with_its_name() {
    let mut doc = document();
    refused(&mut doc, "paragraph.set", json!({ "props": { "indentFirst": 36 } }), &["indentFirstLine", "indentFirst"]);
    refused(&mut doc, "style.set", json!({ "style": "Normal", "paragraph": { "indentFirst": 20 } }), &["indentFirstLine"]);
    // The stored name is taken.
    doc.execute("paragraph.set", json!({ "props": { "indentFirstLine": 36 } })).unwrap();
    assert_eq!(paragraph(&mut doc)["indentFirstLine"], 36.0);
}

#[test]
fn a_member_no_paragraph_has_is_refused() {
    let mut doc = document();
    refused(&mut doc, "paragraph.set", json!({ "props": { "indentFirstLine": 18, "spaceBefroe": 12 } }), &["`props.spaceBefroe`", "12"]);
    refused(&mut doc, "style.set", json!({ "style": "Normal", "paragraph": { "spaceBefroe": 12 } }), &["`paragraph.spaceBefroe`"]);
    refused(&mut doc, "format.set", json!({ "props": { "bold": true, "itallic": true } }), &["`props.itallic`"]);
    assert!(paragraph(&mut doc).get("indentFirstLine").is_none(), "nothing of the refused call is applied");
}

#[test]
fn props_given_as_a_list_are_refused_not_read_by_position() {
    let mut doc = document();
    refused(&mut doc, "paragraph.set", json!({ "props": [null, "center"] }), &["`props`", "object"]);
    refused(&mut doc, "style.set", json!({ "style": "Normal", "paragraph": [null, "center"] }), &["`paragraph`", "object"]);
    refused(&mut doc, "format.set", json!({ "props": [true] }), &["`props`", "object"]);
}

#[test]
fn a_tables_old_or_unknown_member_and_a_list_for_an_object_are_refused() {
    let mut doc = document();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 3 })).unwrap();
    refused(&mut doc, "table.properties", json!({ "cell": { "span": 2 } }), &["`cell.span`", "columnSpan", "table.merge"]);
    refused(&mut doc, "table.properties", json!({ "cell": { "verticalAlgn": "center" } }), &["`cell.verticalAlgn`", "\"center\""]);
    refused(&mut doc, "table.properties", json!({ "row": { "repeatHeadr": true } }), &["`row.repeatHeadr`"]);
    refused(&mut doc, "table.properties", json!({ "cellInsets": [1, 2, 3, 4] }), &["`cellInsets`", "[1,2,3,4]"]);
    // The forms it reads are taken.
    doc.execute("table.properties", json!({ "cell": { "verticalAlign": "center" }, "row": { "repeatHeader": true }, "cellInsets": { "left": 4 } }))
        .unwrap();
}

#[test]
fn a_story_in_another_form_is_refused_not_read_as_the_carets() {
    let mut doc = document();
    refused(&mut doc, "file.paragraph", json!({ "path": [0], "story": "header" }), &["`story`", "\"header\""]);
    refused(&mut doc, "paragraph.dialog", json!({ "path": [0], "story": { "part": "1" } }), &["`story`"]);
    doc.execute("file.paragraph", json!({ "path": [0], "story": "body" })).unwrap();
}

#[test]
fn an_agents_plain_parameter_of_another_kind_is_refused_not_read_as_left_out() {
    let mut doc = document();
    let agent = kition_doc_engine::Origin::agent("agent:test");
    // The paragraph the agent's calls act on, by its id.
    let inspected = doc.inspect().unwrap().to_string();
    let at = inspected.find("\"para:").unwrap() + 1;
    let paragraph = &inspected[at..at + 13];
    for (command, params, words) in [
        ("paragraph.insert", json!({ "after": paragraph, "text": 3 }), ["`text`", "3"]),
        ("paragraph.insert", json!({ "after": paragraph, "text": ["a", "b"] }), ["`text`", "list"]),
    ] {
        let before = doc.save(None).unwrap();
        let error = doc.execute_as(command, params.clone(), &agent).unwrap_err();
        for word in words {
            assert!(error.contains(word), "{command} {params}: {error:?} does not say {word}");
        }
        assert_eq!(doc.save(None).unwrap(), before, "{command} {params} changed the document");
    }
    doc.execute_as("paragraph.insert", json!({ "after": paragraph, "text": "Second" }), &agent).unwrap();
    // A person's call is refused by the command itself.
    refused(&mut doc, "field.insertDocProperty", json!({ "name": 3 }), &["`name`", "3"]);
    // `null` is a value left out.
    doc.execute("file.render", json!({ "scale": null, "maxSize": 32 })).unwrap();
}

#[test]
fn a_table_styles_band_size_in_another_form_is_refused() {
    let mut doc = document();
    refused(&mut doc, "table.newStyle", json!({ "name": "Banded", "bandSize": "2" }), &["`bandSize`", "\"2\""]);
    refused(&mut doc, "table.newStyle", json!({ "name": "Banded", "paragraph": { "spaceBefroe": 6 } }), &["`paragraph.spaceBefroe`"]);
    doc.execute("table.newStyle", json!({ "name": "Banded", "bandSize": 2 })).unwrap();
}

/// A command takes each parameter its answer to a wrong one names.
#[test]
fn a_new_chart_takes_its_labels_and_axes() {
    let mut doc = document();
    refused(&mut doc, "chart.insert", json!({ "xTitle": "Fish" }), &["`xTitle`", "axes"]);
    let axes = json!([{ "id": 1, "title": "Fish" }, { "id": 2, "title": "Tonnes", "max": 40 }]);
    let chart = json!({ "categories": ["Cod"], "series": [{ "name": "2030", "values": [12] }], "labels": { "value": true }, "axes": axes });
    let id = doc.execute("chart.insert", chart).unwrap()["id"].clone();
    let described = doc.execute("drawing.describe", json!({ "ids": [id] })).unwrap()["objects"][0]["chart"].clone();
    assert_eq!(described["labels"]["value"], true, "{described}");
    let titles: Vec<&Value> = described["axes"].as_array().unwrap().iter().map(|axis| &axis["title"]).collect();
    assert!(titles.contains(&&json!("Fish")) && titles.contains(&&json!("Tonnes")), "{described}");
}

#[test]
fn ink_is_erased_at_a_point() {
    let mut doc = document();
    let strokes = json!([{ "points": [[100, 300], [200, 300]] }, { "points": [[100, 400], [200, 400]] }]);
    doc.execute("drawing.ink", json!({ "strokes": strokes })).unwrap();
    let erased = doc.execute("drawing.erase", json!({ "x": 150, "y": 303, "radius": 5 })).unwrap();
    assert_eq!(erased["erased"], 1, "{erased}");
    let left = doc.execute("drawing.describe", json!({})).unwrap()["objects"].clone();
    assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
}
