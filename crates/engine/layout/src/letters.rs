//! How a run's letters are drawn when they look like more than text in one colour: outlined,
//! filled with a gradient or not at all, with a shadow, a glow or a reflection.
//!
//! Such letters are drawn as paths. Letters whose fill alone is another are in the file as text
//! too, unseen under their paths, so that they are found, selected and copied like any other.

use std::sync::Arc;

use kition_doc_doc::color::Palette;
use kition_doc_doc::drawing::{Fill, Gradient, GradientStop, fill_gradient, fill_rgb, gradient_at};
use kition_doc_doc::effects::{bands, opacity, sanitized};
use kition_doc_doc::graphic::PathSeg;
use kition_doc_doc::props::{Rgb, TextOutline};
use kition_doc_doc::text_look::TextLook;
use kition_doc_geom::Rect;
use kition_office_core::stored::{Effects, RectAlign, Reflection, Shadow};
use kurbo::{Affine, BezPath, Point, Shape as _};

use crate::display::{Draw, PathGradient, Pen, SYNTHETIC_BOLD, filled, glyph_outlines, path_segs};

/// How closely the edge of a stroked letter follows it, points.
const TOLERANCE: f64 = 0.05;

/// A run of letters as laid out.
pub(crate) struct Letters<'a> {
    /// The letters as text in one colour ([`Draw::Glyphs`]).
    pub run: Draw,
    pub color: Rgb,
    /// How opaque the text around is drawn (a header faded while the body is edited).
    pub alpha: f32,
    pub look: Option<&'a TextLook>,
    pub outline: Option<TextOutline>,
    /// Drawn as ink, not text ([`kition_doc_doc::props::CharProps::text_blur`]).
    pub ink: bool,
    /// Turned one by one after this: drawn as text, in one colour.
    pub turned: bool,
    /// The box of the text that shares the look, on its line: what a gradient runs across and a
    /// shadow is scaled from.
    pub area: Rect,
    /// Where the letters stand: the line a reflection is mirrored about.
    pub baseline: f32,
    pub palette: &'a Palette,
}

/// What letters are filled with.
#[derive(Clone)]
struct Paint {
    color: Option<Rgb>,
    alpha: f32,
    gradient: Option<Gradient>,
}

