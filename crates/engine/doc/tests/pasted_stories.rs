//! A pasted passage owns the stories and objects it shows.
use std::collections::BTreeSet;

use kition_doc_doc::drawing::{DrawingKind, rect};
use kition_doc_doc::para::NoteKind;
use kition_doc_doc::{CharProps, Comment, Document, InlineObject, Paragraph, PartKind, Path, Pos, StoryRef, Wrapper, para_block};

fn object(p: &mut Paragraph, o: InlineObject) {
    p.insert_object(p.len(), o, &CharProps::default()).unwrap();
}

fn text_box(id: u32) -> InlineObject {
    let mut o = InlineObject::new_shape(DrawingKind::TextBox, rect(), 60.0, 36.0);
    if let InlineObject::Shape { story, .. } = &mut o {
        *story = Some(id);
    }
    o
}

#[test]
fn a_group_in_a_deep_cell_keeps_its_box_after_paste() {
    use kition_doc_doc::para::GroupChild;
    use kition_doc_doc::{Block, Table};
    use std::sync::Arc;

    let mut src = Document::new();
    let media = src.add_media(vec![1, 2], "png");
    let id = src.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Deep", CharProps::default()))]);
    src.insert_object(&src.end_of(StoryRef::Part(id)), InlineObject::new_image(&media, 4.0, 4.0), &CharProps::default()).unwrap();
    let mut p = Paragraph::new();
    let group = |obj, uid| InlineObject::Group {
        w: 60.0,
        h: 36.0,
        float: Default::default(),
        ch_w: 60.0,
        ch_h: 36.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj }],
        uid,
    };
    object(&mut p, group(group(text_box(id), 2), 1));
    let mut b = para_block(p);
    for _ in 0..18 {
        let mut table = Table::new(1, 1, 100.0);
        table.rows[0].cells[0].blocks = vec![b];
        b = Arc::new(Block::Table(table));
    }
    src.body = vec![b];
    let mut d = Document::new();
    assert_eq!(d.add_media(vec![3, 4], "png"), media);
    let header = d.add_part(PartKind::Header, vec![]);
    assert_eq!(header, id);
    d.insert_fragment(&Pos::body(0, 0), &src.body_fragment()).unwrap();
    d.prune_text_boxes();
    let stories = d.counted_stories();
    let [StoryRef::Body, StoryRef::Part(copy)] = stories[..] else { panic!("{stories:?}") };
    assert_ne!(copy, header);
    assert_eq!(para(&d, copy).plain_text(), "Deep");
    let InlineObject::Image { media: key, .. } = &para(&d, copy).objects[0] else { panic!() };
    assert_eq!(d.media[key].as_slice(), [1, 2]);
    assert_eq!(d.media[&media].as_slice(), [3, 4]);
}

fn para(d: &Document, id: u32) -> &Paragraph {
    d.para(StoryRef::Part(id), &Path::top(0)).unwrap()
}

#[test]
fn pasting_twice_copies_the_note_its_comment_and_the_box_in_the_reply() {
    let mut d = Document::new();
    let note = d.add_part(PartKind::Endnote, vec![]);
    let mark = InlineObject::NoteRef { kind: NoteKind::Endnote, id: note, custom: "*".into() };
    let mut p = Paragraph::new();
    object(&mut p, mark.clone());
    object(&mut p, InlineObject::CommentStart { id: 0 });
    p.insert_text(p.len(), "Note", &CharProps::default()).unwrap();
    object(&mut p, InlineObject::CommentEnd { id: 0 });
    d.set_story(StoryRef::Part(note), vec![para_block(p)]).unwrap();
    let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Question", CharProps::default()))]);
    d.comments.insert(0, Comment { part, ..Default::default() });
    let inner = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Answer", CharProps::default()))]);
    let mut reply = Paragraph::new();
    object(&mut reply, text_box(inner));
    let part = d.add_part(PartKind::Comment, vec![para_block(reply)]);
    d.comments.insert(1, Comment { part, parent: Some(0), ..Default::default() });
    let mut outer = Paragraph::new();
    object(&mut outer, mark);
    let outer = d.add_part(PartKind::TextBox, vec![para_block(outer)]);
    let end = d.insert_object(&Pos::body(0, 0), text_box(outer), &CharProps::default()).unwrap();
    let f = d.copy_range(&Pos::body(0, 0), &end);
    d.insert_text(&d.end_of(StoryRef::Part(inner)), " later", &CharProps::default()).unwrap();
    d.insert_fragment(&end, &f).unwrap();
    d.insert_fragment(&end, &f).unwrap();

    let mut seen = BTreeSet::new();
    let boxes = &d.para_at(&end).unwrap().objects;
    assert_eq!(boxes.len(), 3);
    for (i, o) in boxes.iter().enumerate() {
        let story = o.text_box().unwrap();
        let [InlineObject::NoteRef { id, custom, .. }] = &para(&d, story).objects[..] else { panic!() };
        assert_eq!(custom, "*");
        assert_eq!(d.parts[id].kind, PartKind::Endnote);
        let p = para(&d, *id);
        assert_eq!(p.plain_text(), "Note");
        let [own, InlineObject::CommentStart { id: a }, InlineObject::CommentEnd { id: b }] = &p.objects[..] else { panic!() };
        assert_eq!(own, &para(&d, story).objects[0]);
        assert_eq!(a, b);
        let root = &d.comments[a];
        assert_eq!(para(&d, root.part).plain_text(), "Question");
        let reply = d.comments.values().find(|c| c.parent == Some(*a)).unwrap();
        let answer = para(&d, reply.part).objects[0].text_box().unwrap();
        assert_eq!(para(&d, answer).plain_text(), if i == 0 { "Answer later" } else { "Answer" });
        for part in [story, *id, root.part, reply.part, answer] {
            assert!(seen.insert(part), "shared part {part}");
        }
    }
    assert_eq!(d.comments.len(), 6);
}

