//! What Reject All gives back after Enter in headings while changes are tracked: the headings as
//! they were, each with its own level and formatting (`regressions/issue-reject-all-heading-levels`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_doc::{CharProps, Document, StoryRef};
use kition_doc_engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn caret(s: &mut Session, block: usize) {
    run(s, "caret.set", json!({ "pos": { "block": block, "off": 0 } }));
}

/// A document of paragraphs in `styles`, each with its text, whose paragraphs keep their ids, as a
/// kit's session has it.
fn session(paragraphs: &[(&str, &str)]) -> Session {
    let text: Vec<&str> = paragraphs.iter().map(|(_, text)| *text).collect();
    let mut s = Session::new(Document::from_text(&text.join("\n")));
    s.doc.ensure_para_ids();
    s.stable_ids = true;
    for (block, (style, _)) in paragraphs.iter().enumerate() {
        caret(&mut s, block);
        run(&mut s, "paragraph.style", json!({ "style": style }));
    }
    s
}

fn styles(s: &Session) -> Vec<String> {
    s.doc.body.iter().map(|b| b.as_para().unwrap().props.style.clone().unwrap_or_default()).collect()
}

/// Enter in one of several empty headings, then Enter over all of them: the paragraphs that stay
/// stand a place further on than before the second Enter, and none of them took a formatting change.
#[test]
fn empty_headings_keep_their_levels() {
    let headings = [("Heading1", ""), ("Heading2", ""), ("Heading3", "")];
    for block in 0..headings.len() {
        let mut s = session(&headings);
        run(&mut s, "change.track", json!({ "value": true }));
        caret(&mut s, block);
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "edit.selectAll", json!({}));
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!(styles(&s), ["Heading1", "Heading2", "Heading3"], "Enter in heading {block} first");
    }
}

/// With formatting changes not tracked, Enter after a heading is one change, the new paragraph;
/// rejecting it gives an empty heading its style back too.
#[test]
fn enter_after_a_heading_is_no_formatting_change_when_those_are_not_tracked() {
    for text in ["", "Title"] {
        let mut s = session(&[("Heading1", text)]);
        run(&mut s, "change.track", json!({ "value": true }));
        run(&mut s, "change.options", json!({ "trackFormatting": false }));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "text.newParagraph", json!({}));
        assert_eq!(styles(&s), ["Heading1", "Normal"]);
        for block in &s.doc.body {
            let p = block.as_para().unwrap();
            assert!(p.props.fmt_change.is_none() && p.mark.fmt_change.is_none(), "{text:?}: a formatting change was tracked");
        }
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!(styles(&s), ["Heading1"], "{text:?}");
    }
}

/// The size and colour set on a heading that has no text yet are the paragraph mark's.
#[test]
fn an_empty_heading_keeps_its_own_formatting() {
    let mark = |s: &Session| s.doc.para(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap().mark.formatting();
    for typed in ["", "x"] {
        let mut s = session(&[("Heading1", "")]);
        run(&mut s, "format.fontSize", json!({ "fontSize": 31 }));
        run(&mut s, "format.color", json!({ "color": { "rgb": "#C00000" } }));
        let before = mark(&s);
        assert_ne!(before, CharProps::default(), "the heading has formatting of its own");
        run(&mut s, "change.track", json!({ "value": true }));
        run(&mut s, "text.newParagraph", json!({}));
        if !typed.is_empty() {
            run(&mut s, "text.insert", json!({ "text": typed }));
        }
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!((styles(&s), mark(&s)), (vec!["Heading1".to_owned()], before), "typed {typed:?}");
    }
}

/// An empty heading that Enter made two of stays the heading when that Enter alone is rejected,
/// with the text typed after it still a change.
#[test]
fn rejecting_one_enter_in_an_empty_heading_leaves_the_heading() {
    let mut s = session(&[("Heading1", "")]);
    run(&mut s, "change.track", json!({ "value": true }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "x" }));
    caret(&mut s, 0);
    run(&mut s, "change.reject", json!({}));
    assert_eq!((styles(&s), s.doc.plain_text(StoryRef::Body)), (vec!["Heading1".to_owned()], "x".to_owned()));
}

/// A paragraph put in before a heading, Normal as a file has it, goes without the heading: that
/// keeps its level and its id.
#[test]
fn a_heading_keeps_its_level_when_the_paragraph_put_in_before_it_is_rejected() {
    for typed in ["", "New"] {
        let mut s = session(&[("Normal", "Body"), ("Heading1", "Title")]);
        run(&mut s, "change.track", json!({ "value": true }));
        caret(&mut s, 1);
        if !typed.is_empty() {
            run(&mut s, "text.insert", json!({ "text": typed }));
        }
        run(&mut s, "text.newParagraph", json!({}));
        s.doc.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(1)).unwrap().props.style = None;
        let id = s.doc.body[2].as_para().unwrap().props.para_id;
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!(styles(&s), ["Normal", "Heading1"], "typed {typed:?}");
        assert_eq!(s.doc.body[1].as_para().unwrap().props.para_id, id, "typed {typed:?}");
    }
}

/// A break made with changes not tracked is no change, also where a tracked one is: that stays with
/// the text before it.
#[test]
fn an_untracked_break_leaves_a_tracked_one_where_it_is() {
    let mut s = session(&[("Normal", "XX12YY")]);
    run(&mut s, "change.track", json!({ "value": true }));
    run(&mut s, "caret.set", json!({ "pos": { "block": 0, "off": 4 } }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "change.track", json!({ "value": false }));
    run(&mut s, "edit.replace", json!({ "text": "XX", "replacement": "A\rB", "all": true }));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A\nB12\nYY");
    run(&mut s, "change.rejectAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A\nB12YY");
}

/// A paragraph that `file.compare` finds only in one of the two documents came or went whole, at the
/// end of the document too: accepted, the comparison is the revised text, and rejected the original.
#[test]
fn a_compared_paragraph_comes_and_goes_whole() {
    let texts = ["One\nTwo\nThree", "One\nThree", "One\nTwo", "Two\nThree", "One\nTwo\n\nThree\nFour"];
    for original in texts {
        for revised in texts {
            for (command, want) in [("change.acceptAll", revised), ("change.rejectAll", original)] {
                let mut s = Session::new(Document::from_text(original));
                run(&mut s, "file.compare", json!({ "text": revised }));
                run(&mut s, command, json!({}));
                assert_eq!(s.doc.plain_text(StoryRef::Body), want, "{original:?} and {revised:?}, {command}");
            }
        }
    }
}
