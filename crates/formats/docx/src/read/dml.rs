//! DrawingML shape properties (`wps:spPr`, `pic:spPr`, `a:blip`) read into the shared stored types
//! (`kition_office_core::stored`, `KitDrawing` section 10): colours, fills, lines, effects, preset
//! geometry and picture corrections. The units change here: EMU to points, 1/60,000 degree to
//! degrees, 1/1,000 percent (DrawingML's `ST_Percentage`, 100,000 for 100%) to fractions, each on
//! the grid `stored::quant` gives, so the value read is the value written back.

use std::collections::BTreeMap;

use kition_doc_doc::color::{Color, ColorBase, ColorMod, SchemeSlot};
use kition_doc_doc::drawing::{
    Dash, DashPreset, Effects, Fill, Geom, Glow, Gradient, GradientPath, GradientStop, Line, PatternFill, PictureAdjust, Shadow, quant,
};
use kition_office_core::geom::emu_to_pt;
use kition_office_core::stored::{Compound, LineCap, LineEnd, LineEndKind, LineEndSize, LineJoin, PenAlign, RectAlign, Reflection};

use crate::units::int;
use crate::xml::El;

/// Most gradient stops kept.
const MAX_STOPS: usize = 32;

fn is_color(e: &El) -> bool {
    matches!(e.name.as_str(), "a:srgbClr" | "a:schemeClr" | "a:prstClr" | "a:sysClr" | "a:scrgbClr" | "a:hslClr")
}

/// A length attribute in EMU, as points.
pub(crate) fn emu_attr(e: &El, name: &str) -> Option<f64> {
    e.attr(name).and_then(int).map(|v| quant::length(emu_to_pt(v)))
}

/// A whole-number attribute in 1/100,000 as a fraction.
fn fraction_attr(e: &El, name: &str) -> Option<f64> {
    e.attr(name).and_then(int).map(|v| quant::fraction(v as f64 / 100_000.0))
}

/// An angle attribute in 1/60,000 degree, as degrees within 0..360.
fn angle_attr(e: &El, name: &str) -> Option<f64> {
    e.attr(name).and_then(int).map(|v| quant::angle(v as f64 / 60_000.0))
}

/// A signed angle attribute in 1/60,000 degree (a skew), as degrees.
fn skew_attr(e: &El, name: &str) -> Option<f64> {
    e.attr(name).and_then(int).map(|v| quant::angle_offset(v as f64 / 60_000.0))
}

