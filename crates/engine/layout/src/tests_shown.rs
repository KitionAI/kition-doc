//! What a page shows of an object, and what does not fit it.
use kition_doc_doc::props::{HeightRule, LineSpacing};
use kition_doc_doc::{Block, Table, para_block};

use super::*;

fn paragraph(text: &str) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
    (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
    p.props.widow_control = Some(false);
    p
}

fn table(rows: usize, text: &str) -> Table {
    let mut t = Table::new(rows, 1, 400.0);
    t.props.cell_insets = Some([0.0; 4]);
    for row in &mut t.rows {
        row.cells[0].blocks = vec![para_block(paragraph(text))];
    }
    t
}

fn document(blocks: Vec<Block>) -> Document {
    let mut doc = Document::new();
    doc.last_section.page_height = 140.0;
    (doc.last_section.margin_top, doc.last_section.margin_bottom) = (10.0, 10.0);
    doc.body = blocks.into_iter().map(std::sync::Arc::new).collect();
    doc
}

fn overflows(doc: &Document) -> Vec<Overflow> {
    layout(doc, &mut LayoutCache::new(), &LayoutOptions::default()).overflows(doc)
}

#[test]
fn a_paragraphs_and_a_tables_area_hold_them_alone() {
    let doc = document(vec![Block::Para(paragraph("One")), Block::Table(table(2, "Two")), Block::Para(paragraph(""))]);
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let first = laid.area_of(&doc, 0, &Shown::Paragraph(StoryRef::Body, Path(vec![0]))).unwrap();
    // Its lines, across its column.
    assert!((first.h - 20.0).abs() < 1.0 && (first.x - 72.0).abs() < 1.0 && (first.w - 468.0).abs() < 1.0, "{first:?}");
    let table = laid.area_of(&doc, 0, &Shown::Table(StoryRef::Body, Path(vec![1]))).unwrap();
    assert!((table.w - 400.0).abs() < 2.0 && table.y >= first.bottom() - 1.0, "{table:?}");
    // What shows nothing has no area: an empty paragraph, a page it is not on.
    assert_eq!(laid.area_of(&doc, 0, &Shown::Paragraph(StoryRef::Body, Path(vec![2]))), None);
    assert_eq!(laid.area_of(&doc, 7, &Shown::Paragraph(StoryRef::Body, Path(vec![0]))), None);
    assert_eq!(laid.overflows(&doc), []);
}

#[test]
fn text_past_an_exact_row_overflows_and_a_row_that_grows_does_not() {
    let mut t = table(1, "One");
    t.rows[0].cells[0].blocks = vec![para_block(paragraph("One")), para_block(paragraph("Two"))];
    t.rows[0].props.height = Some(20.0);
    t.rows[0].props.height_rule = HeightRule::AtLeast;
    assert_eq!(overflows(&document(vec![Block::Table(t.clone()), Block::Para(paragraph("After"))])), []);
    t.rows[0].props.height_rule = HeightRule::Exact;
    let doc = document(vec![Block::Table(t), Block::Para(paragraph("After"))]);
    assert_eq!(overflows(&doc), [Overflow::Cell(StoryRef::Body, Path(vec![0, 0, 0]))]);
}

#[test]
fn a_row_a_page_cuts_is_split_and_rows_between_pages_are_not() {
    let after = || Block::Para(paragraph("After"));
    assert_eq!(overflows(&document(vec![Block::Table(table(10, "Row")), after()])), []);
    let mut t = table(1, "One");
    t.rows[0].cells[0].blocks = (0..10).map(|_| para_block(paragraph("Line"))).collect();
    assert_eq!(overflows(&document(vec![Block::Table(t), after()])), [Overflow::SplitRow(StoryRef::Body, Path(vec![0, 0, 0]))]);
}
