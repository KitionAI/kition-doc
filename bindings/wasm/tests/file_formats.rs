//! The files a document is saved to: a `.docx` carries no Kition identity (document-data A1).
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

/// Whether `package` holds a Kition document id anywhere (a `<docId>` in a custom XML part).
fn holds_doc_id(package: &[u8]) -> bool {
    let zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    names.iter().filter(|name| name.starts_with("customXml/")).any(|name| part(package, name).is_some_and(|text| text.contains("docId")))
}

/// `doc.file.docx/doc-id`: a saved `.docx` carries no Kition identity (document-data A1: no
/// document id, no Kition part when no comment needs one); opened again elsewhere it is a new KDM
/// state, and saved again it still carries none. The KDM state's own id stays the state's.
#[test]
fn a_saved_docx_carries_no_document_id_and_opens_as_a_new_kdm_state() {
    let mut doc = DocDocument::create("Plan.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Hello" })).unwrap();
    let id = doc.doc_id().expect("an edited document has its KDM state");
    let saved = doc.save(Some("Plan.docx")).unwrap();
    assert!(!holds_doc_id(&saved), "no document id in the file");
    assert!(part(&saved, "customXml/item1.xml").is_none(), "no Kition part without comments that need one");
    assert!(!part(&saved, "word/_rels/document.xml.rels").unwrap().contains("relationships/customXml\""));

    // Opened by another engine: a new KDM state, before and after an edit.
    let mut other = DocDocument::open("Plan.docx", &saved).unwrap();
    other.execute("text.insert", json!({ "text": " again" })).unwrap();
    assert_ne!(other.doc_id().as_deref(), Some(id.as_str()), "the file names no document");
    let again = other.save(Some("Plan.docx")).unwrap();
    assert!(!holds_doc_id(&again));
    // Opened and saved with no edit, the file still carries none.
    let untouched = DocDocument::open("Plan.docx", &again).unwrap().save(Some("Plan.docx")).unwrap();
    assert!(!holds_doc_id(&untouched));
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
/// KDM state; the changes carry the reference and no picture bytes, and the blob bundles are empty.
/// A peer that takes the changes lacks the bytes (`wantedAssets`) until the editor hands them over
/// from the host's store (`addAsset`), and then shows the picture.
#[test]
fn a_picture_is_a_reference_and_changes_carry_no_bytes() {
    let picture = png();
    let mut a = DocDocument::create("Pictures.docx", 0, 0).unwrap();
    a.execute("text.insert", json!({ "text": "A picture: " })).unwrap();
    let since = a.export_changes(&[]).unwrap();
    let mut b = DocDocument::open_with_kdm_state("Pictures.docx", &[], &since, &[]).unwrap();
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
    assert_eq!(b.wanted_assets(), std::slice::from_ref(&reference), "the peer reads the picture from the host");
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

#[test]
fn saving_and_copying_refuse_a_control_character_in_the_title() {
    let fresh = DocDocument::create("Notes.docx", 0, 0).unwrap();
    let opened = DocDocument::open("Notes.docx", &fresh.save(Some("Notes.docx")).unwrap()).unwrap();
    for mut doc in [fresh, opened] {
        doc.execute("file.properties", json!({ "set": { "title": "A\u{1}B" } })).unwrap();
        for result in [doc.save(Some("Notes.docx")), doc.copy_as("Copy.docx")] {
            let error = result.unwrap_err();
            assert!(error.contains("U+0001") && error.contains("AB") && error.contains("no file was written"), "{error}");
        }
        doc.execute("file.properties", json!({ "set": { "title": "AB" } })).unwrap();
        assert!(doc.save(Some("Notes.docx")).unwrap().starts_with(b"PK"));
    }
}

/// The `Block` object ids of a `.kdoc` file's body, and its document id.
fn kdoc_ids(file: &[u8]) -> (String, Vec<String>) {
    let content = kition_doc_kit::kdm_model::kdoc::read(file).unwrap().content;
    let schema = <kition_doc_kit::kdm_model::DocModel as kition_kit::session::KitModel>::schema();
    let kdm_state = kition_kit::kdm::KdmState::load(schema, &content, kition_kit::kdm::ActorId::random()).unwrap();
    let body = kdm_state.list(&kition_kit::kdm::ObjectId::from_string("document"), "body").unwrap();
    (kdm_state.doc_id().to_string(), body.iter().map(|o| o.as_str().to_owned()).collect())
}

fn entries(file: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_owned()).collect()
}

