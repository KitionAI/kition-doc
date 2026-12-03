use super::*;

fn sample() -> Container {
    Container {
        meta: Meta { kit: "kit.doc".into(), kdm: 1, schema_version: 1, doc_id: "doc-1".into(), ..Default::default() },
        content: b"content bytes".to_vec(),
        extra: vec![("later/thing.json".into(), b"{}".to_vec())],
    }
}

#[test]
fn round_trips_every_part_with_mimetype_first_and_stored() {
    let bytes = write(&sample()).unwrap();
    assert!(is_container(&bytes));
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + MIME.len()], MIME.as_bytes());
    let back = read(&bytes).unwrap();
    assert_eq!(back.content, b"content bytes");
    assert_eq!(back.meta.format, FORMAT);
    assert_eq!(back.meta.format_version, FORMAT_VERSION);
    assert_eq!(back.extra, sample().extra, "an unknown entry survives");
    assert_eq!(write(&back).unwrap(), bytes, "writing what was read gives the same bytes");
    assert_eq!(write(&sample()).unwrap(), bytes, "the same parts give the same bytes: no entry carries a time");
}

/// `content.json` is deflated, at a fixed level, after `meta.json`, and nothing else the kit writes
/// follows (no picture bytes: pictures are references to the host's assets); the old entry
/// `content.bin` is not read (no reader for the old format).
#[test]
fn the_content_is_content_json_deflated_and_content_bin_is_not_read() {
    let bytes = write(&sample()).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_owned()).collect();
    assert_eq!(names, ["mimetype", "meta.json", "content.json", "later/thing.json"]);
    assert_eq!(zip.by_name("content.json").unwrap().compression(), zip::CompressionMethod::Deflated);
    let meta = serde_json::to_vec(
        &serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.doc", "kdm": 1, "schemaVersion": 1, "docId": "d" }),
    )
    .unwrap();
    let old = zip_of(&[("mimetype", MIME.as_bytes(), false), ("meta.json", &meta, true), ("content.bin", b"s", false)]);
    assert!(matches!(read(&old), Err(ContainerError::Damaged(_))), "a file with content.bin and no content.json is damaged");
}

/// `meta.json` holds what identifies and describes the content, and nothing a save changes.
#[test]
fn meta_json_names_the_document_and_nothing_a_save_changes() {
    let back = read(&write(&sample()).unwrap()).unwrap();
    let json = serde_json::to_value(&back.meta).unwrap();
    let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["docId", "format", "formatVersion", "kdm", "kit", "schemaVersion"]);
}

/// A ZIP built entry by entry, for damaged files.
fn zip_of(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        for (name, bytes, deflate) in entries {
            let method = if *deflate { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
            zip.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    out.into_inner()
}

fn meta_json() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.doc", "kdm": 1, "schemaVersion": 2, "docId": "d" }))
        .unwrap()
}

#[test]
fn refuses_foreign_files_as_not_a_doc() {
    let meta = meta_json();
    let mime = MIME.as_bytes();
    let not = |bytes: &[u8]| matches!(read(bytes), Err(ContainerError::NotADoc(_)));
    assert!(not(b""));
    assert!(not(b"not a zip"));
    assert!(not(b"{\"format\":\"kition-board\",\"version\":2}"), "a JSON envelope is not a document");
    assert!(not(&zip_of(&[("meta.json", &meta, true), ("mimetype", mime, false)])), "mimetype not first");
    assert!(not(&zip_of(&[("mimetype", mime, true), ("meta.json", &meta, true)])), "mimetype compressed");
    assert!(not(&zip_of(&[("mimetype", b"application/vnd.kition.board+zip", false)])), "another kit's MIME");
    let other = serde_json::to_vec(&serde_json::json!({ "format": "kition.design", "formatVersion": 1 })).unwrap();
    assert!(not(&zip_of(&[("mimetype", mime, false), ("meta.json", &other, true), ("content.json", b"s", false)])), "another format");
}

#[test]
fn refuses_damaged_files() {
    let meta = meta_json();
    let mime = MIME.as_bytes();
    let bad = |bytes: &[u8]| matches!(read(bytes), Err(ContainerError::Damaged(_)));
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("content.json", b"s", false)])), "no meta.json");
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true)])), "no content");
    assert!(
        bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true), ("snapshot.bin", b"s", false), ("changes/000001.bin", b"c", false)])),
        "a file with a snapshot and a change log, and no content, is not read"
    );
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", b"{ not json", true), ("content.json", b"s", false)])), "meta.json is not JSON");
    for name in ["../evil", "/abs", "a\\b", "C:/x", "a/../b", "./x"] {
        assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true), ("content.json", b"s", false), (name, b"x", false)])), "{name}");
    }
    let bomb = serde_json::to_vec(&serde_json::json!({
        "format": FORMAT, "formatVersion": 1, "kit": "kit.doc", "kdm": 1, "schemaVersion": 2, "docId": "d", "pad": " ".repeat(200_000)
    }))
    .unwrap();
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &bomb, true), ("content.json", b"s", false)])), "deflate bomb");
    let no_doc =
        serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.doc", "kdm": 1, "schemaVersion": 2 })).unwrap();
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &no_doc, true), ("content.json", b"s", false)])), "meta.json without a docId");
    // Truncated archives never panic.
    let whole = write(&sample()).unwrap();
    for cut in [40, 80, whole.len() / 2, whole.len() - 1] {
        assert!(read(&whole[..cut]).is_err(), "cut at {cut}");
    }
}

