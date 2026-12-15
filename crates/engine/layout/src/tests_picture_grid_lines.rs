//! On a line grid, a line holding only pictures is rounded up to whole rows with its pictures in
//! the middle of the rows, and nothing below them: the room the rows add below the pictures may
//! reach into the bottom margin.
use super::*;
use kition_doc_doc::para::InlineObject;

const PITCH: f32 = 15.6;

fn picture(h: f32) -> InlineObject {
    InlineObject::Shape {
        kind: kition_doc_doc::drawing::DrawingKind::Shape,
        w: 180.0,
        h,
        float: Default::default(),
        story: None,
        geometry: kition_doc_doc::drawing::Geom::preset("rect"),
        fill: kition_doc_doc::drawing::Fill::None,
        stroke: kition_doc_doc::drawing::no_line(1.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    }
}

/// `count` paragraphs without space after, each one picture `h` points tall, on a 15.6 pt grid, with
/// `body` points between the top and bottom margins.
fn pictures(count: usize, h: f32, body: f32) -> Document {
    let mut d = Document::from_text(&vec![""; count].join("\n"));
    d.last_section.grid = Some(kition_doc_doc::section::DocumentGrid { kind: Some("lines".into()), line_pitch: Some(312), char_space: None });
    d.last_section.margin_top = 72.0;
    d.last_section.margin_bottom = 72.0;
    d.last_section.page_height = 144.0 + body;
    for index in 0..count {
        if let Some(Block::Para(p)) = d.body.get_mut(index).map(Arc::make_mut) {
            p.props.space_after = Some(0.0);
            p.insert_object(0, picture(h), &Default::default()).unwrap();
        }
    }
    d
}

fn pages_of_paragraphs(doc: &Document) -> Vec<usize> {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let mut pages = Vec::new();
    for (page, items) in laid.pages.iter().enumerate() {
        for item in &items.items {
            if matches!(item, Placed::Lines { .. }) {
                pages.push(page);
            }
        }
    }
    pages
}

#[test]
fn a_line_of_only_pictures_has_its_pictures_in_the_middle_of_its_rows() {
    // 162.7 pt of pictures takes 11 rows (171.6 pt); the 8.9 pt left over is shared above and
    // below them, the font's descent below the baseline adding nothing.
    let d = pictures(1, 162.7, 600.0);
    let laid = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let line = &para.lines[0];
    assert!((line.height - 11.0 * PITCH).abs() < 0.01, "{}", line.height);
    let expected = 162.7 + (11.0 * PITCH - 162.7) / 2.0;
    assert!((line.baseline - line.top - expected).abs() < 0.01, "baseline {} below the top, not {expected}", line.baseline - line.top);
}

#[test]
fn the_room_below_a_line_of_pictures_may_reach_into_the_bottom_margin() {
    // Two 162.7 pt picture lines, 171.6 pt each. The second's pictures end 171.6 + 4.45 + 162.7 =
    // 338.75 pt below the top: with 339.5 pt of body both lines stay on the first page, though the
    // second's rows end at 343.2 pt; with 336 pt the second moves to the next page.
    assert_eq!(pages_of_paragraphs(&pictures(2, 162.7, 339.5)), vec![0, 0]);
    assert_eq!(pages_of_paragraphs(&pictures(2, 162.7, 336.0)), vec![0, 1]);
}
