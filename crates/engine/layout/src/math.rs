//! Equation layout for Doc: kition-office-core's shared layout
//! ([`kition_office_core::math::layout`]) set in Doc's fonts.

use kition_doc_doc::Palette;
use kition_doc_doc::props::Rgb;
use kition_doc_doc::resolve::ResolvedChar;
use kition_doc_fonts::math::glyph_bounds;
use kition_doc_fonts::{FaceRef, FontDb};
use kition_office_core::math::layout::{self, Base, MathFonts, Shaped, TextFace};
use kition_office_core::math::table::MathTable;
use kition_office_core::math::{MNode, MRun, MSty, Math, MathProps, is_letter};
use std::sync::Arc;

/// A laid-out equation, in Doc's faces.
pub type MathLayout = layout::MathLayout<FaceRef>;
/// Something a laid-out equation draws, in Doc's faces.
pub type MItem = layout::MItem<FaceRef>;

/// Doc's fonts as equation layout needs them.
struct DocFonts;

impl MathFonts for DocFonts {
    type Face = FaceRef;
    fn math_face(&self, family: &str) -> (FaceRef, Option<Arc<MathTable>>) {
        kition_doc_fonts::math::resolve_math(family)
    }
    fn text_face(&self, family: &str, bold: bool, italic: bool) -> TextFace<FaceRef> {
        let r = kition_doc_fonts::word::resolve(family, bold, italic);
        TextFace { face: r.face, synth_bold: r.synth_bold, synth_italic: r.synth_italic }
    }
    fn fallback(&self, c: char, face: &FaceRef) -> Option<FaceRef> {
        FontDb::global().fallback_for(c, face.id()).map(|f| FaceRef::of(&f))
    }
    fn signs(&self) -> Option<FaceRef> {
        kition_doc_fonts::math::signs()
    }
    fn sign_table(&self, face: &FaceRef) -> Option<Arc<MathTable>> {
        kition_doc_fonts::math::sign_table(face)
    }
    fn same(&self, a: &FaceRef, b: &FaceRef) -> bool {
        a.id() == b.id()
    }
    fn covers(&self, face: &FaceRef, c: char) -> bool {
        face.covers(c)
    }
    fn glyph(&self, face: &FaceRef, c: char) -> u32 {
        face.glyph_for(c)
    }
    fn upem(&self, face: &FaceRef) -> f32 {
        face.upem as f32
    }
    fn advance(&self, face: &FaceRef, gid: u32) -> f32 {
        face.advance(gid) as f32
    }
    fn bounds(&self, face: &FaceRef, gid: u32) -> Option<(f32, f32, f32, f32)> {
        glyph_bounds(face, gid)
    }
    fn weight(&self, face: &FaceRef) -> f32 {
        face.get().weight
    }
    fn stands_in(&self, family: &str) -> bool {
        kition_doc_fonts::word::resolve(family, false, false).substituted
    }
    fn line_box(&self, face: &FaceRef, c: char) -> Option<(f32, f32)> {
        let (a, d) = sign_line(face, c)?;
        Some((a as f32, d as f32))
    }
    fn shape(&self, face: &FaceRef, text: &str, script_level: u8) -> Vec<Shaped> {
        let feats = if script_level > 0 { vec![kition_doc_fonts::feature_value(b"ssty", script_level as u32)] } else { Vec::new() };
        kition_doc_fonts::shape(face, text, &feats, |c| c)
            .into_iter()
            .map(|g| Shaped {
                gid: g.gid,
                cluster: g.cluster,
                x_advance: g.x_advance as f32,
                x_offset: g.x_offset as f32,
                y_offset: g.y_offset as f32,
            })
            .collect()
    }
}

/// Lay out an equation set at the size and colour of `rc` (see [`layout::layout_equation`]).
pub fn layout_equation(math: &Math, linear: &str, rc: &ResolvedChar, display: bool, avail: f32, props: &MathProps, counter: &mut u32) -> MathLayout {
    layout_equation_in(&Palette::default(), math, linear, rc, display, avail, props, counter)
}

