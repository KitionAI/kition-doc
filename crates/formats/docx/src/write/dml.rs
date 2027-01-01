//! The shared stored types (`kition_office_core::stored`) written as DrawingML: colours, fills,
//! lines, effects and geometry. Units change back here: points to EMU, degrees to 1/60,000
//! degree, fractions to 1/1,000 percent, each the whole number `stored::quant` gives.

use kition_doc_doc::color::{Color, ColorBase};
use kition_doc_doc::drawing::{Dash, Effects, Fill, Geom, Gradient, Line, quant};
use kition_office_core::stored::{LineEnd, LineEndKind, LineEndSize, LineJoin, RectAlign, Shadow};

use crate::units::n;
use crate::xml::W;

/// A length in points as EMU.
fn len(pt: f64) -> String {
    n(quant::length_units(pt))
}

/// A fraction as 1/100,000.
fn frac(v: f64) -> String {
    n(quant::fraction_units(v))
}

/// A direction in degrees as 1/60,000 degree within a turn.
fn dir(deg: f64) -> String {
    n(quant::angle_units(deg))
}

/// A signed angle in degrees as 1/60,000 degree.
fn skew(deg: f64) -> String {
    n(quant::angle_offset_units(deg))
}

/// A colour element: its base, its transforms in order and its opacity.
pub(crate) fn color(w: &mut W, c: &Color) {
    let (tag, attrs): (&str, Vec<(&str, String)>) = match &c.base {
        ColorBase::Rgb(rgb) => ("a:srgbClr", vec![("val", format!("{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2))]),
        ColorBase::Theme(slot) => ("a:schemeClr", vec![("val", kition_office_core::drawingml::scheme_slot_ooxml(*slot).to_string())]),
        ColorBase::Preset(name) => ("a:prstClr", vec![("val", kition_office_core::drawingml::preset_color_ooxml(name))]),
        ColorBase::System { name, last } => {
            ("a:sysClr", vec![("val", name.clone()), ("lastClr", format!("{:02X}{:02X}{:02X}", last.0, last.1, last.2))])
        }
        // DrawingML has no automatic colour: the window text it stands for.
        ColorBase::Auto => ("a:sysClr", vec![("val", "windowText".to_string()), ("lastClr", "000000".to_string())]),
        // Colours DrawingML has no element for (floating-point, grey, print and drawing-index
        // colours): the sRGB colour they show.
        ColorBase::RgbFloat(_)
        | ColorBase::Gray(_)
        | ColorBase::Cmyk(_)
        | ColorBase::Lab(_)
        | ColorBase::Spot { .. }
        | ColorBase::Index(_)
        | ColorBase::ByLayer
        | ColorBase::ByBlock => {
            let plain = Color { base: c.base.clone(), alpha: None, mods: Vec::new() };
            let rgb = kition_doc_doc::color::Palette::default().or(&plain, kition_doc_doc::Rgb::BLACK);
            ("a:srgbClr", vec![("val", rgb.hex())])
        }
    };
    let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let alpha = c.alpha.filter(|a| *a < 1.0);
    if c.mods.is_empty() && alpha.is_none() {
        w.empty(tag, &attrs);
        return;
    }
    w.open(tag, &attrs);
    for m in &c.mods {
        let name = format!("a:{}", m.name());
        match m.units() {
            Some(u) => w.empty(&name, &[("val", &u.to_string())]),
            None => w.empty(&name, &[]),
        }
    }
    if let Some(a) = alpha {
        w.empty("a:alpha", &[("val", &frac(a.clamp(0.0, 1.0)))]);
    }
    w.close(tag);
}

/// A fill element. A picture or background fill is written as no fill (Doc does not keep them).
pub(crate) fn fill(w: &mut W, f: &Fill) {
    match f {
        Fill::None | Fill::Picture(_) | Fill::Background => w.empty("a:noFill", &[]),
        Fill::Solid(c) => {
            w.open("a:solidFill", &[]);
            color(w, c);
            w.close("a:solidFill");
        }
        Fill::Gradient(g) => gradient(w, g),
        Fill::Pattern(p) => {
            w.open("a:pattFill", &[("prst", kition_office_core::drawingml::pattern_preset_ooxml(&p.preset).unwrap_or("pct5"))]);
            w.open("a:fgClr", &[]);
            color(w, &p.fg);
            w.close("a:fgClr");
            w.open("a:bgClr", &[]);
            color(w, &p.bg);
            w.close("a:bgClr");
            w.close("a:pattFill");
        }
        Fill::Group => w.empty("a:grpFill", &[]),
    }
}

fn gradient(w: &mut W, g: &Gradient) {
    w.open("a:gradFill", &[("rotWithShape", if g.rotate_with_shape { "1" } else { "0" })]);
    w.open("a:gsLst", &[]);
    for st in &g.stops {
        w.open("a:gs", &[("pos", &frac(st.pos.clamp(0.0, 1.0)))]);
        color(w, &st.color);
        w.close("a:gs");
    }
    w.close("a:gsLst");
    let rect = |w: &mut W, tag: &str, r: &[f64; 4]| {
        w.empty(tag, &[("l", &frac(r[0])), ("t", &frac(r[1])), ("r", &frac(r[2])), ("b", &frac(r[3]))]);
    };
    match g.path {
        Some(path) => {
            w.open("a:path", &[("path", path.ooxml())]);
            rect(w, "a:fillToRect", &g.focus);
            w.close("a:path");
        }
        None => w.empty("a:lin", &[("ang", &dir(g.angle)), ("scaled", if g.scaled { "1" } else { "0" })]),
    }
    if let Some(t) = &g.tile_rect {
        rect(w, "a:tileRect", t);
    }
    w.close("a:gradFill");
}

/// An outline (`a:ln`). `width_always`: a painted line writes its width even when it has none
/// (as 0), as a shape's outline always has.
pub(crate) fn line(w: &mut W, l: &Line, width_always: bool) {
    let painted = matches!(l.fill, Some(Fill::Solid(_) | Fill::Gradient(_) | Fill::Pattern(_)));
    let mut attrs: Vec<(&str, String)> = Vec::new();
    match l.width {
        Some(v) if painted || v > 0.0 => attrs.push(("w", len(v.max(0.0)))),
        None if painted && width_always => attrs.push(("w", "0".to_string())),
        _ => {}
    }
    if let Some(c) = l.cap {
        attrs.push(("cap", c.ooxml().to_string()));
    }
    if let Some(c) = l.compound {
        attrs.push(("cmpd", c.ooxml().to_string()));
    }
    if let Some(a) = l.pen_align {
        attrs.push(("algn", a.ooxml().to_string()));
    }
    let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    w.open("a:ln", &attrs);
    if let Some(f) = &l.fill {
        fill(w, f);
    }
    match &l.dash {
        Some(Dash::Preset(p)) => w.empty("a:prstDash", &[("val", p.ooxml())]),
        Some(Dash::Custom(pattern)) => {
            w.open("a:custDash", &[]);
            for [d, sp] in pattern {
                w.empty("a:ds", &[("d", &frac(*d)), ("sp", &frac(*sp))]);
            }
            w.close("a:custDash");
        }
        None => {}
    }
    match l.join {
        Some(LineJoin::Round) => w.empty("a:round", &[]),
        Some(LineJoin::Bevel) => w.empty("a:bevel", &[]),
        Some(LineJoin::Miter) => match l.miter_limit {
            Some(lim) => w.empty("a:miter", &[("lim", &frac(lim))]),
            None => w.empty("a:miter", &[]),
        },
        None => {}
    }
    for (tag, end) in [("a:headEnd", &l.head), ("a:tailEnd", &l.tail)] {
        if let Some(e) = end {
            line_end(w, tag, e);
        }
    }
    w.close("a:ln");
}

fn line_end(w: &mut W, tag: &str, e: &LineEnd) {
    let kind = match e.kind {
        LineEndKind::None => "none",
        LineEndKind::Triangle => "triangle",
        LineEndKind::Stealth => "stealth",
        LineEndKind::Diamond => "diamond",
        LineEndKind::Oval => "oval",
        LineEndKind::Arrow => "arrow",
    };
    let size = |s: LineEndSize| (s != LineEndSize::Medium).then(|| s.ooxml());
    let mut attrs = vec![("type", kind)];
    if let Some(v) = size(e.width) {
        attrs.push(("w", v));
    }
    if let Some(v) = size(e.length) {
        attrs.push(("len", v));
    }
    w.empty(tag, &attrs);
}

fn align_name(a: RectAlign) -> &'static str {
    a.ooxml()
}

fn shadow(w: &mut W, tag: &str, s: &Shadow, outer: bool) {
    let mut attrs: Vec<(&str, String)> = vec![("blurRad", len(s.blur)), ("dist", len(s.distance)), ("dir", dir(s.angle))];
    if outer {
        if s.sx != 1.0 {
            attrs.push(("sx", frac(s.sx)));
        }
        if s.sy != 1.0 {
            attrs.push(("sy", frac(s.sy)));
        }
        if s.kx != 0.0 {
            attrs.push(("kx", skew(s.kx)));
        }
        if s.ky != 0.0 {
            attrs.push(("ky", skew(s.ky)));
        }
        // Scaling is anchored at the corner the shadow falls away from, unless it names its own.
        let algn = align_name(s.align.unwrap_or_else(|| kition_doc_doc::effects::default_align(s)));
        attrs.push(("algn", algn.to_string()));
        attrs.push(("rotWithShape", if s.rotate_with_shape { "1" } else { "0" }.to_string()));
    }
    let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    w.open(tag, &attrs);
    color(w, &s.color);
    w.close(tag);
}

/// A shape's effects ([`effect_list`]) and its 3-D settings as they were read.
pub(crate) fn effects(w: &mut W, e: &Effects) {
    effect_list(w, e);
    if let Some(raw) = e.raw3d.as_deref().filter(|raw| is_three_d(raw)) {
        w.raw(raw);
    }
}

/// Whether `raw` is the XML of 3-D settings: an `a:scene3d` and an `a:sp3d`, either or both.
fn is_three_d(raw: &str) -> bool {
    use kition_office_core::xml::{Xml as _, parse};
    let Ok(doc) = parse(&format!("<r>{raw}</r>")) else { return false };
    let names: Vec<&str> = doc.root.qels().map(|e| e.qname()).collect();
    matches!(names[..], ["a:scene3d"] | ["a:sp3d"] | ["a:scene3d", "a:sp3d"])
}

/// A shape's `a:effectLst` (ECMA-376 Part 1 §20.1.8.26), children in schema order; nothing when
/// it has no effect.
fn effect_list(w: &mut W, e: &Effects) {
    let fx = kition_doc_doc::effects::sanitized(e);
    if fx.shadow.is_none() && fx.inner_shadow.is_none() && fx.glow.is_none() && fx.soft_edge.is_none() && fx.reflection.is_none() {
        return;
    }
    w.open("a:effectLst", &[]);
    if let Some(g) = &fx.glow {
        w.open("a:glow", &[("rad", &len(g.size))]);
        color(w, &g.color);
        w.close("a:glow");
    }
    if let Some(s) = &fx.inner_shadow {
        shadow(w, "a:innerShdw", s, false);
    }
    if let Some(s) = &fx.shadow {
        shadow(w, "a:outerShdw", s, true);
    }
    if let Some(r) = &fx.reflection {
        let d = kition_office_core::stored::Reflection::default();
        let mut attrs: Vec<(&str, String)> = Vec::new();
        let mut put = |name: &'static str, v: f64, dv: f64, f: fn(f64) -> String| {
            if v != dv {
                attrs.push((name, f(v)));
            }
        };
        put("blurRad", r.blur, d.blur, len);
        put("stA", r.start_alpha, d.start_alpha, frac);
        put("stPos", r.start_pos, d.start_pos, frac);
        put("endA", r.end_alpha, d.end_alpha, frac);
        put("endPos", r.end_pos, d.end_pos, frac);
        put("dist", r.distance, d.distance, len);
        put("dir", r.angle, d.angle, dir);
        put("fadeDir", r.fade_angle, d.fade_angle, dir);
        put("sx", r.sx, d.sx, frac);
        put("sy", r.sy, d.sy, frac);
        put("kx", r.kx, d.kx, skew);
        put("ky", r.ky, d.ky, skew);
        if r.align != d.align {
            attrs.push(("algn", align_name(r.align).to_string()));
        }
        if r.rotate_with_shape != d.rotate_with_shape {
            attrs.push(("rotWithShape", if r.rotate_with_shape { "1" } else { "0" }.to_string()));
        }
        w.empty_owned("a:reflection", &attrs);
    }
    if let Some(r) = fx.soft_edge {
        w.empty("a:softEdge", &[("rad", &len(r))]);
    }
    w.close("a:effectLst");
}

/// A shape's geometry: its preset with its adjust values, or its custom paths (the file's own
/// `a:custGeom` while they are what it evaluates to, for a shape `w_emu` × `h_emu`).
pub(crate) fn geometry(w: &mut W, g: &Geom, w_emu: f64, h_emu: f64) {
    match g {
        Geom::Preset { preset, adjust } => {
            let name = if !preset.is_empty() && preset.chars().all(|c| c.is_ascii_alphanumeric()) { preset.as_str() } else { "rect" };
            w.open("a:prstGeom", &[("prst", name)]);
            preset_adjust(w, adjust);
            w.close("a:prstGeom");
        }
        Geom::Custom { paths, source } => {
            match source.as_deref().and_then(|s| kition_office_core::custgeom::source_if_current(s, paths, w_emu, h_emu)) {
                Some(xml) => w.raw(xml),
                None => kition_office_core::custgeom::write_cust_geom(&mut w.s, paths),
            }
        }
    }
}

/// An `a:avLst` of `val N` guides (an empty one without any).
pub(crate) fn preset_adjust(w: &mut W, adjust: &std::collections::BTreeMap<String, f64>) {
    let guides: Vec<(&String, &f64)> =
        adjust.iter().filter(|(n, v)| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric()) && v.is_finite()).take(16).collect();
    if guides.is_empty() {
        w.empty("a:avLst", &[]);
        return;
    }
    w.open("a:avLst", &[]);
    for (name, value) in guides {
        w.empty("a:gd", &[("name", name.as_str()), ("fmla", &format!("val {}", value.round() as i64))]);
    }
    w.close("a:avLst");
}
