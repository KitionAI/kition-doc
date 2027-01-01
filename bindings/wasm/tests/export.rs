//! `file.export`: the File tab's Export buttons and the agent's `doc_export` take the file's bytes
//! from the engine as base64 and hand them to the host, which writes the new file (Kit UI protocol
//! `host/write` mode `export`, KHP A41). The engine writes nothing and the document stays as it was.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_doc_doc::StoryRef;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn document() -> DocDocument {
    let mut doc = DocDocument::create("Report.docx", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Quarterly report" })).unwrap();
    doc
}

fn bytes(answer: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()
}

#[test]
fn exports_the_document_as_pdf_bytes_without_changing_it() {
    let mut doc = document();
    let (revision, dirty, saved) = (doc.revision(), doc.dirty(), doc.save(None).unwrap());
    let answer = doc.execute("file.export", json!({ "format": "pdf" })).unwrap();
    let pdf = bytes(&answer);
    assert!(pdf.starts_with(b"%PDF-"), "{:?}", &pdf[..8.min(pdf.len())]);
    assert_eq!(answer["format"], "pdf");
    assert_eq!(answer["extension"], "pdf");
    assert_eq!(answer["mime"], "application/pdf");
    assert_eq!(answer["bytes"], pdf.len());
    assert!(answer.get("path").is_none(), "the host names and writes the file");
    assert_eq!((doc.revision(), doc.dirty()), (revision, dirty));
    assert_eq!(doc.save(None).unwrap(), saved);
}

#[test]
fn exports_one_page_as_a_png_at_a_scale() {
    let mut doc = document();
    let answer = doc.execute("file.export", json!({ "format": "png", "pages": "1", "scale": 1 })).unwrap();
    let png = bytes(&answer);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!((answer["mime"].as_str(), answer["extension"].as_str()), (Some("image/png"), Some("png")));
    // A Letter page at 1 pixel per point.
    assert_eq!((answer["pixelWidth"].as_u64(), answer["pixelHeight"].as_u64()), (Some(612), Some(792)));
    let decoded = image::load_from_memory(&png).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (612, 792));
    let double = doc.execute("file.export", json!({ "format": "png" })).unwrap();
    assert_eq!(double["pixelWidth"].as_u64(), Some(1224), "2 pixels per point by default");
}

/// A page set up as landscape came out upright: the exported file has the paper turned.
#[test]
fn exports_a_landscape_page_on_its_side() {
    let mut doc = document();
    doc.execute("page.pageSetup", json!({ "section": { "orientation": "landscape" } })).unwrap();
    let pdf = String::from_utf8_lossy(&bytes(&doc.execute("file.export", json!({ "format": "pdf" })).unwrap())).into_owned();
    let boxes: Vec<&str> = pdf.split("/MediaBox").skip(1).filter_map(|rest| rest.split_once('[')?.1.split(']').next()).map(str::trim).collect();
    assert_eq!(boxes, ["0 0 792 612"]);
    let png = doc.execute("file.export", json!({ "format": "png", "scale": 1 })).unwrap();
    assert_eq!((png["pixelWidth"].as_u64(), png["pixelHeight"].as_u64()), (Some(792), Some(612)));
}

/// The bookmarks of the exported PDF are the headings. One given a style made from it was left out.
#[test]
fn a_heading_given_a_style_made_from_it_stays_in_the_bookmarks_of_the_pdf() {
    let mut doc = document();
    for name in ["Scope", "Extensions"] {
        doc.execute("text.newParagraph", json!({})).unwrap();
        doc.execute("text.insert", json!({ "text": name })).unwrap();
        doc.execute("paragraph.style", json!({ "style": "Heading 1" })).unwrap();
    }
    let bookmarks = |doc: &mut DocDocument| {
        let pdf = String::from_utf8_lossy(&bytes(&doc.execute("file.export", json!({ "format": "pdf" })).unwrap())).into_owned();
        let outline = pdf.split("endobj").filter(|object| object.contains("/Parent") && object.contains("/Dest") && object.contains("/Title"));
        let mut names: Vec<String> =
            outline.filter_map(|item| Some(item.split_once("/Title")?.1.split_once('(')?.1.split(')').next()?.to_owned())).collect();
        names.sort();
        names
    };
    assert_eq!(bookmarks(&mut doc), ["Extensions", "Scope"]);
    doc.execute("style.add", json!({ "name": "Mine" })).unwrap();
    assert_eq!(bookmarks(&mut doc), ["Extensions", "Scope"]);
    doc.execute("style.add", json!({ "name": "Plain", "basedOn": "Normal" })).unwrap();
    assert_eq!(bookmarks(&mut doc), ["Extensions", "Scope"]);
}

