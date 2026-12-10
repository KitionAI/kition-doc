//! The stored form of the model's values where it is not the field's own number or shape (Kition
//! platform rules M28 and M29): every length a document stores is in points, every ratio a
//! fraction (1 is 100 %), and a pair of values of different meanings an object, not an array.
//!
//! The model keeps some numbers in the unit its file formats and layout count in (a character
//! scale in percent, paragraph spacing in hundredths of a line, a document grid's pitch in
//! twentieths of a point); these `serde` adapters convert at the JSON boundary, so the stored
//! value, what `inspect` reports and what commands take is one form. A ratio is rounded to
//! 1/100000, the precision OOXML holds, so a value read from a file and written back is the same.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A ratio rounded to 1/100000.
fn ratio(x: f64) -> f64 {
    (x * 100_000.0).round() / 100_000.0
}

/// A percentage (the model's) as a fraction.
fn fraction_of(percent: f32) -> f64 {
    ratio(f64::from(percent) / 100.0)
}

/// A fraction back as a percentage, to 1/10000 of a percent.
fn percent_of(fraction: f64) -> f32 {
    ((fraction * 1_000_000.0).round() / 10_000.0) as f32
}

/// An sRGB colour stored as the shared colour (`kdm.Color`) it is, `{"rgb": "#RRGGBB"}`; read back
/// only from that form.
pub mod rgb_color {
    use super::*;
    use crate::color::{Color, ColorBase};
    use serde::de::Error as _;

    pub fn serialize<S: Serializer>(c: &crate::props::Rgb, s: S) -> Result<S::Ok, S::Error> {
        Color::from(*c).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<crate::props::Rgb, D::Error> {
        let c = Color::deserialize(d)?;
        match c.base {
            ColorBase::Rgb(rgb) if c.alpha.is_none() && c.mods.is_empty() => Ok(rgb.into()),
            _ => Err(D::Error::custom("this colour is an sRGB colour, `{\"rgb\": \"#RRGGBB\"}`")),
        }
    }
}

/// A rectangle the model holds as `[x, y, width, height]` (points), stored as a frame
/// `{x, y, width, height}`.
pub mod rect_frame {
    use super::*;

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    }

    pub fn serialize<S: Serializer>(r: &[f32; 4], s: S) -> Result<S::Ok, S::Error> {
        Frame { x: r[0], y: r[1], width: r[2], height: r[3] }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 4], D::Error> {
        let f = Frame::deserialize(d)?;
        Ok([f.x, f.y, f.width, f.height])
    }
}

/// Four sides stored as the shared `office.Sides`, `{left, top, right, bottom}` in points, never
/// an array whose order a reader must know (an array is refused). A side left out is 0.
#[derive(Serialize)]
struct Sides {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl<'de> Deserialize<'de> for Sides {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Sides, D::Error> {
        use serde::de::Error as _;
        // A map only: a struct's derived reading would take an array too.
        let members = std::collections::BTreeMap::<String, f32>::deserialize(d)
            .map_err(|e| D::Error::custom(format!("four sides are {{\"left\", \"top\", \"right\", \"bottom\"}} in points: {e}")))?;
        if let Some(name) = members.keys().find(|k| !matches!(k.as_str(), "left" | "top" | "right" | "bottom")) {
            return Err(D::Error::custom(format!("four sides have no member `{name}`: {{\"left\", \"top\", \"right\", \"bottom\"}}")));
        }
        let side = |name: &str| members.get(name).copied().unwrap_or(0.0);
        Ok(Sides { left: side("left"), top: side("top"), right: side("right"), bottom: side("bottom") })
    }
}

/// Four sides the model holds as `[left, top, right, bottom]` (the order the drawing layer counts
/// in), stored as `office.Sides`.
pub mod sides {
    use super::*;