impl Letters<'_> {
    /// The letters' own draws, added to `out`.
    pub fn draw(self, out: &mut Vec<Draw>) {
        // An emoji has colours of its own, whatever the letters beside it are painted with.
        if matches!(&self.run, Draw::Glyphs { face, .. } if face.named(kition_doc_fonts::EMOJI_FAMILY)) {
            return out.push(with_alpha(self.run, self.alpha));
        }
        let mut paint = self.paint();
        if self.turned {
            paint.gradient = None;
        }
        if let Some(outline) = self.outline {
            // Outlined letters are filled and stroked, not text.
            let look = self.look.and_then(|look| look.outline_color.as_ref()).and_then(|c| self.palette.resolve(c));
            let stroke = look.unwrap_or_else(|| outline.stroke.resolve(self.palette));
            out.extend(self.path().map(|path| self.painted(&path, &paint, Some((stroke, outline.width)))));
        } else if self.ink {
            out.extend(self.path().filter(|_| paint.color.is_some()).map(|path| self.painted(&path, &paint, None)));
        } else if paint.gradient.is_some() {
            let path = self.path().map(|path| self.painted(&path, &paint, None));
            out.push(with_alpha(self.run, 0.0));
            out.extend(path);
        } else {
            let (own, alpha) = paint.color.map_or((self.color, 0.0), |color| (color, paint.alpha));
            let mut run = with_alpha(self.run, alpha);
            if let Draw::Glyphs { color, .. } = &mut run {
                *color = own;
            }
            out.push(run);
        }
    }

    /// The effects behind the letters, added to `out`: their reflection, shadow and glow.
    pub fn draw_behind(&self, out: &mut Vec<Draw>) {
        let size = if let Draw::Glyphs { size, .. } = &self.run { *size } else { return };
        let Some(look) = self.look.filter(|look| has_effects(look)).map(|look| sized(look, size)) else { return };
        let Some(path) = self.path() else { return };
        let paint = self.paint();
        let rim = self.outline.map(|o| (o.stroke.resolve(self.palette), f64::from(o.width) / 2.0));
        if let Some(reflection) = &look.reflection {
            self.reflection(&path, &paint, rim, reflection, out);
        }
        let solid = paint.color.is_some();
        let rim = rim.map_or(0.0, |r| r.1);
        if let Some(s) = look.shadow
            && let Some(color) = self.palette.resolve(&s.color)
        {
            let place = shadow_place(&s, self.area);
            // Blurring spreads the colour and adds none: what is around the letters (it fades out
            // over half the blur, from half as dark as they are) is missing in them.
            let (blur, thick) = (s.blur as f32, thickness(&path, solid, rim) as f32);
            let left = if blur > 0.0 { thick / (thick + blur / 4.0) } else { 1.0 };
            let steps = bands(-blur / 2.0, blur / 2.0, opacity(&s.color) * left);
            self.grown(&path, solid, rim, color, &steps, place, out);
        }
        if let Some(g) = look.glow
            && let Some(color) = self.palette.resolve(&g.color)
        {
            self.grown(&path, solid, rim, color, &bands(0.0, g.size as f32, opacity(&g.color)), Affine::IDENTITY, out);
        }
    }

    /// The letters' outlines as one path, as heavy as they are drawn (outlined letters are not
    /// emboldened: their edges would show inside them). `None` for letters without any (spaces).
    fn path(&self) -> Option<BezPath> {
        let (_, letters) = glyph_outlines(&self.run)?;
        let path = BezPath::from_iter(letters.iter().flat_map(|p| p.elements().iter().copied()));
        if path.elements().is_empty() {
            return None;
        }
        match &self.run {
            Draw::Glyphs { synth_bold: true, size, .. } if self.outline.is_none() => silhouette(&path, true, f64::from(*size) * SYNTHETIC_BOLD / 2.0),
            _ => Some(path),
        }
    }

    fn paint(&self) -> Paint {
        let plain = Paint { color: Some(self.color), alpha: self.alpha, gradient: None };
        let fill = self.look.and_then(|look| look.fill.as_ref());
        // Outlined letters are told apart by their outline when nothing is inside.
        let hollow = self.outline.is_some_and(|o| o.fill == Some(None)) && !matches!(fill, Some(Fill::Gradient(_)));
        match fill {
            _ if hollow => Paint { color: None, ..plain },
            None => match self.outline.and_then(|o| o.fill) {
                Some(inside) => Paint { color: inside.map(|c| c.resolve(self.palette)), ..plain },
                None => plain,
            },
            Some(Fill::None) => Paint { color: None, ..plain },
            Some(fill @ Fill::Gradient(_)) => {
                let gradient = fill_gradient(fill, self.palette).map(|g| faded(g, self.alpha));
                Paint { color: fill_rgb(fill, self.palette), gradient, ..plain }
            }
            Some(fill) => Paint {
                color: Some(fill_rgb(fill, self.palette).unwrap_or(self.color)),
                alpha: self.alpha * kition_doc_doc::drawing::fill_alpha(fill),
                gradient: None,
            },
        }
    }

    fn painted(&self, path: &BezPath, paint: &Paint, stroke: Option<(Rgb, f32)>) -> Draw {
        Draw::Path {
            segs: segs(path),
            fill: paint.color,
            fill_alpha: paint.alpha,
            gradient: paint.gradient.clone().map(|gradient| Arc::new(PathGradient { gradient, rect: self.area })),
            stroke: stroke.map(|s| s.0),
            stroke_width: stroke.map_or(0.0, |s| s.1),
            pen: Box::new(Pen { alpha: self.alpha, ..Pen::default() }),
        }
    }

    /// The silhouette of `path` (`solid` letters, or the outline alone, `rim` points to each side)
    /// in `color`, once for each of `steps`, as much larger and as opaque as it says.
    #[allow(clippy::too_many_arguments)]
    fn grown(&self, path: &BezPath, solid: bool, rim: f64, color: Rgb, steps: &[(f32, f32)], place: Affine, out: &mut Vec<Draw>) {
        // Letters are thin: a step that would make them smaller leaves them as they are, and all
        // such steps are drawn as one.
        let within = 1.0 - steps.iter().filter(|(grow, _)| *grow <= 0.0).map(|(_, a)| 1.0 - a).product::<f32>();
        let within = (within > 0.0).then_some((0.0, within));
        for (grow, alpha) in within.into_iter().chain(steps.iter().copied().filter(|(grow, _)| *grow > 0.0)) {
            let Some(shape) = silhouette(path, solid, rim + f64::from(grow)) else { continue };
            out.push(filled(segs(&(place * shape)), color, alpha * self.alpha));
        }
    }

    /// The letters mirrored about their baseline, fading out away from it.
    fn reflection(&self, path: &BezPath, paint: &Paint, rim: Option<(Rgb, f64)>, r: &Reflection, out: &mut Vec<Draw>) {
        let area = standing(rect(self.area), self.baseline);
        let place = mirror(r, area);
        // From the edge next to the letters to the far one.
        let (near, far) = ((place * Point::new(area.x0, area.y1)).y, (place * Point::new(area.x0, area.y0)).y);
        let span = Rect::new(self.area.x, near.min(far) as f32, self.area.w, (far - near).abs() as f32);
        let shown = |at: f64| {
            let along = ((at - r.start_pos) / (r.end_pos - r.start_pos)).clamp(0.0, 1.0);
            r.start_alpha + (r.end_alpha - r.start_alpha) * along
        };
        // The letters' colour at the place `at` shows, from the bottom of the letters up.
        let color = |at: f64| match &paint.gradient {
            Some(g) if g.path.is_none() && (g.angle - 90.0).abs() < 45.0 => Some(gradient_at(g, (1.0 - at) as f32)),
            Some(g) if g.path.is_none() && (g.angle - 270.0).abs() < 45.0 => Some(gradient_at(g, at as f32)),
            Some(g) => Some(gradient_at(g, 0.5)),
            None => paint.color,
        };
        let mut fade = |path: &BezPath, color: &dyn Fn(f64) -> Option<Rgb>, alpha: f32| {
            let stop = |at: f64| {
                let shown = (shown(at) * f64::from(alpha)).clamp(0.0, 1.0);
                Some(GradientStop { pos: at, color: kition_doc_doc::Color::from(color(at)?).with_alpha(shown) })
            };
            // The colour of a gradient is told at a few places between the ends of the fade.
            let steps = if paint.gradient.is_some() { 6 } else { 1 };
            let places = (0..=steps).map(|i| r.start_pos + (r.end_pos - r.start_pos) * f64::from(i) / f64::from(steps));
            let stops: Vec<GradientStop> = places.filter_map(stop).collect();
            let Some(first) = stops.first().map(|s| kition_doc_doc::drawing::rgb_of(&s.color)) else { return };
            let gradient = Gradient::linear(stops, if far >= near { 90.0 } else { 270.0 });
            out.push(Draw::Path {
                segs: segs(&(place * path.clone())),
                fill: Some(first),
                fill_alpha: 1.0,
                gradient: Some(Arc::new(PathGradient { gradient, rect: span })),
                stroke: None,
                stroke_width: 0.0,
                pen: Box::default(),
            });
        };
        fade(path, &color, paint.alpha);
        if let Some((color, half)) = rim
            && let Some(ring) = silhouette(path, false, half)
        {
            fade(&ring, &|_| Some(color), self.alpha);
        }
    }
}

