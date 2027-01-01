//! A shape's outline: its own paths, or from the preset catalog Kition's kits share
//! (`kition-office-core`), so a preset is drawn the same in Doc, Sheet and Slide, and every preset a
//! file names is drawn as itself.

use kition_office_core::kurbo::{self, Affine, BezPath, ParamCurve as _, ParamCurveArclen as _, PathEl, PathSeg, Point, Shape as _, Vec2};
use kition_office_core::preset::Geometry;
pub use kition_office_core::preset::{FillMode, SubPath};

use crate::drawing::{CustomPath, Geom, Gradient, LineEnd, LineEndKind, LineEndSize, path_outline, resolved_rgb, rgb_of};
use crate::props::Rgb;

/// The outline of a shape of geometry `geom` filling the box at (`x`, `y`) sized `w` × `h`, page
/// points: all its parts ([`shape_parts`]) as one path. `None` for one with no parts, and for a box
/// that is not finite.
pub fn shape_outline(geom: &Geom, x: f64, y: f64, w: f64, h: f64) -> Option<BezPath> {
    let parts = shape_parts(geom, x, y, w, h);
    (!parts.is_empty()).then(|| BezPath::from_iter(parts.iter().flat_map(|p| p.path.elements().iter().copied())))
}

/// The parts of a shape of geometry `geom` filling the box at (`x`, `y`) sized `w` × `h`, page
/// points, in the order they are painted: each with how it is filled and whether it is stroked.
/// None for a box that is not finite.
pub fn shape_parts(geom: &Geom, x: f64, y: f64, w: f64, h: f64) -> Vec<SubPath> {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    let name = match geom {
        Geom::Preset { preset, .. } if !preset.is_empty() => preset.as_str(),
        Geom::Preset { .. } => "rect",
        Geom::Custom { paths, .. } => {
            let part = |p: &CustomPath| SubPath {
                path: path_outline(p, x as f32, y as f32, w as f32, h as f32),
                fill: if p.filled { p.fill_mode() } else { FillMode::None },
                stroke: p.stroked,
                even_odd: false,
            };
            return paths.iter().map(part).filter(|p| !p.path.elements().is_empty()).collect();
        }
    };
    let place = Affine::translate(Vec2::new(x, y));
    let parts = preset_geometry(name, &geom.adjust_values(), w, h).map(|g| g.paths).unwrap_or_default();
    parts.into_iter().map(|p| SubPath { path: place * p.path, ..p }).collect()
}

/// The colour a part of a shape filled with `c` has: the faces of a cube or a can are lighter or
/// darker than the shape's fill (DrawingML `ST_PathFillMode`).
pub fn shaded(c: Rgb, mode: FillMode) -> Rgb {
    let (toward, by) = match mode {
        FillMode::Lighten => (255.0, 0.4),
        FillMode::LightenLess => (255.0, 0.2),
        FillMode::Darken => (0.0, 0.4),
        FillMode::DarkenLess => (0.0, 0.2),
        FillMode::Norm | FillMode::None => return c,
    };
    let mix = |v: u8| (f64::from(v) + (toward - f64::from(v)) * by).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(c.0), mix(c.1), mix(c.2))
}

/// A gradient of resolved colours in the colours of such a part ([`shaded`]).
pub fn shaded_gradient(g: &Gradient, mode: FillMode) -> Gradient {
    let mut g = g.clone();
    for stop in &mut g.stops {
        stop.color = resolved_rgb(shaded(rgb_of(&stop.color), mode), stop.color.alpha);
    }
    g
}

/// How closely the length of a line is measured, points.
const TOLERANCE: f64 = 0.01;

/// A line with its arrowheads: what is left of `path` to stroke, `width` points wide, between the
/// `head` at its start and the `tail` at its end, and the arrowheads to fill in the line's colour.
/// Only a single open line has ends; any other path is given back as it is.
pub fn with_ends(path: &BezPath, width: f64, head: Option<LineEnd>, tail: Option<LineEnd>) -> (BezPath, Vec<BezPath>) {
    let drawn = |end: Option<LineEnd>| end.filter(|end| end.kind != LineEndKind::None);
    let (head, tail) = (drawn(head), drawn(tail));
    let moves = path.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count();
    let one = moves == 1 && path.is_finite() && width.is_finite() && !path.elements().iter().any(|e| matches!(e, PathEl::ClosePath));
    if !one || head.is_none() && tail.is_none() {
        return (path.clone(), Vec::new());
    }
    let forward: Vec<PathSeg> = path.segments().collect();
    let backward: Vec<PathSeg> = forward.iter().rev().map(PathSeg::reverse).collect();
    let length: f64 = forward.iter().map(|s| s.arclen(TOLERANCE)).sum();
    let mut heads = Vec::new();
    // How much of the line each arrowhead covers.
    let mut covered = |end: Option<LineEnd>, line: &[PathSeg]| -> f64 { end.and_then(|end| arrowhead(end, line, width, &mut heads)).unwrap_or(0.0) };
    let (from, to) = (covered(head, &forward), covered(tail, &backward));
    if from + to >= length {
        return (BezPath::new(), heads);
    }
    let rest: Vec<PathSeg> = after(&forward, from).iter().rev().map(PathSeg::reverse).collect();
    let rest: Vec<PathSeg> = after(&rest, to).iter().rev().map(PathSeg::reverse).collect();
    (BezPath::from_path_segments(rest.into_iter()), heads)
}

