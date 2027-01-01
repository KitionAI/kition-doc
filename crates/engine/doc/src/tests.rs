use super::*;

#[test]
fn new_document_is_valid() {
    let d = Document::new();
    assert_eq!(d.body.len(), 1);
    assert_eq!(d.para_paths(StoryRef::Body).len(), 1);
    assert_eq!(d.plain_text(StoryRef::Body), "");
    assert_eq!(d.sections().len(), 1);
}

#[test]
fn word_count() {
    let d = Document::from_text("Hello, world!\nThis is — a test 42.\n\n");
    assert_eq!(d.word_count(), 8);
    let words = |text: &str| Document::from_text(text).word_count();
    assert_eq!(words(" -- "), 1);
    // Each Chinese or Japanese character counts as a word, and so does its punctuation.
    assert_eq!(words("我们的会议在周二。"), 9);
    assert_eq!(words("Kition是一个 word processor，好用"), 4 + 2 + 3);
    assert_eq!(words("ひらがなとカタカナ"), 9);
}

/// Symbols that Chinese and Latin text share are a word each where the file marks their run as East
/// Asian (`w:hint`), one word together where it does not; a word goes on from one run to the next,
/// and past a bookmark's end.
#[test]
fn word_count_follows_the_east_asian_mark_of_a_run() {
    let marked = CharProps { font_hint: Some("eastAsia".into()), ..CharProps::default() };
    let count = |paragraph: Paragraph| {
        let mut d = Document::new();
        d.body = vec![para_block(paragraph)];
        d.word_count()
    };
    assert_eq!(count(Paragraph::with_text("×××", CharProps::default())), 1);
    assert_eq!(count(Paragraph::with_text("×××", marked.clone())), 3);
    assert_eq!(count(Paragraph::with_text("Lease α1", marked.clone())), 2, "letters and digits stay words");
    let mut parts = Paragraph::with_text("Hello", CharProps::default());
    parts.insert_text(5, "……", &marked).unwrap();
    parts.insert_text(2, "l", &CharProps { bold: Some(true), ..CharProps::default() }).unwrap();
    assert_eq!(count(parts.clone()), 1 + 2);
    parts.insert_object(3, InlineObject::BookmarkStart { name: "here".into() }, &CharProps::default()).unwrap();
    assert_eq!(count(parts), 1 + 2);
}

/// The words of a copied part are counted as the document's; each cell of a table ends its word.
#[test]
fn word_count_of_a_selection_counts_as_the_document() {
    let d = Document::from_text("你好，世界。\nHello, world!");
    assert_eq!(d.word_count(), 8);
    assert_eq!(d.copy_range(&Pos::body(0, 0), &Pos::body(0, "你好，".len())).word_count(), 3);
    assert_eq!(d.copy_range(&Pos::body(0, 0), &Pos::body(1, "Hello, world!".len())).word_count(), 8);
}

/// A watermark's box spans the text area, whatever its text: turned, its corners are on the area's
/// sides; level, it is as wide as the area and never higher.
#[test]
fn a_watermark_spans_the_text_area() {
    let area = SectionProps::default();
    let (w, h) = (area.text_width(), area.text_height());
    for (text, ratio) in [("DRAFT", 0.6), ("CONFIDENTIAL", 0.25), ("\u{673a}\u{5bc6}", 0.5), ("No", 1.0), ("", 1.0)] {
        let turned = Watermark { text: text.into(), ..Default::default() }.frame(w, h);
        assert!((turned.1 / turned.0 - ratio).abs() < 0.001, "{text}: {turned:?}");
        assert!(((turned.0 + turned.1) / std::f32::consts::SQRT_2 - w).abs() < 0.01, "{text}: {turned:?}");
        let level = Watermark { text: text.into(), diagonal: false, ..Default::default() };
        assert_eq!(level.frame(w, h), (w, w * ratio), "{text}");
        // On a wide page with little height, the height is what fits.
        let low = level.frame(w, 100.0);
        assert!((low.1 - 100.0).abs() < 0.01 && low.0 < w, "{text}: {low:?}");
    }
    assert_eq!((Watermark::default().opacity(), Watermark { semitransparent: false, ..Default::default() }.opacity()), (0.5, 1.0));
}

#[test]
fn sections_and_section_mut() {
    let mut d = Document::from_text("a\nb\nc");
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.section = Some(Box::new(SectionProps { landscape: true, ..Default::default() }));
    }
    let s = d.sections();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].0, 0);
    assert_eq!(d.section_index_of(0), 0);
    assert_eq!(d.section_index_of(2), 1);
    d.section_mut(0).margin_left = 10.0;
    d.section_mut(2).margin_left = 20.0;
    assert_eq!(d.sections()[0].1.margin_left, 10.0);
    assert_eq!(d.last_section.margin_left, 20.0);
}

