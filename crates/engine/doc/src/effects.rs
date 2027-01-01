//! Shape and picture effects: the shared `stored::Effects` (DrawingML `a:effectLst`, ECMA-376
//! Part 1 §20.1.8), an outer shadow, a glow and soft edges drawn. Lengths are points, angles
//! degrees, and a translucent effect has its opacity in its colour's `alpha`.
//!
//! Renderers approximate the blurs with [`bands`]: a few copies of the shape's silhouette, grown
//! or shrunk by steps and overlaid with partial opacity, so the screen and PDF output (which has
//! no blur filter) match.

pub use kition_office_core::stored::{Effects, Glow, Shadow};

use crate::color::Color;
use crate::props::Rgb;

/// Largest blur radius, points.
pub const MAX_BLUR: f32 = 100.0;
/// Largest shadow distance, points.
pub const MAX_DISTANCE: f32 = 200.0;
/// Largest glow size, points.
pub const MAX_GLOW: f32 = 150.0;
/// Largest soft-edge radius, points.
pub const MAX_SOFT_EDGE: f32 = 100.0;

fn clamp(v: f64, lo: f32, hi: f32, dflt: f32) -> f32 {
    let v = v as f32;
    if v.is_finite() { v.clamp(lo, hi) } else { dflt }
}

/// The outer-shadow presets (no perspective shadows): id, label.
pub const SHADOW_PRESETS: [(&str, &str); 9] = [
    ("offsetBottomRight", "Offset: Bottom Right"),
    ("offsetBottom", "Offset: Bottom"),
    ("offsetBottomLeft", "Offset: Bottom Left"),
    ("offsetRight", "Offset: Right"),
    ("offsetCenter", "Offset: Center"),
    ("offsetLeft", "Offset: Left"),
    ("offsetTopRight", "Offset: Top Right"),
    ("offsetTop", "Offset: Top"),
    ("offsetTopLeft", "Offset: Top Left"),
];

/// "Offset: Bottom Right": black at 40% opacity, blurred 4 pt, cast 3 pt down and to the right.
/// The shadow presets keep their direction on the page as the shape turns (`rotateWithShape`
/// false), as Office's presets write them.
pub fn default_shadow() -> Shadow {
    Shadow { blur: 4.0, distance: 3.0, angle: 45.0, rotate_with_shape: false, ..Shadow::new(Color::from(Rgb::BLACK).with_alpha(0.4)) }
}

/// A glow 5 pt wide in the default theme's first accent at 40% opacity.
pub fn default_glow() -> Glow {
    Glow { color: Color::from(Rgb(0x15, 0x60, 0x82)).with_alpha(0.4), size: 5.0 }
}

/// A shadow preset by id (see [`SHADOW_PRESETS`]).
pub fn shadow_preset(id: &str) -> Option<Shadow> {
    let d = default_shadow();
    let angle = match id {
        "offsetBottomRight" => 45.0,
        "offsetBottom" => 90.0,
        "offsetBottomLeft" => 135.0,
        "offsetLeft" => 180.0,
        "offsetTopLeft" => 225.0,
        "offsetTop" => 270.0,
        "offsetTopRight" => 315.0,
        "offsetRight" => 0.0,
        "offsetCenter" => return Some(Shadow { distance: 0.0, blur: 5.0, ..d }),
        _ => return None,
    };
    Some(Shadow { angle, ..d })
}

/// A shadow with its numbers finite and in range, on the grid a file holds.
pub fn shadow_sanitized(s: &Shadow) -> Shadow {
    let angle = clamp(s.angle, -1e6, 1e6, 45.0).rem_euclid(360.0);
    Shadow {
        blur: kition_office_core::stored::quant::extent(f64::from(clamp(s.blur, 0.0, MAX_BLUR, 0.0))),
        distance: kition_office_core::stored::quant::extent(f64::from(clamp(s.distance, 0.0, MAX_DISTANCE, 0.0))),
        angle: kition_office_core::stored::quant::angle(f64::from(if angle.is_finite() && angle < 360.0 { angle } else { 0.0 })),
        ..s.clone()
    }
}

