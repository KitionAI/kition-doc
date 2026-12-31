//! A Word document that opens only with a password (engine contract E25): it says so, opens with the
//! password, keeps it over edits, saves and a file read again, and is never written open to anybody
//! unless `file.encrypt` took the password away.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_kit::testing::check_password;
use kition_kit::{KitDocument, OpenError};
use serde_json::{Value, json};

const NAME: &str = "Contract.docx";
const PASSWORD: &str = "open sesame 7";

fn insert(doc: &mut DocDocument, text: &str) {
    doc.execute("text.insert", json!({ "text": text })).unwrap();
}

/// The text of the document's first paragraph.
fn text(doc: &mut DocDocument) -> String {
    doc.execute("file.paragraph", json!({ "path": [0] })).unwrap()["paragraph"]["text"].as_str().unwrap().to_owned()
}

/// A document saved after `file.encrypt` gave it [`PASSWORD`].
fn encrypted() -> Vec<u8> {
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap();
    insert(&mut doc, "Kept to ourselves.");
    assert!(!doc.encrypted());
    let answer = doc.execute("file.encrypt", json!({ "password": PASSWORD })).unwrap().to_string();
    assert!(!answer.contains(PASSWORD), "the answer names the password");
    assert!(doc.encrypted(), "told as soon as the command ran, before a save");
    doc.save(None).unwrap()
}

fn opened(file: &[u8]) -> DocDocument {
    DocDocument::open_with_password(NAME, file, Some(PASSWORD)).unwrap()
}

/// The file opens with [`PASSWORD`], and without it says that it wants one.
fn stays_locked(file: &[u8]) -> DocDocument {
    assert!(DocDocument::file_encrypted(NAME, file));
    assert!(matches!(DocDocument::open_with_password(NAME, file, None), Err(OpenError::PasswordRequired)));
    opened(file)
}

#[test]
fn a_file_asks_for_its_password_and_opens_with_it() {
    let file = encrypted();
    check_password::<DocDocument>(NAME, &file, PASSWORD).unwrap();
    assert_eq!(text(&mut opened(&file)), "Kept to ourselves.");
}

/// Office 2007 and many server programs encrypt a file in an older way. This one was made without
/// Kition; saved again, it is under the same password.
#[test]
fn a_file_encrypted_as_office_2007_does_opens_with_its_password() {
    let file = include_bytes!("../../../cases/regressions/issue-office-2007-password/input/office-2007.docx");
    check_password::<DocDocument>(NAME, file, PASSWORD).unwrap();
    assert_eq!(text(&mut opened(file)), "Kept since 2007.");
}

#[test]
fn a_file_without_a_password_opens_with_any() {
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap();
    insert(&mut doc, "Open to all.");
    let file = doc.save(None).unwrap();
    assert!(!DocDocument::file_encrypted(NAME, &file));
    let mut again = DocDocument::open_with_password(NAME, &file, Some(PASSWORD)).unwrap();
    assert!(!again.encrypted() && !again.dirty());
    insert(&mut again, "Still ");
    assert!(!DocDocument::file_encrypted(NAME, &again.save(None).unwrap()), "a password nobody set is not the document's");
}

#[test]
fn an_edited_document_is_saved_under_its_password() {
    let mut doc = stays_locked(&encrypted());
    insert(&mut doc, "Clause four. ");
    let saved = doc.save(None).unwrap();
    doc.mark_saved();
    assert!(doc.encrypted() && !doc.dirty());
    let mut again = stays_locked(&saved);
    assert_eq!(text(&mut again), "Clause four. Kept to ourselves.");
    assert!(!format!("{}{}", again.inspect().unwrap(), again.execute("file.properties", json!({})).unwrap()).contains(PASSWORD));

    // Another program saved the file: read again, it is still under its password.
    insert(&mut again, "Clause five. ");
    let theirs = again.save(None).unwrap();
    assert!(doc.reconcile_reread(&opened(&theirs)).unwrap());
    assert!(doc.encrypted());
    assert_eq!(text(&mut stays_locked(&doc.save(None).unwrap())), "Clause five. Clause four. Kept to ourselves.");

    // Taken away, anybody opens it.
    doc.execute("file.encrypt", json!({ "password": Value::Null })).unwrap();
    assert!(!doc.encrypted() && doc.dirty());
    let open = doc.save(None).unwrap();
    assert!(!DocDocument::file_encrypted(NAME, &open) && DocDocument::open(NAME, &open).is_ok());
}

