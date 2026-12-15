//! A shape's outline from the preset catalog Kition's kits share (`kition-office-core`), so a preset
//! is drawn the same in Doc, Sheet and Slide, and every preset a file names is drawn as itself.

use kition_office_core::kurbo::{Affine, BezPath, Vec2};
use kition_office_core::preset::Geometry;

use crate::drawing::Geom;

/// The outline of a shape of geometry `geom` filling the box at (`x`, `y`) sized `w` × `h`, page
/// points. `None` for custom paths, which are drawn from themselves, for the plain `line` preset
/// (drawn from corner to corner), and for a box that is not finite.
pub fn shape_outline(geom: &Geom, x: f64, y: f64, w: f64, h: f64) -> Option<BezPath> {
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) {
        return None;
    }
    let name = match geom {
        Geom::Preset { preset, adjust } if preset == "line" && adjust.is_empty() => return None,
        Geom::Preset { preset, .. } if !preset.is_empty() => preset.as_str(),
        Geom::Preset { .. } => "rect",
        Geom::Custom { .. } => return None,
    };
    let g = preset_geometry(name, &geom.adjust_values(), w, h)?;
    Some(Affine::translate(Vec2::new(x, y)) * g.outline())
}

/// Whether a shape's outline is filled even-odd (its holes left open, as a donut's or a frame's).
pub fn fills_even_odd(geom: &Geom) -> bool {
    let name = match geom {
        Geom::Preset { preset, .. } if !preset.is_empty() => preset.as_str(),
        _ => return false,
    };
    preset_geometry(name, &geom.adjust_values(), 100.0, 100.0).is_some_and(|g| g.paths.iter().any(|p| p.even_odd))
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
    use kition_office_core::kurbo::Shape as _;

    #[test]
    fn kinds_and_presets_come_from_the_catalog() {
        let star = shape_outline(&Geom::preset("star5"), 10.0, 20.0, 100.0, 50.0).unwrap();
        let bb = star.bounding_box();
        assert!((bb.x0 - 10.0).abs() < 0.5 && (bb.x1 - 110.0).abs() < 0.5, "{bb:?}");
        assert!(shape_outline(&Geom::preset("heart"), 0.0, 0.0, 10.0, 10.0).is_some());
        // A preset with a guide given and one not: the other takes its default.
        let arrow = Geom::Preset { preset: "rightArrow".into(), adjust: [("adj2".to_string(), 20000.0)].into_iter().collect() };
        assert!(shape_outline(&arrow, 0.0, 0.0, 100.0, 40.0).is_some());
        assert!(shape_outline(&Geom::preset("line"), 0.0, 0.0, 10.0, 10.0).is_none());
        assert!(shape_outline(&Geom::preset("ellipse"), f64::NAN, 0.0, 10.0, 10.0).is_none());
        // An unknown preset falls back to the frame.
        assert!(shape_outline(&Geom::preset("noSuchShape"), 0.0, 0.0, 10.0, 10.0).is_some());
    }
}
