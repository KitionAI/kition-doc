//! Character, paragraph, table and cell properties.
//!
//! Every field is an `Option`: `None` means "inherit" (from the style chain, then document
//! defaults). [`CharProps::overlay`] and friends apply a patch on top of a base.

use serde::{Deserialize, Serialize};

use crate::color::{Color, ColorKept};

/// A justified paragraph's last line and the means of justifying: the shared paragraph words.
pub use kition_office_core::stored::{ALIGN_LAST_WORDS, AlignLast, JUSTIFY_BY_WORDS, JustifyBy};

/// An sRGB colour. It is written as `[r, g, b]` and read from that or from `"RRGGBB"` /
/// `"#RRGGBB"`, the form commands document and `format.state` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Rgb;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a colour as \"RRGGBB\"")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Rgb, E> {
                Rgb::parse(v).ok_or_else(|| E::custom(format!("`{v}` is not a colour: give \"RRGGBB\"")))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Rgb, A::Error> {
                let mut next =
                    || -> Result<u8, A::Error> { seq.next_element::<u8>()?.ok_or_else(|| serde::de::Error::custom("a colour has three parts")) };
                Ok(Rgb(next()?, next()?, next()?))
            }
        }
        d.deserialize_any(V)
    }
}

/// The colour the Office kits share (`kition_office_core`: equations, drawings).
impl From<kition_kdm::color::Rgb> for Rgb {
    fn from(c: kition_kdm::color::Rgb) -> Rgb {
        Rgb(c.0, c.1, c.2)
    }
}

impl From<Rgb> for kition_kdm::color::Rgb {
    fn from(c: Rgb) -> kition_kdm::color::Rgb {
        kition_kdm::color::Rgb(c.0, c.1, c.2)
    }
}

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    /// `RRGGBB` (no `#`).
    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    /// Parse `RRGGBB` or `#RRGGBB`.
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let p = |i: usize| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        Some(Rgb(p(0)?, p(2)?, p(4)?))
    }
    pub fn luma(self) -> f32 {
        0.299 * self.0 as f32 + 0.587 * self.1 as f32 + 0.114 * self.2 as f32
    }
}

/// Letters drawn outlined (`w14:textOutline`): the outline's colour and width (points), and the
/// fill inside it (`w14:textFill`; `None`: the text's own colour, `Some(None)`: none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextOutline {
    pub stroke: TextPaint,
    pub width: f32,
    pub fill: Option<Option<TextPaint>>,
}

/// A text effect colour: a colour, or a theme slot resolved against the document's theme. Read
/// from the kept `w14` text effects for drawing; not stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextPaint {
    Rgb(Rgb),
    Theme(crate::color::SchemeSlot),
}

impl TextPaint {
    /// The colour against the document's theme colours.
    pub fn resolve(self, palette: &crate::color::Palette) -> Rgb {
        match self {
            TextPaint::Rgb(c) => c,
            TextPaint::Theme(slot) => palette.slot(slot),
        }
    }
}

/// A theme font: the theme's heading (`major`) or body (`minor`) font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeFont {
    Major,
    Minor,
}

impl ThemeFont {
    /// The theme font a `.docx` theme font slot (ECMA-376 §17.18.96: `majorHAnsi`,
    /// `minorEastAsia`…) names; `None` for a name that is no slot.
    pub fn of_slot(slot: &str) -> Option<ThemeFont> {
        match slot {
            "majorAscii" | "majorHAnsi" | "majorEastAsia" | "majorBidi" => Some(ThemeFont::Major),
            "minorAscii" | "minorHAnsi" | "minorEastAsia" | "minorBidi" => Some(ThemeFont::Minor),
            _ => None,
        }
    }

    /// The `.docx` slot naming it for Latin text (`majorHAnsi`), East Asian text
    /// (`majorEastAsia`) or complex script text (`majorBidi`).
    pub fn slot(self, script: &str) -> String {
        let theme = match self {
            ThemeFont::Major => "major",
            ThemeFont::Minor => "minor",
        };
        format!("{theme}{script}")
    }

    /// The Latin font it is in a theme with these heading and body fonts.
    pub fn latin(self, major: &str, minor: &str) -> Option<String> {
        let f = if self == ThemeFont::Major { major } else { minor };
        (!f.is_empty()).then(|| f.to_string())
    }
}

/// The theme fonts a run or style names, by script (stored as `themeFont`,
/// `themeFontEastAsian`, `themeFontComplexScript`, `major` or `minor`), next to the fonts they stood
/// for when read. A reference holds while its font is still that one (only a reference that holds
/// is stored or written to a file); a theme font change re-resolves the Latin fonts whose reference
/// holds.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ThemeFonts {
    /// For Latin text (`.docx` `w:asciiTheme`, `w:hAnsiTheme`).
    pub latin: Option<ThemeFont>,
    /// For East Asian text (`w:eastAsiaTheme`).
    pub east_asian: Option<ThemeFont>,
    /// For complex script text (`w:cstheme`).
    pub complex_script: Option<ThemeFont>,
    /// `CharProps::font`, `font_ea`, `font_cs` as they were next to the references: a reference
    /// holds while its font is the same. Not stored: a stored reference is one that holds.
    pub font: Option<String>,
    pub font_ea: Option<String>,
    pub font_cs: Option<String>,
}

impl ThemeFonts {
    /// Whether `name` is a theme font slot name (ECMA-376 §17.18.96).
    pub fn is_slot(name: &str) -> bool {
        ThemeFont::of_slot(name).is_some()
    }

    /// Whether it names no theme font.
    pub fn is_empty(&self) -> bool {
        self.latin.is_none() && self.east_asian.is_none() && self.complex_script.is_none()
    }

    /// The references of it that hold next to `c`'s fonts.
    pub fn holding(&self, c: &CharProps) -> ThemeFonts {
        ThemeFonts {
            latin: self.latin.filter(|_| self.font == c.font),
            east_asian: self.east_asian.filter(|_| self.font_ea == c.font_ea),
            complex_script: self.complex_script.filter(|_| self.font_cs == c.font_cs),
            font: c.font.clone(),
            font_ea: c.font_ea.clone(),
            font_cs: c.font_cs.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Underline {
    #[default]
    None,
    Single,
    Words,
    Double,
    Thick,
    Dotted,
    DottedThick,
    Dashed,
    DashedThick,
    LongDashed,
    LongDashedThick,
    DotDash,
    DotDashThick,
    DotDotDash,
    DotDotDashThick,
    Wavy,
    WavyThick,
    WavyDouble,
}

impl Underline {
    pub const ALL: [Underline; 18] = [
        Underline::None,
        Underline::Single,
        Underline::Words,
        Underline::Double,
        Underline::Thick,
        Underline::Dotted,
        Underline::DottedThick,
        Underline::Dashed,
        Underline::DashedThick,
        Underline::LongDashed,
        Underline::LongDashedThick,
        Underline::DotDash,
        Underline::DotDashThick,
        Underline::DotDotDash,
        Underline::DotDotDashThick,
        Underline::Wavy,
        Underline::WavyThick,
        Underline::WavyDouble,
    ];
    /// Its name, as stored and as commands take it: the shared underline's words (`double`,
    /// `dashed`, `wavyDouble`…).
    pub fn name(self) -> &'static str {
        match self {
            Underline::None => "none",
            Underline::Single => "single",
            Underline::Words => "words",
            Underline::Double => "double",
            Underline::Thick => "thick",
            Underline::Dotted => "dotted",
            Underline::DottedThick => "dottedThick",
            Underline::Dashed => "dashed",
            Underline::DashedThick => "dashedThick",
            Underline::LongDashed => "longDashed",
            Underline::LongDashedThick => "longDashedThick",
            Underline::DotDash => "dotDash",
            Underline::DotDashThick => "dotDashThick",
            Underline::DotDotDash => "dotDotDash",
            Underline::DotDotDashThick => "dotDotDashThick",
            Underline::Wavy => "wavy",
            Underline::WavyThick => "wavyThick",
            Underline::WavyDouble => "wavyDouble",
        }
    }
    /// The underline named `name` ([`Underline::name`]).
    pub fn parse(name: &str) -> Option<Underline> {
        Underline::ALL.into_iter().find(|u| u.name() == name)
    }
    /// The OOXML `w:u/@w:val` name.
    pub fn ooxml(self) -> &'static str {
        match self {
            Underline::None => "none",
            Underline::Single => "single",
            Underline::Words => "words",
            Underline::Double => "double",
            Underline::Thick => "thick",
            Underline::Dotted => "dotted",
            Underline::DottedThick => "dottedHeavy",
            Underline::Dashed => "dash",
            Underline::DashedThick => "dashedHeavy",
            Underline::LongDashed => "dashLong",
            Underline::LongDashedThick => "dashLongHeavy",
            Underline::DotDash => "dotDash",
            Underline::DotDashThick => "dashDotHeavy",
            Underline::DotDotDash => "dotDotDash",
            Underline::DotDotDashThick => "dashDotDotHeavy",
            Underline::Wavy => "wave",
            Underline::WavyThick => "wavyHeavy",
            Underline::WavyDouble => "wavyDouble",
        }
    }
    pub fn from_ooxml(s: &str) -> Underline {
        Underline::ALL.iter().copied().find(|u| u.ooxml() == s).unwrap_or(match s {
            "thickDash" => Underline::DashedThick,
            _ => Underline::Single,
        })
    }
    /// Whether it is the thick form of its line.
    pub fn is_thick(self) -> bool {
        use Underline::*;
        matches!(self, Thick | DottedThick | DashedThick | LongDashedThick | DotDashThick | DotDotDashThick | WavyThick)
    }
}

/// Strikethrough (`w:strike`) and double strikethrough (`w:dstrike`), each `None` when inherited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Strike {
    pub single: Option<bool>,
    pub double: Option<bool>,
}

