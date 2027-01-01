//! The marks of an equation: the colour of everything it draws, its underline and strikethrough.

use super::*;
use crate::display::{Draw, page_display};
use kition_doc_doc::Pos;
use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::{Highlight, Strike, Underline};
use kition_office_core::math::{Math, parse_linear};

/// `linear` between two words, set with `props`, as the first page draws it.
fn drawn(linear: &str, props: CharProps) -> Vec<Draw> {
    let mut d = Document::from_text("One two");
    let math = Math { nodes: parse_linear(linear), ..Default::default() };
    d.insert_object(&Pos::body(0, 4), InlineObject::Equation { linear: linear.into(), display: false, math, uid: 0 }, &props).unwrap();
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    page_display(&d, &l.pages[0], &Default::default())
}

/// Each piece of the equation's text (not the words beside it): its left, baseline and size.
fn pieces(draws: &[Draw]) -> Vec<(f32, f32, f32)> {
    let mut found = Vec::new();
    for it in draws {
        if let Draw::Glyphs { glyphs, text, size, .. } = it
            && !matches!(text.trim(), "" | "One" | "two" | "One two")
        {
            found.push((glyphs[0].1, glyphs[0].2, *size));
        }
    }
    found
}

#[test]
fn an_equations_underline_and_strikethrough_follow_its_text() {
    let props = CharProps { underline: Some(Underline::Single), strike: Strike { single: Some(true), double: None }, ..Default::default() };
    let draws = drawn("a_1+b", props);
    let lines: Vec<(f32, f32, f32)> =
        draws.iter().filter_map(|it| if let Draw::Line { x0, x1, y0, .. } = it { Some((*x0, *x1, *y0)) } else { None }).collect();
    let pieces = pieces(&draws);
    let baselines: HashSet<i32> = pieces.iter().map(|p| (p.1 * 100.0).round() as i32).collect();
    assert_eq!(baselines.len(), 2, "the text and its subscript: {pieces:?}");
    for (x, base, size) in &pieces {
        for y in [base + size * 0.12, base - size * 0.28] {
            assert!(lines.iter().any(|l| (l.2 - y).abs() < 0.02 && l.0 <= x + 0.02 && l.1 > *x), "no line at {y} by {x}: {lines:?}");
        }
    }
    // The words beside it have none.
    let left = pieces.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    assert!(lines.iter().all(|l| l.0 >= left - 0.02), "{lines:?}");
}

#[test]
fn an_equations_colour_and_highlight_are_its_brackets_too() {
    let red = Rgb(0xC0, 0, 0);
    let yellow = Rgb(0xFF, 0xFF, 0);
    let props = CharProps { color: Some(red.into()), highlight: Some(Highlight::Yellow), ..Default::default() };
    let draws = drawn("(a/b)+√(c)", props);
    let mut signs = String::new();
    for it in &draws {
        match it {
            // A maths font has the root as high as what is under it: that glyph is of no character.
            Draw::Glyphs { text, color, glyphs, .. } if !matches!(text.trim(), "One" | "two" | "One two") && text != " " => {
                assert_eq!(*color, red, "{text}");
                signs.push_str(if text.is_empty() && !glyphs.is_empty() { "√" } else { text });
            }
            _ => {}
        }
    }
    assert!(signs.contains('(') && signs.contains('√'), "{signs}");
    let fills: Vec<Rgb> = draws.iter().filter_map(|it| if let Draw::Fill { color, .. } = it { Some(*color) } else { None }).collect();
    assert!(fills.contains(&yellow) && fills.iter().all(|c| *c == yellow || *c == red), "{fills:?}");
}
