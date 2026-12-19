//! A document's content controls are its fields (`doc.forms.fields/fill-receipt`): `form.listFields`
//! reads every kind, `form.fill` takes each value in its value kind's one JSON form by the
//! field's exact name and answers the receipt, controls of one name are linked, `form.reset`
//! brings the placeholders back, the controls are made, changed and taken away by
//! `form.addField`, `form.setProps`, `form.deleteField` and `form.removeField`, and a document
//! restricted to filling in forms takes edits inside its fields only
//! (`doc.forms.fields/restrict-to-fields`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_doc_doc::Document;
use kition_doc_engine::{MemoryBlobs, Session};
use serde_json::{Value, json};

#[path = "../../../formats/docx/tests/sources/content_controls.rs"]
mod sources;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn session() -> Session {
    Session::new(kition_doc_docx::read(&sources::source()).unwrap())
}

fn listed(s: &mut Session) -> Vec<Value> {
    run(s, "form.listFields", json!({}))["fields"].as_array().unwrap().clone()
}

fn field(s: &mut Session, name: &str) -> Value {
    listed(s).into_iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn set(list: &Value) -> BTreeSet<String> {
    list.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn body_text(s: &mut Session) -> String {
    run(s, "file.text", json!({}))["text"].as_str().unwrap().to_owned()
}

/// A PNG of `w` × `h` pixels.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn every_kind_of_control_is_listed_as_a_field() {
    let mut s = session();
    let fields = listed(&mut s);
    let shown: Vec<(&str, &str, &Value)> =
        fields.iter().map(|f| (f["name"].as_str().unwrap(), f["kind"].as_str().unwrap(), f.get("valueKind").unwrap_or(&Value::Null))).collect();
    // The group, the repeating section and the cover page gallery are no fields.
    assert_eq!(
        shown,
        [
            ("intro", "text", &json!("text")),
            ("client", "text", &json!("text")),
            ("agree", "checkbox", &json!("boolean")),
            ("signed", "date", &json!("date")),
            ("city", "comboBox", &json!("choice")),
            ("size", "listBox", &json!("choice")),
            ("amount", "text", &json!("text")),
            ("logo", "image", &json!("image")),
            ("reference", "text", &json!("text")),
            ("printed", "date", &json!("date")),
        ]
    );
    let value = |name: &str| fields.iter().find(|f| f["name"] == name).unwrap().get("value").cloned();
    assert_eq!(value("intro"), Some(Value::Null), "it shows its placeholder");
    assert_eq!(value("client"), Some(json!("Ada Lovelace")));
    assert_eq!(value("agree"), Some(json!(true)));
    assert_eq!(value("signed"), Some(json!("2026-12-18")));
    assert_eq!(value("city"), Some(json!("b")), "the item shown, by its value");
    assert_eq!(value("size"), Some(json!("s")));
    assert_eq!(value("amount"), Some(json!("12.50")));
    assert_eq!(value("logo"), None, "a picture has no value to read");
    assert_eq!(value("reference"), Some(json!("REF-7")));
    assert_eq!(value("printed"), Some(Value::Null), "a date control without its date");
    let f = |name: &str| fields.iter().find(|f| f["name"] == name).unwrap().clone();
    assert_eq!(f("client")["label"], "Client name");
    assert!(f("agree").get("label").is_none());
    assert_eq!(
        (f("client")["readOnly"].as_bool(), f("size")["readOnly"].as_bool(), f("city")["readOnly"].as_bool()),
        (Some(true), Some(true), Some(false))
    );
    assert_eq!(
        (f("signed")["locked"].as_bool(), f("size")["locked"].as_bool(), f("client")["locked"].as_bool()),
        (Some(true), Some(true), Some(false))
    );
    assert_eq!(f("city")["options"], json!([{ "value": "a", "label": "Alpha" }, { "value": "b", "label": "Beta" }]));
    assert_eq!((f("city")["editable"].as_bool(), f("size")["editable"].as_bool()), (Some(true), Some(false)));
    assert_eq!(f("amount")["multiline"], true);
    assert_eq!(f("printed")["dateFormat"], "d MMMM yyyy");
    assert!(fields.iter().all(|f| f["required"] == false), "a content control has no required flag");
    assert_eq!(run(&mut s, "form.listFields", json!({}))["count"], 10);
}

#[test]
fn filling_answers_the_receipt_in_one_undo_step() {
    let mut s = session();
    let missing = format!("kition-asset:{}", "0".repeat(64));
    let before = listed(&mut s);
    let r = run(
        &mut s,
        "form.fill",
        json!({ "values": {
            "intro": "Line one\nLine two\nLine three",
            "client": "Grace Hopper",
            "agree": false,
            "signed": "2027-01-05",
            "city": "Gamma",
            "size": "l",
            "amount": 99,
            "logo": { "asset": missing, "mime": "image/png" },
            "reference": "REF-8",
            "nobody": "x",
        } }),
    );
    assert_eq!(set(&r["entered"]), names(&["intro", "agree", "signed", "city", "reference"]), "{r}");
    assert_eq!(r["unmatched"], json!(["nobody"]));
    assert_eq!(r["omitted"], json!(["printed"]));
    assert_eq!(r["requiredEmpty"], json!([]));
    let rejected: BTreeSet<(String, String)> = r["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["name"].as_str().unwrap().to_owned(), x["reason"].as_str().unwrap().to_owned()))
        .collect();
    let expected: BTreeSet<(String, String)> = [("client", "locked"), ("size", "locked"), ("amount", "wrongKind"), ("logo", "missingAsset")]
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect();
    assert_eq!(rejected, expected, "{r}");
    assert_eq!(s.undo_label(), Some("Fill In Fields"));

    assert_eq!(field(&mut s, "intro")["value"], "Line one\nLine two\nLine three", "one paragraph a line, in the control");
    assert_eq!(field(&mut s, "agree")["value"], false);
    assert_eq!(field(&mut s, "signed")["value"], "2027-01-05");
    assert_eq!(field(&mut s, "city")["value"], "Gamma", "a combo box takes typed text");
    assert_eq!(field(&mut s, "reference")["value"], "REF-8");
    assert_eq!(field(&mut s, "client")["value"], "Ada Lovelace", "refused: unchanged");
    let text = body_text(&mut s);
    assert!(text.contains("Line one\nLine two\nLine three") && text.contains("\u{2610}2027-01-05Gamma"), "{text}");

    // Each wrong kind; an item that is not one; nothing taken writes nothing and makes no step.
    let steps = s.undo_labels().len();
    let r = run(
        &mut s,
        "form.fill",
        json!({ "values": { "agree": "yes", "signed": "2026-13-01", "reference": "two\nlines", "intro": 3, "city": ["a"] } }),
    );
    assert_eq!(r["entered"], json!([]));
    assert!(r["rejected"].as_array().unwrap().iter().all(|x| x["reason"] == "wrongKind") && r["rejected"].as_array().unwrap().len() == 5, "{r}");
    assert_eq!(s.undo_labels().len(), steps, "no value taken: no undo step");

    // One undo takes every value back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(listed(&mut s), before);
}

#[test]
fn a_list_box_takes_only_its_items_and_dates_show_in_their_format() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Size: " }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "On: " }));
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 6 } }));
    run(
        &mut s,
        "form.addField",
        json!({ "kind": "listBox", "name": "size", "options": [{ "value": "s", "label": "Small" }, { "value": "l", "label": "Large" }] }),
    );
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [1], "off": 4 } }));
    run(&mut s, "form.addField", json!({ "kind": "date", "name": "when", "dateFormat": "d MMMM yyyy" }));
    let r = run(&mut s, "form.fill", json!({ "values": { "size": "Medium" } }));
    assert_eq!(r["rejected"], json!([{ "name": "size", "reason": "notAnOption" }]));
    let r = run(&mut s, "form.fill", json!({ "values": { "size": "l", "when": "2026-12-18" } }));
    assert_eq!(set(&r["entered"]), names(&["size", "when"]));
    assert_eq!(field(&mut s, "size")["value"], "l");
    assert_eq!(field(&mut s, "when")["value"], "2026-12-18");
    let text = body_text(&mut s);
    assert!(text.contains("Large") && text.contains("18 December 2026"), "{text}");
}

