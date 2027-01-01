//! Floating objects in the way of text: the room its paragraphs' spaces take beside them, objects
//! that reach above their paragraph, and turned objects aligned on the page. Lines are 20 points
//! tall, on a page whose text starts 10 points down.
use super::*;
use kition_doc_doc::drawing::{DrawingKind, rect};
use kition_doc_doc::para_block;
use kition_doc_doc::props::{LineSpacing, ParaProps};

fn paragraph(text: &str, before: f32, after: f32) -> Paragraph {
    let mut paragraph = Paragraph::with_text(text, Default::default());
    paragraph.props =
        ParaProps { line_spacing: Some(LineSpacing::Exactly(20.0)), space_before: Some(before), space_after: Some(after), ..Default::default() };
    paragraph
}

/// An object `w` by `h` points, `y` points below the top of the page or, for `Anchor::Paragraph`,
/// of its paragraph, at the left edge of the text.
fn object(w: f32, h: f32, v_rel: Anchor, y: f32, wrap: Wrap) -> InlineObject {
    let mut shape = InlineObject::new_shape(DrawingKind::Shape, rect(), w, h);
    if let InlineObject::Shape { float, .. } = &mut shape {
        *float = Float { wrap, h_rel: Anchor::Column, v_rel, y, ..Default::default() };
    }
    shape
}

fn laid(paragraphs: Vec<Paragraph>) -> DocLayout {
    let mut doc = Document::new();
    doc.last_section.margin_top = 10.0;
    doc.body = paragraphs.into_iter().map(para_block).collect();
    layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default())
}

/// The top of each paragraph's first line on the first page, and its left edge.
fn tops(laid: &DocLayout) -> Vec<(f32, f32)> {
    let mut tops: Vec<(Vec<u32>, f32, f32)> = (laid.pages[0].items.iter())
        .filter_map(|item| match item {
            Placed::Lines { path, y, para, l0: 0, .. } => Some((path.0.to_vec(), *y, para.lines[0].left)),
            _ => None,
        })
        .collect();
    tops.sort_by(|a, b| a.0.cmp(&b.0));
    tops.into_iter().map(|(_, top, left)| (top, left)).collect()
}

/// The tops of the objects of the first page, by paragraph and place in it.
fn objects(laid: &DocLayout) -> Vec<f32> {
    laid.pages[0].items.iter().filter_map(|item| if let Placed::Object { rect, .. } = item { Some(rect.y) } else { None }).collect()
}

#[test]
fn a_line_keeps_clear_of_an_object_with_the_spaces_of_its_paragraph() {
    // The line is at 60 to 80, its paragraph's space before from 30 on and after it to 110. An
    // object 200 pt wide beside any of them has the line start after it.
    let left = |y: f32| {
        let mut first = paragraph("First", 0.0, 0.0);
        first.insert_object(0, object(200.0, 10.0, Anchor::Page, y, Wrap::Square), &Default::default()).unwrap();
        tops(&laid(vec![first, paragraph("Second", 30.0, 30.0), paragraph("Third", 0.0, 0.0)]))[1]
    };
    for y in [35.0, 65.0, 90.0] {
        let (top, left) = left(y);
        assert!((top - 60.0).abs() < 0.01 && left >= 200.0, "an object at {y}: the line at {top} starts at {left}");
    }
    let (top, left) = left(115.0);
    assert!((top - 60.0).abs() < 0.01 && left < 1.0, "an object below them: the line at {top} starts at {left}");
}

#[test]
fn objects_that_reach_above_their_paragraphs_are_placed_one_after_another() {
    // The fourth and the sixth paragraph each have an object across the page in the 30 pt above
    // them. The first object moves the text from the second paragraph on below it, and with it the
    // paragraph the second object is placed from; that one moves the text above it in its turn.
    let paragraphs = (0..6).map(|index| {
        let mut paragraph = paragraph("Text", 0.0, 0.0);
        if index == 3 || index == 5 {
            paragraph.insert_object(0, object(468.0, 30.0, Anchor::Paragraph, -30.0, Wrap::TopAndBottom), &Default::default()).unwrap();
        }
        paragraph
    });
    let laid = laid(paragraphs.collect());
    let lines: Vec<f32> = tops(&laid).iter().map(|(top, _)| top.round()).collect();
    assert_eq!(lines, [10.0, 70.0, 90.0, 150.0, 170.0, 190.0]);
    let mut places = objects(&laid);
    places.sort_by(f32::total_cmp);
    assert_eq!(places, [40.0, 120.0]);
}

