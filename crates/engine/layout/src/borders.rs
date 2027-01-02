//! Borders of several lines: a thick line between thin ones, three lines, a raised or a sunk edge. How
//! much room a border takes across, and where each of its lines stands.
use kition_doc_doc::props::{Border, BorderStyle, Rgb};
use kition_kdm::color::ColorMod;

use crate::Placed;

/// The thin line of a border with a small or a large gap, and the small gap, points.
const THIN: f32 = 0.75;
/// The thick line of a border with a large gap, points.
const THICK: f32 = 1.5;
/// How much lighter and darker the sides of a raised border are than its colour (HSL luminance).
const RELIEF: i32 = 16_500;

/// One of the lines a border is drawn with.
struct Strand {
    /// Where it starts, points from the border's first side: its top, or its left.
    at: f32,
    width: f32,
    /// How much lighter (or darker, below 0) than the border's colour it is, in 1/100,000.
    light: i32,
}

/// The lines of a border of several, from its first side on, in the same order on every edge; none for
/// a border that is one line, a double one or a wave.
fn strands(border: &Border) -> Vec<Strand> {
    let w = border.width.max(0.0);
    // What the lines are wide, and the gap between two of them.
    let (widths, gap): (&[f32], f32) = match border.style {
        BorderStyle::Triple => (&[w, w, w], w),
        BorderStyle::ThinThick => (&[w, THIN], THIN),
        BorderStyle::ThickThin => (&[THIN, w], THIN),
        BorderStyle::ThinThickThin => (&[THIN, w, THIN], THIN),
        BorderStyle::ThinThickMediumGap => (&[w, w / 2.0], w / 2.0),
        BorderStyle::ThickThinMediumGap => (&[w / 2.0, w], w / 2.0),
        BorderStyle::ThinThickThinMediumGap => (&[w / 2.0, w, w / 2.0], w / 2.0),
        BorderStyle::ThinThickLargeGap => (&[THICK, THIN], w),
        BorderStyle::ThickThinLargeGap => (&[THIN, THICK], w),
        BorderStyle::ThinThickThinLargeGap => (&[THIN, THICK, THIN], w),
        BorderStyle::Emboss | BorderStyle::Engrave => {
            let side = if w < 3.0 { THIN } else { THICK };
            (&[side, w, side], 0.0)
        }
        _ => return Vec::new(),
    };
    let relief = match border.style {
        BorderStyle::Emboss => RELIEF,
        BorderStyle::Engrave => -RELIEF,
        _ => 0,
    };
    let mut at = 0.0;
    let mut out = Vec::with_capacity(widths.len());
    for (k, width) in widths.iter().enumerate() {
        out.push(Strand { at, width: *width, light: [relief, 0, -relief].get(k).copied().unwrap_or(0) });
        at += width + gap;
    }
    out
}

/// How much room a border takes across: that of all of its lines and their gaps. A double line is three
/// widths, a wave 2.16 pt more than its width and a double wave 4.56 pt more.
pub(crate) fn extent(border: &Border) -> f32 {
    let w = border.width.max(0.0);
    match border.style {
        BorderStyle::Double => w * 3.0,
        BorderStyle::Wavy => w + 2.16,
        BorderStyle::WavyDouble => w + 4.56,
        _ => strands(border).last().map_or(w, |last| last.at + last.width),
    }
}

/// Whether a border is more than one straight line: it starts where its edge is and takes its room from
/// there, where one line stands about its edge.
pub(crate) fn several(border: &Border) -> bool {
    matches!(border.style, BorderStyle::Double) || !strands(border).is_empty()
}

/// How far a border reaches past its edge on either side, points, where it stands about it: half of its
/// room. 0 where there is no line.
pub(crate) fn half(border: Option<&Border>) -> f32 {
    border.filter(|b| b.is_visible()).map_or(0.0, |b| if several(b) { extent(b) / 2.0 } else { b.width.max(0.25) / 2.0 })
}

/// How far the line of a border's `k`-th one from the outside stands from its outer side: where the
/// lines that meet it there end. `first`: the border is a top or a left one, whose outer side comes first.
fn inset(border: Option<&Border>, first: bool, k: usize) -> f32 {
    let Some(border) = border.filter(|b| b.is_visible()) else { return 0.0 };
    let mut lines = strands(border);
    if !first {
        lines.reverse();
    }
    let at = k.min(lines.len().saturating_sub(1));
    lines.get(at).map_or(0.0, |line| if first { line.at } else { extent(border) - line.at - line.width })
}

/// The edge of a box a border is on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// The lines of `border` on an `edge`, whose first side (its top, or its left) is at `side`, running
/// from `along.0` to `along.1`: the outer corners of its box. Each line ends at the line of the borders
/// it meets there (`corners`) that is as far from the outside as it is itself.
pub(crate) fn rules(edge: Edge, side: f32, along: (f32, f32), corners: (Option<&Border>, Option<&Border>), border: &Border) -> Vec<Placed> {
    let rule = |across: f32, from: f32, to: f32, border: Border| match edge {
        Edge::Top | Edge::Bottom => Placed::Rule { x0: from, y0: across, x1: to, y1: across, border },
        Edge::Left | Edge::Right => Placed::Rule { x0: across, y0: from, x1: across, y1: to, border },
    };
    let lines = strands(border);
    if lines.is_empty() {
        return vec![rule(side + extent(border) / 2.0, along.0, along.1, border.clone())];
    }
    let (outer_first, count) = (matches!(edge, Edge::Top | Edge::Left), lines.len());
    lines
        .into_iter()
        .enumerate()
        .map(|(k, line)| {
            let k = if outer_first { k } else { count - 1 - k };
            let width = line.width.max(0.25);
            let mut color = border.color.clone();
            if line.light != 0 {
                color.get_or_insert_with(|| Rgb::BLACK.into()).mods.push(ColorMod::LumOff(line.light));
            }
            let (from, to) = (along.0 + inset(corners.0, true, k), along.1 - inset(corners.1, false, k));
            rule(side + line.at + line.width / 2.0, from, to, Border { style: BorderStyle::Single, width, color, ..border.clone() })
        })
        .collect()
}