/// [`layout_equation`] in a document whose theme colours are `palette`.
pub fn layout_equation_in(
    palette: &Palette,
    math: &Math,
    linear: &str,
    rc: &ResolvedChar,
    display: bool,
    avail: f32,
    props: &MathProps,
    counter: &mut u32,
) -> MathLayout {
    let color = palette.or(&rc.color, Rgb::BLACK);
    let text = Base { size: rc.draw_size(), color: kition_kdm::color::Rgb(color.0, color.1, color.2), font: rc.font.clone() };
    let mut laid = layout::layout_equation(&DocFonts, math, linear, &text, display, avail, props, counter);
    box_empty_equation(&mut laid);
    laid
}

/// An empty equation shows where to type: a dotted box, as an empty slot of a structure has, on
/// screen only. The shared layout's prompt there is English words; a document is read in many
/// languages, and its layout cannot depend on the reader's. The box takes the prompt's room.
fn box_empty_equation(laid: &mut MathLayout) {
    let prompt = |item: &MItem| matches!(item, MItem::ScreenOnly(inner) if matches!(**inner, MItem::Glyphs { .. }));
    if laid.items.is_empty() || !laid.items.iter().all(prompt) {
        return;
    }
    let pad = laid.em * 0.05;
    let (x0, x1, y0, y1) = (pad, laid.width - pad, -laid.em * 0.16, laid.em * 0.8);
    let line = |(x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
        let (width, color) = ((laid.em * 0.05).max(0.5), kition_kdm::color::Rgb(0x60, 0x60, 0x60));
        MItem::ScreenOnly(Box::new(MItem::Line { x0, y0, x1, y1, width, color, dotted: true }))
    };
    laid.items = vec![line((x0, y0), (x1, y0)), line((x1, y0), (x1, y1)), line((x1, y1), (x0, y1)), line((x0, y1), (x0, y0))];
    for slot in &mut laid.slots {
        slot.x += pad * 3.0;
    }
}

/// The equation's text size: the largest size it sets glyphs in (scripts and limits are smaller).
/// `None` for an equation with no glyphs.
pub fn text_size(math: &MathLayout) -> Option<f32> {
    math.items
        .iter()
        .filter_map(|item| match item {
            MItem::Glyphs { size, glyphs, .. } if !glyphs.is_empty() => Some(*size),
            _ => None,
        })
        .reduce(f32::max)
}

/// Whether an equation of text only has any letter in its mathematical text (not only digits,
/// operators and other signs). The letters of normal text are its own font's. An equation known
/// only by its linear form has the letters it sets.
pub fn has_letters(math: &Math, laid: &MathLayout) -> bool {
    let letters = |text: &str| text.chars().any(is_letter);
    if math.nodes.is_empty() {
        return laid.items.iter().any(|item| matches!(item, MItem::Glyphs { text, .. } if letters(text)));
    }
    // An upright word is set as digits and operators are, not as a letter of the equation.
    let word = |run: &MRun| matches!(run.sty, Some(MSty::Plain)) && run.text.is_ascii();
    math.nodes.iter().any(|node| matches!(node, MNode::Run(run) if !run.nor && !word(run) && letters(&run.text)))
}

/// How far a line of `face` reaches above and below the baseline for a character `c` an equation takes
/// from it, in em; `None` for a math face.
fn sign_line(face: &FaceRef, c: char) -> Option<(f64, f64)> {
    if kition_doc_fonts::math::table(face).is_some() {
        return None;
    }
    // A Chinese character stands in the Song face.
    if let Some(song) = crate::para::is_han(c).then(|| kition_doc_fonts::word::measured_line_metrics("SimSun")).flatten() {
        return Some(song);
    }
    let (ascent, descent) = kition_doc_fonts::word::line_metrics(face);
    let upem = face.upem.max(1.0);
    Some((ascent / upem, descent / upem))
}

/// What a line of the equation's first character is as tall as, in em, when that is a sign of
/// mathematics: a math face's line, or a line of the face that has the sign.
pub fn first_sign(laid: &MathLayout) -> Option<(f64, f64)> {
    let (text, face) = laid.items.iter().find_map(|item| match item {
        MItem::Glyphs { text, face, glyphs, .. } if !glyphs.is_empty() => Some((text, face)),
        _ => None,
    })?;
    let c = text.chars().next().filter(|c| !c.is_ascii() && !is_letter(*c))?;
    let own = kition_doc_fonts::math::resolve_math("Cambria Math").0;
    Some(if face.id() == own.id() {
        (0.992, 0.208)
    } else {
        // One the equation's face lacks stands in a lower line, that of a font of signs.
        sign_line(face, c).unwrap_or((0.882, 0.169))
    })
}

