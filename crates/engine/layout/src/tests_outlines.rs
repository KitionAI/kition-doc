//! Text around the outline of a floating object, tight against it or running through its gaps.
//! Lines are 20 points tall, on a page whose text starts 10 points down.
use super::*;
use kition_doc_doc::drawing::{DrawingKind, rect};
use kition_doc_doc::para::WrapPolygon;
use kition_doc_doc::props::{LineSpacing, ParaProps};

fn document(object: Option<(Wrap, f32, f32)>) -> Document {
    let mut paragraph = Paragraph::with_text(&"Some words of a longer text. ".repeat(40), Default::default());
    paragraph.props =
        ParaProps { line_spacing: Some(LineSpacing::Exactly(20.0)), space_before: Some(0.0), space_after: Some(0.0), ..Default::default() };
    if let Some((wrap, y, h)) = object {
        // Wider than high: its left side is at the text's left edge, down to a point at the right.
        let wrap_polygon = WrapPolygon::new(&[(0.0, 0.0), (0.0, 1.0), (1.0, 0.5)]);
        let mut shape = InlineObject::new_shape(DrawingKind::Shape, rect(), 200.0, h);
        if let InlineObject::Shape { float, .. } = &mut shape {
            *float = Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Page, y, wrap_polygon, ..Default::default() };
        }
        paragraph.insert_object(0, shape, &Default::default()).unwrap();
    }
    let mut doc = Document::new();
    doc.last_section.margin_top = 10.0;
    doc.body = vec![kition_doc_doc::para_block(paragraph)];
    doc
}

/// The top of each line on the page, and whether it starts beside the object.
fn lines(doc: &Document) -> Vec<(f32, bool)> {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let found = laid.pages[0].items.iter().find_map(|item| match item {
        Placed::Lines { y, para, .. } => Some(para.lines.iter().map(|line| (y + line.top - para.lines[0].top, line.left > 1.0)).collect()),
        _ => None,
    });
    found.unwrap()
}

/// How far the letters' height is inside a line: they stand in its middle.
fn pad() -> f32 {
    let mut doc = document(None);
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.line_spacing = Some(LineSpacing::Multiple(1.0));
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let height = laid.pages[0].items.iter().find_map(|item| if let Placed::Lines { para, .. } = item { Some(para.lines[0].height) } else { None });
    (20.0 - height.unwrap()) / 2.0
}

#[test]
fn text_runs_through_an_outline_that_starts_and_ends_inside_a_line() {
    let pad = pad();
    assert!(pad > 1.0, "{pad}");
    // The second line, from 30 to 50, and its letters: the outline is half a point inside them.
    let (top, height) = (30.0 + pad + 0.5, 19.0 - 2.0 * pad);
    assert_eq!(lines(&document(Some((Wrap::Through, top, height))))[1], (30.0, false));
    assert_eq!(lines(&document(Some((Wrap::Tight, top, height))))[1], (30.0, true));
    // One that goes on below them doesn't let them through.
    assert_eq!(lines(&document(Some((Wrap::Through, top, height + 1.0))))[1], (30.0, true));
}

#[test]
fn a_line_does_not_start_where_an_outline_text_runs_through_does() {
    let top = 30.0 + pad();
    let tops = |wrap: Wrap| lines(&document(Some((wrap, top, 100.0))))[..3].to_vec();
    assert_eq!(tops(Wrap::Tight), [(10.0, false), (30.0, true), (50.0, true)]);
    assert_eq!(tops(Wrap::Through), [(10.0, false), (50.0, true), (70.0, true)]);
}

#[test]
fn an_outline_of_a_frames_corners_that_leaves_one_out_is_not_the_frame() {
    // A triangle of three of the corners: lower down the lines start further to the right.
    let mut doc = document(Some((Wrap::Tight, 30.0, 100.0)));
    let triangle = WrapPolygon::new(&[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.0, 0.0)]);
    let paragraph = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    let Some(InlineObject::Shape { float, .. }) = paragraph.objects.first_mut() else { panic!() };
    float.wrap_polygon = triangle;
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let lefts: Vec<f32> = (laid.pages[0].items.iter())
        .find_map(|item| if let Placed::Lines { para, .. } = item { Some(para.lines.iter().map(|line| line.left).collect()) } else { None })
        .unwrap();
    assert!(lefts[0] < 1.0 && lefts[1..6].windows(2).all(|pair| pair[1] > pair[0] + 20.0), "{lefts:?}");
}
