//! Every footnote stands at the foot of the page that refers to it, whatever ends that page.

use super::*;
use kition_doc_doc::para::{Anchor, NoteKind};
use kition_doc_doc::props::{HeightRule, LineSpacing, ParaProps};
use kition_doc_doc::{Pos, Table};

fn lines_of_20() -> ParaProps {
    ParaProps { line_spacing: Some(LineSpacing::Exactly(20.0)), space_before: Some(0.0), space_after: Some(0.0), ..Default::default() }
}

/// `text` on pages whose body is 200 points (20 to 220 of 240), each of its lines 20 high.
pub(super) fn small_pages(text: &str) -> Document {
    let mut d = Document::from_text(text);
    d.last_section.page_height = 240.0;
    d.last_section.margin_top = 20.0;
    d.last_section.margin_bottom = 20.0;
    for k in 0..d.body.len() {
        d.para_mut(StoryRef::Body, &Path::top(k)).unwrap().props = lines_of_20();
    }
    d
}

/// Puts a footnote of one 20 point line at `at`.
pub(super) fn note(d: &mut Document, at: &Pos, text: &str) -> u32 {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props = lines_of_20();
    let id = d.add_part(kition_doc_doc::PartKind::Footnote, vec![kition_doc_doc::para_block(p)]);
    d.insert_object(at, InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() }, &Default::default()).unwrap();
    id
}

/// Where footnote `id`'s only line is: its page and top. Fails unless it is there once, on the paper.
fn place(l: &DocLayout, id: u32) -> (usize, f32) {
    let mut found = Vec::new();
    for (pi, page) in l.pages.iter().enumerate() {
        for it in &page.items {
            if let Placed::Lines { story: StoryRef::Part(s), para, l0, l1, y, .. } = it
                && *s == id
            {
                assert!(*y >= 0.0 && item_bottom(*y, para, *l0, *l1).unwrap() <= page.h + 0.01, "note {id} is off page {pi}: {y}");
                found.push((pi, *y));
            }
        }
    }
    assert_eq!(found.len(), 1, "note {id} is placed once: {found:?}");
    found[0]
}

/// Lays `d` out and checks that every note `(id, where it is referred to)` is on its reference's page;
/// returns the number of pages.
fn notes_stand_with_their_references(d: &Document, notes: &[(u32, Pos)]) -> usize {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(note_numbers(d, false, &NotePages::new()).len(), notes.len());
    for (id, at) in notes {
        assert_eq!(place(&l, *id).0, l.caret(at).unwrap().page, "note {id} of {at:?}");
    }
    l.pages.len()
}

fn with_notes(mut d: Document, blocks: &[usize]) -> (Document, Vec<(u32, Pos)>) {
    let mut notes = Vec::new();
    for &k in blocks {
        let id = note(&mut d, &Pos::body(k, 3), "A note.");
        notes.push((id, Pos::body(k, 3)));
    }
    (d, notes)
}

#[test]
fn a_page_ending_in_any_way_keeps_its_footnotes() {
    let pages = |text: &str, blocks: &[usize]| {
        let (d, notes) = with_notes(small_pages(text), blocks);
        notes_stand_with_their_references(&d, &notes)
    };
    // The page break is a paragraph of its own, with two notes and with one before it.
    assert_eq!(pages("One\nTwo\n\u{c}\nThree\nFour", &[0, 1, 3, 4]), 2);
    assert_eq!(pages("One\n\u{c}\nTwo", &[0]), 2);
    // It ends a paragraph's text.
    assert_eq!(pages("One\nTwo\u{c}\nThree\nFour", &[0, 1, 2, 3]), 2);
    // No page break.
    assert_eq!(pages("One\nTwo\nThree\nFour", &[0, 1, 2, 3]), 1);
    // A column break in the only column, a paragraph of its own.
    assert_eq!(pages("One\nTwo\n\u{e}\nThree", &[0, 1, 3]), 2);
    // The next paragraph starts a page.
    let (mut d, notes) = with_notes(small_pages("One\nTwo\nThree\nFour"), &[0, 1, 2, 3]);
    d.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props.page_break_before = Some(true);
    assert_eq!(notes_stand_with_their_references(&d, &notes), 2);
    // The section ends.
    let (mut d, notes) = with_notes(small_pages("One\nTwo\n\nThree"), &[0, 1, 3]);
    let section = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(2)).unwrap().section = Some(Box::new(section));
    assert_eq!(notes_stand_with_their_references(&d, &notes), 2);
}

