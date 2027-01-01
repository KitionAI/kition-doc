//! A paragraph whose lines are kept together (`w:keepLines`) next to floating objects. Its lines are
//! all beside an object or none of them is: it starts where the object does, and when it is taller
//! than what is left beside the object it goes below it as a whole.

use crate::para::{ALL_LINES, Clear, Exclusion, ParaLayout};

/// How often a paragraph is moved past an object before it stays where it is.
const TRIES: usize = 16;

/// How far above an object a paragraph may start and still be taken to start with it, points: the
/// slices of an outline are this high.
const SLICE: f32 = crate::POLYGON_SLICE;

/// Lay the paragraph out with `lay` among the objects `areas`, in a column `width` wide, and again for
/// as long as it has to move to keep its lines together. The layout, and the areas its lines keep clear
/// of: those it moved below are not beside it any more.
pub(crate) fn lay_out<P: std::ops::Deref<Target = ParaLayout>>(areas: &mut Vec<Exclusion>, width: f32, mut lay: impl FnMut(&[Exclusion]) -> P) -> P {
    let mut pl = lay(areas);
    if !pl.rp.keep_lines {
        return pl;
    }
    let mut started = false;
    for _ in 0..TRIES {
        let moved = (!started).then(|| start_beside(&pl, areas, width)).flatten();
        started = true;
        if let Some(start) = moved {
            let above = areas.first().map_or(0.0, |area| area.above);
            areas.push(Exclusion {
                top: f32::NEG_INFINITY,
                bottom: start,
                left: f32::NEG_INFINITY,
                right: f32::INFINITY,
                clear: Clear::Below,
                above,
                spaced: false,
                lines: ALL_LINES,
            });
        } else if !pass_below(&pl, areas, width) {
            break;
        } else {
            // What it comes to next may be lower than its first line too.
            started = false;
        }
        pl = lay(areas);
    }
    pl
}

/// Whether line `index` of `pl` is beside `area`: the first one with the paragraph's space above it, and
/// the last ones with the space below it where they keep clear of objects with that.
fn beside(pl: &ParaLayout, index: usize, area: &Exclusion, width: f32) -> bool {
    meets(pl, index, area, width, (index >= pl.closing).then_some(pl.rp.space_after))
}

/// Whether line `index` of `pl` is beside `area`, the space `after` it counted.
fn meets(pl: &ParaLayout, index: usize, area: &Exclusion, width: f32, after: Option<f32>) -> bool {
    let Some(line) = pl.lines.get(index).filter(|_| area.clear != Clear::Below) else { return false };
    let met = area.met_by(index == 0, after);
    met.bottom > line.top + 0.01 && met.top < line.top + line.height - 0.01 && met.right > 0.0 && met.left < width
}

/// Where the paragraph starts instead when it starts above the object its lines are beside: at the top
/// of the object its first line reaches, or where the first line beside one is (below its last line when
/// only the space after that reaches one).
fn start_beside(pl: &ParaLayout, areas: &[Exclusion], width: f32) -> Option<f32> {
    let met = |index: usize| areas.iter().filter(move |area| beside(pl, index, area, width));
    let first = (0..pl.lines.len()).find(|index| met(*index).next().is_some())?;
    if first > 0 {
        let reaches = areas.iter().any(|area| meets(pl, first, area, width, None));
        return pl.lines.get(first).map(|line| if reaches { line.top } else { line.top + line.height });
    }
    let (top, above) = met(0).map(|area| (area.top, area.above)).reduce(|a, b| (a.0.min(b.0), a.1))?;
    (top > SLICE - above).then_some(top)
}

/// Move the paragraph below the objects its first line is beside when some of its lines are not. Lines
/// that follow an outline each have their own room, so they pass its end.
fn pass_below(pl: &ParaLayout, areas: &mut [Exclusion], width: f32) -> bool {
    let passed: Vec<usize> =
        (areas.iter().enumerate()).filter(|(_, area)| area.clear == Clear::Beside && beside(pl, 0, area, width)).map(|(k, _)| k).collect();
    let all = (0..pl.lines.len()).all(|index| passed.iter().any(|k| areas.get(*k).is_some_and(|area| beside(pl, index, area, width))));
    if passed.is_empty() || all {
        return false;
    }
    for k in passed {
        if let Some(area) = areas.get_mut(k) {
            area.clear = Clear::Below;
        }
    }
    true
}
