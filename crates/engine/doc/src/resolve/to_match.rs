//! What a paragraph style sets to show text as a given paragraph does (Update Style to Match).

use super::{StyleSheet, overlay_with_tabs};
use crate::color::Color;
use crate::props::{Align, Border, Borders, Caps, CharProps, Highlight, LineSpacing, ParaProps, Strike, TabAlign, TabStop, Underline, VertAlign};

/// Each member of `$want` that `$base` has otherwise, in `$out`: where `$want` leaves it out, the
/// value of `$off`, which puts that of `$base` out of force.
macro_rules! differing {
    ($out:ident, $want:ident, $base:ident, $off:ident; $($f:ident),*) => {
        $( if $want.$f != $base.$f { $out.$f = $want.$f.clone().or_else(|| $off.$f.clone()); } )*
    };
}

/// Every member as it is where nothing sets it. An automatic shading is none.
fn no_para_formatting() -> ParaProps {
    ParaProps {
        align: Some(Align::Left),
        indent_left: Some(0.0),
        indent_right: Some(0.0),
        indent_first: Some(0.0),
        space_before: Some(0.0),
        space_after: Some(0.0),
        space_before_lines: Some(0),
        space_after_lines: Some(0),
        space_before_auto: Some(false),
        space_after_auto: Some(false),
        line_spacing: Some(LineSpacing::default()),
        contextual_spacing: Some(false),
        keep_next: Some(false),
        keep_lines: Some(false),
        page_break_before: Some(false),
        widow_control: Some(true),
        shading: Some(Color::auto()),
        borders: Some(Borders { inside_v: None, ..Borders::all(Border::default()) }),
        suppress_hyphens: Some(false),
        suppress_line_numbers: Some(false),
        bidi: Some(false),
        kinsoku: Some(true),
        word_wrap: Some(true),
        overflow_punct: Some(true),
        top_line_punct: Some(false),
        auto_space_de: Some(true),
        auto_space_dn: Some(true),
        adjust_right_ind: Some(true),
        snap_to_grid: Some(true),
        text_alignment: Some("auto".into()),
        ..Default::default()
    }
}

/// [`no_para_formatting`] of letters whose font is `font`, which the other scripts take.
fn no_char_formatting(font: &str) -> CharProps {
    CharProps {
        font: Some(font.into()),
        font_ea: Some(font.into()),
        font_cs: Some(font.into()),
        size: Some(11.0),
        bold: Some(false),
        italic: Some(false),
        underline: Some(Underline::None),
        underline_color: Some(Color::auto()),
        color: Some(Color::auto()),
        highlight: Some(Highlight::None),
        shading: Some(Color::auto()),
        border: Some(Border::default()),
        vert_align: Some(VertAlign::Baseline),
        hidden: Some(false),
        spacing: Some(0.0),
        scale: Some(100.0),
        position: Some(0.0),
        kern: Some(0.0),
        outline: Some(false),
        shadow: Some(false),
        emboss: Some(false),
        engrave: Some(false),
        no_proof: Some(false),
        rtl: Some(false),
        cs: Some(false),
        strike: Strike { single: Some(false), double: Some(false) },
        caps: Caps { all: Some(false), small: Some(false) },
        ..Default::default()
    }
}

/// The stops that make `want` of `base`, those to take out as Clear.
fn stops(want: &[TabStop], base: &[TabStop]) -> Option<Vec<TabStop>> {
    let there = |stops: &[TabStop], at: &TabStop| stops.iter().any(|stop| stop.align != TabAlign::Clear && (stop.pos - at.pos).abs() < 0.5);
    let mut out: Vec<TabStop> = want.iter().filter(|stop| stop.align != TabAlign::Clear && !base.contains(stop)).cloned().collect();
    let gone = base.iter().filter(|stop| stop.align != TabAlign::Clear && !there(want, stop));
    out.extend(gone.map(|stop| TabStop { align: TabAlign::Clear, ..*stop }));
    (!out.is_empty()).then_some(out)
}

