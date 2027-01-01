//! How a chart's bars, slices and areas are painted: the fill (solid, gradient or pattern) and
//! outline of a `c:spPr`, resolved against the chart's theme colours.
//!
//! A pattern is drawn as its background and its lines, cut to the outline it fills; a pattern of
//! dots, checks or bricks as the tone its foreground gives its background.

use kition_doc_doc::drawing::{Effects, Fill, Gradient, GradientStop, Line, solid_line};
use kition_doc_doc::graphic::{GraphicItem, PathSeg};
use kition_doc_doc::props::Rgb;

use super::dml;
use super::drawing_color::{color, fill_colour, over_white};
use crate::units::{int, measure};
use crate::xml::El;

/// Most lines of a pattern drawn in one outline.
const MAX_LINES: usize = 2_000;
/// Straight pieces a curve is cut into where a pattern's lines meet it.
const CURVE_STEPS: u32 = 12;
/// Width of an outline that names none, points (DrawingML's 9525 EMU).
const OUTLINE_W: f32 = 0.75;

/// Parallel lines of a pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hatch {
    /// The direction across the lines (a unit vector, y down).
    across: (f32, f32),
    /// Distance between the lines' middles, and their width, points.
    step: f32,
    width: f32,
}

/// The lines of pattern `preset` (its stored word); none for one that is not lines.
fn hatches(preset: &str) -> Vec<Hatch> {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const DOWN: (f32, f32) = (0.0, 1.0);
    const RIGHT: (f32, f32) = (1.0, 0.0);
    /// Across lines that run up to the right, and down to the right.
    const RISING: (f32, f32) = (D, D);
    const FALLING: (f32, f32) = (D, -D);
    // A pattern is a tile of 8 x 8 pixels of 0.75 pt: lines every 8, 4 or 2 of them.
    let line = |across: (f32, f32), every: f32, thick: f32| {
        let k = if across.0 != 0.0 && across.1 != 0.0 { 0.75 * D } else { 0.75 };
        Hatch { across, step: every * k, width: thick * k }
    };
    match preset {
        "horizontal" => vec![line(DOWN, 8.0, 1.0)],
        "vertical" => vec![line(RIGHT, 8.0, 1.0)],
        "lightHorizontal" | "dashedHorizontal" => vec![line(DOWN, 4.0, 1.0)],
        "lightVertical" | "dashedVertical" => vec![line(RIGHT, 4.0, 1.0)],
        "darkHorizontal" => vec![line(DOWN, 4.0, 2.0)],
        "darkVertical" => vec![line(RIGHT, 4.0, 2.0)],
        "narrowHorizontal" => vec![line(DOWN, 2.0, 1.0)],
        "narrowVertical" => vec![line(RIGHT, 2.0, 1.0)],
        "upwardDiagonal" => vec![line(RISING, 8.0, 1.0)],
        "downwardDiagonal" => vec![line(FALLING, 8.0, 1.0)],
        "lightUpwardDiagonal" | "dashedUpwardDiagonal" => vec![line(RISING, 4.0, 1.0)],
        "lightDownwardDiagonal" | "dashedDownwardDiagonal" => vec![line(FALLING, 4.0, 1.0)],
        "darkUpwardDiagonal" => vec![line(RISING, 4.0, 2.0)],
        "darkDownwardDiagonal" => vec![line(FALLING, 4.0, 2.0)],
        "wideUpwardDiagonal" => vec![line(RISING, 8.0, 3.0)],
        "wideDownwardDiagonal" => vec![line(FALLING, 8.0, 3.0)],
        "cross" | "largeGrid" => vec![line(DOWN, 8.0, 1.0), line(RIGHT, 8.0, 1.0)],
        "smallGrid" => vec![line(DOWN, 4.0, 1.0), line(RIGHT, 4.0, 1.0)],
        "diagonalCross" | "outlinedDiamond" => vec![line(RISING, 8.0, 1.0), line(FALLING, 8.0, 1.0)],
        _ => Vec::new(),
    }
}

/// How much of a pattern that is not lines its foreground covers, 0..1.
fn tone(preset: &str) -> f64 {
    match preset.strip_prefix("percent").and_then(|n| n.parse::<f64>().ok()) {
        Some(n) => (n / 100.0).clamp(0.0, 1.0),
        None => match preset {
            "smallCheck" | "largeCheck" | "solidDiamond" | "plaid" | "sphere" | "weave" => 0.5,
            "trellis" => 0.75,
            "dottedGrid" | "dottedDiamond" | "divot" => 0.125,
            _ => 0.25,
        },
    }
}

