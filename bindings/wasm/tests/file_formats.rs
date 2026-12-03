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

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(5, 4, |x, y| image::Rgba([x as u8 * 50, y as u8 * 60, 120, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// `doc.assets/no-bytes-in-batches`: a picture inserted is a `kition-asset:` reference in the
/// replica; the changes carry the reference and no picture bytes, and the blob bundles are empty.
/// A peer that takes the changes lacks the bytes (`wantedAssets`) until the editor hands them over
/// from the host's store (`addAsset`), and then shows the picture.
#[test]
fn a_picture_is_a_reference_and_changes_carry_no_bytes() {
    let picture = png();
    let mut a = DocDocument::create("Pictures.docx", 0, 0).unwrap();
    a.execute("text.insert", json!({ "text": "A picture: " })).unwrap();
    let since = a.export_changes(&[]).unwrap();
    let mut b = DocDocument::open_with_replica("Pictures.docx", &[], &since, &[]).unwrap();
    let version = b.version().unwrap();
    a.execute("image.insert", json!({ "data": base64(&picture) })).unwrap();
    let reference = format!("kition-asset:{}", kition_kit::session::sha256_hex(&picture));
    let assets = a.assets();
    assert!(assets.as_array().unwrap().iter().any(|asset| asset["ref"] == reference.as_str() && asset["mime"] == "image/png"), "{assets}");
    assert_eq!(a.asset_bytes(&reference), picture, "the bytes the editor keeps in the host's store");

    let changes = a.export_changes(&version).unwrap();
    assert!(!contains(&changes, &picture), "the change carries no picture bytes");
    assert!(contains(&changes, reference.as_bytes()), "the change carries the reference");
    assert!(a.blobs().unwrap().is_empty() && a.blobs_since(&version).unwrap().is_empty(), "the blob bundles are empty");

    b.import_changes(&changes).unwrap();
    assert_eq!(b.wanted_assets(), [reference.clone()], "the peer reads the picture from the host");
    assert!(b.add_asset(&reference, b"not the picture").is_err(), "bytes that do not hash to the reference are refused");
    assert!(b.add_asset(&reference, &picture).unwrap(), "the picture shows");
    assert!(b.wanted_assets().is_empty());
    assert_eq!(b.asset_bytes(&reference), picture);
    // Saved as a .docx, the bytes go into the package's media.
    let saved = b.save(Some("Pictures.docx")).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&saved)).unwrap();
    let media: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_owned()).filter(|n| n.starts_with("word/media/")).collect();
    assert_eq!(media.len(), 1, "{media:?}");
    let mut bytes = Vec::new();
    zip.by_name(&media[0]).unwrap().read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, picture);
}