#[test]
fn parts_and_media() {
    let mut d = Document::new();
    let id = d.add_part(PartKind::Header, Vec::new());
    assert_eq!(d.story(StoryRef::Part(id)).map(|b| b.len()), Some(1));
    let k1 = d.add_media(vec![1, 2, 3], "png");
    let k2 = d.add_media(vec![1, 2, 3], "png");
    let k3 = d.add_media(vec![4], "png");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
}

/// Two pictures whose bytes are not here are two: one copied stays itself, in the document and in
/// another, which knows what it is named by.
#[test]
fn a_picture_that_is_not_here_is_copied_as_itself() {
    let named = |hash: &str| serde_json::json!({ "asset": format!("kition-asset:{hash}"), "mime": "image/png" });
    let with = |keys: &[(&str, &str)]| {
        let mut d = Document::from_text("Two: ");
        for (key, hash) in keys {
            d.media.insert((*key).into(), Arc::default());
            d.not_here.media.insert((*key).into(), named(hash));
            let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
            let end = p.len();
            p.insert_object(end, InlineObject::new_image(key, 10.0, 10.0), &CharProps::default()).unwrap();
        }
        d
    };
    let shown = |d: &Document| {
        let p = d.para(StoryRef::Body, &Path::top(0)).unwrap();
        let mut hashes = Vec::new();
        for o in &p.objects {
            o.pictures(&mut |key| hashes.push(d.picture_not_here(key).cloned()));
        }
        hashes
    };
    let (a, b) = (Some(named("a")), Some(named("b")));
    let mut d = with(&[("image1.png", "a"), ("image2.png", "b")]);
    let end = d.para(StoryRef::Body, &Path::top(0)).unwrap().len();
    let second = d.copy_range(&Pos::body(0, end - crate::para::OBJ.len_utf8()), &Pos::body(0, end));
    // As after the document was read again: nothing of it is shared with the copy.
    d.media.values_mut().for_each(|bytes| *bytes = Arc::new(Vec::new()));
    d.insert_fragment(&Pos::body(0, end), &second).unwrap();
    assert_eq!(shown(&d), [a.clone(), b.clone(), b.clone()]);
    assert_eq!(d.media.len(), 2);

    let mut other = with(&[("image1.png", "a")]);
    let end = other.para(StoryRef::Body, &Path::top(0)).unwrap().len();
    other.insert_fragment(&Pos::body(0, end), &second).unwrap();
    assert_eq!(shown(&other), [a.clone(), b]);
    // Real bytes are no picture that is not here, and the other way round.
    let empty = other.add_media(Vec::new(), "png");
    assert_eq!(other.picture_not_here(&empty), None);
    assert_eq!(other.media.len(), 3);
    other.media.insert("image1.png".into(), Arc::new(vec![1]));
    assert_eq!(other.picture_not_here("image1.png"), None);
}

#[test]
fn clone_is_shallow() {
    let d = Document::from_text("a\nb");
    let mut e = d.clone();
    assert!(Arc::ptr_eq(&d.body[0], &e.body[0]));
    e.insert_text(&Pos::body(1, 0), "x", &CharProps::default()).unwrap();
    assert!(Arc::ptr_eq(&d.body[0], &e.body[0]));
    assert!(!Arc::ptr_eq(&d.body[1], &e.body[1]));
    assert_eq!(d.plain_text(StoryRef::Body), "a\nb");
}

#[test]
fn json_round_trip() {
    let mut d = Document::from_text("Hello\nWorld");
    d.format_range(&Pos::body(0, 0), &Pos::body(0, 5), &|c| c.bold = Some(true)).unwrap();
    let j = serde_json::to_string(&d).unwrap();
    let back: Document = serde_json::from_str(&j).unwrap();
    assert_eq!(back.plain_text(StoryRef::Body), "Hello\nWorld");
    assert_eq!(back.para(StoryRef::Body, &Path::top(0)).unwrap().runs[0].props.bold, Some(true));
}

#[test]
fn ensure_nonempty_repairs() {
    let mut d = Document::new();
    d.body.clear();
    d.body.push(Arc::new(Block::Table(Table::new(1, 1, 100.0))));
    d.ensure_nonempty();
    assert!(matches!(d.body.last().map(|b| &**b), Some(Block::Para(_))));
}

