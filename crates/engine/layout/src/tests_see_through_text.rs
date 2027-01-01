//! Text in a colour with an opacity: its letters are drawn at that opacity, art text's outlines too.
use super::*;
use crate::display::{DisplayOptions, Draw, page_display};
use kition_doc_doc::color::Color;
use kition_doc_doc::drawing::{DrawingKind, Geom};
use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::{CharProps, Rgb};

const GREY: Rgb = Rgb(0xC0, 0xC0, 0xC0);

fn half_grey() -> CharProps {
    CharProps { color: Some(Color { alpha: Some(0.5), ..GREY.into() }), ..Default::default() }
}

fn draws(doc: &Document) -> Vec<Draw> {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(doc, &laid.pages[0], &DisplayOptions::default())
}

#[test]
fn letters_in_a_see_through_colour_are_drawn_at_its_opacity() {
    let mut doc = Document::new();
    doc.body = vec![
        kition_doc_doc::para_block(Paragraph::with_text("Half", half_grey())),
        kition_doc_doc::para_block(Paragraph::with_text("Whole", Default::default())),
    ];
    let drawn: Vec<(String, f32)> =
        draws(&doc).into_iter().filter_map(|d| if let Draw::Glyphs { text, alpha, .. } = d { Some((text, alpha)) } else { None }).collect();
    assert_eq!(drawn, [("Half".to_owned(), 0.5), ("Whole".to_owned(), 1.0)]);
}

#[test]
fn art_texts_over_each_other_are_each_drawn_see_through() {
    // Two art texts in one place, as a header with two watermarks has them: both are drawn, each
    // half see-through, so the page is darker where they meet than under one of them.
    let mut doc = Document::new();
    let mut paragraph = Paragraph::with_text("", Default::default());
    for _ in 0..2 {
        let story = doc.add_part(kition_doc_doc::PartKind::TextBox, vec![kition_doc_doc::para_block(Paragraph::with_text("COPY", half_grey()))]);
        let mut art = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), 200.0, 80.0);
        if let InlineObject::Shape { story: own, warp, .. } = &mut art {
            (*own, *warp) = (Some(story), Some(Geom::preset("textPlain")));
        }
        paragraph.insert_object(0, art, &Default::default()).unwrap();
    }
    doc.body = vec![kition_doc_doc::para_block(paragraph)];
    fn outlines(draws: &[Draw], out: &mut Vec<(Rgb, f32)>) {
        for d in draws {
            match d {
                Draw::Path { segs, fill: Some(color), fill_alpha, .. } if !segs.is_empty() => out.push((*color, *fill_alpha)),
                Draw::Rotated { items, .. } | Draw::Turned { items, .. } | Draw::Clipped { items, .. } => outlines(items, out),
                _ => {}
            }
        }
    }
    let mut drawn = Vec::new();
    outlines(&draws(&doc), &mut drawn);
    assert_eq!(drawn, [(GREY, 0.5); 2]);
}