/// Capitals (`w:caps`) and small capitals (`w:smallCaps`), each `None` when inherited. All
/// capitals win when both are on, as Word draws them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Caps {
    pub all: Option<bool>,
    pub small: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VertAlign {
    #[default]
    Baseline,
    Superscript,
    Subscript,
}

/// Word's 16 highlighter colours (plus none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Highlight {
    #[default]
    None,
    Yellow,
    BrightGreen,
    Turquoise,
    Pink,
    Blue,
    Red,
    DarkBlue,
    Teal,
    Green,
    Violet,
    DarkRed,
    DarkYellow,
    Gray50,
    Gray25,
    Black,
    White,
}

impl Highlight {
    pub const ALL: [Highlight; 17] = [
        Highlight::None,
        Highlight::Yellow,
        Highlight::BrightGreen,
        Highlight::Turquoise,
        Highlight::Pink,
        Highlight::Blue,
        Highlight::Red,
        Highlight::DarkBlue,
        Highlight::Teal,
        Highlight::Green,
        Highlight::Violet,
        Highlight::DarkRed,
        Highlight::DarkYellow,
        Highlight::Gray50,
        Highlight::Gray25,
        Highlight::Black,
        Highlight::White,
    ];
    pub fn rgb(self) -> Option<Rgb> {
        Some(match self {
            Highlight::None => return None,
            Highlight::Yellow => Rgb(255, 255, 0),
            Highlight::BrightGreen => Rgb(0, 255, 0),
            Highlight::Turquoise => Rgb(0, 255, 255),
            Highlight::Pink => Rgb(255, 0, 255),
            Highlight::Blue => Rgb(0, 0, 255),
            Highlight::Red => Rgb(255, 0, 0),
            Highlight::DarkBlue => Rgb(0, 0, 128),
            Highlight::Teal => Rgb(0, 128, 128),
            Highlight::Green => Rgb(0, 128, 0),
            Highlight::Violet => Rgb(128, 0, 128),
            Highlight::DarkRed => Rgb(128, 0, 0),
            Highlight::DarkYellow => Rgb(128, 128, 0),
            Highlight::Gray50 => Rgb(128, 128, 128),
            Highlight::Gray25 => Rgb(192, 192, 192),
            Highlight::Black => Rgb(0, 0, 0),
            Highlight::White => Rgb(255, 255, 255),
        })
    }
    /// OOXML `w:highlight/@w:val`.
    pub fn ooxml(self) -> &'static str {
        match self {
            Highlight::None => "none",
            Highlight::Yellow => "yellow",
            Highlight::BrightGreen => "green",
            Highlight::Turquoise => "cyan",
            Highlight::Pink => "magenta",
            Highlight::Blue => "blue",
            Highlight::Red => "red",
            Highlight::DarkBlue => "darkBlue",
            Highlight::Teal => "darkCyan",
            Highlight::Green => "darkGreen",
            Highlight::Violet => "darkMagenta",
            Highlight::DarkRed => "darkRed",
            Highlight::DarkYellow => "darkYellow",
            Highlight::Gray50 => "darkGray",
            Highlight::Gray25 => "lightGray",
            Highlight::Black => "black",
            Highlight::White => "white",
        }
    }
    pub fn from_ooxml(s: &str) -> Highlight {
        Highlight::ALL.iter().copied().find(|h| h.ooxml() == s).unwrap_or(Highlight::None)
    }
    pub fn name(self) -> &'static str {
        match self {
            Highlight::None => "No Color",
            Highlight::Yellow => "Yellow",
            Highlight::BrightGreen => "Bright Green",
            Highlight::Turquoise => "Turquoise",
            Highlight::Pink => "Pink",
            Highlight::Blue => "Blue",
            Highlight::Red => "Red",
            Highlight::DarkBlue => "Dark Blue",
            Highlight::Teal => "Teal",
            Highlight::Green => "Green",
            Highlight::Violet => "Violet",
            Highlight::DarkRed => "Dark Red",
            Highlight::DarkYellow => "Dark Yellow",
            Highlight::Gray50 => "Gray-50%",
            Highlight::Gray25 => "Gray-25%",
            Highlight::Black => "Black",
            Highlight::White => "White",
        }
    }
}

/// Manual width shared by contiguous runs with the same identifier (`w:fitText`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FitText {
    /// Total group width, in points.
    pub width: f32,
    /// Without an identifier, only this run belongs to the group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,
}

/// East Asian run settings (`w:eastAsianLayout`), independently inherited attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EastAsianLayout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combine: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combine_brackets: Option<CombineBrackets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical_compress: Option<bool>,
}

impl EastAsianLayout {
    pub fn overlay(&mut self, patch: Self) {
        if patch.id.is_some() {
            self.id = patch.id;
        }
        if patch.combine.is_some() {
            self.combine = patch.combine;
        }
        if patch.combine_brackets.is_some() {
            self.combine_brackets = patch.combine_brackets;
        }
        if patch.vertical.is_some() {
            self.vertical = patch.vertical;
        }
        if patch.vertical_compress.is_some() {
            self.vertical_compress = patch.vertical_compress;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CombineBrackets {
    None,
    Round,
    Square,
    Angle,
    Curly,
}

impl CombineBrackets {
    pub fn from_ooxml(value: &str) -> Option<Self> {
        Some(match value {
            "none" => Self::None,
            "round" => Self::Round,
            "square" => Self::Square,
            "angle" => Self::Angle,
            "curly" => Self::Curly,
            _ => return None,
        })
    }
    pub fn to_ooxml(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Round => "round",
            Self::Square => "square",
            Self::Angle => "angle",
            Self::Curly => "curly",
        }
    }
}

/// A content control's (`w:sdt`) start and end marks, which take room on the line as if
/// they were glyphs: each mark's font size in points (0 = the paragraph style's). Read from the
/// file for layout; the controls themselves are [`Wrapper`]s.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ControlMarks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f32>,
}

impl ControlMarks {
    /// Both sets of marks (nested controls starting or ending at the same place): the larger size.
    pub fn with(self, other: ControlMarks) -> ControlMarks {
        let max = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        ControlMarks { start: max(self.start, other.start), end: max(self.end, other.end) }
    }
}

/// A wrapper a file had around paragraphs, tables or runs: a content control (`w:sdt`), a custom
/// XML element (`w:customXml`) or a template's named field
/// ([`Wrapper::is_template_field`]), written back around the same content. `id` tells one wrapper from
/// the next (two controls side by side with the same properties stay two); `xml` is the wrapper
/// element with the properties the model does not hold and without its content (no
/// `w:sdtContent`; of a `w:customXml`, only its `w:customXmlPr`). A content control's own
/// properties are [`Wrapper::content_control`]; where the file had one of them, `xml` keeps its
/// element without the value, so it is written back in its place.
///
/// What a file says about a run, a row or a cell that the model does not hold is kept the same
/// way, with the content it belongs to ([`WrapperKind`]): the wrapper then is that markup, which the
/// `.docx` writer puts back in its place (a phonetic guide around its base text, a form field's
/// data in the field's start), not an element around the content.
///
/// `xml` stands alone: it declares the namespace of every prefix it uses. The `.docx` writer reads it as a
/// document of its own, where a prefix without one is no name of a `.docx`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wrapper {
    pub id: u32,
    pub xml: String,
    /// A content control's properties (`w:sdt` only); `None` for a custom XML element.
    #[serde(rename = "contentControl", default, skip_serializing_if = "Option::is_none")]
    pub content_control: Option<Box<ContentControl>>,
}

impl Wrapper {
    /// A wrapper whose properties are all in `xml` (a custom XML element, or a content control
    /// kept as markup only).
    pub fn kept(id: u32, xml: impl Into<String>) -> Wrapper {
        Wrapper { id, xml: xml.into(), content_control: None }
    }

    /// Whether it is a template's named field, a content control whose `xml` is the field's start
    /// mark (`wpsCustomData:docfieldStart`): it has a name and may be read-only, and nothing else a
    /// `w:sdt` has; without a value it is empty, with no placeholder.
    pub fn is_template_field(&self) -> bool {
        self.xml.starts_with("<wpsCustomData:docfieldStart")
    }