/// What is left of `line` after its first `by` points of length.
fn after(line: &[PathSeg], by: f64) -> Vec<PathSeg> {
    let mut left = by;
    for (i, s) in line.iter().enumerate() {
        let length = s.arclen(TOLERANCE);
        if length > left {
            let cut = s.subsegment(s.inv_arclen(left, TOLERANCE)..1.0);
            return std::iter::once(cut).chain(line.iter().skip(i + 1).copied()).collect();
        }
        left -= length;
    }
    Vec::new()
}

/// The arrowhead at the start of `line`, added to `out`; how much of the line it covers. `None`
/// for a line of no length, which points nowhere.
fn arrowhead(end: LineEnd, line: &[PathSeg], width: f64, out: &mut Vec<BezPath>) -> Option<f64> {
    // Two, three and five times the line's width, of a thin line as of one two points wide.
    let size = |size: LineEndSize| {
        let times = match size {
            LineEndSize::Small => 2.0,
            LineEndSize::Medium => 3.0,
            LineEndSize::Large => 5.0,
        };
        times * width.max(2.0)
    };
    let (long, half) = (size(end.length), size(end.width) / 2.0);
    let tip = line.first()?.start();
    // It points along the part of a bent line that it covers.
    let back = after(line, long).first().map(|s| s.start()).or_else(|| line.last().map(|s| s.end()))?;
    let along = tip - back;
    if along.hypot() < 1e-6 {
        return None;
    }
    let along = along.normalize();
    let across = Vec2::new(-along.y, along.x);
    let at = |forward: f64, aside: f64| tip + along * forward + across * aside;
    let closed = |points: &[Point]| {
        let mut p = BezPath::new();
        for (i, point) in points.iter().enumerate() {
            if i == 0 { p.move_to(*point) } else { p.line_to(*point) }
        }
        p.close_path();
        p
    };
    let (head, covered) = match end.kind {
        LineEndKind::None => return None,
        LineEndKind::Triangle => (closed(&[tip, at(-long, half), at(-long, -half)]), 0.9 * long),
        LineEndKind::Stealth => (closed(&[tip, at(-long, half), at(-0.6 * long, 0.0), at(-long, -half)]), 0.5 * long),
        LineEndKind::Diamond => (closed(&[at(long / 2.0, 0.0), at(0.0, half), at(-long / 2.0, 0.0), at(0.0, -half)]), 0.0),
        LineEndKind::Oval => (kurbo::Ellipse::new(tip, (long / 2.0, half), along.atan2()).to_path(TOLERANCE), 0.0),
        LineEndKind::Arrow => {
            // Two strokes that meet in a point: the point is on the end of the line.
            let pen = kurbo::Stroke::new(width).with_join(kurbo::Join::Miter).with_caps(kurbo::Cap::Butt);
            let point = long.hypot(half) / half;
            let inset = width / 2.0 * if point < pen.miter_limit { point } else { 1.0 / point };
            let mut open = BezPath::new();
            open.move_to(at(-long - inset, half));
            open.line_to(at(-inset, 0.0));
            open.line_to(at(-long - inset, -half));
            (kurbo::stroke(open, &pen, &kurbo::StrokeOpts::default(), TOLERANCE), (width / 2.0 * long / half).max(inset).min(long))
        }
    };
    out.push(head);
    Some(covered)
}

