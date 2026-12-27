//! Whose a comment is, by who runs the command (KitCommon CM-C12, CM-C2a): an agent beside the
//! person of the page, a person of another origin, a commenter; and what stays of a thread whose
//! text, or whose first comment, is deleted (case `doc.review.comments/agent`).

use kition_doc_engine::doc::Document;
use kition_doc_engine::{Origin, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn run_as(s: &mut Session, origin: &Origin, id: &str, params: Value) -> Value {
    s.execute_as(id, &params, origin).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn threads(s: &mut Session) -> Vec<Value> {
    run(s, "comment.list", json!({})).as_array().cloned().unwrap_or_default()
}

fn comments(thread: &Value) -> Vec<Value> {
    thread["comments"].as_array().cloned().unwrap_or_default()
}

fn bodies(thread: &Value) -> Vec<String> {
    comments(thread).iter().map(|c| c["body"].as_str().unwrap_or("").to_owned()).collect()
}

/// "Alpha beta gamma." with the person's thread on "beta", which Ann answers and then Bo; its id.
fn commented() -> (Session, Value) {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
    run(&mut s, "edit.find", json!({ "text": "beta" }));
    let thread = run(&mut s, "comment.add", json!({ "body": "Why beta?" }))["id"].clone();
    for (author, name, body) in [("user:ann", "Ann", "Because."), ("user:bo", "Bo", "I agree.")] {
        run(&mut s, "comment.reply", json!({ "id": thread, "body": body, "author": author, "name": name }));
    }
    (s, thread)
}

#[test]
fn an_agent_that_deletes_a_threads_text_leaves_the_thread_with_the_words_it_was_on() {
    let agent = Origin::agent("agent:helper");
    let (mut s, thread) = commented();
    run_as(&mut s, &agent, "comment.goto", json!({ "id": thread }));
    run_as(&mut s, &agent, "text.delete", json!({}));
    let left = threads(&mut s);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["id"], thread);
    assert_eq!(bodies(&left[0]), ["Why beta?", "Because.", "I agree."]);
    assert_eq!(left[0]["orphaned"], json!(true), "{}", left[0]);
    assert_eq!(left[0]["anchor"]["quote"], json!("beta"), "{}", left[0]);
    // It is answered, and can be given a place again.
    run_as(&mut s, &agent, "comment.reply", json!({ "id": thread, "body": "The word is gone." }));
    run(&mut s, "edit.find", json!({ "text": "gamma" }));
    let anchor = run(&mut s, "comment.anchor", json!({}));
    run(&mut s, "comment.move", json!({ "id": thread, "anchor": anchor }));
    let placed = threads(&mut s);
    assert_eq!(placed[0]["anchor"]["quote"], json!("gamma"));
    assert_ne!(placed[0]["orphaned"], json!(true));
}

#[test]
fn a_thread_whose_first_comment_is_deleted_stays_with_its_answers() {
    let (mut s, thread) = commented();
    run(&mut s, "comment.resolve", json!({ "id": thread }));
    let before = threads(&mut s)[0].clone();
    let first = comments(&before)[0]["id"].clone();
    run(&mut s, "comment.delete", json!({ "id": thread, "comment": first }));
    let after = threads(&mut s);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["id"], thread, "the same thread");
    assert_eq!(comments(&after[0]), comments(&before)[1..], "the answers as they were");
    assert_eq!(after[0]["resolved"], json!(true));
    assert_eq!(after[0]["anchor"]["quote"], json!("beta"));
    // Written and read, it is one thread still, and its last comment takes it along.
    let bytes = kition_doc_docx::write(&s.doc).unwrap_or_else(|e| panic!("{e}"));
    let mut again = Session::new(kition_doc_docx::read(&bytes).unwrap_or_else(|e| panic!("{e}")));
    let read = threads(&mut again);
    assert_eq!(read.iter().map(bodies).collect::<Vec<_>>(), [["Because.", "I agree."]]);
    assert_eq!(read[0]["anchor"]["quote"], json!("beta"));
    for comment in comments(&after[0]) {
        run(&mut s, "comment.delete", json!({ "id": thread, "comment": comment["id"] }));
    }
    assert!(threads(&mut s).is_empty());
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(bodies(&threads(&mut s)[0]), ["I agree."]);
}

#[test]
fn an_agent_edits_its_own_comments_alone() {
    let agent = Origin::agent("agent:helper");
    let (mut s, thread) = commented();
    let own = run_as(&mut s, &agent, "comment.reply", json!({ "id": thread, "body": "Mine" }))["comment"].clone();
    run_as(&mut s, &agent, "comment.edit", json!({ "id": thread, "comment": own, "body": "Mine, edited" }));
    let theirs = comments(&threads(&mut s)[0])[1]["id"].clone();
    let error = s.execute_as("comment.edit", &json!({ "id": thread, "comment": theirs, "body": "x" }), &agent).unwrap_err().to_string();
    assert!(error.contains("only its author") && error.contains("comment.reply"), "{error}");
    // Another agent's is not its own either, nor the person's for whom it works.
    let other = Origin::agent("agent:other");
    assert!(s.execute_as("comment.edit", &json!({ "id": thread, "comment": own, "body": "x" }), &other).is_err());
    assert!(s.execute_as("comment.edit", &json!({ "id": thread, "body": "x" }), &agent).is_err());
    assert_eq!(bodies(&threads(&mut s)[0]), ["Why beta?", "Because.", "I agree.", "Mine, edited"]);
}

#[test]
fn one_who_may_only_comment_moves_a_thread_only_when_all_of_it_is_theirs() {
    let agent = Origin::agent("agent:helper");
    let (mut s, thread) = commented();
    run(&mut s, "edit.find", json!({ "text": "Alpha" }));
    let anchor = run(&mut s, "comment.anchor", json!({}));
    s.set_comment_only(true);
    let error = s.execute_as("comment.move", &json!({ "id": thread, "anchor": anchor }), &agent).unwrap_err().to_string();
    assert!(error.contains("only its author"), "{error}");
    assert!(s.run("comment.move", &json!({ "id": thread, "anchor": anchor })).is_err(), "Ann and Bo wrote in it too");
    let own = run_as(&mut s, &agent, "comment.add", json!({ "body": "Mine", "anchor": anchor }))["id"].clone();
    run(&mut s, "edit.find", json!({ "text": "gamma" }));
    let elsewhere = run(&mut s, "comment.anchor", json!({}));
    run_as(&mut s, &agent, "comment.move", json!({ "id": own, "anchor": elsewhere }));
    let quotes: Vec<Value> = threads(&mut s).iter().map(|t| t["anchor"]["quote"].clone()).collect();
    assert_eq!(quotes, [json!("beta"), json!("gamma")]);
}

#[test]
fn a_person_of_another_origin_writes_as_themselves() {
    let mut s = Session::new(Document::new());
    s.host_comment_identity = Some(("person:ann".into(), "Ann".into()));
    run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
    run(&mut s, "edit.find", json!({ "text": "beta" }));
    let thread = run(&mut s, "comment.add", json!({ "body": "Ann's" }))["id"].clone();
    let bo = Origin::person("person:bo");
    run_as(&mut s, &bo, "comment.reply", json!({ "id": thread, "body": "Bo's", "author": "person:ann", "name": "Ann" }));
    let authors: Vec<Value> = comments(&threads(&mut s)[0]).iter().map(|c| c["author"].clone()).collect();
    assert_eq!(authors, [json!("person:ann"), json!("person:bo")]);
    assert!(s.execute_as("comment.edit", &json!({ "id": thread, "body": "x" }), &bo).is_err(), "Ann's words are Ann's");
}
