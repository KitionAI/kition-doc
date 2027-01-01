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
fn a_line_pushed_to_the_foot_of_a_page_keeps_the_space_before_it_or_moves_on() {
    // The paragraph's line and the space after it have no room above its object, 30 pt below its top.
    // Below it `left` points are left on the page under the line. The page of the line, and how far
    // below the object it is.
    let pushed = |space: f32, left: f32| {
        let mut first = paragraph("First", 0.0, space);
        first.props.line_spacing = Some(LineSpacing::Exactly(560.0 - left - space));
        let mut second = paragraph("Second", 0.0, 14.0);
        second.insert_object(0, object(468.0, 100.0, Anchor::Paragraph, 30.0, Wrap::TopAndBottom), &Default::default()).unwrap();
        let laid = laid(vec![first, second]);
        let line = laid.pages.iter().enumerate().find_map(|(page, of)| {
            of.items.iter().find_map(|item| match item {
                Placed::Lines { path, y, .. } if *path == Path::top(1) => Some((page, *y)),
                _ => None,
            })
        });
        let (page, top) = line.unwrap();
        (page, if page == 0 { (top - (700.0 - left)).round() } else { 0.0 })
    };
    // With room for the space after it, it is right below the object.
    assert_eq!((pushed(8.0, 14.0), pushed(20.0, 14.0)), ((0, 0.0), (0, 0.0)));
    // Without, the space after the paragraph before is above it, and has to have room.
    assert_eq!((pushed(8.0, 10.0), pushed(8.0, 6.0)), ((0, 8.0), (1, 0.0)));
    assert_eq!(pushed(0.0, 6.0), (0, 0.0));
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
fn an_object_placed_already_stays_where_a_later_one_moves_its_text() {
    // The object of the second paragraph is 30 pt below it, at 60. The fourth paragraph's, at the top
    // of the page and 150 pt tall, moves all the text below it.
    let places = |wrap: Wrap| {
        let paragraphs = (0..5).map(|index| {
            let mut paragraph = paragraph("Text", 0.0, 0.0);
            match index {
                1 => paragraph.insert_object(0, object(200.0, 60.0, Anchor::Paragraph, 30.0, wrap), &Default::default()).unwrap(),
                3 => paragraph.insert_object(0, object(210.0, 150.0, Anchor::Page, 10.0, Wrap::TopAndBottom), &Default::default()).unwrap(),
                _ => {}
            }
            paragraph
        });
        let laid = laid(paragraphs.collect());
        let lines: Vec<f32> = tops(&laid).iter().map(|(top, _)| top.round()).collect();
        let mut places: Vec<f32> = objects(&laid).iter().map(|top| top.round()).collect();
        places.sort_by(f32::total_cmp);
        (lines, places)
    };
    let below = vec![160.0, 180.0, 200.0, 220.0, 240.0];
    assert_eq!(places(Wrap::TopAndBottom), (below.clone(), vec![10.0, 60.0]));
    assert_eq!(places(Wrap::Square), (below.clone(), vec![10.0, 60.0]));
    // One that no text goes around moves with its paragraph.
    assert_eq!(places(Wrap::InFrontOfText), (below, vec![10.0, 210.0]));
}

#[test]
fn an_object_that_leaves_its_paragraph_no_room_is_on_the_next_page_with_it() {
    // 25 lines, and a paragraph whose object at the top of the page is 250 pt tall: below it there
    // is room for 23 lines. The lines stay, and the paragraph starts the next page with its object.
    let paragraphs = (0..27).map(|index| {
        let mut paragraph = paragraph("Text", 0.0, 0.0);
        if index == 25 {
            paragraph.insert_object(0, object(468.0, 250.0, Anchor::Page, 10.0, Wrap::TopAndBottom), &Default::default()).unwrap();
        }
        paragraph
    });
    let mut laid = laid(paragraphs.collect());
    assert_eq!(laid.pages.len(), 2);
    let lines: Vec<f32> = tops(&laid).iter().map(|(top, _)| top.round()).collect();
    assert_eq!(lines, (0..25).map(|line| 10.0 + 20.0 * line as f32).collect::<Vec<_>>());
    assert!(objects(&laid).is_empty());
    laid.pages.remove(0);
    let lines: Vec<f32> = tops(&laid).iter().map(|(top, _)| top.round()).collect();
    assert_eq!((lines, objects(&laid)), (vec![260.0, 280.0], vec![10.0]));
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
fn an_object_many_times_the_size_of_its_page_keeps_its_size() {
    // A watermark picture in the middle of the page reaches as far past each side of it.
    let (w, h) = (9200.0, 20_400.0);
    let mut shape = object(w, h, Anchor::Page, 0.0, Wrap::BehindText);
    if let InlineObject::Shape { float, .. } = &mut shape {
        float.h_rel = Anchor::Page;
        (float.h_align, float.v_align) = (Some(FloatAlign::Center), Some(FloatAlign::Center));
    }
    let mut anchor = paragraph("Anchor", 0.0, 0.0);
    anchor.insert_object(0, shape, &Default::default()).unwrap();
    let laid = laid(vec![anchor]);
    let rect = laid.pages[0].items.iter().find_map(|item| if let Placed::Object { rect, .. } = item { Some(*rect) } else { None }).unwrap();
    let section = SectionProps::default();
    assert_eq!((rect.w, rect.h), (w, h));
    assert!((rect.x - (section.page_width - w) / 2.0).abs() < 0.01 && (rect.y - (section.page_height - h) / 2.0).abs() < 0.01, "{rect:?}");
}

#[test]
fn an_object_is_aligned_with_the_room_it_takes_past_its_frame() {
    // 100 by 40 pt, aligned to the right and the bottom of the margins: turned a quarter it stands
    // 40 pt wide and 100 pt tall there. How far its frame is past each of them.
    let place = |degrees: f32, effect: [f32; 4]| {
        let mut shape = object(100.0, 40.0, Anchor::Margin, 0.0, Wrap::InFrontOfText);
        if let InlineObject::Shape { float, .. } = &mut shape {
            float.h_rel = Anchor::Margin;
            (float.h_align, float.v_align) = (Some(FloatAlign::End), Some(FloatAlign::End));
            (float.rot, float.effect) = (degrees, effect);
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
    for degrees in [0.0, 180.0] {
        assert!(near(place(degrees, [0.0; 4]), 0.0, 0.0), "{degrees}: {:?}", place(degrees, [0.0; 4]));
    }
    for degrees in [90.0, 270.0] {
        assert!(near(place(degrees, [0.0; 4]), 30.0, -30.0), "{degrees}: {:?}", place(degrees, [0.0; 4]));
    }
    // Turned less, its bounds: half of them is 49.5 each way.
    let (right, bottom) = place(45.0, [0.0; 4]);
    assert!(near((right, bottom), 50.0 - 49.4975, 20.0 - 49.4975), "{right} {bottom}");
    // The room for its effects to the right of it and below it.
    assert!(near(place(0.0, [1.0, 2.0, 3.0, 4.0]), -3.0, -4.0));
    assert!(near(place(90.0, [1.0, 2.0, 3.0, 4.0]), 27.0, -34.0));
    // A file that gives no room has it aligned by its frame, upright or on its side.
    assert!(near(place(30.0, [-1584.0; 4]), 0.0, 0.0));
    assert!(near(place(60.0, [-1584.0; 4]), 30.0, -30.0));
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

#[test]
fn the_body_goes_around_the_objects_of_headers_and_footers() {
    // A page whose text starts 100 points down, with the header's (or the footer's) text 30 points from
    // its edge, and an object at the left of the margins, 150 points down the page, that reaches
    // over two of the body's lines.
    let place = |part: kition_doc_doc::PartKind, wrap: Wrap| {
        let mut anchor = paragraph("Letterhead", 0.0, 0.0);
        let mut shape = object(90.0, 30.0, Anchor::Page, 150.0, wrap);
        if let InlineObject::Shape { float, .. } = &mut shape {
            float.dist = 6.0;
        }
        anchor.insert_object(0, shape, &Default::default()).unwrap();
        let mut doc = Document::new();
        let id = doc.add_part(part, vec![para_block(anchor)]);
        let section = &mut doc.last_section;
        (section.margin_top, section.header, section.footer) = (100.0, 30.0, 30.0);
        match part {
            kition_doc_doc::PartKind::Header => section.headers.default = Some(id),
            _ => section.footers.default = Some(id),
        }
        doc.body = (0..60).map(|i| para_block(paragraph(&format!("Line {i}"), 0.0, 0.0))).collect();
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let second = laid.pages[1].items.iter().find_map(|item| match item {
            Placed::Lines { path, .. } => path.0.first().copied(),
            _ => None,
        });
        (tops(&laid).into_iter().take(6).collect::<Vec<_>>(), second)
    };
    let beside = vec![(100.0, 0.0), (120.0, 0.0), (140.0, 96.0), (160.0, 96.0), (180.0, 0.0), (200.0, 0.0)];
    for part in [kition_doc_doc::PartKind::Header, kition_doc_doc::PartKind::Footer] {
        assert_eq!(place(part, Wrap::Square).0, beside, "{part:?}");
        assert_eq!(place(part, Wrap::TopAndBottom).0[1..4], [(120.0, 0.0), (180.0, 0.0), (200.0, 0.0)], "{part:?}");
        // Under or over the text it is in nobody's way.
        for wrap in [Wrap::BehindText, Wrap::InFrontOfText] {
            assert_eq!(place(part, wrap).0[1..4], [(120.0, 0.0), (140.0, 0.0), (160.0, 0.0)], "{part:?}");
        }
    }
    // Two lines fewer fit on the page where the text goes below the object.
    let lines = |wrap| place(kition_doc_doc::PartKind::Header, wrap).1.unwrap();
    assert_eq!(lines(Wrap::BehindText) - lines(Wrap::TopAndBottom), 2);
}

/// A paragraph that goes on over pages goes around the header's object on each of them, and has all its text.
#[test]
fn the_rest_of_a_paragraph_goes_around_the_objects_of_its_page() {
    let lay = |y: f32, wrap: Wrap, columns: u32| {
        let mut anchor = paragraph("Letterhead", 0.0, 0.0);
        anchor.insert_object(0, object(90.0, 30.0, Anchor::Page, y, wrap), &Default::default()).unwrap();
        let mut doc = Document::new();
        let id = doc.add_part(kition_doc_doc::PartKind::Header, vec![para_block(anchor)]);
        let section = &mut doc.last_section;
        (section.margin_top, section.header, section.headers.default) = (100.0, 30.0, Some(id));
        section.columns.count = columns;
        doc.body = vec![para_block(paragraph(&"One line after the other. ".repeat(500), 0.0, 0.0))];
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        // Of each page, the top and the left edge of its lines, and the text they have.
        let mut pages = Vec::new();
        for page in &laid.pages {
            let (mut lines, mut text) = (Vec::new(), Vec::new());
            for item in &page.items {
                let Placed::Lines { story: StoryRef::Body, x, y, para, l0, l1, .. } = item else { continue };
                let first = &para.lines[*l0];
                lines.extend(para.lines[*l0..*l1].iter().map(|line| (y + line.top - first.top, x + line.left)));
                text.push((first.c0, para.lines[l1 - 1].c1));
            }
            pages.push((lines, text));
        }
        pages
    };
    let all = |pages: &[(Vec<(f32, f32)>, Vec<(usize, usize)>)]| {
        let pieces: Vec<(usize, usize)> = pages.iter().flat_map(|page| page.1.clone()).collect();
        assert!(pieces[0].0 == 0 && pieces.windows(2).all(|two| two[0].1 == two[1].0), "{pieces:?}");
        pieces[pieces.len() - 1].1
    };
    let plain = lay(140.0, Wrap::BehindText, 1);
    let (margin, whole) = (plain[0].0[0].1, all(&plain));
    for (y, wrap) in [(140.0, Wrap::Square), (100.0, Wrap::Square), (100.0, Wrap::TopAndBottom)] {
        let pages = lay(y, wrap, 1);
        assert!(pages.len() > 2 && all(&pages) == whole, "{wrap:?}");
        for (lines, _) in &pages[..pages.len() - 1] {
            let beside: Vec<f32> = lines.iter().filter(|(_, x)| *x > margin + 80.0).map(|(top, _)| *top).collect();
            if wrap == Wrap::Square {
                assert_eq!(beside, [y, y + 20.0], "{lines:?}");
            } else {
                assert!(beside.is_empty() && lines[0].0 == 130.0, "{lines:?}");
            }
        }
    }
    // In two columns the one at the other side is free of it.
    let pages = lay(140.0, Wrap::Square, 2);
    assert!(all(&pages) == whole);
    for (lines, _) in &pages[..pages.len() - 1] {
        let of = |left: bool| lines.iter().filter(|(_, x)| (*x < 300.0) == left).map(|(_, x)| *x).collect::<Vec<f32>>();
        let moved = |xs: &[f32]| xs.iter().filter(|x| **x > xs[0] + 1.0).count();
        assert_eq!((moved(&of(true)), moved(&of(false))), (2, 0), "{lines:?}");
    }
}

/// Lines lower than the paragraph's mark keep clear of the next page's objects by their own height: none is
/// beside one it meets, and the first under one starts where that ends.
#[test]
fn the_rest_of_a_paragraph_with_a_taller_mark_goes_around_the_objects_of_its_page() {
    let lay = |wrap: Wrap| {
        let mut anchor = paragraph("Letterhead", 0.0, 0.0);
        anchor.insert_object(0, object(90.0, 30.0, Anchor::Page, 100.0, wrap), &Default::default()).unwrap();
        let mut body = Paragraph::with_text(&"One line after the other. ".repeat(600), CharProps { size: Some(10.0), ..Default::default() });
        body.mark = CharProps { size: Some(24.0), ..Default::default() };
        let mut doc = Document::new();
        let id = doc.add_part(kition_doc_doc::PartKind::Header, vec![para_block(anchor)]);
        let section = &mut doc.last_section;
        (section.margin_top, section.header, section.headers.default) = (100.0, 30.0, Some(id));
        doc.body = vec![para_block(body)];
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let lines = |page: &Page| -> Vec<(f32, f32, f32)> {
            let placed = page.items.iter().filter_map(|item| match item {
                Placed::Lines { story: StoryRef::Body, y, para, l0, l1, .. } => {
                    let lines = &para.lines[*l0..*l1];
                    // (The first line of a piece stands at its `y`, or below it where an object pushes it down.)
                    Some(lines.iter().map(|line| (y + line.top - lines[0].top, line.height, line.left)).collect::<Vec<_>>())
                }
                _ => None,
            });
            placed.flatten().collect()
        };
        laid.pages.iter().map(lines).collect::<Vec<_>>()
    };
    let pages = lay(Wrap::Square);
    assert!(pages.len() > 2);
    for lines in &pages {
        assert!(lines[0].0 == 100.0 && lines[0].2 >= 90.0, "{lines:?}");
        assert!(lines.iter().all(|(top, _, left)| *left >= 90.0 || *top >= 130.0), "{lines:?}");
    }
    let pages = lay(Wrap::TopAndBottom);
    assert!(pages.len() > 2 && pages.iter().all(|lines| lines[0].0 == 130.0), "{:?}", pages.iter().map(|lines| lines[0]).collect::<Vec<_>>());
}

/// A paragraph as long as a book is not laid out anew for each of its pages.
#[test]
fn a_very_long_paragraph_is_laid_out_a_bounded_number_of_times() {
    let mut anchor = paragraph("Letterhead", 0.0, 0.0);
    anchor.insert_object(0, object(90.0, 30.0, Anchor::Page, 100.0, Wrap::Square), &Default::default()).unwrap();
    let mut doc = Document::new();
    let id = doc.add_part(kition_doc_doc::PartKind::Header, vec![para_block(anchor)]);
    (doc.last_section.margin_top, doc.last_section.headers.default) = (100.0, Some(id));
    doc.body = vec![para_block(paragraph(&"One line after the other. ".repeat(6000), 0.0, 0.0))];
    let mut cache = LayoutCache::new();
    let pages = layout(&doc, &mut cache, &LayoutOptions::default()).pages.len();
    // 156,000 characters: the paragraph three times more, and the header.
    assert!(pages > 40 && cache.misses < 10, "{pages} pages, {} layouts", cache.misses);
}

/// An object that may not overlap one as large as the page is where it is put, not below the page.
#[test]
fn an_object_that_may_not_overlap_stays_on_its_page() {
    let top = |height: f32| {
        let mut anchor = paragraph("Title", 0.0, 0.0);
        let mut page = object(595.0, height, Anchor::Page, 0.0, Wrap::BehindText);
        let mut title = object(200.0, 80.0, Anchor::Page, 100.0, Wrap::InFrontOfText);
        for (shape, apart) in [(&mut page, false), (&mut title, true)] {
            if let InlineObject::Shape { float, .. } = shape {
                (float.keep_apart, float.h_rel) = (apart, Anchor::Page);
            }
        }
        // The page's object is the first of the two in the paragraph.
        anchor.insert_object(0, title, &Default::default()).unwrap();
        anchor.insert_object(0, page, &Default::default()).unwrap();
        let laid = laid(vec![anchor]);
        let tops = laid.pages[0].items.iter().filter_map(|item| match item {
            Placed::Shape { rect, .. } if rect.w == 200.0 => Some(rect.y),
            _ => None,
        });
        tops.collect::<Vec<_>>()
    };
    let height = Document::new().last_section.page_height;
    assert_eq!(top(height), [100.0]);
    assert_eq!(top(height - 50.0), [100.0]);
    // Where there is room below, it stands there.
    assert_eq!(top(300.0), [300.0]);
}

/// Two objects that may not overlap each other do not, over one as large as the page too.
#[test]
fn objects_that_may_not_overlap_are_apart_over_one_as_large_as_the_page() {
    let mut anchor = paragraph("Title", 0.0, 0.0);
    let height = Document::new().last_section.page_height;
    let boxes = [(200.0, 80.0, Wrap::InFrontOfText, true), (400.0, 60.0, Wrap::InFrontOfText, true), (595.0, height, Wrap::BehindText, false)];
    for (w, h, wrap, apart) in boxes {
        let mut shape = object(w, h, Anchor::Page, if apart { 100.0 } else { 0.0 }, wrap);
        if let InlineObject::Shape { float, .. } = &mut shape {
            (float.keep_apart, float.h_rel) = (apart, Anchor::Page);
        }
        anchor.insert_object(0, shape, &Default::default()).unwrap();
    }
    let laid = laid(vec![anchor]);
    let top = |width: f32| {
        laid.pages[0].items.iter().find_map(|item| match item {
            Placed::Shape { rect, .. } if rect.w == width => Some(rect.y),
            _ => None,
        })
    };
    // The one that comes first in the paragraph stays, the other one is below it.
    assert_eq!((top(400.0), top(200.0)), (Some(100.0), Some(160.0)));
}

#[test]
fn an_object_below_the_body_moves_no_line_of_the_next_page() {
    // One paragraph that goes on over the page, and an object at the left of the footer, below the
    // body's last line: the lines that do not fit any more are laid at the top of the next page.
    let mut anchor = paragraph("Page", 0.0, 0.0);
    anchor.insert_object(0, object(90.0, 60.0, Anchor::Paragraph, 5.0, Wrap::Square), &Default::default()).unwrap();
    let mut doc = Document::new();
    let id = doc.add_part(kition_doc_doc::PartKind::Footer, vec![para_block(anchor)]);
    doc.last_section.footers.default = Some(id);
    doc.body = vec![para_block(paragraph(&"One line after the other. ".repeat(200), 0.0, 0.0))];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!(laid.pages.len(), 2);
    for page in &laid.pages {
        for item in &page.items {
            let Placed::Lines { para, l0, l1, .. } = item else { continue };
            assert!(para.lines[*l0..*l1].iter().all(|line| line.left == 0.0));
        }
    }
}

#[test]
fn a_section_starts_below_the_header_it_takes_over() {
    // The first section's header is taller than the margin above its text; the second has no header of
    // its own, and shows the first's.
    let mut doc = Document::new();
    let header = (0..6).map(|i| para_block(paragraph(&format!("Header {i}"), 0.0, 0.0))).collect::<Vec<_>>();
    let id = doc.add_part(kition_doc_doc::PartKind::Header, header);
    (doc.last_section.margin_top, doc.last_section.header) = (60.0, 30.0);
    let mut first = doc.last_section.clone();
    first.headers.default = Some(id);
    let mut end = paragraph("The first section", 0.0, 0.0);
    end.section = Some(Box::new(first));
    doc.body = vec![para_block(end), para_block(paragraph("The second", 0.0, 0.0))];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let top = |page: &Page| page.items.iter().find_map(|item| if let Placed::Lines { y, .. } = item { Some(*y) } else { None });
    assert_eq!(laid.pages.iter().map(top).collect::<Vec<_>>(), [Some(150.0), Some(150.0)]);
}
