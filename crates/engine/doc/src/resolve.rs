//! Style resolution: document defaults → paragraph style chain → character style chain → direct
//! formatting, into concrete values for layout.

use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::props::{
    Align, AlignLast, Border, Borders, CharProps, Highlight, JustifyBy, LineSpacing, NumRef, ParaProps, Rgb, TabAlign, TabStop, Underline, VertAlign,
};
use crate::styles::{Style, StyleKind, StyleSheet};

mod font_slots;
mod to_match;

/// Concrete character formatting. Colours are the stored colours; whoever draws resolves them
/// through the document's theme (`Document::palette`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedChar {
    pub font: String,
    /// The inherited East Asian font slot, independent of the Latin font.
    pub font_ea: String,
    /// No East Asian font is named: `font_ea` is the Latin one.
    #[serde(skip)]
    pub font_ea_left_out: bool,
    pub font_hint: Option<String>,
    pub lang_ea: Option<String>,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub underline_color: Option<Color>,
    pub strike: bool,
    pub double_strike: bool,
    /// The text colour (`{"auto":true}` when none is set).
    pub color: Color,
    pub highlight: Option<Rgb>,
    pub shading: Option<Color>,
    /// Visible character border only (`nil`/`none` resolve to `None`).
    pub border: Option<Border>,
    pub vert_align: VertAlign,
    pub caps: bool,
    pub small_caps: bool,
    pub hidden: bool,
    pub spacing: f32,
    /// Percent; reported as a fraction, as stored.
    #[serde(with = "crate::stored::fraction")]
    pub scale: f32,
    pub fit_text: Option<crate::props::FitText>,
    pub east_asian_layout: Option<crate::props::EastAsianLayout>,
    pub position: f32,
    pub outline: bool,
    pub shadow: bool,
    pub emboss: bool,
    pub engrave: bool,
    pub link: Option<String>,
    pub ins: Option<u32>,
    pub del: Option<u32>,
    /// The revision of a tracked formatting change (`w:rPrChange`) of the run.
    pub fmt: Option<u32>,
    pub no_proof: bool,
    pub lang: Option<String>,
    /// Right-to-left run (`w:rtl`).
    pub rtl: bool,
    /// The whole run uses the complex-script properties (`w:cs`).
    pub cs: bool,
    /// Complex-script font, size, bold and italic (Arabic, Persian, Hebrew… text).
    pub font_cs: String,
    pub size_cs: f32,
    pub bold_cs: bool,
    pub italic_cs: bool,
    /// Letters drawn outlined (a visible `w14:textOutline`).
    #[serde(skip)]
    pub text_outline: Option<crate::props::TextOutline>,
    /// Letters with a blurred shadow, glow or reflection, drawn as ink (see
    /// [`crate::props::CharProps::text_blur`]).
    #[serde(skip)]
    pub text_blur: bool,
    /// The fill, shadow, glow and reflection the run's text effects give its letters.
    #[serde(skip)]
    pub look: Option<std::sync::Arc<crate::text_look::TextLook>>,
    /// The emphasis mark by each of its characters.
    #[serde(skip)]
    pub emphasis: Option<crate::text_look::EmphasisMark>,
    /// The size from which the run's text is kerned, points; 0: not at any size.
    #[serde(skip)]
    pub kern: f32,
}