/// Effects with their numbers finite and in range; zero-size glows and soft edges dropped.
pub fn sanitized(e: &Effects) -> Effects {
    Effects {
        shadow: e.shadow.as_ref().map(shadow_sanitized),
        glow: e
            .glow
            .as_ref()
            .map(|g| Glow { size: kition_office_core::stored::quant::extent(f64::from(clamp(g.size, 0.0, MAX_GLOW, 0.0))), ..g.clone() })
            .filter(|g| g.size > 0.0),
        soft_edge: e.soft_edge.map(|r| kition_office_core::stored::quant::extent(f64::from(clamp(r, 0.0, MAX_SOFT_EDGE, 0.0)))).filter(|r| *r > 0.0),
        ..e.clone()
    }
}

/// Whether the effects draw anything here: an outer shadow, a glow or soft edges (the other
/// effects are kept, not drawn).
pub fn drawn(e: &Effects) -> bool {
    e.shadow.is_some() || e.glow.is_some() || e.soft_edge.is_some()
}

/// Whether nothing at all is set (what is left out of a stored object).
pub fn is_none(e: &Effects) -> bool {
    *e == Effects::default()
}

/// The shadow's offset from the shape, points (x right, y down).
pub fn shadow_offset(s: &Shadow) -> (f32, f32) {
    let s = shadow_sanitized(s);
    let a = (s.angle as f32).to_radians();
    (s.distance as f32 * a.cos(), s.distance as f32 * a.sin())
}

/// The point a shadow that names none is scaled and skewed from, as a `.docx` gives it: the side
/// or corner it falls away from (`topLeft` for a shadow cast down and to the right).
pub fn default_align(s: &Shadow) -> kition_office_core::stored::RectAlign {
    use kition_office_core::stored::RectAlign;
    let (dx, dy) = shadow_offset(s);
    match (dy > 0.01, dy < -0.01, dx > 0.01, dx < -0.01) {
        (true, _, true, _) => RectAlign::TopLeft,
        (true, _, _, true) => RectAlign::TopRight,
        (true, _, _, _) => RectAlign::Top,
        (_, true, true, _) => RectAlign::BottomLeft,
        (_, true, _, true) => RectAlign::BottomRight,
        (_, true, _, _) => RectAlign::Bottom,
        (_, _, true, _) => RectAlign::Left,
        (_, _, _, true) => RectAlign::Right,
        _ => RectAlign::Center,
    }
}

/// A colour's opacity, 0..1.
pub fn opacity(c: &Color) -> f32 {
    let a = c.alpha.unwrap_or(1.0) as f32;
    if a.is_finite() { a.clamp(0.0, 1.0) } else { 1.0 }
}

/// How far the effects reach beyond the shape's frame on each side (left, top, right, bottom),
/// points: what `wp:effectExtent` records.
pub fn extent(e: &Effects) -> [f32; 4] {
    let e = sanitized(e);
    let mut out = [0.0f32; 4];
    if let Some(g) = &e.glow {
        out = [g.size as f32; 4];
    }
    if let Some(s) = &e.shadow {
        let (dx, dy) = shadow_offset(s);
        let r = s.blur as f32 / 2.0;
        let reach = [r - dx, r - dy, r + dx, r + dy];
        for (o, v) in out.iter_mut().zip(reach) {
            *o = o.max(v.max(0.0));
        }
    }
    out.map(|v| (v * 100.0).round() / 100.0)
}

/// The effects with every colour resolved to RGB through `palette` (its opacity kept), as they
/// are drawn.
pub fn resolved(e: &Effects, palette: &crate::color::Palette) -> Effects {
    let rgb = |c: &Color| crate::drawing::resolved_color(c, palette);
    Effects {
        shadow: e.shadow.as_ref().map(|s| Shadow { color: rgb(&s.color), ..s.clone() }),
        inner_shadow: e.inner_shadow.as_ref().map(|s| Shadow { color: rgb(&s.color), ..s.clone() }),
        glow: e.glow.as_ref().map(|g| Glow { color: rgb(&g.color), ..g.clone() }),
        ..e.clone()
    }
}

