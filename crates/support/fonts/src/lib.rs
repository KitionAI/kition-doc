//! Kition Doc fonts: the font database (the kit's OFL families, those a host lends), vertical
//! metrics, glyph outlines and OpenType shaping.
//!
//! Shaping here is style-agnostic: [`shape`] turns a string in one face into glyph ids, clusters
//! and advances in font units. `kition-doc-compose` applies sizes, tracking, scaling and
//! justification on top.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod advances;
mod fontdb;
pub mod math;
#[cfg(any(test, feature = "testing"))]
mod repository;
pub mod to_come;
pub mod word;

pub use fontdb::{FALLBACK_FAMILY, FaceRef, FontDb, FontFace, base_style, compiled_in, fonts_from_package, system_font_dirs};
#[cfg(any(test, feature = "testing"))]
pub use fontdb::{no_system_fonts, repository_fonts_only};
pub use harfrust::Feature;
use harfrust::{Direction, ShapeOptions, Tag, UnicodeBuffer};
pub use kurbo::BezPath;
use skrifa::MetadataProvider;
use skrifa::instance::Size;

/// The kit's fonts but the one compiled in, which a process without a host has in memory: in tests, in
/// the order of [`to_come::PACKAGE`], and none in what is shipped.
fn repository_fonts() -> Vec<&'static [u8]> {
    #[cfg(any(test, feature = "testing"))]
    return repository::in_memory();
    #[cfg(not(any(test, feature = "testing")))]
    Vec::new()
}

/// The face (kition-resources, OFL-1.1) that draws Korean text when the font a document asks for has no
/// Hangul: the Chinese fallback face has almost none. It stands in for Hangul only
/// ([`FontFace::stands_in_for`]), so any other character keeps the face it has without it.
pub const KOREAN_FALLBACK_FAMILY: &str = "NanumGothic";

/// Its family name in Korean, which documents name it by too.
#[cfg(test)]
pub(crate) const KOREAN_FALLBACK_LOCAL_NAME: &str = "\u{b098}\u{b214}\u{ace0}\u{b515}";

/// The face (kition-resources, OFL-1.1) that draws Arabic, Persian and Urdu when the font a document asks
/// for has none. It has Latin letters and digits too, which another face draws.
pub const ARABIC_FALLBACK_FAMILY: &str = "Noto Sans Arabic";

/// The face (kition-resources, OFL-1.1) that draws Thai when the font a document asks for has none.
pub const THAI_FALLBACK_FAMILY: &str = "Noto Sans Thai";

/// The face (kition-resources, OFL-1.1) that draws Hindi and the other languages in Devanagari when the font a
/// document asks for has none.
pub const DEVANAGARI_FALLBACK_FAMILY: &str = "Noto Sans Devanagari";

/// The face (kition-resources, OFL-1.1) that lends equations the signs their font lacks or has too small
/// ([`math::signs`]), and text the signs of mathematics no other font has.
pub const MATH_SIGNS_FAMILY: &str = "Noto Sans Math";

/// The faces (kition-resources, OFL-1.1) with signs of every kind, drawn in the text's colour.
pub const SIGNS_FAMILIES: [&str; 2] = ["Noto Sans Symbols 2", "Noto Sans Symbols"];

/// The face (kition-resources, OFL-1.1) that draws emoji, in colour, and the signs no other face has.
pub const EMOJI_FAMILY: &str = "Noto Color Emoji";

/// Follows a sign that is to be shown as an emoji, not as text (Unicode Technical Standard 51).
pub const EMOJI_PRESENTATION: char = '\u{FE0F}';

/// The face that draws `c` as an emoji.
pub fn emoji_face(c: char) -> Option<FaceRef> {
    let db = FontDb::global();
    let face = db.has_family(EMOJI_FAMILY).then(|| db.face(EMOJI_FAMILY, "Regular"))?;
    (face.named(EMOJI_FAMILY) && face.covers(c)).then(|| FaceRef::of(&face))
}