    /// The mark of a row inserted (or deleted) as a tracked change by `author` at `date`.
    pub fn revision(id: u32, inserted: bool, author: &str, date: &str) -> Wrapper {
        let mut xml = format!("<{} xmlns:w=\"{}\"", if inserted { "w:ins" } else { "w:del" }, crate::controls::W_NS);
        for (name, value) in [("w:author", author), ("w:date", date)] {
            if name == "w:date" && value.is_empty() {
                continue;
            }
            let value = value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
            xml.push_str(&format!(" {name}=\"{value}\""));
        }
        xml.push_str("/>");
        Wrapper::kept(id, xml)
    }

    /// The name of the wrapper's element (`w:sdt`).
    pub fn element(&self) -> &str {
        let name = self.xml.trim_start().strip_prefix('<').unwrap_or_default();
        name.split(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).next().unwrap_or_default()
    }

    /// The value of the attribute `name` of the wrapper's element (`w:author`).
    pub fn attr(&self, name: &str) -> Option<String> {
        let tag = self.xml.split('>').next()?;
        let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
        let value = tag.get(from..)?.split('"').next()?;
        Some(["&lt;<", "&gt;>", "&quot;\"", "&apos;'", "&amp;&"].iter().fold(value.to_string(), |v, r| {
            let (entity, c) = r.split_at(r.len() - 1);
            v.replace(entity, c)
        }))
    }

    /// What the wrapper is, by its element.
    pub fn kind(&self) -> WrapperKind {
        match self.element() {
            "w:ruby" => WrapperKind::Ruby,
            "w:hyperlink" => WrapperKind::Link,
            // A field's start, alone or (a run) with its whole code.
            "w:fldChar" | "w:r" => WrapperKind::Field,
            "a:blip" => WrapperKind::Picture,
            "w:ins" => WrapperKind::Inserted,
            "w:del" => WrapperKind::Deleted,
            "w:cellIns" | "w:cellDel" | "w:cellMerge" => WrapperKind::Cell,
            "w:sectPr" => WrapperKind::Section,
            _ => WrapperKind::Element,
        }
    }
}

/// What a [`Wrapper`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapperKind {
    /// An element around the content: a content control, a custom XML element.
    Element,
    /// The phonetic guide over the runs (`w:ruby` without its base, which is the runs).
    Ruby,
    /// What a hyperlink says beside its address, `r:id` (`w:hyperlink`: its tip, target frame and
    /// place in the target).
    Link,
    /// What the field starting here says beside its code (`w:fldChar`: a legacy form field's
    /// `w:ffData`, an add-in's `w:fldData`), or a run with the field's whole code where that holds
    /// more than text.
    Field,
    /// The file a picture is linked to (`a:blip`, `r:link` its address).
    Picture,
    /// The row was inserted, a tracked change (`w:ins` of a `w:trPr`).
    Inserted,
    /// The row was deleted, a tracked change (`w:del` of a `w:trPr`).
    Deleted,
    /// The cell was inserted, deleted or merged, a tracked change (`w:cellIns`, `w:cellDel`,
    /// `w:cellMerge`); on the cell's first block.
    Cell,
    /// What the file says of the section the paragraph ends that the model does not hold
    /// (`w:sectPr`: its note options, its paper tray).
    Section,
}

/// What a content control is (its type element in `w:sdtPr`). A control with no type element is
/// rich text. `other` is a control of a type Kition Doc does not model (a building block gallery, a
/// citation, an equation, a repeating section's item): its type element stays in the wrapper's
/// `xml`, and it is not a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ControlKind {
    /// Plain text (`w:text`).
    Text,
    /// Rich text (`w:richText`, or no type element).
    #[default]
    RichText,
    /// A check box (`w14:checkbox`).
    Checkbox,
    /// A list whose text can also be typed (`w:comboBox`).
    ComboBox,
    /// A list to choose from (`w:dropDownList`).
    ListBox,
    /// A date (`w:date`).
    Date,
    /// A picture (`w:picture`).
    Image,
    /// A group of controls (`w:group`).
    Group,
    /// A repeating section (`w15:repeatingSection`).
    RepeatingSection,
    /// Any other type, kept in the wrapper's `xml`.
    Other,
}

impl ControlKind {
    /// Whether a control of this kind is a field (takes a value by its name).
    pub fn is_field(self) -> bool {
        matches!(self, Self::Text | Self::RichText | Self::Checkbox | Self::ComboBox | Self::ListBox | Self::Date | Self::Image)
    }
}

/// One item of a list control (`w:listItem`): the value it stands for and the text it shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ControlOption {
    pub value: String,
    pub label: String,
}

/// A content control's properties (`w:sdtPr`): the field it is. Its value is its content (the
/// paragraphs or runs inside it); a check box's state and a date's date are also stored here, as
/// the file has them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ContentControl {
    /// The field's name (`w:tag`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name shown (`w:alias`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub kind: ControlKind,
    /// The control cannot be deleted (`w:lock` `sdtLocked` or `sdtContentLocked`).
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Its content cannot be edited (`w:lock` `contentLocked` or `sdtContentLocked`).
    #[serde(skip_serializing_if = "is_false")]
    pub read_only: bool,
    /// The building block shown while it has no value (`w:placeholder`), by its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// It shows its placeholder: its content is not a value (`w:showingPlcHdr`).
    #[serde(skip_serializing_if = "is_false")]
    pub showing_placeholder: bool,
    /// A plain text control takes line breaks (`w:text` `w:multiLine`).
    #[serde(skip_serializing_if = "is_false")]
    pub multiline: bool,
    /// A list control's items, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ControlOption>,
    /// A date control's date and time as the file gives it (`w:fullDate`, ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// How a date control shows its date (`w:dateFormat`, a date picture such as `yyyy-MM-dd`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    /// A check box is checked (`w14:checked`).
    #[serde(skip_serializing_if = "is_false")]
    pub checked: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Character formatting (direct or in a style). `None` = inherit. Stored with its theme fonts as
