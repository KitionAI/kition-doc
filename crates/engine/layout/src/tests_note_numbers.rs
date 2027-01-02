//! The numbers of footnotes and endnotes: where they start and where they start over.

use super::*;
use crate::display::{Draw, page_display};
use crate::tests_note_places::{note, small_pages};
use kition_doc_doc::Pos;
use kition_doc_doc::para::NoteKind;
use kition_doc_doc::section::{LineNumberRestart, NoteNumbering};

/// Two lines on each of two pages and one on a third, a footnote in each line; its text starts with
/// its number.
fn three_pages() -> Document {
    let mut d = small_pages("One\nTwo\u{c}\nThree\nFour\u{c}\nFive");
    for k in 0..5 {
        numbered_note(&mut d, k);
    }
    d
}

/// Puts a footnote whose text starts with its number after the third letter of paragraph `block`.
fn numbered_note(d: &mut Document, block: usize) -> u32 {
    let id = note(d, &Pos::body(block, 3), " Text.");
    let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() };
    d.insert_object(&d.start_of(StoryRef::Part(id)), mark, &Default::default()).unwrap();
    id
}

/// The numbers drawn on each page: its references', then its notes'.
fn drawn(d: &Document) -> Vec<Vec<u32>> {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    let numbers = |page: &Page| {
        let drawn = page_display(d, page, &Default::default());
        drawn.iter().filter_map(|it| if let Draw::Glyphs { text, .. } = it { text.trim().parse().ok() } else { None }).collect()
    };
    l.pages.iter().map(numbers).collect()
}

fn numbering(start: Option<u32>, restart: Option<LineNumberRestart>) -> NoteNumbering {
    NoteNumbering { start, restart }
}

#[test]
fn footnotes_start_over_on_each_page() {
    let mut d = three_pages();
    let counted = vec![vec![1, 2, 1, 2], vec![3, 4, 3, 4], vec![5, 5]];
    let by_page = vec![vec![1, 2, 1, 2], vec![1, 2, 1, 2], vec![1, 1]];
    assert_eq!(drawn(&d), counted);
    d.settings.footnote_numbering = numbering(None, Some(LineNumberRestart::Page));
    assert_eq!(drawn(&d), by_page);
    // What the section says stands above the document's settings.
    d.last_section.footnote_numbering = numbering(None, Some(LineNumberRestart::Continuous));
    assert_eq!(drawn(&d), counted);
    d.settings.footnote_numbering = NoteNumbering::default();
    d.last_section.footnote_numbering = numbering(None, Some(LineNumberRestart::Page));
    assert_eq!(drawn(&d), by_page);
}

#[test]
fn footnotes_start_with_the_number_they_are_given() {
    let mut d = three_pages();
    d.settings.footnote_numbering = numbering(Some(4), None);
    assert_eq!(drawn(&d), [vec![4, 5, 4, 5], vec![6, 7, 6, 7], vec![8, 8]]);
    d.settings.footnote_numbering = numbering(Some(4), Some(LineNumberRestart::Page));
    assert_eq!(drawn(&d), [vec![4, 5, 4, 5], vec![4, 5, 4, 5], vec![4, 4]]);
}

#[test]
fn notes_start_over_in_each_section() {
    // The first page is a section of its own.
    let mut d = small_pages("One\nTwo\nThree\nFour\u{c}\nFive");
    for k in 0..5 {
        numbered_note(&mut d, k);
    }
    let section = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(section));
    d.settings.footnote_numbering = numbering(None, Some(LineNumberRestart::Section));
    assert_eq!(drawn(&d), [vec![1, 2, 1, 2], vec![1, 2, 1, 2], vec![3, 3]]);
    // The second section has a first number of its own, or counts on.
    d.last_section.footnote_numbering = numbering(Some(7), None);
    assert_eq!(drawn(&d), [vec![1, 2, 1, 2], vec![7, 8, 7, 8], vec![9, 9]]);
    d.last_section.footnote_numbering = numbering(None, Some(LineNumberRestart::Continuous));
    assert_eq!(drawn(&d), [vec![1, 2, 1, 2], vec![3, 4, 3, 4], vec![5, 5]]);
    // A first number of its own starts them anew; the same as the section's before does not.
    d.settings.footnote_numbering = NoteNumbering::default();
    d.last_section.footnote_numbering = numbering(Some(100), Some(LineNumberRestart::Continuous));
    assert_eq!(drawn(&d), [vec![1, 2, 1, 2], vec![100, 101, 100, 101], vec![102, 102]]);
    d.last_section.footnote_numbering = numbering(Some(1), None);
    assert_eq!(drawn(&d), [vec![1, 2, 1, 2], vec![3, 4, 3, 4], vec![5, 5]]);
}

#[test]
fn endnotes_start_where_they_are_told() {
    let mut d = small_pages("One\nTwo\nThree");
    let ids = [0, 1, 2].map(|k| {
        let id = d.add_part(kition_doc_doc::PartKind::Endnote, vec![kition_doc_doc::para_block(Paragraph::with_text("Text.", Default::default()))]);
        d.insert_object(&Pos::body(k, 3), InlineObject::NoteRef { kind: NoteKind::Endnote, id, custom: String::new() }, &Default::default()).unwrap();
        id
    });
    let section = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(section));
    let numbers = |d: &Document| {
        let all = note_numbers(d, false, &NotePages::new());
        ids.map(|id| all[&id])
    };
    assert_eq!(numbers(&d), [1, 2, 3]);
    d.settings.endnote_numbering = numbering(Some(3), Some(LineNumberRestart::Section));
    assert_eq!(numbers(&d), [3, 4, 3]);
    // Endnotes are not at the foot of pages: they have none to start over on.
    d.settings.endnote_numbering = numbering(None, Some(LineNumberRestart::Page));
    assert_eq!(numbers(&d), [1, 2, 3]);
}