/// A character of the Korean script: syllables, letters (jamo) and their half-width, circled and
/// parenthesised forms.
pub fn is_hangul(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x11FF | 0x302E..=0x302F | 0x3131..=0x318E | 0x3200..=0x321E | 0x3260..=0x327E
        | 0xA960..=0xA97C | 0xAC00..=0xD7A3 | 0xD7B0..=0xD7FB | 0xFFA0..=0xFFDC)
}

/// The kit's serif, used when a document asks for nothing better.
pub const DEFAULT_FAMILY: &str = "Source Serif 4";

/// One shaped glyph, in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub gid: u32,
    /// Byte offset (in the shaped string) of the cluster this glyph belongs to.
    pub cluster: usize,
    pub x_advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
}

/// An OpenType feature setting: `"liga"`, `"-kern"`, `"ss01"`.
pub fn feature(tag: &str) -> Option<Feature> {
    let (on, t) = match tag.strip_prefix('-') {
        Some(r) => (false, r),
        None => (true, tag.strip_prefix('+').unwrap_or(tag)),
    };
    let b = t.as_bytes();
    if b.len() != 4 {
        return None;
    }
    Some(Feature::new(Tag::new(&[b[0], b[1], b[2], b[3]]), on as u32, ..))
}

/// An OpenType feature with a value (`ssty` = 2 for second-level script glyphs).
pub fn feature_value(tag: &[u8; 4], value: u32) -> Feature {
    Feature::new(Tag::new(tag), value, ..)
}

/// A strong right-to-left character (Hebrew, Arabic, …)?
pub fn is_rtl(c: char) -> bool {
    use unicode_bidi::BidiClass::{AL, R};
    matches!(unicode_bidi::bidi_class(c), R | AL)
}

/// Maximal runs of one direction (neutrals join the run they're in): (byte range, right-to-left).
fn direction_runs(text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let mut runs: Vec<(std::ops::Range<usize>, bool)> = Vec::new();
    let mut cur: Option<bool> = None;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        let strong = if is_rtl(c) {
            Some(true)
        } else if unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::L {
            Some(false)
        } else {
            None
        };
        match (cur, strong) {
            (None, Some(d)) => cur = Some(d),
            (Some(a), Some(d)) if a != d => {
                runs.push((start..i, a));
                start = i;
                cur = Some(d);
            }
            _ => {}
        }
    }
    runs.push((start..text.len(), cur.unwrap_or(false)));
    runs
}

/// `text` cut where the face that draws it changes: runs of characters in `primary` (`None`) and in
/// the fallback face that stands in for those it lacks ([`FontDb::fallback_styled`]), each with its
/// bytes. A character no face has stays in `primary`, which draws its missing glyph.
pub fn face_runs(text: &str, primary: FaceRef, bold: bool, italic: bool) -> Vec<(std::ops::Range<usize>, Option<FaceRef>)> {
    let mut runs: Vec<(std::ops::Range<usize>, Option<FaceRef>)> = Vec::new();
    for (i, c) in text.char_indices() {
        let last = runs.last().map(|(_, face)| *face);
        let face = if let Some(face) = last.filter(|_| matches!(c, '\u{200C}' | '\u{200D}')) {
            face
        } else if primary.covers(c) || c.is_whitespace() || c.is_control() {
            None
        } else if let Some(Some(face)) = last.filter(|face| face.is_some_and(|face| face.stands_in_for(c))) {
            Some(face)
        } else {
            FontDb::global().fallback_styled(c, primary.id(), bold, italic).map(|face| FaceRef::of(&face))
        };
        let end = i + c.len_utf8();
        match runs.last_mut() {
            Some((run, of)) if *of == face => run.end = end,
            _ => runs.push((i..end, face)),
        }
    }
    runs
}