impl ResolvedChar {
    fn from(c: &CharProps) -> ResolvedChar {
        let look = c.text_effects.as_deref().and_then(crate::text_look::TextLook::read);
        ResolvedChar {
            font: c.font.clone().unwrap_or_else(|| crate::styles::BODY_FONT.to_string()),
            font_ea: c.font_ea.clone().or_else(|| c.font.clone()).unwrap_or_else(|| crate::styles::BODY_FONT.to_string()),
            font_ea_left_out: c.font_ea.is_none(),
            font_hint: c.font_hint.clone(),
            lang_ea: c.lang_ea.clone(),
            size: c.size.unwrap_or(11.0).clamp(1.0, 1638.0),
            bold: c.bold.unwrap_or(false),
            italic: c.italic.unwrap_or(false),
            underline: c.underline.unwrap_or_default(),
            underline_color: c.underline_color.clone(),
            strike: c.strike.single.unwrap_or(false),
            double_strike: c.strike.double.unwrap_or(false),
            color: c.color.clone().unwrap_or_else(Color::auto),
            highlight: c.highlight.and_then(Highlight::rgb),
            shading: c.shading.clone(),
            border: c.border.clone().filter(Border::is_visible),
            vert_align: c.vert_align.unwrap_or_default(),
            caps: c.caps.all.unwrap_or(false),
            small_caps: c.caps.small.unwrap_or(false),
            hidden: c.hidden.unwrap_or(false),
            spacing: c.spacing.unwrap_or(0.0).clamp(-100.0, 100.0),
            scale: c.scale.unwrap_or(100.0).clamp(1.0, 600.0),
            fit_text: c.fit_text.filter(|fit| fit.width.is_finite() && fit.width > 0.0),
            east_asian_layout: c.east_asian_layout,
            position: c.position.unwrap_or(0.0).clamp(-800.0, 800.0),
            outline: c.outline.unwrap_or(false),
            shadow: c.shadow.unwrap_or(false),
            emboss: c.emboss.unwrap_or(false),
            engrave: c.engrave.unwrap_or(false),
            link: c.link.clone(),
            ins: c.ins,
            del: c.del,
            fmt: c.fmt_change.as_ref().map(|f| f.rev),
            no_proof: c.no_proof.unwrap_or(false),
            lang: c.lang.clone(),
            rtl: c.rtl.unwrap_or(false),
            cs: c.cs.unwrap_or(false),
            font_cs: c.font_cs.clone().or_else(|| c.font.clone()).unwrap_or_else(|| crate::styles::BODY_FONT.to_string()),
            size_cs: c.size_cs.or(c.size).unwrap_or(11.0).clamp(1.0, 1638.0),
            bold_cs: c.bold_cs.or(c.bold).unwrap_or(false),
            italic_cs: c.italic_cs.or(c.italic).unwrap_or(false),
            // A document that does not come from a `.docx` has the effects alone.
            text_outline: c.text_outline.or_else(|| look.as_ref()?.outline),
            text_blur: c.text_blur.unwrap_or_else(|| look.as_ref().is_some_and(|look| look.blur)),
            look,
            emphasis: c.text_effects.as_deref().and_then(crate::text_look::EmphasisMark::read),
            kern: c.kern.unwrap_or(0.0).max(0.0),
        }
    }
    /// The formatting complex-script text in this run is drawn with: the complex-script font,
    /// size, bold and italic in place of the others (Arabic, Persian and Hebrew characters,
    /// and every character of an `rtl`/`cs` run, are formatted this way).
    pub fn complex(&self) -> ResolvedChar {
        ResolvedChar { font: self.font_cs.clone(), size: self.size_cs, bold: self.bold_cs, italic: self.italic_cs, ..self.clone() }
    }
    pub fn east_asian(&self) -> ResolvedChar {
        ResolvedChar { font: self.font_ea.clone(), ..self.clone() }
    }
    /// Does a character of this run use the complex-script properties?
    pub fn uses_complex(&self, c: char) -> bool {
        self.rtl || self.cs || crate::bidi::is_complex_script(c)
    }
    /// The size of an equation in this text, or of a field's own signs: superscript and subscript text is smaller.
    pub fn draw_size(&self) -> f32 {
        if self.vert_align == VertAlign::Baseline { self.size } else { self.size * 0.65 }
    }
}