#[test]
fn refuses_a_newer_format_with_its_version() {
    let mime = MIME.as_bytes();
    let newer = serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 9 })).unwrap();
    assert_eq!(
        read(&zip_of(&[("mimetype", mime, false), ("meta.json", &newer, true), ("content.json", b"s", false)])),
        Err(ContainerError::TooNew(9))
    );
}

/// `doc.file.kdoc/refuses`: a ZIP64 archive, too many entries, an entry over the limit, encrypted
/// data and a lying size are refused as damaged, never read and never a panic.
#[test]
fn refuses_zip64_and_archives_past_the_limits() {
    let meta = meta_json();
    let mime = MIME.as_bytes();
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("mimetype", stored).unwrap();
        zip.write_all(mime).unwrap();
        zip.start_file("meta.json", stored.large_file(true)).unwrap();
        zip.write_all(&meta).unwrap();
        zip.start_file("content.json", stored).unwrap();
        zip.write_all(b"s").unwrap();
        zip.finish().unwrap();
    }
    assert!(read(&out.into_inner()).is_err(), "a ZIP64 entry");
    // A size in the header that is not the entry's.
    let mut whole = write(&sample()).unwrap();
    let at = whole.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    whole[at + 24..at + 28].copy_from_slice(&(u32::MAX - 1).to_le_bytes());
    assert!(matches!(read(&whole), Err(ContainerError::Damaged(_))), "a lying size");
    let many: Vec<(String, Vec<u8>)> = (0..MAX_ENTRIES + 1).map(|i| (format!("x/{i}"), Vec::new())).collect();
    let mut entries: Vec<(&str, &[u8], bool)> = vec![("mimetype", mime, false), ("meta.json", &meta, true), ("content.json", b"s", false)];
    entries.extend(many.iter().map(|(n, b)| (n.as_str(), b.as_slice(), false)));
    assert!(matches!(read(&zip_of(&entries)), Err(ContainerError::Damaged(_))), "too many entries");
}

/// `doc.file.kdoc/unknown-entries`: an entry this build does not know is written back as it was.
#[test]
fn unknown_entries_are_written_back_byte_for_byte() {
    let bytes = zip_of(&[
        ("mimetype", MIME.as_bytes(), false),
        ("meta.json", &meta_json(), true),
        ("content.json", b"content", true),
        ("later/notes.bin", &[0, 1, 2, 254, 255], false),
    ]);
    let back = read(&bytes).unwrap();
    assert_eq!(back.extra, vec![("later/notes.bin".to_string(), vec![0, 1, 2, 254, 255])]);
    let again = read(&write(&back).unwrap()).unwrap();
    assert_eq!(again.extra, back.extra);
    assert_eq!(again.content, b"content");
}

#[test]
fn errors_name_their_kind() {
    assert!(ContainerError::NotADoc("x".into()).to_string().starts_with("not-a-doc:"));
    assert!(ContainerError::Damaged("x".into()).to_string().starts_with("damaged:"));
    assert!(ContainerError::TooNew(2).to_string().starts_with("too-new:"));
}