/// Shape `text` with `face`. `chars` lets callers substitute characters (e.g. uppercase for All
/// Caps) while keeping clusters pointing into the original string. Glyphs come in logical
/// order: right-to-left runs are shaped right to left, then their clusters put back in text
/// order (each cluster's glyphs keep the shaper's order); line layout reorders them visually.
pub fn shape(face: &FontFace, text: &str, features: &[Feature], map: impl Fn(char) -> char) -> Vec<ShapedGlyph> {
    if !text.chars().any(is_rtl) {
        return shape_dir(face, text, features, &map, false);
    }
    let mut out = Vec::with_capacity(text.len());
    for (r, rtl) in direction_runs(text) {
        let Some(sub) = text.get(r.clone()) else { continue };
        let mut g = shape_run(face, sub, features, &map, rtl);
        for x in &mut g {
            x.cluster += r.start;
        }
        out.extend(g);
    }
    out
}

/// Shape `text` as one run in a known direction (the caller ran the bidi algorithm: `rtl` is an
/// odd embedding level). Right-to-left runs get Arabic joining, mirrored brackets and right-to-left
/// mark positioning. Glyphs come back in logical order like [`shape`]: clusters in text order,
/// each cluster's glyphs in the shaper's (visual) order.
pub fn shape_run(face: &FontFace, text: &str, features: &[Feature], map: impl Fn(char) -> char, rtl: bool) -> Vec<ShapedGlyph> {
    let g = shape_dir(face, text, features, &map, rtl);
    if !rtl {
        return g;
    }
    // Visual (clusters descending) → logical, cluster by cluster.
    let mut groups: Vec<Vec<ShapedGlyph>> = Vec::new();
    for x in g {
        match groups.last_mut() {
            Some(last) if last.first().is_some_and(|f| f.cluster == x.cluster) => last.push(x),
            _ => groups.push(vec![x]),
        }
    }
    groups.sort_by_key(|grp| grp.first().map_or(0, |f| f.cluster));
    groups.into_iter().flatten().collect()
}

fn shape_dir(face: &FontFace, text: &str, features: &[Feature], map: &impl Fn(char) -> char, rtl: bool) -> Vec<ShapedGlyph> {
    let mut out = Vec::with_capacity(text.len());
    let map = |c: char| face.drawn_as(map(c));
    face.need_text(text.chars().map(map));
    let shaped = face.hb().map(|hb| {
        let shaper = face.shaper.shaper(&hb).instance(face.instance.as_ref()).build();
        let mut buf = UnicodeBuffer::new();
        for (i, c) in text.char_indices() {
            buf.add(map(c), i as u32);
        }
        buf.guess_segment_properties();
        buf.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        let gb = shaper.shape(buf, ShapeOptions::new().features(features));
        // Text whose font is on its way takes the width that font has, where it is known.
        let room = |cluster: usize| text.get(cluster..)?.chars().next().and_then(|c| face.room_to_come(map(c)));
        for (info, pos) in gb.glyph_infos().iter().zip(gb.glyph_positions()) {
            let cluster = info.cluster as usize;
            let to_come = if face.is_to_come() { room(cluster) } else { None };
            out.push(ShapedGlyph {
                gid: info.glyph_id,
                cluster,
                x_advance: to_come.map_or(pos.x_advance, |room| room.round() as i32),
                x_offset: pos.x_offset,
                y_offset: pos.y_offset,
            });
        }
    });
    if shaped.is_none()
        && let Some(f) = face.skrifa()
    {
        let cmap = f.charmap();
        let gm = f.glyph_metrics(Size::unscaled(), face.location());
        for (i, c) in text.char_indices() {
            let g = cmap.map(map(c)).unwrap_or_default();
            let adv = gm.advance_width(g).unwrap_or(face.upem as f32 * 0.5);
            out.push(ShapedGlyph { gid: g.to_u32(), cluster: i, x_advance: adv.round() as i32, x_offset: 0, y_offset: 0 });
        }
    }
    out
}