/// Concrete paragraph formatting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPara {
    pub style: String,
    pub align: Align,
    /// A justified paragraph's last line; `None`: the start edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align_last: Option<AlignLast>,
    #[serde(default)]
    pub justify_by: JustifyBy,
    pub indent_left: f32,
    pub indent_right: f32,
    #[serde(rename = "indentFirstLine")]
    pub indent_first: f32,
    pub space_before: f32,
    pub space_after: f32,
    /// Hundredths of a line; reported as lines, as stored.
    #[serde(default, with = "crate::stored::lines_opt", skip_serializing_if = "Option::is_none")]
    pub space_before_lines: Option<u32>,
    #[serde(default, with = "crate::stored::lines_opt", skip_serializing_if = "Option::is_none")]
    pub space_after_lines: Option<u32>,
    pub space_before_auto: bool,
    pub space_after_auto: bool,
    pub line_spacing: LineSpacing,
    pub snap_to_grid: bool,
    pub contextual_spacing: bool,
    /// Read under the stored names of the paragraph's members (`keepWithNext`, ...).
    #[serde(rename = "keepWithNext")]
    pub keep_next: bool,
    #[serde(rename = "keepLinesTogether")]
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    #[serde(with = "crate::stored::outline_level")]
    pub outline_level: Option<u8>,
    pub numbering: Option<NumRef>,
    pub tabs: Vec<TabStop>,
    pub shading: Option<Color>,
    pub borders: Option<Borders>,
    #[serde(rename = "rightToLeft")]
    pub bidi: bool,
    pub drop_cap: u8,
    /// The drop cap's distance from the text beside it, points (`None`: a third of its text's size).
    pub drop_cap_space: Option<f32>,
    /// The exact height of the drop cap's line and the space above it, points (`None`: as high as
    /// its lines).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_space_before: Option<f32>,
    /// How far from the text's edge the drop cap stands (`None`: where the first line starts).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_indent: Option<f32>,
    /// The drop cap stands in the margin beside the text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drop_cap_in_margin: bool,
    #[serde(rename = "hyphenate", with = "crate::stored::not")]
    pub suppress_hyphens: bool,
    /// Asian typography (see `ParaProps`): East Asian line-breaking rules.
    #[serde(rename = "eastAsianLineBreak")]
    pub kinsoku: bool,
    /// Latin words wrap whole (`false`: they may break at any character); read as
    /// `latinLineBreak`, its opposite.
    #[serde(rename = "latinLineBreak", with = "crate::stored::not")]
    pub word_wrap: bool,
    #[serde(rename = "hangingPunctuation")]
    pub overflow_punct: bool,
    #[serde(rename = "compressLineStartPunctuation")]
    pub top_line_punct: bool,
    #[serde(rename = "spaceEastAsianLatin")]
    pub auto_space_de: bool,
    #[serde(rename = "spaceEastAsianDigits")]
    pub auto_space_dn: bool,
    /// The paragraph's lines are whole cells of the section's character grid (`rightIndentToGrid`);
    /// not reported.
    #[serde(skip, default = "on")]
    pub adjust_right_ind: bool,
    /// How the text and pictures of different heights on a line line up; not reported.
    #[serde(skip)]
    pub text_alignment: TextAlignment,
}

/// What the text and pictures of different heights on a line line up by
/// ([`ParaProps::text_alignment`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlignment {
    #[default]
    Baseline,
    Top,
    Center,
    Bottom,
}

impl TextAlignment {
    fn named(name: Option<&str>) -> TextAlignment {
        match name {
            Some("top") => TextAlignment::Top,
            Some("center") => TextAlignment::Center,
            Some("bottom") => TextAlignment::Bottom,
            _ => TextAlignment::Baseline,
        }
    }
}

fn on() -> bool {
    true
}

const MAX_INDENT: f32 = 1584.0; // 22"

impl ResolvedPara {
    /// Visual (left, right) indents. Indents, like alignment, are logical: `indent_left` is the
    /// start (leading) edge, which is the right edge of a right-to-left paragraph (ISO 29500
    /// `w:ind/@w:start`, read from `w:left` too).
    pub fn visual_indents(&self) -> (f32, f32) {
        if self.bidi { (self.indent_right, self.indent_left) } else { (self.indent_left, self.indent_right) }
    }
}

