//! Replace All changes the whole document, wherever the caret is.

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

/// Where the caret stays.
#[test]
fn from_a_footer_the_whole_document_too() {
    let (mut s, footer, note) = report();
    s.sel = kition_doc_engine::Selection::caret(Pos::new(footer, Path::top(0), 0));
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!(answer["replaced"], json!(4), "{answer}");
    assert_eq!((s.doc.plain_text(footer).as_str(), s.doc.plain_text(note).as_str()), ("Report 2026", "Since 2026"));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "In 2026 and 2026.\nLast");
    assert_eq!((s.sel.focus.story, s.status.as_str()), (footer, "All done. We made 4 replacements."));
}

/// The header or footer of a first page or of the even pages is one only while the option for it is
/// on: off, no page has it and nobody sees what was replaced there. A section without one of its own
/// has that of the section before it.
#[test]
fn a_header_no_page_has_stays_as_it_is() {
    for (first, even) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut s, ..) = report();
        let text = |t: &str| vec![para_block(kition_doc_engine::doc::Paragraph::with_text(t, Default::default()))];
        let [on_first, on_even] = [PartKind::Header, PartKind::Footer].map(|kind| s.doc.add_part(kind, text("Kept 2025")));
        let mut section = s.doc.last_section.clone();
        (section.headers.first, section.footers.even, section.title_page) = (Some(on_first), Some(on_even), false);
        s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(section));
        s.doc.last_section.title_page = first;
        s.doc.settings.even_odd_headers = even;
        s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 2));
        let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
        assert_eq!(answer["replaced"], json!(4 + usize::from(first) + usize::from(even)), "{first} {even}: {answer}");
        for (part, on) in [(on_first, first), (on_even, even)] {
            assert_eq!(s.doc.plain_text(StoryRef::Part(part)), if on { "Kept 2026" } else { "Kept 2025" }, "{first} {even}");
        }
    }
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

/// The caret stays where it was when its story has no match, whatever the new text is: what is typed
/// next goes there, and not into the footer.
#[test]
fn the_caret_stays_in_its_story_without_a_match_there() {
    for tracking in [false, true] {
        for with in ["Annual", "A\rB"] {
            let (mut s, footer, _) = report();
            run(&mut s, "change.track", json!({ "value": tracking }));
            // After "La", which the start of the comment (three bytes) is before.
            let caret = kition_doc_engine::Selection::caret(Pos::body(1, 5));
            s.sel = caret.clone();
            let answer = run(&mut s, "edit.replace", json!({ "text": "Report", "replacement": with, "all": true }));
            assert_eq!((&answer["replaced"], &s.sel), (&json!(1), &caret), "tracking {tracking}, {with:?}");
            let replaced = s.doc.plain_text(footer);
            run(&mut s, "text.insert", json!({ "text": "!" }));
            assert_eq!((s.doc.plain_text(footer), s.doc.plain_text(StoryRef::Body)), (replaced, "In 2025 and 2025.\nLa!st".to_owned()));
        }
    }
}

/// The new text looks as the text it replaces, whatever a person chose at the caret for what is
/// typed next.
#[test]
fn the_new_text_does_not_take_the_formatting_chosen_at_the_caret() {
    for (tracking, all) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut s = Session::new(Document::from_text("One XX  two"));
        run(&mut s, "change.track", json!({ "value": tracking }));
        s.sel = kition_doc_engine::Selection::caret(Pos::body(0, 7));
        run(&mut s, "format.set", json!({ "props": { "bold": true } }));
        if !all {
            s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 4), focus: Pos::body(0, 6) };
        }
        let answer = run(&mut s, "edit.replace", json!({ "text": "XX", "replacement": "A\rB", "all": all }));
        assert_eq!(answer["replaced"], json!(1), "{answer}");
        let bold = s.doc.body.iter().filter_map(|b| b.as_para()).any(|p| p.run_ranges().any(|(_, c)| c.bold == Some(true)));
        assert!(!bold, "tracking {tracking}, all {all}");
    }
}

/// A paragraph separator makes a paragraph in a list too: Enter on an empty item ends the list, and a
/// text is no Enter.
#[test]
fn a_separator_makes_a_paragraph_of_a_list() {
    for all in [false, true] {
        let mut s = Session::new(Document::from_text("XX\nLast"));
        let item = Some(kition_doc_engine::doc::props::NumRef { num: 1, level: 0 });
        s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.numbering = item;
        s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 2) };
        run(&mut s, "edit.replace", json!({ "text": "XX", "replacement": "\rB", "all": all }));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "\nB\nLast", "all {all}");
        for block in 0..2 {
            assert_eq!(s.doc.para(StoryRef::Body, &Path::top(block)).unwrap().props.numbering, item, "all {all}, paragraph {block}");
        }
    }
}

