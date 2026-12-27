//! The values the object model declares (`derived`) are answered for every object of their type,
//! `null` where the object has none: a host takes an answer that leaves one out as a failed read.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The derived values each type of the model declares.
fn declared() -> BTreeMap<String, Vec<String>> {
    let schema: Value = serde_json::from_str(include_str!("../../../crates/kdm/kdm-model/model/schema.json")).unwrap();
    let types = schema["types"].as_object().unwrap().iter();
    types.filter_map(|(ty, def)| Some((ty.clone(), def["derived"].as_object()?.keys().cloned().collect()))).collect()
}

/// The values answered, by the object's id.
fn answered(doc: &DocDocument, ids: &[Value], names: &[String]) -> BTreeMap<String, BTreeSet<String>> {
    let answer = doc.derived(ids, names).unwrap();
    answer.into_iter().map(|object| (object.id.as_str().unwrap().to_owned(), object.values.keys().cloned().collect())).collect()
}

#[test]
fn a_joined_paragraph_still_answers_for_its_block() {
    let mut doc = DocDocument::create("Report.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "First" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "Second" })).unwrap();
    let second = doc.execute("file.paragraph", json!({ "path": [1] })).unwrap();
    let number = second["paragraph"]["props"]["paragraphId"].as_u64().unwrap();
    let id = json!(format!("para:{number:08X}"));
    doc.snapshot().unwrap();
    let start = json!({ "block": 1, "off": 0 });
    doc.execute("select.range", json!({ "anchor": start, "focus": start })).unwrap();
    doc.execute("text.backspace", json!({})).unwrap();
    let ids = std::slice::from_ref(&id);
    assert_eq!(doc.gone(ids, &[]).unwrap(), ids);
    let all = doc.derived(&[], &[]).unwrap();
    let joined = all.iter().find(|item| item.id == id).unwrap();
    assert!(declared()["Block"].iter().all(|name| joined.values.get(name) == Some(&Value::Null)));
    let one = answered(&doc, ids, &["comments".into()]);
    assert_eq!(one, BTreeMap::from([(id.as_str().unwrap().to_owned(), BTreeSet::from(["comments".into()]))]));
}

/// Paragraphs, a table with its rows and a footnote: what one kind of object has another has not, and
/// that is answered too.
#[test]
fn every_declared_value_is_answered_for_every_object_of_its_type() {
    let mut doc = DocDocument::create("Report.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Quarterly report" })).unwrap();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
    doc.execute("footnote.insert", json!({})).unwrap();
    let declared = declared();
    let answers = answered(&doc, &[], &[]);
    let missing = |id: &str, ty: &str| {
        let values = answers.get(id).unwrap_or_else(|| panic!("{id} is not answered: {answers:?}"));
        declared[ty].iter().filter(|name| !values.contains(*name)).cloned().collect::<Vec<_>>()
    };
    assert_eq!(missing("document", "Document"), Vec::<String>::new());
    let of = |prefix: &str| answers.keys().filter(|id| id.starts_with(prefix)).cloned().collect::<Vec<_>>();
    let (paragraphs, tables, rows) = (of("para:"), of("table:"), of("row:"));
    assert!(paragraphs.len() >= 6 && tables.len() == 1 && rows.len() == 2, "{answers:?}");
    for (ids, ty) in [(&paragraphs, "Block"), (&tables, "Block"), (&rows, "Row")] {
        for id in ids {
            assert_eq!(missing(id, ty), Vec::<String>::new(), "{id}");
        }
    }

    // Asked for one value of one object, only that is answered.
    let one = answered(&doc, &[json!(tables[0])], &["inkCount".to_owned()]);
    assert_eq!(one, BTreeMap::from([(tables[0].clone(), BTreeSet::from(["inkCount".to_owned()]))]));
}
