//! An agent's `edit.replace` replaces the text it names or says why not
//! (`regressions/issue-replace-says-saved`): the one match there is, every one with `all`, within what
//! `on` names; a selection an earlier step left is no limit. A person's button still replaces the
//! match selected and goes on to the next.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Session;
use kition_kdm::Origin;
use serde_json::{Value, json};

fn session(text: &str) -> Session {
    let mut s = Session::new(kition_doc_doc::Document::new());
    s.run("file.setText", &json!({ "text": text })).unwrap();
    s.doc.ensure_para_ids();
    s.run("caret.docStart", &json!({})).unwrap();
    s
}

fn agent(s: &mut Session, params: Value) -> Result<Value, String> {
    s.execute_as("edit.replace", &params, &Origin::agent("agent:test")).map_err(|e| e.to_string())
}

fn text(s: &Session) -> String {
    s.doc.plain_text(kition_doc_doc::StoryRef::Body)
}

fn select(s: &mut Session, block: usize, start: usize, end: usize) {
    s.run("select.range", &json!({ "anchor": { "block": block, "off": start }, "focus": { "block": block, "off": end } })).unwrap();
    s.act_on_named(true);
}

#[test]
fn the_one_match_there_is_is_replaced() {
    let mut s = session("To: XX Office\nBody");
    let r = agent(&mut s, json!({ "text": "XX", "replacement": "Finance" })).unwrap();
    assert_eq!(r["replaced"], 1);
    assert_eq!(text(&s), "To: Finance Office\nBody");
}

#[test]
fn several_matches_or_none_replace_nothing_and_say_where() {
    let mut s = session("one XX two XX\nthree XX");
    let ids: Vec<String> = s.doc.body.iter().map(|b| kition_doc_doc::ids::paragraph(b.as_para().unwrap().props.para_id.unwrap())).collect();
    let refused = agent(&mut s, json!({ "text": "XX", "replacement": "Y" })).unwrap_err();
    assert!(refused.contains("is 3 times in the body"), "{refused}");
    for (id, start, end) in [(&ids[0], 4, 6), (&ids[0], 11, 13), (&ids[1], 6, 8)] {
        assert!(refused.contains(&format!("{{\"para\": \"{id}\", \"start\": {start}, \"end\": {end}}}")), "{refused}");
    }
    assert!(agent(&mut s, json!({ "text": "ZZ", "replacement": "Y" })).unwrap_err().contains("\"ZZ\" is not in the body"));
    assert_eq!(text(&s), "one XX two XX\nthree XX");
    assert_eq!(agent(&mut s, json!({ "text": "XX", "replacement": "Y", "all": true })).unwrap()["replaced"], 3);
    assert_eq!(text(&s), "one Y two Y\nthree Y");
}

#[test]
fn a_replace_stays_in_what_on_names() {
    let mut s = session("one XX\ntwo XX\nthree XX");
    select(&mut s, 1, 0, 6);
    agent(&mut s, json!({ "text": "XX", "replacement": "Y" })).unwrap();
    assert_eq!(text(&s), "one XX\ntwo Y\nthree XX");
    select(&mut s, 2, 0, 8);
    assert_eq!(agent(&mut s, json!({ "text": "XX", "replacement": "Y", "all": true })).unwrap()["replaced"], 1);
    assert_eq!(text(&s), "one XX\ntwo Y\nthree Y");
    select(&mut s, 0, 0, 3);
    assert!(agent(&mut s, json!({ "text": "XX", "replacement": "Y" })).unwrap_err().contains("is not in what `on` names"));
    // Selected by an earlier step and not named by this one: no limit.
    s.act_on_named(false);
    agent(&mut s, json!({ "text": "XX", "replacement": "Y" })).unwrap();
    assert_eq!(text(&s), "one Y\ntwo Y\nthree Y");
}

#[test]
fn the_new_text_has_the_format_of_the_old_and_a_break_makes_a_paragraph() {
    let mut s = session("To: XX Office\nBody");
    s.run("select.range", &json!({ "anchor": { "block": 0, "off": 4 }, "focus": { "block": 0, "off": 6 } })).unwrap();
    s.run("format.set", &json!({ "props": { "bold": true, "fontSize": 22 } })).unwrap();
    agent(&mut s, json!({ "text": "XX", "replacement": "Fi\rnance" })).unwrap();
    assert_eq!(text(&s), "To: Fi\nnance Office\nBody");
    let second = s.doc.body[1].as_para().unwrap();
    assert_eq!((second.props_of_char(0).bold, second.props_of_char(0).size), (Some(true), Some(22.0)));
    assert_ne!(second.props_of_char(6).bold, Some(true));
}