#[test]
fn controls_of_one_name_are_one_field_filled_in_every_place() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Between  and us." }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "Signed for ." }));
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 8 } }));
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "party", "label": "Party" }));
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [1], "off": 11 } }));
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "party" }));
    let fields = listed(&mut s);
    assert_eq!(fields.len(), 1, "{fields:?}");
    assert_eq!((fields[0]["name"].as_str(), fields[0]["value"].clone()), (Some("party"), Value::Null));
    let r = run(&mut s, "form.fill", json!({ "values": { "party": "Northwind Ltd" } }));
    assert_eq!(r["entered"], json!(["party"]));
    let text = body_text(&mut s);
    assert_eq!(text.matches("Northwind Ltd").count(), 2, "{text}");
    // Saved and opened again: still one field, filled in both places.
    let back = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
    let mut s = Session::new(back);
    assert_eq!(listed(&mut s), vec![field(&mut s, "party")]);
    assert_eq!(field(&mut s, "party")["value"], "Northwind Ltd");
    assert_eq!(field(&mut s, "party")["label"], "Party");
}

#[test]
fn a_picture_field_takes_an_attachment_by_its_reference() {
    let mut s = session();
    let bytes = png(40, 20);
    let hash = kdm_model::kition_kit::session::sha256_hex(&bytes);
    let mut blobs = MemoryBlobs::default();
    blobs.0.insert(hash.clone(), Arc::from(bytes.as_slice()));
    s.add_blobs(&blobs).unwrap();
    // Not a picture's reference: wrong kind.
    let r = run(&mut s, "form.fill", json!({ "values": { "logo": format!("kition-asset:{hash}") } }));
    assert_eq!(r["rejected"], json!([{ "name": "logo", "reason": "wrongKind" }]));
    let r = run(
        &mut s,
        "form.fill",
        json!({ "values": { "logo": { "asset": format!("kition-asset:{hash}"), "mime": "image/png", "name": "logo.png" } } }),
    );
    assert_eq!(r["entered"], json!(["logo"]), "{r}");
    assert!(s.doc.media.values().any(|m| m.as_slice() == bytes.as_slice()), "the picture is the document's");
    let back = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
    assert!(back.media.values().any(|m| m.as_slice() == bytes.as_slice()), "and is saved with it");
    let mut s = Session::new(back);
    assert_eq!(field(&mut s, "logo")["kind"], "image");
}

