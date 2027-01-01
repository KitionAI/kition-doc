//! Page and column breaks in text that is not in the page's columns: a table cell takes no notice of
//! them, and in a text box they end the line.
use super::*;
use kition_doc_doc::drawing::{DrawingKind, rect};
use kition_doc_doc::para::{COLUMN_BREAK, PAGE_BREAK};
use kition_doc_doc::{Table, para_block};

fn broken(mark: char) -> Blocks {
    vec![para_block(Paragraph::with_text(&format!("One{mark}Two"), Default::default()))]
}

/// How many pages `doc` has, and how many lines its broken paragraph.
fn lines(doc: &Document) -> (usize, usize) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let count = laid.pages[0].items.iter().find_map(|item| match item {
        Placed::Lines { para, .. } if para.text_len == 7 => Some(para.lines.len()),
        _ => None,
    });
    (laid.pages.len(), count.unwrap())
}

#[test]
fn a_break_in_a_table_cell_is_no_break() {
    for mark in [PAGE_BREAK, COLUMN_BREAK] {
        let mut table = Table::new(1, 1, 300.0);
        table.rows[0].cells[0].blocks = broken(mark);
        let mut doc = Document::from_text("After");
        doc.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
        assert_eq!(lines(&doc), (1, 1), "{mark:?}");
    }
}

#[test]
fn a_break_in_a_text_box_ends_the_line() {
    for mark in [PAGE_BREAK, COLUMN_BREAK] {
        let mut doc = Document::new();
        let story = doc.add_part(kition_doc_doc::PartKind::TextBox, broken(mark));
        let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 200.0, 80.0);
        if let InlineObject::Shape { story: own, .. } = &mut shape {
            *own = Some(story);
        }
        let mut anchor = Paragraph::with_text("", Default::default());
        anchor.insert_object(0, shape, &Default::default()).unwrap();
        doc.body = vec![para_block(anchor)];
        assert_eq!(lines(&doc), (1, 2), "{mark:?}");
    }
}
