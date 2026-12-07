//! The stored form of the run properties that mean what a shared run mark means
//! (`kition_office_core::stored::RUN_MARKS` flagged `shared`, `KitDrawing` 10.8.1), so doc, sheet
//! and slide store them under one name with one value:
//!
//! - `baseline` (a fraction of the size): `w:vertAlign`, 0.3 a superscript, -0.25 a subscript,
//!   0 the baseline. Doc's raised or lowered `position` (points, no smaller size) is its own.
//! - `underline` (`true`/`false`) and `underlineStyle` (the shared underline's words: `double`,
//!   `thick`, `dashed`, `wavyDouble`…) for `w:u`.
//! - `strikethrough` (`none`, `single`, `double`) for `w:strike` and `w:dstrike`, with
//!   `strikethroughKept` (`{single?, double?}`) where the two toggles say what the word does not
//!   give back.
//! - `caps` (`none`, `small`, `all`) for `w:caps` and `w:smallCaps`, with `capsKept`
//!   (`{caps?, smallCaps?}`) where the two toggles say what the word does not give back. Both on
//!   is `all` (all capitals win, as Word draws them), with `capsKept` keeping the small capitals.
//! - `highlight` (a colour, one of the 16 highlighter colours) for `w:highlight`, with
//!   `highlightKept: "none"` for a highlight turned off (`w:highlight w:val="none"`).
//! - `link` (`office.Hyperlink`, `{"kind": "url", "url"}`) for a hyperlink's target, a web address
//!   or `#bookmark`.
//!
//! A `…Kept` member is written only when the file's value differs from what the shared value
//! gives back, and is read only while the shared value is the one it was written beside (an edit
//! of the shared value drops it). An editor or an agent never reads it.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::color::{Color, ColorBase};
use crate::props::{Caps, Highlight, Rgb, Strike, Underline, VertAlign};

/// `vertAlign` as `baseline`.
pub mod baseline {
    use super::*;

    pub const SUPERSCRIPT: f64 = 0.3;
    pub const SUBSCRIPT: f64 = -0.25;

    pub fn serialize<S: Serializer>(v: &Option<VertAlign>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            None => s.serialize_none(),
            Some(VertAlign::Baseline) => s.serialize_f64(0.0),
            Some(VertAlign::Superscript) => s.serialize_f64(SUPERSCRIPT),
            Some(VertAlign::Subscript) => s.serialize_f64(SUBSCRIPT),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<VertAlign>, D::Error> {
        let Some(v) = Option::<f64>::deserialize(d)? else { return Ok(None) };
        [(0.0, VertAlign::Baseline), (SUPERSCRIPT, VertAlign::Superscript), (SUBSCRIPT, VertAlign::Subscript)]
            .into_iter()
            .find(|(at, _)| *at == v)
            .map(|(_, a)| Some(a))
            .ok_or_else(|| D::Error::custom(format!("a baseline in a document is 0.3 (superscript), -0.25 (subscript) or 0, not {v}")))
    }
}

/// `w:u` as `underline` and `underlineStyle`.
pub mod underline {
    use super::*;

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Marks {
        #[serde(skip_serializing_if = "Option::is_none")]
        underline: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        underline_style: Option<String>,
    }

    /// The style word of an underline other than none and single.
    fn word(u: Underline) -> Option<&'static str> {
        (!matches!(u, Underline::None | Underline::Single)).then(|| u.name())
    }

    /// The underline a style word names; a thick or long line a document does not draw is the
    /// line it draws for it (as the `.docx` reader reads `w:u`).
    fn from_word(w: &str) -> Option<Underline> {
        use kition_office_core::stored::Underline as Shared;
        Some(match Shared::parse(w)? {
            Shared::None | Shared::Single => return None,
            Shared::Words => Underline::Words,
            Shared::Double => Underline::Double,
            Shared::Thick => Underline::Thick,
            Shared::Dotted | Shared::DottedThick => Underline::Dotted,
            Shared::Dashed | Shared::DashedThick | Shared::LongDashed | Shared::LongDashedThick => Underline::Dashed,
            Shared::DotDash | Shared::DotDashThick => Underline::DotDash,
            Shared::DotDotDash | Shared::DotDotDashThick => Underline::DotDotDash,
            Shared::Wavy | Shared::WavyThick => Underline::Wavy,
            Shared::WavyDouble => Underline::WavyDouble,
        })
    }

