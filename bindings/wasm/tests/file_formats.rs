//! The files a document is saved to: a `.docx` carries the document id (D5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::io::Read;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

fn part(package: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
    Some(text)
}

/// `doc.file.docx/doc-id`: a saved `.docx` holds Kition's custom XML part naming the document's
/// id, related from the document; opened again elsewhere (a new engine, as in another workspace)
/// it is the same document, and saved again it carries the same id.
#[test]
fn a_saved_docx_carries_the_document_id_and_opens_as_the_same_document() {
    let mut doc = DocDocument::create("Plan.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Hello" })).unwrap();
    let id = doc.doc_id().expect("an edited document has its replica");
    let saved = doc.save(Some("Plan.docx")).unwrap();
    let item = part(&saved, "customXml/item1.xml").expect("Kition's part");
    assert!(item.contains(r#"<kition xmlns="urn:kition:doc:1"><docId>"#) && item.contains(&id), "{item}");
    assert!(part(&saved, "customXml/itemProps1.xml").unwrap().contains("ds:itemID="));
    assert!(part(&saved, "word/_rels/document.xml.rels").unwrap().contains(r#"Target="../customXml/item1.xml""#));
    assert!(part(&saved, "[Content_Types].xml").unwrap().contains(r#"PartName="/customXml/itemProps1.xml""#));

    // Opened by another engine: the same document, before and after an edit.
    let mut other = DocDocument::open("Plan.docx", &saved).unwrap();
    other.execute("text.insert", json!({ "text": " again" })).unwrap();
    assert_eq!(other.doc_id().as_deref(), Some(id.as_str()));
    let again = other.save(Some("Plan.docx")).unwrap();
    assert_eq!(kition_doc_kit::kdm_model::docx_doc_id(&again).as_deref(), Some(id.as_str()));
    // Opened and saved with no edit, the file still carries it, once.
    let untouched = DocDocument::open("Plan.docx", &again).unwrap().save(Some("Plan.docx")).unwrap();
    assert_eq!(kition_doc_kit::kdm_model::docx_doc_id(&untouched).as_deref(), Some(id.as_str()));
    let rels = part(&untouched, "word/_rels/document.xml.rels").unwrap();
    assert_eq!(rels.matches("relationships/customXml\"").count(), 1, "{rels}");
}