impl StyleSheet {
    /// What a paragraph style based on `base` sets to show text as a paragraph with the style and
    /// direct formatting of `para` shows letters with the direct formatting `chr`. The outline
    /// level, the list and a drop cap are not in it: they are not how a style looks, but what it is
    /// for, or of that paragraph alone.
    pub fn look_over(&self, base: Option<&str>, para: &ParaProps, chr: &CharProps) -> (ParaProps, CharProps) {
        // What the document defaults give is left out of both sides: a table style wins over that, and
        // not over what a style sets. Their tab stops are in, to be taken out where they are not wanted.
        let defaults = ParaProps { tabs: self.default_para.tabs.clone(), ..Default::default() };
        let given = |style: &str| self.para_style_props_over(style, defaults.clone(), CharProps::default());
        let (mut want, mut letters) = given(para.style.as_deref().unwrap_or("Normal"));
        overlay_with_tabs(&mut want, para);
        letters.overlay(chr);
        let (base, base_letters) = base.map_or_else(|| (defaults.clone(), CharProps::default()), given);

        let (mut pp, mut off) = (ParaProps::default(), no_para_formatting());
        off.overlay(&self.default_para);
        differing!(pp, want, base, off; indent_left, indent_right, indent_first, space_before, space_after, space_before_lines,
            space_after_lines, space_before_auto, space_after_auto, line_spacing, contextual_spacing, keep_next, keep_lines,
            page_break_before, widow_control, shading, borders, suppress_hyphens, suppress_line_numbers, bidi, kinsoku, word_wrap,
            overflow_punct, top_line_punct, auto_space_de, auto_space_dn, adjust_right_ind, snap_to_grid, text_alignment);
        pp.shading_kept = want.shading_kept.clone().filter(|_| pp.shading.is_some());
        // One setting: the alignment sets all three.
        if (want.align, want.align_last, want.justify_by) != (base.align, base.align_last, base.justify_by) {
            (pp.align, pp.align_last, pp.justify_by) = (want.align.or(off.align), want.align_last, want.justify_by);
        }
        pp.tabs = stops(want.tabs.as_deref().unwrap_or_default(), base.tabs.as_deref().unwrap_or_default());

        let mut cp = CharProps::default();
        let font = letters.font.as_deref().or(self.default_chr.font.as_deref()).unwrap_or(crate::styles::BODY_FONT);
        let mut off = no_char_formatting(font);
        off.overlay(&self.default_chr);
        differing!(cp, letters, base_letters, off; font, font_ea, font_cs, font_hint, font_theme, highlight, shading, border,
            vert_align, hidden, spacing, scale, position, kern, outline, shadow, emboss, engrave, lang, lang_ea, lang_bidi, no_proof,
            rtl, cs);
        // A reference to a theme font holds next to the font it stands for.
        if letters.font_theme != base_letters.font_theme {
            cp.font = cp.font.or_else(|| letters.font.clone());
            cp.font_ea = cp.font_ea.or_else(|| letters.font_ea.clone());
            cp.font_cs = cp.font_cs.or_else(|| letters.font_cs.clone());
        }
        // A file has the colour of an underline with the underline.
        if (letters.underline, &letters.underline_color) != (base_letters.underline, &base_letters.underline_color) {
            cp.underline = letters.underline.or(off.underline);
            cp.underline_color = letters.underline_color.clone().or(off.underline_color.filter(|_| base_letters.underline_color.is_some()));
        }
        cp.shading_kept = letters.shading_kept.clone().filter(|_| cp.shading.is_some());
        for (out, want, base, off) in [
            (&mut cp.strike.single, letters.strike.single, base_letters.strike.single, off.strike.single),
            (&mut cp.strike.double, letters.strike.double, base_letters.strike.double, off.strike.double),
            (&mut cp.caps.all, letters.caps.all, base_letters.caps.all, off.caps.all),
            (&mut cp.caps.small, letters.caps.small, base_letters.caps.small, off.caps.small),
        ] {
            if want != base {
                *out = want.or(off);
            }
        }
        // The value for complex script goes with the other: where it is left out it is the same.
        if (letters.size, letters.size_cs) != (base_letters.size, base_letters.size_cs) {
            (cp.size, cp.size_cs) = (letters.size.or(off.size), letters.size_cs.or(off.size_cs.filter(|_| letters.size.is_none())));
        }
        if (letters.bold, letters.bold_cs) != (base_letters.bold, base_letters.bold_cs) {
            (cp.bold, cp.bold_cs) = (letters.bold.or(off.bold), letters.bold_cs.or(off.bold_cs.filter(|_| letters.bold.is_none())));
        }
        if (letters.italic, letters.italic_cs) != (base_letters.italic, base_letters.italic_cs) {
            (cp.italic, cp.italic_cs) = (letters.italic.or(off.italic), letters.italic_cs.or(off.italic_cs.filter(|_| letters.italic.is_none())));
        }
        // A colour takes the place of a fill among the effects, unless effects come with it.
        let ink = |c: &CharProps| (c.color.clone(), c.color_kept.clone(), c.text_effects.clone());
        if ink(&letters) != ink(&base_letters) {
            cp.color = letters.color.clone().or(off.color);
            cp.color_kept = letters.color_kept.clone();
            cp.text_effects = letters.text_effects.clone();
            (cp.text_outline, cp.text_blur) = (letters.text_outline, letters.text_blur);
        }
        (pp, cp)
    }
}
