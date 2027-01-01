//! Fonts that are not here until a text needs them: the files the kit brings (engine contract E9c),
//! and the faces its host lends out of the fonts installed where it runs (E9b).
//!
//! A face to come answers a lookup by what is known of it. For a file of the kit that is
//! everything a lookup asks: its names, its style and the characters it has, so a text gets the
//! face it would get with every file here, and a document in English loads no Chinese font. Of a
//! face of the host's only the family is known; it is taken to have the characters a font of its
//! kind has, and the text is laid out again once the host lent it.
//!
//! A text laid out with such a face asks for its file ([`FontFace::need_text`], [`FontFace::need_file`]);
//! a lookup alone asks for nothing. Until a file of the kit came, the page draws the characters it is needed for
//! with a font of its system, and the face lays out and draws those ([`FontDb::add_interim_glyphs`](crate::FontDb::add_interim_glyphs)).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use kition_fontbook::{Package, PackagedFont, kition_fonts};

use crate::FontFace;
use crate::fontdb::{Known, face_to_come, legacy_family, lock};

/// The fonts the kit brings (`kit.json` `resources`), in the order a character is looked for in them:
/// the kit's own, Chinese, the metric-compatible stand-ins for Office's fonts, the Japanese faces
/// Japanese text is drawn in ([`crate::word`]), Korean, Arabic, Thai, Devanagari, the signs of mathematics and
/// every other kind, and emoji last: that font has signs and digits too, which another one draws.
pub static PACKAGE: &[&PackagedFont] = &[
    &kition_fonts::SOURCE_SANS3_SEMIBOLD,
    &kition_fonts::SOURCE_SANS3_BOLD,
    &kition_fonts::SOURCE_SANS3_IT,
    &kition_fonts::SOURCE_SERIF4_REGULAR,
    &kition_fonts::SOURCE_SERIF4_IT,
    &kition_fonts::SOURCE_SERIF4_SEMIBOLD,
    &kition_fonts::SOURCE_SERIF4_BOLD,
    &kition_fonts::SOURCE_SERIF4_BOLD_IT,
    &kition_fonts::INTER_REGULAR,
    &kition_fonts::INTER_MEDIUM,
    &kition_fonts::INTER_SEMI_BOLD,
    &kition_fonts::JET_BRAINS_MONO_REGULAR,
    &kition_fonts::DROID_SANS_FALLBACK_FULL,
    &kition_fonts::CARLITO_REGULAR,
    &kition_fonts::CARLITO_BOLD,
    &kition_fonts::CARLITO_ITALIC,
    &kition_fonts::CARLITO_BOLD_ITALIC,
    &kition_fonts::CALADEA_REGULAR,
    &kition_fonts::CALADEA_BOLD,
    &kition_fonts::CALADEA_ITALIC,
    &kition_fonts::CALADEA_BOLD_ITALIC,
    &kition_fonts::ARIMO_VARIABLE,
    &kition_fonts::ARIMO_ITALIC_VARIABLE,
    &kition_fonts::TINOS_REGULAR,
    &kition_fonts::TINOS_BOLD,
    &kition_fonts::TINOS_ITALIC,
    &kition_fonts::COUSINE_REGULAR,
    &kition_fonts::BIZUD_MINCHO_REGULAR,
    &kition_fonts::SHIPPORI_MINCHO_REGULAR,
    &kition_fonts::BIZUDP_GOTHIC_REGULAR,
    &kition_fonts::NANUM_GOTHIC_REGULAR,
    &kition_fonts::NOTO_SANS_ARABIC_VARIABLE,
    &kition_fonts::NOTO_SANS_THAI_VARIABLE,
    &kition_fonts::NOTO_SANS_DEVANAGARI_VARIABLE,
    &kition_fonts::NOTO_SANS_MATH_REGULAR,
    &kition_fonts::NOTO_SANS_SYMBOLS2_REGULAR,
    &kition_fonts::NOTO_SANS_SYMBOLS_VARIABLE,
    &kition_fonts::NOTO_COL_RV1,
];

/// One face the host is asked for: a family it has, regular or bold, upright or italic. It lends
/// the nearest it has.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostFace {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