#[test]
fn replace_all_keeps_paragraph_and_line_breaks() {
    let original = "Start XX and XX end\nLeave me";
    for separator in ["\r", "\u{2029}"] {
        let mut s = session(original);
        let replacement = format!("A{separator}B");
        let result = agent(&mut s, json!({"text": "XX", "replacement": replacement, "all": true})).unwrap();
        assert_eq!(result["replaced"], 2);
        assert_eq!(s.doc.body.len(), 4);
        let expected = "Start A\nB and A\nB end\nLeave me";
        assert_eq!(text(&s), expected);
        let saved = kition_doc_docx::write(&s.doc).unwrap();
        let reopened = Session::new(kition_doc_docx::read(&saved).unwrap());
        assert_eq!(reopened.doc.body.len(), 4);
        assert_eq!(text(&reopened), expected);
    }

    let mut s = session(original);
    let result = s.run("edit.replace", &json!({"text": "XX", "replacement": "A\u{b}B", "all": true})).unwrap();
    assert_eq!(result["replaced"], 2);
    assert_eq!(s.doc.body.len(), 2);
    assert_eq!(s.doc.body[0].as_para().unwrap().text, "Start A\nB and A\nB end");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), original);
}

#[test]
fn a_person_s_replace_still_goes_from_match_to_match() {
    let mut s = session("cat dog cat");
    let first = s.run("edit.replace", &json!({ "text": "cat", "replacement": "fox" })).unwrap();
    assert_eq!((&first["replaced"], &first["current"]), (&json!(0), &json!(1)));
    let second = s.run("edit.replace", &json!({ "text": "cat", "replacement": "fox" })).unwrap();
    assert_eq!((&second["replaced"], &second["current"]), (&json!(1), &json!(1)));
    assert_eq!(text(&s), "fox dog cat");
}

/// `regressions/issue-replaced-text-format`: a paragraph given new words by its id keeps the runs
/// whose words stay, and the new words look as the ones they replace, not as the end of the
/// paragraph (a note's mark, a small remark).
#[test]
fn new_words_look_as_the_words_they_replace() {
    let mut s = session("Contact: Ann Lee 1\nBody");
    let styled = |s: &mut Session, start: usize, end: usize, props: Value| {
        select(s, 0, start, end);
        s.run("format.set", &json!({ "props": props })).unwrap();
    };
    styled(&mut s, 0, 9, json!({ "bold": true }));
    styled(&mut s, 9, 16, json!({ "fontSize": 16 }));
    styled(&mut s, 16, 18, json!({ "fontSize": 6 }));
    let write = |s: &mut Session, text: &str| {
        let end = s.doc.body[0].as_para().unwrap().scalar_len();
        select(s, 0, 0, end);
        s.execute_as("text.insert", &json!({ "text": text }), &Origin::agent("agent:test")).unwrap();
        s.doc.body[0].as_para().unwrap().runs.iter().map(|r| (r.len, r.props.bold, r.props.size)).collect::<Vec<_>>()
    };
    assert_eq!(write(&mut s, "Contact: Bo Ray"), [(9, Some(true), None), (6, None, Some(16.0))]);
    assert_eq!(text(&s), "Contact: Bo Ray\nBody");
    // Nothing of the old words: the look of the first of them.
    assert_eq!(write(&mut s, "Phone 12"), [(8, Some(true), None)]);
    assert_eq!(text(&s), "Phone 12\nBody");
}

/// `regressions/issue-replaced-text-format`: in a paragraph with a drop cap only the first letter
/// is the large one; the words after it look as the words they replace.
#[test]
fn new_words_under_a_drop_cap_keep_its_letter_large() {
    let looks = |s: &Session| s.doc.body[0].as_para().unwrap().runs.iter().map(|r| (r.len, r.props.size)).collect::<Vec<_>>();
    let capped = || {
        let mut s = session("Once upon a time\nBody");
        select(&mut s, 0, 0, 16);
        s.run("format.set", &json!({ "props": { "fontSize": 11 } })).unwrap();
        s.run("dropCap.set", &json!({ "lines": 3 })).unwrap();
        select(&mut s, 0, 0, 1);
        s.run("format.set", &json!({ "props": { "fontSize": 40 } })).unwrap();
        s.act_on_named(false);
        s
    };
    let mut s = capped();
    select(&mut s, 0, 0, 16);
    s.execute_as("text.insert", &json!({ "text": "In the north" }), &Origin::agent("agent:test")).unwrap();
    assert_eq!(text(&s), "In the north\nBody");
    assert_eq!(looks(&s), [(1, Some(40.0)), (11, Some(11.0))]);
    let mut s = capped();
    agent(&mut s, json!({ "text": "Once upon", "replacement": "At" })).unwrap();
    assert_eq!(text(&s), "At a time\nBody");
    assert_eq!(looks(&s), [(1, Some(40.0)), (8, Some(11.0))]);
    // Words after the letter are no letter.
    agent(&mut s, json!({ "text": "a time", "replacement": "noon" })).unwrap();
    assert_eq!(looks(&s), [(1, Some(40.0)), (6, Some(11.0))]);
}
