//! A justified line without spaces is spread between its East Asian characters and inline
//! objects, so it reaches the right edge; Latin letters inside a word stay together.
use super::*;
use crate::para::{ClKind, Line};
use kition_doc_doc::props::Align;

fn laid_out(doc: &Document) -> Arc<ParaLayout> {
    let result = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Placed::Lines { para, .. } = &result.pages[0].items[0] else { panic!() };
    para.clone()
}

fn chinese(text: &str, width: f32, align: Align) -> Arc<ParaLayout> {
    let mut doc = Document::from_text(text);
    doc.styles.default_chr.size = Some(10.0);
    doc.last_section.page_width = width + 144.0;
    let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
    props.align = Some(align);
    props.auto_space_de = Some(false);
    props.auto_space_dn = Some(false);
    laid_out(&doc)
}

/// The right edge of the line's last cluster that is not a space or a mark.
fn content_right(paragraph: &ParaLayout, line: &Line) -> f32 {
    let last = (line.c0..line.c1).rev().find(|k| !matches!(paragraph.clusters[*k].kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak)).unwrap();
    line.cl_right(last).unwrap()
}

#[test]
fn a_wrapped_chinese_line_reaches_the_right_edge_and_the_last_line_does_not() {
    // 10 pt ideographs in a 95 pt column: nine fit, 5 pt is left over on each full line.
    let text = "段落段落段落段落段落段落段落段落段落段落段落";
    let justified = chinese(text, 95.0, Align::Justify);
    assert!(justified.lines.len() >= 3);
    let first = &justified.lines[0];
    assert!((content_right(&justified, first) - first.right).abs() < 0.01, "{} vs {}", content_right(&justified, first), first.right);
    // The slack is shared evenly: every step between characters is the same.
    let steps: Vec<f32> = (first.c0 + 1..first.c1).map(|k| first.xs[k - first.c0] - first.xs[k - 1 - first.c0]).collect();
    assert!(steps.iter().all(|step| (step - steps[0]).abs() < 0.01), "{steps:?}");
    // The paragraph's last line keeps its natural spacing.
    let last = justified.lines.last().unwrap();
    let left = chinese(text, 95.0, Align::Left);
    assert_eq!(last.xs, left.lines.last().unwrap().xs);
    // Left-aligned lines are not spread.
    assert!(content_right(&left, &left.lines[0]) < left.lines[0].right - 4.0);
}

#[test]
fn latin_letters_inside_a_word_stay_together_on_a_spread_line() {
    let text = "段落abc段落段落段落段落段落段落段落段落";
    let justified = chinese(text, 95.0, Align::Justify);
    let natural = chinese(text, 95.0, Align::Left);
    let line = &justified.lines[0];
    assert!((content_right(&justified, line) - line.right).abs() < 0.01);
    // "a" is cluster 2, "b" 3, "c" 4: their steps are their own advances.
    for k in 3..5 {
        let spread = line.xs[k] - line.xs[k - 1];
        let plain = natural.lines[0].xs[k] - natural.lines[0].xs[k - 1];
        assert!((spread - plain).abs() < 0.01, "letter {k}: {spread} vs {plain}");
    }
}

#[test]
fn a_justified_line_with_spaces_spreads_beside_its_characters_too() {
    // Every boundary beside an ideograph and the one after a space take the same share of the
    // slack; the letters of a word, the digits of a number and a word and its space take none.
    let text = "\u{4e00} ab cd\u{4e00}12　\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}\u{4e00}";
    let (justified, natural) = (chinese(text, 95.0, Align::Justify), chinese(text, 95.0, Align::Left));
    let (line, plain) = (&justified.lines[0], &natural.lines[0]);
    assert_eq!((line.c0, line.c1), (plain.c0, plain.c1));
    assert!((content_right(&justified, line) - line.right).abs() < 0.01);
    let characters: Vec<char> = text.chars().collect();
    let wide = |k: usize| !characters[k].is_ascii();
    let gains: Vec<f32> = (0..line.xs.len() - 2).map(|k| line.xs[k + 1] - line.xs[k] - (plain.xs[k + 1] - plain.xs[k])).collect();
    assert!(gains[0] > 0.1, "{gains:?}");
    for (k, gain) in gains.iter().enumerate() {
        let share = if wide(k) || characters[k] == ' ' || wide(k + 1) { gains[0] } else { 0.0 };
        assert!((gain - share).abs() < 0.01, "after character {k}: {gains:?}");
    }
}

#[test]
fn a_justified_line_of_inline_pictures_spreads_the_pictures_to_the_edges() {
    // Three pictures in one justified paragraph: two fit on the first line, the third wraps. The
    // first line's slack goes between its two pictures, so the second ends at the right edge.
    let mut doc = Document::from_text("");
    doc.last_section.page_width = 300.0 + 144.0;
    let paragraph = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    paragraph.props.align = Some(Align::Justify);
    for (index, width) in [120.0, 100.0, 130.0].into_iter().enumerate() {
        let picture = kition_doc_doc::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media: "m".into(),
            w: width,
            h: 60.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: index as u32,
        };
        let at = paragraph.text.len();
        paragraph.insert_object(at, picture, &Default::default()).unwrap();
    }
    let laid = laid_out(&doc);
    assert_eq!(laid.lines.len(), 2);
    let line = &laid.lines[0];
    let pictures: Vec<usize> = (line.c0..line.c1).filter(|k| matches!(laid.clusters[*k].kind, ClKind::Object(_))).collect();
    assert_eq!(pictures.len(), 2);
    assert!((line.cl_left(pictures[0]).unwrap() - line.left).abs() < 0.01);
    assert!((line.cl_right(pictures[1]).unwrap() - line.right).abs() < 0.01, "{} vs {}", line.cl_right(pictures[1]).unwrap(), line.right);
    // The wrapped last line is not spread.
    let last = &laid.lines[1];
    assert!((last.cl_left(last.c0).unwrap() - last.left).abs() < 0.01);
}