/// Bands approximating a blurred edge: `(grow, alpha)` pairs. Each is a copy of the silhouette
/// grown outward by `grow` points (negative shrinks it), filled with opacity `alpha`; overlaid in
/// any order, in one colour, they ramp linearly from `opacity` at `from` to nothing at `to`.
pub fn bands(from: f32, to: f32, opacity: f32) -> Vec<(f32, f32)> {
    let fin = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
    let (from, to) = (fin(from, -1000.0, 1000.0), fin(to, -1000.0, 1000.0));
    let opacity = fin(opacity, 0.0, 1.0);
    if opacity <= 0.0 {
        return Vec::new();
    }
    let span = (to - from).max(0.0);
    if span < 0.25 {
        return vec![((from + to) / 2.0, opacity)];
    }
    let n = ((span / 1.5).ceil() as usize).clamp(3, 12);
    let nf = n as f32;
    (1..=n)
        .map(|m| {
            // The m-th band from the outside: after it, coverage is opacity·m/n.
            let grow = to - span * (m as f32 - 0.5) / nf;
            let before = 1.0 - opacity * (m as f32 - 1.0) / nf;
            let after = 1.0 - opacity * m as f32 / nf;
            let alpha = if before > 0.0 { 1.0 - after / before } else { 1.0 };
            (grow, alpha.clamp(0.0, 1.0))
        })
        .collect()
}

/// The bands ([`bands`]) of the soft edges, `radius` points wide, of a shape `size` (its width and
/// height): half of it is left 0.83 of the radius inside its outline.
pub fn soft_edge_bands(size: (f32, f32), radius: f32) -> Vec<(f32, f32)> {
    blurred(size, 0.83 * radius, 0.283 * radius, 1.0)
}

/// The bands ([`bands`]) of the shadow, blurred by `blur` points, of a filled shape `size`.
pub fn shadow_bands(size: (f32, f32), blur: f32, opacity: f32) -> Vec<(f32, f32)> {
    blurred(size, 0.0, 0.275 * blur, opacity)
}

/// The bands of a silhouette `size`, `inset` points smaller on every side and blurred with a deviation
/// of `sigma` points. One as small as its blur is fainter in its middle too.
fn blurred((w, h): (f32, f32), inset: f32, sigma: f32, opacity: f32) -> Vec<(f32, f32)> {
    if ![w, h, inset, sigma, opacity].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let half = f64::from(w.min(h)) / 2.0;
    // Something of the middle stays.
    let (inset, sigma) = (f64::from(inset).clamp(0.0, 0.9 * half), f64::from(sigma).clamp(0.0, 1000.0));
    let opacity = f64::from(opacity.clamp(0.0, 1.0));
    if opacity <= 0.0 {
        return Vec::new();
    }
    if sigma < 0.07 {
        return vec![(-inset as f32, opacity as f32)];
    }
    // How much of it is left `x` points inside an outline that is `2 * half` away from the other one.
    let left = |x: f64, half: f64| below((x - inset) / sigma) - below((x - 2.0 * half + inset) / sigma);
    let middle = left(half, half);
    let opacity = opacity * middle * left(f64::from(w.max(h)) / 2.0, f64::from(w.max(h)) / 2.0);
    let n = ((3.5 * sigma / 1.5).ceil() as usize).clamp(4, 16);
    (1..=n)
        .map(|m| {
            let (target, mut from, mut to) = ((m as f64 - 0.5) / n as f64 * middle, inset - 4.0 * sigma, half);
            for _ in 0..30 {
                let x = (from + to) / 2.0;
                if left(x, half) < target { from = x } else { to = x }
            }
            let before = 1.0 - opacity * (m as f64 - 1.0) / n as f64;
            let after = 1.0 - opacity * m as f64 / n as f64;
            (-((from + to) / 2.0) as f32, if before > 0.0 { (1.0 - after / before).clamp(0.0, 1.0) as f32 } else { 1.0 })
        })
        .collect()
}