impl ResolvedPara {
    fn from(p: &ParaProps, style: &str) -> ResolvedPara {
        let clampi = |v: Option<f32>| v.unwrap_or(0.0).clamp(-MAX_INDENT, MAX_INDENT);
        let mut tabs: Vec<TabStop> =
            p.tabs.clone().unwrap_or_default().into_iter().filter(|t| t.align != TabAlign::Clear && t.pos.is_finite()).collect();
        tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        ResolvedPara {
            style: style.to_string(),
            align: p.align.unwrap_or_default(),
            align_last: p.align_last,
            justify_by: p.justify_by.unwrap_or_default(),
            indent_left: clampi(p.indent_left),
            indent_right: clampi(p.indent_right),
            indent_first: clampi(p.indent_first),
            space_before: p.space_before.unwrap_or(0.0).clamp(0.0, 1584.0),
            space_after: p.space_after.unwrap_or(0.0).clamp(0.0, 1584.0),
            space_before_lines: p.space_before_lines,
            space_after_lines: p.space_after_lines,
            space_before_auto: p.space_before_auto.unwrap_or(false),
            space_after_auto: p.space_after_auto.unwrap_or(false),
            line_spacing: match p.line_spacing.unwrap_or_default() {
                LineSpacing::Multiple(m) => LineSpacing::Multiple(if m.is_finite() { m.clamp(0.06, 132.0) } else { 1.0 }),
                LineSpacing::AtLeast(v) => LineSpacing::AtLeast(if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 }),
                LineSpacing::Exactly(v) => LineSpacing::Exactly(if v.is_finite() { v.clamp(0.7, 1584.0) } else { 12.0 }),
            },
            contextual_spacing: p.contextual_spacing.unwrap_or(false),
            snap_to_grid: p.snap_to_grid.unwrap_or(true),
            keep_next: p.keep_next.unwrap_or(false),
            keep_lines: p.keep_lines.unwrap_or(false),
            page_break_before: p.page_break_before.unwrap_or(false),
            widow_control: p.widow_control.unwrap_or(true),
            outline_level: p.outline_level.filter(|l| *l < 9),
            numbering: p.numbering.filter(|n| n.num != 0),
            tabs,
            shading: p.shading.clone(),
            borders: p.borders.clone().filter(Borders::any_visible),
            bidi: p.bidi.unwrap_or(false),
            drop_cap: p.drop_cap.unwrap_or(0).min(10),
            drop_cap_space: p.drop_cap_space.filter(|s| s.is_finite()).map(|s| s.clamp(0.0, 1584.0)),
            drop_cap_height: p.drop_cap_height.filter(|h| h.is_finite() && *h > 0.0).map(|h| h.min(1584.0)),
            drop_cap_space_before: p.drop_cap_space_before.filter(|s| s.is_finite()).map(|s| s.clamp(0.0, 1584.0)),
            drop_cap_indent: p.drop_cap_indent.filter(|s| s.is_finite()).map(|s| s.clamp(-1584.0, 1584.0)),
            drop_cap_in_margin: p.drop_cap_in_margin.unwrap_or(false),
            suppress_hyphens: p.suppress_hyphens.unwrap_or(false),
            kinsoku: p.kinsoku.unwrap_or(true),
            word_wrap: p.word_wrap.unwrap_or(true),
            overflow_punct: p.overflow_punct.unwrap_or(true),
            top_line_punct: p.top_line_punct.unwrap_or(false),
            auto_space_de: p.auto_space_de.unwrap_or(true),
            auto_space_dn: p.auto_space_dn.unwrap_or(true),
            adjust_right_ind: p.adjust_right_ind.unwrap_or(true),
            text_alignment: TextAlignment::named(p.text_alignment.as_deref()),
        }
    }
}

/// The formatting of `styles`, from the one the others are based on, applied over `pp` / `cp`.
fn overlay_styles(styles: &[&Style], mut pp: ParaProps, mut cp: CharProps) -> (ParaProps, CharProps) {
    for s in styles {
        if s.kind == StyleKind::Paragraph {
            overlay_with_tabs(&mut pp, &s.para);
            cp.overlay(&s.chr);
        }
    }
    pp.style = None;
    (pp, cp)
}