fn bool_attr(e: &El, name: &str) -> Option<bool> {
    match e.attr(name)?.trim() {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

/// A colour element (`a:srgbClr`, `a:schemeClr`, `a:prstClr`, `a:sysClr`, `a:scrgbClr`,
/// `a:hslClr`), or the first one inside `e`, with its transforms in order and its `a:alpha` as the
/// colour's opacity.
pub(crate) fn color(e: &El) -> Option<Color> {
    let c = if is_color(e) { e } else { e.els().find(|c| is_color(c))? };
    let pct = |n: &str| c.attr(n).and_then(int).map_or(0.0, |v| (v as f64 / 100_000.0).clamp(0.0, 1.0));
    let base = match c.name.as_str() {
        "a:srgbClr" => ColorBase::Rgb(kition_office_core::model::Rgb::parse(c.attr("val")?)?),
        "a:schemeClr" => ColorBase::Theme(SchemeSlot::parse(c.attr("val")?)?),
        "a:prstClr" => ColorBase::Preset(c.attr("val").filter(|v| !v.is_empty() && v.len() <= 32)?.to_string()),
        "a:sysClr" => ColorBase::System {
            name: c.attr("val").filter(|v| !v.is_empty() && v.len() <= 32)?.to_string(),
            last: c.attr("lastClr").and_then(kition_office_core::model::Rgb::parse).unwrap_or(kition_office_core::model::Rgb(0, 0, 0)),
        },
        // Linear RGB percentages, as sRGB bytes.
        "a:scrgbClr" => {
            let byte = |v: f64| {
                let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (s.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            ColorBase::Rgb(kition_office_core::model::Rgb(byte(pct("r")), byte(pct("g")), byte(pct("b"))))
        }
        "a:hslClr" => {
            let hue = c.attr("hue").and_then(int).map_or(0.0, |v| (v as f64 / 21_600_000.0).rem_euclid(1.0));
            let (r, g, b) = hsl(hue, pct("sat"), pct("lum"));
            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            ColorBase::Rgb(kition_office_core::model::Rgb(byte(r), byte(g), byte(b)))
        }
        _ => return None,
    };
    let mut out = Color { base, alpha: None, mods: Vec::new() };
    for m in c.els().take(32) {
        let name = m.local();
        let val = m.attr("val").and_then(int).map_or(0, |v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
        if name == "alpha" {
            out = out.with_alpha((f64::from(val) / 100_000.0).clamp(0.0, 1.0));
        } else if let Some(cm) = ColorMod::from_units(name, val) {
            out.mods.push(cm);
        }
    }
    Some(out)
}

fn hsl(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// Whether `e` is a fill element.
pub(crate) fn is_fill(e: &El) -> bool {
    matches!(e.name.as_str(), "a:noFill" | "a:solidFill" | "a:gradFill" | "a:pattFill" | "a:blipFill" | "a:grpFill")
}

/// The fill element `f` (`a:noFill`, `a:solidFill`, `a:gradFill`, `a:pattFill`, `a:grpFill`).
/// A picture fill is not kept (none); a gradient with one stop is that stop's colour.
pub(crate) fn fill(f: &El) -> Option<Fill> {
    Some(match f.name.as_str() {
        "a:noFill" | "a:blipFill" => Fill::None,
        "a:solidFill" => Fill::Solid(color(f)?),
        "a:grpFill" => Fill::Group,
        "a:pattFill" => {
            let fg = f.child("a:fgClr").and_then(color).unwrap_or_else(|| Color::rgb(kition_office_core::model::Rgb(0, 0, 0)));
            let bg = f.child("a:bgClr").and_then(color).unwrap_or_else(|| Color::rgb(kition_office_core::model::Rgb(0xFF, 0xFF, 0xFF)));
            let preset = f.attr("prst").filter(|p| !p.is_empty() && p.len() <= 32 && p.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("pct5");
            Fill::Pattern(PatternFill { preset: preset.to_string(), fg, bg })
        }
        "a:gradFill" => {
            let g = gradient(f)?;
            if g.stops.len() < 2 {
                return Some(g.stops.into_iter().next().map_or(Fill::None, |s| Fill::Solid(s.color)));
            }
            Fill::Gradient(g)
        }
        _ => return None,
    })
}

/// The first fill element inside `e` (a `…Pr` or an `a:ln`), read.
pub(crate) fn fill_in(e: &El) -> Option<Fill> {
    e.els().find(|c| is_fill(c)).and_then(fill)
}

/// A gradient fill (`a:gradFill`): its stops in order, its linear angle or path, focus, tile
/// rectangle, scaling and rotation.
fn gradient(g: &El) -> Option<Gradient> {
    let mut stops: Vec<GradientStop> = g
        .child("a:gsLst")?
        .els()
        .filter(|s| s.name == "a:gs")
        .take(MAX_STOPS)
        .filter_map(|s| Some(GradientStop { pos: fraction_attr(s, "pos").unwrap_or(0.0).clamp(0.0, 1.0), color: color(s)? }))
        .collect();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let rect = |e: &El| -> [f64; 4] { ["l", "t", "r", "b"].map(|n| fraction_attr(e, n).unwrap_or(0.0)) };
    let mut out = Gradient::linear(stops, 0.0);
    if let Some(lin) = g.child("a:lin") {
        out.angle = angle_attr(lin, "ang").unwrap_or(0.0);
        out.scaled = bool_attr(lin, "scaled").unwrap_or(false);
    }
    if let Some(p) = g.child("a:path") {
        out.path = Some(p.attr("path").and_then(GradientPath::parse).unwrap_or(GradientPath::Circle));
        out.focus = p.child("a:fillToRect").map_or([0.0; 4], rect);
    }
    out.tile_rect = g.child("a:tileRect").map(rect).filter(|r| *r != [0.0; 4]);
    out.rotate_with_shape = bool_attr(g, "rotWithShape").unwrap_or(true);
    Some(out)
}

/// An outline (`a:ln`): its paint, width, dash, caps, join, compound lines, ends and alignment.
pub(crate) fn line(ln: &El) -> Line {
    let mut out = Line { fill: fill_in(ln), width: emu_attr(ln, "w").map(|w| w.max(0.0)), ..Line::default() };
    if let Some(d) = ln.child("a:prstDash") {
        out.dash = d.attr("val").and_then(DashPreset::parse).map(Dash::Preset);
    } else if let Some(d) = ln.child("a:custDash") {
        let pattern: Vec<[f64; 2]> = d
            .els()
            .filter(|ds| ds.name == "a:ds")
            .take(32)
            .map(|ds| [fraction_attr(ds, "d").unwrap_or(0.0).max(0.0), fraction_attr(ds, "sp").unwrap_or(0.0).max(0.0)])
            .collect();
        out.dash = (!pattern.is_empty()).then_some(Dash::Custom(pattern));
    }
    out.cap = ln.attr("cap").and_then(|c| match c {
        "flat" => Some(LineCap::Flat),
        "rnd" => Some(LineCap::Round),
        "sq" => Some(LineCap::Square),
        _ => None,
    });
    out.compound = ln.attr("cmpd").and_then(|c| match c {
        "sng" => Some(Compound::Single),
        "dbl" => Some(Compound::Double),
        "thickThin" => Some(Compound::ThickThin),
        "thinThick" => Some(Compound::ThinThick),
        "tri" => Some(Compound::Triple),
        _ => None,
    });
    out.pen_align = ln.attr("algn").and_then(|a| match a {
        "ctr" => Some(PenAlign::Ctr),
        "in" => Some(PenAlign::In),
        _ => None,
    });
    for j in ln.els() {
        match j.name.as_str() {
            "a:round" => out.join = Some(LineJoin::Round),
            "a:bevel" => out.join = Some(LineJoin::Bevel),
            "a:miter" => {
                out.join = Some(LineJoin::Miter);
                out.miter_limit = fraction_attr(j, "lim");
            }
            "a:headEnd" => out.head = line_end(j),
            "a:tailEnd" => out.tail = line_end(j),
            _ => {}
        }
    }
    out
}

fn line_end(e: &El) -> Option<LineEnd> {
    let kind = match e.attr("type").unwrap_or("none") {
        "triangle" => LineEndKind::Triangle,
        "stealth" => LineEndKind::Stealth,
        "diamond" => LineEndKind::Diamond,
        "oval" => LineEndKind::Oval,
        "arrow" => LineEndKind::Arrow,
        _ => LineEndKind::None,
    };
    let size = |n: &str| match e.attr(n) {
        Some("sm") => LineEndSize::Sm,
        Some("lg") => LineEndSize::Lg,
        _ => LineEndSize::Med,
    };
    Some(LineEnd { kind, w: size("w"), len: size("len") })
}

fn rect_align(e: &El, name: &str) -> Option<RectAlign> {
    Some(match e.attr(name)? {
        "tl" => RectAlign::Tl,
        "t" => RectAlign::T,
        "tr" => RectAlign::Tr,
        "l" => RectAlign::L,
        "ctr" => RectAlign::Ctr,
        "r" => RectAlign::R,
        "bl" => RectAlign::Bl,
        "b" => RectAlign::B,
        "br" => RectAlign::Br,
        _ => return None,
    })
}

/// A shadow element (`a:outerShdw`, `a:innerShdw`), its colour black when it names none.
fn shadow(e: &El) -> Shadow {
    let black = Color::rgb(kition_office_core::model::Rgb(0, 0, 0));
    let mut s = Shadow::new(color(e).unwrap_or(black));
    s.blur = emu_attr(e, "blurRad").unwrap_or(0.0).max(0.0);
    s.distance = emu_attr(e, "dist").unwrap_or(0.0).max(0.0);
    s.angle = angle_attr(e, "dir").unwrap_or(0.0);
    s.sx = fraction_attr(e, "sx").unwrap_or(1.0);
    s.sy = fraction_attr(e, "sy").unwrap_or(1.0);
    s.kx = skew_attr(e, "kx").unwrap_or(0.0);
    s.ky = skew_attr(e, "ky").unwrap_or(0.0);
    // An alignment that is the one the shadow's direction gives (which writing gives back) is
    // not kept.
    s.align = rect_align(e, "algn").filter(|a| *a != kition_doc_doc::effects::default_align(&s));
    s.rotate_with_shape = bool_attr(e, "rotWithShape").unwrap_or(true);
    s
}

/// A shape's effects (`a:effectLst`, ECMA-376 Part 1 §20.1.8.26): its outer and inner shadow,
/// glow, soft edges and reflection.
pub(crate) fn effects(l: &El) -> Effects {
    let mut out = Effects { shadow: l.child("a:outerShdw").map(shadow), inner_shadow: l.child("a:innerShdw").map(shadow), ..Effects::default() };
    out.glow = l.child("a:glow").map(|e| Glow {
        color: color(e).unwrap_or_else(|| kition_doc_doc::effects::default_glow().color),
        size: emu_attr(e, "rad").unwrap_or(0.0).max(0.0),
    });
    out.soft_edge = l.child("a:softEdge").map(|e| emu_attr(e, "rad").unwrap_or(0.0).max(0.0));
    out.reflection = l.child("a:reflection").map(|e| {
        let d = Reflection::default();
        Reflection {
            blur: emu_attr(e, "blurRad").unwrap_or(d.blur),
            start_alpha: fraction_attr(e, "stA").unwrap_or(d.start_alpha),
            start_pos: fraction_attr(e, "stPos").unwrap_or(d.start_pos),
            end_alpha: fraction_attr(e, "endA").unwrap_or(d.end_alpha),
            end_pos: fraction_attr(e, "endPos").unwrap_or(d.end_pos),
            distance: emu_attr(e, "dist").unwrap_or(d.distance),
            sx: fraction_attr(e, "sx").unwrap_or(d.sx),
            sy: fraction_attr(e, "sy").unwrap_or(d.sy),
            angle: angle_attr(e, "dir").unwrap_or(d.angle),
            fade_angle: angle_attr(e, "fadeDir").unwrap_or(d.fade_angle),
            kx: skew_attr(e, "kx").unwrap_or(d.kx),
            ky: skew_attr(e, "ky").unwrap_or(d.ky),
            align: rect_align(e, "algn").unwrap_or(d.align),
            rotate_with_shape: bool_attr(e, "rotWithShape").unwrap_or(d.rotate_with_shape),
        }
    });
    out
}

/// A preset outline (`a:prstGeom`): its name and the adjust values given as `val N`, at most 16.
/// `None` for a name that is not one.
pub(crate) fn preset(g: &El) -> Option<Geom> {
    let name = g.attr("prst").filter(|n| !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric()))?;
    Some(Geom::Preset { preset: name.to_string(), adjust: adjust_list(g.child("a:avLst")) })
}

/// The `val N` guides of an `a:avLst`, by name, at most 16.
pub(crate) fn adjust_list(av: Option<&El>) -> BTreeMap<String, f64> {
    av.map(|av| {
        av.els()
            .filter(|gd| gd.name == "a:gd")
            .filter_map(|gd| {
                let name = gd.attr("name").filter(|n| !n.is_empty() && n.len() <= 16 && n.chars().all(|c| c.is_ascii_alphanumeric()))?;
                Some((name.to_string(), gd.attr("fmla")?.strip_prefix("val ")?.trim().parse::<f64>().ok().filter(|v| v.is_finite())?))
            })
            .take(16)
            .collect()
    })
    .unwrap_or_default()
}

/// A picture's corrections from its `a:blip` effects (`a:lum`, `a:grayscl`, `a:biLevel`,
/// `a:alphaModFix`).
pub(crate) fn picture_adjust(blip: &El) -> PictureAdjust {
    let share = |e: &El, a: &str, def: f64| fraction_attr(e, a).unwrap_or(def);
    let mut adjust = PictureAdjust::default();
    for e in blip.els() {
        match e.name.as_str() {
            "a:lum" => {
                adjust.brightness = share(e, "bright", 0.0).clamp(-1.0, 1.0);
                adjust.contrast = share(e, "contrast", 0.0).clamp(-1.0, 1.0);
            }
            "a:grayscl" => adjust.grayscale = true,
            "a:biLevel" => adjust.bi_level = Some(share(e, "thresh", 0.5).clamp(0.0, 1.0)),
            "a:alphaModFix" => adjust.alpha = share(e, "amt", 1.0).clamp(0.0, 1.0),
            _ => {}
        }
    }
    adjust
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(xml: &str) -> El {
        crate::xml::parse(xml.as_bytes()).unwrap()
    }

    const A: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

    #[test]
    fn colours_keep_their_theme_slot_transforms_and_opacity() {
        let c = color(&el(&format!(
            r#"<a:solidFill {A}><a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="40000"/></a:schemeClr></a:solidFill>"#
        )))
        .unwrap();
        assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"theme":"accent1","alpha":0.4,"mods":[["lumMod",0.75]]}"#);
        let c = color(&el(&format!(r#"<a:sysClr {A} val="windowText" lastClr="000000"/>"#))).unwrap();
        assert_eq!(serde_json::to_string(&c).unwrap(), r##"{"system":"windowText","last":"#000000"}"##);
    }

    #[test]
    fn a_line_reads_its_width_dash_and_ends_in_points() {
        let l = line(&el(&format!(
            r#"<a:ln {A} w="19050" cap="rnd"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill><a:prstDash val="sysDot"/><a:round/><a:tailEnd type="triangle" w="lg"/></a:ln>"#
        )));
        assert_eq!(
            serde_json::to_string(&l).unwrap(),
            r##"{"color":{"rgb":"#C00000"},"width":1.5,"dash":"sysDot","cap":"round","join":"round","tail":{"kind":"triangle","w":"lg"}}"##
        );
    }
}
