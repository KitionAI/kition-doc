//! Design tab: themes, style sets, colours, fonts, paragraph spacing, watermark, page colour, borders.

use kition_doc_doc::color::{Color, ColorBase};
use kition_doc_doc::props::{Border, BorderStyle, Borders, CharProps, LineSpacing, Rgb};
use kition_doc_doc::section::BordersFrom;
use kition_doc_doc::{Document, Watermark, styles};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Our own themes: (name, heading font, body font, accent colours).
pub const THEMES: &[(&str, &str, &str, [Rgb; 6])] = &[
    (
        "Classic",
        styles::HEADING_FONT,
        styles::BODY_FONT,
        [Rgb(0x15, 0x60, 0x82), Rgb(0xE9, 0x71, 0x32), Rgb(0x19, 0x6B, 0x24), Rgb(0x0F, 0x9E, 0xD5), Rgb(0xA0, 0x2B, 0x93), Rgb(0x4E, 0xA7, 0x2E)],
    ),
    (
        "Studio",
        "Georgia",
        "Georgia",
        [Rgb(0x8C, 0x2F, 0x39), Rgb(0xC9, 0x8B, 0x2E), Rgb(0x3E, 0x5C, 0x76), Rgb(0x6B, 0x8F, 0x71), Rgb(0x9A, 0x6F, 0xB0), Rgb(0x4A, 0x4A, 0x4A)],
    ),
    (
        "Gallery",
        "Helvetica Neue",
        "Helvetica Neue",
        [Rgb(0x22, 0x22, 0x22), Rgb(0xE6, 0x39, 0x46), Rgb(0x45, 0x7B, 0x9D), Rgb(0x1D, 0x35, 0x57), Rgb(0xA8, 0xDA, 0xDC), Rgb(0xF4, 0xA2, 0x61)],
    ),
    (
        "Atelier",
        "Palatino",
        "Palatino",
        [Rgb(0x6D, 0x59, 0x7A), Rgb(0xB5, 0x65, 0x76), Rgb(0xE5, 0x6B, 0x6F), Rgb(0xEA, 0xAC, 0x8B), Rgb(0x35, 0x50, 0x70), Rgb(0x8E, 0x9A, 0xAF)],
    ),
    (
        "Darkroom",
        "Futura",
        "Avenir Next",
        [Rgb(0x26, 0x46, 0x53), Rgb(0x2A, 0x9D, 0x8F), Rgb(0xE9, 0xC4, 0x6A), Rgb(0xF4, 0xA2, 0x61), Rgb(0xE7, 0x6F, 0x51), Rgb(0x5E, 0x54, 0x8E)],
    ),
    (
        "Sketchbook",
        "Gill Sans",
        "Gill Sans",
        [Rgb(0x58, 0x81, 0x57), Rgb(0x3A, 0x5A, 0x40), Rgb(0xA3, 0xB1, 0x8A), Rgb(0xDA, 0xD7, 0xCD), Rgb(0x34, 0x4E, 0x41), Rgb(0xBC, 0x6C, 0x25)],
    ),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("theme.set", "Themes", "Design › Document Formatting", theme).params(r#"{"name": string}"#),
        CommandSpec::new("theme.fonts", "Fonts", "Design › Document Formatting", |s, v| {
            let heading = p::req_str(v, "heading")?.to_string();
            let body = p::str(v, "body").unwrap_or(&heading).to_string();
            set_fonts(s, &heading, &body);
            sel_result(s)
        })
        .params(r#"{"heading": string, "body"?: string}"#),
        CommandSpec::new("theme.colors", "Colors", "Design › Document Formatting", |s, v| {
            let name = p::req_str(v, "name")?;
            let t = THEMES.iter().find(|t| t.0.eq_ignore_ascii_case(name)).ok_or_else(|| CmdError::Params(format!("theme.colors: `name` is one of {}; got `{name}`", THEMES.iter().map(|t| t.0).collect::<Vec<_>>().join(", "))))?;
            set_accent(s, t.3[0]);
            sel_result(s)
        }),
        CommandSpec::new("theme.styleSet", "Style Set", "Design › Document Formatting", style_set)
            .params(r#"{"name": "default|basic|lines|shaded|casual|centered|minimalist|title"}"#),
        CommandSpec::new("theme.paragraphSpacing", "Paragraph Spacing", "Design › Document Formatting", para_spacing)
            .params(r#"{"value": "default|none|compact|tight|open|relaxed|double"}"#),
        CommandSpec::new("page.watermark", "Watermark", "Design › Page Background", watermark)
            .params(r##"{"text"?: string, "remove"?: bool, "diagonal"?: bool, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}}"##),
        CommandSpec::new("page.color", "Page Color", "Design › Page Background", |s, v| {
            s.doc.settings.page_color = p::fill(v, "color")?;
            sel_result(s)
        })
        .params(r##"{"color": {"rgb": "#RRGGBB"} | {"theme": "accent1"} | null}"##),
        CommandSpec::new("page.borders", "Page Borders", "Design › Page Background", page_borders).params(
            r##"{"kind"?: "box|none", "width"?: pt, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}, "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wavy|wavyDouble|thinThick|thickThin|thinThickThin|thinThickMediumGap|thickThinMediumGap|thinThickThinMediumGap|thinThickLargeGap|thickThinLargeGap|thinThickThinLargeGap|emboss|engrave", "sides"?: {"top"|"left"|"bottom"|"right": {"style"?, "width"?: pt, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}} | null} (exactly these sides, instead of `kind`), "applyTo"?: "section|document"}"##,
        ),
        CommandSpec::new("theme.setDefault", "Set as Default", "Design › Document Formatting", |s, _| {
            s.status = "These settings will be used for new documents.".into();
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("theme.list", "Theme List", "Design › Document Formatting", |_, _| {
            Ok(json!(THEMES.iter().map(|t| t.0).collect::<Vec<_>>()))
        })
        .pure(),
    ]
}

/// Whether `c`'s Latin font is a theme font reference that holds (re-resolved by
/// `Document::retheme`, so left alone here).
fn font_is_themed(c: &CharProps) -> bool {
    c.font_theme.as_deref().is_some_and(|t| t.font == c.font && t.latin.is_some())
}

fn set_fonts(s: &mut Session, heading: &str, body: &str) {
    s.doc.theme.fonts.major.latin = heading.into();
    s.doc.theme.fonts.minor.latin = body.into();
    // Theme font references follow the theme first; the rest is mapped by name below.
    s.doc.retheme();
    if !font_is_themed(&s.doc.styles.default_chr) {
        s.doc.styles.default_chr.font = Some(body.into());
    }
    for st in &mut s.doc.styles.styles {
        if font_is_themed(&st.chr) {
            continue;
        }
        if let Some(f) = &st.chr.font
            && (f == styles::HEADING_FONT || st.id.starts_with("Heading") || st.id == "Title")
        {
            st.chr.font = Some(heading.into());
        } else if st.chr.font.is_some() && st.chr.font.as_deref() != Some(heading) {
            st.chr.font = Some(body.into());
        }
    }
}

fn set_accent(s: &mut Session, accent: Rgb) {
    s.doc.set_theme_color(4, accent);
    for st in &mut s.doc.styles.styles {
        if st.id.starts_with("Heading") && st.id.len() == 8 && st.id.as_bytes().get(7).is_some_and(|d| *d <= b'5')
            || st.id == "IntenseQuote"
            || st.id == "IntenseEmphasis"
            || st.id == "IntenseReference"
        {
            // A theme colour follows the theme by itself.
            let themed = |c: &Option<Color>| c.as_ref().is_some_and(|c| matches!(c.base, ColorBase::Theme(_)));
            if !themed(&st.chr.color) {
                st.chr.color = Some(accent.into());
                st.chr.color_kept = None;
            }
            if let Some(b) = st.para.borders.as_mut() {
                for e in [&mut b.top, &mut b.bottom].into_iter().flatten() {
                    if !themed(&e.color) {
                        e.color = Some(accent.into());
                        e.color_kept = None;
                    }
                }
            }
        }
    }
}

fn theme(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    let t = THEMES.iter().find(|t| t.0.eq_ignore_ascii_case(name)).ok_or_else(|| {
        CmdError::Params(format!("theme: `name` is one of {}; got `{name}`", THEMES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")))
    })?;
    s.doc.theme.name = t.0.into();
    for (i, c) in t.3.iter().enumerate() {
        s.doc.set_theme_color(4 + i, *c);
    }
    set_fonts(s, t.1, t.2);
    set_accent(s, t.3[0]);
    sel_result(s)
}

fn style_set(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    let accent = s.doc.theme_colors().get(4).copied().unwrap_or(styles::HEADING_BLUE);
    let mut fresh = kition_doc_doc::StyleSheet::builtin();
    let line = Border { style: BorderStyle::Single, width: 0.75, color: Some(accent.into()), space: 1.0, color_kept: None };
    for st in &mut fresh.styles {
        let heading = st.id.starts_with("Heading") || st.id == "Title";
        match name {
            "basic" if heading => {
                st.chr.color = Some(Rgb(0x26, 0x26, 0x26).into());
                st.chr.bold = Some(true);
            }
            "lines" if st.id == "Heading1" || st.id == "Title" => {
                st.para.borders = Some(Borders { bottom: Some(line.clone()), ..Default::default() })
            }
            "shaded" if st.id == "Heading1" => {
                st.para.shading = Some(accent.into());
                st.chr.color = Some(Rgb::WHITE.into());
            }
            "casual" if heading => st.chr.italic = Some(true),
            "centered" if heading => st.para.align = Some(kition_doc_doc::Align::Center),
            "minimalist" if heading => {
                st.chr.caps.all = Some(true);
                st.chr.spacing = Some(1.0);
                st.chr.color = Some(Rgb(0x40, 0x40, 0x40).into());
            }
            "title" if st.id == "Title" => st.chr.size = Some(36.0),
            _ => {}
        }
    }
    // Keep custom styles and fonts.
    let customs: Vec<_> = s.doc.styles.styles.iter().filter(|x| !x.builtin).cloned().collect();
    fresh.styles.extend(customs);
    fresh.default_chr.font = s.doc.styles.default_chr.font.clone();
    s.doc.styles = fresh;
    let (h, b) = (s.doc.major_font().to_owned(), s.doc.minor_font().to_owned());
    set_fonts(s, &h, &b);
    set_accent(s, accent);
    sel_result(s)
}

/// The spacings Paragraph Spacing offers: the points before and after a paragraph, and the lines.
const SPACINGS: [(&str, f32, f32, f32); 7] = [
    ("default", 0.0, 8.0, 1.15),
    ("none", 0.0, 0.0, 1.0),
    ("compact", 0.0, 4.0, 1.0),
    ("tight", 0.0, 6.0, 1.15),
    ("open", 0.0, 10.0, 1.15),
    ("relaxed", 0.0, 6.0, 1.5),
    ("double", 0.0, 8.0, 2.0),
];

fn para_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let value = p::req_str(v, "value")?;
    let (_, before, after, line) = SPACINGS.iter().find(|(name, ..)| *name == value).copied().unwrap_or(SPACINGS[0]);
    let all = &mut s.doc.styles.default_para;
    (all.space_before, all.space_before_lines, all.space_before_auto) = (Some(before), None, None);
    (all.space_after, all.space_after_lines, all.space_after_auto) = (Some(after), None, None);
    all.line_spacing = Some(LineSpacing::Multiple(line));
    sel_result(s)
}

/// The theme the document has, when it is one of [`THEMES`].
pub fn theme_now(doc: &Document) -> Option<&'static str> {
    THEMES.iter().map(|theme| theme.0).find(|name| *name == doc.theme.name)
}

/// The colours of [`THEMES`] the document has (Colors sets the first accent).
pub fn colors_now(doc: &Document) -> Option<&'static str> {
    let accent = doc.theme_colors().get(4).copied();
    THEMES.iter().find(|theme| theme.3.first().copied() == accent).map(|theme| theme.0)
}

/// The spacing of [`SPACINGS`] the document's paragraphs have.
pub fn spacing_now(doc: &Document) -> Option<&'static str> {
    let all = &doc.styles.default_para;
    let plain =
        all.space_before_lines.is_none() && all.space_before_auto.is_none() && all.space_after_lines.is_none() && all.space_after_auto.is_none();
    let is = |(_, before, after, line): &&(&str, f32, f32, f32)| {
        all.space_before.unwrap_or(0.0) == *before && all.space_after == Some(*after) && all.line_spacing == Some(LineSpacing::Multiple(*line))
    };
    SPACINGS.iter().find(is).filter(|_| plain).map(|(name, ..)| *name)
}

fn watermark(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "remove").unwrap_or(false) {
        s.doc.settings.watermark = None;
        return sel_result(s);
    }
    let mut wm = s.doc.settings.watermark.clone().unwrap_or_default();
    if let Some(t) = p::str(v, "text") {
        wm.text = t.chars().take(200).collect();
    }
    if let Some(d) = p::bool(v, "diagonal") {
        wm.diagonal = d;
    }
    if let Some(c) = p::fill(v, "color")? {
        wm.color = c;
    }
    s.doc.settings.watermark = Some(Watermark { ..wm });
    sel_result(s)
}

/// Page borders of the caret's section (or every section with `applyTo: "document"`).
fn page_borders(s: &mut Session, v: &Value) -> CmdResult {
    let borders = match v.get("sides") {
        Some(sides) => Some(super::para::border_sides(sides, 24.0, 24.0)?).filter(Borders::any_visible),
        None => {
            let kind = p::str(v, "kind").unwrap_or("box");
            let width = p::f32(v, "width").unwrap_or(1.0).clamp(0.25, 6.0);
            let color = p::fill(v, "color")?;
            let style = super::para::border_style(v)?;
            (kind != "none").then(|| Borders::box_(Border { style, width, color, space: 24.0, color_kept: None }))
        }
    };
    let blocks: Vec<usize> = match p::str(v, "applyTo") {
        Some("document") => s.doc.sections().iter().map(|(end, _)| *end).collect(),
        Some("section") | None => vec![super::page::section_block(s)?],
        Some(x) => return Err(CmdError::Params(format!("page.borders: `applyTo` is one of section, document; got `{x}`"))),
    };
    for block in blocks {
        let section = s.doc.section_mut(block);
        section.page_borders.clone_from(&borders);
        section.page_borders_relative_to = BordersFrom::Page;
    }
    sel_result(s)
}