#[test]
fn refuses_a_format_or_page_it_cannot_write() {
    let mut doc = document();
    let error = doc.execute("file.export", json!({ "format": "odt" })).unwrap_err();
    assert!(error.contains("pdf") && error.contains("png") && error.contains("docx"), "{error}");
    let error = doc.execute("file.export", json!({ "format": "png", "pages": "9" })).unwrap_err();
    assert!(error.contains("no page 9"), "{error}");
    assert!(doc.execute("file.export", json!({})).is_err(), "a format is required");
    assert!(doc.execute("file.export", json!({ "format": "pdf", "path": "/tmp/x.pdf" })).is_err(), "no file system");
}

/// A `.kdoc` with two paragraphs and a table.
fn notes() -> DocDocument {
    let mut doc = DocDocument::create("Notes.kdoc", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Harbour works" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "The quay wall" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("table.insert", json!({ "cells": [["Stone", "1200"], ["Labour", "450"]] })).unwrap();
    doc
}

fn export_as_word(doc: &mut DocDocument) -> Value {
    doc.execute("file.export", json!({ "format": "docx" })).unwrap()
}

/// What `package`, a file `name`, holds.
fn read(name: &str, package: &[u8]) -> kition_doc_doc::Document {
    kition_doc_kit::kdm_model::decode(name, package).unwrap()
}

/// A `.kdoc` is exported as the Word document it is, and stays the `.kdoc` it was.
#[test]
fn a_kdoc_is_exported_as_a_word_document_that_opens_the_same() {
    // The file itself, opened: a `.kdoc`, not the Word document a save without a name writes.
    let saved = notes().save(Some("Notes.kdoc")).unwrap();
    assert!(kition_doc_kit::kdm_model::kdoc::KDOC.read(&saved).is_ok(), "a .kdoc");
    let mut doc = DocDocument::open("Notes.kdoc", &saved).unwrap();
    let (revision, dirty) = (doc.revision(), doc.dirty());
    let answer = export_as_word(&mut doc);
    let docx = bytes(&answer);
    assert_eq!((answer["format"].as_str(), answer["extension"].as_str()), (Some("docx"), Some("docx")));
    assert_eq!(answer["bytes"], docx.len());
    assert!(answer.get("note").is_none(), "nothing of it is left out: {answer}");
    let (was, is) = (read("Notes.kdoc", &saved), read("Notes.docx", &docx));
    assert!(was.plain_text(StoryRef::Body).contains("The quay wall"));
    assert_eq!(is.plain_text(StoryRef::Body), was.plain_text(StoryRef::Body));
    assert_eq!(is.para_paths(StoryRef::Body), was.para_paths(StoryRef::Body), "the table's cells too");
    DocDocument::open("Notes.docx", &docx).unwrap();
    assert_eq!((doc.revision(), doc.dirty()), (revision, dirty));
    assert!(doc.save(Some("Notes.kdoc")).unwrap() == saved);
    // It is the whole document, and no picture of it.
    for params in [json!({ "format": "docx", "pages": "1" }), json!({ "format": "docx", "scale": 2 })] {
        let error = doc.execute("file.export", params).unwrap_err();
        assert!(error.contains("does not apply to docx"), "{error}");
    }
}

/// What a Word document does not hold of a `.kdoc` is said: how hard the pen was pressed, and which
/// account wrote a comment. The line and the comment are there.
#[test]
fn an_export_as_a_word_document_says_what_it_leaves_out() {
    let mut doc = notes();
    let ink = |points: Value| json!({ "strokes": [{ "points": points }], "placement": { "page": "page:1" } });
    doc.execute("drawing.ink", ink(json!([[100, 60], [140, 80], [180, 60]]))).unwrap();
    assert!(export_as_word(&mut doc).get("note").is_none(), "a stroke that says no pressure");
    doc.execute("drawing.ink", ink(json!([[100, 100, 0.4], [140, 120, 0.4], [180, 100, 0.4]]))).unwrap();
    assert_eq!(export_as_word(&mut doc)["note"], "The .docx does not hold the pressure of 1 pen stroke.", "pressed the same all along, and lighter");
    doc.execute("drawing.ink", ink(json!([[100, 200, 0.2], [140, 220, 0.9], [180, 200, 0.4]]))).unwrap();
    let pressures = |doc: &kition_doc_doc::Document| -> Vec<Vec<f64>> {
        let strokes = doc.shapes().into_iter().filter_map(|(_, object)| object.ink().map(|ink| ink.points.iter().map(|point| point[2]).collect()));
        let mut all: Vec<Vec<f64>> = strokes.collect();
        all.sort_by(|a, b| a.partial_cmp(b).unwrap());
        all
    };
    let kept = read("Notes.kdoc", &doc.save(Some("Notes.kdoc")).unwrap());
    assert_eq!(pressures(&kept), [vec![0.2, 0.9, 0.4], vec![0.4; 3], vec![0.5; 3]], "the document has them");
    let end = |off: u32| json!({ "story": "body", "path": [0], "off": off });
    doc.execute("select.range", json!({ "anchor": end(0), "focus": end(7) })).unwrap();
    doc.execute("comment.add", json!({ "body": "Which one?", "author": "person:ada", "name": "Ada" })).unwrap();
    let answer = export_as_word(&mut doc);
    assert_eq!(answer["note"], "The .docx does not hold the pressure of 2 pen strokes; the account of who wrote 1 comment: the name is there.");
    let is = read("Notes.docx", &bytes(&answer));
    assert_eq!(pressures(&is), vec![vec![0.5; 3]; 3], "the lines are there, pressed alike");
    let comments: Vec<(&str, String)> =
        is.comments.values().map(|comment| (comment.author.as_str(), is.plain_text(StoryRef::Part(comment.part)))).collect();
    assert_eq!(comments, [("Ada", "Which one?".to_owned())]);
}

/// Whom a comment mentions is in it by name: the note says so without the person's account.
#[test]
fn an_export_as_a_word_document_says_whose_account_it_leaves_out() {
    let mut doc = notes();
    let mention = json!([{ "person": "person:ben", "name": "Ben", "start": 4, "length": 4 }]);
    doc.execute("select.range", span(0, 7)).unwrap();
    doc.execute("comment.add", json!({ "body": "Ask @Ben", "author": "person:ada", "name": "Ada", "mentions": mention })).unwrap();
    let answer = export_as_word(&mut doc);
    let note = answer["note"].as_str().unwrap();
    assert_eq!(
        note,
        "The .docx does not hold the account of who wrote 1 comment: the name is there; the account of whom 1 comment mentioned: the name is there."
    );
    let is = read("Notes.docx", &bytes(&answer));
    let bodies: Vec<String> = is.comments.values().map(|comment| is.plain_text(StoryRef::Part(comment.part))).collect();
    assert_eq!(bodies, ["Ask @Ben"]);
}

/// The text from `from` to `to` of the first paragraph.
fn span(from: u32, to: u32) -> Value {
    let end = |off: u32| json!({ "story": "body", "path": [0], "off": off });
    json!({ "anchor": end(from), "focus": end(to) })
}

/// The threads of a document (what each comment says, whether it is a reply, whether the thread is
/// resolved), its first paragraph in runs (the text, bold, inserted, deleted), and whether changes are tracked.
type Told = (Vec<(String, bool, bool)>, Vec<(String, bool, bool, bool)>, bool);

fn told(doc: &kition_doc_doc::Document) -> Told {
    let resolved = |comment: &kition_doc_doc::Comment| comment.parent.map_or(comment.resolved, |thread| doc.comments[&thread].resolved);
    let mut threads: Vec<_> =
        doc.comments.values().map(|comment| (doc.plain_text(StoryRef::Part(comment.part)), comment.parent.is_some(), resolved(comment))).collect();
    threads.sort();
    let paragraph = doc.para(StoryRef::Body, &doc.para_paths(StoryRef::Body)[0]).unwrap();
    let mut at = 0;
    let mut runs: Vec<(String, bool, bool, bool)> = Vec::new();
    for run in &paragraph.runs {
        let text: String = paragraph.text[at..at + run.len].chars().filter(|c| *c != kition_doc_doc::para::OBJ).collect();
        at += run.len;
        let look = (run.props.bold == Some(true), run.props.ins.is_some(), run.props.del.is_some());
        match runs.last_mut().filter(|last| (last.1, last.2, last.3) == look) {
            Some(last) => last.0.push_str(&text),
            None => runs.push((text, look.0, look.1, look.2)),
        }
    }
    (threads, runs, doc.settings.track_changes)
}

/// The replies of a `.kdoc` and the thread that is resolved, its bold words, its tracked changes and that
/// changes are tracked are in the Word document made of it as well.
#[test]
fn a_word_document_made_of_a_kdoc_holds_its_threads_changes_and_settings() {
    let mut doc = notes();
    doc.execute("select.range", span(0, 7)).unwrap();
    doc.execute("format.bold", json!({ "value": true })).unwrap();
    let thread = doc.execute("comment.add", json!({ "body": "Which one?" })).unwrap()["id"].clone();
    doc.execute("comment.reply", json!({ "id": thread, "body": "The old one" })).unwrap();
    doc.execute("comment.resolve", json!({ "id": thread })).unwrap();
    doc.execute("select.range", span(8, 13)).unwrap();
    doc.execute("comment.add", json!({ "body": "All of them?" })).unwrap();
    doc.execute("change.track", json!({ "value": true })).unwrap();
    doc.execute("select.range", span(8, 13)).unwrap();
    doc.execute("text.insert", json!({ "text": "repairs" })).unwrap();
    let kdoc = doc.save(Some("Notes.kdoc")).unwrap();
    let mut doc = DocDocument::open("Notes.kdoc", &kdoc).unwrap();
    let answer = export_as_word(&mut doc);
    assert!(answer.get("note").is_none(), "{answer}");
    let (was, is) = (told(&read("Notes.kdoc", &kdoc)), told(&read("Notes.docx", &bytes(&answer))));
    assert_eq!(is, was);
    let (threads, runs, tracked) = is;
    let said = |text: &str, reply: bool, resolved: bool| (text.to_owned(), reply, resolved);
    assert_eq!(threads, [said("All of them?", false, false), said("The old one", true, true), said("Which one?", false, true)]);
    let bold: String = runs.iter().filter(|run| run.1).map(|run| run.0.as_str()).collect();
    let inserted: String = runs.iter().filter(|run| run.2).map(|run| run.0.as_str()).collect();
    let deleted: String = runs.iter().filter(|run| run.3).map(|run| run.0.as_str()).collect();
    assert_eq!((bold.as_str(), inserted.as_str(), deleted.as_str(), tracked), ("Harbour", "repairs", "works", true));
}

/// A document with a password is exported as a Word document that opens with it alone.
#[test]
fn an_exported_word_document_takes_the_password_of_the_document() {
    use kition_doc_engine::io::{needs_password, open_bytes_with};
    let mut doc = document();
    doc.execute("file.encrypt", json!({ "password": "tide" })).unwrap();
    let answer = export_as_word(&mut doc);
    assert!(answer.get("note").is_none(), "{answer}");
    let file = bytes(&answer);
    assert!(needs_password(&open_bytes_with("Report.docx", &file, None).unwrap_err()));
    let (opened, _) = open_bytes_with("Report.docx", &file, Some("tide")).unwrap();
    assert_eq!(opened.plain_text(StoryRef::Body), "Quarterly report");
}

/// kit.json declares what `file.export` writes, for the host's export check and the agent's
/// `doc_export` (`exports`, `agent.export`).
#[test]
fn the_manifest_declares_the_exports() {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let exports: Vec<(&str, &str, &str)> = manifest["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["extension"].as_str().unwrap(), entry["mime"].as_str().unwrap(), entry["command"].as_str().unwrap()))
        .collect();
    let docx = ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "file.export");
    assert_eq!(exports, [("pdf", "application/pdf", "file.export"), ("png", "image/png", "file.export"), docx]);
    assert_eq!(manifest["agent"]["export"], json!({ "command": "file.export", "data": "data" }));
    let mut doc = document();
    for (extension, mime, command) in exports {
        let answer = doc.execute(command, json!({ "format": extension })).unwrap();
        assert_eq!((answer["extension"].as_str(), answer["mime"].as_str()), (Some(extension), Some(mime)));
        assert!(!bytes(&answer).is_empty());
    }
}