/// `run` at another opacity.
fn with_alpha(mut run: Draw, to: f32) -> Draw {
    if let Draw::Glyphs { alpha, .. } = &mut run {
        *alpha = to;
    }
    run
}

fn segs(path: &BezPath) -> Vec<PathSeg> {
    let mut out = Vec::new();
    path_segs(path, &mut out);
    out
}

/// `g` drawn at `alpha`, over the opacity of its own colours.
fn faded(mut g: Gradient, alpha: f32) -> Gradient {
    if alpha < 1.0 {
        for stop in &mut g.stops {
            stop.color = stop.color.clone().with_alpha(f64::from(opacity(&stop.color) * alpha));
        }
    }
    g
}

/// The letters of `path` grown by `by` points on every side; not `solid`, the edge alone, `by`
/// points to each side of it. One path to be filled at once, so that no part is covered twice.
fn silhouette(path: &BezPath, solid: bool, by: f64) -> Option<BezPath> {
    if by <= 0.01 {
        return solid.then(|| path.clone());
    }
    let pen = kurbo::Stroke::new(2.0 * by).with_join(kurbo::Join::Round).with_caps(kurbo::Cap::Round);
    let mut edge = kurbo::stroke(path.elements().iter().copied(), &pen, &kurbo::StrokeOpts::default(), TOLERANCE);
    if solid {
        // Wound the same way, so that they add up where they overlap.
        if (edge.area() < 0.0) != (path.area() < 0.0) {
            edge = edge.reverse_subpaths();
        }
        edge.extend(path.elements().iter().copied());
    }
    Some(edge)
}

