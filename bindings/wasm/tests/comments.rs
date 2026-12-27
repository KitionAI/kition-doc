//! Comment threads between two KDM states as a host drives them (Kition platform rule M23): a
//! KDM state open for commenting only (`setCommentOnly`) refuses edits of the content, answers no
//! unsaved changes, and sends changes that touch only `CommentThread` and `Comment` objects (what
//! a sync server takes from a commenter, sync protocol 1.6).

mod common;

use std::collections::BTreeSet;

use common::NAME;
use kdm_model::DocModel;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::kdm::{ActorId, KdmState};
use kition_kit::session::KitModel;
use serde_json::{Value, json};

fn exec(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn first() -> DocDocument {
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap_or_else(|error| panic!("{error}"));
    exec(&mut doc, "text.insert", json!({ "text": "Shared words to talk about." }));
    doc
}

fn join(of: &mut DocDocument) -> DocDocument {
    let (snapshot, blobs) = (of.snapshot().unwrap_or_else(|e| panic!("{e}")), of.blobs().unwrap_or_else(|e| panic!("{e}")));
    DocDocument::open_with_kdm_state(NAME, &[], &snapshot, &blobs).unwrap_or_else(|e| panic!("{e}"))
}

fn send(from: &mut DocDocument, to: &mut DocDocument) {
    let since = to.version().unwrap_or_else(|e| panic!("{e}"));
    to.add_blobs(&from.blobs().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    to.import_changes(&from.export_changes(&since).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
}

fn exchange(a: &mut DocDocument, b: &mut DocDocument) {
    for _ in 0..4 {
        send(a, b);
        send(b, a);
    }
    assert_eq!(a.version().ok(), b.version().ok(), "the KDM states converge");
}

fn threads(doc: &mut DocDocument) -> Vec<Value> {
    exec(doc, "comment.list", json!({})).as_array().cloned().unwrap_or_default()
}

fn select_words(doc: &mut DocDocument, from: usize, to: usize) {
    exec(doc, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": from } }));
    exec(doc, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": to }, "extend": true }));
}

#[test]
fn a_commenters_changes_touch_only_comment_objects() {
    let mut a = first();
    let mut b = join(&mut a);
    b.set_comment_only(true);
    let (before, since) = (b.snapshot().unwrap_or_else(|e| panic!("{e}")), b.version().unwrap_or_else(|e| panic!("{e}")));
    assert!(b.execute("text.insert", json!({ "text": "no" })).is_err(), "typing is refused");
    assert!(b.execute("format.bold", json!({})).is_err(), "formatting is refused");
    select_words(&mut b, 7, 12);
    let thread = exec(&mut b, "comment.add", json!({ "body": "Which words?", "author": "user:bob", "name": "Bob" }))["id"].clone();
    exec(&mut b, "comment.reply", json!({ "id": thread, "body": "These", "author": "user:bob", "name": "Bob" }));
    exec(&mut b, "comment.resolve", json!({ "id": thread }));
    assert!(!b.dirty(), "a commenter has nothing to save");

    // The changes as the server sees them: every object they touch is a comment's.
    let changes = b.export_changes(&since).unwrap_or_else(|e| panic!("{e}"));
    let mut kdm_state = KdmState::load(DocModel::schema(), &before, ActorId::random()).unwrap_or_else(|e| panic!("{e}"));
    let old = kdm_state.state_json().unwrap_or_else(|e| panic!("{e}"));
    kdm_state.take_changed();
    kdm_state.import_changes(&changes).unwrap_or_else(|e| panic!("{e}"));
    let new = kdm_state.state_json().unwrap_or_else(|e| panic!("{e}"));
    let types: BTreeSet<String> = kdm_state
        .take_changed()
        .iter()
        .map(|o| {
            let ty = |state: &Value| state["objects"][o.as_str()]["$type"].as_str().map(str::to_owned);
            ty(&new).or_else(|| ty(&old)).unwrap_or_default()
        })
        .collect();
    assert_eq!(types, ["Comment", "CommentThread"].into_iter().map(str::to_owned).collect());
    // Its comments carry Bob's principal as their author.
    let authors: BTreeSet<String> = new["objects"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, o)| o["$type"] == json!("Comment"))
        .filter_map(|(_, o)| o["author"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(authors, ["user:bob".to_owned()].into_iter().collect());

    exchange(&mut a, &mut b);
    let found = threads(&mut a);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["resolved"], json!(true));
    assert_eq!(found[0]["anchor"]["quote"], json!("words"));
}

/// A commenter's thread lives in the stored KDM state alone (a read-only document's file is never
/// written, Kit UI protocol UI-R7): opened again with the file unchanged since (`fileUnchanged`),
/// the KDM state's threads stay; with a file changed since, the file wins, its comments with it.
#[test]
fn a_commenters_thread_in_the_stored_kdm_state_stays_while_the_file_is_unchanged() {
    let mut editor = first();
    select_words(&mut editor, 0, 6);
    exec(&mut editor, "comment.add", json!({ "body": "In the file", "author": "user:ann", "name": "Ann" }));
    let file = editor.save(Some(NAME)).unwrap_or_else(|e| panic!("{e}"));
    let (snapshot, blobs) = (editor.snapshot().unwrap_or_else(|e| panic!("{e}")), editor.blobs().unwrap_or_else(|e| panic!("{e}")));

    let mut commenter = DocDocument::open_with_kdm_state(NAME, &file, &snapshot, &blobs).unwrap_or_else(|e| panic!("{e}"));
    commenter.set_comment_only(true);
    select_words(&mut commenter, 7, 12);
    let theirs = exec(&mut commenter, "comment.add", json!({ "body": "Which words?", "author": "user:bob", "name": "Bob" }))["id"].clone();
    let (stored, stored_blobs) = (commenter.snapshot().unwrap_or_else(|e| panic!("{e}")), commenter.blobs().unwrap_or_else(|e| panic!("{e}")));
    let bodies = |doc: &mut DocDocument| -> Vec<String> {
        threads(doc).iter().map(|thread| thread["comments"][0]["body"].as_str().unwrap_or_default().to_owned()).collect()
    };

    let mut kept = DocDocument::open_with_kdm_state_keeping(NAME, &file, &stored, &stored_blobs, true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bodies(&mut kept), ["In the file", "Which words?"], "the commenter's thread stays while the file is unchanged");
    assert!(threads(&mut kept).iter().any(|thread| thread["id"] == theirs), "with its id");
    assert!(!kept.dirty(), "the document opens clean");
    // Saved with nothing new, the file gets the commenter's thread too (not the old bytes again).
    let resaved = kept.save(Some(NAME)).unwrap_or_else(|e| panic!("{e}"));
    let mut from_file = DocDocument::open(NAME, &resaved).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bodies(&mut from_file), ["In the file", "Which words?"], "an editor's save writes the commenter's thread into the file");

    let mut file_wins = DocDocument::open_with_kdm_state_keeping(NAME, &file, &stored, &stored_blobs, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bodies(&mut file_wins), ["In the file"], "a file changed since wins, its comments with it");
}

/// A page (`.html`, a view format) has no place for comments, so the stored KDM state's are the
/// document's whatever the file says (data model 7.3): a page changed elsewhere brings its new
/// content and every stored comment stays, on its text; the page's bytes never hold a comment.
#[test]
fn a_page_changed_elsewhere_keeps_the_stored_comments() {
    const PAGE: &str = "Page.html";
    let mut editor = first();
    select_words(&mut editor, 0, 6);
    exec(&mut editor, "comment.add", json!({ "body": "On the page", "author": "user:ann", "name": "Ann" }));
    let page = editor.save(Some(PAGE)).unwrap_or_else(|e| panic!("{e}"));
    let (snapshot, blobs) = (editor.snapshot().unwrap_or_else(|e| panic!("{e}")), editor.blobs().unwrap_or_else(|e| panic!("{e}")));
    assert!(!String::from_utf8_lossy(&page).contains("On the page"), "the page holds no comment");

    // Opened again with the page as it was: the comment is there.
    let mut same = DocDocument::open_with_kdm_state(PAGE, &page, &snapshot, &blobs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(threads(&mut same).len(), 1, "the unchanged page keeps the comment");

    // The page changed elsewhere (another program wrote it): its content wins, the comment stays.
    let edited = String::from_utf8_lossy(&page).replace("talk about", "talk about today");
    assert!(edited.contains("talk about today"), "the page was changed");
    let mut reopened = DocDocument::open_with_kdm_state_keeping(PAGE, edited.as_bytes(), &snapshot, &blobs, false).unwrap_or_else(|e| panic!("{e}"));
    let found = threads(&mut reopened);
    assert_eq!(found.len(), 1, "the stored comment stays");
    assert_eq!(found[0]["comments"][0]["body"], json!("On the page"));
    assert_eq!(found[0]["anchor"]["quote"], json!("Shared"), "on its text");
    let saved = reopened.save(Some(PAGE)).unwrap_or_else(|e| panic!("{e}"));
    let saved = String::from_utf8_lossy(&saved);
    assert!(saved.contains("talk about today"), "the page's own change is taken");
    assert!(!saved.contains("On the page"), "saving the page writes no comment into it");
}

/// The same for a page reread while it is open (the host saw it change on disk).
#[test]
fn a_page_reread_keeps_the_stored_comments() {
    const PAGE: &str = "Page.html";
    let mut editor = first();
    select_words(&mut editor, 0, 6);
    exec(&mut editor, "comment.add", json!({ "body": "On the page", "author": "user:ann", "name": "Ann" }));
    let page = editor.save(Some(PAGE)).unwrap_or_else(|e| panic!("{e}"));
    let (snapshot, blobs) = (editor.snapshot().unwrap_or_else(|e| panic!("{e}")), editor.blobs().unwrap_or_else(|e| panic!("{e}")));
    let mut open = DocDocument::open_with_kdm_state(PAGE, &page, &snapshot, &blobs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(threads(&mut open).len(), 1);

    let edited = String::from_utf8_lossy(&page).replace("talk about", "talk about today");
    let mut fresh = DocDocument::open(PAGE, edited.as_bytes()).unwrap_or_else(|e| panic!("{e}"));
    fresh.carry_kdm_state_objects(&open).unwrap_or_else(|e| panic!("{e}"));
    fresh.restore_editor_state(&open.editor_state()).unwrap_or_else(|e| panic!("{e}"));
    assert!(open.reconcile_reread(&fresh).unwrap_or_else(|e| panic!("{e}")));
    let found = threads(&mut open);
    assert_eq!(found.len(), 1, "the stored comment stays");
    assert_eq!(found[0]["anchor"]["quote"], json!("Shared"), "on its text");
    let saved = open.save(Some(PAGE)).unwrap_or_else(|e| panic!("{e}"));
    assert!(String::from_utf8_lossy(&saved).contains("talk about today"), "the page's own change is taken");
}

/// Who writes a comment, and when, is the own person's to give (CM-C5): a host's step and another
/// person's that give one are refused before anything is written, and write as themselves without it.
#[test]
fn a_hosts_step_gives_no_writer_and_no_time() {
    use kition_kit::kdm::Origin;
    for caller in [Origin::system("host"), Origin::person("user:bob")] {
        let mut doc = first();
        select_words(&mut doc, 0, 6);
        for (key, value) in [("author", "user:ann"), ("name", "Ann"), ("created", "2020-01-01T09:00:00Z")] {
            let refused = doc.execute_as("comment.add", json!({ "body": "Which words?", key: value }), &caller).unwrap_err();
            assert!(refused.starts_with("invalid-params:") && refused.contains(&format!("`{key}`")), "{refused}");
            assert!(threads(&mut doc).is_empty(), "{key}: nothing is written");
        }
        doc.execute_as("comment.add", json!({ "body": "Which words?" }), &caller).unwrap_or_else(|error| panic!("{error}"));
        let comment = &threads(&mut doc)[0]["comments"][0];
        assert_ne!(comment["author"], json!("user:ann"));
        assert_ne!(comment["created"], json!("2020-01-01T09:00:00Z"));
    }
}