#[test]
fn text_box_anchor_finds_the_owning_shape() {
    let mut d = Document::from_text("Before after");
    let id = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Inside", CharProps::default()))]);
    let shape = |story| InlineObject::Shape {
        kind: crate::drawing::DrawingKind::TextBox,
        w: 144.0,
        h: 72.0,
        float: Default::default(),
        story,
        geometry: crate::drawing::Geom::preset("rect"),
        fill: crate::drawing::Fill::None,
        stroke: crate::drawing::no_line(0.75),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    // A plain shape before it doesn't count.
    d.insert_object(&Pos::body(0, 0), shape(None), &CharProps::default()).unwrap();
    let end = d.insert_object(&Pos::body(0, 10), shape(Some(id)), &CharProps::default()).unwrap();
    assert_eq!(d.text_box_anchor(id), Some(end));
    assert_eq!(d.text_box_anchor(id + 1), None);
}

#[test]
fn word_count_including_notes_counts_used_boxes_and_notes_only() {
    let mut d = Document::from_text("one two");
    let shape = |story| InlineObject::Shape {
        kind: crate::drawing::DrawingKind::TextBox,
        w: 144.0,
        h: 72.0,
        float: Default::default(),
        story: Some(story),
        geometry: crate::drawing::Geom::preset("rect"),
        fill: crate::drawing::Fill::None,
        stroke: crate::drawing::no_line(0.75),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    let para_of = |t: &str| vec![para_block(Paragraph::with_text(t, CharProps::default()))];
    let boxed = d.add_part(PartKind::TextBox, para_of("three four"));
    let nested = d.add_part(PartKind::TextBox, para_of("five"));
    let note = d.add_part(PartKind::Footnote, para_of("six seven"));
    // Not counted: an orphaned box (deleted or cut), a header, a comment.
    d.add_part(PartKind::TextBox, para_of("orphan words here"));
    d.add_part(PartKind::Header, para_of("header words"));
    d.add_part(PartKind::Comment, para_of("comment words"));
    d.insert_object(&Pos::body(0, 3), shape(boxed), &CharProps::default()).unwrap();
    d.insert_object(&Pos { story: StoryRef::Part(boxed), path: Path::top(0), off: 0 }, shape(nested), &CharProps::default()).unwrap();
    d.insert_object(
        &Pos::body(0, 0),
        InlineObject::NoteRef { kind: para::NoteKind::Footnote, id: note, custom: String::new() },
        &CharProps::default(),
    )
    .unwrap();
    // A box pointing at a header doesn't make the header count.
    let hdr = d.parts.iter().find(|(_, p)| p.kind == PartKind::Header).map(|(k, _)| *k).unwrap();
    d.insert_object(&Pos::body(0, 0), shape(hdr), &CharProps::default()).unwrap();
    assert_eq!(d.word_count(), 2);
    assert_eq!(d.word_count_including_notes(), 7);
    assert_eq!(d.counted_stories(), vec![StoryRef::Body, StoryRef::Part(note), StoryRef::Part(boxed), StoryRef::Part(nested)]);
}

#[test]
fn counted_stories_survive_self_nested_boxes() {
    let mut d = Document::from_text("a");
    let id = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("b", CharProps::default()))]);
    let shape = InlineObject::Shape {
        kind: crate::drawing::DrawingKind::TextBox,
        w: 10.0,
        h: 10.0,
        float: Default::default(),
        story: Some(id),
        geometry: crate::drawing::Geom::preset("rect"),
        fill: crate::drawing::Fill::None,
        stroke: crate::drawing::no_line(0.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    d.insert_object(&Pos::body(0, 0), shape.clone(), &CharProps::default()).unwrap();
    d.insert_object(&Pos { story: StoryRef::Part(id), path: Path::top(0), off: 0 }, shape, &CharProps::default()).unwrap();
    assert_eq!(d.word_count_including_notes(), 2);
}

#[test]
fn prune_text_boxes_drops_only_unshown_ones() {
    let shape = |story| InlineObject::Shape {
        kind: crate::drawing::DrawingKind::TextBox,
        w: 50.0,
        h: 20.0,
        float: Default::default(),
        story: Some(story),
        geometry: crate::drawing::Geom::preset("rect"),
        fill: crate::drawing::Fill::None,
        stroke: crate::drawing::no_line(0.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    let para_of = |t: &str| vec![para_block(Paragraph::with_text(t, CharProps::default()))];
    let mut d = Document::from_text("body");
    assert_eq!(d.prune_text_boxes(), 0, "nothing to do without text boxes");
    let shown = d.add_part(PartKind::TextBox, para_of("shown"));
    let nested = d.add_part(PartKind::TextBox, para_of("inside shown"));
    let orphan = d.add_part(PartKind::TextBox, para_of("deleted box"));
    let orphan_child = d.add_part(PartKind::TextBox, para_of("inside the deleted box"));
    let hdr = d.add_part(PartKind::Header, para_of("header"));
    let in_header = d.add_part(PartKind::TextBox, para_of("box in the header"));
    d.insert_object(&Pos::body(0, 0), shape(shown), &CharProps::default()).unwrap();
    let at = |id| Pos { story: StoryRef::Part(id), path: Path::top(0), off: 0 };
    d.insert_object(&at(shown), shape(nested), &CharProps::default()).unwrap();
    d.insert_object(&at(orphan), shape(orphan_child), &CharProps::default()).unwrap();
    d.insert_object(&at(hdr), shape(in_header), &CharProps::default()).unwrap();
    assert_eq!(d.prune_text_boxes(), 2);
    let kept: Vec<u32> = d.parts.keys().copied().collect();
    assert_eq!(kept, vec![shown, nested, hdr, in_header]);
    assert_eq!(d.prune_text_boxes(), 0);
}

#[test]
fn notes_in_text_box_follow_nested_boxes_once() {
    let shape = |story| InlineObject::Shape {
        kind: crate::drawing::DrawingKind::TextBox,
        w: 50.0,
        h: 20.0,
        float: Default::default(),
        story: Some(story),
        geometry: crate::drawing::Geom::preset("rect"),
        fill: crate::drawing::Fill::None,
        stroke: crate::drawing::no_line(0.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    let note = |id| InlineObject::NoteRef { kind: para::NoteKind::Footnote, id, custom: String::new() };
    let mut d = Document::new();
    let outer = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::new())]);
    let inner = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::new())]);
    let (n1, n2) = (d.add_part(PartKind::Footnote, Vec::new()), d.add_part(PartKind::Footnote, Vec::new()));
    let at = |id| Pos { story: StoryRef::Part(id), path: Path::top(0), off: 0 };
    // outer: [note n1][box inner][box outer (itself)]; inner: [note n2]
    d.insert_object(&at(outer), shape(outer), &CharProps::default()).unwrap();
    d.insert_object(&at(outer), shape(inner), &CharProps::default()).unwrap();
    d.insert_object(&at(outer), note(n1), &CharProps::default()).unwrap();
    d.insert_object(&at(inner), note(n2), &CharProps::default()).unwrap();
    assert_eq!(d.notes_in_text_box(outer), vec![n1, n2]);
    assert_eq!(d.notes_in_text_box(inner), vec![n2]);
    assert!(d.notes_in_text_box(n1).is_empty(), "not a text box");
}

