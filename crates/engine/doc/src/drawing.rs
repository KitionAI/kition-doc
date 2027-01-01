//! Drawing objects' stored values: a shape's, text box's or picture's fill, line, effects and
//! geometry are the shared Office types (`kition_office_core::stored`, `KitDrawing` section 10),
//! and an ink stroke is `KitDrawing`'s ink (`kition_office_core::ink::InkStroke`). The kit keeps no
//! copy of them; this module has what Doc does with them: resolving their colours through the
//! document's theme where they are drawn, the presets the editor offers, and the picture
//! corrections the renderers apply.
//!
//! Units: lengths are points, angles degrees, ratios fractions; numbers a file or a command gives
//! are put on the grid an Office file holds (`stored::quant`).

use serde::{Deserialize, Serialize};

pub use kition_office_core::ink::{InkStroke, InkTool};
pub use kition_office_core::stored::{
    Crop, CustomPath, Dash, DashPreset, Effects, Fill, Geom, Glow, Gradient, GradientPath, GradientStop, Line, LineCap, LineEnd, LineEndKind,
    LineEndSize, NO_CROP, PatternFill, PictureAdjust, Shadow, quant,
};

use crate::color::{Color, ColorBase, Palette};
use crate::props::Rgb;

/// What a shape object is, stored as its `kind` (`KitDrawing` DR3; ink, section 7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DrawingKind {
    /// A shape: its outline is its geometry.
    #[default]
    Shape,
    /// A text box: a shape made to hold text.
    TextBox,
    /// An ink stroke drawn with a pen, pencil or highlighter (Draw tab): hidden by Review › Hide
    /// Ink and removed by the eraser.
    Ink,
}

/// Most ink strokes on one page: drawing more is refused.
pub const MAX_INK_PER_PAGE: usize = 2_000;
/// Most points one ink stroke keeps (`kition_office_core::ink::MAX_POINTS`).
pub const MAX_INK_POINTS: usize = kition_office_core::ink::MAX_POINTS;
/// Largest coordinate kept in an ink stroke, points.
const MAX_COORD: f64 = 1.0e6;

/// A rectangle's geometry.
pub fn rect() -> Geom {
    Geom::preset("rect")
}

/// Whether `g` is a plain rectangle (the preset without adjust values).
pub fn is_rect(g: &Geom) -> bool {
    matches!(g, Geom::Preset { preset, adjust } if preset == "rect" && adjust.is_empty())
}

/// Whether `g` draws a line, which has no inside to fill.
pub fn is_line(g: &Geom) -> bool {
    matches!(g.preset_name(), Some("line" | "straightConnector1"))
}

/// The shape gallery's words (`shape.insert`'s `kind`) as presets.
pub fn gallery_preset(word: &str) -> Option<&'static str> {
    Some(match word {
        "rectangle" => "rect",
        "roundedRectangle" => "roundRect",
        "ellipse" => "ellipse",
        "triangle" => "triangle",
        "diamond" => "diamond",
        "line" => "line",
        "arrow" => "rightArrow",
        "star" => "star5",
        "heart" => "heart",
        _ => return None,
    })
}

/// A colour resolved through `palette` to `{"rgb":…}`, its opacity kept; the automatic colour is
/// black.
pub fn resolved_color(c: &Color, palette: &Palette) -> Color {
    resolved_rgb(palette.or(c, Rgb::BLACK), c.alpha)
}

/// A resolved colour of `rgb` at opacity `alpha` ([`resolved_color`]).
pub fn resolved_rgb(rgb: Rgb, alpha: Option<f64>) -> Color {
    Color { base: ColorBase::Rgb(rgb.into()), alpha, mods: Vec::new() }
}

/// The RGB of a resolved colour (its base when it is one; black otherwise).
pub fn rgb_of(c: &Color) -> Rgb {
    match &c.base {
        ColorBase::Rgb(rgb) => Rgb::from(*rgb),
        _ => Rgb::BLACK,
    }
}