/// With the caret in a comment, that comment alone.
#[test]
fn in_a_comment_that_comment_alone() {
    let (mut s, footer, _) = report();
    let comment = s.doc.parts.iter().find(|(_, part)| part.kind == PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)).unwrap();
    s.sel = kition_doc_engine::Selection::caret(Pos::new(comment, Path::top(0), 0));
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!(answer["replaced"], json!(1), "{answer}");
    assert_eq!((s.doc.plain_text(comment).as_str(), s.doc.plain_text(footer).as_str()), ("Why 2026?", "Report 2025"));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "In 2025 and 2025.\nLast");
}

/// Locked content in it stays there too.
#[test]
fn not_in_locked_content_of_a_comment() {
    let (mut s, ..) = report();
    let comment = s.doc.parts.iter().find(|(_, part)| part.kind == PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)).unwrap();
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 0), focus: Pos::body(1, 4) };
    run(&mut s, "form.addField", json!({ "kind": "richText", "name": "all" }));
    run(&mut s, "form.setProps", json!({ "field": "all", "readOnly": true }));
    let control = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().wrap.clone();
    assert!(!control.is_empty());
    s.doc.para_mut(comment, &Path::top(0)).unwrap().wrap = control;
    s.sel = kition_doc_engine::Selection::caret(Pos::new(comment, Path::top(0), 0));
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(0), &json!(1)), "{answer}");
    assert_eq!(s.doc.plain_text(comment), "Why 2025?");
}

/// What is in a content control whose content is locked stays, and that is said.
#[test]
fn not_in_a_control_whose_content_is_locked() {
    for tracking in [false, true] {
        let (mut s, footer, _) = report();
        s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 3), focus: Pos::body(0, 7) };
        run(&mut s, "form.addField", json!({ "kind": "text", "name": "year" }));
        run(&mut s, "form.setProps", json!({ "field": "year", "readOnly": true }));
        run(&mut s, "change.track", json!({ "value": tracking }));
        s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 2));
        let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
        assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(3), &json!(1)), "{answer}");
        assert_eq!(s.status, "All done. We made 3 replacements. 1 more are in content that is locked, and stay as they are.");
        // A match that is in it in part.
        let answer = run(&mut s, "edit.replace", json!({ "text": "In 2025", "replacement": "By then", "all": true }));
        assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(0), &json!(1)), "{answer}");
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "In 2025 and 2026.\nLast", "tracking {tracking}");
        assert_eq!(s.doc.plain_text(footer), "Report 2026");
    }
}

/// More matches than are found at once are not left in silence.
#[test]
fn what_is_left_is_counted() {
    let mut s = Session::new(Document::from_text(&vec!["a".repeat(100); 1001].join("\n")));
    let answer = run(&mut s, "edit.replace", json!({ "text": "a", "replacement": "b", "all": true }));
    assert_eq!((&answer["replaced"], &answer["remaining"], &answer["count"]), (&json!(100_000), &json!(100), &json!(100)));
    assert_eq!(s.status, "All done. We made 100000 replacements. There are 100 more: replace all again.");
    let answer = run(&mut s, "edit.replace", json!({ "text": "a", "replacement": "b", "all": true }));
    assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(100), &Value::Null));
}

/// The limit is one on what is replaced at once, not on what is looked at: matches in locked content or
/// outside of what the step names take none of it, and each is counted once.
#[test]
fn a_match_after_very_many_others_is_replaced() {
    let mut s = Session::new(Document::from_text(&[vec!["a".repeat(100); 1001].join("\n"), "a last".into()].join("\n")));
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 0), focus: Pos::body(1000, 100) };
    run(&mut s, "form.addField", json!({ "kind": "richText", "name": "old" }));
    run(&mut s, "form.setProps", json!({ "field": "old", "readOnly": true }));
    let params = json!({ "text": "a", "replacement": "b", "all": true });
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(1001, 0), focus: Pos::body(1001, 6) };
    let agent = kition_kdm::Origin::agent("agent:test");
    let mut named = Session::new(s.doc.clone());
    named.sel = s.sel.clone();
    named.act_on_named(true);
    let answer = named.execute_as("edit.replace", &params, &agent).unwrap();
    assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(2), &Value::Null), "{answer}");
    let answer = run(&mut s, "edit.replace", params);
    assert_eq!((&answer["replaced"], &answer["remaining"]), (&json!(2), &json!(100_100)), "{answer}");
    for s in [&s, &named] {
        assert_eq!(s.doc.para(StoryRef::Body, &Path::top(1001)).unwrap().text, "b lbst");
        assert_eq!(s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().text, "a".repeat(100));
    }
}