/// A file read again that has a password now, or none any more, is what the document is saved as.
#[test]
fn a_file_read_again_brings_the_password_it_has() {
    let locked = encrypted();
    let mut doc = opened(&locked);
    doc.execute("file.encrypt", json!({ "password": Value::Null })).unwrap();
    let plain = doc.save(None).unwrap();

    let mut doc = DocDocument::open(NAME, &plain).unwrap();
    assert!(doc.reconcile_reread(&opened(&locked)).unwrap());
    assert!(doc.encrypted());
    stays_locked(&doc.save(None).unwrap());

    let mut doc = opened(&locked);
    assert!(doc.reconcile_reread(&DocDocument::open(NAME, &plain).unwrap()).unwrap());
    assert!(!doc.encrypted());
    assert!(!DocDocument::file_encrypted(NAME, &doc.save(None).unwrap()));
}

/// Everybody could read a file of a format that has no place for the password.
#[test]
fn a_format_without_a_password_is_not_written() {
    let mut doc = opened(&encrypted());
    for name in ["Contract.kdoc", "Contract.txt", "Contract.odt", "Contract.html"] {
        let refused = doc.save(Some(name)).unwrap_err();
        assert!(refused.contains(".docx") && refused.contains("file.encrypt") && !refused.contains(PASSWORD), "{name}: {refused}");
    }
    stays_locked(&doc.save(Some("Copy.docx")).unwrap());
    doc.execute("file.encrypt", json!({ "password": Value::Null })).unwrap();
    assert!(doc.save(Some("Contract.kdoc")).is_ok());
}

/// A copy says nothing of the document's own file: a save of that which nobody answered may have reached it,
/// so a document undone since is still to save, whether the copy was written or refused.
#[test]
fn a_copy_leaves_a_save_that_nobody_answered() {
    let plain = DocDocument::create(NAME, 0, 0).unwrap().save(None).unwrap();
    for (file, copies) in [(encrypted(), ["Copy.kdoc", "Copy.docx"]), (plain, ["Copy.docx", "Copy.kdoc"])] {
        let locked = DocDocument::file_encrypted(NAME, &file);
        for copy in copies {
            let mut doc = DocDocument::open_with_password(NAME, &file, Some(PASSWORD)).unwrap();
            insert(&mut doc, "Clause four. ");
            doc.save(None).unwrap();
            doc.execute("edit.undo", json!({})).unwrap();
            assert!(doc.dirty(), "the save may be on the file");
            assert_eq!(doc.copy_as(copy).is_err(), locked && copy.ends_with(".kdoc"), "{copy}");
            assert!(doc.dirty(), "{copy} takes nothing back");
            // It did reach the file, which has the clause the document has not.
            doc.mark_saved();
            assert!(doc.dirty(), "{copy}");
        }
    }
}

/// What a host stored of the document would hold its text in the clear (document data D21): none is
/// taken for a file that opens only with a password.
#[test]
fn a_stored_state_opens_no_encrypted_file() {
    let file = encrypted();
    let mut doc = opened(&file);
    let (snapshot, blobs) = (doc.snapshot().unwrap(), doc.blobs().unwrap());
    assert!(DocDocument::open_with_kdm_state(NAME, &file, &snapshot, &blobs).is_err());
    assert!(DocDocument::open_with_kdm_state_keeping(NAME, &file, &snapshot, &blobs, true).is_err());
}