    pub fn serialize<S: Serializer>(v: &Option<Underline>, s: S) -> Result<S::Ok, S::Error> {
        let marks = match *v {
            None => Marks::default(),
            Some(Underline::None) => Marks { underline: Some(false), underline_style: None },
            Some(u) => Marks { underline: Some(true), underline_style: word(u).map(str::to_string) },
        };
        marks.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Underline>, D::Error> {
        let m = Marks::deserialize(d)?;
        match (m.underline, m.underline_style.as_deref()) {
            (None, None) => Ok(None),
            (Some(false), None) => Ok(Some(Underline::None)),
            (Some(true), None) => Ok(Some(Underline::Single)),
            (Some(true), Some(w)) => from_word(w)
                .map(Some)
                .ok_or_else(|| D::Error::custom(format!("`underlineStyle` is one of {}", kition_office_core::stored::Underline::STYLES.join(", ")))),
            (_, Some(_)) => Err(D::Error::custom("`underlineStyle` goes with `\"underline\": true`")),
        }
    }
}

/// `w:strike` and `w:dstrike` as `strikethrough`, with `strikethroughKept`.
pub mod strikethrough {
    use super::*;
    use kition_office_core::stored::Strikethrough as Word;

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Marks {
        #[serde(skip_serializing_if = "Option::is_none")]
        strikethrough: Option<Word>,
        #[serde(skip_serializing_if = "Option::is_none")]
        strikethrough_kept: Option<Kept>,
    }

    /// The two `.docx` toggles: `single` is `w:strike`, `double` is `w:dstrike`.
    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Kept {
        #[serde(skip_serializing_if = "Option::is_none")]
        single: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        double: Option<bool>,
    }

    /// The toggles a word gives back.
    fn toggles(w: Word) -> Strike {
        match w {
            Word::None => Strike { single: Some(false), double: None },
            Word::Single => Strike { single: Some(true), double: None },
            Word::Double => Strike { single: None, double: Some(true) },
        }
    }

    /// The word the toggles say: double over single, a toggle turned off none.
    fn word(t: Strike) -> Option<Word> {
        if t.double == Some(true) {
            Some(Word::Double)
        } else if t.single == Some(true) {
            Some(Word::Single)
        } else if t.single.is_some() || t.double.is_some() {
            Some(Word::None)
        } else {
            None
        }
    }

    pub fn serialize<S: Serializer>(v: &Strike, s: S) -> Result<S::Ok, S::Error> {
        let strikethrough = word(*v);
        let kept = strikethrough.filter(|w| toggles(*w) != *v).map(|_| Kept { single: v.single, double: v.double });
        Marks { strikethrough, strikethrough_kept: kept }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Strike, D::Error> {
        let m = Marks::deserialize(d)?;
        let Some(w) = m.strikethrough else { return Ok(Strike::default()) };
        // The kept toggles while they still say the word (an edit of `strikethrough` drops them).
        let kept = m.strikethrough_kept.map(|k| Strike { single: k.single, double: k.double }).filter(|k| word(*k) == Some(w));
        Ok(kept.unwrap_or_else(|| toggles(w)))
    }
}

/// `w:caps` and `w:smallCaps` as `caps`, with `capsKept`.
pub mod caps {
    use super::*;
    use kition_office_core::stored::Caps as Word;

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Marks {
        #[serde(skip_serializing_if = "Option::is_none")]
        caps: Option<Word>,
        #[serde(skip_serializing_if = "Option::is_none")]
        caps_kept: Option<Kept>,
    }

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Kept {
        #[serde(skip_serializing_if = "Option::is_none")]
        caps: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        small_caps: Option<bool>,
    }