/// The one colour a fill is drawn in where one colour is drawn: a solid fill's, a gradient's first
/// stop, a pattern's foreground. `None` for no fill, a picture, the group's or the background.
pub fn fill_rgb(f: &Fill, palette: &Palette) -> Option<Rgb> {
    match f {
        Fill::Solid(c) => palette.resolve(c),
        Fill::Gradient(g) => g.stops.first().and_then(|s| palette.resolve(&s.color)),
        Fill::Pattern(p) => palette.resolve(&p.fg),
        Fill::None | Fill::Picture(_) | Fill::Group | Fill::Background => None,
    }
}

/// A gradient fill of two stops or more, its stop colours resolved to RGB ([`resolved_color`]).
pub fn fill_gradient(f: &Fill, palette: &Palette) -> Option<Gradient> {
    let Fill::Gradient(g) = f else { return None };
    if g.stops.len() < 2 {
        return None;
    }
    let stops = g.stops.iter().map(|s| GradientStop { pos: s.pos, color: resolved_color(&s.color, palette) }).collect();
    Some(Gradient { stops, ..g.clone() })
}

/// The colour a line is drawn in; `None` for no line (a line whose paint is not set has none
/// here: Doc's shapes give it).
pub fn line_rgb(l: &Line, palette: &Palette) -> Option<Rgb> {
    l.fill.as_ref().and_then(|f| fill_rgb(f, palette))
}

/// A fill's opacity (its solid colour's `alpha`, 1 for other fills), 0..1.
pub fn fill_alpha(f: &Fill) -> f32 {
    match f {
        Fill::Solid(c) => crate::effects::opacity(c),
        _ => 1.0,
    }
}

/// A line's opacity (its colour's `alpha`), 0..1.
pub fn line_alpha(l: &Line) -> f32 {
    match &l.fill {
        Some(Fill::Solid(c)) => crate::effects::opacity(c),
        _ => 1.0,
    }
}

/// A line's width in points (0 when not set).
pub fn line_width(l: &Line) -> f32 {
    let w = l.width.unwrap_or(0.0) as f32;
    if w.is_finite() { w.clamp(0.0, 1584.0) } else { 0.0 }
}

/// A solid line in `color`, `width` points wide (on the file's grid).
pub fn solid_line(color: Color, width: f32) -> Line {
    Line::solid(color, quant::extent(f64::from(width)))
}

/// No line, keeping `width` (a line turned on again takes it).
pub fn no_line(width: f32) -> Line {
    Line { width: (width > 0.0).then(|| quant::extent(f64::from(width))), ..Line::none() }
}

/// A line's preset dash (`None`: solid or custom).
pub fn line_dash(l: &Line) -> Option<Dash> {
    l.dash.clone().filter(|d| !matches!(d, Dash::Preset(DashPreset::Solid)))
}

/// The colour at `t` (0 to 1) along a gradient of resolved colours ([`fill_gradient`]).
pub fn gradient_at(g: &Gradient, t: f32) -> Rgb {
    let Some(first) = g.stops.first() else { return Rgb::BLACK };
    let t = f64::from(t);
    if t <= first.pos {
        return rgb_of(&first.color);
    }
    for w in g.stops.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if t <= b.pos {
            let k = if b.pos > a.pos { ((t - a.pos) / (b.pos - a.pos)) as f32 } else { 1.0 };
            let (x, y) = (rgb_of(&a.color), rgb_of(&b.color));
            let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round().clamp(0.0, 255.0) as u8;
            return Rgb(mix(x.0, y.0), mix(x.1, y.1), mix(x.2, y.2));
        }
    }
    g.stops.last().map_or(rgb_of(&first.color), |s| rgb_of(&s.color))
}