fn fs(instr: &str) -> InlineObject {
    InlineObject::FieldStart { instr: instr.into(), locked: false }
}

#[test]
fn field_ranges_pair_across_paragraphs_and_nest() {
    let mut d = Document::from_text("See .\nBib one\nBib two");
    let c = CharProps::default();
    // Citation in paragraph 0: "See ␣[cite](Smith 2020)␣." with a nested field inside.
    let p0 = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p0.insert_object(4, fs("ADDIN ZOTERO_ITEM CSL_CITATION {}"), &c).unwrap();
    let n = p0.insert_text(7, "(Smith 2020)", &c).unwrap();
    p0.insert_object(7 + n, InlineObject::FieldEnd, &c).unwrap();
    p0.insert_object(7, fs("ADDIN inner"), &c).unwrap();
    p0.insert_object(10, InlineObject::FieldEnd, &c).unwrap();
    // Bibliography from paragraph 1 to the end of paragraph 2.
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_object(0, fs("ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY"), &c).unwrap();
    let p2 = d.para_mut(StoryRef::Body, &Path::top(2)).unwrap();
    let end = p2.len();
    p2.insert_object(end, InlineObject::FieldEnd, &c).unwrap();

    let r = d.field_ranges(StoryRef::Body);
    assert_eq!(r.len(), 3);
    assert!(r[0].instr.starts_with("ADDIN ZOTERO_ITEM"));
    assert_eq!((r[0].start.off, r[0].depth), (4, 0));
    assert_eq!((r[1].instr.as_str(), r[1].depth), ("ADDIN inner", 1));
    assert_eq!(r[2].start.path, Path::top(1));
    assert_eq!(r[2].end.path, Path::top(2));
    assert!(!d.has_unbalanced_field_ranges());
    assert_eq!(d.balance_field_ranges(), 0);
    // Markers contribute no text.
    assert_eq!(d.plain_text(StoryRef::Body), "See (Smith 2020).\nBib one\nBib two");
}

#[test]
fn orphan_field_markers_are_removed() {
    let mut d = Document::from_text("ab\ncd");
    let c = CharProps::default();
    let p0 = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p0.insert_object(0, InlineObject::FieldEnd, &c).unwrap();
    // OBJ is three bytes: "␣a[x]b]" → start after "␣a", end after "b".
    p0.insert_object(4, fs("ADDIN x"), &c).unwrap();
    p0.insert_object(8, InlineObject::FieldEnd, &c).unwrap();
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_object(1, fs("ADDIN open"), &c).unwrap();
    assert!(d.has_unbalanced_field_ranges());
    assert_eq!(d.balance_field_ranges(), 2);
    assert!(!d.has_unbalanced_field_ranges());
    let r = d.field_ranges(StoryRef::Body);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].instr, "ADDIN x");
    assert_eq!(d.plain_text(StoryRef::Body), "ab\ncd");
}

