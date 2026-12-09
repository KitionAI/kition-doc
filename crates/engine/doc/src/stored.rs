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
    struct Glued {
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
