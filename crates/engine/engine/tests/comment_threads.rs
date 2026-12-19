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
    // Made now, so a peer opens the same KDM state.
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
    panic!("the KDM states did not converge");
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

/// The types of the objects the KDM state changed between `before` (a snapshot) and now.
fn touched(s: &mut Session, before: &[u8], since: &Version) -> BTreeSet<String> {
    let schema = <kition_doc_engine::kdm_model::DocModel as kition_kit_model::KitModel>::schema();
    let mut kdm_state = kition_kit_kdm::KdmState::load(schema, before, kition_kit_kdm::ActorId::random()).unwrap_or_else(|e| panic!("{e}"));
    let old = kdm_state.state_json().unwrap_or_else(|e| panic!("{e}"));
    kdm_state.take_changed();
    kdm_state.import_changes(&s.export_changes(since).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    let new = kdm_state.state_json().unwrap_or_else(|e| panic!("{e}"));
    kdm_state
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

/// A thread's id (`thread:<object id>`) is never one of its comments' (`comment:<object id>`),
/// so the comments part, which holds each id once, takes the list as it is; each names only what
/// it is the id of, and a session's own numbers (`t0`, `c0`, `0`) name nothing.
#[test]
fn a_thread_and_its_comments_have_ids_of_their_own() {
    let mut s = commented_beta();
    let found = threads(&mut s);
    let ids: Vec<Value> = found[0]["comments"].as_array().into_iter().flatten().map(|c| c["id"].clone()).collect();
    let thread = found[0]["id"].clone();
    assert!(thread.as_str().is_some_and(|id| id.starts_with("thread:")), "{found:?}");
    assert!(ids.iter().all(|id| id.as_str().is_some_and(|id| id.starts_with("comment:"))), "{found:?}");
    assert_eq!(ids.len(), 2);
    assert!(!ids.contains(&found[0]["id"]), "{found:?}");
    // A comment's id names no thread, a thread's id no comment, and a session number neither.
    assert!(s.run("comment.resolve", &json!({ "id": ids[0] })).is_err());
    assert!(s.run("comment.resolve", &json!({ "id": "c0" })).is_err());
    assert!(s.run("comment.resolve", &json!({ "id": "t0" })).is_err());
    assert!(s.run("comment.reply", &json!({ "id": 0, "body": "x" })).is_err());
    assert!(s.run("comment.delete", &json!({ "id": thread, "comment": thread })).is_err());
    assert!(s.run("comment.delete", &json!({ "id": thread, "comment": "c1" })).is_err());
    assert_eq!(bodies(&threads(&mut s)[0]), ["Why beta?", "Because."]);
    run(&mut s, "comment.edit", json!({ "id": thread, "comment": ids[1], "body": "Because!" }));
    run(&mut s, "comment.resolve", json!({ "id": thread }));
    let found = threads(&mut s);
    assert_eq!(bodies(&found[0]), ["Why beta?", "Because!"]);
    assert_eq!(found[0]["resolved"], json!(true));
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

    // An editor resolves and deletes any comment (its text is its author's to edit).
    let (ann, cy) = (thread_saying(&mut a, "Ann's"), thread_saying(&mut a, "Cy's"));
    a.host_comment_identity = Some(("user:dee".into(), "Dee".into()));
    run(&mut a, "comment.resolve", json!({ "id": cy }));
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
    let thread = run(&mut s, "comment.list", json!({}))[0]["id"].clone();
    run(&mut s, "comment.edit", json!({ "id": thread, "body": "Bold start\nSee the new site\nLast\nAdded" }));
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
    run(&mut s, "comment.edit", json!({ "id": thread, "body": "Bold start\nSee the new site\nLast\nAdded" }));
    assert_eq!(s.doc.parts[&part].blocks, before);
}

/// A session (no KDM state) on "Alpha beta gamma." with a thread on "beta" and a reply.
fn commented_beta() -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
    select(&mut s, 0, 6, 10);
    let thread = run(&mut s, "comment.add", json!({ "body": "Why beta?", "name": "Ann" }))["id"].clone();
    run(&mut s, "comment.reply", json!({ "id": thread, "body": "Because.", "name": "Bo" }));
    s
}

/// Where the `n`-th character of the first paragraph's visible text is (comment markers
/// skipped), in characters of the paragraph (markers counted), as `caret.set` takes it.
fn visible(s: &Session, n: usize) -> usize {
    let p = s.doc.para(kition_doc_engine::doc::StoryRef::Body, &kition_doc_engine::doc::Path::top(0)).unwrap_or_else(|| panic!("a paragraph"));
    let mut seen = 0;
    let mut k = 0;
    for (at, c) in p.text.chars().enumerate() {
        if c == kition_doc_engine::doc::para::OBJ {
            let marker = p.objects.get(k).is_some_and(|o| o.is_comment_marker());
            k += 1;
            if marker {
                continue;
            }
        }
        if seen == n {
            return at;
        }
        seen += 1;
    }
    p.text.chars().count()
}

fn quotes(s: &mut Session) -> Vec<Value> {
    threads(s).iter().map(|t| t["anchor"]["quote"].clone()).collect()
}

#[test]
fn deleting_a_comments_whole_text_deletes_its_thread_and_undo_brings_it_back() {
    // The commented text alone, as Go to Comment selects it.
    let mut s = commented_beta();
    let thread = threads(&mut s)[0]["id"].clone();
    run(&mut s, "comment.goto", json!({ "id": thread }));
    run(&mut s, "text.backspace", json!({}));
    assert!(threads(&mut s).is_empty(), "the thread went with its text");
    assert!(s.doc.comments.is_empty() && !s.doc.parts.values().any(|p| p.kind == kition_doc_engine::doc::PartKind::Comment));
    run(&mut s, "edit.undo", json!({}));
    let back = threads(&mut s);
    assert_eq!(back.len(), 1);
    assert_eq!(bodies(&back[0]), ["Why beta?", "Because."]);
    assert_eq!(back[0]["anchor"]["quote"], json!("beta"));

    // A selection around it, markers and all.
    let mut s = commented_beta();
    let (from, to) = (visible(&s, 4), visible(&s, 12));
    select(&mut s, 0, from, to);
    run(&mut s, "text.delete", json!({}));
    assert!(threads(&mut s).is_empty());
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body), "Alphamma.");
}