#[test]
fn what_ends_a_full_page_leaves_the_footnotes_their_room() {
    // Eight lines and a note fill the page: the paragraph that only ends it stands below them, where
    // the note is, and takes no room from it.
    let lines = (0..8).map(|k| format!("Line {k}")).collect::<Vec<_>>().join("\n");
    let (d, notes) = with_notes(small_pages(&format!("{lines}\n\u{c}\nNext")), &[0]);
    assert_eq!(notes_stand_with_their_references(&d, &notes), 2);
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(place(&l, notes[0].0), (0, 200.0));
    let (mut d, notes) = with_notes(small_pages(&format!("{lines}\n\nNext")), &[0]);
    let section = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(8)).unwrap().section = Some(Box::new(section));
    assert_eq!(notes_stand_with_their_references(&d, &notes), 2);
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(place(&l, notes[0].0), (0, 200.0));
}

#[test]
fn a_floating_table_has_its_footnotes_at_the_foot() {
    use kition_doc_doc::props::TableFloat;
    // Three rows of 50 points; the first and the last refer to a note.
    let table = |lines_before: usize, float: TableFloat| {
        let mut d = small_pages(&"Line\n".repeat(lines_before + 1));
        let mut t = Table::new(3, 1, 100.0);
        t.props.float = Some(float);
        for row in &mut t.rows {
            row.props.height = Some(50.0);
            row.props.height_rule = HeightRule::Exact;
            let mut p = Paragraph::with_text("Cell", Default::default());
            p.props = lines_of_20();
            row.cells[0].blocks = vec![kition_doc_doc::para_block(p)];
        }
        d.insert_block(StoryRef::Body, &Path::top(lines_before), Block::Table(t)).unwrap();
        let notes = [0u32, 2].map(|row| {
            let at = Pos { story: StoryRef::Body, path: Path(vec![lines_before as u32, row, 0, 0]), off: 4 };
            (note(&mut d, &at, "A note."), at)
        });
        (d, notes)
    };
    let from = |v_rel: Anchor, y: f32| TableFloat { h_rel: Anchor::Margin, v_rel, y, ..Default::default() };
    // At its own place on the page, and on two pages because it does not fit below its anchor.
    let (d, notes) = table(1, from(Anchor::Page, 0.0));
    notes_stand_with_their_references(&d, &notes);
    let (d, notes) = table(3, from(Anchor::Paragraph, 0.0));
    notes_stand_with_their_references(&d, &notes);
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!((place(&l, notes[0].0).0, place(&l, notes[1].0).0), (0, 1));
}

#[test]
fn a_text_box_in_a_table_cell_has_its_footnote_at_the_foot() {
    let mut d = small_pages("Line\nLine");
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(Table::new(1, 1, 300.0))).unwrap();
    let mut p = Paragraph::with_text("Boxed", Default::default());
    p.props = lines_of_20();
    let text_box = d.add_part(kition_doc_doc::PartKind::TextBox, vec![kition_doc_doc::para_block(p)]);
    let shape = InlineObject::Shape {
        kind: kition_doc_doc::drawing::DrawingKind::TextBox,
        w: 100.0,
        h: 40.0,
        float: Default::default(),
        story: Some(text_box),
        geometry: kition_doc_doc::drawing::Geom::preset("rect"),
        fill: kition_doc_doc::drawing::Fill::None,
        stroke: kition_doc_doc::drawing::no_line(0.75),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    d.insert_object(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, 0]), off: 0 }, shape, &Default::default()).unwrap();
    let at = Pos { story: StoryRef::Part(text_box), path: Path::top(0), off: 5 };
    let id = note(&mut d, &at, "A note.");
    assert_eq!(notes_stand_with_their_references(&d, &[(id, at)]), 1);
}