/// A cross-reference to a bookmark that ends in a table begins in the text and ends in a cell: both
/// markers stay. Any other field begins and ends in one block list.
#[test]
fn a_cross_reference_may_end_in_a_table() {
    let c = CharProps::default();
    let marked = |instr: &str| {
        let mut d = Document::from_text("See one\nafter");
        d.body.insert(1, Arc::new(Block::Table(Table::new(1, 2, 200.0))));
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(4, fs(instr), &c).unwrap();
        d.para_mut(StoryRef::Body, &Path(vec![1, 0, 1, 0])).unwrap().insert_object(0, InlineObject::FieldEnd, &c).unwrap();
        d
    };
    let mut d = marked(" REF two \\h ");
    assert!(!d.has_unbalanced_field_ranges());
    assert_eq!(d.balance_field_ranges(), 0);
    assert_eq!(d.field_ranges(StoryRef::Body), [], "no range that a selection could take in");
    assert_eq!(marked("HYPERLINK \"https://example.com\"").balance_field_ranges(), 2);
    // Without its end the start is an orphan as every other one.
    d.para_mut(StoryRef::Body, &Path(vec![1, 0, 1, 0])).unwrap().delete(0, 3).unwrap();
    assert_eq!(d.balance_field_ranges(), 1);
}

/// Two cross-references that cross at the edge of a table: the first begins in the text and ends in a
/// cell, the second begins in that cell and ends in the text after it. Each keeps its two markers.
#[test]
fn two_cross_references_may_cross_a_table_s_edge() {
    let c = CharProps::default();
    let mut d = Document::from_text("See one\nafter");
    d.body.insert(1, Arc::new(Block::Table(Table::new(1, 2, 200.0))));
    let cell = Path(vec![1, 0, 1, 0]);
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(4, fs("REF a"), &c).unwrap();
    let p = d.para_mut(StoryRef::Body, &cell).unwrap();
    p.insert_object(0, InlineObject::FieldEnd, &c).unwrap();
    p.insert_object(3, fs("REF b"), &c).unwrap();
    d.para_mut(StoryRef::Body, &Path::top(2)).unwrap().insert_object(0, InlineObject::FieldEnd, &c).unwrap();
    assert_eq!(d.field_ranges(StoryRef::Body), []);
    assert_eq!(d.balance_field_ranges(), 0);
    // A field in the first one's own paragraph is a range of its own.
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.insert_object(7, fs("ADDIN x"), &c).unwrap();
    p.insert_object(11, InlineObject::FieldEnd, &c).unwrap();
    let ranges = d.field_ranges(StoryRef::Body);
    assert_eq!((ranges.len(), ranges[0].instr.as_str(), ranges[0].start.off, ranges[0].end.off), (1, "ADDIN x", 7, 11));
    assert_eq!(d.balance_field_ranges(), 0);
}

/// A field without its end, before or after them, takes nothing from the two: it goes alone. A pair in
/// one block list is one whatever is left in a cell between its ends.
#[test]
fn a_marker_left_alone_takes_none_of_another_field() {
    let c = CharProps::default();
    let cell = Path(vec![1, 0, 1, 0]);
    let end = InlineObject::FieldEnd;
    // Each `(paragraph, marker)` at the end of what is there.
    let with = |markers: &[(&Path, InlineObject)]| {
        let mut d = Document::from_text("See one\nafter");
        d.body.insert(1, Arc::new(Block::Table(Table::new(1, 2, 200.0))));
        for (path, marker) in markers {
            let p = d.para_mut(StoryRef::Body, path).unwrap();
            let at = p.len();
            p.insert_object(at, marker.clone(), &c).unwrap();
        }
        d
    };
    let left = |d: &Document| {
        let of = |path: &Path| d.para(StoryRef::Body, path).unwrap().objects.clone();
        [of(&Path::top(0)), of(&cell), of(&Path::top(2))]
    };
    let (first, last) = (Path::top(0), Path::top(2));
    let two = [(&first, fs("REF a")), (&cell, end.clone()), (&cell, fs("REF b")), (&last, end.clone())];
    for lost in [fs("ADDIN x"), fs("REF x")] {
        let mut d = with(&[&two[..], &[(&last, lost.clone())][..]].concat());
        assert_eq!(d.balance_field_ranges(), 1);
        assert_eq!(left(&d), left(&with(&two)), "after them: {lost:?}");
        let mut d = with(&[&[(&first, lost.clone())][..], &two[..]].concat());
        assert_eq!(d.balance_field_ranges(), 1);
        assert_eq!(left(&d), left(&with(&two)), "before them: {lost:?}");
    }
    let whole = [(&first, fs("REF a")), (&last, end.clone())];
    for lost in [end.clone(), fs("REF x"), fs("ADDIN x")] {
        let mut d = with(&[whole[0].clone(), (&cell, lost.clone()), whole[1].clone()]);
        assert_eq!(d.balance_field_ranges(), 1);
        assert_eq!(left(&d), left(&with(&whole)), "{lost:?}");
        assert_eq!(d.field_ranges(StoryRef::Body).len(), 1);
    }
}