#[test]
fn deleting_part_of_a_comments_text_narrows_its_range() {
    // From before the range into it: the range starts where the deletion did.
    let mut s = commented_beta();
    let (from, to) = (visible(&s, 3), visible(&s, 8));
    select(&mut s, 0, from, to);
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(quotes(&mut s), [json!("ta")]);
    // From inside it past its end.
    let mut s = commented_beta();
    let (from, to) = (visible(&s, 8), visible(&s, 13));
    select(&mut s, 0, from, to);
    run(&mut s, "text.delete", json!({}));
    assert_eq!(quotes(&mut s), [json!("be")]);
    // Backspace just after the range takes its last character; Delete just before it its first.
    let mut s = commented_beta();
    let after = visible(&s, 10);
    select(&mut s, 0, after, after);
    run(&mut s, "text.backspace", json!({}));
    let before = visible(&s, 6);
    select(&mut s, 0, before, before);
    run(&mut s, "text.delete", json!({}));
    assert_eq!(quotes(&mut s), [json!("et")]);
    // Typing over the whole range, markers and all, keeps the comment on what is typed.
    let mut s = commented_beta();
    let (from, to) = (visible(&s, 6), visible(&s, 10));
    select(&mut s, 0, from - 1, to + 1);
    run(&mut s, "text.insert", json!({ "text": "BETA" }));
    assert_eq!(quotes(&mut s), [json!("BETA")]);
}

