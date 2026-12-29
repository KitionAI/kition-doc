//! A damaged file whose text can be read opens, and says what could not be read of it: the editor
//! asks (`unreadParts`), an agent reads it in the line on the document. A file saved from it is
//! whole again, without those parts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// What the one picture of `package` is called in it.
fn picture_of(package: &[u8]) -> String {
    let zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let names: Vec<String> = zip.file_names().filter(|name| name.starts_with("word/media/")).map(str::to_owned).collect();
    let [name] = names.as_slice() else { panic!("{names:?}") };
    name.clone()
}

/// `package` with a byte of the entry `name` changed: it no longer comes out whole.
fn damaged(package: &[u8], name: &str) -> Vec<u8> {
    let local = |at: &usize| at.checked_sub(30).is_some_and(|head| package[head..].starts_with(b"PK\x03\x04"));
    let at = (0..package.len()).filter(|at| package[*at..].starts_with(name.as_bytes())).find(local).unwrap();
    let extra = usize::from(u16::from_le_bytes([package[at - 2], package[at - 1]]));
    let mut out = package.to_vec();
    out[at + name.len() + extra + 4] ^= 0xFF;
    out
}

/// The file of a report with a picture.
fn report() -> Vec<u8> {
    use base64::Engine as _;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(1, 1, image::Rgba([10, 0, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut doc = DocDocument::create("Report.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "The report" })).unwrap();
    doc.execute("image.insert", json!({ "data": base64::engine::general_purpose::STANDARD.encode(png.into_inner()) })).unwrap();
    doc.save(Some("Report.docx")).unwrap()
}

/// Exported as a Word document it has the picture's frame, and the answer says that this is empty.
#[test]
fn an_export_says_which_pictures_are_empty() {
    let whole = report();
    let export = |file: &[u8]| {
        let mut doc = DocDocument::open("Report.docx", file).unwrap();
        doc.execute("caret.docStart", json!({})).unwrap();
        doc.execute("text.insert", json!({ "text": "Still here. " })).unwrap();
        doc.execute("file.export", json!({ "format": "docx" })).unwrap()
    };
    assert!(export(&whole).get("note").is_none());
    let answer = export(&damaged(&whole, &picture_of(&whole)));
    let note = answer.get("note").and_then(serde_json::Value::as_str);
    assert_eq!(note, Some("The .docx does not hold the image of 1 picture, which this document has not either: the frame is there."));
}

#[test]
fn a_damaged_picture_is_said_as_the_document_opens() {
    let whole = report();
    let mut doc = DocDocument::open("Report.docx", &whole).unwrap();
    assert_eq!(doc.unread_parts(), Vec::<String>::new());
    let line = doc.summary();
    let state = doc.snapshot().unwrap();

    let picture = picture_of(&whole);
    let file = damaged(&whole, &picture);
    // The editor opens a file with the state its host kept of it, if it kept one.
    let with_state = |unchanged: bool| DocDocument::open_with_kdm_state_keeping("Report.docx", &file, &state, &[], unchanged).unwrap();
    for mut doc in [DocDocument::open("Report.docx", &file).unwrap(), with_state(false), with_state(true)] {
        assert_eq!(doc.unread_parts(), [picture.as_str()]);
        let said = doc.summary();
        assert!(said.starts_with(&line) && said.contains("could not be read") && said.contains(&picture), "{said}");
        doc.execute("caret.docStart", json!({})).unwrap();
        doc.execute("text.insert", json!({ "text": "Still here. " })).unwrap();
        let saved = DocDocument::open("Report.docx", &doc.save(Some("Report.docx")).unwrap()).unwrap();
        assert_eq!(saved.unread_parts(), Vec::<String>::new(), "the file saved is whole");
        assert!(!saved.summary().contains("could not be read"), "{}", saved.summary());
    }
}

/// `package` with its first paragraph after one of `most` fields, each in the result of the one before.
fn with_nested_fields(package: &[u8], most: usize) -> Vec<u8> {
    use std::io::{Read as _, Write as _};
    let char = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let begin = format!("{}<w:r><w:instrText>QUOTE </w:instrText></w:r>{}", char("begin"), char("separate"));
    let fields = format!("<w:body><w:p>{}<w:r><w:t>innermost</w:t></w:r>{}</w:p>", begin.repeat(most), char("end").repeat(most));
    let mut whole = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for at in 0..whole.len() {
        let mut entry = whole.by_index(at).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if entry.name() == "word/document.xml" {
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(text.matches("<w:body>").count(), 1);
            bytes = text.replace("<w:body>", &fields).into_bytes();
        }
        out.start_file(entry.name(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// A file with fields nested deeper than a document keeps opens, and says how many were found. Nothing
/// of the file is called damaged.
#[test]
fn fields_nested_too_deep_are_said_as_the_document_opens() {
    let whole = report();
    let fits = DocDocument::open("Report.docx", &with_nested_fields(&whole, 32)).unwrap();
    assert_eq!(fits.flattened(), json!({ "fields": 0, "tables": 0 }));
    assert!(!fits.summary().contains("deeper"), "{}", fits.summary());

    let state = DocDocument::open("Report.docx", &whole).unwrap().snapshot().unwrap();
    let file = with_nested_fields(&whole, 34);
    let with_state = DocDocument::open_with_kdm_state_keeping("Report.docx", &file, &state, &[], false).unwrap();
    let mut by_command = DocDocument::create("Other.docx", 0, 0).unwrap();
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &file);
    by_command.execute("file.open", json!({ "path": "Report.docx", "data": data })).unwrap();
    for doc in [&with_state, &DocDocument::open("Report.docx", &file).unwrap(), &by_command] {
        assert_eq!(doc.flattened(), json!({ "fields": 2, "tables": 0 }));
        assert_eq!(doc.unread_parts(), Vec::<String>::new());
        let said = doc.summary();
        assert!(said.contains("2 fields of the file it was opened from are deeper than the 32 levels kept"), "{said}");
        assert!(String::from_utf8(doc.copy_as("Report.txt").unwrap()).unwrap().contains("innermost"));
    }
    // Saved over the file, what nobody changed is in it as it was, the first paragraph with its fields too,
    // also where the file was opened with the state its host kept of it.
    for mut doc in [DocDocument::open("Report.docx", &file).unwrap(), with_state, by_command] {
        doc.execute("caret.docEnd", json!({})).unwrap();
        doc.execute("text.insert", json!({ "text": " Still here." })).unwrap();
        let saved = DocDocument::open("Report.docx", &doc.save(Some("Report.docx")).unwrap()).unwrap();
        assert_eq!(saved.flattened(), json!({ "fields": 2, "tables": 0 }));
        assert!(String::from_utf8(saved.copy_as("Report.txt").unwrap()).unwrap().contains("Still here."));
    }
    // Written anew, the file is as the document is: nothing in it is too deep.
    let anew = kition_doc_engine::io::save_bytes("Report.docx", &kition_doc_engine::io::open_bytes("Report.docx", &file).unwrap()).unwrap();
    let anew = DocDocument::open("Report.docx", &anew).unwrap();
    assert_eq!(anew.flattened(), json!({ "fields": 0, "tables": 0 }));
    assert!(String::from_utf8(anew.copy_as("Report.txt").unwrap()).unwrap().contains("innermost"));
}
