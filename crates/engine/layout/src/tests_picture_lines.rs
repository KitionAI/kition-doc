//! Off a line grid, a line holding pictures takes their room and its text's: pictures alone have
//! nothing below them, and a multiple adds its share of the text's height, never of a picture's.
use super::*;
use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::LineSpacing;

fn picture(h: f32) -> InlineObject {
    InlineObject::Shape {
        kind: kition_doc_doc::drawing::DrawingKind::Shape,
        w: 90.0,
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

/// The first line of a paragraph of one picture `h` points tall and then `text`: its height, how
/// far down its baseline is, and its font's ascent and descent.
fn line(h: f32, text: &str, spacing: LineSpacing) -> (f32, f32, f32, f32) {
    let mut d = Document::from_text(text);
    let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.props.line_spacing = Some(spacing);
    p.insert_object(0, picture(h), &Default::default()).unwrap();
    let laid = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let (line, style) = (&para.lines[0], &para.styles[0]);
    (line.height, line.baseline - line.top, style.ascent, style.descent)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn picture_line_of_only_pictures_has_nothing_below_them() {
    let (height, baseline, ..) = line(144.0, "", LineSpacing::Multiple(1.0));
    assert!(near(height, 144.0) && near(baseline, 144.0), "{height}, its pictures standing at {baseline}");
    // A picture lower than the line's mark leaves the line as tall as the mark.
    let (height, _, ascent, descent) = line(2.0, "", LineSpacing::Multiple(1.0));
    assert!(near(height, ascent + descent), "{height}, not {}", ascent + descent);
}

#[test]
fn picture_line_takes_a_multiples_share_of_the_text_height() {
    for multiple in [0.8, 1.15, 1.5, 2.0] {
        let (height, baseline, ascent, descent) = line(144.0, "", LineSpacing::Multiple(multiple));
        let expected = 144.0 + (ascent + descent) * (multiple - 1.0);
        assert!(near(height, expected), "{multiple}: {height}, not {expected}");
        assert!(near(baseline, height.min(144.0)), "{multiple}: the pictures stand at {baseline} of {height}");
    }
}

#[test]
fn picture_line_with_text_has_the_texts_descent_below() {
    for (multiple, more) in [(1.0, 0.0), (1.5, 0.5)] {
        let (height, baseline, ascent, descent) = line(144.0, " beside", LineSpacing::Multiple(multiple));
        let expected = 144.0 + descent + (ascent + descent) * more;
        assert!(near(height, expected) && near(baseline, 144.0), "{multiple}: {height}, not {expected}; baseline {baseline}");
    }
}

#[test]
fn picture_line_at_least_so_tall_is_no_taller_than_its_pictures() {
    let (height, ..) = line(144.0, "", LineSpacing::AtLeast(40.0));
    assert!(near(height, 144.0), "{height}");
    let (height, baseline, ..) = line(30.0, "", LineSpacing::AtLeast(40.0));
    assert!(near(height, 40.0) && near(baseline, 40.0), "{height}, its pictures standing at {baseline}");
}

/// The frames of the objects on the first page.
fn frames(doc: &Document) -> Vec<(f32, f32)> {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let objects = laid.pages[0].items.iter().filter_map(|item| match item {
        Placed::Object { rect, .. } => Some((rect.w, rect.h)),
        _ => None,
    });
    objects.collect()
}

#[test]
fn a_picture_in_the_text_keeps_its_size_however_little_room_it_has() {
    // In a column of text narrower than it.
    let mut doc = Document::from_text("");
    doc.last_section.page_width = 2.0 * 72.0 + 60.0;
    (doc.last_section.margin_left, doc.last_section.margin_right) = (72.0, 72.0);
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(0, picture(30.0), &Default::default()).unwrap();
    assert_eq!(frames(&doc), [(90.0, 30.0)]);
    // In a cell narrower than it.
    let mut table = kition_doc_doc::Table::new(1, 2, 100.0);
    table.props.fixed = true;
    let mut paragraph = Paragraph::default();
    paragraph.insert_object(0, picture(30.0), &Default::default()).unwrap();
    table.rows[0].cells[0].blocks = vec![kition_doc_doc::para_block(paragraph)];
    let mut doc = Document::from_text("After");
    doc.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
    assert_eq!(frames(&doc), [(90.0, 30.0)]);
}

/// The room a 90 × 30 pt object turned by `degrees` takes, with `effect` points on each side, and the
/// middle of its frame in that room.
fn turned(degrees: f32, effect: [f32; 4]) -> ([f32; 2], [f32; 2]) {
    let mut object = picture(30.0);
    let float = object.float_mut().unwrap();
    float.set_spin(kition_doc_geom::Spin::new(degrees, false, false));
    float.effect = effect;
    let mut doc = Document::from_text("");
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(0, object.clone(), &Default::default()).unwrap();
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let c = para.clusters.iter().find(|c| matches!(c.kind, para::ClKind::Object(_))).unwrap();
    let rect = display::inline_rect(Some(&object), 0.0, c.obj_h, c.adv, c.obj_h);
    assert!(near(rect.w, 90.0) && near(rect.h, 30.0), "{rect:?}");
    ([c.adv, c.obj_h], [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0])
}

#[test]
fn a_turned_object_takes_its_bounds_or_its_frame_upright_or_on_its_side() {
    let same = |a: [f32; 2], b: [f32; 2]| near(a[0], b[0]) && near(a[1], b[1]);
    // Turned here, it takes its bounds, and is in the middle of them.
    let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
    let (room, middle) = turned(30.0, [0.0; 4]);
    assert!(same(room, [90.0 * c + 30.0 * s, 90.0 * s + 30.0 * c]) && same(middle, room.map(|v| v / 2.0)), "{room:?} {middle:?}");
    // With less room than that, its frame as it lies or on its side, whichever it is turned nearer to.
    for (degrees, room) in [(30.0, [90.0, 30.0]), (44.9, [90.0, 30.0]), (45.0, [30.0, 90.0]), (100.0, [30.0, 90.0]), (135.0, [90.0, 30.0])] {
        for turn in [degrees, 360.0 - degrees] {
            let found = turned(turn, [-500.0; 4]);
            assert!(same(found.0, room) && same(found.1, room.map(|v| v / 2.0)), "{turn}: {found:?}");
        }
    }
    // Room for effects is beside that.
    assert!(same(turned(0.0, [1.0, 2.0, 3.0, 4.0]).0, [94.0, 36.0]));
}

/// How far below the baseline of letters of size 40 the letters of size 10 and the bottom of the
/// picture beside them stand, with the paragraph's characters lined up by `alignment`.
fn stands(alignment: Option<&str>) -> (f32, f32) {
    let mut doc = Document::from_text("xX");
    let paragraph = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    paragraph.props.text_alignment = alignment.map(Into::into);
    let sized = |size: f32| kition_doc_doc::props::CharProps { size: Some(size), ..Default::default() };
    paragraph.format(0, 1, &|props| props.size = Some(10.0)).unwrap();
    paragraph.format(1, 2, &|props| props.size = Some(40.0)).unwrap();
    paragraph.insert_object(2, picture(5.0), &sized(40.0)).unwrap();
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let (mut small, mut large) = (None, None);
    for draw in display::page_display(&doc, &laid.pages[0], &Default::default()) {
        if let display::Draw::Glyphs { size, glyphs, .. } = draw {
            *(if size < 20.0 { &mut small } else { &mut large }) = Some(glyphs[0].2);
        }
    }
    let picture = laid.pages[0].items.iter().find_map(|item| if let Placed::Object { rect, .. } = item { Some(rect.y + rect.h) } else { None });
    (small.unwrap() - large.unwrap(), picture.unwrap() - large.unwrap())
}

#[test]
fn characters_line_up_by_their_tops_middles_or_bottoms() {
    let (small, object) = stands(None);
    assert!(near(small, 0.0) && near(object, 0.0), "{small} {object}");
    assert_eq!(stands(Some("baseline")), (small, object));
    // Tops: the small letters and the picture go up to the large letters' top.
    let (top, object) = stands(Some("top"));
    assert!(top < -10.0 && object < top, "{top} {object}");
    // Middles: half way between.
    let (middle, centred) = stands(Some("center"));
    assert!(middle < 0.0 && middle > top && centred < 0.0 && centred > object, "{middle} {centred}");
    // Bottoms: the large letters' descent is the longer one, and the picture has none.
    let (bottom, lowest) = stands(Some("bottom"));
    assert!(bottom > 0.0 && lowest > bottom, "{bottom} {lowest}");
}