#[test]
fn copied_comments_are_new_comments_and_cut_ones_move() {
    // Copy and paste: a second thread, its own comments and ids, the first one unchanged.
    let mut s = commented_beta();
    let end = visible(&s, 17);
    select(&mut s, 0, 0, end);
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let found = threads(&mut s);
    assert_eq!(found.len(), 2);
    assert_ne!(found[0]["id"], found[1]["id"]);
    for t in &found {
        assert_eq!(bodies(t), ["Why beta?", "Because."]);
        assert_eq!(t["anchor"]["quote"], json!("beta"));
    }
    assert_eq!(s.doc.comments.len(), 4);
    let parts: BTreeSet<u32> = s.doc.comments.values().map(|c| c.part).collect();
    assert_eq!(parts.len(), 4, "each comment its own text");
    // Saved, every comment is its own, with ids of its own.
    let bytes = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    let again = kition_doc_docx::read(&bytes).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.comments.len(), 4);
    let durable: BTreeSet<String> = again.comments.values().map(|c| c.durable_id.clone()).collect();
    assert_eq!(durable.len(), 4, "{durable:?}");

    // Cut and paste: the same thread, moved.
    let mut s = commented_beta();
    let end = visible(&s, 17);
    select(&mut s, 0, 0, end);
    run(&mut s, "edit.cut", json!({}));
    assert!(threads(&mut s).is_empty(), "cut, the thread is on the clipboard");
    run(&mut s, "text.insert", json!({ "text": "Before. " }));
    run(&mut s, "edit.paste", json!({}));
    let found = threads(&mut s);
    assert_eq!(found.len(), 1);
    // The same thread: its first comment the one cut (the session's comment 0), named by the id
    // of the object the KDM state holds it in now.
    assert!(s.doc.comments.contains_key(&0) && s.doc.comments[&0].parent.is_none(), "the same thread");
    assert!(found[0]["id"].as_str().is_some_and(|id| id.starts_with("thread:")), "{found:?}");
    assert_eq!(bodies(&found[0]), ["Why beta?", "Because."]);
    assert_eq!(found[0]["anchor"]["quote"], json!("beta"));
    // Pasted again, it is a copy.
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(threads(&mut s).len(), 2);
}

#[test]
fn a_caret_anywhere_in_a_range_across_paragraphs_is_in_its_comment() {
    let mut s = Session::new(Document::new());
    for (i, t) in ["First paragraph.", "Middle paragraph.", "Last paragraph."].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, "text.insert", json!({ "text": t }));
    }
    let anchor = serde_json::to_value(Pos::body(0, 6)).unwrap_or_default();
    let focus = serde_json::to_value(Pos::body(2, 4)).unwrap_or_default();
    run(&mut s, "caret.set", json!({ "pos": anchor }));
    run(&mut s, "caret.set", json!({ "pos": focus, "extend": true }));
    run(&mut s, "comment.add", json!({ "body": "Across", "name": "Ann" }));
    // A caret in the middle paragraph, which holds neither end, is in the comment.
    select(&mut s, 1, 3, 3);
    run(&mut s, "comment.resolve", json!({}));
    assert_eq!(threads(&mut s)[0]["resolved"], json!(true));
    // Outside the range it is in none.
    select(&mut s, 2, 12, 12);
    assert!(s.run("comment.resolve", &json!({ "resolved": false })).is_err());
    select(&mut s, 1, 0, 0);
    run(&mut s, "comment.delete", json!({}));
    assert!(threads(&mut s).is_empty());
}

/// A document of 2,000 comment threads, a third with a reply and a quarter resolved, as a `.docx`.
fn many_threads() -> Vec<u8> {
    use kition_doc_engine::doc::{Comment, InlineObject, Paragraph, PartKind, para_block};
    let mut d = Document::new();
    d.body =
        (0..2000).map(|i| para_block(Paragraph::with_text(&format!("Paragraph {i} with some words to comment on."), Default::default()))).collect();
    let mut next = 0u32;
    for i in 0..2000usize {
        let root = next;
        let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text(&format!("Comment {i}"), Default::default()))]);
        d.comments
            .insert(root, Comment { author: "Ann".into(), date: "2026-12-14T10:00:00Z".into(), resolved: i % 4 == 0, part, ..Default::default() });
        next += 1;
        if i % 3 == 0 {
            let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Reply", Default::default()))]);
            d.comments.insert(next, Comment { author: "Bo".into(), parent: Some(root), part, ..Default::default() });
            next += 1;
        }
        let at = |off| Pos::body(i, off);
        d.insert_object(&at(14), InlineObject::CommentEnd { id: root }, &Default::default()).unwrap_or_else(|e| panic!("{e}"));
        d.insert_object(&at(10), InlineObject::CommentStart { id: root }, &Default::default()).unwrap_or_else(|e| panic!("{e}"));
    }
    kition_doc_docx::write(&d).unwrap_or_else(|e| panic!("{e}"))
}

