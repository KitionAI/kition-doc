//! The `.kdoc` format as Kition Doc declares it to kition-sdk's `kition-container` (`KitModel` M25 to
//! M27): the container's own rules are tested in kition-sdk; these check the kit's parameters (its
//! media type, format name, kit id and error names) and what the cases `doc.file.kdoc/*` name.

mod common;

use std::io::Read;

use kdm_model::kdoc::{self, KDOC};
use kition_container::{Container, Meta};
use kition_kit::kdm::ActorId;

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

/// A file holds content, never a host's snapshot (data model 7.4, C10): a `.kdoc` whose
/// `content.json` has a `version` is refused as damaged, read, opened or made into a new document.
#[test]
fn a_file_holding_a_hosts_snapshot_is_refused() {
    let (kdm_state, _) = common::new_kdm_state(&common::rich(), &common::SharedBlobs::default());
    let bytes = kdoc::write(&kdm_state, &[]).unwrap();
    kdoc::open(&bytes, ActorId::random()).unwrap();
    let mut parts = KDOC.read(&bytes).unwrap();
    parts.content = kdm_state.snapshot().unwrap();
    let held = KDOC.write(&parts).unwrap();
    let refusals = [
        kdoc::read(&held).err(),
        kdoc::open(&held, ActorId::random()).err(),
        kdoc::with_new_properties(&held, "2026-12-22T00:00:00Z", None, None).err(),
    ];
    for refused in refusals {
        let said = refused.expect("a snapshot is no file").to_string();
        assert!(said.starts_with("damaged") && said.contains("version"), "{said}");
    }
    // A fork takes a host's snapshot as what it writes.
    let forked = kdoc::replace_kdm_state(&bytes, &kdm_state.snapshot().unwrap()).unwrap();
    kdoc::open(&forked, ActorId::random()).unwrap();
}