#[test]
fn a_paragraphs_objects_stay_where_one_of_them_moves_its_text() {
    // Its first object reaches 30 pt above the paragraph, at 70, and moves it to 110; the second,
    // 60 pt below the paragraph, stays at 130 too.
    let mut anchor = paragraph("Anchor", 0.0, 0.0);
    for y in [60.0, -30.0] {
        anchor.insert_object(0, object(468.0, 30.0, Anchor::Paragraph, y, Wrap::TopAndBottom), &Default::default()).unwrap();
    }
    let laid = laid(vec![paragraph("One", 0.0, 0.0), paragraph("Two", 0.0, 0.0), paragraph("Three", 0.0, 0.0), anchor, paragraph("After", 0.0, 0.0)]);
    let lines: Vec<f32> = tops(&laid).iter().map(|(top, _)| top.round()).collect();
    assert_eq!(lines, [10.0, 70.0, 90.0, 110.0, 160.0]);
    let mut places = objects(&laid);
    places.sort_by(f32::total_cmp);
    assert_eq!(places, [40.0, 130.0]);
}

#[test]
fn an_object_on_its_side_is_aligned_by_the_frame_it_stands_in() {
    // 100 by 40 pt, aligned to the right and the bottom of the margins: turned a quarter it stands
    // 40 pt wide and 100 pt tall there.
    let place = |degrees: f32| {
        let mut shape = object(100.0, 40.0, Anchor::Margin, 0.0, Wrap::InFrontOfText);
        if let InlineObject::Shape { float, .. } = &mut shape {
            float.h_rel = Anchor::Margin;
            (float.h_align, float.v_align) = (Some(FloatAlign::End), Some(FloatAlign::End));
            float.rot = degrees;
        }
        let mut anchor = paragraph("Anchor", 0.0, 0.0);
        anchor.insert_object(0, shape, &Default::default()).unwrap();
        let laid = laid(vec![anchor]);
        let found = laid.pages[0].items.iter().find_map(|item| if let Placed::Object { rect, .. } = item { Some(*rect) } else { None });
        let section = SectionProps::default();
        let rect = found.unwrap();
        (rect.right() - (section.page_width - section.margin_right), rect.bottom() - (section.page_height - section.margin_bottom))
    };
    let near = |place: (f32, f32), right: f32, bottom: f32| (place.0 - right).abs() < 0.01 && (place.1 - bottom).abs() < 0.01;
    for degrees in [0.0, 30.0, 180.0] {
        assert!(near(place(degrees), 0.0, 0.0), "{degrees}: {:?}", place(degrees));
    }
    for degrees in [60.0, 90.0, 270.0] {
        assert!(near(place(degrees), 30.0, -30.0), "{degrees}: {:?}", place(degrees));
    }
}

#[test]
fn an_object_placed_in_its_column_starts_beside_an_earlier_one() {
    // The first paragraph's object, 200 pt wide at the left edge, stands beside the second
    // paragraph's line too. An object of the second that counts from the column or the character
    // starts where that line does; one that counts from the margin or the page stays.
    let laid_with = |h_rel: Anchor, top: f32| {
        let mut first = paragraph("First", 0.0, 0.0);
        first.insert_object(0, object(200.0, 40.0, Anchor::Page, top, Wrap::Square), &Default::default()).unwrap();
        let mut second = paragraph("Second", 0.0, 0.0);
        let mut beside = object(50.0, 10.0, Anchor::Paragraph, 0.0, Wrap::InFrontOfText);
        if let InlineObject::Shape { float, .. } = &mut beside {
            (float.h_rel, float.x) = (h_rel, 9.0);
        }
        second.insert_object(0, beside, &Default::default()).unwrap();
        let laid = laid(vec![first, second]);
        let lefts: Vec<f32> =
            laid.pages[0].items.iter().filter_map(|item| if let Placed::Object { rect, .. } = item { Some(rect.x) } else { None }).collect();
        (lefts[1] - lefts[0], tops(&laid)[1].1)
    };
    for h_rel in [Anchor::Column, Anchor::Character] {
        let (left, line) = laid_with(h_rel, 10.0);
        assert!(line >= 200.0 && (left - line - 9.0).abs() < 0.01, "{h_rel:?}: the line starts at {line}, its object at {left}");
        let (left, line) = laid_with(h_rel, 300.0);
        assert!(line < 0.01 && (left - 9.0).abs() < 0.01, "{h_rel:?}, no object beside the line: {line}, {left}");
    }
    let (left, line) = laid_with(Anchor::Margin, 10.0);
    assert!(line >= 200.0 && (left - 9.0).abs() < 0.01, "from the margin: the line starts at {line}, its object at {left}");
}

#[test]
fn a_first_line_beside_an_object_keeps_its_indent() {
    // The object pushes the line to its right edge; the indent of the first line counts from there,
    // and the indent of the paragraph is taken by the object.
    let left = |first_line: f32, left: f32| {
        let mut text = paragraph("Text", 0.0, 0.0);
        (text.props.indent_first, text.props.indent_left) = (Some(first_line), Some(left));
        text.insert_object(0, object(200.0, 40.0, Anchor::Page, 10.0, Wrap::Square), &Default::default()).unwrap();
        tops(&laid(vec![text]))[0].1
    };
    let plain = left(0.0, 0.0);
    assert!(plain >= 200.0, "{plain}");
    assert!((left(24.0, 0.0) - plain - 24.0).abs() < 0.01, "a first-line indent: {} after {plain}", left(24.0, 0.0));
    assert!((left(0.0, 24.0) - plain).abs() < 0.01, "a paragraph indent: {} after {plain}", left(0.0, 24.0));
}