/// Whether the equation is normal text only, with no mathematical text and no structure.
pub fn is_normal_text(math: &Math) -> bool {
    !math.nodes.is_empty() && math.nodes.iter().all(|node| matches!(node, MNode::Run(run) if run.nor || run.text.is_empty()))
}

/// The ascent and descent, in points, of a line of the equation's text in the fonts that set it,
/// with its box.
pub fn text_line(math: &MathLayout) -> (f32, f32) {
    let lines = math.items.iter().filter_map(|item| match item {
        MItem::Glyphs { size, face, glyphs, .. } if !glyphs.is_empty() => {
            let face = face.get();
            let (ascent, descent) = kition_doc_fonts::word::line_metrics(face);
            let em = f64::from(*size) / face.upem.max(1.0);
            Some(((ascent * em) as f32, (descent * em) as f32))
        }
        _ => None,
    });
    // In a missing Cambria Math a character taller than its font's line keeps the room an equation has above.
    let lead = if DocFonts.stands_in("Cambria Math") { 0.144 * text_size(math).unwrap_or(math.em) } else { 0.0 };
    lines.fold((math.ascent + lead, math.descent), |(a, d), (up, down)| (a.max(up), d.max(down)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_office_core::math::{MRun, MScr, math_alnum};

    fn rc() -> ResolvedChar {
        kition_doc_doc::styles::StyleSheet::default().resolve_char(None, &Default::default())
    }

    fn lay(lin: &str, display: bool) -> MathLayout {
        layout_equation(&Math::default(), lin, &rc(), display, 400.0, &MathProps::default(), &mut 0)
    }

    /// The glyphs of a laid-out equation by line: (baseline, [(x, text)]), top line first.
    fn lines(m: &MathLayout) -> Vec<(f32, Vec<(f32, String)>)> {
        let mut out: Vec<(f32, Vec<(f32, String)>)> = Vec::new();
        for it in &m.items {
            if let MItem::Glyphs { glyphs, text, .. } = it
                && let Some(&(_, x, y)) = glyphs.first()
            {
                match out.iter_mut().find(|l| (l.0 - y).abs() < 0.5) {
                    Some(l) => l.1.push((x, text.clone())),
                    None => out.push((y, vec![(x, text.clone())])),
                }
            }
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        for l in &mut out {
            l.1.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        out
    }

    fn lay_in(math: &Math, lin: &str, display: bool, avail: f32, mp: &MathProps) -> MathLayout {
        layout_equation(math, lin, &rc(), display, avail, mp, &mut 0)
    }

    #[test]
    fn long_display_equations_wrap_before_operators_and_indent() {
        let sum = "y=a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w";
        let mp = MathProps::default();
        let full = lay_in(&Math::default(), sum, true, 1e4, &mp);
        assert_eq!(lines(&full).len(), 1, "fits on one line when there is room");
        let avail = full.width * 0.45;
        // (A sign stands in the middle of its width: a little in from where that starts, or out for a wider one.)
        let inset = lines(&lay_in(&Math::default(), "+", true, avail, &mp))[0].1[0].0;
        assert!(inset.abs() < 1.0, "{inset}");
        assert!(avail > 2.0 * mp.wrap_indent, "room for the indent: {avail}");
        let m = lay_in(&Math::default(), sum, true, avail, &mp);
        let ls = lines(&m);
        assert!(ls.len() >= 2, "{ls:?}");
        assert!((m.width - avail).abs() < 0.01, "the wrapped equation fills the line: {} vs {avail}", m.width);
        for (k, (_, gs)) in ls.iter().enumerate() {
            let (x0, first) = gs.first().cloned().unwrap();
            if k == 0 {
                // Math italic 𝑦 when a font has it; plain y where none does (FreeBSD CI has no fonts).
                assert!(x0.abs() < 0.01 && (first == "𝑦" || first == "y"), "{gs:?}");
            } else {
                // Continuation lines start with the operator, one wrap indent in.
                assert!((x0 - inset - mp.wrap_indent).abs() < 0.01 && first == "+", "line {k}: {gs:?}");
            }
            for (x, t) in gs {
                assert!(*x < avail, "line {k}: {t} at {x} past {avail}");
            }
        }
        // Breaks after the operator, and the operator repeated, as the settings say.
        let after = MathProps { brk_bin: kition_office_core::math::BrkBin::After, ..Default::default() };
        let ls = lines(&lay_in(&Math::default(), sum, true, avail, &after));
        assert!(ls.len() >= 2 && ls[0].1.last().is_some_and(|g| g.1 == "+") && ls[1].1[0].1 != "+", "{ls:?}");
        let repeat = MathProps { brk_bin: kition_office_core::math::BrkBin::Repeat, wrap_right: true, ..Default::default() };
        let m = lay_in(&Math::default(), sum, true, avail, &repeat);
        let ls = lines(&m);
        assert!(ls.len() >= 2 && ls[0].1.last().is_some_and(|g| g.1 == "+") && ls[1].1[0].1 == "+", "{ls:?}");
        // Inline equations never wrap.
        assert_eq!(lines(&lay_in(&Math::default(), sum, false, avail, &mp)).len(), 1);
        // A term wider than the line overflows it rather than breaking inside.
        let frac = lay_in(&Math::default(), "y=(a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w)/2", true, avail, &mp);
        assert!(frac.width > avail && frac.items.iter().any(|i| matches!(i, MItem::Rect { .. })), "{}", frac.width);
    }

    #[test]
    fn manual_breaks_start_new_lines() {
        let mp = MathProps::default();
        let nodes = vec![MNode::Run(MRun::new("a=b")), MNode::Run(MRun { brk: Some(0), ..MRun::new("+c") })];
        let m = lay_in(&Math { nodes, ..Default::default() }, "", true, 400.0, &mp);
        let ls = lines(&m);
        assert_eq!(ls.len(), 2, "{ls:?}");
        // Where the width of a sign starts, whose glyph stands in the middle of it.
        let start = |sign: &str, x: f32| x - lines(&lay_in(&Math::default(), sign, true, 400.0, &mp))[0].1[0].0;
        assert!((start("+", ls[1].1[0].0) - mp.wrap_indent).abs() < 0.01 && ls[1].1[0].1 == "+", "{ls:?}");
        assert!(m.width < 400.0, "a manually broken equation is as wide as its lines");
        // `m:alnAt`: the new line's operator sits under the first line's first operator.
        let nodes = vec![MNode::Run(MRun::new("a=b")), MNode::Run(MRun { brk: Some(1), ..MRun::new("+c") })];
        let ls = lines(&lay_in(&Math { nodes, ..Default::default() }, "", true, 400.0, &mp));
        let eq_x = ls[0].1.iter().find(|g| g.1 == "=").unwrap().0;
        assert!((start("+", ls[1].1[0].0) - start("=", eq_x)).abs() < 0.01, "{ls:?}");
    }

    #[test]
    fn short_display_equations_stay_on_one_line() {
        let mp = MathProps::default();
        let one = lay_in(&Math::default(), "a+b=c", true, 400.0, &mp);
        assert_eq!(lines(&one).len(), 1);
        let plain = lay_in(&Math::default(), "a+b=c", false, 400.0, &mp);
        assert!(one.width < 400.0 && (one.width - plain.width).abs() < 0.01, "{} vs {}", one.width, plain.width);
    }

    #[test]
    fn fraction_is_stacked_with_a_rule() {
        let flat = lay("ab", true);
        let f = lay("a/b", true);
        assert!(f.ascent > flat.ascent + 2.0 && f.descent > flat.descent + 2.0, "{f:?}");
        assert!(f.items.iter().any(|i| matches!(i, MItem::Rect { .. })), "fraction rule");
        assert!(f.width < flat.width * 1.2, "stacked, not side by side");
    }

    #[test]
    fn superscript_is_raised_and_smaller() {
        let m = lay("x^2", false);
        let sizes: Vec<(f32, f32)> = m
            .items
            .iter()
            .filter_map(|i| match i {
                MItem::Glyphs { size, glyphs, .. } => glyphs.first().map(|g| (*size, g.2)),
                _ => None,
            })
            .collect();
        assert_eq!(sizes.len(), 2, "{m:?}");
        assert!(sizes[1].0 < sizes[0].0 && sizes[1].1 > 2.0, "{sizes:?}");
    }

    #[test]
    fn operators_get_spaces_and_unary_minus_does_not() {
        let tight = lay("ab", false);
        let spaced = lay("a+b", false);
        let unary = lay("−b", false);
        let plus_w = lay("+", false).width;
        assert!(spaced.width > tight.width + plus_w + 2.0, "medium spaces around +");
        assert!(unary.width < lay("b", false).width + plus_w + 1.0, "no space after a unary minus");
    }

    #[test]
    fn display_operators_are_big_with_limits_over_and_under() {
        let d = lay("∑_(i=1)^n▒i", true);
        let t = lay("∑_(i=1)^n▒i", false);
        assert!(d.ascent + d.descent > t.ascent + t.descent, "display sum taller");
        assert!(d.width < t.width + 4.0, "limits stacked in display");
    }

    #[test]
    fn delimiters_grow_around_tall_content() {
        let small = lay("(x)", true);
        let big = lay("((a)/(b))", true);
        let h = |m: &MathLayout| m.ascent + m.descent;
        assert!(h(&big) > h(&small) * 1.4, "{} vs {}", h(&big), h(&small));
    }

    #[test]
    fn every_structure_lays_out() {
        use kition_office_core::math::*;
        let x = || vec![MNode::Run(MRun::new("x"))];
        let nodes = vec![
            MNode::Acc { chr: '\u{302}', e: x() },
            MNode::Acc { chr: '\u{305}', e: x() },
            MNode::Bar { top: false, e: x() },
            MNode::BorderBox { hide: [false; 4], strike: [true; 4], e: x() },
            MNode::Boxed { e: x() },
            MNode::GroupChr { chr: '⏟', top: false, e: x() },
            MNode::EqArr { rows: vec![vec![MNode::Run(MRun::new("x&=1"))], vec![MNode::Run(MRun::new("y&=22"))]] },
            MNode::Matrix { rows: vec![vec![x(), x()], vec![x(), Vec::new()]], col_jc: vec![] },
            MNode::Phant { show: false, zero_wid: false, zero_asc: false, zero_desc: true, e: x() },
            MNode::Lim { upper: false, e: vec![MNode::Run(MRun::plain("lim"))], lim: x() },
            MNode::Rad { deg: x(), deg_hide: false, e: x() },
            MNode::Script { kind: ScriptKind::Pre, base: x(), sub: x(), sup: x() },
            MNode::Frac { kind: FracKind::Skewed, num: x(), den: x() },
            MNode::Frac { kind: FracKind::Linear, num: x(), den: x() },
            MNode::Frac { kind: FracKind::NoBar, num: x(), den: x() },
            MNode::Delim { beg: None, end: Some('|'), sep: Some('|'), grow: true, shp_match: true, elems: vec![x(), x()] },
            MNode::Run(MRun { text: "text".into(), nor: true, ..Default::default() }),
            MNode::Run(MRun { text: "R".into(), scr: MScr::DoubleStruck, ..Default::default() }),
        ];
        for n in nodes {
            let m = layout_equation(&Math { nodes: vec![n.clone()], ..Default::default() }, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
            assert!(m.width > 0.0 && m.ascent + m.descent > 0.0, "{n:?} → {m:?}");
            for it in &m.items {
                if let MItem::Glyphs { glyphs, .. } = it {
                    assert!(glyphs.iter().all(|g| g.1.is_finite() && g.2.is_finite()));
                }
            }
        }
    }

    #[test]
    fn normal_text_falls_back_for_letters_its_font_lacks() {
        // An empty equation's placeholder (`m:nor` text in Times New Roman):
        // its Chinese letters are drawn in a face that has them, never as missing glyphs.
        let text = "Type \u{5728}\u{6b64}\u{5904}";
        let run = MRun { text: text.into(), nor: true, font: Some("Times New Roman".into()), ..Default::default() };
        let m = layout_equation(&Math { nodes: vec![MNode::Run(run)], ..Default::default() }, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        let mut drawn = 0;
        for it in &m.items {
            if let MItem::Glyphs { face, glyphs, .. } = it {
                assert!(glyphs.iter().all(|g| g.0 != 0), "a missing glyph in {}", face.get().family);
                drawn += glyphs.len();
            }
        }
        assert!(drawn >= text.chars().filter(|c| !c.is_whitespace()).count(), "{drawn}");
    }

    #[test]
    fn signs_a_text_font_lacks_or_has_too_small_come_from_the_font_with_them() {
        let Some(signs) = kition_doc_fonts::math::signs() else {
            eprintln!("skipped: no kition-resources checkout next to the repository");
            return;
        };
        if kition_doc_fonts::math::resolve_math("Cambria Math").1.is_some() {
            eprintln!("skipped: a font made for equations is installed");
            return;
        }
        // Each glyph run: its character or, for a sign of another size, none; whether it is in that font;
        // and how tall its glyph is, in points.
        let drawn = |linear: &str| -> Vec<(String, bool, f32)> {
            let run = |item: &MItem| {
                let MItem::Glyphs { face, size, glyphs, text, .. } = item else { return None };
                assert!(glyphs.iter().all(|glyph| glyph.0 != 0), "{linear}: a missing glyph of {text:?} in {}", face.get().family);
                let (_, y0, _, y1) = glyph_bounds(face, glyphs.first()?.0)?;
                Some((text.clone(), face.id() == signs.id(), (y1 - y0) * size / face.upem as f32))
            };
            lay(linear, true).items.iter().filter_map(run).collect()
        };
        let of =
            |runs: &[(String, bool, f32)], c: &str| runs.iter().find(|run| run.0.contains(c)).cloned().unwrap_or_else(|| panic!("{c} in {runs:?}"));
        // Signs the text font has none of: operators, an arrow over a letter, a brace over a sum, double-struck letters.
        for (linear, sign) in [("a⊕b", "⊕"), ("∮_C▒x", "∮"), ("∬_D▒x", "∬"), ("a⋅b", "⋅"), ("x ⃗", "\u{20d7}"), ("⏞(a+b)", "⏞"), ("ℂ", "ℂ")]
        {
            assert!(of(&drawn(linear), sign).1, "{linear}");
        }
        // A bracket around a fraction is as tall as it, one around a digit the text font's own.
        let (tall, small) = (of(&drawn("(a/b)"), "("), of(&drawn("(1)"), "("));
        assert!(tall.1 && !small.1 && tall.2 > small.2 * 1.5, "{tall:?} {small:?}");
        // The letters stay in the text font.
        assert!(!of(&drawn("(a/b)"), "a").1 && !of(&drawn("a⊕b"), "b").1);
    }

    #[test]
    fn caret_slots_cover_every_position() {
        use kition_office_core::math::edit::{MathPos, move_right, units};
        let math = Math { nodes: kition_office_core::math::parse_linear("x=(-b±√(b^2-4ac))/2a+■(a&b@c&d)"), ..Default::default() };
        let m = layout_equation(&math, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        // Walking the caret through the equation, every position has a slot.
        let mut p = MathPos::default();
        let mut seen = 0;
        loop {
            let s = m.slots.iter().find(|s| s.path == p.path && s.off == p.off);
            assert!(s.is_some(), "no slot for {p:?}");
            seen += 1;
            match move_right(&math.nodes, &p) {
                Some(n) => p = n,
                None => break,
            }
            assert!(seen < 500);
        }
        assert_eq!(p.off, units(&math.nodes));
        // Hit testing finds the denominator below the bar.
        let den = m.slots.iter().find(|s| s.path == vec![(1, 1)]).unwrap();
        let hit = m.hit(den.x + 1.0, den.y).unwrap();
        assert_eq!(hit.path, vec![(1, 1)]);
    }

    #[test]
    fn empty_slots_show_placeholders_on_screen_only() {
        let math = Math { nodes: kition_office_core::math::parse_linear("⬚/⬚"), ..Default::default() };
        let m = layout_equation(&math, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        assert!(m.items.iter().all(|i| matches!(i, MItem::ScreenOnly(_) | MItem::Rect { .. })), "{:?}", m.items);
        assert!(m.slots.iter().any(|s| s.path == vec![(0, 0)] && s.off == 0));
        let empty = layout_equation(&Math::default(), "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        assert!(empty.width > 10.0 && empty.items.iter().all(|i| matches!(i, MItem::ScreenOnly(_))));
    }

    #[test]
    fn numbered_equations_fill_the_line_with_the_number_at_the_right() {
        let math = Math { nodes: kition_office_core::math::parse_linear("E=mc^2#(1)"), ..Default::default() };
        let m = layout_equation(&math, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        assert!((m.width - 400.0).abs() < 0.01, "{}", m.width);
        let xs: Vec<f32> =
            m.items.iter().filter_map(|i| if let MItem::Glyphs { glyphs, .. } = i { glyphs.first().map(|g| g.1) } else { None }).collect();
        let max = xs.iter().cloned().fold(0.0f32, f32::max);
        assert!(max > 350.0, "number at the right margin: {xs:?}");
        let min = xs.iter().cloned().fold(f32::MAX, f32::min);
        assert!(min > 120.0 && min < 220.0, "equation centred: {xs:?}");
        // Automatic numbers count.
        let auto = Math { nodes: kition_office_core::math::parse_linear("a=b#"), ..Default::default() };
        let mut n = 4;
        let _ = layout_equation(&auto, "", &rc(), true, 400.0, &MathProps::default(), &mut n);
        assert_eq!(n, 5);
        assert_eq!(kition_office_core::math::layout::auto_numbers(&auto, true), 1);
    }

    #[test]
    fn math_alphabets() {
        assert_eq!(math_alnum('x', false, true, MScr::Roman), '𝑥');
        assert_eq!(math_alnum('h', false, true, MScr::Roman), 'ℎ');
        assert_eq!(math_alnum('R', false, false, MScr::DoubleStruck), 'ℝ');
        assert_eq!(math_alnum('α', false, true, MScr::Roman), '𝛼');
        assert_eq!(math_alnum('2', false, true, MScr::Roman), '2');
        assert_eq!(math_alnum('A', true, false, MScr::Roman), '𝐀');
    }

    #[test]
    fn hostile_trees_never_panic() {
        use kition_office_core::math::*;
        // Deep nesting.
        let mut n = vec![MNode::Run(MRun::new("x"))];
        for _ in 0..500 {
            n = vec![MNode::Frac { kind: FracKind::Bar, num: n.clone(), den: Vec::new() }];
        }
        let _ = layout_equation(&Math { nodes: n, ..Default::default() }, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        // Empty everything.
        let empty = vec![
            MNode::Nary { chr: '\0', lim_loc: None, grow: true, sub_hide: false, sup_hide: false, sub: vec![], sup: vec![], e: vec![] },
            MNode::Delim { beg: Some('\u{10FFFF}'), end: None, sep: None, grow: true, shp_match: false, elems: vec![] },
            MNode::Matrix { rows: vec![vec![]], col_jc: vec![] },
            MNode::EqArr { rows: vec![] },
            MNode::Run(MRun { text: String::new(), size: Some(f32::NAN), ..Default::default() }),
        ];
        let m = layout_equation(&Math { nodes: empty, ..Default::default() }, "", &rc(), true, 400.0, &MathProps::default(), &mut 0);
        assert!(m.width.is_finite() && m.ascent.is_finite());
        // Breaks everywhere, odd wrap settings, no room at all.
        let runs: Vec<MNode> = (0..2000).map(|i| MNode::Run(MRun { brk: (i % 3 == 0).then_some((i % 256) as u8), ..MRun::new("−+=") })).collect();
        for avail in [0.0, f32::NAN, 1e9] {
            for brk_bin in [BrkBin::Before, kition_office_core::math::BrkBin::After, kition_office_core::math::BrkBin::Repeat] {
                let mp = MathProps { brk_bin, brk_bin_sub: BrkBinSub::PlusMinus, wrap_indent: f32::INFINITY, wrap_right: avail == 0.0 };
                let m = layout_equation(&Math { nodes: runs.clone(), ..Default::default() }, "", &rc(), true, avail, &mp, &mut 0);
                assert!(m.width.is_finite() && m.descent.is_finite());
            }
        }
    }
}
