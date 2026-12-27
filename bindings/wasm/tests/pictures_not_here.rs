//! A document that names pictures whose bytes are not here (`wantedAssets`: a `.kdoc` just opened,
//! a collaborator's picture on its way, one the host cannot give back) goes out as no copy, export
//! or print: one with empty pictures looks done and is not. Its own file is another matter: a save
//! writes what the person wrote, and says which pictures it had to leave out.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// A PNG of one opaque pixel of the given shade.
fn png(shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(1, 1, image::Rgba([shade, 0, 0, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The file an answer brings.
fn bytes(answer: &Value) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()
}

fn run(doc: &mut DocDocument, id: &str, params: Value) -> Value {
    doc.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A `.kdoc` with two pictures, opened with neither, and their references and bytes.
fn without_its_pictures() -> (DocDocument, Vec<(String, Vec<u8>)>) {
    let mut doc = DocDocument::create("Report.docx", 0, 0).unwrap();
    run(&mut doc, "text.insert", json!({ "text": "Two pictures: " }));
    let pictures = [png(10), png(200)];
    for picture in &pictures {
        run(&mut doc, "image.insert", json!({ "data": base64(picture) }));
        // An inserted picture is selected: the next goes after it, not in its place.
        run(&mut doc, "caret.docEnd", json!({}));
    }
    let kdoc = doc.save(Some("Report.kdoc")).unwrap();
    let held = pictures.into_iter().map(|bytes| (format!("kition-asset:{}", kition_kit::session::sha256_hex(&bytes)), bytes)).collect();
    (DocDocument::open("Report.kdoc", &kdoc).unwrap(), held)
}

#[test]
fn no_export_goes_out_with_empty_pictures() {
    let (mut doc, held) = without_its_pictures();
    let exports: [(&str, Value); 5] = [
        ("file.export", json!({ "format": "pdf" })),
        ("file.export", json!({ "format": "png" })),
        ("file.export", json!({ "format": "docx" })),
        ("file.print", json!({})),
        ("file.saveCopy", json!({})),
    ];
    let waiting = |doc: &mut DocDocument, says: &str| {
        for (id, params) in &exports {
            let refused = doc.execute(id, params.clone()).err().unwrap_or_else(|| panic!("{id} {params} wrote a file"));
            assert!(refused.contains(says) && refused.contains("no file was written"), "{id}: {refused}");
        }
        for name in ["Report.docx", "Report.odt", "Report.rtf", "Report.html"] {
            let refused = doc.save(Some(name)).err().unwrap_or_else(|| panic!("{name} was written"));
            assert!(refused.contains(says), "{name}: {refused}");
        }
    };
    waiting(&mut doc, "2 pictures of this document");
    // The document's own file names the pictures as it did, and plain text shows none.
    doc.save(Some("Report.kdoc")).unwrap();
    doc.save(Some("Report.txt")).unwrap();

    assert!(doc.add_asset(&held[0].0, &held[0].1).unwrap());
    waiting(&mut doc, "1 picture of this document");
    assert!(doc.add_asset(&held[1].0, &held[1].1).unwrap());
    let mut whole: Vec<Vec<u8>> = held.into_iter().map(|(_, bytes)| bytes).collect();
    whole.sort();
    let media = |file: &[u8]| {
        let back = kition_doc_kit::kdm_model::decode("Report.docx", file).unwrap();
        let mut media: Vec<Vec<u8>> = back.media.values().map(|bytes| bytes.to_vec()).collect();
        media.sort();
        media
    };
    let mut word = 0;
    for (id, params) in &exports {
        let answer = run(&mut doc, id, params.clone());
        assert!(answer["bytes"].as_u64().unwrap() > 0, "{id}");
        if answer["extension"] == "docx" {
            assert!(answer.get("note").is_none(), "{id}: {answer}");
            assert_eq!(media(&bytes(&answer)), whole, "{id}: both pictures are in the Word document made");
            word += 1;
        }
    }
    assert_eq!(word, 2, "the export and the copy");
    assert_eq!(media(&doc.save(Some("Report.docx")).unwrap()), whole, "both pictures are in the file");
}

/// A picture that cannot be had is no dead end: deleted, the document exports.
#[test]
fn a_document_exports_once_the_missing_picture_is_deleted() {
    let (mut doc, held) = without_its_pictures();
    assert!(doc.add_asset(&held[0].0, &held[0].1).unwrap());
    assert!(doc.save(Some("Report.docx")).is_err());
    // The second picture is the last thing in the document.
    run(&mut doc, "caret.docEnd", json!({}));
    run(&mut doc, "text.backspace", json!({}));
    doc.save(Some("Report.docx")).unwrap();
    run(&mut doc, "file.export", json!({ "format": "pdf" }));
    // Undone, the picture is in the document again, and its bytes are not.
    run(&mut doc, "edit.undo", json!({}));
    assert!(doc.save(Some("Report.docx")).is_err());
}

/// A document two people share as the file `name`: `First page`, and two pictures on the page after
/// it. The second of them has just opened it, and was given none of the pictures.
fn shared(name: &str) -> (DocDocument, Vec<(String, Vec<u8>)>) {
    let mut doc = DocDocument::create(name, 0, 0).unwrap();
    run(&mut doc, "text.insert", json!({ "text": "First page" }));
    run(&mut doc, "text.pageBreak", json!({}));
    let pictures = [png(10), png(200)];
    for picture in &pictures {
        run(&mut doc, "image.insert", json!({ "data": base64(picture) }));
        run(&mut doc, "caret.docEnd", json!({}));
    }
    let state = doc.snapshot().unwrap();
    let held = pictures.into_iter().map(|bytes| (format!("kition-asset:{}", kition_kit::session::sha256_hex(&bytes)), bytes)).collect();
    (DocDocument::open_with_kdm_state(name, &[], &state, &[]).unwrap(), held)
}

/// The text of a saved Word file, how many pictures stand in it, and the bytes it holds of them.
fn saved(bytes: &[u8]) -> (String, usize, Vec<Vec<u8>>) {
    let doc = kition_doc_kit::kdm_model::decode("Report.docx", bytes).unwrap();
    let pictures = doc.body.iter().filter_map(|block| block.as_para()).flat_map(|para| &para.objects);
    let pictures = pictures.filter(|object| object.is_drawing()).count();
    let mut held: Vec<Vec<u8>> = doc.media.values().filter(|bytes| !bytes.is_empty()).map(|bytes| bytes.to_vec()).collect();
    held.sort();
    (doc.plain_text(kition_doc_engine::doc::StoryRef::Body), pictures, held)
}

/// What a person wrote is saved, whatever became of a picture; the file has the picture's empty
/// frame until a later save has its bytes. The one line on the document, which an agent's save
/// answers, says what is left out and on which page.
#[test]
fn the_documents_own_word_file_is_never_held_back_by_a_picture() {
    let (mut doc, held) = shared("Report.docx");
    run(&mut doc, "caret.docStart", json!({}));
    run(&mut doc, "text.insert", json!({ "text": "Written since. " }));
    let (text, pictures, bytes) = saved(&doc.save(Some("Report.docx")).expect("the text is saved"));
    assert!(text.contains("Written since. First page"), "{text}");
    assert_eq!((pictures, bytes), (2, vec![]), "both frames stand in the file");
    assert!(doc.summary().contains("2 pictures") && doc.summary().contains("page 2"), "{}", doc.summary());

    // What goes out beside it is refused, and says where to look.
    for (id, params) in [("file.export", json!({ "format": "pdf" })), ("file.print", json!({})), ("file.saveCopy", json!({}))] {
        let refused = doc.execute(id, params).unwrap_err();
        assert!(refused.contains("2 pictures of this document, on page 2,") && refused.contains("no file was written"), "{id}: {refused}");
    }
    for refused in [doc.save(Some("Report.odt")), doc.copy_as("document.docx")] {
        let refused = refused.unwrap_err();
        assert!(refused.contains("on page 2") && refused.contains("no file was written"), "{refused}");
    }

    // A picture that comes later is in the document and not in the file already written.
    doc.save(Some("Report.docx")).unwrap();
    let left_out = |doc: &DocDocument, written: bool| doc.lacking(&[], written);
    assert_eq!(left_out(&doc, true)["pages"], json!([2]));
    assert!(doc.add_asset(&held[0].0, &held[0].1).unwrap());
    assert_eq!((&left_out(&doc, false)["pictures"], &left_out(&doc, true)["pictures"]), (&json!(1), &json!(2)));
    // Of some of them alone: the one that came is not among them, and the other is.
    assert_eq!(doc.lacking_of(std::slice::from_ref(&held[0].0)), json!({ "pictures": 0, "pages": [], "parts": 0, "names": [] }));
    let other = doc.lacking_of(std::slice::from_ref(&held[1].0));
    assert_eq!((&other["pictures"], &other["pages"]), (&json!(1), &json!([2])));

    // The next save has the pictures that came meanwhile.
    assert_eq!(saved(&doc.save(Some("Report.docx")).unwrap()).2.len(), 1);
    assert!(doc.add_asset(&held[1].0, &held[1].1).unwrap());
    assert_eq!(saved(&doc.save(Some("Report.docx")).unwrap()).2.len(), 2);
    assert_eq!(left_out(&doc, true), json!({ "pictures": 0, "pages": [], "parts": 0, "names": [] }));
    assert!(doc.summary().ends_with("words"), "{}", doc.summary());
}

/// A `.kdoc` only names its pictures: one the host's store did not take is said as well, until a
/// later save has it stored.
#[test]
fn a_kdoc_says_which_picture_no_store_holds() {
    let (mut doc, held) = shared("Report.kdoc");
    doc.save(Some("Report.kdoc")).expect("a picture not here does not hold the save back");
    assert!(doc.summary().contains("2 pictures on page 2 are not loaded here"), "{}", doc.summary());
    for (reference, bytes) in &held {
        assert!(doc.add_asset(reference, bytes).unwrap());
    }
    let whole = doc.summary();
    assert!(whole.ends_with("words"), "{whole}");
    doc.save(Some("Report.kdoc")).unwrap();
    let left_out = doc.lacking(std::slice::from_ref(&held[1].0), true);
    assert_eq!((&left_out["pictures"], &left_out["pages"], &left_out["parts"]), (&json!(1), &json!([2]), &json!(0)), "{left_out}");
    assert!(doc.summary().contains("1 picture on page 2 could not be stored"), "{}", doc.summary());
    doc.save(Some("Report.kdoc")).unwrap();
    assert_eq!(doc.lacking(&[], true)["pictures"], 0);
    assert_eq!(doc.summary(), whole);
}