#[test]
fn pasting_before_the_original_keeps_its_picture_control_and_bookmark_distinct() {
    let mut d = Document::new();
    let mut p = Paragraph::new();
    object(&mut p, InlineObject::BookmarkStart { name: "Place".into() });
    let control = Wrapper::kept(8, r#"<w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr></w:sdt>"#);
    let props = CharProps { link: Some("#Place".into()), sdt: vec![control], ..Default::default() };
    p.insert_text(p.len(), "here", &props).unwrap();
    object(&mut p, InlineObject::BookmarkEnd { name: "Place".into() });
    object(&mut p, InlineObject::FieldStart { instr: "REF Place \\h".into(), locked: false });
    object(&mut p, InlineObject::FieldEnd);
    let mut pic = InlineObject::new_image("pic.png", 10.0, 10.0);
    pic.set_tool_uid(7);
    object(&mut p, pic);
    d.body = vec![para_block(p)];
    let f = d.body_fragment();
    d.insert_fragment(&Pos::body(0, 0), &f).unwrap();
    d.assign_object_ids();
    let p = d.para_at(&Pos::body(0, 0)).unwrap();
    let [InlineObject::BookmarkStart { name }, InlineObject::BookmarkEnd { name: end }, InlineObject::FieldStart { instr, .. }, _, pic, ..] =
        &p.objects[..]
    else {
        panic!()
    };
    assert_eq!(name, end);
    assert_ne!(name, "Place");
    assert_eq!(instr, &format!("REF {name} \\h"));
    assert_ne!(pic.tool_uid(), Some(7));
    assert_eq!(p.objects.last().unwrap().tool_uid(), Some(7));
    let controls: Vec<_> = p.runs.iter().filter(|r| !r.props.sdt.is_empty()).map(|r| &r.props).collect();
    assert_eq!(controls.len(), 2);
    assert_ne!(controls[0].sdt[0].id, 8);
    assert_ne!(controls[0].sdt[0].xml, props.sdt[0].xml);
    assert_eq!(controls[0].link, Some(format!("#{name}")));
    assert_eq!(controls[1], &props);
}

#[test]
fn two_boxes_showing_one_story_paste_as_independent_boxes() {
    let mut src = Document::new();
    let link = CharProps { link: Some("#Place".into()), ..Default::default() };
    let inner = src.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Inside", link))]);
    let mut p = Paragraph::new();
    object(&mut p, text_box(inner));
    let outer = src.add_part(PartKind::TextBox, vec![para_block(p)]);
    for _ in 0..2 {
        src.insert_object(&Pos::body(0, 0), text_box(outer), &CharProps::default()).unwrap();
    }
    let mut d = Document::new();
    for doc in [&mut src, &mut d] {
        let p = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        object(p, InlineObject::BookmarkStart { name: "Place".into() });
        p.insert_text(p.len(), "Here", &CharProps::default()).unwrap();
        object(p, InlineObject::BookmarkEnd { name: "Place".into() });
    }
    d.insert_fragment(&Pos::body(0, 0), &src.body_fragment()).unwrap();
    let boxes = &d.para_at(&Pos::body(0, 0)).unwrap().objects;
    let (a, b) = (boxes[0].text_box().unwrap(), boxes[1].text_box().unwrap());
    assert_ne!(a, b);
    assert!([a, b].contains(&outer));
    let inside = |id| para(&d, id).objects[0].text_box().unwrap();
    let (left, right) = (inside(a), inside(b));
    assert_ne!(left, right);
    let name = &d.bookmarks()[0].0;
    assert_ne!(name, "Place");
    for id in [left, right] {
        assert_eq!(para(&d, id).props_of_char(0).link, Some(format!("#{name}")));
    }
    d.insert_text(&d.end_of(StoryRef::Part(left)), "!", &CharProps::default()).unwrap();
    assert_eq!(para(&d, left).plain_text(), "Inside!");
    assert_eq!(para(&d, right).plain_text(), "Inside");
}

#[test]
fn a_collision_does_not_take_a_free_id_from_the_same_paste() {
    let mut src = Document::new();
    let mut p = Paragraph::new();
    for id in [7, 8] {
        let mut shape = InlineObject::new_shape(DrawingKind::Shape, rect(), 10.0, 10.0);
        shape.set_tool_uid(id);
        object(&mut p, shape);
    }
    src.body = vec![para_block(p)];
    let mut d = Document::new();
    let mut other = InlineObject::new_shape(DrawingKind::Shape, rect(), 20.0, 20.0);
    other.set_tool_uid(7);
    d.insert_object(&Pos::body(0, 0), other, &CharProps::default()).unwrap();
    d.insert_fragment(&Pos::body(0, 0), &src.body_fragment()).unwrap();
    let objects = &d.para_at(&Pos::body(0, 0)).unwrap().objects;
    assert_eq!(objects[1].tool_uid(), Some(8));
    assert_eq!(objects[2].tool_uid(), Some(7));
    assert!(!matches!(objects[0].tool_uid(), None | Some(0 | 7 | 8)));
}