/// The box of the letters of plain art text 200 by 80 points, and that of its shape.
fn letters(text: &str, textpath: Option<&str>) -> ((f32, f32, f32, f32), Rect) {
    let mut doc = Document::new();
    let black = CharProps { color: Some(Rgb::BLACK.into()), ..Default::default() };
    let story = doc.add_part(kition_doc_doc::PartKind::TextBox, vec![kition_doc_doc::para_block(Paragraph::with_text(text, black))]);
    let mut art = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), 200.0, 80.0);
    if let InlineObject::Shape { story: own, warp, vml, text, .. } = &mut art {
        (*own, *warp) = (Some(story), Some(Geom::preset("textPlain")));
        *text = Some(kition_doc_doc::graphic::TextFrame { insets: [0.0; 4], ..Default::default() });
        *vml = textpath.map(|xml| Arc::new(kition_doc_doc::graphic::Embedded { xml: xml.into(), refs: Vec::new() }));
    }
    let mut paragraph = Paragraph::with_text("", Default::default());
    paragraph.insert_object(0, art, &Default::default()).unwrap();
    doc.body = vec![kition_doc_doc::para_block(paragraph)];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let frame = laid.pages[0].items.iter().find_map(|item| if let Placed::Warp { rect, .. } = item { Some(*rect) } else { None }).unwrap();
    fn boxes(draws: &[Draw], out: &mut Vec<kurbo::Rect>) {
        for draw in draws {
            match draw {
                Draw::Path { segs, .. } if !segs.is_empty() => out.push(kurbo::Shape::bounding_box(&crate::display::seg_path(segs))),
                Draw::Rotated { items, .. } | Draw::Turned { items, .. } | Draw::Clipped { items, .. } => boxes(items, out),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    boxes(&page_display(&doc, &laid.pages[0], &DisplayOptions::default()), &mut found);
    let ink = found.into_iter().reduce(|a, b| a.union(b)).unwrap();
    ((ink.x0 as f32, ink.y0 as f32, ink.x1 as f32, ink.y1 as f32), frame)
}

#[test]
fn plain_art_text_keeps_the_sides_of_its_letters() {
    // An "H" has blank sides: they are part of the width the text fills. Its height is its ink's.
    let ((x0, y0, x1, y1), frame) = letters("H", None);
    let (left, right) = (x0 - frame.x, frame.right() - x1);
    assert!(left > 5.0 && right > 5.0 && (left - right).abs() < 3.0, "{left} and {right}");
    assert!((y0 - frame.y).abs() < 0.1 && (frame.bottom() - y1).abs() < 0.1, "{y0} to {y1} in {frame:?}");
}

#[test]
fn a_text_path_keeps_the_room_of_its_lines_unless_it_is_trimmed() {
    let path = |trim: &str| format!(r#"<v:shape><v:textpath style="v-text-kern:t"{trim} string="H"/></v:shape>"#);
    for (xml, kept) in [(path(""), true), (path(r#" trim="f""#), true), (path(r#" trim="t""#), false)] {
        let ((_, y0, _, y1), frame) = letters("H", Some(&xml));
        let (above, below) = (y0 - frame.y, frame.bottom() - y1);
        // More room below the letters than above them.
        assert_eq!(above > 1.0 && below > above, kept, "{xml}: {above} and {below}");
        assert_eq!(above < 0.1 && below < 0.1, !kept, "{xml}: {above} and {below}");
    }
}

#[test]
fn art_text_that_does_not_wrap_fills_a_shape_as_wide_as_its_line() {
    use kition_doc_doc::graphic::TextFrame;
    use kition_doc_doc::para::{Anchor, Float, Wrap};
    // Shapes 144 and 30 points wide and 90 tall, 20 points from the column's edge.
    let place = |words: &str, width: f32, bent: bool, frame: TextFrame| {
        let mut doc = Document::new();
        let size = CharProps { size: Some(40.0), ..Default::default() };
        let story = doc.add_part(kition_doc_doc::PartKind::TextBox, vec![kition_doc_doc::para_block(Paragraph::with_text(words, size))]);
        let mut art = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), width, 90.0);
        if let InlineObject::Shape { story: own, warp, text, float, .. } = &mut art {
            (*own, *warp, *text) = (Some(story), bent.then(|| Geom::preset("textInflate")), Some(frame));
            *float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 20.0, ..Default::default() };
        }
        let mut paragraph = Paragraph::with_text("", Default::default());
        paragraph.insert_object(0, art, &Default::default()).unwrap();
        doc.body = vec![kition_doc_doc::para_block(paragraph)];
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let left = doc.last_section.margin_left;
        laid.pages[0]
            .items
            .iter()
            .find_map(|item| if let Placed::Object { rect, .. } = item { Some((rect.x - left, rect.w, rect.h)) } else { None })
            .unwrap()
    };
    let unwrapped = TextFrame { wrap: false, ..Default::default() };
    let (x, wide, tall) = place("A LONG LINE OF ART", 144.0, true, unwrapped.clone());
    assert!(x == 20.0 && wide > 300.0 && tall == 90.0, "{x} {wide} {tall}");
    // As wide whatever width its shape was given, and narrower than one given too much.
    assert_eq!(place("A LONG LINE OF ART", 30.0, true, unwrapped.clone()), (x, wide, tall));
    let (_, narrow, _) = place("A", 144.0, true, unwrapped.clone());
    assert!((15.0..60.0).contains(&narrow), "{narrow}");
    // Wrapped art text keeps the shape's width, and so does text that isn't bent.
    assert_eq!(place("A LONG LINE OF ART", 144.0, true, TextFrame::default()).1, 144.0);
    assert_eq!(place("A LONG LINE OF ART", 144.0, false, unwrapped).1, 144.0);
}
