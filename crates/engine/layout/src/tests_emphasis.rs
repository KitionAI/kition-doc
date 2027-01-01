//! Emphasis marks (`w:em`): one by each character, and the room its line has for them.
use super::*;
use crate::display::{Draw, page_display};
use kition_doc_doc::graphic::PathSeg;
use kition_doc_doc::section::DocumentGrid;
use kition_office_core::math::{Math, parse_linear};

fn marked(kind: &str, size: f32) -> CharProps {
    CharProps { text_effects: Some(format!(r#"<w:em w:val="{kind}"/>"#)), size: Some(size), ..Default::default() }
}

/// A paragraph whose mark is 12 points, its text "a bc" in `props`, on a line grid of 20 points or none.
fn document(props: CharProps, grid: bool) -> Document {
    let mut doc = Document::new();
    doc.styles.default_chr.size = Some(12.0);
    let mut paragraph = Paragraph::with_text("a bc", props);
    paragraph.mark = Default::default();
    doc.body = vec![kition_doc_doc::para_block(paragraph)];
    doc.styles.default_para.line_spacing = Some(kition_doc_doc::props::LineSpacing::Multiple(1.0));
    doc.last_section.grid = grid.then(|| DocumentGrid { kind: Some("lines".into()), line_pitch: Some(400), char_space: None });
    doc
}

fn first_line(doc: &Document) -> (f32, f32) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let line = laid.pages[0].items.iter().find_map(|item| if let Placed::Lines { para, .. } = item { Some(para.lines[0].clone()) } else { None });
    let line = line.unwrap();
    (line.height, line.baseline - line.top)
}

/// The places of the marks (the middle of each) and the baselines of the glyphs.
fn drawn(doc: &Document) -> (Vec<(f32, f32)>, Vec<(f32, f32)>) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let (mut marks, mut letters) = (Vec::new(), Vec::new());
    for draw in page_display(doc, &laid.pages[0], &Default::default()) {
        match draw {
            Draw::Path { segs, .. } => {
                let ends: Vec<(f32, f32)> = segs
                    .iter()
                    .filter_map(|seg| match seg {
                        PathSeg::Move(x, y) | PathSeg::Cubic(_, _, _, _, x, y) => Some((*x, *y)),
                        _ => None,
                    })
                    .collect();
                let middle = |at: fn(&(f32, f32)) -> f32| {
                    let (lo, hi) = ends.iter().map(at).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
                    (lo + hi) / 2.0
                };
                marks.push((middle(|p| p.0), middle(|p| p.1)));
            }
            Draw::Glyphs { glyphs, .. } => letters.extend(glyphs.iter().map(|glyph| (glyph.1, glyph.2))),
            _ => {}
        }
    }
    (marks, letters)
}

#[test]
fn each_character_but_a_space_has_a_mark_below_or_above_it() {
    for (kind, below) in [("dot", true), ("underDot", true), ("comma", false), ("circle", false)] {
        let (marks, letters) = drawn(&document(marked(kind, 12.0), false));
        assert_eq!(marks.len(), 3, "{kind}: {marks:?}");
        assert!(marks.windows(2).all(|pair| pair[1].0 > pair[0].0 && pair[1].1 == pair[0].1), "{kind}: {marks:?}");
        assert!(marks[0].0 > letters[0].0, "{kind}");
        assert_eq!(marks[0].1 > letters[0].1, below, "{kind}: {marks:?} by {letters:?}");
    }
    assert!(drawn(&document(marked("none", 12.0), false)).0.is_empty());
}

#[test]
fn a_line_has_room_for_its_marks() {
    let (height, baseline) = first_line(&document(marked("none", 12.0), false));
    for (kind, above) in [("dot", false), ("comma", true)] {
        let (with, lower) = first_line(&document(marked(kind, 12.0), false));
        assert!((with - height - 3.924).abs() < 0.01, "{kind}: {with} and {height}");
        assert!((lower - baseline - if above { 3.924 } else { 0.0 }).abs() < 0.01, "{kind}: {lower} and {baseline}");
    }
}

/// The height of a line of `parts` (the kind of mark and the size of each) on a grid of 20 points.
fn gridded(parts: &[(&str, f32)]) -> f32 {
    let mut doc = document(Default::default(), true);
    let mut paragraph = Paragraph::with_text("a", marked(parts[0].0, parts[0].1));
    for (kind, size) in &parts[1..] {
        paragraph.append(Paragraph::with_text("b", marked(kind, *size)));
    }
    doc.body = vec![kition_doc_doc::para_block(paragraph)];
    first_line(&doc).0
}

#[test]
fn on_a_line_grid_marks_the_rows_have_no_room_for_are_added_to_them() {
    // 12 point text and its marks have room in a row of 20 points; 16 point text has, its marks not.
    assert!((gridded(&[("dot", 12.0)]) - 20.0).abs() < 0.01);
    assert!((gridded(&[("dot", 16.0)]) - 20.0 - 16.0 * 0.327).abs() < 0.01);
    // Marks above and below the line have room of their own.
    assert!((gridded(&[("dot", 16.0), ("comma", 16.0)]) - 20.0 - 32.0 * 0.327).abs() < 0.01);
    // Beside larger text, they stand outside all of it.
    assert!((gridded(&[("dot", 12.0), ("none", 16.0)]) - 20.0 - 16.0 * 0.327).abs() < 0.01);
}

#[test]
fn an_equations_letters_have_marks_too() {
    let mut doc = document(Default::default(), false);
    let math = Math { nodes: parse_linear("(a+b)"), ..Default::default() };
    let equation = InlineObject::Equation { linear: "(a+b)".into(), display: false, math, uid: 0 };
    doc.insert_object(&kition_doc_doc::Pos::body(0, 4), equation, &marked("dot", 12.0)).unwrap();
    let (marks, _) = drawn(&doc);
    assert_eq!(marks.len(), 3, "the letters and the sign, not the brackets: {marks:?}");
}