/// The scale case: a document of 2,000 threads opens, lists its threads, takes an edit and lists
/// them again, and saves, each well within its budget (generous: the real times are printed).
#[test]
fn two_thousand_threads_open_list_edit_and_save_in_time() {
    use std::time::{Duration, Instant};
    let file = many_threads();
    let budget = Duration::from_secs(20);
    let timed = |what: &str, at: Instant| {
        let took = at.elapsed();
        println!("{what}: {took:?}");
        assert!(took < budget, "{what} took {took:?}");
    };
    let at = Instant::now();
    let doc = kition_doc_docx::read(&file).unwrap_or_else(|e| panic!("{e}"));
    let mut s = Session::new(doc);
    s.version().unwrap_or_else(|e| panic!("{e}"));
    timed("open", at);
    let at = Instant::now();
    let found = threads(&mut s);
    timed("comment.list", at);
    assert_eq!(found.len(), 2000);
    assert_eq!(found.iter().filter(|t| t["resolved"] == json!(true)).count(), 500);
    assert_eq!(found.iter().filter(|t| t["comments"].as_array().map_or(0, Vec::len) == 2).count(), 667);
    // Every thread's place at once, for its marker: none left out.
    let at = Instant::now();
    let anchors: Vec<Value> = found.iter().map(|t| t["anchor"].clone()).collect();
    let located = run(&mut s, "comment.locate", json!({ "anchors": anchors }));
    timed("comment.locate", at);
    let located = located.as_array().cloned().unwrap_or_default();
    assert_eq!(located.len(), 2000);
    assert!(located.iter().all(|l| l["found"] == json!(true)), "every thread is found");
    let at = Instant::now();
    select(&mut s, 1000, 0, 0);
    run(&mut s, "text.insert", json!({ "text": "New " }));
    let again = threads(&mut s);
    timed("an edit and comment.list again", at);
    assert_eq!(again.len(), 2000);
    let at = Instant::now();
    let saved = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    timed("save", at);
    assert_eq!(kition_doc_docx::read(&saved).unwrap_or_else(|e| panic!("{e}")).comments.len(), 2667);
}

#[test]
fn a_comments_text_is_edited_only_by_its_author_and_any_editor_resolves_or_deletes_it() {
    let mut a = new_session();
    others_threads(&mut a);
    let (ann, cy) = (thread_saying(&mut a, "Ann's"), thread_saying(&mut a, "Cy's"));
    // An editor signed in as Dee: another's comment is not Dee's to edit, by principal or by name.
    a.host_comment_identity = Some(("user:dee".into(), "Dee".into()));
    for id in [&cy, &ann] {
        let error = a.run("comment.edit", &json!({ "id": id, "body": "Edited by Dee" })).err().unwrap_or_else(|| panic!("Dee edited {id}"));
        assert!(error.to_string().contains("author"), "{error}");
    }
    select(&mut a, 0, 6, 15);
    let own = run(&mut a, "comment.add", json!({ "body": "Dee's" }))["id"].clone();
    run(&mut a, "comment.edit", json!({ "id": own, "body": "Dee's, edited" }));
    // An agent keeps its rights.
    let agent = kition_doc_engine::Origin::agent("agent:helper");
    a.execute_as("comment.edit", &json!({ "id": cy, "body": "Fixed by the agent" }), &agent).unwrap_or_else(|e| panic!("{e}"));
    // Any comment is the editor's to resolve and delete.
    run(&mut a, "comment.resolve", json!({ "id": ann }));
    run(&mut a, "comment.delete", json!({ "id": ann }));
    let found = threads(&mut a);
    assert!(found.iter().any(|t| bodies(t) == ["Fixed by the agent"]));
    assert!(found.iter().any(|t| bodies(t) == ["Dee's, edited"]));
    run(&mut a, "comment.delete", json!({ "all": true }));
    assert!(threads(&mut a).is_empty());
    // Signed in as Ann, the comment written by name is Ann's (no principal is kept in a file).
    let mut b = new_session();
    others_threads(&mut b);
    let ann = thread_saying(&mut b, "Ann's");
    b.host_comment_identity = Some(("user:ann".into(), "Ann".into()));
    run(&mut b, "comment.edit", json!({ "id": ann, "body": "Ann's, edited" }));
}

/// A mention as the commands take it.
fn mention(person: &str, name: &str, start: usize) -> Value {
    json!({ "person": person, "name": name, "start": start, "length": name.encode_utf16().count() + 1 })
}

fn mentions_of(thread: &Value, n: usize) -> Value {
    thread["comments"][n]["mentions"].clone()
}