/// Whether a picture is drawn as it is (no correction; its opacity aside).
pub fn changes_colours(a: &PictureAdjust) -> bool {
    a.brightness != 0.0 || a.contrast != 0.0 || a.grayscale || a.bi_level.is_some()
}

/// A picture's opacity, 0..1.
pub fn picture_alpha(a: &PictureAdjust) -> f32 {
    let v = a.opacity as f32;
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }
}

/// Adjust straight (not premultiplied) RGBA pixels in place, on the stored values: contrast
/// about the middle grey (`v' = ½ + (v - ½)·(1 + c)` for less contrast, `÷ (1 - c)` for more),
/// then brightness added (`+ b`, by `b·(1 + c/2)` with less contrast); then grey scale and the
/// black-and-white threshold. Opacity is the drawing's, not the pixels'.
pub fn apply_adjust(a: &PictureAdjust, rgba: &mut [u8]) {
    if !changes_colours(a) {
        return;
    }
    let (contrast, bright) = (a.contrast as f32, a.brightness as f32);
    let c = if contrast.is_finite() { contrast.clamp(-1.0, 0.99) } else { 0.0 };
    let b = if bright.is_finite() { bright.clamp(-1.0, 1.0) } else { 0.0 };
    let scale = if c < 0.0 { 1.0 + c } else { 1.0 / (1.0 - c) };
    let lift = b * if c < 0.0 { 1.0 + c / 2.0 } else { 1.0 };
    let tone = |v: f32| ((v - 0.5) * scale + 0.5 + lift).clamp(0.0, 1.0);
    let threshold = a.bi_level.map(|t| t as f32);
    for px in rgba.as_chunks_mut::<4>().0 {
        let mut rgb = [px[0], px[1], px[2]].map(|v| tone(f32::from(v) / 255.0));
        if a.grayscale || threshold.is_some() {
            let y = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
            let y = match threshold {
                Some(t) => {
                    if y >= t {
                        1.0
                    } else {
                        0.0
                    }
                }
                None => y,
            };
            rgb = [y; 3];
        }
        for (slot, v) in px.iter_mut().zip(rgb) {
            *slot = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// A picture's effects as drawn for a picture of file `bytes`: a picture that may have
/// see-through pixels casts its shadow and glow from them, not from its frame, so those aren't
/// drawn.
pub fn picture_effects(e: &Effects, bytes: Option<&[u8]>) -> Effects {
    match bytes {
        Some(b) if !crate::graphic::may_be_transparent(b) => e.clone(),
        _ => Effects::default(),
    }
}

/// The pressure of a point that says none.
pub const INK_PRESSURE: f64 = 0.5;

/// An ink stroke through `points` (shape-local points), sanitized: non-finite points dropped,
/// coordinates clamped, at most [`MAX_INK_POINTS`], each point's pressure 0..1.
pub fn ink_stroke(tool: InkTool, color: Option<kition_office_core::model::Color>, width: f64, points: Vec<[f64; 3]>) -> InkStroke {
    let points = points
        .into_iter()
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .take(MAX_INK_POINTS)
        .map(|[x, y, p]| {
            [quant::length(x.clamp(-MAX_COORD, MAX_COORD)), quant::length(y.clamp(-MAX_COORD, MAX_COORD)), quant::fraction(p.clamp(0.0, 1.0))]
        })
        .collect();
    InkStroke { tool, color, width: quant::extent(if width.is_finite() { width } else { tool.default_width() }), points }
}

/// The colour a new stroke of `tool` gets (black pen, grey pencil, yellow highlighter).
pub fn ink_default_color(tool: InkTool) -> Rgb {
    match tool {
        InkTool::Pen => Rgb(0, 0, 0),
        InkTool::Pencil => Rgb(0x59, 0x59, 0x59),
        InkTool::Highlighter => Rgb(0xFF, 0xFF, 0x00),
    }
}

/// A tool's name (`pen`, `pencil`, `highlighter`).
pub fn ink_tool_name(tool: InkTool) -> &'static str {
    match tool {
        InkTool::Pen => "pen",
        InkTool::Pencil => "pencil",
        InkTool::Highlighter => "highlighter",
    }
}

/// A tool by its name, in any case.
pub fn ink_tool(name: &str) -> Option<InkTool> {
    match name.to_ascii_lowercase().as_str() {
        "pen" => Some(InkTool::Pen),
        "pencil" => Some(InkTool::Pencil),
        "highlighter" => Some(InkTool::Highlighter),
        _ => None,
    }
}

/// An ink stroke's colour as Doc draws it: its own, else its tool's.
pub fn ink_rgb(s: &InkStroke) -> Rgb {
    match &s.color {
        // A theme slot has no value of its own here: the tool's colour.
        Some(c) => kition_office_core::display::base_rgb(c, &|_| None).map_or_else(|| ink_default_color(s.tool), Rgb::from),
        None => ink_default_color(s.tool),
    }
}

/// An ink stroke's points scaled by (`sx`, `sy`) about the frame's corner (the frame resized).
pub fn scale_ink(s: &mut InkStroke, sx: f64, sy: f64) {
    if !(sx.is_finite() && sy.is_finite()) {
        return;
    }
    for p in &mut s.points {
        p[0] = quant::length(p[0] * sx);
        p[1] = quant::length(p[1] * sy);
    }
}

/// Distance from (`px`, `py`) to the nearest of `paths` (custom geometry) stretched over a frame
/// at (`x`, `y`), `fw` × `fh` (page points); `None` when it has no segment.
pub fn paths_distance(paths: &[CustomPath], x: f32, y: f32, fw: f32, fh: f32, px: f32, py: f32) -> Option<f32> {
    use kition_office_core::kurbo::{ParamCurveNearest, Point};
    if ![x, y, fw, fh, px, py].iter().all(|v| v.is_finite()) {
        return None;
    }
    let mut best: Option<f32> = None;
    for p in paths {
        let outline = path_outline(p, x, y, fw, fh);
        for segment in outline.segments() {
            let d = segment.nearest(Point::new(f64::from(px), f64::from(py)), 1e-6).distance_sq.sqrt() as f32;
            if d.is_finite() && best.is_none_or(|b| d < b) {
                best = Some(d);
            }
        }
    }
    best
}

/// One custom path stretched over a frame at (`x`, `y`), `fw` × `fh` (page points): its own
/// `width` × `height` space mapped onto the frame (a space with no size takes the frame's own).
pub fn path_outline(p: &CustomPath, x: f32, y: f32, fw: f32, fh: f32) -> kition_office_core::kurbo::BezPath {
    use kition_office_core::kurbo::{Affine, BezPath, Point};
    let sx = if p.width.is_finite() && p.width > 0.0 { f64::from(fw) / p.width } else { 1.0 };
    let sy = if p.height.is_finite() && p.height > 0.0 { f64::from(fh) / p.height } else { 1.0 };
    let (sx, sy) = (if sx.is_finite() { sx } else { 1.0 }, if sy.is_finite() { sy } else { 1.0 });
    let mut path = BezPath::new();
    let mut open = false;
    for (c, v) in kition_office_core::custgeom::parse_path(&p.d) {
        let pt = |i: usize| Point::new(v.get(i).copied().unwrap_or(0.0), v.get(i + 1).copied().unwrap_or(0.0));
        match c {
            'M' => {
                path.move_to(pt(0));
                open = true;
            }
            'L' if open => path.line_to(pt(0)),
            'C' if open => path.curve_to(pt(0), pt(2), pt(4)),
            'Q' if open => path.quad_to(pt(0), pt(2)),
            'Z' if open => {
                path.close_path();
                open = false;
            }
            _ => {}
        }
    }
    Affine::translate((f64::from(x), f64::from(y))) * Affine::scale_non_uniform(sx, sy) * path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_and_contrast_apply_to_the_stored_values() {
        let one = |adjust: PictureAdjust, v: u8| {
            let mut px = [v, v, v, 255];
            apply_adjust(&adjust, &mut px);
            px[0]
        };
        let near = |got: u8, want: f32| (f32::from(got) - want * 255.0).abs() <= 3.0;
        let less = PictureAdjust { contrast: -0.6, ..Default::default() };
        assert!(near(one(less.clone(), 0), 0.3) && near(one(less, 255), 0.7), "less contrast");
        let more = PictureAdjust { contrast: 0.72, ..Default::default() };
        assert!(near(one(more.clone(), 115), 0.325) && one(more.clone(), 40) == 0 && one(more, 220) == 255, "more contrast");
        let brighter = PictureAdjust { brightness: 0.42, ..Default::default() };
        assert!(near(one(brighter.clone(), 128), 0.922) && one(brighter, 200) == 255, "brighter");
        let darker = PictureAdjust { brightness: -0.36, ..Default::default() };
        assert!(near(one(darker.clone(), 255), 0.64) && one(darker, 60) == 0, "darker");
        // Washout: a middle grey comes out nearly white.
        let washout = PictureAdjust { brightness: 0.7, contrast: -0.7, ..Default::default() };
        assert!(near(one(washout, 128), 0.955), "washout");
    }

    #[test]
    fn washout_keeps_a_faint_picture() {
        // The washout preset (+70 % brightness, -70 % contrast): black becomes a light grey and white
        // stays white, still apart (printed: black about 0.80, white 1.0).
        let washout = PictureAdjust { brightness: 0.7, contrast: -0.7, ..Default::default() };
        let mut px = [0, 0, 0, 255, 255, 255, 255, 255];
        apply_adjust(&washout, &mut px);
        assert!((198..=212).contains(&px[0]) && px[4] >= 250 && px[0] < px[4], "{px:?}");
        assert_eq!((px[3], px[7]), (255, 255), "opacity is not the pixels'");
        let mut gray = [255, 0, 0, 255];
        apply_adjust(&PictureAdjust { grayscale: true, ..Default::default() }, &mut gray);
        assert!(gray[0] == gray[1] && gray[1] == gray[2] && (70..=80).contains(&gray[0]), "{gray:?}");
        let mut bw = [200, 200, 200, 255, 40, 40, 40, 255];
        apply_adjust(&PictureAdjust { bi_level: Some(0.5), ..Default::default() }, &mut bw);
        assert_eq!(bw, [255, 255, 255, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn hostile_ink_is_sanitized() {
        let mut pts = vec![[f64::NAN, 1.0, 0.5], [2.0, f64::INFINITY, 0.5], [1.0, 2.0, 0.5], [1e30, -1e30, 7.0]];
        pts.extend(std::iter::repeat_n([3.0, 3.0, 0.5], MAX_INK_POINTS * 2));
        let s = ink_stroke(InkTool::Pen, None, f64::NAN, pts);
        assert_eq!(s.points.len(), MAX_INK_POINTS);
        assert_eq!(s.points[0], [1.0, 2.0, 0.5]);
        assert_eq!(s.points[1], [MAX_COORD, -MAX_COORD, 1.0]);
        assert_eq!(s.width, 1.5);
    }

    #[test]
    fn distance_to_a_path_scales_with_its_frame() {
        let p = CustomPath { width: 10.0, height: 10.0, d: "M 0 0 L 10 0".into(), filled: false, stroked: true, shade: None };
        // Frame twice the size at (100, 100): the line runs from (100,100) to (120,100).
        assert_eq!(paths_distance(std::slice::from_ref(&p), 100.0, 100.0, 20.0, 20.0, 110.0, 103.0), Some(3.0));
        assert_eq!(paths_distance(&[], 0.0, 0.0, 1.0, 1.0, 0.0, 0.0), None);
    }
}
