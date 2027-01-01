//! Emphasis marks (`w:em`): a dot, a comma or a circle by each character of a run. Their places and
//! sizes are shares of the text's size.

use kition_doc_doc::graphic::PathSeg;
use kition_doc_doc::props::Rgb;
use kition_doc_doc::text_look::EmphasisMark;

use crate::display::{Draw, Pen};

/// The room a line has for the marks, above its text or below it, a share of its largest text's size.
const ROOM: f32 = 0.327;

/// A dot's width.
const DOT: f32 = 0.105;
/// How far below the baseline a dot's middle is: a share of the size, and points.
const DOT_BELOW: (f32, f32) = (0.09, 1.8);

/// A circle's width and line, and how far above the baseline its middle is.
const CIRCLE: (f32, f32, f32) = (0.14, 0.02, 0.97);

/// A comma's width, and how far above the baseline its middle is.
const COMMA: (f32, f32) = (0.222, 1.1);

/// How far from its middle a quarter circle's control points are, for a radius of 1.
const ARC: f32 = 0.552_284_8;

/// The room a line has above and below its text for the marks, shares of its largest text's size.
pub(crate) fn room(mark: EmphasisMark) -> (f32, f32) {
    match mark {
        EmphasisMark::Dot => (0.0, ROOM),
        EmphasisMark::Comma | EmphasisMark::Circle => (ROOM, 0.0),
    }
}

/// The mark of each character of `size` points whose middle and baseline are in `places`.
pub(crate) fn draw(mark: EmphasisMark, size: f32, places: &[(f32, f32)], color: Rgb, alpha: f32, out: &mut Vec<Draw>) {
    if !(size.is_finite() && size > 0.0) {
        return;
    }
    let filled =
        |segs| Draw::Path { segs, fill: Some(color), fill_alpha: alpha, gradient: None, stroke: None, stroke_width: 0.0, pen: Box::default() };
    for &(x, base) in places.iter().filter(|(x, base)| x.is_finite() && base.is_finite()) {
        out.push(match mark {
            EmphasisMark::Dot => filled(circle(x, base + DOT_BELOW.0 * size + DOT_BELOW.1, size * DOT / 2.0)),
            EmphasisMark::Circle => Draw::Path {
                segs: circle(x, base - CIRCLE.2 * size, size * CIRCLE.0 / 2.0),
                fill: None,
                fill_alpha: 1.0,
                gradient: None,
                stroke: Some(color),
                stroke_width: size * CIRCLE.1,
                pen: Box::new(Pen { alpha, ..Pen::default() }),
            },
            EmphasisMark::Comma => filled(comma(x, base - COMMA.1 * size, size * COMMA.0)),
        });
    }
}

fn circle(x: f32, y: f32, r: f32) -> Vec<PathSeg> {
    let c = r * ARC;
    vec![
        PathSeg::Move(x + r, y),
        PathSeg::Cubic(x + r, y + c, x + c, y + r, x, y + r),
        PathSeg::Cubic(x - c, y + r, x - r, y + c, x - r, y),
        PathSeg::Cubic(x - r, y - c, x - c, y - r, x, y - r),
        PathSeg::Cubic(x + c, y - r, x + r, y - c, x + r, y),
        PathSeg::Close,
    ]
}

/// An East Asian comma: a drop that widens down to the right, `width` across.
fn comma(x: f32, y: f32, width: f32) -> Vec<PathSeg> {
    let at = |u: f32, v: f32| (x + u * width, y + v * width);
    let curve = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| PathSeg::Cubic(a.0, a.1, b.0, b.1, c.0, c.1);
    let start = at(-0.5, -0.4);
    vec![
        PathSeg::Move(start.0, start.1),
        curve(at(-0.1, -0.35), at(0.45, 0.0), at(0.5, 0.3)),
        curve(at(0.5, 0.52), at(0.25, 0.55), at(0.15, 0.35)),
        curve(at(0.0, 0.05), at(-0.2, -0.15), start),
        PathSeg::Close,
    ]
}
