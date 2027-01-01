//! How letters look beyond their colour: the fill, outline, shadow, glow and reflection among the
//! text effects a `.docx` keeps on a run (`w14:textFill`, `w14:textOutline`, `w14:shadow`,
//! `w14:glow`, `w14:reflection`), read from their kept XML ([`CharProps::text_effects`]) whenever
//! text is drawn. The XML is what is stored and saved; nothing here is.
//!
//! The effects are DrawingML's, but for a colour's `w14:alpha`: the programs that write it mean how
//! much shows through by it (100,000: all of it), where `a:alpha` is how much covers.
//!
//! [`CharProps::text_effects`]: crate::props::CharProps::text_effects

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use kition_office_core::drawingml::scheme_slot_from_ooxml;
use kition_office_core::geom::emu_to_pt;
use kition_office_core::stored::{RectAlign, Reflection};
use kition_office_core::xml::{self, Element};

use crate::color::{Color, ColorBase, ColorMod, SchemeSlot};
use crate::drawing::{Fill, Gradient, GradientPath, GradientStop};
use crate::effects::{Glow, Shadow};
use crate::props::{Rgb, TextOutline, TextPaint};

/// Most gradient stops read.
const MAX_STOPS: usize = 32;
/// Most looks kept read; past it they are read again.
const MAX_KEPT: usize = 512;

/// The look a run's text effects give its letters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLook {
    /// The outline, when it is one to draw.
    pub outline: Option<TextOutline>,
    /// The outline's colour as it is given, its transforms too.
    pub outline_color: Option<Color>,
    /// The fill in place of the text's colour ([`Fill::None`]: the letters are not filled).
    pub fill: Option<Fill>,
    pub shadow: Option<Shadow>,
    pub glow: Option<Glow>,
    pub reflection: Option<Reflection>,
    /// A shadow with a blur, a glow with a size or a reflection is given: the letters print as a
    /// picture.
    pub blur: bool,
}

impl TextLook {
    /// The look the kept effects `xml` give; `None` for effects that change nothing of it
    /// (ligatures, number forms) or are not well formed.
    pub fn read(xml: &str) -> Option<Arc<TextLook>> {
        static READ: LazyLock<Mutex<HashMap<String, Option<Arc<TextLook>>>>> = LazyLock::new(Default::default);
        if !["w14:textFill", "w14:textOutline", "w14:shadow", "w14:glow", "w14:reflection"].iter().any(|name| xml.contains(name)) {
            return None;
        }
        // The runs of a document share a few looks, and each run is resolved many times.
        let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(look) = read.get(xml) {
            return look.clone();
        }
        let look = parse(xml).filter(|look| *look != TextLook::default()).map(Arc::new);
        if read.len() >= MAX_KEPT {
            read.clear();
        }
        read.insert(xml.to_string(), look.clone());
        look
    }
}

/// The mark by each character of a run that is emphasized the East Asian way (`w:em`), read from the
/// kept XML too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmphasisMark {
    /// A dot below the character (`dot`, `underDot`).
    Dot,
    /// A comma above it (`comma`).
    Comma,
    /// A circle above it (`circle`).
    Circle,
}

impl EmphasisMark {
    /// The mark the kept effects `xml` give; `None` without one or with one of another kind.
    pub fn read(xml: &str) -> Option<EmphasisMark> {
        let (_, from) = xml.split_once("<w:em ")?;
        let (tag, _) = from.split_once('>')?;
        let (_, value) = tag.split_once("w:val=\"")?;
        match value.split_once('"')?.0 {
            "dot" | "underDot" => Some(EmphasisMark::Dot),
            "comma" => Some(EmphasisMark::Comma),
            "circle" => Some(EmphasisMark::Circle),
            _ => None,
        }
    }
}

/// The kept effects `xml` without a fill (`w14:textFill`), so that letters take their colour again;
/// `None` when nothing is left.
pub fn without_fill(xml: &str) -> Option<String> {
    let (mut out, mut rest) = (String::with_capacity(xml.len()), xml);
    while let Some((before, from)) = rest.split_once("<w14:textFill") {
        out.push_str(before);
        rest = match from.split_once('>') {
            Some((head, after)) if head.ends_with('/') => after,
            Some((_, after)) => after.split_once("</w14:textFill>").map_or("", |(_, after)| after),
            None => "",
        };
    }
    out.push_str(rest);
    (!out.is_empty()).then_some(out)
}