#[test]
fn mentions_are_checked_listed_replaced_and_kept_in_the_file() {
    let mut s = new_session();
    select(&mut s, 1, 0, 4);
    // UTF-16 units: "😀 " is three before "@Bo Chen".
    let body = "😀 @Bo Chen, see @Ann.";
    let made = run(
        &mut s,
        "comment.add",
        json!({ "body": body, "name": "Cy", "mentions": [mention("user:bo", "Bo Chen", 3), mention("user:ann", "Ann", 17)] }),
    );
    let thread = made["id"].clone();
    let found = threads(&mut s);
    assert_eq!(
        mentions_of(&found[0], 0),
        json!([{ "person": "user:bo", "name": "Bo Chen", "start": 3, "length": 8 }, { "person": "user:ann", "name": "Ann", "start": 17, "length": 4 }])
    );
    // A range that does not say "@" and the name, one past the end, overlapping ones: refused.
    for bad in [
        json!([mention("user:bo", "Bo Chen", 2)]),
        json!([mention("user:ann", "Ann", 30)]),
        json!([{ "person": "user:bo", "name": "Bo Chen", "start": 3, "length": 8 }, { "person": "user:x", "name": "Bo", "start": 3, "length": 3 }]),
        json!([{ "name": "Ann", "start": 17, "length": 4 }]),
    ] {
        let error = s.run("comment.reply", &json!({ "id": thread, "body": body, "mentions": bad })).err().unwrap_or_else(|| panic!("{bad} ran"));
        assert!(error.to_string().contains("mentions"), "{error}");
    }
    run(&mut s, "comment.reply", json!({ "id": thread, "body": "Thanks @Cy", "name": "Bo Chen", "mentions": [mention("user:cy", "Cy", 7)] }));
    assert_eq!(mentions_of(&threads(&mut s)[0], 1), json!([{ "person": "user:cy", "name": "Cy", "start": 7, "length": 3 }]));

    // An edit replaces the mentions (KitCommon CM-C13): the call's, and without `mentions` none,
    // though the text still says "@Bo Chen".
    run(&mut s, "comment.edit", json!({ "id": thread, "body": "Hello there @Bo Chen.", "mentions": [mention("user:bo", "Bo Chen", 12)] }));
    assert_eq!(mentions_of(&threads(&mut s)[0], 0), json!([{ "person": "user:bo", "name": "Bo Chen", "start": 12, "length": 8 }]));
    run(&mut s, "comment.edit", json!({ "id": thread, "body": "Hello there @Bo Chen." }));
    assert!(threads(&mut s)[0]["comments"][0].get("mentions").is_none());
    // A mention covers "@" and the name, letter case aside; a range without the "@" is refused.
    run(&mut s, "comment.edit", json!({ "id": thread, "body": "Hello @bo chen.", "mentions": [mention("user:bo", "Bo Chen", 6)] }));
    assert_eq!(mentions_of(&threads(&mut s)[0], 0), json!([{ "person": "user:bo", "name": "Bo Chen", "start": 6, "length": 8 }]));
    let no_at = json!([{ "person": "user:bo", "name": "Bo Chen", "start": 7, "length": 7 }]);
    let error = s.run("comment.edit", &json!({ "id": thread, "body": "Hello @Bo Chen.", "mentions": no_at })).err().unwrap_or_else(|| panic!("ran"));
    assert!(error.to_string().contains("mentions"), "{error}");
    run(
        &mut s,
        "comment.edit",
        json!({ "id": thread, "body": "@Ann and @Bo Chen", "mentions": [mention("user:ann", "Ann", 0), mention("user:bo", "Bo Chen", 9)] }),
    );
    let listed = threads(&mut s);

    // Saved and opened again, the text says "@Ann" and the mentions are there, each named by its
    // name: the file holds no user id (CM-C13; the comments part gives the ids back).
    let bytes = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    let mut again = Session::new(kition_doc_docx::read(&bytes).unwrap_or_else(|e| panic!("{e}")));
    let reread = threads(&mut again);
    let by_name = |mentions: Value| -> Value {
        Value::Array(
            mentions
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|mut m| {
                    m["person"] = m["name"].clone();
                    m
                })
                .collect(),
        )
    };
    assert_eq!(reread[0]["comments"][0]["body"], json!("@Ann and @Bo Chen"));
    assert_eq!(mentions_of(&reread[0], 0), by_name(mentions_of(&listed[0], 0)));
    assert_eq!(mentions_of(&reread[0], 1), by_name(mentions_of(&listed[0], 1)));

    // Copied and pasted, the copy mentions the same people.
    let end = s.doc.para(kition_doc_engine::doc::StoryRef::Body, &kition_doc_engine::doc::Path::top(1)).map_or(0, |p| p.text.chars().count());
    select(&mut s, 1, 0, end);
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let found = threads(&mut s);
    assert_eq!(found.len(), 2);
    assert_eq!(mentions_of(&found[1], 0), mentions_of(&found[0], 0));
}

