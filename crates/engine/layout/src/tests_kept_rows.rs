//! Table rows kept with the next one (the first paragraph of their first cell is), and rows with a
//! height set for them, at the end of a page. The pages have 120 points of text and room for the
//! borders.
use super::*;
use kition_doc_doc::Table;
use kition_doc_doc::props::{HeightRule, LineSpacing, ParaProps};

fn paragraph(text: &str, height: f32) -> Paragraph {
    let mut paragraph = Paragraph::with_text(text, Default::default());
    paragraph.props = ParaProps {
        line_spacing: Some(LineSpacing::Exactly(height)),
        space_before: Some(0.0),
        space_after: Some(0.0),
        widow_control: Some(false),
        ..Default::default()
    };
    paragraph
}

/// A table of one column with a row for each of `rows`: how many lines of 20 points it has, and
/// whether it is kept with the next.
fn table(rows: &[(usize, bool)]) -> Table {
    let mut table = Table::new(rows.len(), 1, 400.0);
    table.props.cell_insets = Some([0.0; 4]);
    for (row, (lines, keep)) in table.rows.iter_mut().zip(rows) {
        row.cells[0].blocks = (0..*lines).map(|_| kition_doc_doc::para_block(paragraph("Cell", 20.0))).collect();
        if let Block::Para(first) = Arc::make_mut(&mut row.cells[0].blocks[0]) {
            first.props.keep_next = Some(*keep);
        }
    }
    table
}

/// A paragraph `above` points tall, `table`, and a line after it.
fn document(above: f32, table: Table) -> Document {
    let mut doc = Document::new();
    doc.last_section.page_height = 144.0;
    doc.last_section.margin_top = 10.0;
    doc.last_section.margin_bottom = 10.0;
    doc.body = vec![
        kition_doc_doc::para_block(paragraph("Above", above)),
        Arc::new(Block::Table(table)),
        kition_doc_doc::para_block(paragraph("After", 20.0)),
    ];
    doc
}

/// The page each line of the table is on, as (row, page) in the order they are placed, and the page
/// of the paragraph after it.
fn placed(doc: &Document) -> (Vec<(u32, usize)>, usize) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let (mut cells, mut after) = (Vec::new(), 0);
    for (number, page) in laid.pages.iter().enumerate() {
        for item in &page.items {
            if let Placed::Lines { path, .. } = item {
                match path.0.as_slice() {
                    [1, row, ..] => cells.push((*row, number)),
                    [2, ..] => after = number,
                    _ => {}
                }
            }
        }
    }
    cells.sort_unstable();
    (cells, after)
}

#[test]
fn kept_rows_go_to_the_page_of_the_row_they_are_kept_with() {
    // 40 points are left: two rows fit, the third does not. Loose rows break there; rows kept with
    // the next all go on, the first included.
    let loose = placed(&document(80.0, table(&[(1, false), (1, false), (1, false)])));
    assert_eq!(loose, (vec![(0, 0), (1, 0), (2, 1)], 1));
    let kept = placed(&document(80.0, table(&[(1, true), (1, true), (1, false)])));
    assert_eq!(kept, (vec![(0, 1), (1, 1), (2, 1)], 1));
    // Only the second row is kept with the third: the first stays.
    let second = placed(&document(80.0, table(&[(1, false), (1, true), (1, false)])));
    assert_eq!(second, (vec![(0, 0), (1, 1), (2, 1)], 1));
}

#[test]
fn kept_rows_reach_the_paragraph_after_the_table() {
    // The rows fit in the 40 points left, the line after them does not.
    let kept = placed(&document(80.0, table(&[(1, true), (1, true)])));
    assert_eq!(kept, (vec![(0, 1), (1, 1)], 1));
    let loose = placed(&document(80.0, table(&[(1, true), (1, false)])));
    assert_eq!(loose, (vec![(0, 0), (1, 0)], 1));
}

#[test]
fn kept_rows_are_kept_with_the_paragraph_above_that_is() {
    let mut doc = document(60.0, table(&[(1, true), (1, false)]));
    let mut heading = paragraph("Heading", 20.0);
    heading.props.keep_next = Some(true);
    doc.body.insert(1, kition_doc_doc::para_block(heading));
    // Heading and first row fit in the 60 points left with the second row: nothing moves.
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(laid.pages.len(), 2);
    // With 40 points left the second row does not fit, and all three go on together.
    if let Block::Para(above) = Arc::make_mut(&mut doc.body[0]) {
        above.props.line_spacing = Some(LineSpacing::Exactly(80.0));
    }
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let first: Vec<u32> =
        laid.pages[0].items.iter().filter_map(|item| if let Placed::Lines { path, .. } = item { path.0.first().copied() } else { None }).collect();
    assert_eq!(first, [0], "only the paragraph above stays on the first page");
}

#[test]
fn kept_rows_taller_than_a_page_flow_from_the_top_of_one() {
    let (cells, _) = placed(&document(80.0, table(&[(1, true); 8])));
    let pages: Vec<usize> = cells.iter().map(|(_, page)| *page).collect();
    assert_eq!(pages, [1, 1, 1, 1, 1, 1, 2, 2]);
}

#[test]
fn a_row_with_a_set_height_breaks_only_where_that_height_fits() {
    // Three lines of 20 points, 50 points left. Without a height set, two lines stay. A row at least
    // 50 points tall breaks there too; one at least 55 points tall goes on whole.
    for (height, expected) in [(None, [0, 0, 1]), (Some(50.0), [0, 0, 1]), (Some(55.0), [1, 1, 1])] {
        let mut rows = table(&[(3, false)]);
        rows.rows[0].props.height = height;
        rows.rows[0].props.height_rule = HeightRule::AtLeast;
        let (cells, _) = placed(&document(70.0, rows));
        assert_eq!(cells.iter().map(|(_, page)| *page).collect::<Vec<_>>(), expected, "{height:?}");
    }
}
