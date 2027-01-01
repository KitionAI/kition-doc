//! What `doc_query` reads of the document's structured values (sections, styles, lists, tables,
//! tracked changes, fields) goes back through a batch's `set` unchanged: each value written at the
//! path it was read from leaves the document as it was. Comments are written by the comment commands
//! alone: a `set` of any value of them is refused, and leaves the document as it was too.

use serde_json::{Value, json};

use super::{Fixture, document};
use kition_kit::KitDocument;
use kition_kits::tools::Guard;

/// A document holding one of each: a table with set insets, a comment, a style, a list, a field
/// and a tracked insertion.
fn bytes() -> Vec<u8> {
    let mut doc = document();
    let run = |doc: &mut kition_doc_kit::DocDocument, command: &str, params: Value| {
        doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
    };
    run(&mut doc, "select.range", json!({ "anchor": { "block": 0, "off": 0 }, "focus": { "block": 0, "off": 5 } }));
    run(&mut doc, "comment.add", json!({ "body": "Check this", "name": "Ann Lee" }));
    run(&mut doc, "style.add", json!({ "name": "Quote Box" }));
    run(&mut doc, "caret.set", json!({ "pos": { "block": 1, "off": 0 } }));
    run(&mut doc, "paragraph.bullets", json!({}));
    run(&mut doc, "caret.set", json!({ "pos": { "block": 2, "off": 5 } }));
    run(&mut doc, "field.insert", json!({ "code": "PAGE", "result": "1" }));
    run(&mut doc, "caret.set", json!({ "pos": { "block": 4, "off": 16 } }));
    run(&mut doc, "text.newParagraph", json!({}));
    run(&mut doc, "table.insert", json!({ "rows": 2, "columns": 2 }));
    run(&mut doc, "table.cellInsets", json!({ "top": 2, "left": 6, "bottom": 2, "right": 6 }));
    run(&mut doc, "change.track", json!({ "value": true }));
    run(&mut doc, "caret.set", json!({ "pos": { "block": 3, "off": 0 } }));
    run(&mut doc, "text.insert", json!({ "text": "New " }));
    doc.save(None).unwrap()
}

