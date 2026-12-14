//! Comment threads between two replicas as a host drives them (Kition platform rule M23): a
//! replica open for commenting only (`setCommentOnly`) refuses edits of the content, answers no
//! unsaved changes, and sends changes that touch only `CommentThread` and `Comment` objects (what
//! a sync server takes from a commenter, sync protocol 1.6).

mod common;

use std::collections::BTreeSet;

use common::NAME;
use kdm_model::DocModel;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::kdm::{ActorId, Replica};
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
    DocDocument::open_with_replica(NAME, &[], &snapshot, &blobs).unwrap_or_else(|e| panic!("{e}"))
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
    assert_eq!(a.version().ok(), b.version().ok(), "the replicas converge");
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
    let mut replica = Replica::load(DocModel::schema(), &before, ActorId::random()).unwrap_or_else(|e| panic!("{e}"));
    let old = replica.state_json().unwrap_or_else(|e| panic!("{e}"));
    replica.take_changed();
    replica.import_changes(&changes).unwrap_or_else(|e| panic!("{e}"));
    let new = replica.state_json().unwrap_or_else(|e| panic!("{e}"));
    let types: BTreeSet<String> = replica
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

#[test]
fn host_discussions_protect_native_comment_stories_during_content_edits() {
    let mut file = first();
    select_words(&mut file, 7, 12);
    exec(&mut file, "comment.add", json!({ "body": "Keep this comment" }));
    let bytes = file.save(None).unwrap();
    let mut doc = DocDocument::open(NAME, &bytes).unwrap();
    doc.protect_file_comments();
    doc.protect_file_comments(); // Repeating setup must keep the file protected.
    let original = threads(&mut doc);
    assert_eq!(original[0]["comments"][0]["body"], "Keep this comment");
    assert!(doc.execute("comment.delete", json!({ "all": true })).is_err());
    let pos = json!({ "story": { "part": 1 }, "path": [0], "off": 0 });
    exec(&mut doc, "caret.set", json!({ "pos": pos }));
    assert!(doc.execute("text.insert", json!({ "text": "Updated " })).is_err());
    assert_eq!(threads(&mut doc), original);
    assert!(!doc.dirty());
    select_words(&mut doc, 0, 0);
    exec(&mut doc, "text.insert", json!({ "text": "Prefix " }));
    for command in ["edit.undo", "edit.redo"] {
        exec(&mut doc, command, json!({}));
        assert_eq!(threads(&mut doc)[0]["comments"], original[0]["comments"]);
    }
    let saved = doc.save(None).unwrap();
    let mut reopened = DocDocument::open(NAME, &saved).unwrap();
    assert_eq!(threads(&mut reopened)[0]["comments"][0]["body"], "Keep this comment");
    exec(&mut reopened, "comment.delete", json!({ "all": true }));
    assert!(threads(&mut reopened).is_empty(), "without host ownership the file can still be reviewed");
}

fn reviewed() -> DocDocument {
    let mut doc = first();
    select_words(&mut doc, 7, 12);
    exec(&mut doc, "comment.add", json!({ "body": "Keep me" }));
    doc
}

#[test]
fn protected_commands_and_model_agree_on_file_comment_writes() {
    use kition_kit::session::model::Exchange;

    let mut doc = reviewed();
    let thread = threads(&mut doc).remove(0);
    let mut existing = Exchange::new();
    existing.describe(&mut doc).unwrap();
    let version = doc.version().unwrap();
    doc.protect_file_comments();
    let disabled = doc.disabled_commands();
    for command in doc.commands().iter().filter(|c| c.id.starts_with("comment.")) {
        assert_eq!(command.enabled, !command.mutates, "{}", command.id);
        assert_eq!(disabled.contains(&command.id), command.mutates, "{}", command.id);
    }
    let mut model = Exchange::new();
    for op in [
        json!({"op": "set", "target": thread["toolId"], "field": "resolved", "value": true}),
        json!({"op": "text.set", "target": thread["comments"][0]["toolId"], "field": "body", "text": "Changed"}),
        json!({"op": "delete", "target": thread["toolId"]}),
        json!({"op": "create", "type": "Comment", "fields": {"author": "reviewer"}}),
    ] {
        let error = model.batch(&mut doc, &json!({"ops": [op]}), false).unwrap_err();
        assert_eq!(error.code.as_str(), "read-only", "{op}: {error:?}");
        assert_eq!(doc.version().unwrap(), version);
    }
    assert_eq!(threads(&mut doc), std::slice::from_ref(&thread));
    let resolve = json!({"op": "set", "target": thread["toolId"], "field": "resolved", "value": true});
    assert!(existing.batch(&mut doc, &json!({"ops": [resolve]}), false).is_err());
    let load = json!({"ops": [], "load": [{"target": "root", "fields": ["body"]}]});
    let block = model.batch(&mut doc, &load, false).unwrap()["loaded"][0]["fields"]["body"][0].clone();
    let insert = json!({"op": "text.insert", "target": block, "field": "text", "index": 0, "text": "Prefix "});
    assert!(model.batch(&mut doc, &json!({"ops": [insert, resolve]}), false).is_err());
    assert_eq!(doc.version().unwrap(), version);
    model.batch(&mut doc, &json!({"ops": [insert]}), false).unwrap();
    assert_ne!(doc.version().unwrap(), version);
    doc.set_comment_only(true);
    assert!(doc.execute("text.insert", json!({"text": "No"})).is_err());
    doc.set_comment_only(false);
    exec(&mut doc, "text.insert", json!({"text": "Yes"}));
    assert!(doc.execute("comment.delete", json!({"all":true})).is_err());
}