/// The geometry of preset `name` in a `w` × `h` box at the origin: its sub-paths, each with how
/// it is filled and whether it is stroked, and its text box. Adjust values not given (or not
/// finite) take the preset's defaults; an unknown preset is a rectangle.
pub fn preset_geometry(name: &str, adj: &[f64], w: f64, h: f64) -> Option<Geometry> {
    let defaults = kition_office_core::preset::info(name).map(|i| i.defaults).unwrap_or(&[]);
    let adj: Vec<f64> = adj.iter().enumerate().map(|(i, v)| if v.is_finite() { *v } else { defaults.get(i).copied().unwrap_or(0.0) }).collect();
    kition_office_core::preset::build(name, w.max(0.0), h.max(0.0), &adj)
        .or_else(|| kition_office_core::preset::build("rect", w.max(0.0), h.max(0.0), &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_presets_come_from_the_catalog() {
        let star = shape_outline(&Geom::preset("star5"), 10.0, 20.0, 100.0, 50.0).unwrap();
        let bb = star.bounding_box();
        assert!((bb.x0 - 10.0).abs() < 0.5 && (bb.x1 - 110.0).abs() < 0.5, "{bb:?}");
        assert!(shape_outline(&Geom::preset("heart"), 0.0, 0.0, 10.0, 10.0).is_some());
        // A preset with a guide given and one not: the other takes its default.
        let arrow = Geom::Preset { preset: "rightArrow".into(), adjust: [("adj2".to_string(), 20000.0)].into_iter().collect() };
        assert!(shape_outline(&arrow, 0.0, 0.0, 100.0, 40.0).is_some());
        assert!(shape_outline(&Geom::preset("line"), 0.0, 0.0, 10.0, 10.0).is_some());
        assert!(shape_outline(&Geom::preset("ellipse"), f64::NAN, 0.0, 10.0, 10.0).is_none());
        // An unknown preset falls back to the frame.
        assert!(shape_outline(&Geom::preset("noSuchShape"), 0.0, 0.0, 10.0, 10.0).is_some());
    }

    #[test]
    fn the_faces_of_a_solid_are_lighter_and_darker_than_its_fill() {
        let modes = |preset: &str| -> Vec<FillMode> { shape_parts(&Geom::preset(preset), 0.0, 0.0, 100.0, 80.0).iter().map(|p| p.fill).collect() };
        assert!(modes("cube").contains(&FillMode::LightenLess) && modes("cube").contains(&FillMode::DarkenLess), "{:?}", modes("cube"));
        assert!(modes("smileyFace").contains(&FillMode::DarkenLess), "{:?}", modes("smileyFace"));
        let gray = Rgb(100, 100, 100);
        let shades = [FillMode::Norm, FillMode::Lighten, FillMode::LightenLess, FillMode::Darken, FillMode::DarkenLess].map(|m| shaded(gray, m).0);
        assert_eq!(shades, [100, 162, 131, 60, 80]);
    }

    #[test]
    fn an_arrowhead_points_along_its_line_and_the_line_stops_inside_it() {
        let mut line = BezPath::new();
        line.move_to((0.0, 0.0));
        line.line_to((100.0, 0.0));
        let end = |kind| Some(LineEnd { kind, ..Default::default() });
        for kind in [LineEndKind::Triangle, LineEndKind::Stealth, LineEndKind::Arrow] {
            let (shaft, heads) = with_ends(&line, 1.0, None, end(kind));
            let [head] = heads.as_slice() else { panic!("{kind:?}: one arrowhead, not {}", heads.len()) };
            let head = head.bounding_box();
            // Its point is on the end of the line; three times two points long, and an open one a line's
            // width more.
            let long = if kind == LineEndKind::Arrow { 6.0..=7.5 } else { 5.99..=6.01 };
            assert!((head.x1 - 100.0).abs() < 0.01 && long.contains(&head.width()), "{kind:?}: {head:?}");
            let shaft = shaft.bounding_box();
            assert!(shaft.x0 == 0.0 && shaft.x1 > head.x0 && shaft.x1 < 99.5, "{kind:?}: {shaft:?}");
        }
        for kind in [LineEndKind::Diamond, LineEndKind::Oval] {
            let (_, heads) = with_ends(&line, 1.0, end(kind), None);
            let head = heads.first().map(|h| h.bounding_box()).unwrap_or_default();
            assert!((head.x0 + 3.0).abs() < 0.02 && (head.x1 - 3.0).abs() < 0.02 && (head.height() - 6.0).abs() < 0.02, "{kind:?}: {head:?}");
        }
        // The three sizes, of a line four points wide.
        for (size, long) in [(LineEndSize::Small, 8.0), (LineEndSize::Medium, 12.0), (LineEndSize::Large, 20.0)] {
            let end = LineEnd { kind: LineEndKind::Triangle, width: size, length: size };
            let (_, heads) = with_ends(&line, 4.0, Some(end), None);
            let head = heads.first().map(|h| h.bounding_box()).unwrap_or_default();
            assert!((head.width() - long).abs() < 0.01 && (head.height() - long).abs() < 0.01, "{size:?}: {head:?}");
        }
        // A line without arrowheads, and one that closes, are drawn whole.
        assert_eq!(with_ends(&line, 1.0, None, end(LineEndKind::None)), (line.clone(), Vec::new()));
        let around = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        assert_eq!(with_ends(&around, 1.0, end(LineEndKind::Triangle), None), (around.clone(), Vec::new()));
        // One shorter than its arrowheads is covered by them.
        let mut short = BezPath::new();
        short.move_to((0.0, 0.0));
        short.line_to((4.0, 0.0));
        let (shaft, heads) = with_ends(&short, 1.0, end(LineEndKind::Triangle), end(LineEndKind::Triangle));
        assert_eq!((shaft.elements().len(), heads.len()), (0, 2));
    }
}
