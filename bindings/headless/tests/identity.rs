//! `file.identity` and `file.fork` (Kit Process Protocol section 5.6, KitModel M7a)
//! through the real `kition-doc` process: a `.docx` saved by Kition carries its document id in a
//! custom XML part of Kition's own (D5), so a copy of it is the same document and a fork is a new
//! one under a new id; a `.docx` another program wrote carries none, and forks as the same bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit_host::{HeadlessKit, LaunchOptions};
use serde_json::json;

const LIMIT: Duration = Duration::from_secs(30);

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-doc-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

async fn launch(dir: &Path) -> HeadlessKit {
    let mut options = LaunchOptions::new(env!("CARGO_BIN_EXE_kition-doc"));
    options.workspace = Some(dir.to_path_buf());
    HeadlessKit::launch(options).await.unwrap()
}

/// The conformance document, edited and saved by the kit.
fn document() -> Vec<u8> {
    let basic = std::fs::read(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/basic.docx"))).unwrap();
    let mut doc = DocDocument::open("Plan.docx", &basic).unwrap();
    doc.execute("text.insert", json!({ "text": "Typed before the fork. " })).unwrap();
    doc.save(Some("Plan.docx")).unwrap()
}

/// The document id of a document, made as an edit makes its KDM state.
trait DocIdAfterEdit {
    fn doc_id_after_edit(self) -> String;
}

impl DocIdAfterEdit for DocDocument {
    fn doc_id_after_edit(mut self) -> String {
        self.execute("text.insert", json!({ "text": "x" })).unwrap();
        self.doc_id().unwrap()
    }
}

#[tokio::test]
async fn a_docx_file_carries_its_document_id_and_forks_under_a_new_one() {
    let dir = workspace("plain");
    let bytes = document();
    std::fs::write(dir.join("Plan.docx"), &bytes).unwrap();
    let basic = std::fs::read(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/basic.docx"))).unwrap();
    std::fs::write(dir.join("Other.docx"), &basic).unwrap();
    let kit = launch(&dir).await;
    assert!(kit.serves("file.identity"), "{}", kit.capabilities());

    // A document Kition saved and a byte copy of it carry the document's id, the one the document
    // opened from the file has.
    let id = DocDocument::open("Plan.docx", &bytes).unwrap().doc_id_after_edit();
    std::fs::copy(dir.join("Plan.docx"), dir.join("Copy.docx")).unwrap();
    for path in ["Plan.docx", "Copy.docx"] {
        assert_eq!(kit.identity(path, LIMIT).await.unwrap().doc_id.map(|id| id.to_string()), Some(id.clone()), "{path}");
    }
    // An empty file (made for the kit before it saved one) and another program's file carry none.
    std::fs::write(dir.join("New.docx"), b"").unwrap();
    for path in ["New.docx", "Other.docx"] {
        assert_eq!(kit.identity(path, LIMIT).await.unwrap().doc_id, None, "{path}");
    }

    // A fork is the same document under a new id, and leaves the source as it was.
    let fork = kit.fork("Plan.docx", "Fork.docx", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.map(|id| id.to_string()).expect("the fork has an id");
    assert_ne!(fork_id, id);
    assert_eq!(fork.name, "Fork.docx");
    assert!(!fork.version.is_empty());
    assert_eq!(kit.identity("Fork.docx", LIMIT).await.unwrap().doc_id.map(|id| id.to_string()), Some(fork_id.clone()));
    assert_eq!(std::fs::read(dir.join("Plan.docx")).unwrap(), bytes, "the source is unchanged");
    let forked = DocDocument::open("Fork.docx", &std::fs::read(dir.join("Fork.docx")).unwrap()).unwrap();
    assert_eq!(forked.doc_id_after_edit(), fork_id);
    // A file that carries no id forks as the same bytes, with none.
    let other = kit.fork("Other.docx", "OtherCopy.docx", LIMIT).await.unwrap();
    assert_eq!(other.doc_id, None);
    assert_eq!(std::fs::read(dir.join("OtherCopy.docx")).unwrap(), basic, "a file without an id forks unchanged");
    let empty = kit.fork("New.docx", "NewCopy.docx", LIMIT).await.unwrap();
    assert_eq!(empty.doc_id, None);
    assert_eq!(std::fs::read(dir.join("NewCopy.docx")).unwrap(), b"");

    // A fork never replaces a file.
    std::fs::write(dir.join("Taken.docx"), b"someone else's file").unwrap();
    let taken = kit.fork("Plan.docx", "Taken.docx", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");
    assert_eq!(std::fs::read(dir.join("Taken.docx")).unwrap(), b"someone else's file", "the existing file is kept");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A `.kdoc` holds its document's content: it, and a byte copy, are that document; a fork is a
/// copy under a new id.
#[tokio::test]
async fn a_kdoc_file_is_its_document_and_forks_under_a_new_id() {
    let dir = workspace("kdoc");
    let mut doc = DocDocument::create("Notes.kdoc", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Kition document" })).unwrap();
    let id = doc.doc_id().unwrap();
    let bytes = doc.save(Some("Notes.kdoc")).unwrap();
    std::fs::write(dir.join("Notes.kdoc"), &bytes).unwrap();
    std::fs::copy(dir.join("Notes.kdoc"), dir.join("Copy.kdoc")).unwrap();
    let kit = launch(&dir).await;
    for path in ["Notes.kdoc", "Copy.kdoc"] {
        assert_eq!(kit.identity(path, LIMIT).await.unwrap().doc_id.map(|id| id.to_string()), Some(id.clone()), "{path}");
    }
    let fork = kit.fork("Notes.kdoc", "Fork.kdoc", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.map(|id| id.to_string()).expect("the fork has an id");
    assert_ne!(fork_id, id);
    let forked = DocDocument::open("Fork.kdoc", &std::fs::read(dir.join("Fork.kdoc")).unwrap()).unwrap();
    assert_eq!(forked.doc_id().as_deref(), Some(fork_id.as_str()));
    assert_eq!(std::fs::read(dir.join("Notes.kdoc")).unwrap(), bytes, "the source is unchanged");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}