#[test]
fn reset_brings_back_the_placeholders() {
    let mut s = session();
    run(&mut s, "form.fill", json!({ "values": { "intro": "Hello", "agree": true, "city": "a", "reference": "R" } }));
    let r = run(&mut s, "form.reset", json!({ "fields": ["intro", "agree"] }));
    assert_eq!(r["fields"], json!(["intro", "agree"]));
    assert_eq!(field(&mut s, "intro")["value"], Value::Null);
    assert_eq!(field(&mut s, "agree")["value"], false);
    assert_eq!(field(&mut s, "city")["value"], "a", "not named: unchanged");
    run(&mut s, "form.reset", json!({}));
    for name in ["city", "reference", "signed"] {
        assert_eq!(field(&mut s, name)["value"], Value::Null, "{name}");
    }
    assert_eq!(field(&mut s, "client")["value"], "Ada Lovelace", "a read-only field keeps its value");
    assert!(s.run("form.reset", &json!({ "fields": ["nobody"] })).is_err());
}

#[test]
fn filled_values_are_saved_and_read_again() {
    let mut s = session();
    run(
        &mut s,
        "form.fill",
        json!({ "values": { "intro": "A\nB", "agree": false, "signed": "2027-03-04", "city": "a", "amount": "7.25", "reference": "REF-9" } }),
    );
    let filled = listed(&mut s);
    let bytes = kition_doc_docx::write(&s.doc).unwrap();
    let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
    assert_eq!(listed(&mut back), filled);
}

#[test]
fn fields_are_added_changed_and_taken_away() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Name: " }));
    let r = run(&mut s, "form.addField", json!({ "kind": "text", "name": "name", "label": "Your name" }));
    assert_eq!(r["field"], "name");
    assert_eq!(field(&mut s, "name")["value"], Value::Null, "a new field shows its placeholder");
    run(&mut s, "form.fill", json!({ "values": { "name": "Ada" } }));
    assert_eq!(body_text(&mut s), "Name: Ada");
    let r = run(&mut s, "form.setProps", json!({ "field": "name", "label": "Full name", "readOnly": true }));
    assert_eq!(r["field"], "name");
    assert_eq!((field(&mut s, "name")["label"].as_str(), field(&mut s, "name")["readOnly"].as_bool()), (Some("Full name"), Some(true)));
    let r = run(&mut s, "form.fill", json!({ "values": { "name": "Grace" } }));
    assert_eq!(r["rejected"], json!([{ "name": "name", "reason": "locked" }]));
    run(&mut s, "form.setProps", json!({ "field": "name", "name": "fullName", "readOnly": false, "locked": true }));
    assert!(s.run("form.removeField", &json!({ "field": "fullName" })).is_err(), "a control that cannot be deleted");
    assert!(s.run("form.setProps", &json!({ "field": "fullName", "options": [] })).is_err(), "options are a list's");
    // Saved and opened again, the field is as it was made.
    let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
    assert_eq!(listed(&mut back), listed(&mut s));
    run(&mut s, "form.setProps", json!({ "field": "fullName", "locked": false }));
    run(&mut s, "form.removeField", json!({ "field": "fullName" }));
    assert!(listed(&mut s).is_empty());
    assert_eq!(body_text(&mut s), "Name: Ada", "its text stays");

    // A check box at the caret; a selection made a field; deleting a field takes its content.
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 9 } }));
    run(&mut s, "text.insert", json!({ "text": " agrees " }));
    run(&mut s, "form.addField", json!({ "kind": "checkbox", "name": "agree", "checked": true }));
    assert_eq!(field(&mut s, "agree")["value"], true);
    run(&mut s, "select.range", json!({ "anchor": { "story": "body", "path": [0], "off": 0 }, "focus": { "story": "body", "path": [0], "off": 4 } }));
    run(&mut s, "form.addField", json!({ "kind": "comboBox", "options": [{ "value": "n", "label": "Name" }] }));
    assert_eq!(field(&mut s, "ComboBox1")["value"], "n", "the selected text is its content");
    run(&mut s, "form.deleteField", json!({ "field": "ComboBox1" }));
    assert!(!body_text(&mut s).starts_with("Name"), "{}", body_text(&mut s));
    assert!(s.run("form.addField", &json!({ "kind": "group" })).is_err());

    // Several paragraphs take a rich text field.
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 0 } }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "Clause" }));
    run(&mut s, "select.range", json!({ "anchor": { "story": "body", "path": [0], "off": 0 }, "focus": { "story": "body", "path": [1], "off": 2 } }));
    assert!(s.run("form.addField", &json!({ "kind": "text" })).is_err(), "plain text stays in one paragraph");
    run(&mut s, "form.addField", json!({ "kind": "richText", "name": "clause" }));
    run(&mut s, "form.fill", json!({ "values": { "clause": "One\nTwo" } }));
    assert_eq!(field(&mut s, "clause")["value"], "One\nTwo");
}

