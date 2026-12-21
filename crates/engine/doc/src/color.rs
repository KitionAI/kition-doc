//! Colours. Every colour a document stores is the shared Office colour
//! (`kdm.Color`, `kition_kdm::color::Color`, `KitDrawing` DR7): `{"rgb":"#C00000"}`,
//! `{"theme":"accent1","mods":[{"kind":"luminanceMultiply","amount":0.75}]}`, `{"auto":true}`. The model keeps no resolved
//! value beside it: layout, the renderer and PDF export resolve a colour through the document's
//! theme and colour map at the point they need pixels ([`Palette::resolve`]), so a theme change
//! needs no rewriting of stored values.
//!
//! WordprocessingML's theme tint and shade (`w:themeTint`, `w:themeShade`, a byte `b`) scale the
//! theme colour's HSL luminance (ECMA-376 Part 1, §17.3.2.6: shade `L·b/255`, tint
//! `L·b/255 + (1 − b/255)`), which is DrawingML's `lumMod` and `lumOff` (§20.1.2.3.20, .21), not
//! its `tint` and `shade` (which mix with white and black). So a shade is `luminanceMultiply` b/255
//! and a tint `luminanceMultiply` b/255 then `luminanceOffset` 1 − b/255, on the 1/100,000 grid; every byte comes
//! back from its fraction ([`theme_mods`], [`theme_bytes`]).
//!
//! What a `.docx` holds beside a theme colour that the shared colour does not give back (the
//! cached `w:val` its writer computed, `auto` in place of it) is a [`ColorKept`] member next to the
//! colour (`colorKept`, `shadingKept`), read only by the `.docx` writer.

use serde::{Deserialize, Serialize};

pub use kition_kdm::color::{Color, ColorBase, ColorMod, SchemeSlot};
pub use kition_office_core::stored::{ColorMap, Theme};

use crate::props::Rgb;

/// `Rgb` as the shared colour, `{"rgb":"#RRGGBB"}`.
impl From<Rgb> for Color {
    fn from(c: Rgb) -> Color {
        Color::rgb(c.into())
    }
}

/// The theme colours a document's colours resolve against: the scheme's twelve colours and the
/// colour map. Cheap to build ([`crate::Document::palette`]); a default palette is the theme of a
/// new document.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    scheme: [Rgb; 12],
    map: ColorMap,
}

impl Default for Palette {
    fn default() -> Palette {
        Palette { scheme: crate::THEME_COLORS, map: ColorMap::default() }
    }
}

impl Palette {
    pub fn new(theme: &Theme, map: &ColorMap) -> Palette {
        let mut scheme = [Rgb::BLACK; 12];
        for (out, slot) in scheme.iter_mut().zip(SchemeSlot::SCHEME) {
            *out = theme.colors.rgb(slot).map_or(Rgb::BLACK, Rgb::from);
        }
        Palette { scheme, map: *map }
    }

    /// The colour of a theme slot: a mapped slot (`text1`, `background1`…) through the colour map;
    /// `placeholder`, which only a theme's own styles use, as `dark1`.
    pub fn slot(&self, slot: SchemeSlot) -> Rgb {
        let slot = self.map.map(slot);
        SchemeSlot::SCHEME.iter().position(|s| *s == slot).map_or(self.scheme[0], |i| self.scheme[i])
    }

    /// The scheme's twelve colours, in `a:clrScheme` order.
    pub fn scheme(&self) -> &[Rgb; 12] {
        &self.scheme
    }