/// What texts need that is not here.
pub(crate) struct Wants {
    pub package: Package,
    /// The host's faces texts were laid out with since it was last asked.
    pub host: BTreeSet<HostFace>,
    /// Those it was asked for. Whether it lent one shows in the faces; one it did not is not
    /// waited for.
    pub asked: BTreeSet<HostFace>,
    /// Lookups answer with faces of the host's it was not asked for. Not between the asking and the
    /// answer: a host that is slow, or fails, leaves the text to the fonts that are here.
    pub offers: bool,
    /// The faces to come of the host's, each made once.
    faces: BTreeMap<HostFace, Option<Arc<FontFace>>>,
}

impl Default for Wants {
    fn default() -> Self {
        Self { package: Package::default(), host: BTreeSet::new(), asked: BTreeSet::new(), offers: true, faces: BTreeMap::new() }
    }
}

/// What a face to come is to be read from.
#[derive(Clone)]
enum Source {
    /// A file of the kit, by its place in [`PACKAGE`].
    File(usize, &'static PackagedFont),
    Host(HostFace),
}

/// The part of a [`FontFace`] whose file is not here.
#[derive(Clone)]
pub(crate) struct ToCome {
    source: Source,
    wants: Arc<Mutex<Wants>>,
}

impl ToCome {
    /// A text needs the face's file.
    pub fn want(&self) {
        let mut wants = lock(&self.wants);
        match &self.source {
            Source::File(at, _) => wants.package.want(*at),
            Source::Host(face) => {
                if !wants.asked.contains(face) {
                    wants.host.insert(face.clone());
                }
            }
        }
    }

    /// `text` is set in the face at `weight`: a text needs its file, and until that came a drawing of
    /// these characters. The host's own fonts it lends at once, and nothing is drawn for them.
    pub fn want_text(&self, weight: f32, text: impl IntoIterator<Item = char>) {
        match &self.source {
            Source::File(at, _) => lock(&self.wants).package.want_text(*at, weight.round() as u16, text),
            Source::Host(_) => self.want(),
        }
    }

    /// Whether the face has `c`: as its description says, or as a font of its kind does.
    pub fn covers(&self, c: char) -> bool {
        match &self.source {
            Source::File(_, font) => font.covers(c),
            Source::Host(face) => may_have(&face.family, c),
        }
    }

    pub fn is_of_host(&self) -> bool {
        matches!(self.source, Source::Host(_))
    }

    /// The room, in thousandths of an em, a character of East Asian text takes in the kit's file
    /// before it is here.
    pub fn room(&self, c: char) -> Option<u16> {
        match &self.source {
            Source::File(_, font) => is_east_asian(u32::from(c)).then(|| font.room_for(u32::from(c))),
            Source::Host(_) => None,
        }
    }

    /// Whether it is a face of the kit's file at `at`.
    pub fn is_file(&self, at: usize) -> bool {
        matches!(self.source, Source::File(file, _) if file == at)
    }
}

/// The faces of every file of the kit, to come, in its order: one for each style a variable font
/// names.
pub(crate) fn package_faces(wants: &Arc<Mutex<Wants>>) -> Vec<Arc<FontFace>> {
    let fonts: Vec<(usize, &'static PackagedFont)> = lock(wants).package.fonts().map(|(at, font, _)| (at, font)).collect();
    let face = |at: usize, font: &'static PackagedFont, style: &str, weight: u16| {
        // As the file's own names are read: name ID 1 when it differs from the family, which a
        // variable font has for its default style only.
        let own = !font.legacy_family.eq_ignore_ascii_case(font.family) && font.instances.is_empty();
        let legacy_family = if own { font.legacy_family.to_owned() } else { legacy_family(font.family, style) };
        let known = Known {
            family: font.family.to_owned(),
            style: style.to_owned(),
            aliases: font
                .names
                .iter()
                .filter(|name| !name.eq_ignore_ascii_case(font.family) && !name.eq_ignore_ascii_case(&legacy_family))
                .map(|name| (*name).to_owned())
                .collect(),
            legacy_family,
            weight: f32::from(weight),
            italic: font.italic,
        };
        face_to_come(known, ToCome { source: Source::File(at, font), wants: Arc::clone(wants) })
    };
    fonts
        .into_iter()
        .flat_map(|(at, font)| {
            let styles = if font.instances.is_empty() { vec![(font.style, font.weight)] } else { font.instances.to_vec() };
            styles.into_iter().filter_map(move |(style, weight)| face(at, font, style, weight)).collect::<Vec<_>>()
        })
        .collect()
}

/// The host's `face`, to come; `None` once it was asked for it.
pub(crate) fn host_face(wants: &Arc<Mutex<Wants>>, face: HostFace, local_names: &[String]) -> Option<Arc<FontFace>> {
    let mut held = lock(wants);
    if !held.offers || held.asked.contains(&face) {
        return None;
    }
    let make = || {
        let style = crate::word::style_name(face.bold, face.italic);
        let known = Known {
            family: face.family.clone(),
            style: style.to_owned(),
            legacy_family: face.family.clone(),
            aliases: local_names.to_vec(),
            weight: if face.bold { 700.0 } else { 400.0 },
            italic: face.italic,
        };
        face_to_come(known, ToCome { source: Source::Host(face.clone()), wants: Arc::clone(wants) })
    };
    held.faces.entry(face.clone()).or_insert_with(make).clone()
}

/// The families the host can lend, each found by any of its names.
#[derive(Default)]
pub(crate) struct Lendable {
    families: Vec<(String, Vec<String>)>,
    by_name: HashMap<String, usize>,
}

impl Lendable {
    pub fn new(families: Vec<(String, Vec<String>)>) -> Self {
        let mut by_name = HashMap::new();
        for (at, (family, local_names)) in families.iter().enumerate() {
            for name in std::iter::once(family).chain(local_names) {
                by_name.entry(name.to_lowercase()).or_insert(at);
            }
        }
        Self { families, by_name }
    }