    pub fn serialize<S: Serializer>(v: &[f32; 4], s: S) -> Result<S::Ok, S::Error> {
        Sides { left: v[0], top: v[1], right: v[2], bottom: v[3] }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 4], D::Error> {
        let v = Sides::deserialize(d)?;
        Ok([v.left, v.top, v.right, v.bottom])
    }
}

/// A table's or a cell's insets, which the model holds as `[top, left, bottom, right]` (the order
/// a table's cell margins are counted in), stored as `office.Sides`.
pub mod insets_opt {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Option<[f32; 4]>, s: S) -> Result<S::Ok, S::Error> {
        v.map(|[top, left, bottom, right]| Sides { left, top, right, bottom }).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f32; 4]>, D::Error> {
        Ok(Option::<Sides>::deserialize(d)?.map(|v| [v.top, v.left, v.bottom, v.right]))
    }
}

/// A percentage stored as a fraction (`Some(90.0)` is `0.9`).
pub mod fraction {
    use super::*;

    pub fn serialize<S: Serializer>(value: &f32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(fraction_of(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
        Ok(percent_of(f64::deserialize(d)?))
    }
}

/// An optional percentage stored as a fraction.
pub mod fraction_opt {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Option<f32>, s: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => s.serialize_f64(fraction_of(*v)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.map(percent_of))
    }
}

/// Paragraph spacing in hundredths of a line (the model's) stored as lines (`150` is `1.5`).
pub mod lines_opt {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Option<u32>, s: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => s.serialize_f64(f64::from(*v) / 100.0),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.map(|lines| (lines * 100.0).round().clamp(0.0, f64::from(u32::MAX)) as u32))
    }
}

/// A whole number of `1 / PER` points (the model's) stored as points.
fn points_of<const PER: i32>(value: i32) -> f64 {
    f64::from(value) / f64::from(PER)
}

fn units_of<const PER: i32>(points: f64) -> i32 {
    (points * f64::from(PER)).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// A length in twentieths of a point (the model's) stored as points (`480` is `24`).
pub mod twips_opt {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Option<i32>, s: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => s.serialize_f64(points_of::<20>(*v)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.map(units_of::<20>))
    }
}

/// A length in 1/4096 of a point (the model's) stored as points (`-12` is `-0.0029296875`).
pub mod q4096_opt {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Option<i32>, s: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => s.serialize_f64(points_of::<4096>(*v)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.map(units_of::<4096>))
    }
}

/// A list's start overrides (level, start) stored as `[{"level", "start"}]`.
pub mod level_starts {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct LevelStart {
        level: u8,
        start: u32,
    }

