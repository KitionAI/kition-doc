//! Comment threads through the engine's commands (Kition platform rule M23): a thread on
//! a selection, replies, resolving, deleting a reply or the whole thread, and going to one; a
//! session open for commenting only refuses every edit of the content, writes only comment
//! objects, and takes its own comments back with Undo.

use std::collections::BTreeSet;

use kition_doc_engine::doc::{Document, Pos};
use kition_doc_engine::{Session, Version};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn new_session() -> Session {
    let mut s = Session::new(Document::new());
    for (i, t) in ["Alpha paragraph one.", "Beta paragraph two."].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, "text.insert", json!({ "text": t }));
    }
    // Made now, so a peer opens the same replica.
    s.version().unwrap_or_else(|e| panic!("{e}"));
    s
}

fn peer(a: &mut Session) -> Session {
    let mut b = Session::new(Document::new());
    let blobs = a.blobs().unwrap_or_else(|e| panic!("{e}"));
    b.open_snapshot(&a.snapshot().unwrap_or_else(|e| panic!("{e}")), blobs).unwrap_or_else(|e| panic!("{e}"));
    b
}

fn send(from: &mut Session, to: &mut Session) {
    let since = to.version().unwrap_or_else(|e| panic!("{e}"));
    to.add_blobs(&from.blobs().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    to.import_changes(&from.export_changes(&since).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
}

fn sync(a: &mut Session, b: &mut Session) {
    for _ in 0..8 {
        send(a, b);
        send(b, a);
        if a.version().ok() == b.version().ok() {
            return;
        }
    }
    panic!("the replicas did not converge");
}

fn select(s: &mut Session, block: usize, from: usize, to: usize) {
    let anchor = serde_json::to_value(Pos::body(block, from)).unwrap_or_default();
    let focus = serde_json::to_value(Pos::body(block, to)).unwrap_or_default();
    run(s, "caret.set", json!({ "pos": anchor }));
    run(s, "caret.set", json!({ "pos": focus, "extend": true }));
}

fn threads(s: &mut Session) -> Vec<Value> {
    run(s, "comment.list", json!({})).as_array().cloned().unwrap_or_default()
}

fn bodies(thread: &Value) -> Vec<String> {
    thread["comments"].as_array().into_iter().flatten().map(|c| c["body"].as_str().unwrap_or("").to_owned()).collect()
}

/// The types of the objects the replica changed between `before` (a snapshot) and now.
fn touched(s: &mut Session, before: &[u8], since: &Version) -> BTreeSet<String> {
    let schema = <kition_doc_engine::kdm_model::DocModel as kition_kit_model::KitModel>::schema();
    let mut replica = kition_kit_kdm::Replica::load(schema, before, kition_kit_kdm::ActorId::random()).unwrap_or_else(|e| panic!("{e}"));
    let old = replica.state_json().unwrap_or_else(|e| panic!("{e}"));
    replica.take_changed();
    replica.import_changes(&s.export_changes(since).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    let new = replica.state_json().unwrap_or_else(|e| panic!("{e}"));
    replica
        .take_changed()
        .iter()
        .map(|o| {
            let ty = |state: &Value| state["objects"][o.as_str()]["$type"].as_str().map(str::to_owned);
            ty(&new).or_else(|| ty(&old)).unwrap_or_default()
        })
        .collect()
}

use kition_doc_engine::kdm_model::kition_kit::kdm as kition_kit_kdm;
use kition_doc_engine::kdm_model::kition_kit::session as kition_kit_model;

#[test]
fn a_thread_on_a_selection_with_replies_resolve_delete_and_go_to() {
    let mut s = new_session();
    select(&mut s, 1, 0, 4);
    let made = run(&mut s, "comment.add", json!({ "body": "Why Beta?", "author": "user:ann", "name": "Ann", "created": "2026-10-19T10:00:00Z" }));
    let thread = made["id"].as_str().unwrap_or_default().to_owned();
    let found = threads(&mut s);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["id"], json!(thread));
    assert_eq!(found[0]["anchor"]["quote"], json!("Beta"));
    assert_eq!(found[0]["anchor"]["page"], json!("page:1"), "placed on its page");
    assert_eq!(found[0]["comments"][0]["author"], json!("user:ann"));
    assert_eq!(found[0]["comments"][0]["name"], json!("Ann"));
    assert_eq!(found[0]["comments"][0]["created"], json!("2026-10-19T10:00:00Z"));

    let answer = run(&mut s, "comment.reply", json!({ "id": thread, "body": "Second", "author": "user:bob", "name": "Bob" }));
    run(&mut s, "comment.reply", json!({ "id": thread, "body": "Third" }));
    run(&mut s, "comment.resolve", json!({ "id": thread, "resolved": true }));
    let found = threads(&mut s);
    assert_eq!(bodies(&found[0]), ["Why Beta?", "Second", "Third"]);
    assert_eq!(found[0]["resolved"], json!(true));

    run(&mut s, "comment.delete", json!({ "id": thread, "comment": answer["comment"] }));
    assert_eq!(bodies(&threads(&mut s)[0]), ["Why Beta?", "Third"]);

    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "comment.goto", json!({ "id": thread }));
    assert_eq!(s.selected_text(), "Beta");

    run(&mut s, "comment.delete", json!({ "id": thread }));
    assert!(threads(&mut s).is_empty());
    assert!(s.doc.comments.is_empty() && !s.doc.parts.values().any(|p| p.kind == kition_doc_engine::doc::PartKind::Comment));
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body).trim_end(), "Alpha paragraph one.\nBeta paragraph two.");
}