fn parse(xml: &str) -> Option<TextLook> {
    let root = xml::parse(&format!("<r>{xml}</r>")).ok()?.root;
    let positive = |e: &Element, name: &str| int(e, name).is_some_and(|v| v > 0);
    let (shadow, glow, reflection) = (root.child("shadow"), root.child("glow"), root.child("reflection"));
    let outline = outline(&root);
    Some(TextLook {
        outline,
        outline_color: outline.and_then(|_| line_paint(root.child("textOutline")?)).map(|c| Color { alpha: None, ..c }),
        fill: root.child("textFill").and_then(|f| f.elements().find_map(fill)),
        shadow: shadow.and_then(cast),
        glow: glow.and_then(|e| Some(Glow { color: color(e)?, size: length(e, "w14:rad") })).filter(|g| g.size > 0.0),
        reflection: reflection.and_then(mirrored),
        blur: shadow.is_some_and(|s| positive(s, "w14:blurRad")) || glow.is_some_and(|g| positive(g, "w14:rad")) || reflection.is_some(),
    })
}

fn int(e: &Element, name: &str) -> Option<i64> {
    e.attr(name)?.trim().parse().ok()
}

/// A length in EMU, as points; 0 when not given.
fn length(e: &Element, name: &str) -> f64 {
    int(e, name).map_or(0.0, |v| emu_to_pt(v).max(0.0))
}

/// A whole number in 1/100,000, as a fraction.
fn fraction(e: &Element, name: &str) -> Option<f64> {
    int(e, name).map(|v| v as f64 / 100_000.0)
}

/// An angle in 1/60,000 degree, as degrees.
fn angle(e: &Element, name: &str) -> Option<f64> {
    int(e, name).map(|v| v as f64 / 60_000.0)
}

/// The visible outline (a colour that is not given as `w14:alpha` 0, and a width) with its fill,
/// each in one colour.
fn outline(effects: &Element) -> Option<TextOutline> {
    // The colour of a fill element (a gradient's first stop); `None` for none.
    let paint = |fill: &Element| -> Option<TextPaint> {
        let color = match fill.local() {
            "solidFill" => fill.elements().next()?,
            "gradFill" => fill.child("gsLst")?.child("gs")?.elements().next()?,
            _ => return None,
        };
        if color.child("alpha").and_then(|a| int(a, "w14:val")).unwrap_or(100_000) <= 0 {
            return None;
        }
        match color.local() {
            "srgbClr" => color.attr("w14:val").and_then(Rgb::parse).map(TextPaint::Rgb),
            "schemeClr" => slot(color).map(TextPaint::Theme),
            _ => None,
        }
    };
    let painted = |e: &Element| e.elements().find(|k| matches!(k.local(), "solidFill" | "gradFill")).and_then(paint);
    let line = effects.child("textOutline")?;
    let width = int(line, "w14:w").map_or(0.0, |w| (w as f32 / 12_700.0).clamp(0.0, 100.0));
    let stroke = painted(line)?;
    (width > 0.0).then(|| TextOutline { stroke, width, fill: effects.child("textFill").map(painted) })
}

/// The colour a line is drawn in (a gradient's first stop).
fn line_paint(line: &Element) -> Option<Color> {
    match line.elements().find_map(fill)? {
        Fill::Solid(c) => Some(c),
        Fill::Gradient(g) => g.stops.into_iter().next().map(|s| s.color),
        _ => None,
    }
}

fn slot(color: &Element) -> Option<SchemeSlot> {
    scheme_slot_from_ooxml(color.attr("w14:val")?).filter(|s| *s != SchemeSlot::Placeholder)
}

/// The colour inside `e`, its transforms in order and its opacity.
fn color(e: &Element) -> Option<Color> {
    let c = e.elements().find(|c| matches!(c.local(), "srgbClr" | "schemeClr"))?;
    let base = match c.local() {
        "srgbClr" => ColorBase::Rgb(Rgb::parse(c.attr("w14:val")?)?.into()),
        _ => ColorBase::Theme(slot(c)?),
    };
    let mut out = Color { base, alpha: None, mods: Vec::new() };
    for m in c.elements().take(32) {
        let units = int(m, "w14:val").unwrap_or(0).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        if m.local() == "alpha" {
            out = out.with_alpha((1.0 - f64::from(units) / 100_000.0).clamp(0.0, 1.0));
        } else {
            out.mods.extend(ColorMod::from_units(m.local(), units));
        }
    }
    Some(out)
}

