//! The margins of a text box: they are from the inner edge of its border, which is half inside it.
use super::*;
use kition_doc_doc::drawing::{DrawingKind, no_line, rect, solid_line};
use kition_doc_doc::graphic::{TextFrame, VerticalAlign};
use kition_doc_doc::props::{LineSpacing, ParaProps, Rgb};

/// A text box 200 by 80 points with one line of 20 points in it, its margins 4 points, and the place
/// of its text in it and its height.
fn place(stroke: kition_doc_doc::drawing::Line, resize: bool) -> (f32, f32, f32) {
    let mut line = Paragraph::with_text("Text", Default::default());
    line.props = ParaProps { line_spacing: Some(LineSpacing::Exactly(20.0)), space_before: Some(0.0), space_after: Some(0.0), ..Default::default() };
    let mut doc = Document::new();
    let story = doc.add_part(kition_doc_doc::PartKind::TextBox, vec![kition_doc_doc::para_block(line)]);
    let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 200.0, 80.0);
    if let InlineObject::Shape { story: own, text, stroke: border, float, .. } = &mut shape {
        *own = Some(story);
        *float = Float { wrap: Wrap::TopAndBottom, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, ..Default::default() };
        *border = stroke;
        *text = Some(TextFrame { vertical_align: VerticalAlign::Top, insets: [4.0; 4], wrap: true, resize, direction: None, upright: false });
    }
    let mut anchor = Paragraph::with_text("", Default::default());
    anchor.insert_object(0, shape, &Default::default()).unwrap();
    doc.body = vec![kition_doc_doc::para_block(anchor)];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let items = &laid.pages[0].items;
    let frame = items.iter().find_map(|item| if let Placed::Object { rect, .. } = item { Some(*rect) } else { None }).unwrap();
    let text = items.iter().find_map(|item| match item {
        Placed::Lines { x, y, para, .. } if para.text_len == 4 => Some((x + para.lines[0].left, *y)),
        _ => None,
    });
    let (x, y) = text.unwrap();
    (x - frame.x, y - frame.y, frame.h)
}

#[track_caller]
fn assert_place(found: (f32, f32, f32), expected: (f32, f32, f32)) {
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    assert!(near(found.0, expected.0) && near(found.1, expected.1) && near(found.2, expected.2), "{found:?}, not {expected:?}");
}

#[test]
fn a_text_boxs_margins_are_from_the_inner_edge_of_its_border() {
    assert_place(place(solid_line(Rgb::BLACK.into(), 6.0), false), (7.0, 7.0, 80.0));
    assert_place(place(kition_doc_doc::drawing::Line::none(), false), (4.0, 4.0, 80.0));
    // A border that is not drawn keeps its room, if it has a width.
    assert_place(place(no_line(6.0), false), (7.0, 7.0, 80.0));
}

#[test]
fn a_box_as_high_as_its_text_has_room_for_its_border() {
    assert_place(place(kition_doc_doc::drawing::Line::none(), true), (4.0, 4.0, 28.0));
    assert_place(place(solid_line(Rgb::BLACK.into(), 6.0), true), (7.0, 7.0, 34.0));
}