/// `share` of `fg` over `bg`.
fn blend(fg: Rgb, bg: Rgb, share: f64) -> Rgb {
    let mix = |f: u8, b: u8| (f64::from(b) + (f64::from(f) - f64::from(b)) * share).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
}

/// What fills an outline: its fill, and the lines of a pattern over it in their colour.
#[derive(Clone, Debug, PartialEq)]
struct Body {
    fill: Fill,
    lines: Vec<Hatch>,
    ink: Rgb,
}

impl Body {
    fn flat(c: Rgb) -> Body {
        Body { fill: Fill::Solid(c.into()), lines: Vec::new(), ink: c }
    }
    /// The fill `sp` names; `None` when it names none (or one that is not drawn: a picture).
    fn read(sp: &El, theme: &[Rgb]) -> Option<Body> {
        let f = sp.els().find(|e| matches!(e.name.as_str(), "a:noFill" | "a:solidFill" | "a:gradFill" | "a:pattFill"))?;
        match f.name.as_str() {
            "a:noFill" => Some(Body { fill: Fill::None, lines: Vec::new(), ink: Rgb::WHITE }),
            "a:gradFill" => gradient(f, theme).map(|g| Body { fill: Fill::Gradient(g), lines: Vec::new(), ink: Rgb::WHITE }),
            "a:pattFill" => {
                let Some(Fill::Pattern(p)) = dml::fill(f) else { return None };
                let ink = f.child("a:fgClr").and_then(|c| color(c, theme)).unwrap_or(Rgb::BLACK);
                let paper = f.child("a:bgClr").and_then(|c| color(c, theme)).unwrap_or(Rgb::WHITE);
                let lines = hatches(&p.preset);
                let under = if lines.is_empty() { blend(ink, paper, tone(&p.preset)) } else { paper };
                Some(Body { fill: Fill::Solid(under.into()), lines, ink })
            }
            _ => None,
        }
        .or_else(|| fill_colour(sp, theme).map(Body::flat))
    }
}

/// A gradient fill with its colours resolved, a see-through one as it shows on a white page.
fn gradient(f: &El, theme: &[Rgb]) -> Option<Gradient> {
    let Some(Fill::Gradient(read)) = dml::fill(f) else { return None };
    let mut stops: Vec<GradientStop> = f
        .child("a:gsLst")?
        .children("a:gs")
        .take(32)
        .filter_map(|s| {
            let pos = s.attr("pos").and_then(int).map_or(0.0, |v| (v as f64 / 100_000.0).clamp(0.0, 1.0));
            let c = over_white(color(s, theme)?, kition_office_core::drawingml::opacity(s));
            Some(GradientStop { pos, color: kition_doc_doc::color::Color::rgb(c.into()) })
        })
        .collect();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    (stops.len() > 1).then_some(Gradient { stops, ..read })
}

/// The paint a `c:spPr` states: what it leaves out is the chart's to choose.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Look {
    body: Option<Body>,
    outline: Option<(Rgb, f32)>,
}

impl Look {
    pub(super) fn read(sp: &El, theme: &[Rgb]) -> Look {
        let ln = sp.child("a:ln");
        let width = ln.and_then(|l| l.attr("w")).and_then(|v| measure(v, 12_700.0)).map_or(OUTLINE_W, |w| w.clamp(0.0, 20.0));
        Look { body: Body::read(sp, theme), outline: ln.and_then(|l| fill_colour(l, theme)).map(|c| (c, width)) }
    }
    /// The paint of what has this look, `auto` where it states no fill.
    pub(super) fn over(&self, auto: &Paint) -> Paint {
        Paint { body: self.body.clone().unwrap_or_else(|| auto.body.clone()), outline: self.outline }
    }
    /// Its outline around a fill of `c`, whatever fill it states.
    pub(super) fn around(&self, c: Rgb) -> Paint {
        Paint { body: Body::flat(c), outline: self.outline }
    }
}

/// How a bar, slice or area is painted.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Paint {
    body: Body,
    outline: Option<(Rgb, f32)>,
}

impl Paint {
    /// A plain fill of `c`, without an outline.
    pub(super) fn flat(c: Rgb) -> Paint {
        Paint { body: Body::flat(c), outline: None }
    }

