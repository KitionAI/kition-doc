//! The `.kdoc` format as Kition Doc declares it to kition-sdk's `kition-container` (`KitModel` M25 to
//! M27): the container's own rules are tested in kition-sdk; these check the kit's parameters (its
//! media type, format name, kit id and error names) and what the cases `doc.file.kdoc/*` name.

use std::io::Read;

use kdm_model::kdoc::KDOC;
use kition_container::{Container, Meta};

fn sample() -> Container {
    Container {
        meta: Meta { kdm: 1, schema_version: 1, doc_id: "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b".into(), ..Meta::default() },
        content: br#"{"kdm":1}"#.to_vec(),
        extra: Vec::new(),
    }
}

#[test]
fn the_format_is_the_one_kit_json_declares() {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../../kit.json")).unwrap();
    let declared = manifest.to_string();
    assert!(declared.contains(&format!("\"{}\"", KDOC.media_type)), "kit.json declares {}", KDOC.media_type);
    assert_eq!((KDOC.name, KDOC.kit, KDOC.not_ours, KDOC.too_new), ("kition.doc", "kit.doc", "not-a-doc", "too-new"));
}

#[test]
fn round_trips_every_part_with_mimetype_first_and_stored() {
    let bytes = KDOC.write(&sample()).unwrap();
    assert!(KDOC.is_container(&bytes));
    let read = KDOC.read(&bytes).unwrap();
    assert_eq!((read.meta.format.as_str(), read.meta.kit.as_str(), read.content.as_slice()), ("kition.doc", "kit.doc", br#"{"kdm":1}"#.as_slice()));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut first = zip.by_index(0).unwrap();
    assert_eq!((first.name(), first.compression()), ("mimetype", zip::CompressionMethod::Stored));
    let mut mime = String::new();
    first.read_to_string(&mut mime).unwrap();
    assert_eq!(mime, "application/vnd.kition.doc+zip");
    assert_eq!(KDOC.write(&read).unwrap(), bytes, "the same parts are the same bytes");
}

#[test]
fn refuses_foreign_files_as_not_a_doc() {
    let error = KDOC.read(b"plain text").unwrap_err().to_string();
    assert!(error.starts_with("not-a-doc"), "{error}");
}

#[test]
fn unknown_entries_are_written_back_byte_for_byte() {
    let mut file = sample();
    file.extra.push(("later/notes.bin".into(), vec![9, 8, 7, 0, 255]));
    let back = KDOC.read(&KDOC.write(&file).unwrap()).unwrap();
    assert_eq!(back.extra, file.extra);
}