#[test]
fn protected_local_changes_preserve_file_comments_but_peers_still_sync() {
    let mut doc = reviewed();
    let mut draft = join(&mut doc);
    let origin = kition_kit::kdm::Origin::person("reviewer");
    let base = doc.version().unwrap();
    doc.protect_file_comments();
    let original = threads(&mut doc);
    exec(&mut draft, "comment.delete", json!({"all": true}));
    let changes = draft.export_changes(&base).unwrap();
    assert!(doc.compare_changes(&changes).is_err());
    assert!(doc.merge_changes(&changes, &origin).is_err());
    assert!(doc.restore_state(&draft.snapshot().unwrap(), &origin).is_err());
    assert_eq!(doc.version().unwrap(), base);
    assert_eq!(threads(&mut doc), original);

    let mut edit = join(&mut doc);
    select_words(&mut edit, 0, 0);
    exec(&mut edit, "text.insert", json!({"text": "Prefix "}));
    let checkpoint = doc.snapshot().unwrap();
    doc.merge_changes(&edit.export_changes(&base).unwrap(), &origin).unwrap();
    assert_ne!(doc.version().unwrap(), base);
    doc.restore_state(&checkpoint, &origin).unwrap();
    assert_eq!(threads(&mut doc), original);
    let mut peer = join(&mut doc);
    let peer_id = threads(&mut peer)[0]["id"].clone();
    exec(&mut peer, "comment.resolve", json!({"id": peer_id}));
    send(&mut peer, &mut doc);
    assert_eq!(threads(&mut doc)[0]["resolved"], true);
}

#[test]
fn protection_keeps_content_history_without_replaying_comment_edits() {
    let mut doc = reviewed();
    let original = threads(&mut doc);
    select_words(&mut doc, 0, 0);
    exec(&mut doc, "text.insert", json!({"text": "Prefix "}));
    doc.protect_file_comments();
    let version = doc.version().unwrap();
    exec(&mut doc, "edit.undo", json!({}));
    assert_ne!(doc.version().unwrap(), version);
    let boundary = doc.version().unwrap();
    exec(&mut doc, "edit.undo", json!({}));
    assert_eq!(doc.version().unwrap(), boundary);
    assert_eq!(threads(&mut doc), original);
    doc.protect_file_comments();
    exec(&mut doc, "edit.redo", json!({}));
    assert_ne!(doc.version().unwrap(), boundary);

    let mut doc = reviewed();
    exec(&mut doc, "edit.undo", json!({}));
    doc.protect_file_comments();
    exec(&mut doc, "edit.redo", json!({}));
    assert!(threads(&mut doc).is_empty());
}

#[test]
fn protection_also_bounds_the_live_replicas_own_history() {
    use kition_kit::kdm::live_port::LiveRequest;

    let mut doc = first();
    LiveRequest::Start(0).through(|ticket| doc.import_changes(ticket), str::to_owned).unwrap();
    select_words(&mut doc, 7, 12);
    exec(&mut doc, "comment.add", json!({"body": "Keep"}));
    let id = threads(&mut doc)[0]["id"].clone();
    exec(&mut doc, "comment.reply", json!({"id": id, "body": "Reply"}));
    assert!(doc.undo().unwrap().0);
    let original = threads(&mut doc);
    doc.protect_file_comments();
    assert!(!doc.can_undo() && !doc.can_redo());
    exec(&mut doc, "edit.undo", json!({}));
    exec(&mut doc, "edit.redo", json!({}));
    assert_eq!(threads(&mut doc), original);
    select_words(&mut doc, 0, 0);
    exec(&mut doc, "text.insert", json!({"text": "Prefix "}));
    assert!(doc.undo().unwrap().0);
    assert!(doc.redo().unwrap().0);
    assert!(doc.undo().unwrap().0);
    assert!(!doc.undo().unwrap().0);
    assert_eq!(threads(&mut doc), original);
}

#[test]
fn tightening_access_cannot_replay_a_move_or_an_earlier_content_edit() {
    let mut doc = reviewed();
    let id = threads(&mut doc)[0]["id"].clone();
    exec(&mut doc, "select.text", json!({"text": "Shared"}));
    let anchor = exec(&mut doc, "comment.anchor", json!({}));
    exec(&mut doc, "comment.move", json!({"id": id, "anchor": anchor}));
    doc.protect_file_comments();
    assert!(!doc.undo().unwrap().0);
    assert_eq!(threads(&mut doc)[0]["anchor"]["quote"], "Shared");
    select_words(&mut doc, 0, 0);
    exec(&mut doc, "text.insert", json!({"text": "Prefix "}));
    assert!(doc.can_undo());
    doc.set_comment_only(true);
    assert!(!doc.undo().unwrap().0);
    assert!(!doc.redo().unwrap().0);
}