/// Reads `fields` of the objects `ask` names, writes each value back where it was read with
/// `set`, and reads again: every value is as it was. Answers what went wrong.
async fn back(f: &Fixture, ask: Value, fields: &[&str], map_fields: &[&str]) -> Vec<String> {
    let mut ask = ask;
    ask["fields"] = json!(fields);
    let read = f.call("query", ask.clone()).await.unwrap_or_else(|error| panic!("query {ask}: {error}"));
    let objects = read["objects"].as_array().cloned().unwrap_or_default();
    assert!(!objects.is_empty(), "nothing read for {ask}");
    let mut problems = Vec::new();
    for object in &objects {
        let target = object["id"].clone();
        for field in fields.iter().filter(|field| **field != "id") {
            let value = &object["fields"][*field];
            if value.is_null() {
                continue;
            }
            // A map of values is written entry by entry (`map.set`), the others whole.
            let ops: Vec<Value> = match value.as_object().filter(|_| map_fields.contains(field)) {
                Some(entries) => entries
                    .iter()
                    .map(|(key, entry)| json!({ "op": "map.set", "target": target, "field": field, "key": key, "value": entry }))
                    .collect(),
                None => vec![json!({ "op": "set", "target": target, "field": field, "value": value })],
            };
            for op in ops {
                let before = f.basis().await;
                match f.batch(json!({ "ops": [op.clone()] })).await {
                    Err(error) => problems.push(format!("{op}: {error}")),
                    // The value written is the one read: no change, no new revision.
                    Ok(answer) if f.basis().await != before => {
                        problems.push(format!("{op} changed the document: {answer}"));
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    let again = f.call("query", ask.clone()).await.unwrap();
    if again["objects"] != read["objects"] {
        problems.push(format!("{ask}: read {} then {}", read["objects"], again["objects"]));
    }
    problems
}

/// Reads `fields` of the comment objects `ask` names and writes each value back with `set`: every one
/// is refused as read-only, and the document stays at its revision. Answers what went wrong.
async fn refused(f: &Fixture, mut ask: Value, fields: &[&str]) -> Vec<String> {
    ask["fields"] = json!(fields);
    let read = f.call("query", ask.clone()).await.unwrap_or_else(|error| panic!("query {ask}: {error}"));
    let objects = read["objects"].as_array().cloned().unwrap_or_default();
    assert!(!objects.is_empty(), "nothing read for {ask}");
    let before = f.basis().await;
    let mut problems = Vec::new();
    for object in &objects {
        for field in fields {
            let op = json!({ "op": "set", "target": object["id"], "field": field, "value": object["fields"][*field] });
            match f.batch(json!({ "ops": [op.clone()] })).await {
                Err(error) if error["error"]["code"] == "read-only" => {}
                other => problems.push(format!("{op} is not refused as read-only: {other:?}")),
            }
        }
    }
    if f.basis().await != before {
        problems.push(format!("{ask}: a refused write changed the document"));
    }
    problems
}

#[tokio::test]
async fn structured_values_go_back_through_set_unchanged() {
    let f = Fixture::with(Guard::Premise, &bytes());
    let texts = f.texts();
    let mut problems = Vec::new();
    // Sections, styles and lists, on the root.
    problems.extend(back(&f, json!({ "objects": ["document"] }), &["lastSection", "styles", "lists"], &["styles", "lists"]).await);
    // Every paragraph's properties (its style, its list).
    let body = f.call("query", json!({ "follow": "body", "fields": ["id", "kind", "table", "text"] })).await.unwrap();
    let blocks = body["objects"].as_array().cloned().unwrap();
    let paragraphs: Vec<Value> = blocks.iter().filter(|b| b["fields"]["kind"] == "paragraph").map(|b| b["id"].clone()).collect();
    problems.extend(back(&f, json!({ "objects": paragraphs }), &["paragraph"], &[]).await);
    // The table, its rows and its cells.
    let table = blocks.iter().find(|b| b["fields"]["kind"] == "table").map(|b| b["fields"]["table"].clone()).unwrap();
    problems.extend(back(&f, json!({ "objects": [table] }), &["props"], &[]).await);
    let rows = f.call("query", json!({ "objects": [table], "follow": "rows", "fields": ["id"] })).await.unwrap();
    let rows: Vec<Value> = rows["objects"].as_array().unwrap().iter().map(|row| row["id"].clone()).collect();
    problems.extend(back(&f, json!({ "objects": rows }), &["props"], &[]).await);
    problems.extend(back(&f, json!({ "objects": rows, "follow": "cells" }), &["props"], &[]).await);
    // Tracked changes.
    problems.extend(back(&f, json!({ "objects": ["document"], "follow": "revisions" }), &["props"], &[]).await);
    // The field, an inline object of its paragraph's text.
    let field = blocks
        .iter()
        .flat_map(|b| b["fields"]["text"].as_array().cloned().unwrap_or_default())
        .find_map(|run| run["attributes"]["object"].as_str().map(str::to_owned))
        .unwrap();
    problems.extend(back(&f, json!({ "objects": [field] }), &["value"], &[]).await);
    // The comment thread and its comment, which a batch only reads.
    let listed = f.run(None, json!([{ "command": "comment.list", "params": {} }])).await.unwrap();
    let threads: Vec<Value> = listed["completed"][0]["result"]["threads"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|thread| thread["id"].as_str().map(|id| json!(id)))
        .collect();
    assert!(!threads.is_empty(), "comment.list: {listed}");
    problems.extend(refused(&f, json!({ "objects": threads }), &["anchor", "resolved", "props"]).await);
    problems
        .extend(refused(&f, json!({ "objects": threads, "follow": "comments" }), &["author", "name", "body", "created", "initials", "props"]).await);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // Nothing changed: the file's text is as it was (each write's revision is checked in `back` and `refused`).
    assert_eq!(f.texts(), texts);
    f.close().await;
}

/// `table.insert` answers the new table's tool id, the id a query lists for its block.
#[tokio::test]
async fn a_new_table_answers_its_tool_id() {
    let f = Fixture::with(Guard::Premise, &bytes());
    let at = json!({ "block": 0, "off": 0 });
    let ran = f
        .run(None, json!([{ "command": "select.range", "params": { "anchor": at, "focus": at } }, { "command": "table.insert", "params": { "rows": 2, "columns": 3 } }]))
        .await
        .unwrap();
    let id = ran["completed"][1]["result"]["id"].clone();
    assert!(id.is_string(), "table.insert: {ran}");
    let body = f.call("query", json!({ "follow": "body", "fields": ["id", "kind"] })).await.unwrap();
    let tables: Vec<Value> = body["objects"].as_array().unwrap().iter().filter(|b| b["fields"]["kind"] == "table").map(|b| b["id"].clone()).collect();
    assert!(tables.contains(&id), "{id} among {tables:?}");
    f.close().await;
}