/// A fill element; `None` for any other element and for one that gives no colour.
fn fill(e: &Element) -> Option<Fill> {
    match e.local() {
        "noFill" => Some(Fill::None),
        "solidFill" => color(e).map(Fill::Solid),
        "gradFill" => {
            let gradient = gradient(e)?;
            Some(match gradient.stops.as_slice() {
                [one] => Fill::Solid(one.color.clone()),
                _ => Fill::Gradient(gradient),
            })
        }
        _ => None,
    }
}

/// A gradient with its stops in order; `None` without any.
fn gradient(e: &Element) -> Option<Gradient> {
    let mut stops: Vec<GradientStop> = e
        .child("gsLst")?
        .elements()
        .filter(|s| s.local() == "gs")
        .take(MAX_STOPS)
        .filter_map(|s| Some(GradientStop { pos: fraction(s, "w14:pos").unwrap_or(0.0).clamp(0.0, 1.0), color: color(s)? }))
        .collect();
    if stops.is_empty() {
        return None;
    }
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    if let Some(path) = e.child("path") {
        return Some(Gradient::along(stops, path.attr("w14:path").and_then(GradientPath::from_ooxml).unwrap_or(GradientPath::Circle)));
    }
    Some(Gradient::linear(stops, e.child("lin").and_then(|l| angle(l, "w14:ang")).unwrap_or(0.0).rem_euclid(360.0)))
}

/// A shadow to draw: one of some size and in a colour that shows. What it does not say is 0 (not
/// what a shape's shadow has then), its size too: a shadow inside the letters is written like that.
fn cast(e: &Element) -> Option<Shadow> {
    let mut s = Shadow::new(color(e)?);
    s.blur = length(e, "w14:blurRad");
    s.distance = length(e, "w14:dist");
    s.angle = angle(e, "w14:dir").unwrap_or(0.0);
    s.sx = fraction(e, "w14:sx").unwrap_or(0.0);
    s.sy = fraction(e, "w14:sy").unwrap_or(0.0);
    s.kx = angle(e, "w14:kx").unwrap_or(0.0);
    s.ky = angle(e, "w14:ky").unwrap_or(0.0);
    s.align = e.attr("w14:algn").and_then(RectAlign::from_ooxml);
    (s.sx != 0.0 && s.sy != 0.0 && crate::effects::opacity(&s.color) > 0.0).then_some(s)
}

