//! A face's OpenType `MATH` table (read by [`kition_office_core::math::table`], which the Office
//! kits share), glyph ink bounds, and which installed face sets math.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use kurbo::Shape;

use crate::{FaceRef, FontDb, FontFace};
use kition_office_core::math::table::{MATH_SUBSTITUTES, MathTable, parse};

/// The face's `MATH` table (parsed once per face).
pub fn table(face: &FontFace) -> Option<Arc<MathTable>> {
    static CACHE: OnceLock<Mutex<HashMap<u32, Option<Arc<MathTable>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(t) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&face.id()) {
        return t.clone();
    }
    let t = face
        .skrifa()
        .and_then(|f| f.table_data(skrifa::raw::types::Tag::new(b"MATH")).map(|d| d.as_bytes().to_vec()))
        .and_then(|bytes| parse(&bytes))
        .map(Arc::new);
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(face.id(), t.clone());
    t
}

/// The kit's face that lends equations their signs; `None` when it is not here and not to come.
pub fn signs() -> Option<FaceRef> {
    let db = FontDb::global();
    let face = db.has_family(crate::MATH_SIGNS_FAMILY).then(|| db.face(crate::MATH_SIGNS_FAMILY, "Regular"))?;
    face.named(crate::MATH_SIGNS_FAMILY).then(|| FaceRef::of(&face))
}

/// The `MATH` table of [`signs`]. A file still to come is asked for, and the equation is laid out again
/// with it.
pub fn sign_table(face: &FontFace) -> Option<Arc<MathTable>> {
    if face.is_to_come() {
        face.need_file();
        return None;
    }
    table(face)
}

/// Ink bounds of a glyph in font units, y up: (x_min, y_min, x_max, y_max). `None` for blank glyphs.
pub fn glyph_bounds(face: &FontFace, gid: u32) -> Option<(f32, f32, f32, f32)> {
    let p = FontDb::global().outline(face, gid);
    if p.elements().is_empty() {
        return None;
    }
    let r = p.bounding_box();
    // Outlines are cached y-down.
    let b = (r.x0 as f32, -r.y1 as f32, r.x1 as f32, -r.y0 as f32);
    (b.0.is_finite() && b.1.is_finite() && b.2.is_finite() && b.3.is_finite()).then_some(b)
}