/// "Alpha beta gamma." with Ann's suggestion that "beta" become "delta", in a session signed in
/// as Dee, an editor.
fn suggested() -> (Session, Value) {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
    select(&mut s, 0, 6, 10);
    let thread =
        run(&mut s, "comment.add", json!({ "body": "Better word?", "author": "user:ann", "name": "Ann", "suggest": { "text": "delta" } }))["id"]
            .clone();
    s.host_comment_identity = Some(("user:dee".into(), "Dee".into()));
    (s, thread)
}

#[test]
fn an_accepted_suggestion_is_a_tracked_change_by_its_suggester() {
    let (mut s, thread) = suggested();
    let found = threads(&mut s);
    assert_eq!(found[0]["comments"][0]["suggest"], json!({ "text": "delta", "quote": "beta" }));
    assert!(!s.doc.settings.track_changes);
    let answer = run(&mut s, "comment.accept", json!({ "id": thread }));
    assert_eq!(answer["outcome"], json!("accepted"));
    assert!(!s.doc.settings.track_changes, "tracking stays as it was");
    let found = threads(&mut s);
    assert_eq!(found[0]["resolved"], json!(true));
    assert_eq!(found[0]["comments"][0]["suggest"]["outcome"], json!("accepted"));
    let kinds: Vec<(kition_doc_engine::doc::RevisionKind, String)> = s.doc.revisions.iter().map(|r| (r.kind, r.author.clone())).collect();
    assert!(kinds.iter().all(|(_, author)| author == "Ann"), "{kinds:?}");
    assert!(kinds.iter().any(|(k, _)| *k == kition_doc_engine::doc::RevisionKind::Insert), "{kinds:?}");
    assert!(kinds.iter().any(|(k, _)| *k == kition_doc_engine::doc::RevisionKind::Delete), "{kinds:?}");
    // Saved, a standard deletion and insertion by Ann.
    let bytes = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    let again = kition_doc_docx::read(&bytes).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.revisions.iter().filter(|r| r.author == "Ann").count(), again.revisions.len());
    // Accepting every change leaves the suggested text.
    let mut t = Session::new(again);
    run(&mut t, "change.acceptAll", json!({}));
    assert_eq!(t.doc.plain_text(kition_doc_engine::doc::StoryRef::Body), "Alpha delta gamma.");
    // Not twice; and one Undo takes it all back.
    assert!(s.run("comment.accept", &json!({ "id": thread })).is_err());
    run(&mut s, "edit.undo", json!({}));
    assert!(s.doc.revisions.is_empty());
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body), "Alpha beta gamma.");
    assert_eq!(threads(&mut s)[0]["resolved"], json!(false));
    assert_eq!(threads(&mut s)[0]["comments"][0]["suggest"], json!({ "text": "delta", "quote": "beta" }));
}

#[test]
fn a_rejected_suggestion_resolves_its_thread_and_leaves_the_text() {
    let (mut s, thread) = suggested();
    run(&mut s, "comment.reject", json!({ "id": thread }));
    let found = threads(&mut s);
    assert_eq!(found[0]["resolved"], json!(true));
    assert_eq!(found[0]["comments"][0]["suggest"]["outcome"], json!("rejected"));
    assert_eq!(s.doc.plain_text(kition_doc_engine::doc::StoryRef::Body), "Alpha beta gamma.");
    assert!(s.doc.revisions.is_empty());
    assert!(s.run("comment.accept", &json!({ "id": thread })).is_err(), "a rejected suggestion is not accepted");
    // Saved and opened again, the suggestion and its outcome are there.
    let bytes = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    let mut again = Session::new(kition_doc_docx::read(&bytes).unwrap_or_else(|e| panic!("{e}")));
    assert_eq!(threads(&mut again)[0]["comments"][0]["suggest"], json!({ "text": "delta", "quote": "beta", "outcome": "rejected" }));
}