/// From a footer that has no match the caret stays where it is, and so does the formatting chosen for
/// what is typed there: no match gets it.
#[test]
fn a_footer_without_a_match_keeps_the_caret_and_its_formatting() {
    let (mut s, footer, _) = report();
    s.doc.para_mut(footer, &Path::top(0)).unwrap().delete(6, 11).unwrap();
    let caret = kition_doc_engine::Selection::caret(Pos::new(footer, Path::top(0), 6));
    s.sel = caret.clone();
    run(&mut s, "change.track", json!({ "value": true }));
    run(&mut s, "format.bold", json!({}));
    let chosen = s.pending.clone();
    assert!(chosen.is_some());
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!(answer["replaced"], json!(3), "{answer}");
    assert_eq!((&s.sel, &s.pending), (&caret, &chosen));
    let bold = |s: &Session, story| s.doc.para(story, &Path::top(0)).unwrap().runs.iter().any(|run| run.props.bold == Some(true));
    assert!(!bold(&s, StoryRef::Body));
}

/// A line break in what goes in makes a paragraph in every story, from the last match to the first, and
/// from a footer without a match the caret stays where it is.
#[test]
fn a_break_makes_a_paragraph_in_every_story() {
    let (mut s, footer, note) = report();
    s.doc.para_mut(footer, &Path::top(0)).unwrap().delete(6, 11).unwrap();
    let caret = kition_doc_engine::Selection::caret(Pos::new(footer, Path::top(0), 6));
    s.sel = caret.clone();
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "A\rB", "all": true }));
    assert_eq!(answer["replaced"], json!(3), "{answer}");
    let texts = [(StoryRef::Body, "In A\nB and A\nB.\nLast"), (footer, "Report"), (note, "Since A\nB")];
    for (story, want) in texts {
        assert_eq!(s.doc.plain_text(story), want);
        // Paragraphs, and not one with a line break in it: that reads the same.
        let paragraphs = s.doc.story(story).unwrap().iter().filter_map(|b| b.as_para()).map(|p| p.text.replace('\u{FFFC}', "")).collect::<Vec<_>>();
        assert_eq!(paragraphs, want.split('\n').collect::<Vec<_>>());
    }
    assert_eq!(s.sel, caret);
    // They are in the file too.
    let folder = std::env::temp_dir().join(format!("kition-doc-replace-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("replaced.docx");
    std::fs::write(&path, kition_doc_engine::io::save_bytes("replaced.docx", &s.doc).unwrap()).unwrap();
    let saved = kition_doc_engine::io::open_path(&path).unwrap();
    let part = |kind| saved.parts.iter().find(|(_, part)| part.kind == kind).map(|(id, _)| StoryRef::Part(*id)).unwrap();
    for (story, (_, want)) in [StoryRef::Body, part(PartKind::Footer), part(PartKind::Footnote)].into_iter().zip(texts) {
        // A note's text comes after its mark and a space.
        let of = saved.story(story).unwrap().iter().filter_map(|b| b.as_para());
        let paragraphs = of.map(|p| p.text.replace('\u{FFFC}', "").trim().to_string()).collect::<Vec<_>>();
        assert_eq!(paragraphs, want.split('\n').collect::<Vec<_>>());
    }
    std::fs::remove_dir_all(&folder).unwrap();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "In 2025 and 2025.\nLast", "one step");
}

#[test]
fn replace_all_skips_comment_boxes_and_deleted_note_marks() {
    use kition_doc_engine::doc::{CharProps, Revision, RevisionKind, drawing};
    let (mut s, _, note) = report();
    let comment = s.doc.comments.values().next().unwrap().part;
    let box_id = s.doc.add_part(PartKind::TextBox, Document::from_text("Box 2025").body);
    let mut shape = InlineObject::new_shape(drawing::DrawingKind::TextBox, drawing::rect(), 50.0, 20.0);
    if let InlineObject::Shape { story, .. } = &mut shape {
        *story = Some(box_id);
    }
    s.doc.para_mut(StoryRef::Part(comment), &Path::top(0)).unwrap().insert_object(0, shape, &CharProps::default()).unwrap();
    s.doc.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ada".into(), date: String::new() });
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    let off = p.object_offsets().into_iter().find(|&at| matches!(p.object_at(at), Some(InlineObject::NoteRef { .. }))).unwrap();
    p.format(off, off + '\u{fffc}'.len_utf8(), &|c| c.del = Some(0)).unwrap();
    s.sel = kition_doc_engine::Selection::caret(Pos::body(0, 0));
    let answer = run(&mut s, "edit.replace", json!({ "text": "2025", "replacement": "2026", "all": true }));
    assert_eq!(answer["replaced"], 3);
    assert_eq!(s.doc.plain_text(note), "Since 2025");
    assert_eq!(s.doc.plain_text(StoryRef::Part(box_id)), "Box 2025");
    assert!(s.doc.shown_stories().contains(&note));
}
