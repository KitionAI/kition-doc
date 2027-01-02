//! OOXML automatic spacing between adjoining East Asian and Latin/numeric regions.
//! It belongs to layout, not document text, and disappears at line boundaries.

use std::collections::HashMap;

use kition_doc_doc::resolve::ResolvedPara;
use kition_doc_fonts::word;
use unicode_script::{Script, UnicodeScript};

use crate::para::{ClKind, Cluster, StyleRun};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    EastAsian,
    Latin,
    Number,
}

fn region(c: char, east_asian_slot: bool) -> Option<Region> {
    // Fullwidth Latin letters/numbers are not ideographs (ISO 29500 autoSpaceLikeWord95).
    if matches!(c as u32, 0xff10..=0xff19 | 0xff21..=0xff3a | 0xff41..=0xff5a) {
        return None;
    }
    // Numeric symbols such as enclosed digits, Roman numerals and fractions are no digits of a
    // number: they gain no gap beside ideographs, and in the East Asian font slot they are as those.
    if c.is_numeric() && !c.is_ascii_digit() {
        return east_asian_slot.then_some(Region::EastAsian);
    }
    match c.script() {
        Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul | Script::Bopomofo if c.is_alphabetic() => Some(Region::EastAsian),
        Script::Latin if c.is_alphabetic() => Some(Region::Latin),
        _ if c.is_ascii_digit() => Some(Region::Number),
        _ => None,
    }
}

/// How wide the space between the two kinds of text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gap {
    /// A quarter of an em, in every font.
    Quarter,
    /// Half as wide as the characters of the font before it are on average.
    OfFont,
}

impl Gap {
    /// A document that balances single-byte and double-byte widths has the one; so has one in the
    /// current mode that names no layout options of earlier versions.
    pub(crate) fn of(doc: &kition_doc_doc::Document) -> Gap {
        let settings = &doc.settings;
        let current = settings.compat_mode >= kition_doc_doc::COMPAT_MODE_CURRENT && settings.compat_flags.is_empty();
        if current || crate::para::balanced_widths(doc) { Gap::Quarter } else { Gap::OfFont }
    }
}

/// The space after a character in `style` by the width of its font's characters, points.
fn of_font(style: &StyleRun) -> f32 {
    let family = &style.rc.font;
    let missing = || word::resolve(family, style.rc.bold, style.rc.italic).substituted;
    let known = word::measured_average_width(family, style.rc.bold, style.rc.italic);
    let average = if known.is_some() && !word::is_east_asian_family(family) && style.face.glyph_for('\u{4e00}') != 0 {
        // Chinese text that names one of the Latin fonts: the same after each of them.
        word::measured_average_width("Times New Roman", false, false)
    } else {
        known.filter(|_| missing()).or_else(|| word::average_width(&style.face))
    };
    average.map_or(style.size * 0.25, |average| average * style.size * 0.5)
}

pub(crate) fn before(clusters: &[Cluster], styles: &[StyleRun], text: &str, paragraph: &ResolvedPara, gap: Gap) -> Vec<f32> {
    if !paragraph.auto_space_de && !paragraph.auto_space_dn {
        return Vec::new();
    }
    let mut spacing = vec![0.0; clusters.len()];
    let mut previous: Option<(Region, u16)> = None;
    // The space by the font of each style it was worked out for.
    let mut known: HashMap<u16, f32> = HashMap::new();
    for (index, cluster) in clusters.iter().enumerate() {
        if cluster.kind == ClKind::Marker {
            continue;
        }
        let style = styles.get(cluster.style as usize);
        let current = (cluster.kind == ClKind::Text)
            .then(|| {
                text.get(cluster.start..cluster.end)
                    .and_then(|text| text.chars().next())
                    .and_then(|c| region(c, style.is_some_and(|style| style.rc.uses_east_asian(c))))
            })
            .flatten();
        let Some(current) = current else {
            previous = None;
            continue;
        };
        let size = |style: u16| styles.get(style as usize).map_or(0.0, |style| style.size);
        if let Some((previous_region, previous_style)) = previous {
            let other = match (previous_region, current) {
                (Region::EastAsian, other) | (other, Region::EastAsian) => Some(other),
                _ => None,
            };
            let enabled = match other {
                Some(Region::Latin) => paragraph.auto_space_de,
                Some(Region::Number) => paragraph.auto_space_dn,
                _ => false,
            };
            if enabled && let Some(room) = spacing.get_mut(index) {
                *room = match gap {
                    // Of the smaller of the two.
                    Gap::Quarter => size(previous_style).min(size(cluster.style)) * 0.25,
                    Gap::OfFont => *known.entry(previous_style).or_insert_with(|| styles.get(previous_style as usize).map_or(0.0, of_font)),
                };
            }
        }
        previous = Some((current, cluster.style));
    }
    spacing
}