#[test]
fn custom_props_set_get_remove() {
    let mut d = Document::new();
    assert_eq!(d.custom_prop("ZOTERO_PREF_1"), None);
    d.set_custom_prop("ZOTERO_PREF_1", "<data/>");
    d.set_custom_prop("Other", "x");
    d.set_custom_prop("zotero_pref_1", "<data2/>");
    assert_eq!(d.custom_props().len(), 2);
    assert!(d.properties.custom.contains_key("ZOTERO_PREF_1"), "the first spelling is kept");
    assert_eq!(d.custom_prop("Zotero_Pref_1"), Some("<data2/>"));
    assert!(d.remove_custom_prop("other"));
    assert!(!d.remove_custom_prop("other"));
    assert_eq!(d.custom_props().len(), 1);
}

/// A paragraph of a note without an id is known by its place in the note: a paragraph more in the
/// text, or a comment before it, gives it no other id.
#[test]
fn an_id_goes_by_the_place_in_a_story_and_not_by_what_else_there_is() {
    let words = |text: &str| vec![para_block(Paragraph::with_text(text, props::CharProps::default()))];
    let id = |text: &str, remarks: usize, notes: usize| {
        let mut d = Document::from_text(text);
        for _ in 0..remarks {
            d.add_part(PartKind::Comment, words("Which wall?"));
        }
        let mut note = 0;
        for _ in 0..notes {
            note = d.add_part(PartKind::Footnote, words("Weather permitting"));
        }
        d.ensure_para_ids();
        d.parts[&note].blocks[0].as_para().unwrap().props.para_id.unwrap()
    };
    let first = id("One", 0, 1);
    assert_eq!((id("One\nTwo", 0, 1), id("One", 2, 1)), (first, first));
    assert_ne!(id("One", 0, 2), first, "another note with the same words");
}

#[test]
fn editing_one_cell_keeps_a_field_around_the_rest() {
    for code in ["REF place", "HYPERLINK place"] {
        let mut d = Document::new();
        d.body.insert(0, Arc::new(Block::Table(Table::new(1, 2, 200.0))));
        let story = StoryRef::Body;
        let (first, second) = (Path(vec![0, 0, 0, 0]), Path(vec![0, 0, 1, 0]));
        let c = CharProps::default();
        let p = d.para_mut(story, &first).unwrap();
        p.insert_text(0, "one", &c).unwrap();
        p.insert_object(0, fs(code), &c).unwrap();
        let p = d.para_mut(story, &second).unwrap();
        p.insert_text(0, "two!", &c).unwrap();
        p.insert_object(3, InlineObject::FieldEnd, &c).unwrap();
        assert_eq!(d.balance_field_ranges(), 0);
        let at = |off| Pos::new(story, second.clone(), off);
        d.delete_range(&at(2), &at(7)).unwrap();
        assert_eq!(d.para(story, &second).unwrap().plain_text(), "tw");
        assert_eq!(d.para(story, &second).unwrap().objects, [InlineObject::FieldEnd]);
        assert_eq!(d.balance_field_ranges(), 0);
        assert_eq!(d.para(story, &first).unwrap().objects, [fs(code)]);
    }
}

#[test]
fn edits_of_local_fields_do_not_rescan_the_story() {
    let mut d = Document::from_text(&vec!["link!"; 100].join("\n"));
    let story = StoryRef::Body;
    for i in 0..100 {
        let p = d.para_mut(story, &Path::top(i)).unwrap();
        p.insert_object(4, InlineObject::FieldEnd, &CharProps::default()).unwrap();
        p.insert_object(0, fs("HYPERLINK place"), &CharProps::default()).unwrap();
    }
    fields::VISITS.set(0);
    for i in 0..100 {
        assert_eq!(d.cut_field_ends(&Pos::body(i, 6), &Pos::body(i, 11)), [Pos::body(i, 7)]);
    }
    assert_eq!(fields::VISITS.get(), 100);
}

