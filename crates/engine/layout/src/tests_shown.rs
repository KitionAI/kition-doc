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

/// The pages of 6 lines [`document`] makes: `n` lines of text, then what `end` adds.
fn blank_end(n: usize, end: Vec<Block>) -> Option<(usize, Vec<Path>)> {
    let mut blocks: Vec<Block> = (0..n).map(|_| Block::Para(paragraph("Line"))).collect();
    blocks.extend(end);
    let doc = document(blocks);
    layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default()).blank_end(&doc)
}

/// Empty paragraphs with no room left on the page of the text make a page of nothing.
#[test]
fn empty_paragraphs_past_the_last_page_of_text_are_its_blank_end() {
    let empty = || Block::Para(paragraph(""));
    let tops = |blocks: std::ops::Range<usize>| blocks.map(Path::top).collect::<Vec<_>>();
    // Two fit under the text; those past them are the page.
    assert_eq!(blank_end(4, (0..5).map(|_| empty()).collect()), Some((1, tops(6..9))));
    assert_eq!(blank_end(6, vec![empty()]), Some((1, tops(6..7))));
    // Two pages of them.
    assert_eq!(blank_end(6, (0..8).map(|_| empty()).collect()), Some((1, tops(6..14))));
    // The place of a bookmark shows nothing.
    let mut marked = paragraph("");
    marked.insert_object(0, InlineObject::BookmarkStart { name: "end".into() }, &Default::default()).unwrap();
    assert_eq!(blank_end(6, vec![Block::Para(marked)]), Some((1, tops(6..7))));
    // The one a table is followed by, too tall for what is left under it.
    let mut tall = paragraph("");
    tall.props.line_spacing = Some(LineSpacing::Exactly(60.0));
    assert_eq!(blank_end(0, vec![Block::Table(table(5, "Row")), Block::Para(tall)]), Some((1, tops(1..2))));
}

#[test]
fn a_last_page_with_something_on_it_or_asked_for_is_no_blank_end() {
    let empty = || Block::Para(paragraph(""));
    // They fit; there is text on the last page; the whole document is empty.
    assert_eq!(blank_end(4, vec![empty(), empty()]), None);
    assert_eq!(blank_end(6, vec![empty(), Block::Para(paragraph("End"))]), None);
    assert_eq!(blank_end(0, vec![empty()]), None);
    assert_eq!(blank_end(0, (0..9).map(|_| empty()).collect()), None);
    // A table, however empty, and a paragraph drawn as a line.
    assert_eq!(blank_end(6, vec![Block::Table(table(1, "")), empty()]), None);
    let mut line = paragraph("");
    line.props.borders = Some(kition_doc_doc::props::Borders { bottom: Some(Border::single(1.0)), ..Default::default() });
    assert_eq!(blank_end(6, vec![Block::Para(line)]), None);
    // A page break before it, in it or in its formatting, and a section that starts on the page.
    let broken = |text: &str| {
        let mut p = paragraph(text);
        p.insert_text(p.len(), &kition_doc_doc::para::PAGE_BREAK.to_string(), &Default::default()).unwrap();
        Block::Para(p)
    };
    assert_eq!(blank_end(2, vec![broken("Line"), empty()]), None);
    assert_eq!(blank_end(2, vec![broken(""), empty()]), None);
    assert_eq!(blank_end(2, vec![broken("Line")]), None);
    let mut own_page = paragraph("");
    own_page.props.page_break_before = Some(true);
    assert_eq!(blank_end(2, vec![Block::Para(own_page)]), None);
    let mut section_end = paragraph("Line");
    section_end.section = Some(Box::new(document(Vec::new()).last_section));
    assert_eq!(blank_end(2, vec![Block::Para(section_end), empty()]), None);
}