#[test]
fn a_suggestion_on_text_that_changed_is_not_accepted() {
    let (mut s, thread) = suggested();
    // "beta" becomes "betas": a character typed into the range.
    run(&mut s, "comment.goto", json!({ "id": thread }));
    let at = s.sel.ordered().1;
    s.sel = kition_doc_engine::Selection::caret(at);
    run(&mut s, "text.insert", json!({ "text": "s" }));
    let error = s.run("comment.accept", &json!({ "id": thread })).err().unwrap_or_else(|| panic!("accepted"));
    assert!(error.to_string().contains("changed"), "{error}");
    // A thread without a suggestion has nothing to accept or reject.
    select(&mut s, 0, 0, 5);
    let plain = run(&mut s, "comment.add", json!({ "body": "No suggestion", "name": "Ann" }))["id"].clone();
    assert!(s.run("comment.accept", &json!({ "id": plain })).is_err());
    assert!(s.run("comment.reject", &json!({ "id": plain })).is_err());
    // A suggestion that says what the text already says is refused ("Alpha", after the new
    // thread's start marker).
    select(&mut s, 0, 1, 6);
    assert!(s.run("comment.add", &json!({ "body": "x", "name": "Ann", "suggest": { "text": "Alpha" } })).is_err());
}

#[test]
fn a_commenter_suggests_but_only_an_editor_accepts_or_rejects() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    b.set_comment_only(true);
    b.host_comment_identity = Some(("user:bob".into(), "Bob".into()));
    select(&mut b, 0, 0, 5);
    let thread = run(&mut b, "comment.add", json!({ "body": "Shorter?", "suggest": { "text": "A" } }))["id"].clone();
    for command in ["comment.accept", "comment.reject"] {
        let error = b.run(command, &json!({ "id": thread })).err().unwrap_or_else(|| panic!("{command} ran"));
        assert!(error.to_string().contains("commenting only"), "{error}");
    }
    sync(&mut a, &mut b);
    // The editor accepts Bob's suggestion: Bob's tracked change.
    let id = thread_saying(&mut a, "Shorter?");
    assert_eq!(threads(&mut a)[0]["comments"][0]["suggest"], json!({ "text": "A", "quote": "Alpha" }), "the suggestion travels with the comment");
    run(&mut a, "comment.accept", json!({ "id": id }));
    assert!(a.doc.revisions.iter().all(|r| r.author == "Bob"));
    // An agent suggests under its own name.
    let agent = kition_doc_engine::Origin::agent("agent:helper");
    select(&mut a, 1, 0, 4);
    a.execute_as("comment.add", &json!({ "body": "Rename", "author": "agent:helper", "name": "Helper", "suggest": { "text": "Gamma" } }), &agent)
        .unwrap_or_else(|e| panic!("{e}"));
    let helper = thread_saying(&mut a, "Rename");
    run(&mut a, "comment.accept", json!({ "id": helper }));
    assert!(a.doc.revisions.iter().any(|r| r.author == "Helper"));
}

#[test]
fn a_step_the_editor_runs_for_the_person_carries_their_name_and_another_agent_its_own() {
    let mut s = new_session();
    s.host_comment_identity = Some(("user:ann".into(), "Ann".into()));
    s.set_comment_name("Ann Lee");
    select(&mut s, 0, 0, 5);
    // An `ai/run` step names no agent: its comment takes the name of the person it runs for.
    let run_step = kition_doc_engine::Origin::agent("person:ann").with_label(kition_doc_engine::kdm_model::kition_kit::comments::RUN_LABEL);
    let thread = s.execute_as("comment.add", &json!({ "body": "From the page" }), &run_step).unwrap_or_else(|e| panic!("{e}"))["id"].clone();
    // Any other agent keeps its own name.
    let other = kition_doc_engine::Origin::agent("person:ann").with_label("claude-code-x3k9");
    s.execute_as("comment.reply", &json!({ "id": thread, "body": "From an agent" }), &other).unwrap_or_else(|e| panic!("{e}"));
    let found = threads(&mut s);
    let who: Vec<(Value, Value)> = found[0]["comments"].as_array().into_iter().flatten().map(|c| (c["author"].clone(), c["name"].clone())).collect();
    assert_eq!(who, [(json!("agent:ann"), json!("Ann Lee")), (json!("agent:ann"), json!("claude-code-x3k9"))]);
}