/// The share of a normal distribution below `x` deviations (Abramowitz and Stegun 7.1.26).
fn below(x: f64) -> f64 {
    let z = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let tail = t * (0.254_829_592 + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429)))) * (-z * z).exp() / 2.0;
    if x < 0.0 { tail } else { 1.0 - tail }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of a silhouette of `bands` covers a point `inside` points from its outline.
    fn covered(bands: &[(f32, f32)], inside: f32) -> f32 {
        1.0 - bands.iter().filter(|(grow, _)| inside >= -grow).map(|(_, alpha)| 1.0 - alpha).product::<f32>()
    }

    #[test]
    fn soft_edges_and_blurred_shadows_fade_as_blurred_ones_do() {
        // A soft edge of 25 points: what is left at 0.25, 0.5, 0.75, 1, 1.25 and 1.5 times that inside.
        let soft = soft_edge_bands((180.0, 100.0), 25.0);
        for (at, left) in [(0.0, 0.0), (0.25, 0.02), (0.5, 0.11), (0.75, 0.38), (1.0, 0.74), (1.25, 0.93), (1.5, 0.99)] {
            assert!((covered(&soft, 25.0 * at) - left).abs() < 0.05, "{at}: {}", covered(&soft, 25.0 * at));
        }
        // One half as wide as the shape is high leaves half of its middle.
        assert!((covered(&soft_edge_bands((180.0, 100.0), 50.0), 50.0) - 0.47).abs() < 0.03);
        // A shadow blurred by 20 points: half of it at the outline, and a tenth 7 points out.
        let shadow = shadow_bands((180.0, 100.0), 20.0, 1.0);
        for (at, left) in [(-9.4, 0.05), (-7.2, 0.1), (-3.7, 0.25), (0.0, 0.5), (3.7, 0.75), (7.2, 0.9), (30.0, 1.0)] {
            assert!((covered(&shadow, at) - left).abs() < 0.06, "{at}: {}", covered(&shadow, at));
        }
        assert!((covered(&shadow_bands((180.0, 100.0), 20.0, 0.4), 50.0) - 0.4).abs() < 0.01);
        assert_eq!(shadow_bands((180.0, 100.0), 0.0, 0.4), vec![(0.0, 0.4)]);
        assert!(shadow_bands((180.0, 0.0), 20.0, 0.4).is_empty() && soft_edge_bands((f32::NAN, 1.0), 2.0).is_empty());
    }

    #[test]
    fn bands_ramp_to_the_requested_opacity() {
        for (from, to, o) in [(-2.0, 2.0, 0.4), (-5.0, 0.0, 1.0), (0.0, 8.0, 0.6)] {
            let b = bands(from, to, o);
            assert!(b.iter().all(|(g, a)| *g > from && *g < to && (0.0..=1.0).contains(a)));
            let covered = 1.0 - b.iter().map(|(_, a)| 1.0 - a).product::<f32>();
            assert!((covered - o).abs() < 1e-4, "{covered} vs {o}");
        }
        assert_eq!(bands(0.0, 0.0, 0.5), vec![(0.0, 0.5)]);
        assert!(bands(f32::NAN, f32::INFINITY, f32::NAN).is_empty());
    }

    #[test]
    fn hostile_numbers_are_clamped() {
        let s = shadow_sanitized(&Shadow { blur: 1e9, distance: -4.0, angle: -90.0, ..Shadow::new(Color::from(Rgb::BLACK)) });
        assert_eq!((s.blur, s.distance, s.angle), (f64::from(MAX_BLUR), 0.0, 270.0));
        let e = sanitized(&Effects { glow: Some(Glow { size: 1e9, ..default_glow() }), soft_edge: Some(-1.0), ..Default::default() });
        assert_eq!(e.glow.map(|g| g.size), Some(f64::from(MAX_GLOW)));
        assert_eq!(e.soft_edge, None);
        let e = sanitized(&Effects { glow: Some(Glow { size: f64::INFINITY, ..default_glow() }), ..Default::default() });
        assert!(!drawn(&e), "a non-finite size is no glow");
        let (dx, dy) = shadow_offset(&shadow_preset("offsetBottomRight").unwrap());
        assert!(dx > 2.0 && dy > 2.0);
    }
}
