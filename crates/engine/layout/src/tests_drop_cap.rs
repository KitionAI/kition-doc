//! A drop cap beside its text, above it when there is no room beside, and in the margin.

use super::*;
use crate::display::{DisplayOptions, Draw, page_display};
use kition_doc_doc::Pos;
use kition_doc_doc::props::{Highlight, Strike, Underline};

/// A Letter page with 1 inch margins: a large letter over three lines, `space` points from the text.
fn capped(space: f32, in_margin: bool, letter: CharProps) -> (Document, DocLayout) {
    let mut p = Paragraph::with_text("D", CharProps { size: Some(40.0), ..letter });
    p.append(Paragraph::with_text(&"Every line wraps beside the large letter. ".repeat(8), Default::default()));
    p.props.drop_cap = Some(3);
    p.props.drop_cap_space = Some(space);
    p.props.drop_cap_in_margin = in_margin.then_some(true);
    let mut d = Document::from_text("x");
    d.body = vec![kition_doc_doc::para_block(p)];
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    (d, l)
}

fn laid(l: &DocLayout) -> Arc<ParaLayout> {
    l.pages[0].items.iter().find_map(|i| if let Placed::Lines { para, .. } = i { Some(para.clone()) } else { None }).unwrap()
}

/// The drawn letter's place on the page: its left edge and baseline.
fn letter(d: &Document, l: &DocLayout) -> (f32, f32) {
    let glyphs = page_display(d, &l.pages[0], &DisplayOptions::default());
    glyphs
        .iter()
        .find_map(|draw| match draw {
            Draw::Glyphs { size, glyphs, .. } if *size == 40.0 => glyphs.first().map(|(_, x, y)| (*x, *y)),
            _ => None,
        })
        .unwrap()
}

/// Where the paragraph's lines start, from the text's left edge.
fn starts(pl: &ParaLayout) -> Vec<f32> {
    pl.lines.iter().map(|line| line.xs[0]).collect()
}

#[test]
fn a_drop_cap_with_no_room_beside_it_stands_above_its_text() {
    let (d, l) = capped(1584.0, false, Default::default());
    let pl = laid(&l);
    assert_eq!(l.pages.len(), 1);
    assert!(starts(&pl).iter().all(|x| x.abs() < 0.01), "{:?}", starts(&pl));
    assert!(pl.lines.iter().all(|line| line.xs.iter().all(|x| *x < 480.0)), "every character is on the paper");
    let first = &pl.lines[0];
    assert!((first.top - 3.0 * first.height).abs() < 0.5, "three lines' room above the text: {} {}", first.top, first.height);
    let (x, y) = letter(&d, &l);
    let text = l.caret(&Pos::body(0, 2)).unwrap();
    // What hangs below its baseline is above the text too.
    assert!((x - 72.0).abs() < 0.01 && y > 72.0 && y + 40.0 * 0.15 <= text.top, "the letter at {x}, {y} above the text at {}", text.top);
    // The room is the text's lines', whatever size the paragraph's mark is.
    let mut marked = d.clone();
    marked.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.size = Some(200.0);
    let l = layout(&marked, &mut LayoutCache::new(), &LayoutOptions::default());
    assert_eq!((l.pages.len(), laid(&l).lines[0].top), (1, first.top));
    // With room for a line beside it, the text goes there.
    let (_, l) = capped(300.0, false, Default::default());
    let pl = laid(&l);
    let beside = pl.drop_cap_w + 300.0;
    assert!(starts(&pl)[..3].iter().all(|x| (x - beside).abs() < 0.01), "{:?}", starts(&pl));
    assert!(starts(&pl)[3].abs() < 0.01);
}

#[test]
fn a_drop_cap_in_the_margin_leaves_the_text_its_edge() {
    let (d, l) = capped(10.0, true, Default::default());
    let pl = laid(&l);
    assert!(starts(&pl).iter().all(|x| x.abs() < 0.01), "{:?}", starts(&pl));
    let (x, _) = letter(&d, &l);
    assert!((x + pl.drop_cap_w + 10.0 - 72.0).abs() < 0.01, "the letter at {x}, {} wide", pl.drop_cap_w);
    // Further from the text than the margin has room for: from the paper's edge, the text beside it.
    let (d, l) = capped(200.0, true, Default::default());
    let pl = laid(&l);
    let (x, _) = letter(&d, &l);
    assert!(x.abs() < 0.01, "at the paper's edge: {x}");
    let beside = pl.drop_cap_w + 200.0 - 72.0;
    assert!(starts(&pl)[..3].iter().all(|x| (x - beside).abs() < 0.01), "{:?}", starts(&pl));
    assert!(starts(&pl)[3].abs() < 0.01);
}

#[test]
fn a_drop_cap_has_its_highlight_underline_and_strike() {
    for in_margin in [false, true] {
        let yellow = Rgb(255, 255, 0);
        let strike = Strike { single: Some(true), double: None };
        let marked = CharProps { highlight: Some(Highlight::Yellow), underline: Some(Underline::Single), strike, ..Default::default() };
        let (d, l) = capped(10.0, in_margin, marked);
        let pl = laid(&l);
        let (x, y) = letter(&d, &l);
        let draws = page_display(&d, &l.pages[0], &DisplayOptions::default());
        let fills: Vec<Rect> = draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Fill { rect, color, .. } if *color == yellow => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(fills.len(), 1, "{fills:?}");
        assert!((fills[0].x - x).abs() < 0.01 && (fills[0].w - pl.drop_cap_w).abs() < 0.01, "{fills:?} for the letter at {x}");
        assert!(fills[0].y < y - 20.0 && fills[0].bottom() >= y, "{fills:?} for the baseline {y}");
        let rules: Vec<(f32, f32, f32)> = draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Line { x0, x1, y0, .. } => Some((*x0, *x1, *y0)),
                _ => None,
            })
            .collect();
        let [under, strike] = rules.as_slice() else { panic!("{rules:?}") };
        for (x0, x1, _) in [under, strike] {
            assert!((x0 - x).abs() < 0.01 && (x1 - x - pl.drop_cap_w).abs() < 0.01, "{rules:?}");
        }
        assert!(under.2 > y && under.2 < fills[0].bottom() && strike.2 < y - 5.0, "{rules:?} for the baseline {y} in {fills:?}");
    }
}