#[test]
fn a_commenter_comments_but_cannot_edit_and_writes_only_comments() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    b.set_comment_only(true);
    let (before, since) = (b.snapshot().unwrap_or_else(|e| panic!("{e}")), b.version().unwrap_or_else(|e| panic!("{e}")));
    let text = b.doc.plain_text(kition_doc_engine::doc::StoryRef::Body);
    for (id, params) in [
        ("text.insert", json!({ "text": "x" })),
        ("format.bold", json!({})),
        ("text.newParagraph", json!({})),
        ("table.insert", json!({ "rows": 1, "columns": 1 })),
        ("change.track", json!({})),
    ] {
        let error = b.run(id, &params).err().unwrap_or_else(|| panic!("{id} ran"));
        assert!(error.to_string().contains("commenting only"), "{id}: {error}");
    }
    assert_eq!(b.doc.plain_text(kition_doc_engine::doc::StoryRef::Body), text, "the content is as it was");
    // Selecting still works, and a comment goes on the selection.
    select(&mut b, 0, 6, 15);
    let thread = run(&mut b, "comment.add", json!({ "body": "Nice", "author": "user:bob", "name": "Bob" }))["id"].clone();
    run(&mut b, "comment.reply", json!({ "id": thread, "body": "And this", "author": "user:bob", "name": "Bob" }));
    run(&mut b, "comment.resolve", json!({ "id": thread }));
    let types = touched(&mut b, &before, &since);
    assert_eq!(types, ["Comment", "CommentThread"].into_iter().map(str::to_owned).collect(), "only comment objects");
    // Undo takes the commenter's own last step back.
    run(&mut b, "edit.undo", json!({}));
    assert_eq!(threads(&mut b)[0]["resolved"], json!(false));
    sync(&mut a, &mut b);
    let found = threads(&mut a);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["anchor"]["quote"], json!("paragraph"));
    assert_eq!(bodies(&found[0]), ["Nice", "And this"]);
    assert_eq!(found[0]["comments"][0]["author"], json!("user:bob"));
}

#[test]
fn a_person_writes_as_the_session_identity_and_an_agent_as_it_says() {
    let mut s = new_session();
    s.host_comment_identity = Some(("user:ann".into(), "Ann".into()));
    select(&mut s, 0, 0, 5);
    // A person's call names someone else: the comment is the session identity's all the same.
    let thread = run(&mut s, "comment.add", json!({ "body": "Mine", "author": "user:eve", "name": "Eve" }))["id"].clone();
    run(&mut s, "comment.reply", json!({ "id": thread, "body": "Also mine", "name": "Eve" }));
    // An agent says who writes.
    let agent = kition_doc_engine::Origin::agent("agent:helper");
    s.execute_as("comment.reply", &json!({ "id": thread, "body": "The agent's", "author": "agent:helper", "name": "Helper" }), &agent)
        .unwrap_or_else(|e| panic!("{e}"));
    let found = threads(&mut s);
    let who: Vec<(Value, Value)> = found[0]["comments"].as_array().into_iter().flatten().map(|c| (c["author"].clone(), c["name"].clone())).collect();
    assert_eq!(
        who,
        [(json!("user:ann"), json!("Ann")), (json!("user:ann"), json!("Ann")), (json!("agent:helper"), json!("Helper"))],
        "a person writes as the session's identity; an agent as it names itself"
    );
}

/// Ann's thread written by name only (as a comment read from a file is), and Cy's with a principal.
fn others_threads(a: &mut Session) {
    select(a, 0, 0, 5);
    run(a, "comment.add", json!({ "body": "Ann's", "name": "Ann" }));
    select(a, 1, 0, 4);
    run(a, "comment.add", json!({ "body": "Cy's", "author": "user:cy", "name": "Cy" }));
}

/// The id of the thread whose first comment says `first` (comment numbers are a session's own).
fn thread_saying(s: &mut Session, first: &str) -> Value {
    threads(s)
        .into_iter()
        .find(|t| bodies(t).first().map(String::as_str) == Some(first))
        .map(|t| t["id"].clone())
        .unwrap_or_else(|| panic!("no thread {first}"))
}