/// `themeFont`, `themeFontEastAsian` and `themeFontComplexScript` ([`crate::stored`]).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(remote = "Self", default, rename_all = "camelCase")]
pub struct CharProps {
    /// Character style id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(rename = "fontFamily", skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Points.
    #[serde(rename = "fontSize", skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Stored as the shared `underline` mark, a word ([`crate::run_marks`]).
    #[serde(flatten, with = "crate::run_marks::underline")]
    pub underline: Option<Underline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline_color: Option<Color>,
    /// Strikethrough and double strikethrough, stored as the shared `strikethrough` mark (with
    /// `strikethroughKept` where the toggles say more, [`crate::run_marks`]).
    #[serde(flatten, with = "crate::run_marks::strikethrough")]
    pub strike: Strike,
    /// The text colour; `{"auto":true}` where the document says automatic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Stored as the shared `highlight` colour (with `highlightKept` for none,
    /// [`crate::run_marks`]).
    #[serde(flatten, with = "crate::run_marks::highlight")]
    pub highlight: Option<Highlight>,
    /// Character shading (background fill).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Color>,
    /// Character border (`w:bdr`); `style: None` = explicitly no border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    /// Stored as the shared `baseline` (a fraction of the size, [`crate::run_marks`]).
    #[serde(rename = "baseline", with = "crate::run_marks::baseline", skip_serializing_if = "Option::is_none")]
    pub vert_align: Option<VertAlign>,
    /// Capitals and small capitals, stored as the shared `caps` mark (with `capsKept` where the
    /// toggles say more, [`crate::run_marks`]).
    #[serde(flatten, with = "crate::run_marks::caps")]
    pub caps: Caps,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Character spacing (expanded/condensed), points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
    /// Horizontal scale, percent (100 = normal); stored as a fraction (1 = normal).
    #[serde(with = "crate::stored::fraction_opt", skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_text: Option<FitText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub east_asian_layout: Option<EastAsianLayout>,
    /// Raised (+) / lowered (−) position, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f32>,
    /// Kerning for fonts at or above this size (points); 0 = off. Stored as `kerningFrom`.
    #[serde(rename = "kerningFrom", skip_serializing_if = "Option::is_none")]
    pub kern: Option<f32>,
    /// Hollow letters, drawn as their outlines (`w:outline`), stored as `hollow`: the shared
    /// `outline` mark is a stroke around the glyphs, which this is not.
    #[serde(rename = "hollow", skip_serializing_if = "Option::is_none")]
    pub outline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emboss: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engrave: Option<bool>,
    /// BCP 47 language tag (proofing), stored as `language`.
    #[serde(rename = "language", skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Not proofed; stored as the shared `proofing` mark (`false` when not proofed).
    #[serde(rename = "proofing", default, skip_serializing_if = "Option::is_none", with = "crate::run_marks::proofing")]
    pub no_proof: Option<bool>,
    /// Right-to-left run (OOXML `w:rtl`): its characters are complex script and read right to left.
    /// Stored as `rightToLeft`.
    #[serde(rename = "rightToLeft", skip_serializing_if = "Option::is_none")]
    pub rtl: Option<bool>,
    /// Format the whole run with the complex-script properties below (OOXML `w:cs`). Stored as
    /// `complexScript`.
    #[serde(rename = "complexScript", skip_serializing_if = "Option::is_none")]
    pub cs: Option<bool>,
    /// Complex-script font (Arabic, Persian, Hebrew…; OOXML `w:rFonts/@w:cs`). `None` = `font`.
    #[serde(rename = "fontFamilyComplexScript", skip_serializing_if = "Option::is_none")]
    pub font_cs: Option<String>,
    /// East Asian font (Chinese, Japanese, Korean text; OOXML `w:rFonts/@w:eastAsia`). `None` =
    /// inherited. Kept for round trip; layout picks East Asian faces by script.
    #[serde(rename = "fontFamilyEastAsian", skip_serializing_if = "Option::is_none")]
    pub font_ea: Option<String>,
    /// Which script's font is used for characters several scripts share (quotes, dashes…;
    /// OOXML `w:rFonts/@w:hint`: `eastAsia`, `cs` or `default`), stored as the words
    /// `eastAsian`, `complexScript` and `default` ([`crate::stored::font_hint`]).
    #[serde(with = "crate::stored::font_hint", skip_serializing_if = "Option::is_none")]
    pub font_hint: Option<String>,
    /// Complex-script size, points (`w:szCs`). `None` = the same as `size` (see [`CharProps::overlay`]).
    #[serde(rename = "fontSizeComplexScript", skip_serializing_if = "Option::is_none")]
    pub size_cs: Option<f32>,
    /// Complex-script bold / italic (`w:bCs`, `w:iCs`). `None` = the same as `bold` / `italic`.
    /// Stored as `boldComplexScript`, `italicComplexScript`.
    #[serde(rename = "boldComplexScript", skip_serializing_if = "Option::is_none")]
    pub bold_cs: Option<bool>,
    #[serde(rename = "italicComplexScript", skip_serializing_if = "Option::is_none")]
    pub italic_cs: Option<bool>,
    /// BCP 47 language of complex-script text (`w:lang/@w:bidi`, e.g. `fa-IR`), stored as
    /// `languageComplexScript`.
    #[serde(rename = "languageComplexScript", skip_serializing_if = "Option::is_none")]
    pub lang_bidi: Option<String>,
    /// BCP 47 language of East Asian text (`w:lang/@w:eastAsia`, e.g. `zh-CN`), stored as
    /// `languageEastAsian`.
    #[serde(rename = "languageEastAsian", skip_serializing_if = "Option::is_none")]
    pub lang_ea: Option<String>,
    /// The w14 text effects (`w14:textFill`, `w14:textOutline`, `w14:shadow`, `w14:glow`,
    /// `w14:reflection`, `w14:ligatures`, `w14:numForm`…) and what else a `.docx` says of the look
    /// of the text that the model does not hold (`w:em`, `w:effect`), kept as their XML for round
    /// trip; [`crate::text_look`] reads what is drawn of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_effects: Option<String>,
    /// A visible text outline among the text effects (`w14:textOutline` with its `w14:textFill`),
    /// read from them for drawing: the text is drawn as outlined letters.
    /// Derived from [`CharProps::text_effects`], which is what is saved.
    #[serde(skip)]
    pub text_outline: Option<TextOutline>,
    /// A blurred effect among the text effects (`w14:shadow` with a blur, `w14:glow` with a size,
    /// or `w14:reflection`), read from them for drawing: such letters print as a picture,
    /// so they are drawn as ink, not text. `None` without
    /// one. Derived from [`CharProps::text_effects`], which is what is saved.
    #[serde(skip)]
    pub text_blur: Option<bool>,
    /// The `.docx` value beside `color` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_kept: Option<ColorKept>,
    /// The `.docx` value beside `shading` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading_kept: Option<ColorKept>,
    /// The theme fonts `w:rFonts` names; stored as `themeFont…` where they hold
    /// ([`crate::stored`]).
    #[serde(skip)]
    pub font_theme: Option<Box<ThemeFonts>>,
    /// Hyperlink target: a URL, or `#bookmark` for an internal link. Stored as the shared
    /// `link` (`office.Hyperlink`, [`crate::run_marks`]).
    #[serde(with = "crate::run_marks::link", skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Tracked insertion: index into `Document::revisions`; stored as `insertedBy`, the revision.
    #[serde(rename = "insertedBy", skip_serializing_if = "Option::is_none")]
    pub ins: Option<u32>,
    /// Tracked deletion: index into `Document::revisions`; stored as `deletedBy`.
    #[serde(rename = "deletedBy", skip_serializing_if = "Option::is_none")]
    pub del: Option<u32>,
    /// Tracked formatting change (`w:rPrChange`): the formatting before it; stored as
    /// `formatChange`.
    #[serde(rename = "formatChange", skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<CharProps>>>,
    /// The run is inside a content control (`w:sdt` around runs) with these marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<ControlMarks>,
    /// The content controls and custom XML elements around the run, outermost first, kept to be
    /// written back ([`Wrapper`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sdt: Vec<Wrapper>,
}

/// A tracked formatting change (ECMA-376 §17.13.5: `w:rPrChange`, `w:pPrChange`,
/// `w:tblPrChange`, `w:trPrChange`, `w:tcPrChange`, `w:sectPrChange`): the properties as they
/// were before the change, and the revision (author, date) that made it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropChange<T> {
    /// Index into `Document::revisions`; stored as `revision`.
    #[serde(rename = "revision")]
    pub rev: u32,
    /// The properties before the change (formatting only: no revision or link marks); stored as
    /// `before`.
    #[serde(rename = "before")]
    pub old: T,
}

impl<T> PropChange<T> {
    pub fn boxed(rev: u32, old: T) -> Option<Box<PropChange<T>>> {
        Some(Box::new(PropChange { rev, old }))
    }
}

/// A tracked change of a paragraph's list numbering (`w:numberingChange`, kept for round trip):
/// `original` is the number as it was shown before the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct NumChange {
    /// Index into `Document::revisions`; stored as `revision`.
    #[serde(rename = "revision")]
    pub rev: u32,
    pub original: String,
}

macro_rules! overlay_fields {
    ($dst:ident, $src:ident; $($f:ident),*) => {
        $( if $src.$f.is_some() { $dst.$f = $src.$f.clone(); } )*
    };
}

impl CharProps {
    /// Apply every `Some` field of `patch` on top of `self`.
    ///
    /// Size, bold and italic come in pairs with their complex-script values (their buttons
    /// set both): a patch that sets the plain value and leaves the complex-script one `None` sets
    /// both, so a run's size or bold isn't overridden for its Persian/Arabic characters by an
    /// inherited `w:szCs` / `w:bCs`. The complex-script font inherits on its own (a document
    /// often sets only the Latin font and lets complex-script text keep the style's).
    ///
    /// A patch that sets the colour and no text effects takes the fill out of the effects that are
    /// there: letters filled with a gradient that are given a colour are drawn in it.
    pub fn overlay(&mut self, patch: &CharProps) {
        if patch.color.is_some() && patch.text_effects.is_none() {
            self.drop_text_fill();
        }
        overlay_fields!(self, patch; style, font, size, bold, italic, underline, underline_color, color, highlight,
            shading, border, vert_align, hidden, spacing, scale, fit_text, position, kern, outline, shadow, emboss, engrave, lang, no_proof, rtl,
            cs, font_cs, font_ea, font_hint, size_cs, bold_cs, italic_cs, lang_bidi, lang_ea, text_effects, text_outline, text_blur, font_theme, link, ins, del, fmt_change);
        if patch.strike.single.is_some() {
            self.strike.single = patch.strike.single;
        }
        if patch.strike.double.is_some() {
            self.strike.double = patch.strike.double;
        }
        if patch.caps.all.is_some() {
            self.caps.all = patch.caps.all;
        }
        if patch.caps.small.is_some() {
            self.caps.small = patch.caps.small;
        }
        // A kept file value travels with its colour: a patch that sets the colour sets it too.
        if patch.color.is_some() {
            self.color_kept = patch.color_kept.clone();
        }
        if patch.shading.is_some() {
            self.shading_kept = patch.shading_kept.clone();
        }
        if let Some(layout) = patch.east_asian_layout {
            self.east_asian_layout.get_or_insert_with(Default::default).overlay(layout);
        }
        if patch.size.is_some() && patch.size_cs.is_none() {
            self.size_cs = None;
        }
        if patch.bold.is_some() && patch.bold_cs.is_none() {
            self.bold_cs = None;
        }
        if patch.italic.is_some() && patch.italic_cs.is_none() {
            self.italic_cs = None;
        }
    }
    /// Takes out the fill the text effects give the letters in place of their colour.
    pub fn drop_text_fill(&mut self) {
        let Some(effects) = self.text_effects.as_deref().filter(|xml| xml.contains("<w14:textFill")) else { return };
        self.text_effects = crate::text_look::without_fill(effects);
        if let Some(outline) = &mut self.text_outline {
            outline.fill = None;
        }
    }
    pub fn overlaid(mut self, patch: &CharProps) -> CharProps {
        self.overlay(patch);
        self
    }
    pub fn is_empty(&self) -> bool {
        *self == CharProps::default()
    }
    /// Anonymous width and combined-text groups retain their source-run boundaries.
    pub fn can_merge(&self, other: &Self) -> bool {
        self == other
            && self.fit_text.is_none_or(|fit| fit.id.is_some())
            && !self.east_asian_layout.is_some_and(|layout| layout.combine == Some(true) && layout.id.is_none())
    }
    /// Clear direct formatting but keep what isn't "formatting" (links, revisions, character style
    /// is cleared too, as Clear Formatting does).
    pub fn cleared(&self) -> CharProps {
        CharProps {
            link: self.link.clone(),
            ins: self.ins,
            del: self.del,
            fmt_change: self.fmt_change.clone(),
            control: self.control,
            sdt: self.sdt.clone(),
            ..Default::default()
        }
    }
    /// Just the formatting: without the link, revision marks and tracked formatting change.
    pub fn formatting(&self) -> CharProps {
        CharProps { link: None, ins: None, del: None, fmt_change: None, control: None, sdt: Vec::new(), ..self.clone() }
    }
}