    pub fn families(&self) -> &[(String, Vec<String>)] {
        &self.families
    }

    pub fn find(&self, name: &str) -> Option<&(String, Vec<String>)> {
        if self.families.is_empty() {
            return None;
        }
        self.families.get(*self.by_name.get(&name.to_lowercase())?)
    }
}

thread_local! {
    static FOR_OUTPUT: Cell<bool> = const { Cell::new(false) };
}

/// Runs `make`, which lays a document out for a file or a printer, with the fonts of the host that
/// are here: nobody waits for one that is to come before the pages go out.
pub fn for_output<R>(make: impl FnOnce() -> R) -> R {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            FOR_OUTPUT.set(self.0);
        }
    }
    let _before = Before(FOR_OUTPUT.replace(true));
    make()
}

pub(crate) fn is_for_output() -> bool {
    FOR_OUTPUT.get()
}

/// Whether a font called `family` can be expected to have `c`: what is assumed of a face the host
/// has not lent yet. A wrong yes costs a font that is then not used; a wrong no would keep the text
/// from its own font, so only what is certain is left out.
fn may_have(family: &str, c: char) -> bool {
    let code = u32::from(c);
    if is_emoji(code) {
        return family.to_ascii_lowercase().contains("emoji");
    }
    if crate::word::is_known_east_asian(family) {
        // Their repertoires hold letters, signs and symbols, but no other complex script and no
        // characters of their own.
        return !matches!(code, 0x0530..=0x10FF | 0x1200..=0x1CFF | 0xE000..=0xF8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF);
    }
    !(is_east_asian(code) && LATIN_FAMILIES.iter().any(|name| name.eq_ignore_ascii_case(family)))
}

/// Pictures, which a font of its own draws, and in colour where the system has one.
fn is_emoji(code: u32) -> bool {
    matches!(code, 0x1F000..=0x1FAFF)
}