/// Glyph id of the first of `chars` the face has (0 = .notdef).
pub fn first_glyph(face: &FontFace, chars: &[char]) -> u32 {
    chars.iter().map(|c| face.glyph_for(*c)).find(|g| *g != 0).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_resort_face_parses() {
        let f = fontdb::last_resort_face();
        assert_eq!(f.family, fontdb::FALLBACK_FAMILY);
        assert!(f.upem > 0.0);
    }

    #[test]
    fn bundled_families_load() {
        let db = FontDb::global();
        let fams = db.families();
        assert!(fams.iter().any(|f| f == DEFAULT_FAMILY), "{fams:?}");
        assert!(fams.iter().any(|f| f == "Source Sans 3"));
        let styles = db.styles(DEFAULT_FAMILY);
        for s in ["Regular", "Italic", "Bold", "Semibold"] {
            assert!(styles.iter().any(|x| x == s), "{s} in {styles:?}");
        }
    }

    #[test]
    fn shaping_produces_clusters_and_advances() {
        let face = FontDb::global().face(DEFAULT_FAMILY, "Regular");
        let g = shape(&face, "Hello", &[], |c| c);
        assert_eq!(g.len(), 5);
        assert_eq!(g.iter().map(|g| g.cluster).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
        assert!(g.iter().all(|g| g.x_advance > 0 && g.gid != 0));
    }

    #[test]
    fn ligatures_can_be_disabled() {
        let face = FontDb::global().face(DEFAULT_FAMILY, "Regular");
        let on = shape(&face, "office", &[], |c| c);
        let off = shape(&face, "office", &[feature("-liga").unwrap()], |c| c);
        assert!(on.len() <= off.len());
        assert_eq!(off.len(), 6);
    }

    #[test]
    fn mapping_keeps_clusters() {
        let face = FontDb::global().face(DEFAULT_FAMILY, "Regular");
        let g = shape(&face, "ab", &[], |c| c.to_ascii_uppercase());
        assert_eq!(g[0].gid, face.glyph_for('A'));
        assert_eq!(g[1].cluster, 1);
    }

    #[test]
    fn variable_font_named_instances_are_styles() {
        // Uses a variable system font when one is installed (macOS ships several).
        let Some(data) =
            ["/System/Library/Fonts/Supplemental/Skia.ttf", "/System/Library/Fonts/NewYork.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
                .iter()
                .find_map(|p| std::fs::read(p).ok())
        else {
            return;
        };
        let db = FontDb::global();
        db.add_font(data.clone());
        let Some(fam) = skrifa::FontRef::new(&data).ok().and_then(|f| {
            (f.named_instances().len() > 1)
                .then(|| f.localized_strings(skrifa::string::StringId::FAMILY_NAME).english_or_first().map(|s| s.to_string()))?
        }) else {
            return;
        };
        let styles = db.styles(&fam);
        assert!(styles.len() > 1, "{styles:?}");
        let faces: Vec<_> = styles.iter().map(|s| db.face(&fam, s)).filter(|f| f.is_variable()).collect();
        let light = faces.iter().min_by(|a, b| a.weight.total_cmp(&b.weight)).unwrap();
        let heavy = faces.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)).unwrap();
        assert!(heavy.weight > light.weight, "{light:?} {heavy:?}");
        let ink = |f: &FontFace| {
            let g = shape(f, "H", &[], |c| c);
            let b = kurbo::Shape::bounding_box(&*db.outline(f, g[0].gid));
            ((b.area() * 100.0).round() as i64, g[0].x_advance)
        };
        assert_ne!(ink(light), ink(heavy), "instances draw differently");
        // Free axis values: a style with settings makes that instance.
        let axes = db.axes(&fam, &light.style);
        let wght = axes.iter().find(|a| a.0 == "wght").expect("a weight axis");
        let mid = (wght.2 + wght.4) / 2.0;
        let custom = db.face(&fam, &format!("{} {{wght:{mid}}}", light.style));
        assert!(custom.is_variable() && custom.coords.iter().any(|(t, v)| t == b"wght" && *v == mid));
        assert!(!db.styles(&fam).iter().any(|s| s.contains('{')), "instances aren't listed");
        let static_face = db.face(DEFAULT_FAMILY, "Regular {wght:700}");
        assert_eq!(static_face.style, "Regular", "static fonts ignore axis settings");
    }

    #[test]
    fn outlines_and_metrics() {
        let db = FontDb::global();
        let face = db.face(DEFAULT_FAMILY, "Bold");
        assert_eq!(face.style, "Bold");
        let o = db.outline(&face, face.glyph_for('O'));
        assert!(!o.elements().is_empty());
        assert!(face.ascent > 0.0 && face.descent > 0.0 && face.cap_height > face.x_height);
        assert!(feature("abc").is_none());
    }

    #[test]
    fn japanese_faces_cover_japanese_and_have_vertical_forms() {
        let db = FontDb::with_font_dirs(Vec::new());
        db.set_system_fallback(false);
        let fonts: Vec<_> =
            repository::fonts().iter().filter(|(file, _)| ["biz-", "shippori-", "droid-"].iter().any(|group| file.starts_with(group))).collect();
        if fonts.is_empty() {
            eprintln!("skipped: no kition-resources checkout next to the repository");
            return;
        }
        for (file, data) in fonts {
            // Inspect the file directly so this cannot pass through an OS fallback.
            let font = skrifa::FontRef::new(data).unwrap();
            for ch in "日本語縦書き横書きルビ、。「」".chars() {
                assert_ne!(font.charmap().map(ch).unwrap_or_default(), skrifa::GlyphId::NOTDEF, "{file} lacks {ch}");
            }
            let family = to_come::PACKAGE.iter().find(|font| font.file == *file).unwrap().family;
            let face = db.face(family, "Regular");
            assert_eq!(face.family, family);
            let horizontal = shape(&face, "「」、。", &[], |c| c);
            let vertical = shape(&face, "「」、。", &[feature("vert").unwrap(), feature("vrt2").unwrap()], |c| c);
            assert_eq!(horizontal.len(), vertical.len());
            assert!(horizontal.iter().zip(&vertical).any(|(h, v)| h.gid != v.gid), "{family} has vertical forms");
        }
        // Japanese in a Latin face falls back to a face of the kit's, without system fonts: in Japanese
        // text a Mincho face, matching the serif default text font.
        let latin = db.face(DEFAULT_FAMILY, "Regular");
        let fb = db.fallback_for('語', latin.id()).unwrap();
        assert_eq!(fb.family, "Droid Sans Fallback");
        let regional = word::east_asian_fallback(&db, Some("ja"), '語', false, false).unwrap();
        assert_eq!(regional.face.family, "BIZ UDMincho");
    }

    #[test]
    fn works_without_the_kits_files() {
        // The face compiled in stands for every family until the files came.
        let db = FontDb::from_package();
        assert_eq!(db.face(DEFAULT_FAMILY, "Regular").family, DEFAULT_FAMILY);
        assert!(!shape(&db.face(DEFAULT_FAMILY, "Regular"), "Hello", &[], |c| c).is_empty());
        for file in to_come::PACKAGE.iter().map(|font| font.file) {
            assert_eq!(db.add_package_font(file, Vec::new()), 0);
        }
        assert_eq!(db.families(), ["Source Sans 3"]);
        let latin = db.face(DEFAULT_FAMILY, "Regular");
        assert!(!shape(&latin, "Hello", &[], |c| c).is_empty());
        assert!(db.fallback_for('語', latin.id()).is_none(), "no Japanese font compiled in");
    }
}
