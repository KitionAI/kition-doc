//! A cut or drag keeps the identity of the passage and its stories.

use kition_doc_engine::doc::drawing::{DrawingKind, rect};
use kition_doc_engine::doc::graphic::Connection;
use kition_doc_engine::doc::para::NoteKind;
use kition_doc_engine::doc::{CharProps, Comment, Document, InlineObject, Paragraph, PartKind, Pos, StoryRef, Wrapper, para_block};
use kition_doc_engine::{Selection, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn object(p: &mut Paragraph, o: InlineObject) {
    p.insert_object(p.len(), o, &CharProps::default()).unwrap();
}

fn move_to(s: &mut Session, block: usize, off: usize, cut: bool) {
    if cut {
        run(s, "edit.cut", json!({}));
        s.sel = Selection::caret(Pos::body(block, off));
        run(s, "edit.paste", json!({}));
    } else {
        run(s, "text.move", json!({"to": {"block": block, "off": off}}));
    }
}

#[test]
fn a_connector_still_finds_the_shape_after_a_cut_or_drag() {
    for cut in [false, true] {
        let mut d = Document::from_text("a\nb\nc");
        for id in [7, 9] {
            let mut o = InlineObject::new_shape(DrawingKind::Shape, rect(), 40.0, 20.0);
            o.set_tool_uid(id);
            if id == 9
                && let InlineObject::Shape { connection, .. } = &mut o
            {
                *connection = Some(Connection { start: Some((7, 1)), end: None });
            }
            d.insert_object(&Pos::body(usize::from(id == 9), 0), o, &CharProps::default()).unwrap();
        }
        let mut s = Session::new(d);
        s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 3) };
        move_to(&mut s, 2, 1, cut);
        assert_eq!(s.doc.find_shape(7), Some(Pos::body(2, 1)));
        let connector = s.doc.para_at(&Pos::body(1, 0)).unwrap().object_at(0).unwrap();
        assert!(matches!(connector, InlineObject::Shape { connection: Some(Connection { start: Some((7, 1)), .. }), .. }));
        run(&mut s, "edit.undo", json!({}));
        if cut {
            run(&mut s, "edit.undo", json!({}));
        }
        assert_eq!(s.doc.find_shape(7), Some(Pos::body(0, 0)));
    }
}

fn control(number: i32) -> Wrapper {
    Wrapper::kept(42, format!(r#"<w:sdt><w:sdtPr><w:id w:val="{number}"/></w:sdtPr></w:sdt>"#))
}

#[test]
fn a_forward_drag_keeps_the_bookmark_and_control() {
    let mut d = Document::new();
    let mut p = Paragraph::new();
    object(&mut p, InlineObject::BookmarkStart { name: "Place".into() });
    p.insert_text(p.len(), "x", &CharProps { sdt: vec![control(7)], ..Default::default() }).unwrap();
    object(&mut p, InlineObject::BookmarkEnd { name: "Place".into() });
    let end = p.len();
    p.insert_text(end, "link", &CharProps { link: Some("#Place".into()), ..Default::default() }).unwrap();
    object(&mut p, InlineObject::Field { instr: "REF Place".into(), result: "x".into(), locked: false, code_runs: vec![], code_fields: vec![] });
    d.body = vec![para_block(p)];
    let mut s = Session::new(d);
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, end) };
    move_to(&mut s, 0, 8, false);
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.props_of_char(0).link.as_deref(), Some("#Place"));
    assert!(matches!(&p.objects[0], InlineObject::Field { instr, .. } if instr == "REF Place"));
    assert_eq!(p.objects[1].bookmark(), Some("Place"));
    assert_eq!(p.objects[2].bookmark(), Some("Place"));
    assert_eq!(p.props_of_char(p.len() - 4).sdt, [control(7)]);
}

#[test]
fn cutting_all_the_words_keeps_signed_control_numbers() {
    for number in [-8, 0, 7] {
        let mut d = Document::from_text("word\nend");
        let (a, b) = (Pos::body(0, 0), Pos::body(0, 4));
        d.format_range(&a, &b, &|c| c.sdt.push(control(number))).unwrap();
        let mut s = Session::new(d);
        s.sel = Selection { anchor: a, focus: b };
        move_to(&mut s, 1, 3, true);
        assert!(s.doc.para_at(&Pos::body(0, 0)).unwrap().mark.sdt.is_empty());
        assert_eq!(s.doc.para_at(&Pos::body(1, 3)).unwrap().props_of_char(3).sdt, [control(number)]);
        run(&mut s, "edit.paste", json!({}));
        let copy = &s.doc.para_at(&Pos::body(1, 7)).unwrap().props_of_char(7).sdt[0];
        assert_ne!(copy.id, 42);
        assert_ne!(copy.xml, control(number).xml);
    }
}