fn is_east_asian(code: u32) -> bool {
    matches!(code, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// The Latin fonts documents name for Chinese text too, which have none.
const LATIN_FAMILIES: &[&str] = &[
    "Aptos",
    "Aptos Display",
    "Arial",
    "Book Antiqua",
    "Calibri",
    "Calibri Light",
    "Cambria",
    "Cambria Math",
    "Candara",
    "Carlito",
    "Century",
    "Consolas",
    "Constantia",
    "Corbel",
    "Courier New",
    "Garamond",
    "Georgia",
    "Helvetica",
    "Helvetica Neue",
    "Liberation Sans",
    "Liberation Serif",
    "Menlo",
    "Palatino Linotype",
    "Segoe UI",
    "Symbol",
    "Tahoma",
    "Times",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
    "Webdings",
    "Wingdings",
];

/// The families a host may have for a character no font of the kit has, by its script, on every
/// system. A character of a document's own font (private use) has none.
pub(crate) fn host_fallbacks(c: char) -> &'static [&'static str] {
    const ARABIC: &[&str] = &["Noto Naskh Arabic", "Noto Sans Arabic", "Geeza Pro", "Tahoma", "Segoe UI", "Arial", "DejaVu Sans"];
    const HEBREW: &[&str] = &["Noto Sans Hebrew", "Arial Hebrew", "Tahoma", "Segoe UI", "Arial", "DejaVu Sans"];
    const DEVANAGARI: &[&str] = &["Noto Sans Devanagari", "Kohinoor Devanagari", "Nirmala UI", "Mangal"];
    const BENGALI: &[&str] = &["Noto Sans Bengali", "Kohinoor Bangla", "Nirmala UI", "Vrinda"];
    const GURMUKHI: &[&str] = &["Noto Sans Gurmukhi", "Mukta Mahee", "Gurmukhi MN", "Nirmala UI", "Raavi"];
    const GUJARATI: &[&str] = &["Noto Sans Gujarati", "Kohinoor Gujarati", "Nirmala UI", "Shruti"];
    const ORIYA: &[&str] = &["Noto Sans Oriya", "Oriya Sangam MN", "Nirmala UI", "Kalinga"];
    const TAMIL: &[&str] = &["Noto Sans Tamil", "Tamil Sangam MN", "Nirmala UI", "Latha"];
    const TELUGU: &[&str] = &["Noto Sans Telugu", "Kohinoor Telugu", "Nirmala UI", "Gautami"];
    const KANNADA: &[&str] = &["Noto Sans Kannada", "Kannada Sangam MN", "Nirmala UI", "Tunga"];
    const MALAYALAM: &[&str] = &["Noto Sans Malayalam", "Malayalam Sangam MN", "Nirmala UI", "Kartika"];
    const SINHALA: &[&str] = &["Noto Sans Sinhala", "Sinhala Sangam MN", "Nirmala UI", "Iskoola Pota"];
    const THAI: &[&str] = &["Noto Sans Thai", "Thonburi", "Leelawadee UI", "Tahoma"];
    const LAO: &[&str] = &["Noto Sans Lao", "Lao Sangam MN", "Leelawadee UI"];
    const TIBETAN: &[&str] = &["Noto Serif Tibetan", "Kailasa", "Microsoft Himalaya"];
    const MYANMAR: &[&str] = &["Noto Sans Myanmar", "Myanmar Sangam MN", "Myanmar Text"];
    const KHMER: &[&str] = &["Noto Sans Khmer", "Khmer Sangam MN", "Leelawadee UI"];
    const MONGOLIAN: &[&str] = &["Noto Sans Mongolian", "Mongolian Baiti"];
    const HAN: &[&str] = &[
        "PingFang SC",
        "Microsoft YaHei",
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "Songti SC",
        "SimSun-ExtB",
        "Hiragino Sans",
        "Arial Unicode MS",
    ];
    const EMOJI: &[&str] = &["Noto Emoji", "Segoe UI Emoji"];
    const OTHER: &[&str] =
        &["Segoe UI Symbol", "Apple Symbols", "Noto Sans Symbols", "Noto Sans Symbols 2", "Noto Sans", "DejaVu Sans", "Arial Unicode MS"];
    match u32::from(c) {
        0..=0x20 | 0x7F..=0xA0 | 0xE000..=0xF8FF | 0xF0000.. => &[],
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => HEBREW,
        0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => ARABIC,
        0x0900..=0x097F | 0xA8E0..=0xA8FF => DEVANAGARI,
        0x0980..=0x09FF => BENGALI,
        0x0A00..=0x0A7F => GURMUKHI,
        0x0A80..=0x0AFF => GUJARATI,
        0x0B00..=0x0B7F => ORIYA,
        0x0B80..=0x0BFF => TAMIL,
        0x0C00..=0x0C7F => TELUGU,
        0x0C80..=0x0CFF => KANNADA,
        0x0D00..=0x0D7F => MALAYALAM,
        0x0D80..=0x0DFF => SINHALA,
        0x0E00..=0x0E7F => THAI,
        0x0E80..=0x0EFF => LAO,
        0x0F00..=0x0FFF => TIBETAN,
        0x1000..=0x109F => MYANMAR,
        0x1780..=0x17FF => KHMER,
        0x1800..=0x18AF => MONGOLIAN,
        code if is_emoji(code) => EMOJI,
        code if is_east_asian(code) => HAN,
        _ => OTHER,
    }
}

#[cfg(test)]
#[path = "tests_to_come.rs"]
mod tests;