/// The tops of the lines of the second of two paragraphs, its lines kept together or not, and whether
/// each is beside an object 200 points wide from `y` on, `h` points high, of the first paragraph.
fn beside(keep: bool, y: f32, h: f32) -> Vec<(f32, bool)> {
    beside_one_of(0, keep, y, h)
}

/// [`beside`] with the object in paragraph `of`, the first or the third.
fn beside_one_of(of: usize, keep: bool, y: f32, h: f32) -> Vec<(f32, bool)> {
    let mut paragraphs = vec![paragraph("First", 0.0, 0.0), paragraph("One\nTwo\nThree", 0.0, 0.0), paragraph("Third", 0.0, 0.0)];
    paragraphs[of].insert_object(0, object(200.0, h, Anchor::Page, y, Wrap::Square), &Default::default()).unwrap();
    paragraphs[1].props.keep_lines = Some(keep);
    let laid = laid(paragraphs);
    let lines = laid.pages[0].items.iter().find_map(|item| match item {
        Placed::Lines { path, y, para, .. } if path.0[0] == 1 => {
            Some(para.lines.iter().map(|line| (y + line.top - para.lines[0].top, line.left >= 200.0)).collect())
        }
        _ => None,
    });
    lines.unwrap()
}

#[test]
fn a_paragraph_kept_together_has_all_its_lines_beside_an_object_or_none() {
    // It would start at 30, three lines of 20 points. Beside an object from 35 on it starts with it.
    assert_eq!(beside(false, 35.0, 100.0), [(30.0, true), (50.0, true), (70.0, true)]);
    assert_eq!(beside(true, 35.0, 100.0), [(35.0, true), (55.0, true), (75.0, true)]);
    // An object its second line is the first to reach: it starts with that line.
    assert_eq!(beside(false, 55.0, 100.0), [(30.0, false), (50.0, true), (70.0, true)]);
    assert_eq!(beside(true, 55.0, 100.0), [(50.0, true), (70.0, true), (90.0, true)]);
    // Too tall for what is left beside the object: it goes below as a whole.
    assert_eq!(beside(false, 30.0, 30.0), [(30.0, true), (50.0, true), (70.0, false)]);
    assert_eq!(beside(true, 30.0, 30.0), [(60.0, false), (80.0, false), (100.0, false)]);
    // Clear of the object nothing moves.
    assert_eq!(beside(true, 95.0, 30.0), beside(false, 95.0, 30.0));
}

#[test]
fn a_paragraph_kept_together_moves_for_an_object_of_a_later_one_too() {
    for (y, h) in [(35.0, 100.0), (55.0, 100.0), (30.0, 30.0), (95.0, 30.0)] {
        assert_eq!(beside_one_of(2, true, y, h), beside_one_of(0, true, y, h), "{y} {h}");
    }
}

#[test]
fn a_paragraph_kept_together_moves_for_an_object_its_space_after_reaches() {
    let first = |text: &str, keep: bool, y: f32| {
        let mut paragraphs = vec![paragraph("First", 0.0, 0.0), paragraph(text, 0.0, 12.0), paragraph("Third", 0.0, 0.0)];
        paragraphs[0].insert_object(0, object(200.0, 100.0, Anchor::Page, y, Wrap::Square), &Default::default()).unwrap();
        paragraphs[1].props.keep_lines = Some(keep);
        tops(&laid(paragraphs))[1]
    };
    // Its only line ends at 50, and its space after at 62: it starts with the object.
    assert_eq!(first("One", false, 55.0), (30.0, 200.0));
    assert_eq!(first("One", true, 55.0), (55.0, 200.0));
    assert_eq!(first("One", true, 65.0), (30.0, 0.0));
    // The last of three lines ends at 90: it starts there.
    assert_eq!(first("One\nTwo\nThree", false, 95.0), (30.0, 0.0));
    assert_eq!(first("One\nTwo\nThree", true, 95.0), (90.0, 200.0));
}

#[test]
fn a_table_cell_grows_to_hold_an_object_its_text_goes_around() {
    let height = |wrap: Wrap| {
        let mut paragraph = paragraph("Text", 0.0, 0.0);
        paragraph.insert_object(0, object(50.0, 100.0, Anchor::Paragraph, 5.0, wrap), &Default::default()).unwrap();
        let mut table = kition_doc_doc::Table::new(1, 1, 300.0);
        table.props.cell_insets = Some([0.0; 4]);
        table.props.style = None;
        table.rows[0].cells[0].blocks = vec![para_block(paragraph)];
        let mut doc = Document::from_text("After");
        doc.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        laid.pages[0].items.iter().find_map(|item| if let Placed::Cell { rect, .. } = item { Some(rect.h) } else { None }).unwrap()
    };
    assert!((height(Wrap::Square) - 105.0).abs() < 0.01, "{}", height(Wrap::Square));
    assert!((height(Wrap::InFrontOfText) - 20.0).abs() < 0.01, "{}", height(Wrap::InFrontOfText));
}