/// How thick the lines of the letters of `path` are on average, drawn as [`silhouette`] does.
fn thickness(path: &BezPath, solid: bool, by: f64) -> f64 {
    let around = path.perimeter(TOLERANCE);
    let inside = if solid && around > 0.0 { 2.0 * path.area().abs() / around } else { 0.0 };
    inside + 2.0 * by
}

fn rect(r: Rect) -> kurbo::Rect {
    kurbo::Rect::new(f64::from(r.x), f64::from(r.y), f64::from(r.right()), f64::from(r.bottom()))
}

/// The point of `r` an effect is scaled and skewed from.
fn anchor(r: kurbo::Rect, align: RectAlign) -> Point {
    let x = match align {
        RectAlign::TopLeft | RectAlign::Left | RectAlign::BottomLeft => r.x0,
        RectAlign::TopRight | RectAlign::Right | RectAlign::BottomRight => r.x1,
        _ => r.center().x,
    };
    let y = match align {
        RectAlign::TopLeft | RectAlign::Top | RectAlign::TopRight => r.y0,
        RectAlign::BottomLeft | RectAlign::Bottom | RectAlign::BottomRight => r.y1,
        _ => r.center().y,
    };
    Point::new(x, y)
}

/// Scaled by `sx` and `sy` and skewed by `kx` and `ky` degrees about `at`.
fn about(at: Point, sx: f64, sy: f64, kx: f64, ky: f64) -> Affine {
    let skew = |deg: f64| deg.clamp(-85.0, 85.0).to_radians().tan();
    Affine::translate(at.to_vec2()) * Affine::new([sx, skew(ky), skew(kx), sy, 0.0, 0.0]) * Affine::translate(-at.to_vec2())
}

/// The part of the box `area` above the baseline of its letters.
fn standing(area: kurbo::Rect, baseline: f32) -> kurbo::Rect {
    kurbo::Rect::new(area.x0, area.y0, area.x1, f64::from(baseline).clamp(area.y0, area.y1))
}

/// Where letters standing in `area` are mirrored to.
fn mirror(r: &Reflection, area: kurbo::Rect) -> Affine {
    let turn = r.angle.to_radians();
    Affine::translate((r.distance * turn.cos(), r.distance * turn.sin())) * about(anchor(area, r.align), r.sx, r.sy, r.kx, r.ky)
}

fn has_effects(look: &TextLook) -> bool {
    look.shadow.is_some() || look.glow.is_some() || look.reflection.is_some()
}

/// The effects `look` gives letters of `size` points. Shadows and glows are as large as they are
/// given at 72 points and smaller for smaller letters, though less so than the letters are (a shadow
/// of 20-point letters is 0.41 as large, a glow three quarters of that); a reflection's distance and
/// blur go with the size. Half points don't count.
fn sized(look: &TextLook, size: f32) -> Effects {
    let size = f64::from(size).floor().clamp(1.0, 1638.0);
    let cast = (size / 72.0).powf(0.695);
    // The colours' own limits hold here as they do for shapes.
    let mut effects =
        sanitized(&Effects { shadow: look.shadow.clone(), glow: look.glow.clone(), reflection: look.reflection.clone(), ..Default::default() });
    if let Some(shadow) = &mut effects.shadow {
        (shadow.distance, shadow.blur) = (shadow.distance * cast, shadow.blur * cast);
    }
    if let Some(glow) = &mut effects.glow {
        glow.size *= cast * 0.75;
    }
    if let Some(reflection) = &mut effects.reflection {
        (reflection.distance, reflection.blur) = (reflection.distance * size * 0.058, reflection.blur * size * 0.058);
    }
    effects
}

