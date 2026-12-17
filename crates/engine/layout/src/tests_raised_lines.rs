//! Raised or lowered text (`position`) moves its whole box: lowered text reaches less far above
//! the baseline as it reaches further below. On a line grid, where a line's text sits in the
//! middle of its rows, a line whose text and mark are all lowered keeps its glyphs where they were.
use super::*;

/// A 22 pt paragraph at 1.5 lines on a 15.6 pt grid, its text lowered by `text` points and its
/// mark by `mark`.
fn lowered(text: f32, mark: f32) -> Document {
    let mut d = Document::from_text("插入公式");
    d.last_section.grid = Some(kition_doc_doc::section::DocumentGrid { kind: Some("lines".into()), line_pitch: Some(312), char_space: None });
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.props.space_after = Some(0.0);
        p.props.line_spacing = Some(kition_doc_doc::props::LineSpacing::Multiple(1.5));
        for run in &mut p.runs {
            run.props.size = Some(22.0);
            run.props.position = (text != 0.0).then_some(-text);
        }
        p.mark.size = Some(22.0);
        p.mark.position = (mark != 0.0).then_some(-mark);
    }
    d
}

/// The first line's height and its first glyph's baseline below the line's top.
fn glyph(doc: &Document) -> (f32, f32) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let line = &para.lines[0];
    let shift = para.styles.first().map_or(0.0, |s| s.shift);
    (line.height, line.baseline - shift - line.top)
}

#[test]
fn lowered_text_with_its_mark_keeps_its_rows_and_its_place() {
    let (height, at) = glyph(&lowered(0.0, 0.0));
    let (lowered_height, lowered_at) = glyph(&lowered(5.0, 5.0));
    assert!((lowered_height - height).abs() < 0.01, "{height} {lowered_height}");
    assert!((lowered_at - at).abs() < 0.01, "{at} {lowered_at}");
}

/// A 22 pt line of text with a 9 x 17 pt picture before it in an 8 pt run lowered by `lowered`
/// points (none: no picture).
fn text_with_picture(lowered: Option<f32>) -> Document {
    let mut d = Document::from_text("插入LaTeX");
    d.last_section.grid = None;
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.props.space_after = Some(0.0);
        for run in &mut p.runs {
            run.props.size = Some(22.0);
        }
        p.mark.size = Some(22.0);
        if let Some(points) = lowered {
            let picture = InlineObject::Image {
                stroke: Default::default(),
                effects: Default::default(),
                geometry: kition_doc_doc::drawing::rect(),
                media: "m".into(),
                w: 9.0,
                h: 17.0,
                alt: String::new(),
                float: Default::default(),
                crop: kition_doc_doc::drawing::NO_CROP,
                ole: None,
                adjust: Default::default(),
                uid: 0,
            };
            let props = kition_doc_doc::props::CharProps { size: Some(8.0), position: Some(-points), ..Default::default() };
            p.insert_object(0, picture, &props).unwrap();
        }
    }
    d
}

#[test]
fn a_lowered_picture_moves_without_its_font_s_box() {
    // The picture is lowered by a little less than the text's descent: it ends above the bottom
    // of the text, and its 8 pt run's box does not move down with it, so the line keeps its
    // height and baseline.
    let line = |d: &Document| {
        let laid = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        let descent = para.styles.iter().map(|s| s.descent).fold(0.0, f32::max);
        (para.lines[0].height, para.lines[0].baseline - para.lines[0].top, descent)
    };
    let (height, baseline, descent) = line(&text_with_picture(None));
    let (with_picture, picture_baseline, _) = line(&text_with_picture(Some(descent - 0.5)));
    assert!((with_picture - height).abs() < 0.01, "{height} {with_picture}");
    assert!((picture_baseline - baseline).abs() < 0.01, "{baseline} {picture_baseline}");
}

#[test]
fn a_line_break_takes_no_room_beside_the_line_s_text() {
    // "甲甲" at 12 pt, a line break in a 40 pt run, "乙乙" at 12 pt: the first line is as tall
    // as the second; the break's size shows only on a line it holds alone.
    let mut d = Document::from_text("甲甲\u{000b}乙乙");
    d.last_section.grid = None;
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.text = p.text.replace('\u{000b}', "\n");
        p.props.space_after = Some(0.0);
        let size = |s: f32| kition_doc_doc::props::CharProps { size: Some(s), ..Default::default() };
        p.runs = vec![
            kition_doc_doc::Run { len: "甲甲".len(), props: size(12.0) },
            kition_doc_doc::Run { len: 1, props: size(40.0) },
            kition_doc_doc::Run { len: "乙乙".len(), props: size(12.0) },
        ];
        p.mark.size = Some(12.0);
    }
    let laid = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    assert_eq!(para.lines.len(), 2);
    assert!((para.lines[0].height - para.lines[1].height).abs() < 0.01, "{} {}", para.lines[0].height, para.lines[1].height);
}