/// So does one in the deepest table a file can hold.
#[test]
fn a_new_group_leaves_later_shapes_their_ids_in_nested_tables() {
    use para::GroupChild;

    let shape = |id| {
        let mut obj = InlineObject::new_shape(drawing::DrawingKind::Shape, drawing::rect(), 10.0, 10.0);
        obj.set_tool_uid(id);
        obj
    };
    let mut inner = Paragraph::new();
    inner.insert_object(0, shape(3), &Default::default()).unwrap();
    let mut blocks = vec![para_block(inner)];
    for _ in 0..MAX_TABLE_DEPTH {
        let mut table = Table::new(1, 1, 100.0);
        table.rows[0].cells[0].blocks = blocks;
        blocks = vec![Arc::new(Block::Table(table))];
    }
    let mut doc = Document::new();
    let children = [1_000_001, 1].map(|id| GroupChild { x: 0.0, y: 0.0, obj: shape(id) }).to_vec();
    let group = InlineObject::Group { w: 20.0, h: 10.0, float: Default::default(), ch_w: 20.0, ch_h: 10.0, children, uid: 0 };
    doc.insert_object(&Pos::body(0, 0), group, &Default::default()).unwrap();
    doc.insert_object(&Pos::body(0, 0), shape(2), &Default::default()).unwrap();
    doc.body.extend(blocks);
    assert!(doc.assign_object_ids());
    let ids: Vec<_> = doc.numbered().iter().map(|(_, object)| object.tool_uid().unwrap()).collect();
    assert_eq!((ids[0], ids[2]), (2, 3));
    assert!(![1, 2, 3, 1_000_001].contains(&ids[1]), "{ids:?}");
}

#[test]
fn a_new_group_leaves_later_shapes_their_ids() {
    use para::GroupChild;

    for (picture, target) in [(999_999, 1_000_000), (u32::MAX - 1, u32::MAX)] {
        let mut doc = Document::new();
        let shape = |id| {
            let mut obj = InlineObject::new_shape(drawing::DrawingKind::Shape, drawing::rect(), 10.0, 10.0);
            obj.set_tool_uid(id);
            obj
        };
        let mut pic = InlineObject::new_image("photo.png", 10.0, 10.0);
        pic.set_tool_uid(picture);
        let children = vec![GroupChild { x: 0.0, y: 0.0, obj: shape(1) }, GroupChild { x: 10.0, y: 0.0, obj: pic }];
        let group = InlineObject::Group { w: 20.0, h: 10.0, float: Default::default(), ch_w: 20.0, ch_h: 10.0, children, uid: 0 };
        let at = Pos::body(0, 0);
        doc.insert_object(&at, shape(target), &Default::default()).unwrap();
        doc.insert_object(&at, group, &Default::default()).unwrap();
        assert!(doc.assign_object_ids());
        let objects = doc.numbered();
        assert_eq!(objects[1].1.tool_uid(), Some(target));
        let InlineObject::Group { uid, children, .. } = objects[0].1 else { panic!() };
        assert!(![0, 1, picture, target].contains(uid));
        assert_eq!(children[1].obj.tool_uid(), Some(picture));
        assert!(!doc.assign_object_ids());
    }
}

/// The members a file gives no id have none in a group: an ungroup had no id to answer for them. A chart
/// goes without until it is ungrouped, so that the frames of one chart share what they draw.
#[test]
fn members_of_a_group_without_an_id_get_their_own() {
    use para::GroupChild;

    let shape = |id| {
        let mut obj = InlineObject::new_shape(drawing::DrawingKind::Shape, drawing::rect(), 10.0, 10.0);
        obj.set_tool_uid(id);
        obj
    };
    let chart = InlineObject::Graphic {
        w: 10.0,
        h: 10.0,
        alt: String::new(),
        float: Default::default(),
        graphic: Arc::new(graphic::Graphic { kind: graphic::GraphicKind::Chart, ..Default::default() }),
    };
    let children = [shape(0), shape(7), chart, InlineObject::new_image("photo.png", 10.0, 10.0), shape(0)];
    let children = children.map(|obj| GroupChild { x: 0.0, y: 0.0, obj }).to_vec();
    let group = InlineObject::Group { w: 20.0, h: 10.0, float: Default::default(), ch_w: 20.0, ch_h: 10.0, children, uid: 3 };
    let mut doc = Document::new();
    doc.insert_object(&Pos::body(0, 0), shape(0), &Default::default()).unwrap();
    doc.insert_object(&Pos::body(0, 0), group, &Default::default()).unwrap();
    assert!(doc.assign_object_ids());
    let objects = doc.numbered();
    let InlineObject::Group { uid, children, .. } = objects[0].1 else { panic!() };
    let members: Vec<u32> = children.iter().map(|c| c.obj.tool_uid().unwrap()).collect();
    assert_eq!((*uid, members[1]), (3, 7), "a file's ids stay");
    assert_eq!(members[2], 0, "the chart");
    let all: std::collections::BTreeSet<u32> = members.iter().copied().chain([*uid, objects[1].1.tool_uid().unwrap()]).collect();
    assert_eq!(all.len(), 7, "{members:?}");
    assert!(!doc.assign_object_ids(), "numbered once");
}

