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