fn entry(file: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    let mut out = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// A document typed, given a picture and a comment by a person.
fn kdoc_document() -> (DocDocument, Vec<u8>) {
    let picture = png();
    let mut doc = DocDocument::create("Notes.kdoc", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Kition document" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "Second paragraph " })).unwrap();
    doc.execute("image.insert", json!({ "data": base64(&picture) })).unwrap();
    doc.execute("select.range", json!({ "anchor": { "story": "body", "path": [0], "off": 0 }, "focus": { "story": "body", "path": [0], "off": 6 } }))
        .unwrap();
    doc.execute("comment.add", json!({ "body": "Check this", "author": "person:ada", "name": "Ada" })).unwrap();
    (doc, picture)
}

/// `doc.file.kdoc/roundtrip`: a `.kdoc` holds `mimetype`, `meta.json` (with the docId) and
/// `content.json`, the picture only as a `kition-asset:` reference and no picture bytes anywhere;
/// opened again it is the same document (docId, object ids), with its text, its picture (once the
/// bytes are handed over) and its comment by the same person.
#[test]
fn a_kdoc_round_trips_with_ids_comment_authors_and_picture_references() {
    let (doc, picture) = kdoc_document();
    let id = doc.doc_id().unwrap();
    let file = doc.save(Some("Notes.kdoc")).unwrap();
    assert_eq!(entries(&file), ["mimetype", "meta.json", "content.json"]);
    let meta: serde_json::Value = serde_json::from_slice(&entry(&file, "meta.json")).unwrap();
    assert_eq!(meta["format"], "kition.doc");
    assert_eq!(meta["kit"], "kit.doc");
    assert_eq!(meta["docId"], id.as_str());
    let content = entry(&file, "content.json");
    let reference = format!("kition-asset:{}", kition_kit::session::sha256_hex(&picture));
    assert!(contains(&content, reference.as_bytes()), "the picture is a reference");
    assert!(!contains(&file, &picture) && !contains(&content, &picture), "no picture bytes in the file");
    assert!(!contains(&content, base64(&picture).as_bytes()));

    let mut back = DocDocument::open("Notes.kdoc", &file).unwrap();
    assert_eq!(back.doc_id().as_deref(), Some(id.as_str()));
    assert!(!back.dirty());
    assert_eq!(kdoc_ids(&back.save(Some("Notes.kdoc")).unwrap()), kdoc_ids(&file), "the same objects");
    let inspect = back.execute("file.inspect", json!({})).unwrap().to_string();
    assert!(inspect.contains("Kition document") && inspect.contains("Second paragraph"), "{inspect}");
    let threads = back.execute("comment.list", json!({})).unwrap().to_string();
    assert!(threads.contains("person:ada") && threads.contains("Check this") && threads.contains("Ada"), "{threads}");
    assert_eq!(back.wanted_assets(), std::slice::from_ref(&reference));
    assert!(back.add_asset(&reference, &picture).unwrap());
    assert_eq!(back.asset_bytes(&reference), picture);
    // An edit keeps the objects it did not touch.
    back.execute("caret.set", json!({ "pos": { "story": "body", "path": [1], "off": 0 } })).unwrap();
    back.execute("text.insert", json!({ "text": "More. " })).unwrap();
    let (_, after) = kdoc_ids(&back.save(Some("Notes.kdoc")).unwrap());
    assert_eq!(after, kdoc_ids(&file).1);
}

/// `doc.file.kdoc/stable-bytes`: a `.kdoc` opened and saved with no change is the same bytes.
#[test]
fn an_unchanged_kdoc_saves_the_same_bytes() {
    let (doc, _) = kdoc_document();
    let file = doc.save(Some("Notes.kdoc")).unwrap();
    assert_eq!(doc.save(Some("Notes.kdoc")).unwrap(), file, "saved twice");
    let back = DocDocument::open("Notes.kdoc", &file).unwrap();
    assert_eq!(back.save(Some("Notes.kdoc")).unwrap(), file, "opened and saved");
    let again = DocDocument::open("Notes.kdoc", &back.save(Some("Notes.kdoc")).unwrap()).unwrap();
    assert_eq!(again.save(Some("Notes.kdoc")).unwrap(), file);
}

/// `doc.file.kdoc/refuses`: bytes that are no `.kdoc`, or a damaged one, open as nothing (an
/// error naming why), never a panic.
#[test]
fn a_damaged_or_foreign_kdoc_is_refused() {
    let (doc, _) = kdoc_document();
    let file = doc.save(Some("Notes.kdoc")).unwrap();
    for cut in [10, 60, file.len() / 2, file.len() - 3] {
        assert!(DocDocument::open("Notes.kdoc", &file[..cut]).is_err(), "cut at {cut}");
    }
    let refused = DocDocument::open("Notes.kdoc", b"plain text").err().unwrap();
    assert!(refused.contains("not-a-doc"), "{refused}");
    // meta.json naming another document than the content.
    let mut container = kdm_model::kdoc::KDOC.read(&file).unwrap();
    container.meta.doc_id = "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b".into();
    let refused = DocDocument::open("Notes.kdoc", &kdm_model::kdoc::KDOC.write(&container).unwrap()).err().unwrap();
    assert!(refused.contains("damaged"), "{refused}");
}

/// `doc.file.kdoc/unknown-entries`: entries a newer build wrote are written back as they were.
#[test]
fn a_kdoc_keeps_entries_it_does_not_know() {
    let (doc, _) = kdoc_document();
    let mut container = kdm_model::kdoc::KDOC.read(&doc.save(Some("Notes.kdoc")).unwrap()).unwrap();
    container.extra.push(("later/notes.bin".into(), vec![9, 8, 7, 0, 255]));
    let file = kdm_model::kdoc::KDOC.write(&container).unwrap();
    let mut back = DocDocument::open("Notes.kdoc", &file).unwrap();
    back.execute("text.insert", json!({ "text": "x" })).unwrap();
    let saved = back.save(Some("Notes.kdoc")).unwrap();
    assert_eq!(entry(&saved, "later/notes.bin"), [9, 8, 7, 0, 255]);
}

/// A `.kdoc` written where no host keeps assets carries them (`assets/<sha256>`, `kdoc_assets.rs`). The
/// editor shows them from the file and keeps them in it while the document names them: they are no entry it
/// does not know. Bytes that are not what their name says are no asset.
#[test]
fn a_kdoc_that_carries_its_picture_goes_on_carrying_it() {
    let (doc, picture) = kdoc_document();
    let plain = doc.save(Some("Notes.kdoc")).unwrap();
    let name = format!("assets/{}", kition_kit::session::sha256_hex(&picture));
    let reference = format!("kition-asset:{}", kition_kit::session::sha256_hex(&picture));
    let with = |bytes: &[u8]| {
        let mut container = kdm_model::kdoc::KDOC.read(&plain).unwrap();
        container.extra.push((name.clone(), bytes.to_vec()));
        kdm_model::kdoc::KDOC.write(&container).unwrap()
    };
    let file = with(&picture);
    let snapshot = DocDocument::open("Notes.kdoc", &file).unwrap().snapshot().unwrap();
    let mut read_again = DocDocument::open("Notes.kdoc", &plain).unwrap();
    read_again.reconcile_reread(&DocDocument::open("Notes.kdoc", &file).unwrap()).unwrap();
    for mut back in [
        DocDocument::open("Notes.kdoc", &file).unwrap(),
        DocDocument::open_with_kdm_state_keeping("Notes.kdoc", &file, &snapshot, &[], true).unwrap(),
        read_again,
    ] {
        assert_eq!(back.wanted_assets(), Vec::<String>::new());
        assert_eq!(back.asset_bytes(&reference), picture);
        assert_eq!(back.lacking(std::slice::from_ref(&reference), false)["pictures"], 0, "the store may refuse it: the file has it");
        let note = back.execute("file.export", json!({ "format": "docx" })).unwrap()["note"].to_string();
        assert!(!note.contains("entry of the .kdoc"), "{note}");
        // Another picture is the host's to keep.
        back.execute("caret.docEnd", json!({})).unwrap();
        let other = image::RgbaImage::from_pixel(3, 3, image::Rgba([9, 9, 9, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        other.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        back.execute("image.insert", json!({ "data": base64(bytes.get_ref()) })).unwrap();
        let saved = back.save(Some("Notes.kdoc")).unwrap();
        assert_eq!(entries(&saved), ["mimetype", "meta.json", "content.json", name.as_str()]);
        assert_eq!(entry(&saved, &name), picture);
    }
    let wrong = DocDocument::open("Notes.kdoc", &with(b"another file")).unwrap();
    assert_eq!(wrong.wanted_assets(), [reference]);
    assert_eq!(entries(&wrong.save(Some("Notes.kdoc")).unwrap()), ["mimetype", "meta.json", "content.json"]);
}

/// So are they when the document is opened with the KDM state a host stored of it, edited or not, and when
/// its file is read again because another program changed it: then those the file has now.
#[test]
fn a_kdoc_opened_with_its_stored_state_or_read_again_keeps_the_entries_too() {
    const NAME: &str = "Notes.kdoc";
    let mut made = DocDocument::create(NAME, 0, 0).unwrap();
    made.execute("text.insert", json!({ "text": "Harbour works" })).unwrap();
    let plain = made.save(Some(NAME)).unwrap();
    let with = |name: &str| {
        let mut container = kdm_model::kdoc::KDOC.read(&plain).unwrap();
        container.extra.push((name.into(), vec![9, 8, 7, 0, 255]));
        kdm_model::kdoc::KDOC.write(&container).unwrap()
    };
    let says = |doc: &mut DocDocument| doc.execute("file.export", json!({ "format": "docx" })).unwrap()["note"].to_string();
    let file = with("later/notes.bin");
    let (snapshot, blobs) = {
        let mut doc = DocDocument::open(NAME, &file).unwrap();
        (doc.snapshot().unwrap(), doc.blobs().unwrap())
    };
    for unchanged in [true, false] {
        let mut doc = DocDocument::open_with_kdm_state_keeping(NAME, &file, &snapshot, &blobs, unchanged).unwrap();
        doc.execute("text.insert", json!({ "text": "x" })).unwrap();
        assert_eq!(entry(&doc.save(Some(NAME)).unwrap(), "later/notes.bin"), [9, 8, 7, 0, 255]);
        assert!(says(&mut doc).contains("1 entry of the .kdoc"));
    }
    let mut doc = DocDocument::open(NAME, &plain).unwrap();
    assert!(!says(&mut doc).contains("entry of the .kdoc"));
    assert!(doc.reconcile_reread(&DocDocument::open(NAME, &with("later/other.bin")).unwrap()).unwrap());
    assert_eq!(entry(&doc.save(Some(NAME)).unwrap(), "later/other.bin"), [9, 8, 7, 0, 255]);
    assert!(says(&mut doc).contains("1 entry of the .kdoc"));
}

#[test]
fn rereading_only_extra_entries_replaces_the_checkpoint_bytes() {
    const NAME: &str = "Notes.kdoc";
    let mut made = DocDocument::create(NAME, 0, 0).unwrap();
    made.execute("text.insert", json!({ "text": "Harbour works" })).unwrap();
    let mut container = kdm_model::kdoc::KDOC.read(&made.save(Some(NAME)).unwrap()).unwrap();
    container.extra.push(("later/notes.bin".into(), vec![1]));
    let first = kdm_model::kdoc::KDOC.write(&container).unwrap();
    let mut opened = DocDocument::open(NAME, &first).unwrap();
    let snapshot = opened.snapshot().unwrap();
    let mut doc = DocDocument::open_with_kdm_state_keeping(NAME, &first, &snapshot, &opened.blobs().unwrap(), true).unwrap();
    assert_eq!(doc.copy_as(NAME).unwrap(), first);
    container.extra[0].1 = vec![2, 3];
    let fresh = DocDocument::open(NAME, &kdm_model::kdoc::KDOC.write(&container).unwrap()).unwrap();
    assert!(doc.reconcile_reread(&fresh).unwrap());
    assert_eq!(entry(&doc.copy_as("Copy.kdoc").unwrap(), "later/notes.bin"), [2, 3]);
    assert_eq!(entry(&doc.save(Some(NAME)).unwrap(), "later/notes.bin"), [2, 3]);
}

/// A Word document made of it has no place for them, and the answer says so.
#[test]
fn an_export_says_that_it_has_not_the_entries_it_does_not_know() {
    let mut doc = DocDocument::create("Notes.kdoc", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Harbour works" })).unwrap();
    let plain = doc.save(Some("Notes.kdoc")).unwrap();
    let mut container = kdm_model::kdoc::KDOC.read(&plain).unwrap();
    container.extra.push(("later/notes.bin".into(), vec![9, 8, 7, 0, 255]));
    let newer = kdm_model::kdoc::KDOC.write(&container).unwrap();
    let note = |file: &[u8]| {
        let mut doc = DocDocument::open("Notes.kdoc", file).unwrap();
        doc.execute("file.export", json!({ "format": "docx" })).unwrap().get("note").cloned()
    };
    assert_eq!(note(&plain), None);
    assert_eq!(note(&newer), Some(json!("The .docx does not hold 1 entry of the .kdoc that Kition Doc does not know.")));
}

/// `doc.file.convert/docx-kdoc-docx`: a `.docx` saved as a `.kdoc` and that exported as a `.docx`
/// keeps its text, its picture, its comment and the parts kept as the file had them.
#[test]
fn a_docx_saved_as_kdoc_and_exported_again_keeps_everything() {
    let picture = png();
    let mut doc = DocDocument::create("Report.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Quarterly report " })).unwrap();
    doc.execute("image.insert", json!({ "data": base64(&picture) })).unwrap();
    doc.execute("select.range", json!({ "anchor": { "story": "body", "path": [0], "off": 0 }, "focus": { "story": "body", "path": [0], "off": 9 } }))
        .unwrap();
    doc.execute("comment.add", json!({ "body": "Numbers?", "name": "Ada" })).unwrap();
    let docx = with_custom_xml(&doc.save(Some("Report.docx")).unwrap());

    let opened = DocDocument::open("Report.docx", &docx).unwrap();
    let kdoc = opened.save(Some("Report.kdoc")).unwrap();
    assert!(!contains(&kdoc, &picture), "the .kdoc holds no picture bytes");
    let mut from_kdoc = DocDocument::open("Report.kdoc", &kdoc).unwrap();
    for reference in from_kdoc.wanted_assets() {
        // The host's store: the bytes the .docx brought.
        let bytes = opened.asset_bytes(&reference);
        assert!(!bytes.is_empty(), "{reference}");
        assert!(from_kdoc.add_asset(&reference, &bytes).unwrap());
    }
    let exported = from_kdoc.save(Some("Report.docx")).unwrap();
    let back = kition_doc_kit::kdm_model::decode("Report.docx", &exported).unwrap();
    assert!(back.plain_text(kition_doc_doc::StoryRef::Body).contains("Quarterly report"));
    assert_eq!(back.media.values().map(|m| m.as_slice()).collect::<Vec<_>>(), [picture.as_slice()]);
    assert_eq!(back.comments.len(), 1);
    assert!(part(&exported, "word/comments.xml").unwrap().contains("Numbers?"));
    assert_eq!(part(&exported, "customXml/item2.xml").as_deref(), Some(CUSTOM_ITEM), "the kept part, byte for byte");
    assert!(!holds_doc_id(&exported), "it carries no document id (document-data A1)");
}

const CUSTOM_ITEM: &str = r#"<?xml version="1.0" encoding="UTF-8"?><data xmlns="urn:example:data"><value>42</value></data>"#;

/// `package` with a custom XML part of another program's (`customXml/item2.xml`), related from
/// the document.
fn with_custom_xml(package: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().to_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        if name == "word/_rels/document.xml.rels" {
            let rel = r#"<Relationship Id="rIdOther" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item2.xml"/></Relationships>"#;
            bytes = String::from_utf8(bytes).unwrap().replace("</Relationships>", rel).into_bytes();
        }
        out.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.start_file("customXml/item2.xml", zip::write::SimpleFileOptions::default()).unwrap();
    out.write_all(CUSTOM_ITEM.as_bytes()).unwrap();
    out.finish().unwrap().into_inner()
}

/// `doc.comments.host/word-export` (D2): comments are the document's threads only. A person's
/// thread is written to a `.docx` as a Word comment under the person's name; a `.docx`'s Word
/// comment opens as a thread of the KDM state (its author's name, no principal), listed with the
/// others.
#[test]
fn threads_are_written_as_word_comments_and_word_comments_open_as_threads() {
    let mut doc = DocDocument::create("Letter.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Dear Ada" })).unwrap();
    doc.execute("select.range", json!({ "anchor": { "story": "body", "path": [0], "off": 5 }, "focus": { "story": "body", "path": [0], "off": 8 } }))
        .unwrap();
    doc.execute("comment.add", json!({ "body": "Full name?", "author": "person:ada", "name": "Ada Lovelace" })).unwrap();
    let docx = doc.save(Some("Letter.docx")).unwrap();
    let comments = part(&docx, "word/comments.xml").expect("the Word comments part");
    assert!(comments.contains(r#"w:author="Ada Lovelace""#) && comments.contains("Full name?"), "{comments}");
    assert!(part(&docx, "word/document.xml").unwrap().contains("w:commentRangeStart"));

    let mut opened = DocDocument::open("Letter.docx", &docx).unwrap();
    let listed = opened.execute("comment.list", json!({})).unwrap().to_string();
    assert!(listed.contains("Full name?") && listed.contains("Ada Lovelace"), "{listed}");
    // In the KDM state: a CommentThread with its Comment, named, with no principal from the file.
    opened.execute("text.insert", json!({ "text": " " })).unwrap();
    let schema = <kition_doc_kit::kdm_model::DocModel as kition_kit::session::KitModel>::schema();
    let kdm_state = kition_kit::kdm::KdmState::load(schema, &opened.snapshot().unwrap(), kition_kit::kdm::ActorId::random()).unwrap();
    let text = kdm_state.state_json().unwrap().to_string();
    assert!(text.contains("CommentThread"), "{text}");
    assert!(text.contains("\"name\":\"Ada Lovelace\""), "{text}");
    assert!(!text.contains("person:ada"), "a .docx keeps no principal: {text}");
}

/// `doc.file.docx/new-document`: New makes a `.docx` (the first of `kit.json`'s `creates`, the one
/// a host's New uses): the new, empty document saves as a Word package that carries no Kition
/// identity (document-data A1), opens again, and an edit saved after that still carries none.
#[test]
fn a_new_document_is_a_docx_that_carries_no_document_id() {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let new = &manifest["creates"][0];
    assert_eq!(new["extension"], "docx", "New makes a .docx: {new}");
    let name = format!("{}.docx", new["baseName"].as_str().unwrap());
    let (width, height) = (new["size"]["width"].as_u64().unwrap() as u32, new["size"]["height"].as_u64().unwrap() as u32);

    let doc = DocDocument::create(&name, width, height).unwrap();
    let saved = doc.save(Some(&name)).unwrap();
    assert_eq!(&saved[..2], b"PK", "a Word package");
    assert!(part(&saved, "word/document.xml").is_some());
    assert!(!holds_doc_id(&saved), "the new file carries no document id");
    // Autosaved again with no edit, it still carries none.
    assert!(!holds_doc_id(&doc.save(Some(&name)).unwrap()));

    let mut reopened = DocDocument::open(&name, &saved).unwrap();
    reopened.execute("text.insert", json!({ "text": "First words" })).unwrap();
    assert!(reopened.doc_id().is_some(), "reopened and edited, it has a KDM state of its own");
    let again = reopened.save(Some(&name)).unwrap();
    assert!(!holds_doc_id(&again));
    let mut last = DocDocument::open(&name, &again).unwrap();
    last.execute("text.insert", json!({ "text": "." })).unwrap();
    assert!(part(&last.save(Some(&name)).unwrap(), "word/document.xml").is_some_and(|xml| xml.contains("First words")));
}
