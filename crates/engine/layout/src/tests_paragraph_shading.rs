//! How far a paragraph's shading reaches above its first line and below its last.
use super::*;
use kition_doc_doc::Table;
use kition_doc_doc::props::{Border, BorderStyle, Borders, LineSpacing, Rgb};

/// A paragraph of one line of 20 points with 10 points before and 6 after.
fn paragraph(shaded: bool) -> Paragraph {
    let mut paragraph = Paragraph::with_text("Text", Default::default());
    let props = &mut paragraph.props;
    props.line_spacing = Some(LineSpacing::Exactly(20.0));
    (props.space_before, props.space_after) = (Some(10.0), Some(6.0));
    props.shading = shaded.then_some(Rgb(200, 0, 0).into());
    paragraph
}

/// For each shaded area of `blocks`, how far it reaches above the top of its line and below the line's
/// bottom.
fn reaches(blocks: Vec<Arc<Block>>) -> Vec<(f32, f32)> {
    let mut doc = Document::new();
    doc.body = blocks;
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = &laid.pages[0].items;
    let areas = items.iter().enumerate().filter_map(|(at, item)| {
        let Placed::Fill { rect, .. } = item else { return None };
        // A paragraph's shading is followed by its lines.
        let Some(Placed::Lines { y, .. }) = items.get(at + 1) else { panic!("no lines on the shading") };
        Some((y - rect.y, rect.y + rect.h - y - 20.0))
    });
    areas.collect()
}

fn body(paragraphs: Vec<Paragraph>) -> Vec<Arc<Block>> {
    paragraphs.into_iter().map(kition_doc_doc::para_block).collect()
}

#[track_caller]
fn assert_reaches(blocks: Vec<Arc<Block>>, expected: &[(f32, f32)]) {
    let reaches = reaches(blocks);
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    assert!(reaches.len() == expected.len() && reaches.iter().zip(expected).all(|(a, b)| near(a.0, b.0) && near(a.1, b.1)), "{reaches:?}");
}

#[test]
fn shading_covers_the_space_before_and_after_a_paragraph() {
    assert_reaches(body(vec![paragraph(false), paragraph(true), paragraph(false)]), &[(4.0, 6.0)]);
    // The space between two paragraphs is shared out: the first one's space after is its own.
    assert_reaches(body(vec![paragraph(false), paragraph(true), paragraph(true), paragraph(false)]), &[(4.0, 6.0), (4.0, 6.0)]);
    // None between paragraphs of a style that close up to each other.
    let close = || {
        let mut paragraph = paragraph(true);
        paragraph.props.contextual_spacing = Some(true);
        paragraph
    };
    assert_reaches(body(vec![paragraph(false), close(), close()]), &[(0.0, 0.0), (0.0, 6.0)]);
}

#[test]
fn shading_of_an_indented_paragraph_covers_only_its_lines() {
    for (left, right, first, reach) in [(20.0, 0.0, 0.0, false), (0.0, 20.0, 0.0, false), (0.0, 0.0, 20.0, true), (20.0, 0.0, -20.0, true)] {
        let mut indented = paragraph(true);
        let props = &mut indented.props;
        (props.indent_left, props.indent_right, props.indent_first) = (Some(left), Some(right), Some(first));
        assert_reaches(body(vec![paragraph(false), indented, paragraph(false)]), &[if reach { (4.0, 6.0) } else { (0.0, 0.0) }]);
    }
}

#[test]
fn shading_fills_the_border_box_and_what_joins_two_of_them() {
    let line = Some(Border { style: BorderStyle::Single, width: 1.0, color: None, space: 3.0, color_kept: None });
    let boxed = || {
        let mut paragraph = paragraph(true);
        paragraph.props.borders =
            Some(Borders { top: line.clone(), left: line.clone(), bottom: line.clone(), right: line.clone(), ..Default::default() });
        paragraph
    };
    assert_reaches(body(vec![paragraph(false), boxed(), paragraph(false)]), &[(3.0, 3.0)]);
    assert_reaches(body(vec![paragraph(false), boxed(), boxed(), paragraph(false)]), &[(3.0, 6.0), (4.0, 3.0)]);
}

#[test]
fn shading_in_a_cell_keeps_within_its_first_and_last_lines() {
    let mut table = Table::new(1, 1, 400.0);
    table.rows[0].cells[0].blocks = body(vec![paragraph(true), paragraph(true), paragraph(true)]);
    let blocks = vec![Arc::new(Block::Table(table)), kition_doc_doc::para_block(paragraph(false))];
    assert_reaches(blocks, &[(0.0, 6.0), (4.0, 6.0), (4.0, 0.0)]);
}
