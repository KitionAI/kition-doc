//! The room a table's borders take: a row's text starts below the thicker of the two borders it
//! adjoins, and a cell's text beside the half of a border that stands in the cell.
use super::*;
use kition_doc_doc::Table;
use kition_doc_doc::props::{Border, BorderStyle, Borders};

fn border(style: BorderStyle, width: f32) -> Border {
    Border { style, width, ..Border::single(width) }
}

/// A table of one column without cell margins, each cell with the borders `borders` gives it.
fn table(borders: &[Borders]) -> Document {
    let mut table = Table::new(borders.len(), 1, 200.0);
    table.props.style = None;
    table.props.cell_insets = Some([0.0; 4]);
    for (row, borders) in table.rows.iter_mut().zip(borders) {
        row.cells[0].props.borders = Some(borders.clone());
        row.cells[0].blocks = vec![kition_doc_doc::para_block(Paragraph::with_text("Text", Default::default()))];
    }
    let mut doc = Document::from_text("After");
    doc.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
    doc
}

/// How far right of and below the corner of its cell the text of each row starts.
fn starts(doc: &Document) -> Vec<(f32, f32)> {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = &laid.pages[0].items;
    let corner = |at: usize| {
        items.iter().find_map(|item| if let Placed::Cell { rect, row, .. } = item { (*row == at).then_some((rect.x, rect.y)) } else { None })
    };
    let text = |at: usize| {
        items.iter().find_map(|item| match item {
            Placed::Lines { path, x, y, para, .. } if path.0.len() > 1 && path.0[1] as usize == at => Some((x + para.lines[0].left, *y)),
            _ => None,
        })
    };
    (0..).map_while(|at| corner(at).zip(text(at))).map(|((left, top), (x, y))| (x - left, y - top)).collect()
}

#[track_caller]
fn assert_near(found: f32, expected: f32) {
    assert!((found - expected).abs() < 0.02, "{found}, not {expected}");
}

#[test]
fn a_rows_text_starts_below_the_thicker_of_the_borders_it_adjoins() {
    let single = |width: f32| Some(border(BorderStyle::Single, width));
    // The bottom border of the row above, and the top border of the row.
    for (above, own) in [(1.0, 6.0), (6.0, 1.0), (3.0, 3.0)] {
        let rows = [Borders { bottom: single(above), ..Default::default() }, Borders { top: single(own), ..Default::default() }];
        let starts = starts(&table(&rows));
        assert_near(starts[0].1, 0.0);
        assert_near(starts[1].1, above.max(own));
    }
}

#[test]
fn lines_of_several_rules_take_the_room_of_all_of_them() {
    // A double line is two rules and a gap of its width, a triple one three and two.
    for (style, width, room) in [
        (BorderStyle::Single, 6.0, 6.0),
        (BorderStyle::Double, 3.0, 9.0),
        (BorderStyle::Triple, 0.5, 2.5),
        (BorderStyle::Triple, 4.5, 22.5),
        (BorderStyle::ThinThick, 0.5, 2.0),
        (BorderStyle::ThickThin, 6.0, 7.5),
    ] {
        let rows = [Borders { top: Some(border(style, width)), ..Default::default() }];
        assert_near(starts(&table(&rows))[0].1, room);
    }
}

#[test]
fn a_cells_text_starts_beside_the_half_of_its_border_in_the_cell() {
    let start = |width: f32, margin: f32| {
        let mut doc = table(&[Borders { left: Some(border(BorderStyle::Single, width)), ..Default::default() }]);
        doc.table_mut(StoryRef::Body, &Path::top(0)).unwrap().props.cell_insets = Some([0.0, margin, 0.0, 0.0]);
        starts(&doc)[0].0
    };
    assert_near(start(12.0, 0.0), 6.0);
    // The half is part of the margin.
    assert_near(start(12.0, 4.0), 6.0);
    assert_near(start(4.0, 5.4), 5.4);
}