    /// The colour `c` stands for, its transforms applied; `None` for the automatic colour, which
    /// the reader picks against what is behind it ([`Palette::text`]). The opacity is not applied.
    pub fn resolve(&self, c: &Color) -> Option<Rgb> {
        let base = match &c.base {
            ColorBase::Rgb(rgb) => Rgb::from(*rgb),
            ColorBase::RgbFloat(rgb) => Rgb::from(kition_kdm::color::Rgb::from_float(*rgb)),
            ColorBase::Gray(level) => Rgb::from(kition_kdm::color::Rgb::from_float([*level; 3])),
            ColorBase::Theme(slot) => self.slot(*slot),
            ColorBase::Preset(name) => kition_kdm::color::preset_rgb(name).map_or(Rgb::BLACK, Rgb::from),
            ColorBase::System { last, .. } => Rgb::from(*last),
            ColorBase::Auto => return None,
            // Print colours a document never stores but the shared colour has: their sRGB value.
            ColorBase::Cmyk([c, m, y, k]) => {
                let ch = |v: f64| (1.0 - v.clamp(0.0, 1.0)) * (1.0 - k.clamp(0.0, 1.0));
                Rgb::from(kition_kdm::color::Rgb::from_float([ch(*c), ch(*m), ch(*y)]))
            }
            ColorBase::Lab(lab) => lab_rgb(*lab),
            ColorBase::Spot { fallback, .. } => return self.resolve(fallback).map(|rgb| apply_mods(rgb, &c.mods)),
            // A drawing's index and layer colours: the text colour.
            ColorBase::Index(_) | ColorBase::ByLayer | ColorBase::ByBlock => self.slot(SchemeSlot::Text1),
        };
        Some(apply_mods(base, &c.mods))
    }

    /// A text colour: `c` resolved, the automatic colour black, or white on a dark `background`.
    pub fn text(&self, c: &Color, background: Option<Rgb>) -> Rgb {
        self.resolve(c).unwrap_or_else(|| if background.is_some_and(|b| b.luma() < 100.0) { Rgb::WHITE } else { Rgb::BLACK })
    }

    /// `c` resolved, `fallback` for the automatic colour.
    pub fn or(&self, c: &Color, fallback: Rgb) -> Rgb {
        self.resolve(c).unwrap_or(fallback)
    }

    /// An optional colour resolved (an automatic one is no colour).
    pub fn opt(&self, c: Option<&Color>) -> Option<Rgb> {
        c.and_then(|c| self.resolve(c))
    }
}

/// `base` with the transforms applied in order. The luminance and saturation transforms work in
/// HSL, carried from one to the next without rounding; `tint` and `shade` mix with white and
/// black; the others the kit does not draw leave the colour as it is.
fn apply_mods(base: Rgb, mods: &[ColorMod]) -> Rgb {
    if mods.is_empty() {
        return base;
    }
    let unit = |c: u8| f64::from(c) / 255.0;
    let mut rgb = (unit(base.0), unit(base.1), unit(base.2));
    let mut hsl: Option<(f64, f64, f64)> = None;
    for m in mods {
        let f = m.amount().unwrap_or(0.0);
        match m {
            ColorMod::LumMod(_) | ColorMod::LumOff(_) | ColorMod::Lum(_) | ColorMod::SatMod(_) | ColorMod::SatOff(_) | ColorMod::Sat(_) => {
                let (_, s, l) = hsl.get_or_insert_with(|| to_hsl(rgb));
                match m {
                    ColorMod::LumMod(_) => *l = (*l * f).clamp(0.0, 1.0),
                    ColorMod::LumOff(_) => *l = (*l + f).clamp(0.0, 1.0),
                    ColorMod::Lum(_) => *l = f.clamp(0.0, 1.0),
                    ColorMod::SatMod(_) => *s = (*s * f).clamp(0.0, 1.0),
                    ColorMod::SatOff(_) => *s = (*s + f).clamp(0.0, 1.0),
                    _ => *s = f.clamp(0.0, 1.0),
                }
            }
            ColorMod::Tint(_) | ColorMod::Shade(_) | ColorMod::Comp | ColorMod::Inv | ColorMod::Gray => {
                if let Some(v) = hsl.take() {
                    rgb = from_hsl(v);
                }
                let (r, g, b) = rgb;
                rgb = match m {
                    ColorMod::Tint(_) => (r + (1.0 - r) * (1.0 - f), g + (1.0 - g) * (1.0 - f), b + (1.0 - b) * (1.0 - f)),
                    ColorMod::Shade(_) => (r * f, g * f, b * f),
                    ColorMod::Inv => (1.0 - r, 1.0 - g, 1.0 - b),
                    ColorMod::Gray => {
                        let y = 0.299 * r + 0.587 * g + 0.114 * b;
                        (y, y, y)
                    }
                    _ => {
                        // The complement: the hue turned half way round.
                        let (h, s, l) = to_hsl(rgb);
                        from_hsl(((h + 0.5).rem_euclid(1.0), s, l))
                    }
                };
            }
            _ => {}
        }
    }
    if let Some(v) = hsl {
        rgb = from_hsl(v);
    }
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb(byte(rgb.0), byte(rgb.1), byte(rgb.2))
}

