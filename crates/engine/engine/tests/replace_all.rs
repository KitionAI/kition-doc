//! Replace All from the text changes the whole document; from a header, footer or note, that one.

use kition_doc_engine::Session;
use kition_doc_engine::doc::para::NoteKind;
use kition_doc_engine::doc::{Document, InlineObject, PartKind, Path, Pos, StoryRef, para_block};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A text, a footer, a footnote and a comment that say 2025, and the footer and the footnote.
fn report() -> (Session, StoryRef, StoryRef) {
    let mut d = Document::from_text("In 2025 and 2025.\nLast");
    let text = |t: &str| vec![para_block(kition_doc_engine::doc::Paragraph::with_text(t, Default::default()))];
    let footer = d.add_part(PartKind::Footer, text("Report 2025"));
    d.last_section.footers.default = Some(footer);
    let note = d.add_part(PartKind::Footnote, text("Since 2025"));
    let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id: note, custom: String::new() };
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_object(4, mark, &Default::default()).unwrap();
    let mut s = Session::new(d);
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(1, 0), focus: Pos::body(1, 4) };
    run(&mut s, "comment.add", json!({ "body": "Why 2025?", "name": "Ada" }));
    (s, StoryRef::Part(footer), StoryRef::Part(note))
}

#[test]
fn from_the_text_every_story_but_the_comments() {
    for tracking in [false, true] {
        let (mut s, footer, note) = report();
        run(&mut s, "change.track", json!({ "value": tracking }));
        s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 2));
        let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
        assert_eq!((&answer["replaced"], &answer["count"]), (&json!(4), &json!(0)), "{answer}");
        assert_eq!(s.sel.focus.story, StoryRef::Body, "the caret stays in its story");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.plain_text(footer), "Report 2025", "one step");
        run(&mut s, "edit.redo", json!({}));
        run(&mut s, "change.acceptAll", json!({}));
        for (story, want) in [(StoryRef::Body, "In 2026 and 2026.\nLast"), (footer, "Report 2026"), (note, "Since 2026")] {
            assert_eq!(s.doc.plain_text(story), want, "tracking {tracking}");
        }
        assert!(run(&mut s, "comment.list", json!({})).to_string().contains("Why 2025?"), "what a person said stays");
    }
}

/// What the document does not show any more (the footer of a section that went, a deleted text box,
/// a note without its mark) is neither changed nor counted: nobody can see what was replaced there.
#[test]
fn not_in_what_nothing_shows() {
    for tracking in [false, true] {
        let (mut s, ..) = report();
        let text = |t: &str| vec![para_block(kition_doc_engine::doc::Paragraph::with_text(t, Default::default()))];
        let gone = [PartKind::Header, PartKind::Footer, PartKind::TextBox, PartKind::Footnote, PartKind::Endnote]
            .map(|kind| StoryRef::Part(s.doc.add_part(kind, text("Old 2025"))));
        run(&mut s, "change.track", json!({ "value": tracking }));
        s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 2));
        let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
        assert_eq!(answer["replaced"], json!(4), "tracking {tracking}: {answer}");
        for story in gone {
            assert!(!s.doc.plain_text(story).contains("2026"), "tracking {tracking}: {:?}", s.doc.plain_text(story));
        }
    }
}

/// The person is told the rest was not searched.
#[test]
fn from_a_footer_that_footer() {
    let (mut s, footer, note) = report();
    s.sel = kition_doc_engine::Selection::caret(Pos::new(footer, Path::top(0), 0));
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!(answer["replaced"], json!(1), "{answer}");
    assert_eq!((s.doc.plain_text(footer).as_str(), s.doc.plain_text(note).as_str()), ("Report 2026", "Since 2025"));
    assert!(s.status.contains("the rest of the document was not searched"), "{}", s.status);
}

/// An agent's too, which has no match selected and gives no place.
#[test]
fn an_agent_s_replaces_in_every_story_without_a_place() {
    let (mut s, footer, note) = report();
    s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 2));
    let params = json!({ "text": "2025", "replacement": "2026", "all": true });
    let answer = s.execute_as("edit.replace", &params, &kition_kdm::Origin::agent("agent:test")).unwrap();
    assert_eq!(answer["replaced"], json!(4), "{answer}");
    assert_eq!((s.doc.plain_text(footer).as_str(), s.doc.plain_text(note).as_str()), ("Report 2026", "Since 2026"));
}