    /// Paints the outline `segs`.
    pub(super) fn draw(&self, out: &mut Vec<GraphicItem>, segs: Vec<PathSeg>) {
        if segs.is_empty() {
            return;
        }
        let lines = self.pattern(&segs);
        if lines.is_empty() {
            if self.body.fill != Fill::None || self.outline.is_some() {
                out.push(GraphicItem::Path { segs, fill: self.body.fill.clone(), stroke: self.pen(), effects: Effects::default() });
            }
            return;
        }
        out.push(GraphicItem::Path { segs: segs.clone(), fill: self.body.fill.clone(), stroke: Line::default(), effects: Effects::default() });
        out.extend(lines);
        if self.outline.is_some() {
            out.push(GraphicItem::Path { segs, fill: Fill::None, stroke: self.pen(), effects: Effects::default() });
        }
    }

    /// Paints a legend's square of `size` points at (`x`, `y`), its outline no wider than a hairline.
    pub(super) fn swatch(&self, out: &mut Vec<GraphicItem>, x: f32, y: f32, size: f32) {
        let thin = Paint { outline: self.outline.map(|(c, w)| (c, w.min(OUTLINE_W))), ..self.clone() };
        let geometry = kition_doc_doc::drawing::rect();
        out.push(GraphicItem::Shape {
            rect: [x, y, size, size],
            geometry,
            fill: thin.body.fill.clone(),
            stroke: thin.pen(),
            effects: Effects::default(),
        });
        let (r, b) = (x + size, y + size);
        out.extend(thin.pattern(&[PathSeg::Move(x, y), PathSeg::Line(r, y), PathSeg::Line(r, b), PathSeg::Line(x, b), PathSeg::Close]));
    }

    fn pen(&self) -> Line {
        self.outline.map_or_else(Line::default, |(c, w)| solid_line(c.into(), w))
    }

    /// The lines of the pattern inside `segs`, a path for each direction they run in.
    fn pattern(&self, segs: &[PathSeg]) -> Vec<GraphicItem> {
        if self.body.lines.is_empty() {
            return Vec::new();
        }
        let edges = edges(segs);
        let path = |h: &Hatch| GraphicItem::path(lines_inside(&edges, h), None, Some(self.body.ink), h.width);
        self.body.lines.iter().map(path).filter(|item| !matches!(item, GraphicItem::Path { segs, .. } if segs.is_empty())).collect()
    }
}

type Pt = (f32, f32);

/// The straight edges of the closed outlines in `segs`, curves cut into pieces.
fn edges(segs: &[PathSeg]) -> Vec<(Pt, Pt)> {
    let mut out: Vec<(Pt, Pt)> = Vec::new();
    let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
    let mut to = |at: &mut Pt, p: Pt| {
        if *at != p {
            out.push((*at, p));
        }
        *at = p;
    };
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => {
                to(&mut at, start);
                (start, at) = ((x, y), (x, y));
            }
            PathSeg::Line(x, y) => to(&mut at, (x, y)),
            PathSeg::Cubic(x1, y1, x2, y2, x, y) => {
                let from = at;
                for k in 1..=CURVE_STEPS {
                    let t = k as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let on = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    to(&mut at, (on(from.0, x1, x2, x), on(from.1, y1, y2, y)));
                }
            }
            PathSeg::Close => to(&mut at, start),
        }
    }
    to(&mut at, start);
    out
}