/// A file can refer to one note from two places, in two sections: the note has one number, and no other
/// note of either section has it.
#[test]
fn a_note_referred_to_twice_has_one_number() {
    let mut d = small_pages("One\nTwo\u{c}\nThree\nFour\nFive");
    let ids: Vec<u32> = [0, 1, 2, 4].map(|k| numbered_note(&mut d, k)).into();
    let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id: ids[1], custom: String::new() };
    d.insert_object(&Pos::body(2, 1), mark, &Default::default()).unwrap();
    let section = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(section));
    let numbers = |d: &Document| {
        let all = note_numbers(d, false, &NotePages::new());
        ids.iter().map(|id| all[id]).collect::<Vec<_>>()
    };
    assert_eq!(numbers(&d), [1, 2, 3, 4]);
    d.settings.footnote_numbering = numbering(None, Some(LineNumberRestart::Section));
    assert_eq!(numbers(&d), [1, 2, 3, 4]);
}

/// A footnote that is number 10 at the foot of the first page and 9 on the second, where the wider
/// number moves its line to the second page: neither holds, and the layout still ends, the same one
/// every time, with one number for the reference and its note.
#[test]
fn a_footnote_whose_number_moves_its_line_has_one_number() {
    let mut cache = LayoutCache::new();
    for indent in 0..60 {
        let mut d = small_pages("One\nTwo\nThree\nFour\nFive\nSix words at the foot of the page\nSeven");
        d.settings.footnote_numbering = numbering(Some(9), Some(LineNumberRestart::Page));
        numbered_note(&mut d, 0);
        let end = d.para(StoryRef::Body, &Path::top(5)).unwrap().len();
        let id = note(&mut d, &Pos::body(5, end), " Text.");
        let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() };
        d.insert_object(&d.start_of(StoryRef::Part(id)), mark, &Default::default()).unwrap();
        d.para_mut(StoryRef::Body, &Path::top(5)).unwrap().props.indent_right = Some(d.last_section.text_width() - 160.0 - indent as f32 / 2.0);
        let mut numbers = drawn(&d).concat();
        numbers.sort();
        assert!([vec![9, 9, 9, 9], vec![9, 9, 10, 10]].contains(&numbers), "{numbers:?} at {indent}");
        let (fresh, again) = (layout(&d, &mut LayoutCache::new(), &LayoutOptions::default()), layout(&d, &mut cache, &LayoutOptions::default()));
        let at = |l: &DocLayout| l.caret(&Pos::body(5, end)).map(|c| (c.page, c.x, c.top));
        assert_eq!(at(&fresh), at(&again));
    }
}

/// Each endnote takes the lines that fit below the text and goes on in the next column and page, in every one
/// of them below a line.
#[test]
fn endnotes_go_on_from_page_to_page() {
    for columns in [1, 2] {
        let mut d = Document::from_text("One\nTwo");
        d.last_section.page_height = 300.0;
        (d.last_section.margin_top, d.last_section.margin_bottom) = (50.0, 50.0);
        d.last_section.columns.count = columns;
        for (k, lines) in [(0, 60), (1, 3)] {
            let paras =
                (0..lines).map(|line| kition_doc_doc::para_block(Paragraph::with_text(&format!("Line {line}"), Default::default()))).collect();
            let id = d.add_part(kition_doc_doc::PartKind::Endnote, paras);
            d.insert_object(&Pos::body(k, 3), InlineObject::NoteRef { kind: NoteKind::Endnote, id, custom: String::new() }, &Default::default())
                .unwrap();
        }
        let l = layout(&d, &mut LayoutCache::new(), &Default::default());
        let (mut lines, mut places) = (0, 0);
        for page in &l.pages {
            let rules: Vec<(f32, f32)> =
                page.items.iter().filter_map(|it| if let Placed::Rule { x0, y0, .. } = it { Some((*x0, *y0)) } else { None }).collect();
            let notes: Vec<(f32, f32, f32)> = page
                .items
                .iter()
                .filter_map(|it| match it {
                    Placed::Lines { story: StoryRef::Part(_), para, x, y, .. } => Some((*x, *y, para.height)),
                    _ => None,
                })
                .collect();
            assert!(notes.iter().all(|(_, y, h)| y + h <= 250.0 + 0.01), "{columns}: {notes:?}");
            // A line above the first of each column, half of the room it has.
            for (x, rule) in &rules {
                let first = notes.iter().filter(|(left, ..)| left == x).map(|(_, y, _)| *y).fold(f32::MAX, f32::min);
                assert!((first - rule - 6.0).abs() < 0.01, "{columns}: {first} below {rule}");
            }
            let mut starts: Vec<f32> = notes.iter().map(|(x, ..)| *x).collect();
            starts.dedup();
            assert_eq!(starts.len(), rules.len(), "{columns}: {starts:?}");
            lines += notes.len();
            places += rules.len();
        }
        assert_eq!(lines, 63);
        assert!(places > 3 && l.pages.len() == places.div_ceil(columns as usize), "{columns}: {places} on {} pages", l.pages.len());
    }
}