#[test]
fn a_commenter_edits_and_deletes_only_their_own_comments() {
    let mut a = new_session();
    others_threads(&mut a);
    let mut b = peer(&mut a);
    let (ann, cy) = (thread_saying(&mut b, "Ann's"), thread_saying(&mut b, "Cy's"));
    b.set_comment_only(true);
    b.host_comment_identity = Some(("user:bob".into(), "Bob".into()));
    select(&mut b, 0, 6, 15);
    let own = run(&mut b, "comment.add", json!({ "body": "Bob's" }))["id"].clone();
    let reply = run(&mut b, "comment.reply", json!({ "id": cy, "body": "Bob replies" }))["comment"].clone();
    // Their own: edited and deleted.
    run(&mut b, "comment.edit", json!({ "id": own, "body": "Bob's, edited" }));
    run(&mut b, "comment.delete", json!({ "id": cy, "comment": reply }));
    // Another's, by principal or by name: refused, and so is deleting every comment, or a thread
    // whose comments are not all theirs.
    for (id, params) in [
        ("comment.edit", json!({ "id": cy, "body": "x" })),
        ("comment.edit", json!({ "id": ann, "body": "x" })),
        ("comment.delete", json!({ "id": cy })),
        ("comment.delete", json!({ "id": ann })),
        ("comment.delete", json!({ "all": true })),
    ] {
        let error = b.run(id, &params).err().unwrap_or_else(|| panic!("{id} {params} ran"));
        assert!(error.to_string().contains("commenting only"), "{id}: {error}");
    }
    let run_ok = run(&mut b, "comment.reply", json!({ "id": ann, "body": "Bob answers Ann" }));
    assert!(run_ok["comment"].is_string(), "a commenter replies to anyone");
    let found = threads(&mut b);
    assert_eq!(found.len(), 3);
    assert!(found.iter().any(|t| bodies(t) == ["Bob's, edited"]));
    assert!(found.iter().any(|t| bodies(t) == ["Cy's"]));
    assert!(found.iter().any(|t| bodies(t) == ["Ann's", "Bob answers Ann"]));
    run(&mut b, "comment.delete", json!({ "id": own }));

    // A comment with no principal is its writer's by the name people see.
    let mut c = peer(&mut a);
    let (ann, cy) = (thread_saying(&mut c, "Ann's"), thread_saying(&mut c, "Cy's"));
    c.set_comment_only(true);
    c.host_comment_identity = Some(("user:ann".into(), "Ann".into()));
    run(&mut c, "comment.edit", json!({ "id": ann, "body": "Ann's, edited" }));
    assert!(c.run("comment.edit", &json!({ "id": cy, "body": "x" })).is_err());

    // An editor edits and deletes any comment.
    let (ann, cy) = (thread_saying(&mut a, "Ann's"), thread_saying(&mut a, "Cy's"));
    a.host_comment_identity = Some(("user:dee".into(), "Dee".into()));
    run(&mut a, "comment.edit", json!({ "id": cy, "body": "Edited by Dee" }));
    run(&mut a, "comment.delete", json!({ "id": ann }));
    run(&mut a, "comment.delete", json!({ "all": true }));
    assert!(threads(&mut a).is_empty());
}

#[test]
fn editing_a_comment_keeps_the_formatting_of_what_it_leaves() {
    use kition_doc_engine::doc::{Comment, Paragraph, PartKind, para_block};
    let mut doc = Document::new();
    doc.body = vec![para_block(Paragraph::with_text("Alpha", Default::default()))];
    let mut first = Paragraph::with_text("Bold start", Default::default());
    first.format(0, 4, &|c| c.bold = Some(true)).unwrap_or_else(|e| panic!("{e}"));
    let mut second = Paragraph::with_text("See the site", Default::default());
    second.format(8, 12, &|c| c.link = Some("https://example.com".into())).unwrap_or_else(|e| panic!("{e}"));
    let mut third = Paragraph::with_text("Last", Default::default());
    third.format(0, 4, &|c| c.italic = Some(true)).unwrap_or_else(|e| panic!("{e}"));
    let part = doc.add_part(PartKind::Comment, vec![para_block(first.clone()), para_block(second), para_block(third.clone())]);
    doc.comments.insert(0, Comment { author: "Ann".into(), part, ..Default::default() });
    let mut s = Session::new(doc);
    run(&mut s, "comment.edit", json!({ "id": "c0", "body": "Bold start\nSee the new site\nLast\nAdded" }));
    let blocks = &s.doc.parts[&part].blocks;
    assert_eq!(blocks.len(), 4);
    assert_eq!(blocks[0].as_para(), Some(&first), "an unchanged paragraph stays as it was");
    let changed = blocks[1].as_para().unwrap_or_else(|| panic!("a paragraph"));
    assert_eq!(changed.plain_text(), "See the new site");
    assert_eq!(changed.props_of_char(changed.text.find("site").unwrap_or(0)).link.as_deref(), Some("https://example.com"), "the link stays");
    assert_eq!(changed.props_of_char(changed.text.find("new").unwrap_or(0)).link, None, "new words outside the link");
    assert_eq!(blocks[2].as_para(), Some(&third));
    assert_eq!(blocks[3].as_para().map(Paragraph::plain_text).as_deref(), Some("Added"));
    // The same text again changes nothing.
    let before = s.doc.parts[&part].blocks.clone();
    run(&mut s, "comment.edit", json!({ "id": "c0", "body": "Bold start\nSee the new site\nLast\nAdded" }));
    assert_eq!(s.doc.parts[&part].blocks, before);
}