/// A CIE L*a*b* (D50) colour in sRGB (Bradford-adapted to D65), out-of-gamut values clipped.
fn lab_rgb([l, a, b]: [f64; 3]) -> Rgb {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let f = |t: f64| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    let (x, y, z) = (0.964_22 * f(fx), f(fy), 0.825_21 * f(fz));
    let lin = [
        3.134_585_4 * x - 1.617_385_6 * y - 0.490_654_4 * z,
        -0.978_795_6 * x + 1.916_254_1 * y + 0.033_442_9 * z,
        0.071_955_7 * x - 0.228_976_6 * y + 1.405_386_2 * z,
    ];
    let gamma = |c: f64| if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 };
    Rgb::from(kition_kdm::color::Rgb::from_float(lin.map(gamma)))
}

fn to_hsl((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-12 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl((h, s, l): (f64, f64, f64)) -> (f64, f64, f64) {
    if s.abs() < 1e-12 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// A WordprocessingML theme colour name (`w:themeColor`, `w:themeFill`: ECMA-376 §17.18.97) as
/// the shared slot: WordprocessingML spells the slots as the shared colour stores them (`text1`,
/// `dark1`, `hyperlink`); it has no placeholder colour.
pub fn slot_from_ooxml(name: &str) -> Option<SchemeSlot> {
    SchemeSlot::parse(name).filter(|s| *s != SchemeSlot::Placeholder)
}

/// The WordprocessingML name of a slot (the inverse of [`slot_from_ooxml`]); `None` for the
/// placeholder colour.
pub fn slot_ooxml(slot: SchemeSlot) -> Option<&'static str> {
    (slot != SchemeSlot::Placeholder).then(|| slot.name())
}

/// A theme byte `b` (`w:themeTint`, `w:themeShade`: 0 to 255) as the fraction `b/255` on the
/// 1/100,000 grid, in whole 1/100,000.
fn byte_units(b: u8) -> i32 {
    (f64::from(b) * 100_000.0 / 255.0).round() as i32
}

/// The byte a fraction in 1/100,000 came from ([`byte_units`]'s inverse; exact for every byte).
fn units_byte(units: i32) -> Option<u8> {
    u8::try_from((f64::from(units) * 255.0 / 100_000.0).round() as i64).ok().filter(|b| byte_units(*b) == units)
}

/// The transforms of a WordprocessingML theme colour's shade and tint bytes: the shade
/// `luminanceMultiply` b/255, then the tint `luminanceMultiply` b/255 and `luminanceOffset`
/// 1 − b/255 (ECMA-376 §17.3.2.6 applies the shade, then the tint, to the HSL luminance).
pub fn theme_mods(tint: Option<u8>, shade: Option<u8>) -> Vec<ColorMod> {
    let mut mods = Vec::new();
    if let Some(s) = shade {
        mods.push(ColorMod::LumMod(byte_units(s)));
    }
    if let Some(t) = tint {
        let u = byte_units(t);
        mods.extend([ColorMod::LumMod(u), ColorMod::LumOff(100_000 - u)]);
    }
    mods
}

/// The shade and tint bytes `mods` are ([`theme_mods`]'s inverse): `None` when they are not a
/// shade and a tint a `.docx` theme colour can say.
pub fn theme_bytes(mods: &[ColorMod]) -> Option<(Option<u8>, Option<u8>)> {
    let tint = |m: &[ColorMod]| match m {
        [ColorMod::LumMod(u), ColorMod::LumOff(o)] if u + o == 100_000 => units_byte(*u),
        _ => None,
    };
    match mods {
        [] => Some((None, None)),
        [ColorMod::LumMod(s)] => Some((None, Some(units_byte(*s)?))),
        [ColorMod::LumMod(_), ColorMod::LumOff(_)] => Some((Some(tint(mods)?), None)),
        [ColorMod::LumMod(s), rest @ ..] if rest.len() == 2 => Some((Some(tint(rest)?), Some(units_byte(*s)?))),
        _ => None,
    }
}

/// A `.docx` theme colour: its slot with the shade and tint bytes.
pub fn theme_color(slot: SchemeSlot, tint: Option<u8>, shade: Option<u8>) -> Color {
    Color { base: ColorBase::Theme(slot), alpha: None, mods: theme_mods(tint, shade) }
}

/// What a `.docx` held beside a theme colour that the shared colour does not give back: the
/// file's own value (`w:val`, `w:fill`, a border's `w:color`: `RRGGBB` or `auto`), which a
/// writer computed from the theme its own way, and the colour the theme colour resolved to when
/// read. The `.docx` writer writes `val` while the colour still resolves to `resolved` (the colour
/// and the theme are unchanged); an edited colour drops it. Stored beside the colour as
/// `colorKept` / `shadingKept` (`{"value":"2F5496","resolved":"#2F5597"}`), only when the value is
/// not what the colour gives back; never read by an editor or an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorKept {
    #[serde(rename = "value")]
    pub val: String,
    pub resolved: kition_kdm::color::Rgb,
}

impl ColorKept {
    /// The kept spelling of a colour read from a file: `val` as the file wrote it beside
    /// `color`, when it is not what `color` gives back under `palette`.
    pub fn of(val: &str, color: &Color, palette: &Palette) -> Option<ColorKept> {
        let resolved = palette.resolve(color)?;
        let val = if val.eq_ignore_ascii_case("auto") { "auto".to_string() } else { Rgb::parse(val)?.hex() };
        (val != resolved.hex()).then(|| ColorKept { val, resolved: resolved.into() })
    }

    /// The value to write for `color`: the kept one while `color` still resolves to what it did.
    pub fn val(kept: Option<&ColorKept>, color: &Color, palette: &Palette) -> Option<String> {
        let resolved = palette.resolve(color);
        match kept {
            Some(k) if matches!(color.base, ColorBase::Theme(_)) && resolved == Some(Rgb::from(k.resolved)) => Some(k.val.clone()),
            _ => resolved.map(Rgb::hex),
        }
    }
}

/// How a colour is written in a command, for the errors that refuse one.
pub const COLOR_FORMS: &str =
    r##"{"rgb": "#RRGGBB"}, {"theme": "accent1"} (with "mods", e.g. [{"kind": "luminanceMultiply", "amount": 0.75}]) or {"auto": true}"##;

/// A colour given in a command: the shared colour's JSON (`{"rgb":"#C00000"}`,
/// `{"theme":"accent1","mods":[{"kind":"luminanceMultiply","amount":0.75}]}`, `{"auto":true}`), as it is stored and as reads
/// answer it. Text (`C00000`, `accent1`) is refused, naming the colour object to write instead.
pub fn color_param(v: &serde_json::Value) -> Result<Color, String> {
    match v {
        serde_json::Value::String(text) => Err(match text_color(text) {
            Some(c) => format!("a colour is an object, not the text `{text}`: write it as {}", color_json(&c)),
            None => format!("a colour is an object, not the text `{text}`: {COLOR_FORMS}"),
        }),
        other => serde_json::from_value::<Color>(other.clone()).map_err(|e| format!("{other} is not a colour ({e}); a colour is {COLOR_FORMS}")),
    }
}

/// The colour a text spelling would have been (`RRGGBB`, `#RRGGBB`, `auto`, a theme slot name),
/// only to say in an error how to write it.
fn text_color(text: &str) -> Option<Color> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("auto") {
        return Some(Color::auto());
    }
    Rgb::parse(text).map(Color::from).or_else(|| slot_from_ooxml(text).map(Color::theme))
}