/// An id two drawings have is the one's in the text, also when the group with the other comes before it:
/// a connector to it goes on naming it. Two members do not share one either, of whatever kinds they are,
/// and a connector in the group stays with the member it is glued to.
#[test]
fn an_id_a_member_shares_is_the_others() {
    use graphic::Connection;
    use para::GroupChild;

    let shape = |id| {
        let mut obj = InlineObject::new_shape(drawing::DrawingKind::Shape, drawing::rect(), 10.0, 10.0);
        obj.set_tool_uid(id);
        obj
    };
    let line = |id, from, to| {
        let mut obj = shape(id);
        if let InlineObject::Shape { connection, .. } = &mut obj {
            *connection = Some(Connection { start: Some((from, 1)), end: Some((to, 2)) });
        }
        obj
    };
    let ends = |obj: &InlineObject| {
        let InlineObject::Shape { connection: Some(c), .. } = obj else { panic!("{obj:?}") };
        (c.start.unwrap(), c.end.unwrap())
    };
    let chart = InlineObject::Graphic {
        w: 10.0,
        h: 10.0,
        alt: String::new(),
        float: Default::default(),
        graphic: Arc::new(graphic::Graphic { kind: graphic::GraphicKind::Chart, uid: 8, ..Default::default() }),
    };
    let children = [shape(7), line(9, 7, 8), shape(8), chart, shape(8)].map(|obj| GroupChild { x: 0.0, y: 0.0, obj }).to_vec();
    let group = InlineObject::Group { w: 20.0, h: 10.0, float: Default::default(), ch_w: 20.0, ch_h: 10.0, children, uid: 3 };
    let mut doc = Document::new();
    for object in [line(5, 7, 3), shape(7), group] {
        doc.insert_object(&Pos::body(0, 0), object, &Default::default()).unwrap();
    }
    assert!(doc.assign_object_ids());
    let objects = doc.numbered();
    let ids: Vec<u32> = objects.iter().map(|(_, o)| o.tool_uid().unwrap()).collect();
    assert_eq!((ids, ends(objects[2].1)), (vec![3, 7, 5], ((7, 1), (3, 2))), "those in the text stay");
    let InlineObject::Group { children, .. } = objects[0].1 else { panic!() };
    let members: Vec<u32> = children.iter().map(|c| c.obj.tool_uid().unwrap()).collect();
    assert_eq!([members[1], members[2]], [9, 8], "{members:?}");
    let all: std::collections::BTreeSet<u32> = members.iter().copied().chain([3, 5, 7]).collect();
    assert_eq!(all.len(), 8, "{members:?}");
    assert_eq!(ends(&children[1].obj), ((members[0], 1), (8, 2)));
    assert!(!doc.assign_object_ids(), "numbered once");
}

/// A selection counts the text boxes and notes its text holds as the document does, nested ones
/// too, each once, and none it does not hold.
#[test]
fn a_selections_text_boxes_and_notes_are_counted_as_the_documents() {
    let mut d = Document::from_text("one two\nlast");
    let para_of = |t: &str| vec![para_block(Paragraph::with_text(t, CharProps::default()))];
    let shape = |id| {
        let mut obj = InlineObject::new_shape(drawing::DrawingKind::TextBox, drawing::rect(), 10.0, 10.0);
        if let InlineObject::Shape { story, .. } = &mut obj {
            *story = Some(id);
        }
        obj
    };
    let boxed = d.add_part(PartKind::TextBox, para_of("three four"));
    let nested = d.add_part(PartKind::TextBox, para_of("five"));
    let elsewhere = d.add_part(PartKind::TextBox, para_of("not selected"));
    let note = d.add_part(PartKind::Footnote, para_of("six seven"));
    let noted = InlineObject::NoteRef { kind: para::NoteKind::Footnote, id: note, custom: String::new() };
    d.insert_object(&Pos::body(1, 0), shape(elsewhere), &CharProps::default()).unwrap();
    d.insert_object(&Pos { story: StoryRef::Part(boxed), path: Path::top(0), off: 0 }, shape(nested), &CharProps::default()).unwrap();
    d.insert_object(&Pos::body(0, 7), noted, &CharProps::default()).unwrap();
    let end = d.insert_object(&Pos::body(0, 3), shape(boxed), &CharProps::default()).unwrap();
    let line = d.copy_range(&Pos::body(0, 0), &Pos::body(0, d.para_at(&end).unwrap().text.len()));
    assert_eq!((line.word_count(), line.as_document().word_count_including_notes()), (2, 7));
    let before = d.copy_range(&Pos::body(0, 0), &Pos::body(0, 3));
    assert_eq!(before.as_document().word_count_including_notes(), 1);
    let all = d.body_fragment();
    assert_eq!(all.as_document().word_count_including_notes(), d.word_count_including_notes());
}