/// Overlays `patch`, whose tab stops are added to those there (with Clear removing one of them).
pub fn overlay_with_tabs(pp: &mut ParaProps, patch: &ParaProps) {
    let mut patch = patch.clone();
    if let (Some(base), Some(add)) = (pp.tabs.clone(), patch.tabs.clone()) {
        let mut merged: Vec<TabStop> = base.into_iter().filter(|t| !add.iter().any(|a| (a.pos - t.pos).abs() < 0.5)).collect();
        merged.extend(add);
        patch.tabs = Some(merged);
    }
    pp.overlay(&patch);
}

impl StyleSheet {
    /// Paragraph properties after defaults and the style chain (without direct formatting).
    pub fn para_style_props(&self, style: &str) -> (ParaProps, CharProps) {
        self.para_style_props_over(style, self.default_para.clone(), self.default_chr.clone())
    }

    /// The paragraph style chain of `style` applied over `pp` / `cp`.
    fn para_style_props_over(&self, style: &str, pp: ParaProps, cp: CharProps) -> (ParaProps, CharProps) {
        overlay_styles(&self.chain(style), pp, cp)
    }

    /// The formatting a style based on `base` needs to look as text with the direct formatting
    /// `para` and `chr` does in a paragraph of its style (`para.style`, else Normal): what that
    /// style and those it is based on set, then the direct formatting. What `base` has already is
    /// left out when the paragraph's style is `base` or based on it. Else what Normal sets is:
    /// there `base` gives what the others do not set.
    pub fn formatting_over(&self, base: &str, para: &ParaProps, chr: &CharProps) -> (ParaProps, CharProps) {
        let mut own = self.chain(para.style.as_deref().unwrap_or("Normal"));
        let extends = own.iter().position(|style| style.id == base);
        match extends {
            Some(at) => drop(own.drain(..=at)),
            None => own.retain(|style| style.id != "Normal"),
        }
        let (mut pp, mut cp) = overlay_styles(&own, ParaProps::default(), CharProps::default());
        overlay_with_tabs(&mut pp, para);
        cp.overlay(chr);
        if extends.is_none() {
            // Space in lines, and automatic space, win over points a style based on them sets.
            let (given, _) = self.para_style_props(base);
            if pp.space_before.is_some() {
                pp.space_before_lines = pp.space_before_lines.or(given.space_before_lines.map(|_| 0));
                pp.space_before_auto = pp.space_before_auto.or(given.space_before_auto.map(|_| false));
            }
            if pp.space_after.is_some() {
                pp.space_after_lines = pp.space_after_lines.or(given.space_after_lines.map(|_| 0));
                pp.space_after_auto = pp.space_after_auto.or(given.space_after_auto.map(|_| false));
            }
        }
        (pp, cp)
    }

    /// Resolve a paragraph's properties.
    pub fn resolve_para(&self, p: &ParaProps) -> ResolvedPara {
        self.resolve_para_in(p, None)
    }

    /// Resolve a paragraph's properties; `table` is the paragraph formatting of the table style of
    /// the table the paragraph is in. The order is that of ECMA-376 §17.7.2: document defaults, the
    /// table style, the paragraph style chain, direct formatting. So the table style replaces
    /// document defaults (Table Grid's single spacing beats the defaults' 8 pt after), but any
    /// property the paragraph style chain sets, Normal included, beats the table style.
    pub fn resolve_para_in(&self, p: &ParaProps, table: Option<&ParaProps>) -> ResolvedPara {
        ResolvedPara::from(&self.effective_para(p, table), p.style.as_deref().unwrap_or("Normal"))
    }

    /// The paragraph formatting in effect, in the members a paragraph sets: as
    /// [`Self::resolve_para_in`], but what nothing sets is left out.
    pub fn effective_para(&self, p: &ParaProps, table: Option<&ParaProps>) -> ParaProps {
        let style = p.style.clone().unwrap_or_else(|| "Normal".into());
        let mut defaults = self.default_para.clone();
        if let Some(t) = table {
            defaults.overlay(&ParaProps { style: None, ..t.clone() });
        }
        let (mut base, _) = self.para_style_props_over(&style, defaults, CharProps::default());
        overlay_with_tabs(&mut base, p);
        base
    }