/// The face to set math in: `family` when installed and it has a `MATH` table, else the first
/// installed substitute that has one, else `family` (or its text substitute) without one.
pub fn resolve_math(family: &str) -> (FaceRef, Option<Arc<MathTable>>) {
    type Found = (FaceRef, Option<Arc<MathTable>>);
    static CACHE: OnceLock<Mutex<HashMap<String, (u64, Found)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let db = FontDb::global();
    // A font lent or installed since may set it.
    let answers = db.answers();
    if let Some((cached, v)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(family)
        && *cached == answers
    {
        return v.clone();
    }
    let mut found = None;
    for fam in std::iter::once(family).chain(MATH_SUBSTITUTES.iter().copied()) {
        if !db.has_family(fam) {
            continue;
        }
        let face = db.face(fam, "Regular");
        if face.is_of_host_to_come() && face.family.eq_ignore_ascii_case(fam) {
            // Whether it has a table shows once the host lent it: the equation is set again then.
            face.need_file();
            found = Some((FaceRef::of(&face), None));
            break;
        }
        if face.family.eq_ignore_ascii_case(fam)
            && let Some(t) = table(&face)
        {
            found = Some((FaceRef::of(&face), Some(t)));
            break;
        }
    }
    let v = found.unwrap_or_else(|| (crate::word::resolve(family, false, false).face, None));
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(family.to_string(), (answers, v.clone()));
    v
}

/// What sets the height of a line holding an equation: its text size, the paragraph's text size,
/// its box (ascent and descent in points) and what it holds.
#[derive(Clone, Copy, Debug)]
pub struct EquationLine {
    /// The size of the equation's text (its largest glyphs).
    pub size: f64,
    /// The text size the equation's structures are spaced by.
    pub base: f64,
    /// The equation's box above and below the baseline.
    pub ascent: f64,
    pub descent: f64,
    /// Whether it has a letter.
    pub letters: bool,
    /// How far a line of the face of its first character reaches above and below the baseline, in em,
    /// when that character is a sign of mathematics (not a digit, an operator of the keyboard or a letter).
    pub sign: Option<(f64, f64)>,
    /// Whether it is only text (no fraction, script, radical or other structure).
    pub plain: bool,
}

/// Ascent and descent, in points, of a line holding an equation set in `family`. A missing
/// Cambria Math (the Office default) keeps a line height of its own whatever face stands in for
/// it. An equation of text only stands 1.136 em of its text size above the baseline and 0.208 em
/// below with letters, 0.950 and 0.222 em with only digits, operators, upright words and other signs; one
/// without letters that starts with a sign of mathematics is as tall as a line of that sign's face. Any
/// other equation stands 0.144 em of its structures' text size above its box, which is at least 0.806 em
/// of that size, and at least 0.222 em of it below. Another family takes the line metrics of the face
/// that sets it, and the box.
pub fn equation_line_metrics(family: &str, eq: EquationLine) -> (f64, f64) {
    if family.eq_ignore_ascii_case("Cambria Math") && crate::word::resolve(family, false, false).substituted {
        if eq.plain {
            let (a, d) = if eq.letters { (1.136, 0.208) } else { eq.sign.unwrap_or((0.950, 0.222)) };
            return (eq.ascent.max(a * eq.size), eq.descent.max(d * eq.size));
        }
        return (eq.ascent.max(0.806 * eq.base) + 0.144 * eq.base, eq.descent.max(0.222 * eq.base));
    }
    let (face, _) = resolve_math(family);
    let (ascent, descent) = crate::word::line_metrics(&face);
    let upem = face.upem.max(1.0);
    (eq.ascent.max(ascent / upem * eq.size), eq.descent.max(descent / upem * eq.size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_cambria_math_keeps_its_own_line_height() {
        if !crate::word::resolve("Cambria Math", false, false).substituted {
            eprintln!("skipped: Cambria Math is installed");
            return;
        }
        let text = EquationLine { size: 1.0, base: 1.0, ascent: 0.0, descent: 0.0, letters: true, sign: None, plain: true };
        assert_eq!(equation_line_metrics("Cambria Math", text), (1.136, 0.208));
        assert_eq!(equation_line_metrics("cambria math", text), (1.136, 0.208));
        assert_eq!(equation_line_metrics("Cambria Math", EquationLine { letters: false, ..text }), (0.950, 0.222));
        // One that starts with a sign of mathematics: a line of the face that has the sign.
        let sign = EquationLine { letters: false, sign: Some((0.882, 0.169)), ..text };
        assert_eq!(equation_line_metrics("Cambria Math", sign), (0.882, 0.169));
        // A structure: its box, at least as tall as the paragraph's text, with room above.
        let structure = EquationLine { size: 10.0, base: 20.0, ascent: 12.0, descent: 2.0, letters: true, sign: None, plain: false };
        let (a, d) = equation_line_metrics("Cambria Math", structure);
        assert!((a - (16.12 + 2.88)).abs() < 1e-9 && (d - 4.44).abs() < 1e-9, "{a} {d}");
        let (a, d) = equation_line_metrics("Cambria Math", EquationLine { ascent: 30.0, descent: 9.0, ..structure });
        assert!((a - 32.88).abs() < 1e-9 && (d - 9.0).abs() < 1e-9, "{a} {d}");
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn system_math_font_has_a_table() {
        // Only meaningful where an open math font is installed (macOS ships STIX Two Math).
        let (face, t) = resolve_math("Cambria Math");
        eprintln!("math font: {} (MATH table: {})", face.family, t.is_some());
        if let Some(t) = t {
            assert!(t.get(kition_office_core::math::table::C::AxisHeight) > 0.0, "{}", face.family);
            assert!(t.get(kition_office_core::math::table::C::FractionRuleThickness) > 0.0);
            let paren = face.glyph_for('(');
            assert!(t.vert.get(&paren).is_some_and(|c| !c.variants.is_empty()), "paren variants in {}", face.family);
        }
    }
}
