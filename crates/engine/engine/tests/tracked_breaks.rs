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
