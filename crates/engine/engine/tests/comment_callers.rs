//! Whose a comment is, by who runs the command (KitCommon CM-C12, CM-C2a): an agent beside the
//! person of the page, a person of another origin, a commenter; and what stays of a thread whose
//! text, or whose first comment, is deleted (case `doc.review.comments/agent`).

use kition_doc_engine::doc::{Document, Path, Pos, StoryRef};
use kition_doc_engine::{Origin, Selection, Session};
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
fn an_agents_byline_comes_from_its_caller_also_in_a_docx() {
    let (mut s, thread) = commented();
    run(&mut s, "file.setAuthor", json!({ "name": "Ann" }));
    let agent = Origin::agent("person:helper");
    let labelled = agent.clone().with_label("Proofreader");
    run_as(&mut s, &agent, "comment.reply", json!({ "id": thread, "body": "One" }));
    run_as(&mut s, &labelled, "comment.reply", json!({ "id": thread, "body": "Two", "name": "Ann", "author": "user:ann" }));
    run_as(&mut s, &agent, "comment.reply", json!({ "id": thread, "body": "Three", "name": "Ann" }));
    let listed = comments(&threads(&mut s)[0]);
    let bytes = kition_doc_docx::write(&s.doc).unwrap();
    let mut reopened = Session::new(kition_doc_docx::read(&bytes).unwrap());
    let saved = comments(&threads(&mut reopened)[0]);
    for (at, name) in [(3, "agent:helper"), (4, "Proofreader"), (5, "agent:helper")] {
        assert_eq!(listed[at]["author"], "agent:helper");
        // An agent that says no name is listed by its id alone; a Word file has only names.
        let own = Some(name).filter(|name| *name != "agent:helper");
        assert_eq!(listed[at].get("name").and_then(Value::as_str), own);
        assert_eq!(saved[at]["name"], name);
    }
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

/// Selects the words of the comment that says `body`, from `from` to `to`.
fn select_in(s: &mut Session, body: &str, from: usize, to: usize) {
    let part = s.doc.comments.values().map(|c| c.part).find(|part| s.doc.plain_text(StoryRef::Part(*part)) == body).unwrap();
    let at = |off| Pos { story: StoryRef::Part(part), path: Path::top(0), off };
    s.sel = Selection { anchor: at(from), focus: at(to) };
}

#[test]
fn only_the_author_changes_an_equation_in_a_comment() {
    let (mut s, _) = commented();
    let ann = Origin::person("user:ann");
    select_in(&mut s, "Because.", 0, 8);
    run_as(&mut s, &ann, "equation.insert", json!({ "linear": "x=1", "edit": false }));
    select_in(&mut s, "x=1", 0, kition_doc_engine::doc::para::OBJ.len_utf8());
    let set = json!({ "linear": "x=9" });
    let error = s.execute_as("equation.set", &set, &Origin::person("user:bo")).unwrap_err().to_string();
    assert!(error.contains("only") && error.contains("its author"), "{error}");
    assert_eq!(bodies(&threads(&mut s)[0])[1], "x=1");
    run_as(&mut s, &ann, "equation.set", set);
    assert_eq!(bodies(&threads(&mut s)[0])[1], "x=9");
}

/// The words of a comment are its author's by every command: an agent, a person of another origin and
/// the person the host signed in type in, delete from, replace in and repeat in their own alone. Its
/// formatting is no words, and the person whose document it is, with nobody signed in, edits every one.
#[test]
fn a_command_on_text_changes_nobody_elses_comment() {
    let agent = Origin::agent("agent:helper");
    let bo = Origin::person("user:bo");
    let dee = Origin::person("person:dee");
    let edits = [("text.insert", json!({ "text": "No" })), ("text.delete", json!({})), ("text.backspace", json!({})), ("edit.repeat", json!({}))];
    for (who, signed_in) in [(&agent, false), (&agent, true), (&bo, false), (&bo, true), (&dee, true)] {
        let (mut s, thread) = commented();
        if signed_in {
            s.host_comment_identity = Some(("person:dee".into(), "Dee".into()));
        }
        run(&mut s, "edit.find", json!({ "text": "Alpha" }));
        // What `edit.repeat` repeats below.
        run_as(&mut s, who, "text.insert", json!({ "text": "Alpha" }));
        for (command, params) in &edits {
            select_in(&mut s, "Because.", 0, 7);
            let error = s.execute_as(command, params, who).unwrap_err().to_string();
            assert!(error.contains("only") && error.contains("its author"), "{command}: {error}");
            assert_eq!(bodies(&threads(&mut s)[0]), ["Why beta?", "Because.", "I agree."], "{command} by {who:?}");
        }
        select_in(&mut s, "Because.", 0, 7);
        run_as(&mut s, who, "format.bold", json!({}));
        // Each types in a comment of its own.
        run_as(&mut s, who, "comment.reply", json!({ "id": thread, "body": "Mine" }));
        select_in(&mut s, "Mine", 4, 4);
        run_as(&mut s, who, "text.insert", json!({ "text": " too" }));
        assert_eq!(bodies(&threads(&mut s)[0]), ["Why beta?", "Because.", "I agree.", "Mine too"], "{who:?}");
    }
    let (mut s, _) = commented();
    select_in(&mut s, "Because.", 0, 7);
    run(&mut s, "text.insert", json!({ "text": "Since" }));
    assert_eq!(bodies(&threads(&mut s)[0]), ["Why beta?", "Since.", "I agree."]);
}

/// A comment is not repeated: whoever asks for it would write what somebody else said, under that name.
#[test]
fn a_comment_is_not_what_repeat_repeats() {
    let agent = Origin::agent("agent:helper");
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
    run(&mut s, "edit.find", json!({ "text": "beta" }));
    let thread = run(&mut s, "comment.add", json!({ "body": "Why beta?", "author": "user:ann", "name": "Ann" }))["id"].clone();
    run(&mut s, "comment.reply", json!({ "id": thread, "body": "Because.", "author": "user:bo", "name": "Bo" }));
    let end = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().text.len();
    s.sel = Selection::caret(Pos::body(0, end));
    run_as(&mut s, &agent, "edit.repeat", json!({}));
    assert_eq!(threads(&mut s).iter().map(bodies).collect::<Vec<_>>(), [["Why beta?", "Because."]]);
    // It repeats what was done before the comments.
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha beta gamma.Alpha beta gamma.");
}

/// Only the session's own person writes as the one the host signed in, or as whom a call names: an
/// agent is the agent, and the host's own call is the host's.
#[test]
fn nobody_writes_under_the_name_of_the_person_signed_in() {
    let agent = Origin::agent("agent:helper");
    let host = Origin::system("host");
    for identity in [None, Some(("person:ann".to_owned(), "Ann".to_owned()))] {
        let mut s = Session::new(Document::new());
        s.host_comment_identity = identity;
        run(&mut s, "text.insert", json!({ "text": "Alpha beta gamma." }));
        run(&mut s, "edit.find", json!({ "text": "beta" }));
        let anchor = run(&mut s, "comment.anchor", json!({}));
        for origin in [&agent, &host] {
            let named = json!({ "body": "Look", "anchor": anchor, "author": "person:ann", "name": "Ann" });
            let unnamed = json!({ "body": "Look", "anchor": anchor });
            for params in [unnamed, named] {
                let id = run_as(&mut s, origin, "comment.add", params.clone())["id"].clone();
                let thread = threads(&mut s).into_iter().find(|thread| thread["id"] == id).unwrap();
                let who = if origin.kind == agent.kind { "agent:helper" } else { origin.principal.as_str() };
                assert_eq!(comments(&thread)[0]["author"], json!(who), "{params}");
            }
        }
    }
}
