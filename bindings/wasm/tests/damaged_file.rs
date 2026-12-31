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
    let char = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let begin = format!("{}<w:r><w:instrText>QUOTE </w:instrText></w:r>{}", char("begin"), char("separate"));
    beginning_with(package, &format!("<w:p>{}<w:r><w:t>innermost</w:t></w:r>{}</w:p>", begin.repeat(most), char("end").repeat(most)))
}

/// `package` with its first paragraph after a table of one cell in the cell of another, `most` in all.
fn with_nested_tables(package: &[u8], most: usize) -> Vec<u8> {
    let table = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc>"#;
    beginning_with(package, &(table.repeat(most) + &"<w:p/></w:tc></w:tr></w:tbl>".repeat(most)))
}

/// `package` with `blocks` before the first paragraph of its text.
fn beginning_with(package: &[u8], blocks: &str) -> Vec<u8> {
    use std::io::{Read as _, Write as _};
    let mut whole = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for at in 0..whole.len() {
        let mut entry = whole.by_index(at).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if entry.name() == "word/document.xml" {
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(text.matches("<w:body>").count(), 1);
            bytes = text.replace("<w:body>", &format!("<w:body>{blocks}")).into_bytes();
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

/// Another program saves the file while the document is open: what the document says of its file is what
/// is so of the file it has now, one way and the other, and the answer of `file.open` says the same.
#[test]
fn what_is_said_of_a_file_is_of_the_file_as_it_is_now() {
    let whole = report();
    let picture = picture_of(&whole);
    let nested = with_nested_fields(&whole, 34);
    let tables = with_nested_tables(&whole, 25);
    let cases = [
        (
            "Report.docx",
            whole.clone(),
            nested,
            json!({ "flattened": { "fields": 2, "tables": 0 } }),
            "2 fields of the file it was opened from are deeper than the 32 levels kept",
        ),
        (
            "Report.docx",
            whole.clone(),
            tables,
            json!({ "flattened": { "fields": 0, "tables": 1 } }),
            "1 table of the file it was opened from is nested too deep: at most 24 levels of tables are kept",
        ),
        ("Report.docx", whole.clone(), damaged(&whole, &picture), json!({ "unreadParts": [picture] }), "could not be read"),
    ];
    let said = |doc: &DocDocument| (doc.flattened(), doc.unread_parts());
    for (name, plain, noted, expected, words) in cases {
        for (first, then, is_said) in [(&plain, &noted, true), (&noted, &plain, false)] {
            let mut doc = DocDocument::open(name, first).unwrap();
            let fresh = DocDocument::open(name, then).unwrap();
            assert_ne!(said(&doc), said(&fresh), "{name}");
            assert!(doc.reconcile_reread(&fresh).unwrap());
            assert_eq!(said(&doc), said(&fresh), "{name}");
            assert_eq!(doc.summary().contains(words), fresh.summary().contains(words), "{}", doc.summary());
            assert_eq!(doc.summary().contains(words), is_said, "{}", doc.summary());
            // Of a file with nothing to say of it, nothing is said, whatever the number.
            let any = ["deeper than", "too deep", "could not be read"].iter().any(|notice| doc.summary().contains(notice));
            assert_eq!(any, is_said, "{}", doc.summary());
        }
        for (file, noted) in [(&plain, false), (&noted, true)] {
            let mut doc = DocDocument::create("Other.docx", 0, 0).unwrap();
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, file);
            let mut answer = doc.execute("file.open", json!({ "path": name, "data": data })).unwrap();
            let answer = answer.as_object_mut().unwrap();
            for always in ["path", "paragraphs", "words", "encrypted"] {
                assert!(answer.remove(always).is_some(), "{always}");
            }
            assert_eq!(json!(answer), if noted { expected.clone() } else { json!({}) }, "{name}");
        }
    }
}

/// The commands that read a second file answer what could not be read of it and what was nested too deep
/// to be kept apart, as `file.open` does; of a file that was read whole, nothing.
#[test]
fn what_is_not_read_of_a_second_file_is_in_the_answer() {
    let whole = report();
    let settings = "word/settings.xml";
    let folder = std::env::temp_dir().join(format!("kition-doc-second-file-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, file, expected) in [
        ("Whole.docx", whole.clone(), json!({})),
        ("Damaged.docx", damaged(&whole, settings), json!({ "unreadParts": [settings] })),
        ("Fields.docx", with_nested_fields(&whole, 34), json!({ "flattened": { "fields": 2, "tables": 0 } })),
        ("Tables.docx", with_nested_tables(&whole, 25), json!({ "flattened": { "fields": 0, "tables": 1 } })),
    ] {
        let path = folder.join(name);
        std::fs::write(&path, file).unwrap();
        for command in ["text.insertFromFile", "object.insert", "file.compare", "file.combine"] {
            let mut doc = DocDocument::create("Other.docx", 0, 0).unwrap();
            let mut answer = doc.execute(command, json!({ "path": path })).unwrap();
            let answer = answer.as_object_mut().unwrap();
            let told: serde_json::Map<_, _> = ["unreadParts", "flattened"].iter().filter_map(|of| answer.remove_entry(*of)).collect();
            assert_eq!(json!(told), expected, "{command} {name}");
            assert_eq!(doc.unread_parts(), Vec::<String>::new(), "{command}: the document's own file is another");
        }
    }
    // The answer is as it is declared, in a header too.
    for command in ["text.insertFromFile", "object.insert"] {
        for place in ["caret.docStart", "header.edit"] {
            let mut doc = DocDocument::create("Other.docx", 0, 0).unwrap();
            doc.execute(place, json!({})).unwrap();
            let answer = doc.execute(command, json!({ "path": folder.join("Damaged.docx") })).unwrap();
            assert_eq!(answer["focus"]["story"].is_object(), place == "header.edit", "{answer}");
            let declared = doc.commands().into_iter().find(|one| one.id == command).unwrap().output_schema.unwrap();
            kition_kit::schema::validate_output(&declared).unwrap();
            let answer = serde_json::Map::from_iter([("answer".to_owned(), answer)]);
            kition_kit::schema::check_params(&json!({ "answer": declared }), &answer).unwrap();
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