    pub fn serialize<S: Serializer>(value: &[(u8, u32)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(value.iter().map(|(level, start)| LevelStart { level: *level, start: *start }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u8, u32)>, D::Error> {
        Ok(Vec::<LevelStart>::deserialize(d)?.into_iter().map(|o| (o.level, o.start)).collect())
    }
}

/// A list's own level definitions (level, definition) stored as `[{"level", "definition"}]`.
pub mod level_definitions {
    use super::*;
    use crate::numbering::Level;

    #[derive(Serialize)]
    struct Out<'a> {
        level: u8,
        definition: &'a Level,
    }

    #[derive(Deserialize)]
    struct In {
        level: u8,
        definition: Level,
    }

    pub fn serialize<S: Serializer>(value: &[(u8, Level)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(value.iter().map(|(level, definition)| Out { level: *level, definition }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u8, Level)>, D::Error> {
        Ok(Vec::<In>::deserialize(d)?.into_iter().map(|o| (o.level, o.definition)).collect())
    }
}

/// A section's unequal columns (width, space after, points) stored as
/// `[{"width", "spaceAfter"}]` (two lengths of different meanings); a space of 0 is left out.
pub mod column_widths {
    use super::*;

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Column {
        width: f32,
        #[serde(default, skip_serializing_if = "is_zero")]
        space_after: f32,
    }

    fn is_zero(v: &f32) -> bool {
        *v == 0.0
    }

    pub fn serialize<S: Serializer>(value: &[(f32, f32)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(value.iter().map(|(width, space_after)| Column { width: *width, space_after: *space_after }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(f32, f32)>, D::Error> {
        Ok(Vec::<Column>::deserialize(d)?.into_iter().map(|c| (c.width, c.space_after)).collect())
    }
}

/// A connector end glued to object `id` at its connection site `site` (KitDrawing DR25), stored as
/// `{"id", "site"}`.
pub mod glued_opt {
    use super::*;

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Glued {
        #[serde(with = "shape_id")]
        id: u32,
        site: u32,
    }

    pub fn serialize<S: Serializer>(value: &Option<(u32, u32)>, s: S) -> Result<S::Ok, S::Error> {
        match value {
            Some((id, site)) => Glued { id: *id, site: *site }.serialize(s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(u32, u32)>, D::Error> {
        Ok(Option::<Glued>::deserialize(d)?.map(|g| (g.id, g.site)))
    }
}

/// A paragraph's outline level as stored: the level, 1 to 9, or 0 for body text (no level; given to
/// override a style's). The model keeps a `.docx`'s 0 to 8 for the levels and 9 for body text.
pub mod outline_level {
    use super::*;
    use serde::de::Error as _;

    pub fn serialize<S: Serializer>(v: &Option<u8>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(level) if *level < 9 => s.serialize_u8(level + 1),
            Some(_) => s.serialize_u8(0),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
        match Option::<u8>::deserialize(d)? {
            None => Ok(None),
            Some(0) => Ok(Some(9)),
            Some(level @ 1..=9) => Ok(Some(level - 1)),
            Some(other) => Err(D::Error::custom(format!("an outline level is 1 to 9, or 0 for body text; got {other}"))),
        }
    }
}

/// [`not_opt`] for a resolved switch (always given).
pub mod not {
    use super::*;

    pub fn serialize<S: Serializer>(v: &bool, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bool(!v)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
        Ok(!bool::deserialize(d)?)
    }
}

/// A switch the model keeps the way a file says it (`w:suppressAutoHyphens`, `w:wordWrap`), stored
/// as its opposite under the name of what it turns on (`hyphenate: false`).
pub mod not_opt {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Option<bool>, s: S) -> Result<S::Ok, S::Error> {
        v.map(|on| !on).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
        Ok(Option::<bool>::deserialize(d)?.map(|on| !on))
    }
}

/// Which script's font the characters several scripts share take, stored as a word: `eastAsian`,
/// `complexScript` or `default` (the model keeps a `.docx`'s `eastAsia`, `cs`, `default`).
pub mod font_hint {
    use super::*;
    use serde::de::Error as _;

    const WORDS: [(&str, &str); 3] = [("eastAsia", "eastAsian"), ("cs", "complexScript"), ("default", "default")];

    pub fn serialize<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        match v.as_deref() {
            Some(hint) => s.serialize_str(WORDS.iter().find(|(file, _)| *file == hint).map_or(hint, |(_, word)| word)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let Some(word) = Option::<String>::deserialize(d)? else { return Ok(None) };
        WORDS
            .iter()
            .find(|(_, w)| *w == word)
            .map(|(file, _)| Some((*file).to_owned()))
            .ok_or_else(|| D::Error::custom(format!("a font hint is eastAsian, complexScript or default; got `{word}`")))
    }
}

/// A drawing object's number (the model's `uid`, a `.docx`'s `wp:docPr/@id`) stored as its id,
/// `"shape:<n>"` ([`crate::ids::shape`]); a bare number is refused.
pub mod shape_id {
    use super::*;
    use serde::de::Error as _;

    pub fn serialize<S: Serializer>(uid: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::ids::shape(*uid))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let id = String::deserialize(d)?;
        crate::ids::parse_shape(&id)
            .ok_or_else(|| D::Error::custom(format!("a drawing object's id is \"shape:<n>\", such as \"shape:5\"; got `{id}`")))
    }
}

/// An equation's number stored as its id, `"equation:<n>"` ([`crate::ids::equation`]).
pub mod equation_id {
    use super::*;
    use serde::de::Error as _;

    pub fn serialize<S: Serializer>(uid: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::ids::equation(*uid))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let id = String::deserialize(d)?;
        crate::ids::parse_equation(&id)
            .ok_or_else(|| D::Error::custom(format!("an equation's id is \"equation:<n>\", such as \"equation:1000001\"; got `{id}`")))
    }
}

/// A preferred width as stored: a number of points, or `{"share"}`, a fraction of what it is a
/// share of (the model's percentage). The model's share wins over its points, as layout reads them.
pub mod width {
    use super::*;

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Share {
        share: f64,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(untagged, expecting = "a width is a number of points or {\"share\": a fraction}")]
    pub(crate) enum Width {
        Points(f32),
        Share(Share),
    }

    pub(crate) fn of(points: Option<f32>, percent: Option<f32>) -> Option<Width> {
        match (percent, points) {
            (Some(p), _) => Some(Width::Share(Share { share: fraction_of(p) })),
            (None, Some(w)) => Some(Width::Points(w)),
            (None, None) => None,
        }
    }

    /// The model's (points, percentage).
    pub(crate) fn split(w: Option<Width>) -> (Option<f32>, Option<f32>) {
        match w {
            Some(Width::Points(w)) => (Some(w), None),
            Some(Width::Share(s)) => (None, Some(percent_of(s.share))),
            None => (None, None),
        }
    }
}

/// A row's height as stored: `{"points"}` (exactly), `{"atLeast"}`, or left out (automatic).
pub mod row_height {
    use super::*;
    use crate::props::HeightRule;

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct Height {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_least: Option<f32>,
    }

    pub(crate) fn of(height: Option<f32>, rule: HeightRule) -> Option<Height> {
        match (height, rule) {
            (Some(h), HeightRule::Exact) => Some(Height { points: Some(h), at_least: None }),
            (Some(h), HeightRule::AtLeast) => Some(Height { points: None, at_least: Some(h) }),
            _ => None,
        }
    }

    pub(crate) fn split<E: serde::de::Error>(h: Option<Height>) -> Result<(Option<f32>, HeightRule), E> {
        match h {
            None => Ok((None, HeightRule::Auto)),
            Some(Height { points: Some(h), at_least: None }) => Ok((Some(h), HeightRule::Exact)),
            Some(Height { points: None, at_least: Some(h) }) => Ok((Some(h), HeightRule::AtLeast)),
            Some(_) => Err(E::custom("a row's height is {\"points\"} (exactly) or {\"atLeast\"}; left out, automatic")),
        }
    }
}

fn is_true(v: &bool) -> bool {
    *v
}

fn yes() -> bool {
    true
}

/// [`crate::props::TableProps`] as stored.
mod table_props {
    use super::*;
    use crate::props::TableProps;

    #[derive(Serialize)]
    struct Out<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<width::Width>,
        #[serde(flatten, serialize_with = "rest")]
        rest: &'a TableProps,
    }

    fn rest<S: Serializer>(v: &&TableProps, s: S) -> Result<S::Ok, S::Error> {
        TableProps::serialize(v, s)
    }

    #[derive(Deserialize)]
    struct In {
        #[serde(default)]
        width: Option<width::Width>,
        #[serde(flatten, with = "TableProps")]
        rest: TableProps,
    }

    impl Serialize for TableProps {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            Out { width: width::of(self.width, self.width_pct), rest: self }.serialize(s)
        }
    }

    impl<'de> Deserialize<'de> for TableProps {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<TableProps, D::Error> {
            let In { width, mut rest } = In::deserialize(d)?;
            (rest.width, rest.width_pct) = width::split(width);
            Ok(rest)
        }
    }
}

/// [`crate::props::CellProps`] as stored.
mod cell_props {
    use super::*;
    use crate::props::CellProps;

    #[derive(Serialize)]
    struct Out<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<width::Width>,
        #[serde(flatten, serialize_with = "rest")]
        rest: &'a CellProps,
        #[serde(skip_serializing_if = "is_true")]
        wrap: bool,
    }

    fn rest<S: Serializer>(v: &&CellProps, s: S) -> Result<S::Ok, S::Error> {
        CellProps::serialize(v, s)
    }

    #[derive(Deserialize)]
    struct In {
        #[serde(default)]
        width: Option<width::Width>,
        #[serde(default = "yes")]
        wrap: bool,
        #[serde(flatten, with = "CellProps")]
        rest: CellProps,
    }

    impl Serialize for CellProps {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            Out { width: width::of(self.width, self.width_pct), rest: self, wrap: !self.no_wrap }.serialize(s)
        }
    }

    impl<'de> Deserialize<'de> for CellProps {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<CellProps, D::Error> {
            let In { width, wrap, mut rest } = In::deserialize(d)?;
            (rest.width, rest.width_pct) = width::split(width);
            rest.no_wrap = !wrap;
            Ok(rest)
        }
    }
}

/// [`crate::props::RowProps`] as stored.
mod row_props {
    use super::*;
    use crate::props::RowProps;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Out<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        height: Option<row_height::Height>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        repeat_header: bool,
        #[serde(skip_serializing_if = "is_true")]
        allow_split: bool,
        #[serde(flatten, serialize_with = "rest")]
        rest: &'a RowProps,
    }

    fn rest<S: Serializer>(v: &&RowProps, s: S) -> Result<S::Ok, S::Error> {
        RowProps::serialize(v, s)
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct In {
        #[serde(default)]
        height: Option<row_height::Height>,
        #[serde(default)]
        repeat_header: bool,
        #[serde(default = "yes")]
        allow_split: bool,
        #[serde(flatten, with = "RowProps")]
        rest: RowProps,
    }

    impl Serialize for RowProps {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            Out { height: row_height::of(self.height, self.height_rule), repeat_header: self.header, allow_split: !self.cant_split, rest: self }
                .serialize(s)
        }
    }

    impl<'de> Deserialize<'de> for RowProps {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<RowProps, D::Error> {
            let In { height, repeat_header, allow_split, mut rest } = In::deserialize(d)?;
            (rest.height, rest.height_rule) = row_height::split(height)?;
            rest.header = repeat_header;
            rest.cant_split = !allow_split;
            Ok(rest)
        }
    }
}

/// [`crate::props::CharProps`] as stored: its theme fonts, where they hold, as `themeFont`,
/// `themeFontEastAsian` and `themeFontComplexScript` (`major` or `minor`) beside the font names
/// they stand for (a `.docx`'s slot names such as `minorHAnsi` only in its codec).
mod char_props {
    use super::*;
    use crate::props::{CharProps, ThemeFont, ThemeFonts};

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Out<'a> {
        #[serde(flatten, serialize_with = "rest")]
        rest: &'a CharProps,
        #[serde(skip_serializing_if = "Option::is_none")]
        theme_font: Option<ThemeFont>,
        #[serde(skip_serializing_if = "Option::is_none")]
        theme_font_east_asian: Option<ThemeFont>,
        #[serde(skip_serializing_if = "Option::is_none")]
        theme_font_complex_script: Option<ThemeFont>,
    }

    fn rest<S: Serializer>(v: &&CharProps, s: S) -> Result<S::Ok, S::Error> {
        CharProps::serialize(v, s)
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct In {
        #[serde(default)]
        theme_font: Option<ThemeFont>,
        #[serde(default)]
        theme_font_east_asian: Option<ThemeFont>,
        #[serde(default)]
        theme_font_complex_script: Option<ThemeFont>,
        #[serde(flatten, with = "CharProps")]
        rest: CharProps,
    }

    impl Serialize for CharProps {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let held = self.font_theme.as_deref().map(|t| t.holding(self)).unwrap_or_default();
            Out { rest: self, theme_font: held.latin, theme_font_east_asian: held.east_asian, theme_font_complex_script: held.complex_script }
                .serialize(s)
        }
    }

    impl<'de> Deserialize<'de> for CharProps {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<CharProps, D::Error> {
            let In { theme_font, theme_font_east_asian, theme_font_complex_script, mut rest } = In::deserialize(d)?;
            let fonts = ThemeFonts {
                latin: theme_font,
                east_asian: theme_font_east_asian,
                complex_script: theme_font_complex_script,
                font: rest.font.clone(),
                font_ea: rest.font_ea.clone(),
                font_cs: rest.font_cs.clone(),
            };
            rest.font_theme = (!fonts.is_empty()).then(|| Box::new(fonts));
            Ok(rest)
        }
    }
}

/// A document grid's kind as stored, a word: `default`, `lines`, `linesAndCharacters`,
/// `snapToCharacters` (the model keeps the file's `lines`, `linesAndChars`, `snapToChars`).
pub mod grid_kind {
    use super::*;
    use serde::de::Error as _;

    const WORDS: [(&str, &str); 4] =
        [("default", "default"), ("lines", "lines"), ("linesAndChars", "linesAndCharacters"), ("snapToChars", "snapToCharacters")];

    pub fn serialize<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        match v.as_deref() {
            Some(kind) => s.serialize_str(WORDS.iter().find(|(file, _)| *file == kind).map_or(kind, |(_, word)| word)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let Some(word) = Option::<String>::deserialize(d)? else { return Ok(None) };
        WORDS.iter().find(|(_, w)| *w == word).map(|(file, _)| Some((*file).to_owned())).ok_or_else(|| {
            D::Error::custom(format!("a document grid's kind is default, lines, linesAndCharacters or snapToCharacters; got `{word}`"))
        })
    }
}

/// [`crate::section::SectionProps`] as stored.
mod section {
    use super::*;
    use crate::section::SectionProps;

    #[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
    #[serde(rename_all = "camelCase")]
    enum Orientation {
        Portrait,
        Landscape,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Size {
        width: f32,
        height: f32,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Out<'a> {
        page_size: Size,
        orientation: Orientation,
        margins: Sides,
        header_distance: f32,
        footer_distance: f32,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        different_first_page: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        right_to_left: bool,
        #[serde(flatten, serialize_with = "rest")]
        rest: &'a SectionProps,
    }

    fn rest<S: Serializer>(v: &&SectionProps, s: S) -> Result<S::Ok, S::Error> {
        SectionProps::serialize(v, s)
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct In {
        #[serde(default)]
        page_size: Option<Size>,
        #[serde(default)]
        orientation: Option<Orientation>,
        #[serde(default)]
        margins: Option<Sides>,
        #[serde(default)]
        header_distance: Option<f32>,
        #[serde(default)]
        footer_distance: Option<f32>,
        #[serde(default)]
        different_first_page: bool,
        #[serde(default)]
        right_to_left: bool,
        #[serde(flatten, with = "SectionProps")]
        rest: SectionProps,
    }

    impl Serialize for SectionProps {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            Out {
                page_size: Size { width: self.page_width, height: self.page_height },
                orientation: if self.landscape { Orientation::Landscape } else { Orientation::Portrait },
                margins: Sides { left: self.margin_left, top: self.margin_top, right: self.margin_right, bottom: self.margin_bottom },
                header_distance: self.header,
                footer_distance: self.footer,
                different_first_page: self.title_page,
                right_to_left: self.rtl,
                rest: self,
            }
            .serialize(s)
        }
    }

    impl<'de> Deserialize<'de> for SectionProps {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<SectionProps, D::Error> {
            let In { page_size, orientation, margins, header_distance, footer_distance, different_first_page, right_to_left, mut rest } =
                In::deserialize(d)?;
            let base = SectionProps::default();
            if let Some(size) = page_size {
                (rest.page_width, rest.page_height) = (size.width, size.height);
            }
            rest.landscape = orientation.map_or(base.landscape, |o| o == Orientation::Landscape);
            if let Some(m) = margins {
                (rest.margin_left, rest.margin_top, rest.margin_right, rest.margin_bottom) = (m.left, m.top, m.right, m.bottom);
            }
            rest.header = header_distance.unwrap_or(base.header);
            rest.footer = footer_distance.unwrap_or(base.footer);
            rest.title_page = different_first_page;
            rest.rtl = right_to_left;
            Ok(rest)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_round_trip_the_model_units() {
        for percent in [1.0f32, 33.0, 90.0, 100.0, 150.0, 600.0, 24.68] {
            assert_eq!(percent_of(fraction_of(percent)).to_bits(), percent.to_bits(), "{percent}");
        }
        assert_eq!(fraction_of(90.0).to_bits(), 0.9f64.to_bits());
        assert_eq!(fraction_of(24.68).to_bits(), 0.2468f64.to_bits());
        for twips in [-1, 0, 1, 240, 312, 480, 31_680] {
            assert_eq!(units_of::<20>(points_of::<20>(twips)), twips);
        }
        for units in [-12, 0, 13_735, -4096] {
            assert_eq!(units_of::<4096>(points_of::<4096>(units)), units);
        }
    }
}