/// A reflection to draw: one of some size that shows somewhere. What it does not say is 0.
fn mirrored(e: &Element) -> Option<Reflection> {
    let d = Reflection::default();
    let r = Reflection {
        blur: length(e, "w14:blurRad"),
        start_alpha: fraction(e, "w14:stA").unwrap_or(0.0).clamp(0.0, 1.0),
        start_pos: fraction(e, "w14:stPos").unwrap_or(0.0).clamp(0.0, 1.0),
        end_alpha: fraction(e, "w14:endA").unwrap_or(0.0).clamp(0.0, 1.0),
        end_pos: fraction(e, "w14:endPos").unwrap_or(0.0).clamp(0.0, 1.0),
        distance: length(e, "w14:dist"),
        angle: angle(e, "w14:dir").unwrap_or(0.0),
        fade_angle: angle(e, "w14:fadeDir").unwrap_or(0.0),
        sx: fraction(e, "w14:sx").unwrap_or(0.0),
        sy: fraction(e, "w14:sy").unwrap_or(0.0),
        kx: angle(e, "w14:kx").unwrap_or(0.0),
        ky: angle(e, "w14:ky").unwrap_or(0.0),
        align: e.attr("w14:algn").and_then(RectAlign::from_ooxml).unwrap_or(d.align),
        rotate_with_shape: d.rotate_with_shape,
    };
    // Only a mirror image: programs write one the right way up, or of no size, for none.
    (r.sx != 0.0 && r.sy < 0.0 && r.end_pos > r.start_pos && r.start_alpha.max(r.end_alpha) > 0.0).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(xml: &str) -> TextLook {
        TextLook::read(xml).map(|look| (*look).clone()).unwrap_or_default()
    }

    #[test]
    fn a_fill_is_read_with_its_stops_transforms_and_transparency() {
        let xml = r#"<w14:textFill><w14:gradFill><w14:gsLst><w14:gs w14:pos="100000"><w14:schemeClr w14:val="accent1"><w14:lumMod w14:val="50000"/></w14:schemeClr></w14:gs><w14:gs w14:pos="0"><w14:srgbClr w14:val="FF0000"><w14:alpha w14:val="25000"/></w14:srgbClr></w14:gs></w14:gsLst><w14:lin w14:ang="5400000" w14:scaled="0"/></w14:gradFill></w14:textFill>"#;
        let Some(Fill::Gradient(g)) = look(xml).fill else { panic!("a gradient") };
        assert_eq!((g.angle, g.path, g.stops.len()), (90.0, None, 2));
        assert_eq!((g.stops[0].pos, g.stops[0].color.clone()), (0.0, Color::from(Rgb(255, 0, 0)).with_alpha(0.75)));
        assert_eq!(g.stops[1].color, Color { base: ColorBase::Theme(SchemeSlot::Accent1), alpha: None, mods: vec![ColorMod::LumMod(50_000)] });
        assert_eq!(look("<w14:textFill><w14:noFill/></w14:textFill>").fill, Some(Fill::None));
        // Effects that say nothing of how letters are painted, and broken ones.
        assert_eq!(TextLook::read(r#"<w14:ligatures w14:val="standard"/>"#), None);
        assert_eq!(TextLook::read("<w14:textFill><w14:solidFill>"), None);
    }

    #[test]
    fn effects_that_draw_nothing_are_none() {
        let shadow = |rest: &str| {
            look(&format!(
                r#"<w14:shadow w14:blurRad="38100" w14:dist="19050" w14:dir="2700000" {rest}><w14:srgbClr w14:val="000000"><w14:alpha w14:val="60000"/></w14:srgbClr></w14:shadow>"#
            ))
            .shadow
        };
        let s = shadow(r#"w14:sx="100000" w14:sy="100000""#).expect("a shadow");
        assert_eq!((s.blur, s.distance, s.angle, s.color.alpha), (3.0, 1.5, 45.0, Some(0.4)));
        assert_eq!(shadow(r#"w14:sx="0" w14:sy="0""#), None);
        let mirror = r#"<w14:reflection w14:blurRad="6350" w14:stA="55000" w14:stPos="0" w14:endA="300" w14:endPos="45500" w14:dist="0" w14:dir="5400000" w14:fadeDir="5400000" w14:sx="100000" w14:sy="-100000" w14:kx="0" w14:ky="0" w14:algn="bl"/>"#;
        let r = look(mirror).reflection.expect("a reflection");
        assert_eq!((r.start_alpha, r.end_pos, r.sy, r.align), (0.55, 0.455, -1.0, RectAlign::BottomLeft));
        assert_eq!(look(&mirror.replace("-100000", "100000")).reflection, None);
        assert_eq!(look(r#"<w14:glow w14:rad="0"><w14:srgbClr w14:val="FF0000"/></w14:glow>"#).glow, None);
    }

    #[test]
    fn a_size_a_shadow_or_a_reflection_does_not_give_is_none() {
        // As a shadow inside the letters is written.
        let inside = r#"<w14:shadow w14:blurRad="63500" w14:dist="50800" w14:dir="13500000"><w14:srgbClr w14:val="000000"/></w14:shadow>"#;
        assert_eq!(look(inside).shadow, None);
        assert!(look(&inside.replace("w14:dir", r#"w14:sx="100000" w14:sy="100000" w14:dir"#)).shadow.is_some());
        let mirror = r#"<w14:reflection w14:stA="55000" w14:endPos="45500" w14:sx="100000" w14:sy="-100000"/>"#;
        assert!(look(mirror).reflection.is_some());
        for left_out in [r#" w14:stA="55000""#, r#" w14:endPos="45500""#, r#" w14:sx="100000""#, r#" w14:sy="-100000""#] {
            assert_eq!(look(&mirror.replace(left_out, "")).reflection, None, "{left_out}");
        }
    }

    #[test]
    fn a_fill_is_taken_out_of_the_kept_effects() {
        let fill = "<w14:textFill><w14:noFill/></w14:textFill>";
        assert_eq!(without_fill(&format!("<a/>{fill}<b/>")).as_deref(), Some("<a/><b/>"));
        assert_eq!(without_fill("<w14:textFill/><b/>").as_deref(), Some("<b/>"));
        assert_eq!(without_fill(fill), None);
    }
}