/// How far the effects behind letters of `size` points reach above and below their line's text,
/// `ascent` above its baseline and `descent` below: room the line has for them.
pub(crate) fn effect_room(look: &TextLook, size: f32, ascent: f32, descent: f32) -> (f32, f32) {
    if !has_effects(look) {
        return (0.0, 0.0);
    }
    let effects = sized(look, size);
    let (top, bottom) = (-f64::from(ascent), f64::from(descent));
    let (mut above, mut below) = (top, bottom);
    if let Some(shadow) = &effects.shadow {
        let cast = shadow_place(shadow, Rect::new(0.0, -ascent, 0.0, ascent + descent));
        let (from, to) = ((cast * Point::new(0.0, top)).y, (cast * Point::new(0.0, bottom)).y);
        (above, below) = (above.min(from.min(to) - shadow.blur), below.max(from.max(to) + shadow.blur));
    }
    if let Some(glow) = &effects.glow {
        (above, below) = (above.min(top - glow.size), below.max(bottom + glow.size));
    }
    if let Some(reflection) = &effects.reflection {
        let area = kurbo::Rect::new(0.0, top, 0.0, 0.0);
        // One that ends before it has faded out shows its whole text: what is past its end stays as
        // faint as the end is.
        let shown = if reflection.end_alpha * 255.0 >= 1.0 { 1.0 } else { reflection.end_pos.clamp(0.0, 1.0) };
        let end = (mirror(reflection, area) * Point::new(0.0, top * shown)).y;
        below = below.max(end + reflection.blur / 4.0);
    }
    let room = |far: f64| if far.is_finite() { far.clamp(0.0, 1584.0) as f32 } else { 0.0 };
    (room(top - above), room(below - bottom))
}