/// An alignment: `justify` spreads every line but the last to both edges; a paragraph's
/// `alignLast` and `justifyBy` say how its last line is aligned and how the lines are spread
/// (every line spread by character: `{"align": "justify", "alignLast": "justify", "justifyBy":
/// "character"}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    /// Alignment is logical (`Left` is the start edge, ISO 29500 `start`): the alignment as seen
    /// on the page, or the logical one for a visual choice, in a paragraph that reads right to
    /// left when `rtl` (Left and Right swap; the swap is its own inverse).
    pub fn visual(self, rtl: bool) -> Align {
        match self {
            Align::Left if rtl => Align::Right,
            Align::Right if rtl => Align::Left,
            a => a,
        }
    }
}

/// Line spacing: a multiple of the line, written as the number itself (`1.15`; 1 is single),
/// exactly so many points, `{"points": n}`, or at least so many, `{"atLeast": n}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineSpacing {
    /// Multiple of single spacing (1.0 = single, 1.15, 1.5, 2.0 = double).
    Multiple(f32),
    /// At least this many points.
    AtLeast(f32),
    /// Exactly this many points.
    Exactly(f32),
}

impl LineSpacing {
    /// The forms a line spacing is written in, for an error.
    pub const FORMS: &'static str =
        "a line spacing is a number of lines (1.15; 1 is single), {\"points\": n} (exactly n pt) or {\"atLeast\": n} (at least n pt)";

    /// The line spacing `v` writes, or why it is none.
    pub fn from_value(v: &serde_json::Value) -> Result<LineSpacing, String> {
        use serde_json::Value;
        let number = |n: &Value| n.as_f64().map(|n| n as f32).filter(|n| n.is_finite());
        let refused = || format!("{}, not {v}", Self::FORMS);
        match v {
            Value::Number(_) => number(v).map(LineSpacing::Multiple).ok_or_else(refused),
            Value::Object(members) if members.len() == 1 => match members.iter().next() {
                Some((key, n)) if key == "points" => number(n).map(LineSpacing::Exactly).ok_or_else(refused),
                Some((key, n)) if key == "atLeast" => number(n).map(LineSpacing::AtLeast).ok_or_else(refused),
                _ => Err(refused()),
            },
            _ => Err(refused()),
        }
    }