/// How `inspect` and `format.state` answer a colour: the shared colour's JSON.
pub fn color_json(c: &Color) -> serde_json::Value {
    serde_json::to_value(c).unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_bytes_are_luminance_transforms_and_come_back() {
        // Shade BF: the luminance times 191/255 = 0.74902.
        let shade = theme_mods(None, Some(0xBF));
        assert_eq!(serde_json::to_string(&shade).unwrap(), r#"[{"kind":"luminanceMultiply","amount":0.74902}]"#);
        // Tint 99: the luminance times 153/255 = 0.6, plus 0.4.
        let tint = theme_mods(Some(0x99), None);
        assert_eq!(serde_json::to_string(&tint).unwrap(), r#"[{"kind":"luminanceMultiply","amount":0.6},{"kind":"luminanceOffset","amount":0.4}]"#);
        for b in 0..=255u8 {
            assert_eq!(theme_bytes(&theme_mods(Some(b), None)), Some((Some(b), None)), "tint {b}");
            assert_eq!(theme_bytes(&theme_mods(None, Some(b))), Some((None, Some(b))), "shade {b}");
            assert_eq!(theme_bytes(&theme_mods(Some(b), Some(255 - b))), Some((Some(b), Some(255 - b))), "both {b}");
            // Through JSON (the stored fractions) as well.
            let back: Vec<ColorMod> = serde_json::from_str(&serde_json::to_string(&theme_mods(Some(b), Some(b))).unwrap()).unwrap();
            assert_eq!(theme_bytes(&back), Some((Some(b), Some(b))));
        }
        assert_eq!(theme_bytes(&[ColorMod::Tint(50_000)]), None, "not a .docx tint");
    }

    /// The theme colours of the kit's fixtures (`crates/formats/docx/tests/theme_refs.rs`, read
    /// against the theme of a new document) resolve to what the model cached beside them before
    /// colours were stored as the shared colour: the slot's HSL luminance times the shade, then
    /// times the tint plus one minus the tint.
    #[test]
    fn fixture_theme_colours_resolve_as_before() {
        let p = Palette::default();
        // (slot, tint, shade, the colour the old theme reference computed)
        let cases = [
            (SchemeSlot::Accent1, None, Some(0xBF), Rgb(0x10, 0x48, 0x61)),
            (SchemeSlot::Accent1, Some(0x99), None, Rgb(0x46, 0xB1, 0xE1)),
            (SchemeSlot::Accent1, Some(0x33), None, Rgb(0xC1, 0xE5, 0xF5)),
            (SchemeSlot::Accent1, None, None, Rgb(0x15, 0x60, 0x82)),
            (SchemeSlot::Accent2, None, Some(0xBF), Rgb(0xBF, 0x4F, 0x15)),
            (SchemeSlot::Accent2, None, None, Rgb(0xE9, 0x71, 0x32)),
            (SchemeSlot::Accent4, None, None, Rgb(0x0F, 0x9E, 0xD5)),
            (SchemeSlot::Background1, None, Some(0xF2), Rgb(0xF2, 0xF2, 0xF2)),
            (SchemeSlot::Background1, None, None, Rgb::WHITE),
            (SchemeSlot::Text1, None, None, Rgb::BLACK),
        ];
        for (slot, tint, shade, before) in cases {
            assert_eq!(p.resolve(&theme_color(slot, tint, shade)), Some(before), "{slot:?} tint {tint:?} shade {shade:?}");
        }
    }

    #[test]
    fn the_colour_map_maps_text_and_background() {
        let mut map = ColorMap::default();
        let p = Palette::default();
        assert_eq!(p.slot(SchemeSlot::Text1), Rgb::BLACK);
        map.background1 = SchemeSlot::Dark1;
        map.text1 = SchemeSlot::Light1;
        let dark = Palette { map, ..Palette::default() };
        assert_eq!((dark.slot(SchemeSlot::Text1), dark.slot(SchemeSlot::Background1)), (Rgb::WHITE, Rgb::BLACK));
        assert_eq!(p.resolve(&Color::auto()), None);
        assert_eq!(p.text(&Color::auto(), Some(Rgb(0x10, 0x10, 0x10))), Rgb::WHITE);
    }

    #[test]
    fn kept_values_hold_while_the_colour_resolves_the_same() {
        let p = Palette::default();
        let c = theme_color(SchemeSlot::Accent1, None, Some(0xBF));
        let kept = ColorKept::of("2F5496", &c, &p).unwrap();
        assert_eq!(serde_json::to_value(&kept).unwrap(), serde_json::json!({"value": "2F5496", "resolved": "#104861"}));
        assert_eq!(ColorKept::val(Some(&kept), &c, &p).as_deref(), Some("2F5496"));
        // What the colour gives back is not kept.
        assert_eq!(ColorKept::of("104861", &c, &p), None);
        // An edited colour, or a changed theme, writes what the colour is now.
        let red = Color::from(Rgb(0xC0, 0, 0));
        assert_eq!(ColorKept::val(Some(&kept), &red, &p).as_deref(), Some("C00000"));
        let mut other = crate::default_theme();
        other.colors.set(SchemeSlot::Accent1, Color::rgb(kition_kdm::color::Rgb(0x80, 0, 0)));
        let p2 = Palette::new(&other, &ColorMap::default());
        assert_eq!(ColorKept::val(Some(&kept), &c, &p2).as_deref(), Some("600000"));
    }

    #[test]
    fn command_colours_take_the_shared_json_only() {
        assert_eq!(color_param(&serde_json::json!({"rgb": "#C00000"})), Ok(Color::from(Rgb(0xC0, 0, 0))));
        assert_eq!(color_param(&serde_json::json!({"auto": true})), Ok(Color::auto()));
        assert_eq!(color_param(&serde_json::json!({"theme": "accent1"})), Ok(Color::theme(SchemeSlot::Accent1)));
        assert_eq!(
            color_param(&serde_json::json!({"theme": "accent2", "mods": [{"kind": "luminanceMultiply", "amount": 0.75}]})),
            Ok(Color::theme(SchemeSlot::Accent2).with(ColorMod::LumMod(75_000)))
        );
        // Text is refused, saying which object to write.
        for (text, colour) in [
            ("C00000", Color::from(Rgb(0xC0, 0, 0))),
            ("#c00000", Color::from(Rgb(0xC0, 0, 0))),
            ("auto", Color::auto()),
            ("accent1", Color::theme(SchemeSlot::Accent1)),
            ("text1", Color::theme(SchemeSlot::Text1)),
        ] {
            let error = color_param(&serde_json::json!(text)).unwrap_err();
            assert!(error.contains(&color_json(&colour).to_string()), "{text}: {error}");
        }
        assert!(color_param(&serde_json::json!("red-ish")).unwrap_err().contains(COLOR_FORMS));
        assert!(color_param(&serde_json::json!({"theme": "accent2", "mods": [{"kind": "luminanceMultiply", "amount": 75000}]})).is_err());
    }
}