/// The pieces of `h`'s lines inside the outline `edges` (even-odd).
fn lines_inside(edges: &[(Pt, Pt)], h: &Hatch) -> Vec<PathSeg> {
    let (nx, ny) = h.across;
    let across = |p: Pt| p.0 * nx + p.1 * ny;
    let (lo, hi) = edges.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), (p, _)| (lo.min(across(*p)), hi.max(across(*p))));
    if !(lo.is_finite() && hi.is_finite() && h.step > 0.0) {
        return Vec::new();
    }
    // The lines of neighbouring outlines meet: they are counted from the chart's corner.
    let first = (lo / h.step).ceil();
    let count = (((hi / h.step).floor() - first).max(-1.0) + 1.0).min(MAX_LINES as f32) as usize;
    let mut segs = Vec::new();
    for k in 0..count {
        let level = (first + k as f32) * h.step;
        let mut hits: Vec<Pt> = edges
            .iter()
            .filter_map(|(a, b)| {
                let (da, db) = (across(*a) - level, across(*b) - level);
                ((da < 0.0) != (db < 0.0)).then(|| {
                    let t = da / (da - db);
                    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
                })
            })
            .collect();
        // Along the line, which runs at a right angle to `across`.
        hits.sort_by(|p, q| (p.1 * nx - p.0 * ny).total_cmp(&(q.1 * nx - q.0 * ny)));
        for [p, q] in hits.as_chunks::<2>().0 {
            segs.push(PathSeg::Move(p.0, p.1));
            segs.push(PathSeg::Line(q.0, q.1));
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_doc_doc::THEME_COLORS;

    const SQUARE: [PathSeg; 5] =
        [PathSeg::Move(0.0, 0.0), PathSeg::Line(30.0, 0.0), PathSeg::Line(30.0, 30.0), PathSeg::Line(0.0, 30.0), PathSeg::Close];

    fn look(inner: &str) -> Look {
        let x = format!(
            r#"<c:spPr xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{inner}</c:spPr>"#
        );
        Look::read(&crate::xml::parse(x.as_bytes()).unwrap(), &THEME_COLORS)
    }

    fn drawn(inner: &str) -> Vec<GraphicItem> {
        let mut out = Vec::new();
        look(inner).over(&Paint::flat(Rgb(1, 2, 3))).draw(&mut out, SQUARE.to_vec());
        out
    }

    fn solid(c: Rgb) -> Fill {
        Fill::Solid(c.into())
    }

    #[test]
    fn a_pattern_is_its_background_its_lines_and_its_outline() {
        let items = drawn(
            r#"<a:pattFill prst="ltVert"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="00FF00"/></a:bgClr></a:pattFill><a:ln w="12700"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>"#,
        );
        let [GraphicItem::Path { fill: under, .. }, GraphicItem::Path { segs, stroke, .. }, GraphicItem::Path { fill: none, stroke: outline, .. }] =
            items.as_slice()
        else {
            panic!("{items:?}")
        };
        assert_eq!((under, none), (&solid(Rgb(0, 0xFF, 0)), &Fill::None));
        assert_eq!(stroke.fill, Some(solid(Rgb(0xFF, 0, 0))));
        assert_eq!((outline.fill.as_ref(), outline.width), (Some(&solid(Rgb(0, 0, 0xFF))), Some(1.0)));
        // A line every 3 pt of the 30, from top to bottom.
        assert_eq!(segs.len(), 2 * 10, "{segs:?}");
        assert!(segs.chunks(2).all(|l| matches!(l, [PathSeg::Move(x, a), PathSeg::Line(z, b)] if x == z && (a - b).abs() == 30.0)));
    }

    #[test]
    fn a_patterns_lines_stay_inside_its_outline() {
        for prst in ["wdUpDiag", "dkDnDiag", "diagCross", "smGrid", "narHorz"] {
            let items = drawn(&format!(r#"<a:pattFill prst="{prst}"/>"#));
            assert!(items.len() > 1, "{prst}");
            for item in &items[1..] {
                let GraphicItem::Path { segs, .. } = item else { panic!() };
                let inside = |v: f32| (-0.01..=30.01).contains(&v);
                assert!(segs.iter().all(|s| matches!(s, PathSeg::Move(x, y) | PathSeg::Line(x, y) if inside(*x) && inside(*y))), "{prst}: {segs:?}");
            }
        }
    }

    #[test]
    fn dots_are_a_tone_and_an_empty_fill_is_empty() {
        let half =
            r#"<a:pattFill prst="pct50"><a:fgClr><a:srgbClr val="000000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#;
        let items = drawn(half);
        assert!(matches!(items.as_slice(), [GraphicItem::Path { fill, .. }] if *fill == solid(Rgb(0x80, 0x80, 0x80))), "{items:?}");
        assert!(drawn("<a:noFill/>").is_empty());
        // No fill stated: the one the chart gives.
        assert!(
            matches!(drawn("<a:ln><a:noFill/></a:ln>").as_slice(), [GraphicItem::Path { fill, stroke, .. }] if *fill == solid(Rgb(1, 2, 3)) && stroke.fill.is_none())
        );
    }

    #[test]
    fn a_gradient_keeps_its_stops_in_order_and_its_angle() {
        let items = drawn(
            r#"<a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
        );
        let [GraphicItem::Path { fill: Fill::Gradient(g), .. }] = items.as_slice() else { panic!("{items:?}") };
        assert_eq!(g.angle, 90.0);
        let stops: Vec<(f64, Rgb)> = g.stops.iter().map(|s| (s.pos, kition_doc_doc::drawing::rgb_of(&s.color))).collect();
        assert_eq!(stops, vec![(0.0, THEME_COLORS[4]), (1.0, Rgb(0, 0, 0xFF))]);
    }
}