/// Where a shadow falls: scaled and skewed from its side or corner of the box `area` of what casts it, and
/// cast.
pub(crate) fn shadow_place(s: &Shadow, area: Rect) -> Affine {
    let (dx, dy) = kition_doc_doc::effects::shadow_offset(s);
    let align = s.align.unwrap_or_else(|| kition_doc_doc::effects::default_align(s));
    Affine::translate((f64::from(dx), f64::from(dy))) * about(anchor(rect(area), align), s.sx, s.sy, s.kx, s.ky)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutCache, LayoutOptions, layout};
    use kition_doc_doc::props::CharProps;
    use kition_doc_doc::{Document, Paragraph, para_block};

    /// What the letters "HI", 40 points tall, are drawn as with `effects`, all of them in blue.
    fn drawn(effects: &str) -> Vec<Draw> {
        let blue = Some(Rgb(0, 0, 255).into());
        let props = CharProps { text_effects: Some(effects.into()), size: Some(40.0), color: blue, ..Default::default() };
        let mut d = Document::new();
        d.body = vec![para_block(Paragraph::with_text("HI", props))];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        crate::display::page_display(&d, &l.pages[0], &Default::default())
    }

    /// The letters as text: what they say and how opaque they are.
    fn text(draws: &[Draw]) -> Vec<(&str, f32)> {
        draws.iter().filter_map(|d| if let Draw::Glyphs { text, alpha, .. } = d { Some((text.as_str(), *alpha)) } else { None }).collect()
    }

    /// Each path's fill, its opacity, whether that is a gradient, and its box.
    fn paths(draws: &[Draw]) -> Vec<(Option<Rgb>, f32, bool, kurbo::Rect)> {
        let one = |d: &Draw| match d {
            Draw::Path { segs, fill, fill_alpha, gradient, .. } => {
                Some((*fill, *fill_alpha, gradient.is_some(), crate::display::seg_path(segs).bounding_box()))
            }
            _ => None,
        };
        draws.iter().filter_map(one).collect()
    }

    const GRADIENT: &str = r#"<w14:textFill><w14:gradFill><w14:gsLst><w14:gs w14:pos="0"><w14:srgbClr w14:val="FF0000"/></w14:gs><w14:gs w14:pos="100000"><w14:srgbClr w14:val="00FF00"/></w14:gs></w14:gsLst><w14:lin w14:ang="5400000" w14:scaled="0"/></w14:gradFill></w14:textFill>"#;

    #[test]
    fn letters_with_a_gradient_are_painted_with_it_and_stay_text() {
        let draws = drawn(GRADIENT);
        assert_eq!(text(&draws), [("HI", 0.0)], "the text is there, unseen under the painted letters");
        let Some(Draw::Path { segs, gradient: Some(g), .. }) = draws.iter().find(|d| matches!(d, Draw::Path { .. })) else {
            panic!("letters with a gradient: {draws:?}")
        };
        assert_eq!((g.gradient.angle, g.gradient.stops.len()), (90.0, 2));
        let letters = crate::display::seg_path(segs).bounding_box();
        let across = rect(g.rect);
        assert!(across.x0 <= letters.x0 && across.x1 >= letters.x1 && across.y0 < letters.y0 && across.y1 > letters.y1, "{across:?} {letters:?}");
    }

    #[test]
    fn letters_without_a_fill_are_not_seen_and_a_solid_fill_is_their_colour() {
        let hollow = drawn("<w14:textFill><w14:noFill/></w14:textFill>");
        assert_eq!((text(&hollow), paths(&hollow).len()), (vec![("HI", 0.0)], 0));
        let green =
            r#"<w14:textFill><w14:solidFill><w14:srgbClr w14:val="00FF00"><w14:alpha w14:val="40000"/></w14:srgbClr></w14:solidFill></w14:textFill>"#;
        let draws = drawn(green);
        let look = draws.iter().find_map(|d| if let Draw::Glyphs { color, alpha, .. } = d { Some((*color, *alpha)) } else { None });
        assert_eq!(look, Some((Rgb(0, 255, 0), 0.6)));
    }

    #[test]
    fn a_shadow_a_glow_and_a_reflection_are_drawn_behind_the_letters() {
        let blue = Some(Rgb(0, 0, 255));
        // The letters are drawn last, in their own colour; what is behind them before.
        let behind = |effect: &str| {
            let draws = drawn(effect);
            let mut all = paths(&draws);
            let letters = all.pop().unwrap_or_default();
            assert_eq!((letters.0, letters.1), (blue, 1.0), "{effect}");
            (letters.3, all)
        };
        let red = r#"<w14:srgbClr w14:val="FF0000"><w14:alpha w14:val="60000"/></w14:srgbClr>"#;
        let (letters, shadow) =
            behind(&format!(r#"<w14:shadow w14:blurRad="50800" w14:dist="127000" w14:dir="0" w14:sx="100000" w14:sy="100000">{red}</w14:shadow>"#));
        // Ten points to the right; four points of blur, half of them outside the letters: 0.665 of
        // that for letters of 40 points.
        let cast = shadow.iter().map(|p| p.3).reduce(|a, b| a.union(b)).unwrap_or_default();
        assert!((cast.x1 - letters.x1 - 7.98).abs() < 0.5 && (cast.y0 - letters.y0 + 1.33).abs() < 0.5, "{cast:?} {letters:?}");
        assert!(shadow.len() > 1 && shadow.iter().all(|p| p.0 == Some(Rgb(255, 0, 0)) && p.1 < 0.41), "{shadow:?}");

        let (letters, glow) = behind(&format!(r#"<w14:glow w14:rad="101600">{red}</w14:glow>"#));
        let around = glow.iter().map(|p| p.3).reduce(|a, b| a.union(b)).unwrap_or_default();
        assert!(around.x0 < letters.x0 - 2.5 && around.x0 > letters.x0 - 4.1 && around.y1 > letters.y1 + 2.5, "{around:?} {letters:?}");

        let mirror = r#"<w14:reflection w14:blurRad="0" w14:stA="50000" w14:stPos="0" w14:endA="0" w14:endPos="50000" w14:dist="0" w14:dir="5400000" w14:sx="100000" w14:sy="-100000" w14:kx="0" w14:ky="0" w14:algn="bl"/>"#;
        let (letters, mirrored) = behind(mirror);
        let [(_, _, true, image)] = mirrored.as_slice() else { panic!("one mirror image that fades: {mirrored:?}") };
        assert!(
            (image.y0 - letters.y1).abs() < 0.1 && (image.height() - letters.height()).abs() < 0.1 && (image.x0 - letters.x0).abs() < 0.1,
            "{image:?} {letters:?}"
        );
    }

    #[test]
    fn a_line_has_room_for_the_effects_of_its_letters() {
        // Letters of 18 points, 16.8 above their baseline and 3.84 below it: a shadow's measures
        // count 0.382 there, a glow's 0.286, and a reflection's distance 1.044.
        let room = |effect: &str| {
            let look = TextLook::read(effect).expect(effect);
            effect_room(&look, 18.0, 16.8, 3.84)
        };
        let red = r#"<w14:srgbClr w14:val="FF0000"/>"#;
        let shadow = |rest: &str| room(&format!("<w14:shadow {rest}>{red}</w14:shadow>"));
        let mirror = |rest: &str| {
            room(&format!(
                r#"<w14:reflection w14:stA="50000" w14:stPos="0" w14:endA="0" w14:dir="5400000" w14:sx="100000" w14:kx="0" w14:ky="0" w14:algn="bl" {rest}/>"#
            ))
        };
        let near = |room: (f32, f32), above: f32, below: f32| {
            assert!((room.0 - above).abs() < 0.1 && (room.1 - below).abs() < 0.1, "{room:?}: {above}, {below}")
        };
        // Eight points down and four of blur, up, and to the right.
        near(shadow(r#"w14:blurRad="50800" w14:dist="101600" w14:dir="5400000" w14:sx="100000" w14:sy="100000""#), 0.0, 4.58);
        near(shadow(r#"w14:blurRad="50800" w14:dist="101600" w14:dir="16200000" w14:sx="100000" w14:sy="100000""#), 4.58, 0.0);
        near(shadow(r#"w14:blurRad="0" w14:dist="101600" w14:dir="0" w14:sx="100000" w14:sy="100000""#), 0.0, 0.0);
        // Cast forward from the line's foot, half as tall.
        near(shadow(r#"w14:blurRad="0" w14:dist="0" w14:dir="0" w14:sx="100000" w14:sy="-50000" w14:algn="bl""#), 0.0, 10.32);
        near(room(&format!(r#"<w14:glow w14:rad="63500">{red}</w14:glow>"#)), 1.43, 1.43);
        // The part of the letters that shows, mirrored about their baseline, and four points of distance.
        near(mirror(r#"w14:blurRad="0" w14:endPos="85000" w14:dist="0" w14:sy="-100000""#), 0.0, 10.44);
        near(mirror(r#"w14:blurRad="0" w14:endPos="50000" w14:dist="50800" w14:sy="-100000""#), 0.0, 8.74);
        near(mirror(r#"w14:blurRad="0" w14:endPos="20000" w14:dist="0" w14:sy="-100000""#), 0.0, 0.0);

        // The line of such letters is that much taller, above its baseline or below.
        let line = |effects: Option<&str>| {
            let props = CharProps { text_effects: effects.map(Into::into), size: Some(40.0), ..Default::default() };
            let mut d = Document::new();
            d.styles.default_para.line_spacing = Some(kition_doc_doc::props::LineSpacing::Multiple(1.0));
            d.body = vec![para_block(Paragraph::with_text("HI", props))];
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let Some(crate::Placed::Lines { para, .. }) = l.pages[0].items.first() else { panic!("a line") };
            (para.lines[0].baseline - para.lines[0].top, para.lines[0].height)
        };
        let (plain, glowing) = (line(None), line(Some(&format!(r#"<w14:glow w14:rad="127000">{red}</w14:glow>"#))));
        assert!((glowing.0 - plain.0 - 4.98).abs() < 0.05 && (glowing.1 - plain.1 - 9.97).abs() < 0.05, "{plain:?} {glowing:?}");
    }

    #[test]
    fn the_wider_a_shadow_is_blurred_the_fainter_it_is() {
        // How dark the shadow is where all its paths lie on each other.
        let darkest = |blur: u32| {
            let draws = drawn(&format!(
                r#"<w14:shadow w14:blurRad="{blur}" w14:sx="100000" w14:sy="100000"><w14:srgbClr w14:val="FF0000"><w14:alpha w14:val="60000"/></w14:srgbClr></w14:shadow>"#
            ));
            let cast = paths(&draws).into_iter().filter(|p| p.0 == Some(Rgb(255, 0, 0)));
            1.0 - cast.map(|p| 1.0 - p.1).product::<f32>()
        };
        let (sharp, soft, wide) = (darkest(0), darkest(12_700), darkest(508_000));
        assert!((sharp - 0.4).abs() < 0.001 && soft > 0.3 && soft < 0.4, "{sharp} {soft}");
        assert!(wide > 0.05 && wide < 0.2, "lines of about four points, blurred over forty: {wide}");
    }

    #[test]
    fn a_shape_grown_on_all_sides_has_no_hole_along_its_old_edge() {
        let square = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        for path in [square.clone(), square.reverse_subpaths()] {
            let grown = silhouette(&path, true, 2.0).expect("a shape");
            for at in [(5.0, 5.0), (0.5, 5.0), (-0.5, 5.0), (9.5, 9.5), (10.5, 5.0)] {
                assert_ne!(grown.winding(at.into()), 0, "{at:?}");
            }
            assert_eq!(grown.winding((-2.5, 5.0).into()), 0);
        }
    }
}