    /// The toggles a word gives back.
    fn toggles(w: Word) -> Caps {
        match w {
            Word::None => Caps { all: Some(false), small: None },
            Word::Small => Caps { all: None, small: Some(true) },
            Word::All => Caps { all: Some(true), small: None },
        }
    }

    /// The word the toggles say: all capitals over small ones, a toggle turned off none.
    fn word(t: Caps) -> Option<Word> {
        if t.all == Some(true) {
            Some(Word::All)
        } else if t.small == Some(true) {
            Some(Word::Small)
        } else if t.all.is_some() || t.small.is_some() {
            Some(Word::None)
        } else {
            None
        }
    }

    pub fn serialize<S: Serializer>(v: &Caps, s: S) -> Result<S::Ok, S::Error> {
        let caps = word(*v);
        let kept = caps.filter(|w| toggles(*w) != *v).map(|_| Kept { caps: v.all, small_caps: v.small });
        Marks { caps, caps_kept: kept }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Caps, D::Error> {
        let m = Marks::deserialize(d)?;
        let Some(w) = m.caps else { return Ok(Caps::default()) };
        // The kept toggles while they still say the word (an edit of `caps` drops them).
        let kept = m.caps_kept.map(|k| Caps { all: k.caps, small: k.small_caps }).filter(|k| word(*k) == Some(w));
        Ok(kept.unwrap_or_else(|| toggles(w)))
    }
}

/// `w:highlight` as `highlight`, with `highlightKept`.
pub mod highlight {
    use super::*;

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default, rename_all = "camelCase")]
    struct Marks {
        #[serde(skip_serializing_if = "Option::is_none")]
        highlight: Option<Color>,
        #[serde(skip_serializing_if = "Option::is_none")]
        highlight_kept: Option<String>,
    }

    pub fn serialize<S: Serializer>(v: &Option<Highlight>, s: S) -> Result<S::Ok, S::Error> {
        let marks = match v.map(|h| (h, h.rgb())) {
            None => Marks::default(),
            Some((_, Some(rgb))) => Marks { highlight: Some(Color::from(rgb)), highlight_kept: None },
            Some((_, None)) => Marks { highlight: None, highlight_kept: Some("none".into()) },
        };
        marks.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Highlight>, D::Error> {
        let m = Marks::deserialize(d)?;
        match (m.highlight, m.highlight_kept.as_deref()) {
            (Some(c), _) => {
                let rgb = match c.base {
                    ColorBase::Rgb(rgb) if c.alpha.is_none() && c.mods.is_empty() => Some(Rgb::from(rgb)),
                    _ => None,
                };
                Highlight::ALL
                    .into_iter()
                    .find(|h| h.rgb().is_some() && h.rgb() == rgb)
                    .map(Some)
                    .ok_or_else(|| D::Error::custom("a highlight in a document is one of the 16 highlighter colours (`{\"rgb\": \"#FFFF00\"}`, …)"))
            }
            (None, Some("none")) => Ok(Some(Highlight::None)),
            (None, Some(other)) => Err(D::Error::custom(format!("`highlightKept` is \"none\", not \"{other}\""))),
            (None, None) => Ok(None),
        }
    }
}

/// A hyperlink's target (a web address, or `#bookmark` for a place in the document) as `link`,
/// the shared hyperlink (`{"kind": "url", "url"}`).
pub mod link {
    use super::*;
    use kition_office_core::stored::{Action, Hyperlink};

    pub fn serialize<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        v.as_deref().map(Hyperlink::url).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        match Option::<Hyperlink>::deserialize(d)? {
            None => Ok(None),
            Some(Hyperlink { action: Action::Url { url }, .. }) => Ok(Some(url)),
            Some(_) => {
                Err(D::Error::custom("a link in a document opens a web address or a place in it (`{\"kind\": \"url\", \"url\": \"#bookmark\"}`)"))
            }
        }
    }
}