    /// Resolve character formatting for a run in a paragraph of style `para_style`.
    pub fn resolve_char(&self, para_style: Option<&str>, c: &CharProps) -> ResolvedChar {
        self.resolve_char_in(para_style, None, c)
    }

    /// Resolve character formatting for a run in a paragraph of style `para_style`; `table` is the
    /// run formatting of the table style (with the cell's conditional formatting) of the table the
    /// paragraph is in. Order: document defaults, the table style, the paragraph style chain, the
    /// character style chain, direct formatting (ECMA-376 §17.7.2).
    pub fn resolve_char_in(&self, para_style: Option<&str>, table: Option<&CharProps>, c: &CharProps) -> ResolvedChar {
        ResolvedChar::from(&self.effective_char(para_style, table, c))
    }

    /// The character formatting in effect, in the members a run sets: as [`Self::resolve_char_in`],
    /// but what nothing sets is left out.
    pub fn effective_char(&self, para_style: Option<&str>, table: Option<&CharProps>, c: &CharProps) -> CharProps {
        let mut defaults = self.default_chr.clone();
        if let Some(t) = table {
            defaults.overlay(&CharProps { style: None, ..t.clone() });
        }
        let (_, mut cp) = self.para_style_props_over(para_style.unwrap_or("Normal"), ParaProps::default(), defaults);
        if let Some(cs) = c.style.as_deref() {
            for s in self.chain(cs) {
                if s.kind == StyleKind::Character || s.kind == StyleKind::Paragraph {
                    cp.overlay(&s.chr);
                }
            }
        }
        let mut direct = c.clone();
        direct.style = None;
        cp.overlay(&direct);
        cp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_resolves() {
        let s = StyleSheet::builtin();
        let p = s.resolve_para(&ParaProps { style: Some("Heading1".into()), ..Default::default() });
        assert!(p.keep_next);
        assert_eq!(p.outline_level, Some(0));
        assert_eq!(p.space_after, 4.0);
        let c = s.resolve_char(Some("Heading1"), &CharProps::default());
        assert_eq!(c.size, 20.0);
        assert_eq!(c.font, crate::styles::HEADING_FONT);
        let c2 = s.resolve_char(Some("Heading1"), &CharProps { size: Some(30.0), ..Default::default() });
        assert_eq!(c2.size, 30.0);
    }

    #[test]
    fn char_style_then_direct() {
        let s = StyleSheet::builtin();
        let c = s.resolve_char(None, &CharProps { style: Some("Strong".into()), italic: Some(true), ..Default::default() });
        assert!(c.bold && c.italic);
        assert_eq!(c.size, 12.0);
        let unknown = s.resolve_char(Some("NoSuchStyle"), &CharProps::default());
        assert_eq!(unknown.size, 12.0);
    }

    #[test]
    fn the_look_of_letters_comes_from_their_kept_effects() {
        // As a document is opened that does not come from a `.docx`: the effects alone are stored.
        let effects = r#"<w14:textOutline w14:w="12700"><w14:solidFill><w14:srgbClr w14:val="FF0000"/></w14:solidFill></w14:textOutline><w14:textFill><w14:noFill/></w14:textFill>"#;
        let s = StyleSheet::builtin();
        let mut c = CharProps { text_effects: Some(effects.into()), ..Default::default() };
        let outline = s.resolve_char(None, &c).text_outline.expect("an outline");
        assert_eq!((outline.width, outline.fill), (1.0, Some(None)));
        // Letters given a colour are filled with it; the outline stays.
        c.overlay(&CharProps { color: Some(crate::Rgb(0, 128, 0).into()), ..Default::default() });
        let r = s.resolve_char(None, &c);
        assert_eq!(r.text_outline.map(|o| (o.width, o.fill)), Some((1.0, None)));
        assert_eq!(r.look.and_then(|look| look.fill.clone()), None);
    }

    #[test]
    fn hostile_values_clamped() {
        let s = StyleSheet::builtin();
        let p = s.resolve_para(&ParaProps {
            indent_left: Some(f32::INFINITY),
            line_spacing: Some(LineSpacing::Multiple(f32::NAN)),
            ..Default::default()
        });
        assert_eq!(p.indent_left, MAX_INDENT);
        assert_eq!(p.line_spacing, LineSpacing::Multiple(1.0));
        let c = s.resolve_char(None, &CharProps { size: Some(-4.0), ..Default::default() });
        assert_eq!(c.size, 1.0);
    }

    /// ECMA-376 §17.7.2 for text in a table: document defaults, then the table style, then the
    /// paragraph style chain (Normal included), then direct formatting.
    #[test]
    fn table_style_sits_between_defaults_and_paragraph_style() {
        let mut s = StyleSheet::builtin();
        s.styles.push(crate::styles::Style {
            id: "Spaced".into(),
            based_on: Some("Normal".into()),
            para: ParaProps { space_after: Some(12.0), ..Default::default() },
            chr: CharProps { color: Some(Rgb(0, 0, 0xFF).into()), ..Default::default() },
            ..Default::default()
        });
        let table_p = ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..Default::default() };
        let red = Color::from(Rgb(0xC0, 0, 0));
        let table_c = CharProps { bold: Some(true), color: Some(red.clone()), size: Some(9.0), ..Default::default() };
        // Document defaults alone (outside a table).
        let out = s.resolve_para(&ParaProps::default());
        assert_eq!((out.space_after, out.line_spacing), (8.0, LineSpacing::Multiple(1.15)));
        // The table style replaces the defaults.
        let p = s.resolve_para_in(&ParaProps::default(), Some(&table_p));
        assert_eq!((p.space_after, p.line_spacing), (0.0, LineSpacing::Multiple(1.0)));
        let c = s.resolve_char_in(None, Some(&table_c), &CharProps::default());
        assert!(c.bold);
        assert_eq!((c.color, c.size), (red, 9.0));
        // A paragraph style beats it, for what the style sets only.
        let spaced = ParaProps { style: Some("Spaced".into()), ..Default::default() };
        let p = s.resolve_para_in(&spaced, Some(&table_p));
        assert_eq!((p.space_after, p.line_spacing), (12.0, LineSpacing::Multiple(1.0)));
        let c = s.resolve_char_in(Some("Spaced"), Some(&table_c), &CharProps::default());
        assert!(c.bold);
        assert_eq!((c.color, c.size), (Color::from(Rgb(0, 0, 0xFF)), 9.0));
        // A character style and direct formatting beat both.
        let c =
            s.resolve_char_in(Some("Spaced"), Some(&table_c), &CharProps { style: Some("Emphasis".into()), bold: Some(false), ..Default::default() });
        assert!(!c.bold && c.italic);
        let p = s.resolve_para_in(&ParaProps { space_after: Some(3.0), ..spaced }, Some(&table_p));
        assert_eq!(p.space_after, 3.0);
        // Normal setting a property itself beats the table style too (such rows are drawn tall).
        if let Some(n) = s.get_mut("Normal") {
            n.para.space_after = Some(10.0);
            n.chr.size = Some(11.0);
        }
        assert_eq!(s.resolve_para_in(&ParaProps::default(), Some(&table_p)).space_after, 10.0);
        assert_eq!(s.resolve_char_in(None, Some(&table_c), &CharProps::default()).size, 11.0);
    }

    #[test]
    fn header_tabs_inherit() {
        let s = StyleSheet::builtin();
        let p = s.resolve_para(&ParaProps {
            style: Some("Header".into()),
            tabs: Some(vec![TabStop { pos: 100.0, align: TabAlign::Left, leader: Default::default() }]),
            ..Default::default()
        });
        assert_eq!(p.tabs.len(), 3);
        assert_eq!(p.tabs[0].pos, 100.0);
    }
}