#[test]
fn restricted_to_filling_in_only_the_fields_change() {
    let mut s = session();
    run(&mut s, "file.restrictEditing", json!({ "mode": "forms" }));
    let at = |path: u32, off: usize| json!({ "pos": { "story": "body", "path": [path], "off": off } });
    // Outside every field: refused.
    run(&mut s, "caret.set", at(0, 2));
    assert!(s.run("text.insert", &json!({ "text": "X" })).is_err(), "typing outside the fields");
    // In the combo box (bytes 39..43 of the client paragraph): taken.
    run(&mut s, "caret.set", at(3, 41));
    run(&mut s, "text.insert", json!({ "text": "X" }));
    assert_eq!(field(&mut s, "city")["value"], "BeXta");
    // Deleting past a field's start reaches outside it: refused, and nothing changes.
    let before = listed(&mut s);
    run(
        &mut s,
        "select.range",
        json!({ "anchor": { "story": "body", "path": [3], "off": 0 }, "focus": { "story": "body", "path": [3], "off": 10 } }),
    );
    assert!(s.run("text.delete", &json!({})).is_err());
    assert_eq!(listed(&mut s), before);
    // In the read-only field: refused.
    run(&mut s, "caret.set", at(3, 10));
    assert!(s.run("text.insert", &json!({ "text": "X" })).is_err(), "a read-only field");
    // The fields' commands fill; making or changing fields is refused.
    let r = run(&mut s, "form.fill", json!({ "values": { "reference": "REF-10" } }));
    assert_eq!(r["entered"], json!(["reference"]));
    assert!(s.run("form.addField", &json!({ "kind": "text" })).is_err());
    assert!(s.run("form.setProps", &json!({ "field": "city", "label": "Town" })).is_err());
    assert!(s.run("paragraph.style", &json!({ "style": "Heading 1" })).is_err());

    // Saved: the file's document protection fills in forms only, and reads back so.
    let bytes = kition_doc_docx::write(&s.doc).unwrap();
    let settings = {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/settings.xml").unwrap(), &mut xml).unwrap();
        xml
    };
    assert!(settings.contains(r#"<w:documentProtection w:edit="forms" w:enforcement="1"/>"#), "{settings}");
    let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
    assert_eq!(back.doc.settings.protection.as_deref(), Some("forms"));
    back.run("caret.set", &at(0, 2)).unwrap();
    assert!(back.run("text.insert", &json!({ "text": "X" })).is_err());
    run(&mut back, "file.restrictEditing", json!({ "mode": "none" }));
    run(&mut back, "text.insert", json!({ "text": "X" }));
}

#[test]
fn a_field_added_right_after_another_is_its_own() {
    let mut s = Session::new(Document::new());
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "first" }));
    let end = run(&mut s, "file.selection", json!({}))["focus"]["off"].as_u64().unwrap();
    run(&mut s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": end } }));
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "second" }));
    let r = run(&mut s, "form.fill", json!({ "values": { "first": "A", "second": "B" } }));
    assert_eq!(set(&r["entered"]), names(&["first", "second"]));
    assert_eq!((field(&mut s, "first")["value"].clone(), field(&mut s, "second")["value"].clone()), (json!("A"), json!("B")));
    assert_eq!(body_text(&mut s), "AB");
}