    /// The line spacing as it is written ([`LineSpacing::from_value`]).
    pub fn to_value(self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

impl Serialize for LineSpacing {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let (key, n) = match *self {
            LineSpacing::Multiple(n) => return s.serialize_f32(n),
            LineSpacing::Exactly(n) => ("points", n),
            LineSpacing::AtLeast(n) => ("atLeast", n),
        };
        let mut map = s.serialize_map(Some(1))?;
        map.serialize_entry(key, &n)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for LineSpacing {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        LineSpacing::from_value(&serde_json::Value::deserialize(d)?).map_err(D::Error::custom)
    }
}

impl Default for LineSpacing {
    fn default() -> Self {
        LineSpacing::Multiple(1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TabAlign {
    #[default]
    Left,
    Center,
    Right,
    Decimal,
    Bar,
    /// Clears an inherited stop at this position.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TabLeader {
    #[default]
    None,
    Dot,
    Hyphen,
    Underscore,
    MiddleDot,
}

impl TabLeader {
    pub fn char(self) -> Option<char> {
        match self {
            TabLeader::None => None,
            TabLeader::Dot => Some('.'),
            TabLeader::Hyphen => Some('-'),
            TabLeader::Underscore => Some('_'),
            TabLeader::MiddleDot => Some('·'),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabStop {
    /// Points from the paragraph's left indent origin (the text column's left edge).
    #[serde(rename = "position")]
    pub pos: f32,
    #[serde(default)]
    pub align: TabAlign,
    #[serde(default)]
    pub leader: TabLeader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BorderStyle {
    #[default]
    None,
    Single,
    Double,
    Dotted,
    Dashed,
    Thick,
    Triple,
    DotDash,
    /// A wavy line (`.docx` `wave`), named as the wavy underline is.
    Wavy,
    /// A double wavy line (`.docx` `doubleWave`), named as the double wavy underline is.
    WavyDouble,
    /// Two lines: from the top or the left of any edge, a thick one and a thin one (`.docx` `thinThickSmallGap`).
    ThinThick,
    /// The same two the other way round, the thin one first (`.docx` `thickThinSmallGap`).
    ThickThin,
    /// Three lines, a thick one between two thin ones (`.docx` `thinThickThinSmallGap`).
    ThinThickThin,
    /// Two lines, the thick one first: the thin one and the gap are half as wide (`.docx` `thinThickMediumGap`).
    ThinThickMediumGap,
    /// The same two the other way round (`.docx` `thickThinMediumGap`).
    ThickThinMediumGap,
    /// A thick line between two half as wide (`.docx` `thinThickThinMediumGap`).
    ThinThickThinMediumGap,
    /// Two fine lines, the thicker one first, the border's width apart (`.docx` `thinThickLargeGap`).
    ThinThickLargeGap,
    /// The same two the other way round (`.docx` `thickThinLargeGap`).
    ThickThinLargeGap,
    /// Three fine lines, the middle one thicker, the border's width apart (`.docx` `thinThickThinLargeGap`).
    ThinThickThinLargeGap,
    /// A raised edge: lighter on one side and darker on the other (`.docx` `threeDEmboss`).
    Emboss,
    /// A sunk edge: darker on one side and lighter on the other (`.docx` `threeDEngrave`).
    Engrave,
}

impl BorderStyle {
    pub const ALL: [BorderStyle; 21] = [
        BorderStyle::None,
        BorderStyle::Single,
        BorderStyle::Double,
        BorderStyle::Dotted,
        BorderStyle::Dashed,
        BorderStyle::Thick,
        BorderStyle::Triple,
        BorderStyle::DotDash,
        BorderStyle::Wavy,
        BorderStyle::WavyDouble,
        BorderStyle::ThinThick,
        BorderStyle::ThickThin,
        BorderStyle::ThinThickThin,
        BorderStyle::ThinThickMediumGap,
        BorderStyle::ThickThinMediumGap,
        BorderStyle::ThinThickThinMediumGap,
        BorderStyle::ThinThickLargeGap,
        BorderStyle::ThickThinLargeGap,
        BorderStyle::ThinThickThinLargeGap,
        BorderStyle::Emboss,
        BorderStyle::Engrave,
    ];
    /// Its name, as stored and as commands take it (`dotDash`, `wavy`, `wavyDouble`…).
    pub fn name(self) -> &'static str {
        match self {
            BorderStyle::None => "none",
            BorderStyle::Single => "single",
            BorderStyle::Double => "double",
            BorderStyle::Dotted => "dotted",
            BorderStyle::Dashed => "dashed",
            BorderStyle::Thick => "thick",
            BorderStyle::Triple => "triple",
            BorderStyle::DotDash => "dotDash",
            BorderStyle::Wavy => "wavy",
            BorderStyle::WavyDouble => "wavyDouble",
            BorderStyle::ThinThick => "thinThick",
            BorderStyle::ThickThin => "thickThin",
            BorderStyle::ThinThickThin => "thinThickThin",
            BorderStyle::ThinThickMediumGap => "thinThickMediumGap",
            BorderStyle::ThickThinMediumGap => "thickThinMediumGap",
            BorderStyle::ThinThickThinMediumGap => "thinThickThinMediumGap",
            BorderStyle::ThinThickLargeGap => "thinThickLargeGap",
            BorderStyle::ThickThinLargeGap => "thickThinLargeGap",
            BorderStyle::ThinThickThinLargeGap => "thinThickThinLargeGap",
            BorderStyle::Emboss => "emboss",
            BorderStyle::Engrave => "engrave",
        }
    }
    /// The border style named `name` ([`BorderStyle::name`]).
    pub fn parse(name: &str) -> Option<BorderStyle> {
        BorderStyle::ALL.into_iter().find(|b| b.name() == name)
    }
    pub fn ooxml(self) -> &'static str {
        match self {
            BorderStyle::None => "nil",
            BorderStyle::Single => "single",
            BorderStyle::Double => "double",
            BorderStyle::Dotted => "dotted",
            BorderStyle::Dashed => "dashed",
            BorderStyle::Thick => "thick",
            BorderStyle::Triple => "triple",
            BorderStyle::DotDash => "dotDash",
            BorderStyle::Wavy => "wave",
            BorderStyle::WavyDouble => "doubleWave",
            BorderStyle::ThinThick => "thinThickSmallGap",
            BorderStyle::ThickThin => "thickThinSmallGap",
            BorderStyle::ThinThickThin => "thinThickThinSmallGap",
            BorderStyle::ThinThickMediumGap => "thinThickMediumGap",
            BorderStyle::ThickThinMediumGap => "thickThinMediumGap",
            BorderStyle::ThinThickThinMediumGap => "thinThickThinMediumGap",
            BorderStyle::ThinThickLargeGap => "thinThickLargeGap",
            BorderStyle::ThickThinLargeGap => "thickThinLargeGap",
            BorderStyle::ThinThickThinLargeGap => "thinThickThinLargeGap",
            BorderStyle::Emboss => "threeDEmboss",
            BorderStyle::Engrave => "threeDEngrave",
        }
    }
    pub fn from_ooxml(s: &str) -> BorderStyle {
        match s {
            "nil" | "none" => BorderStyle::None,
            "double" => BorderStyle::Double,
            "dotted" => BorderStyle::Dotted,
            "dashed" | "dashSmallGap" => BorderStyle::Dashed,
            "thick" => BorderStyle::Thick,
            "triple" => BorderStyle::Triple,
            "dotDash" | "dotDotDash" => BorderStyle::DotDash,
            "wave" => BorderStyle::Wavy,
            "doubleWave" => BorderStyle::WavyDouble,
            "thinThickSmallGap" => BorderStyle::ThinThick,
            "thickThinSmallGap" => BorderStyle::ThickThin,
            "thinThickThinSmallGap" => BorderStyle::ThinThickThin,
            "thinThickMediumGap" => BorderStyle::ThinThickMediumGap,
            "thickThinMediumGap" => BorderStyle::ThickThinMediumGap,
            "thinThickThinMediumGap" => BorderStyle::ThinThickThinMediumGap,
            "thinThickLargeGap" => BorderStyle::ThinThickLargeGap,
            "thickThinLargeGap" => BorderStyle::ThickThinLargeGap,
            "thinThickThinLargeGap" => BorderStyle::ThinThickThinLargeGap,
            "threeDEmboss" => BorderStyle::Emboss,
            "threeDEngrave" => BorderStyle::Engrave,
            _ => BorderStyle::Single,
        }
    }
}

/// One border line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Border {
    pub style: BorderStyle,
    /// Line width, points.
    pub width: f32,
    /// The line's colour; left out: automatic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Distance from the text, points.
    pub space: f32,
    /// The `.docx` value beside `color` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_kept: Option<ColorKept>,
}

impl Border {
    pub fn single(width: f32) -> Border {
        Border { style: BorderStyle::Single, width, color: None, space: 0.0, color_kept: None }
    }
    /// The border with `color`.
    pub fn colored(self, color: impl Into<Color>) -> Border {
        Border { color: Some(color.into()), color_kept: None, ..self }
    }
    pub fn is_visible(&self) -> bool {
        self.style != BorderStyle::None && self.width > 0.0
    }
}

/// Borders on the four sides (plus inner borders for tables and runs of bordered paragraphs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Borders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<Border>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Border>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Border>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Border>,
    /// Between paragraphs / inside horizontal (tables).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub between: Option<Border>,
    /// Inside vertical (tables).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside_v: Option<Border>,
}

impl Borders {
    pub fn all(b: Border) -> Borders {
        Borders {
            top: Some(b.clone()),
            left: Some(b.clone()),
            bottom: Some(b.clone()),
            right: Some(b.clone()),
            between: Some(b.clone()),
            inside_v: Some(b),
        }
    }
    pub fn box_(b: Border) -> Borders {
        Borders { top: Some(b.clone()), left: Some(b.clone()), bottom: Some(b.clone()), right: Some(b), between: None, inside_v: None }
    }
    pub fn any_visible(&self) -> bool {
        [&self.top, &self.left, &self.bottom, &self.right, &self.between, &self.inside_v].into_iter().flatten().any(Border::is_visible)
    }
    /// Apply every `Some` side of `patch` on top of `self`.
    pub fn overlay(&mut self, patch: &Borders) {
        if patch.top.is_some() {
            self.top.clone_from(&patch.top);
        }
        if patch.left.is_some() {
            self.left.clone_from(&patch.left);
        }
        if patch.bottom.is_some() {
            self.bottom.clone_from(&patch.bottom);
        }
        if patch.right.is_some() {
            self.right.clone_from(&patch.right);
        }
        if patch.between.is_some() {
            self.between.clone_from(&patch.between);
        }
        if patch.inside_v.is_some() {
            self.inside_v.clone_from(&patch.inside_v);
        }
    }
}

/// A reference to a numbering definition and level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NumRef {
    /// `Numbering::nums` id; 0 removes numbering inherited from a style. Stored as `list`.
    #[serde(rename = "list")]
    pub num: u32,
    pub level: u8,
}

/// Paragraph formatting. `None` = inherit.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParaProps {
    /// Paragraph style id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// The alignment; `alignLast` and `justifyBy` go with it (a paragraph that sets `align`
    /// inherits neither of them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// A justified paragraph's last line (and a line before a break); left out: the start edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align_last: Option<AlignLast>,
    /// How a justified paragraph's lines are spread; left out: `space`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub justify_by: Option<JustifyBy>,
    /// Left indent, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_left: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_right: Option<f32>,
    /// First-line indent, points; negative = hanging. Stored as `indentFirstLine`.
    #[serde(rename = "indentFirstLine", skip_serializing_if = "Option::is_none")]
    pub indent_first: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after: Option<f32>,
    /// Space before in hundredths of a line; retained alongside the point value. Stored as lines
    /// (`1.5`).
    #[serde(with = "crate::stored::lines_opt", skip_serializing_if = "Option::is_none")]
    pub space_before_lines: Option<u32>,
    /// Space after in hundredths of a line; stored as lines.
    #[serde(with = "crate::stored::lines_opt", skip_serializing_if = "Option::is_none")]
    pub space_after_lines: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before_auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after_auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_spacing: Option<LineSpacing>,
    /// Ignore space before/after between paragraphs of the same style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual_spacing: Option<bool>,
    /// Stored as `keepWithNext`.
    #[serde(rename = "keepWithNext", skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    /// Stored as `keepLinesTogether`.
    #[serde(rename = "keepLinesTogether", skip_serializing_if = "Option::is_none")]
    pub keep_lines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_break_before: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widow_control: Option<bool>,
    /// 0..=8 = Level 1..9; 9 = body text. Stored as the level, 1 to 9, and 0 for body text
    /// (given to override a style's level) ([`crate::stored::outline_level`]).
    #[serde(with = "crate::stored::outline_level", skip_serializing_if = "Option::is_none")]
    pub outline_level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbering: Option<NumRef>,
    /// Tab stops (replaces the inherited list; `TabAlign::Clear` stops remove inherited ones).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<TabStop>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
    /// Not hyphenated (`w:suppressAutoHyphens`), stored as `hyphenate: false`.
    #[serde(rename = "hyphenate", with = "crate::stored::not_opt", skip_serializing_if = "Option::is_none")]
    pub suppress_hyphens: Option<bool>,
    /// Left out of line numbering (`w:suppressLineNumbers`), stored as `lineNumbers: false`.
    #[serde(rename = "lineNumbers", with = "crate::stored::not_opt", skip_serializing_if = "Option::is_none")]
    pub suppress_line_numbers: Option<bool>,
    /// Runs right to left (`w:bidi`), stored as `rightToLeft`.
    #[serde(rename = "rightToLeft", skip_serializing_if = "Option::is_none")]
    pub bidi: Option<bool>,
    /// Drop cap: lines to drop (0 = none) — applies to the first character(s).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap: Option<u8>,
    /// The drop cap's distance from the text beside it (`w:framePr/@w:hSpace`), points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_space: Option<f32>,
    /// The exact height of the drop cap's line (`w:spacing/@w:line` of its frame), points: the text
    /// whose lines start above its bottom stands beside the letter. Unset: as high as its lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_height: Option<f32>,
    /// The space above the line of a drop cap with a height of its own, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_space_before: Option<f32>,
    /// How far from the text's edge a drop cap stands, points, or one in the margin with no room there
    /// from the paper's edge. Unset: where its paragraph's first line starts, or at the paper's edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_indent: Option<f32>,
    /// The drop cap stands in the margin, beside the text, which keeps its own edge
    /// (`w:framePr/@w:dropCap="margin"`). Unset = off: the text starts beside the letter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_in_margin: Option<bool>,
    /// Asian typography (`w:kinsoku`): East Asian line-breaking rules — no line starts with
    /// closing punctuation such as 、。」 or ends with opening punctuation such as 「（.
    /// Unset = on.
    /// Stored as `eastAsianLineBreak`.
    #[serde(rename = "eastAsianLineBreak", skip_serializing_if = "Option::is_none")]
    pub kinsoku: Option<bool>,
    /// `w:wordWrap`: Latin words wrap whole; `false` lets them break at any character (Word's
    /// "Allow Latin text to wrap in the middle of a word"). Unset = on. Stored as the shared
    /// paragraph's `latinLineBreak`, its opposite (`true`: Latin words break anywhere).
    #[serde(rename = "latinLineBreak", with = "crate::stored::not_opt", skip_serializing_if = "Option::is_none")]
    pub word_wrap: Option<bool>,
    /// `w:overflowPunct`: punctuation may hang past the line end. Unset = on. Stored as
    /// `hangingPunctuation`.
    #[serde(rename = "hangingPunctuation", skip_serializing_if = "Option::is_none")]
    pub overflow_punct: Option<bool>,
    /// `w:topLinePunct`: compress punctuation at the start of a line. Unset = off. Stored as
    /// `compressLineStartPunctuation`.
    #[serde(rename = "compressLineStartPunctuation", skip_serializing_if = "Option::is_none")]
    pub top_line_punct: Option<bool>,
    /// `w:autoSpaceDE`: automatic space between Asian and Latin text. Unset = on. Stored as
    /// `spaceEastAsianLatin`.
    #[serde(rename = "spaceEastAsianLatin", skip_serializing_if = "Option::is_none")]
    pub auto_space_de: Option<bool>,
    /// `w:autoSpaceDN`: automatic space between Asian text and numbers. Unset = on. Stored as
    /// `spaceEastAsianDigits`.
    #[serde(rename = "spaceEastAsianDigits", skip_serializing_if = "Option::is_none")]
    pub auto_space_dn: Option<bool>,
    /// `w:adjustRightInd`: the right indent follows the document grid's character pitch. Unset = on.
    /// Stored as `rightIndentToGrid`.
    #[serde(rename = "rightIndentToGrid", skip_serializing_if = "Option::is_none")]
    pub adjust_right_ind: Option<bool>,
    /// `w:snapToGrid`: lines snap to the section's document grid. Unset = on. Kept for round trip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_to_grid: Option<bool>,
    /// `w:textAlignment`: how characters of different heights line up on a line (`top`, `center`,
    /// `baseline`, `bottom` or `auto`, by their baselines as well).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_alignment: Option<String>,
    /// The `.docx` value beside `shading` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading_kept: Option<ColorKept>,
    /// The paragraph's id (`w14:paraId`, below 0x80000000), not formatting: kept from the file,
    /// written while unique in the package (a copy made by splitting or pasting gets a fresh one).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "paragraphId")]
    pub para_id: Option<u32>,
    /// Tracked change of the list numbering (`w:numberingChange`), stored as `numberingChange`.
    #[serde(rename = "numberingChange", skip_serializing_if = "Option::is_none")]
    pub num_change: Option<Box<NumChange>>,
    /// Tracked formatting change (`w:pPrChange`): the paragraph properties before it.
    #[serde(rename = "formatChange", skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<ParaProps>>>,
    /// The paragraph opens or closes a content control (`w:sdt` around paragraphs) with these marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<ControlMarks>,
}

impl ParaProps {
    pub fn overlay(&mut self, patch: &ParaProps) {
        // `align`, `alignLast` and `justifyBy` are one setting: a patch that sets `align` sets
        // all three.
        if patch.align.is_some() {
            self.align = patch.align;
            self.align_last = patch.align_last;
            self.justify_by = patch.justify_by;
        }
        overlay_fields!(self, patch; style, align_last, justify_by, indent_left, indent_right, indent_first, space_before, space_after,
            space_before_lines, space_after_lines, space_before_auto, space_after_auto, line_spacing,
            contextual_spacing, keep_next, keep_lines, page_break_before, widow_control, outline_level, numbering, tabs, shading, borders,
            suppress_hyphens, suppress_line_numbers, bidi, drop_cap, drop_cap_space, drop_cap_height, drop_cap_space_before, drop_cap_indent, drop_cap_in_margin, kinsoku, word_wrap, overflow_punct, top_line_punct, auto_space_de, auto_space_dn,
            adjust_right_ind, snap_to_grid, text_alignment);
        if patch.shading.is_some() {
            self.shading_kept = patch.shading_kept.clone();
        }
    }
    pub fn overlaid(mut self, patch: &ParaProps) -> ParaProps {
        self.overlay(patch);
        self
    }
    /// Sets the alignment alone: the last line and the means of justifying go back to their
    /// defaults.
    pub fn set_align(&mut self, align: Align) {
        self.align = Some(align);
        self.align_last = None;
        self.justify_by = None;
    }
    /// Takes away the drop cap, and all that says where its letter stands.
    pub fn clear_drop_cap(&mut self) {
        self.drop_cap = None;
        self.drop_cap_space = None;
        self.drop_cap_height = None;
        self.drop_cap_space_before = None;
        self.drop_cap_indent = None;
        self.drop_cap_in_margin = None;
    }
    /// The drop cap is as high as its lines and starts where its paragraph does: what was measured for a
    /// letter of another height is no longer its.
    pub fn plain_drop_cap(&mut self) {
        self.drop_cap_height = None;
        self.drop_cap_space_before = None;
        self.drop_cap_indent = None;
    }
    pub fn is_empty(&self) -> bool {
        *self == ParaProps::default()
    }
    /// Just the formatting: without the tracked changes.
    pub fn formatting(&self) -> ParaProps {
        ParaProps { num_change: None, fmt_change: None, para_id: None, control: None, ..self.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Which way a table cell's text runs (`w:textDirection`, ECMA-376 §17.4.72).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextDirection {
    /// Left to right, lines stacking downwards.
    #[default]
    Horizontal,
    /// Turned 90° clockwise: lines read top to bottom and stack from right to left (`tbRl`).
    Down,
    /// Turned 90° counter-clockwise: lines read bottom to top and stack from left to right (`btLr`).
    Up,
}

impl TextDirection {
    /// The direction an OOXML `ST_TextDirection` value names (transitional and strict names).
    /// The East Asian vertical layouts turn like `Down`; unknown values are horizontal.
    pub fn from_ooxml(v: &str) -> TextDirection {
        match v {
            "tbRl" | "tbRlV" | "tbLrV" | "rl" | "rlV" | "lrV" => TextDirection::Down,
            "btLr" | "lr" => TextDirection::Up,
            _ => TextDirection::Horizontal,
        }
    }
    /// The transitional OOXML name.
    pub fn ooxml(self) -> &'static str {
        match self {
            TextDirection::Horizontal => "lrTb",
            TextDirection::Down => "tbRl",
            TextDirection::Up => "btLr",
        }
    }
    /// The Text Direction button's cycle: horizontal → down → up → horizontal.
    pub fn next(self) -> TextDirection {
        match self {
            TextDirection::Horizontal => TextDirection::Down,
            TextDirection::Down => TextDirection::Up,
            TextDirection::Up => TextDirection::Horizontal,
        }
    }
    pub fn is_turned(self) -> bool {
        self != TextDirection::Horizontal
    }
    pub fn is_horizontal(&self) -> bool {
        *self == TextDirection::Horizontal
    }
}

/// Table-wide properties. Stored with its preferred width as one member, `width`: a number of
/// points or `{"share"}`, a fraction of the text column ([`crate::stored::width`]).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(remote = "Self", default, rename_all = "camelCase")]
pub struct TableProps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Preferred width: points (`Some`) or automatic (`None`).
    #[serde(skip)]
    pub width: Option<f32>,
    /// Preferred width as a percentage of the text column (overrides `width`).
    #[serde(skip)]
    pub width_pct: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// Indent from the left margin, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
    /// Default cell insets, the text's distance from the cell's edges (top, left, bottom, right), points;
    /// stored as `office.Sides`.
    #[serde(with = "crate::stored::insets_opt", skip_serializing_if = "Option::is_none")]
    pub cell_insets: Option<[f32; 4]>,
    /// Spacing between cells (`w:tblCellSpacing`, as stored: half the gap between cells), points. At 0
    /// the cells touch, each with all of its borders; unset, they share them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_spacing: Option<f32>,
    /// Fixed column widths (no auto-fit).
    pub fixed: bool,
    /// Table style options: header row, total row, banded rows, first column, last column,
    /// banded columns; stored as the table's own members (`headerRow`, `totalRow`, …).
    #[serde(flatten)]
    pub look: TableLook,
    /// The table's fill, stored as `fill` (as a table style's regions name it).
    #[serde(rename = "fill", skip_serializing_if = "Option::is_none")]
    pub shading: Option<Color>,
    /// Alternative text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// The `.docx` value beside `shading` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading_kept: Option<ColorKept>,
    /// Floating placement (`w:tblpPr`); `None` for a table in the text flow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub float: Option<TableFloat>,
    /// Tracked formatting change (`w:tblPrChange`).
    #[serde(rename = "formatChange", skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<TableProps>>>,
}

/// Where a floating table sits; the text after it wraps around it.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableFloat {
    /// What `x` is measured from: the column (`Column`), the margin or the page; stored as
    /// `horizontalFrom`.
    #[serde(rename = "horizontalFrom")]
    pub h_rel: crate::para::Anchor,
    /// What `y` is measured from: the text where the table stands (`Paragraph`), the margin or
    /// the page; stored as `verticalFrom`.
    #[serde(rename = "verticalFrom")]
    pub v_rel: crate::para::Anchor,
    /// Offsets, points (used when the matching alignment is `None`).
    pub x: f32,
    pub y: f32,
    #[serde(rename = "horizontalAlign", skip_serializing_if = "Option::is_none")]
    pub h_align: Option<crate::para::FloatAlign>,
    #[serde(rename = "verticalAlign", skip_serializing_if = "Option::is_none")]
    pub v_align: Option<crate::para::FloatAlign>,
    /// Distance from surrounding text: left, top, right, bottom (points); stored as
    /// `wrapDistance`, an `office.Sides`.
    #[serde(rename = "wrapDistance", with = "crate::stored::sides")]
    pub dist: [f32; 4],
    /// Whether it may overlap other floating tables (`w:tblOverlap`); Word's default is yes.
    pub overlap: bool,
}

impl TableFloat {
    /// The distances from text, finite and clamped (left, top, right, bottom).
    pub fn dist_from_text(&self) -> [f32; 4] {
        self.dist.map(|v| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableLook {
    pub header_row: bool,
    pub total_row: bool,
    pub banded_rows: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub banded_columns: bool,
}

impl Default for TableLook {
    fn default() -> Self {
        TableLook { header_row: true, total_row: false, banded_rows: true, first_column: true, last_column: false, banded_columns: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum HeightRule {
    #[default]
    Auto,
    AtLeast,
    Exact,
}

/// A row's properties. Stored with its height as one member, `height`: `{"points"}` (exactly),
/// `{"atLeast"}` or left out (automatic), as a paragraph's line spacing is; `repeatHeader` (repeat
/// at the top of each page) and `allowSplit` (false: kept on one page) ([`crate::stored::row`]).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(remote = "Self", default, rename_all = "camelCase")]
pub struct RowProps {
    /// Points (meaning depends on `height_rule`).
    #[serde(skip)]
    pub height: Option<f32>,
    #[serde(skip)]
    pub height_rule: HeightRule,
    /// Repeat as a header row at the top of each page.
    #[serde(skip)]
    pub header: bool,
    /// Don't let the row break across pages.
    #[serde(skip)]
    pub cant_split: bool,
    /// Grid columns left empty before the row's first cell and after its last.
    #[serde(skip_serializing_if = "is_zero")]
    pub columns_before: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub columns_after: usize,
    /// The row's id (`w14:paraId` on `w:tr`), as [`ParaProps::para_id`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "paragraphId")]
    pub para_id: Option<u32>,
    /// The row's table property exceptions (`w:tblPrEx`: borders, cell margins, shading… that
    /// differ from the table's for this row), kept as their XML for round trip; layout does not
    /// apply them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exceptions: Option<String>,
    /// Tracked formatting change (`w:trPrChange`).
    #[serde(rename = "formatChange", skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<RowProps>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VMerge {
    #[default]
    None,
    /// First cell of a vertically merged range.
    Restart,
    /// Continues the merge from the cell above.
    Continue,
}

/// A cell's properties. Stored with its preferred width as one member, `width`: a number of points
/// or `{"share"}`, a fraction of the table's ([`crate::stored::width`]), and `wrap: false` for a
/// cell whose text does not wrap.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(remote = "Self", default, rename_all = "camelCase")]
pub struct CellProps {
    /// Preferred width, points.
    #[serde(skip)]
    pub width: Option<f32>,
    /// Preferred width as a percentage of the table's (`w:tcW w:type="pct"`).
    #[serde(skip)]
    pub width_pct: Option<f32>,
    /// Number of grid columns spanned (1 = no horizontal merge). Stored as `columnSpan`.
    #[serde(rename = "columnSpan")]
    pub span: u32,
    pub vmerge: VMerge,
    /// The cell's fill, stored as `fill` (as a table style's regions name it).
    #[serde(rename = "fill", skip_serializing_if = "Option::is_none")]
    pub shading: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
    pub vertical_align: VAlign,
    /// The file states the vertical alignment `top` (the default) explicitly: an explicit top
    /// overrides a table style's alignment, so it is written back while `verticalAlign` is top.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub vertical_align_set: bool,
    /// The cell's insets, its text's distance from its edges (top, left, bottom, right), points;
    /// stored as `office.Sides`.
    #[serde(with = "crate::stored::insets_opt", skip_serializing_if = "Option::is_none")]
    pub insets: Option<[f32; 4]>,
    /// Which way the cell's text runs.
    pub text_direction: TextDirection,
    /// The cell's text does not wrap; stored as `wrap: false`.
    #[serde(skip)]
    pub no_wrap: bool,
    /// The `.docx` value beside `shading` that the colour does not give back ([`ColorKept`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading_kept: Option<ColorKept>,
    /// Tracked formatting change (`w:tcPrChange`).
    #[serde(rename = "formatChange", skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<CellProps>>>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_hex() {
        assert_eq!(Rgb(255, 0, 16).hex(), "FF0010");
        assert_eq!(Rgb::parse("#FF0010"), Some(Rgb(255, 0, 16)));
        assert_eq!(Rgb::parse("zzzzzz"), None);
        assert_eq!(Rgb::parse("é1234"), None);
    }

    #[test]
    fn overlay_keeps_unset() {
        let base = CharProps { bold: Some(true), size: Some(12.0), ..Default::default() };
        let patch = CharProps { size: Some(14.0), italic: Some(true), ..Default::default() };
        let r = base.overlaid(&patch);
        assert_eq!(r.bold, Some(true));
        assert_eq!(r.size, Some(14.0));
        assert_eq!(r.italic, Some(true));
    }

    #[test]
    fn borders_overlay_per_side() {
        let thin = Border::single(0.5);
        let thick = Border::single(2.0);
        let nil = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0, color_kept: None };
        let mut b = Borders::all(thin.clone());
        b.overlay(&Borders { top: Some(thick.clone()), ..Default::default() });
        assert_eq!(b.top, Some(thick));
        assert_eq!(b.bottom, Some(thin.clone()));
        b.overlay(&Borders::box_(nil.clone()));
        assert_eq!(b.left, Some(nil.clone())); // explicit nil overrides that side
        assert_eq!(b.between, Some(thin)); // untouched sides survive
        b.overlay(&Borders::default());
        assert_eq!(b.left, Some(nil)); // empty patch changes nothing
    }

    #[test]
    fn ooxml_names_round_trip() {
        for u in Underline::ALL {
            assert_eq!(Underline::from_ooxml(u.ooxml()), u);
        }
        for h in Highlight::ALL {
            assert_eq!(Highlight::from_ooxml(h.ooxml()), h);
        }
    }

    #[test]
    fn text_direction_names() {
        let mut d = TextDirection::Horizontal;
        for _ in 0..3 {
            assert_eq!(TextDirection::from_ooxml(d.ooxml()), d);
            d = d.next();
        }
        assert_eq!(d, TextDirection::Horizontal, "the button cycles through three directions");
        // Strict names, East Asian vertical layouts and junk.
        assert_eq!(TextDirection::from_ooxml("rl"), TextDirection::Down);
        assert_eq!(TextDirection::from_ooxml("lr"), TextDirection::Up);
        assert_eq!(TextDirection::from_ooxml("tbRlV"), TextDirection::Down);
        assert_eq!(TextDirection::from_ooxml("tb"), TextDirection::Horizontal);
        assert_eq!(TextDirection::from_ooxml("lrTbV"), TextDirection::Horizontal);
        assert_eq!(TextDirection::from_ooxml("é?"), TextDirection::Horizontal);
    }

    #[test]
    fn props_serde_skip_none() {
        let p = CharProps { bold: Some(true), ..Default::default() };
        let s = serde_json::to_string(&p).unwrap();
        assert_eq!(s, r#"{"bold":true}"#);
        let back: CharProps = serde_json::from_str(&s).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn colours_read_as_rrggbb_and_as_written() {
        let rgb = |v: serde_json::Value| serde_json::from_value::<Rgb>(v).ok();
        assert_eq!(rgb(serde_json::json!("C00000")), Some(Rgb(0xC0, 0, 0)));
        assert_eq!(rgb(serde_json::json!("#00ff10")), Some(Rgb(0, 0xFF, 0x10)));
        assert_eq!(rgb(serde_json::json!([1, 2, 3])), Some(Rgb(1, 2, 3)));
        assert_eq!(rgb(serde_json::json!([1, 2])), None);
        assert_eq!(rgb(serde_json::json!("red")), None);
        // A stored colour is the shared colour: an automatic one, an RGB one, a theme one.
        let color = |v: serde_json::Value| serde_json::from_value::<Color>(v).ok();
        assert_eq!(color(serde_json::json!({"auto": true})), Some(Color::auto()));
        assert_eq!(color(serde_json::json!({"rgb": "#C00000"})), Some(Color::from(Rgb(0xC0, 0, 0))));
        for c in [Color::auto(), Color::from(Rgb(9, 8, 7)), crate::color::theme_color(crate::color::SchemeSlot::Accent1, Some(0x99), None)] {
            assert_eq!(color(serde_json::to_value(&c).unwrap()), Some(c), "what is written reads back");
        }
    }
}
