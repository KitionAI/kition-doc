//! The formats of a document's theme (`a:fmtScheme`, ECMA-376 Part 1, 20.1.4.1.14): the fills, outlines and
//! effects that a shape's style (`wps:style`, `dsp:style`) names by number, each drawn in the colour the
//! style gives with the number.

use kition_doc_doc::drawing::{Dash, DashPreset, Effects, Fill, Line};
use kition_office_core::stored::{Compound, LineCap};

use super::dml;
use crate::units::int;
use crate::xml::{El, Node};

/// Most formats of a kind kept: a theme has three.
const MAX_FORMATS: usize = 16;

/// How a shape is painted, by its own properties and, for what those leave out, by its style.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub fill: Fill,
    pub stroke: Line,
    pub effects: Effects,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ThemeFormats {
    fills: Vec<El>,
    lines: Vec<El>,
    effects: Vec<El>,
}

impl ThemeFormats {
    /// The formats of the theme part `theme` (`a:theme`).
    pub fn read(theme: &El) -> ThemeFormats {
        let Some(formats) = theme.child("a:themeElements").and_then(|e| e.child("a:fmtScheme")) else { return ThemeFormats::default() };
        let list = |name: &str| formats.child(name).map(|l| l.els().take(MAX_FORMATS).cloned().collect()).unwrap_or_default();
        ThemeFormats { fills: list("a:fillStyleLst"), lines: list("a:lnStyleLst"), effects: list("a:effectStyleLst") }
    }

    /// How the shape with the properties `sppr` and the style `style` is painted.
    pub fn look(&self, sppr: Option<&El>, style: Option<&El>) -> Look {
        let reference = |name: &str| style.and_then(|s| s.child(name));
        let fill_ref = reference("a:fillRef");
        let fill = match sppr.and_then(|s| s.els().find(|f| dml::is_fill(f))) {
            Some(own) => dml::fill(own).unwrap_or(Fill::None),
            None => fill_ref.map_or(Fill::None, |r| self.fill(r)),
        };
        let own = sppr.and_then(|s| s.child("a:ln")).map(dml::line).unwrap_or_default();
        let mut stroke = over(own, reference("a:lnRef").map(|r| self.line(r)).unwrap_or_default());
        stroke.fill.get_or_insert(Fill::None);
        stroke.width = stroke.width.map(|w| w.clamp(0.0, 100.0));
        let mut effects = sppr.map(dml::shape_effects).unwrap_or_default();
        if let Some(r) = reference("a:effectRef").filter(|_| sppr.is_none_or(|s| s.child("a:effectLst").is_none())) {
            effects = Effects { raw3d: effects.raw3d, ..self.effects(r, fill_ref) };
        }
        Look { fill, stroke, effects: kition_doc_doc::effects::sanitized(&effects) }
    }

    fn fill(&self, r: &El) -> Fill {
        let Some(number) = number(r) else { return Fill::None };
        let format = self.fills.get(number - 1).and_then(|f| dml::fill(&painted(f, color_of(r)?)));
        format.or_else(|| dml::color(r).map(Fill::Solid)).unwrap_or(Fill::None)
    }

    fn line(&self, r: &El) -> Line {
        let Some(number) = number(r) else { return Line { fill: Some(Fill::None), ..Line::default() } };
        // The widths of Office's own theme for a file without one: 0.5, 1 and 1.5 points.
        let width = match number {
            1 => 0.5,
            2 => 1.0,
            _ => 1.5,
        };
        let plain = Line { fill: Some(dml::color(r).map_or(Fill::None, Fill::Solid)), width: Some(width), ..Line::default() };
        let Some((format, color)) = self.lines.get(number - 1).zip(color_of(r)) else { return plain };
        let mut line = dml::line(&painted(format, color));
        // What a line is without being told is not kept.
        line.dash = line.dash.filter(|d| *d != Dash::Preset(DashPreset::Solid));
        line.cap = line.cap.filter(|c| *c != LineCap::Flat);
        line.compound = line.compound.filter(|c| *c != Compound::Single);
        line.pen_align = None;
        Line { fill: line.fill.or(plain.fill), width: line.width.or(plain.width), ..line }
    }

    /// The effects `r` names. Their colour is the one of the fill beside them: the styles that name an
    /// effect give it black, whatever the shape is filled with.
    fn effects(&self, r: &El, fill: Option<&El>) -> Effects {
        let format = number(r).and_then(|n| self.effects.get(n - 1)).and_then(|e| e.child("a:effectLst"));
        let Some((format, color)) = format.zip(fill.and_then(color_of).or_else(|| color_of(r))) else { return Effects::default() };
        dml::effects(&painted(format, color))
    }
}

/// The number of the format `r` names, from 1; `None` for none (0).
fn number(r: &El) -> Option<usize> {
    r.attr("idx").and_then(int).and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0)
}

fn color_of(r: &El) -> Option<&El> {
    r.els().find(|c| dml::is_color(c))
}

/// The line `own` with what it leaves out from `style`.
fn over(own: Line, style: Line) -> Line {
    Line {
        fill: own.fill.or(style.fill),
        width: own.width.or(style.width),
        dash: own.dash.or(style.dash),
        cap: own.cap.or(style.cap),
        miter_limit: if own.join.is_some() { own.miter_limit } else { style.miter_limit },
        join: own.join.or(style.join),
        compound: own.compound.or(style.compound),
        head: own.head.or(style.head),
        tail: own.tail.or(style.tail),
        ..own
    }
}

/// The opacity the colour element `c` gives itself, of 100,000.
fn alpha(c: &El) -> Option<i64> {
    c.els().filter(|m| m.name == "a:alpha").filter_map(|m| m.attr("val").and_then(int)).last().map(|v| v.clamp(0, 100_000))
}

/// `format` in the colour `color`, which stands for its placeholder (`phClr`): changed as the colour itself
/// says and then as the format does, and as see-through as both make it.
fn painted(format: &El, color: &El) -> El {
    let mut out = format.clone();
    if format.name == "a:schemeClr" && format.attr("val") == Some("phClr") {
        let both = alpha(color).zip(alpha(format)).map(|(a, b)| a * b / 100_000);
        out = color.clone();
        out.kids.extend(format.kids.iter().cloned());
        if let Some(both) = both {
            out.kids.retain(|kid| !matches!(kid, Node::El(m) if m.name == "a:alpha"));
            out.kids.push(Node::El(El { name: "a:alpha".into(), attrs: vec![("val".into(), both.to_string())], kids: Vec::new() }));
        }
        return out;
    }
    for kid in &mut out.kids {
        if let Node::El(e) = kid {
            *e = painted(e, color);
        }
    }
    out
}