fn thread(d: &mut Document) {
    for (id, parent, text) in [(4, None, "Question"), (5, Some(4), "Reply")] {
        let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text(text, CharProps::default()))]);
        d.comments.insert(id, Comment { part, parent, author: "Ann".into(), durable_id: format!("{id:08X}"), ..Default::default() });
    }
}

fn commented_word(p: &mut Paragraph) {
    object(p, InlineObject::CommentStart { id: 4 });
    p.insert_text(p.len(), "word", &CharProps::default()).unwrap();
    object(p, InlineObject::CommentEnd { id: 4 });
}

#[test]
fn a_moved_footnote_keeps_one_thread_and_its_reply() {
    for (cut, tracked) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut d = Document::from_text("a\nb");
        d.settings.track_changes = tracked;
        let note = d.add_part(PartKind::Footnote, vec![]);
        let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id: note, custom: String::new() };
        let mut p = Paragraph::new();
        object(&mut p, mark.clone());
        commented_word(&mut p);
        d.set_story(StoryRef::Part(note), vec![para_block(p)]).unwrap();
        thread(&mut d);
        let end = d.insert_object(&Pos::body(0, 1), mark.clone(), &CharProps::default()).unwrap();
        let mut s = Session::new(d);
        let before = s.doc.comments.clone();
        s.sel = Selection { anchor: Pos::body(0, 1), focus: end };
        move_to(&mut s, 1, 1, cut);
        assert_eq!(s.doc.comments, before);
        let pasted = s.doc.para_at(&Pos::body(1, 1)).unwrap().object_at(1).unwrap();
        let InlineObject::NoteRef { id, .. } = pasted else { panic!() };
        if tracked {
            assert_ne!(*id, note);
            let old = s.doc.para_at(&s.doc.start_of(StoryRef::Part(note))).unwrap();
            assert_eq!(old.plain_text(), "word");
            assert_eq!(old.objects, [mark]);
        } else {
            assert_eq!(pasted, &mark);
        }
        let p = s.doc.para_at(&s.doc.start_of(StoryRef::Part(*id))).unwrap();
        assert_eq!(p.objects, [pasted.clone(), InlineObject::CommentStart { id: 4 }, InlineObject::CommentEnd { id: 4 }]);
        let saved = kition_doc_docx::write(&s.doc).unwrap();
        assert_eq!(kition_doc_docx::read(&saved).unwrap().comments.len(), 2);
        if cut {
            run(&mut s, "edit.paste", json!({}));
            assert_eq!(s.doc.comments.len(), 4);
        }
    }
}

#[test]
fn dragging_a_thread_past_a_partial_bookmark_keeps_its_identity() {
    for forward in [false, true] {
        let mut d = Document::new();
        thread(&mut d);
        let mut p = Paragraph::with_text("a", CharProps::default());
        commented_word(&mut p);
        object(&mut p, InlineObject::BookmarkStart { name: "Other".into() });
        let end = p.len();
        p.insert_text(end, "b", &CharProps::default()).unwrap();
        object(&mut p, InlineObject::BookmarkEnd { name: "Other".into() });
        p.insert_text(p.len(), "c", &CharProps::default()).unwrap();
        d.body = vec![para_block(p)];
        let mut s = Session::new(d);
        let before = s.doc.comments.clone();
        s.sel = Selection { anchor: Pos::body(0, 1), focus: Pos::body(0, end) };
        move_to(&mut s, 0, if forward { 9 } else { 0 }, false);
        assert_eq!(s.doc.comments, before);
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert_eq!(p.plain_text(), if forward { "abcword" } else { "wordabc" });
        assert_eq!(p.objects.iter().filter(|o| o.is_comment_marker()).count(), 2);
        assert_eq!(p.objects.iter().filter(|o| o.bookmark() == Some("Other")).count(), 2);
        let listed = s.run("comment.list", &json!({})).unwrap();
        assert_eq!(listed[0]["anchor"]["quote"], "word");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.comments, before);
        assert_eq!(s.doc.plain_text(StoryRef::Body), "awordbc");
    }
}
