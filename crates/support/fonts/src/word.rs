//! Word-processor font resolution: map a requested family + bold/italic to an available face,
//! with metric-compatible substitutes for common proprietary document fonts, and word-processor
//! line metrics (Windows ascent/descent, which single line spacing uses).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skrifa::raw::TableProvider;

use crate::{FaceRef, FontDb};

/// A requested font resolved to a face.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    pub face: FaceRef,
    /// The face isn't bold but bold was asked for: embolden when drawing.
    pub synth_bold: bool,
    /// The face isn't italic but italic was asked for: slant when drawing.
    pub synth_italic: bool,
    /// The requested family wasn't available.
    pub substituted: bool,
}

/// 宋体 and its relatives: drawn in the installed Songti SC, then STSong (华文宋体), then open Song
/// faces. The height of their lines is that of 宋体 whichever draws them ([`measured_line_metrics`]).
const SONG: &[&str] = &["Songti SC", "STSong", "Noto Serif CJK SC", "Source Han Serif SC", "Source Han Serif CN"];

/// 黑体: drawn in a Hei face about one em tall; Heiti SC is the installed face closest to it.
const HEI: &[&str] = &["Heiti SC", "STHeiti"];
/// 楷体: the installed STKaiti (华文楷体), one em tall.
const KAI: &[&str] = &["STKaiti", "Kaiti SC"];
/// 仿宋: STFangsong (华文仿宋) when installed, else a Song face of the same one-em height.
const FANGSONG: &[&str] = &["STFangsong", "STSong", "Songti SC"];

/// 新細明體 (PMingLiU) and its relatives: drawn in the installed Songti TC, whose
/// Windows ascent plus descent is one em.
const MING: &[&str] = &["Songti TC", "STSong", "Noto Serif CJK TC", "Source Han Serif TC"];

/// The family an installed macOS face goes by, for the Chinese name documents call it: the face
/// itself, not a substitute (its name table holds the Chinese name for old systems only).
fn own_name(family: &str) -> Option<&'static str> {
    match family {
        "华文宋体" => Some("STSong"),
        "华文楷体" => Some("STKaiti"),
        "华文仿宋" => Some("STFangsong"),
        "华文细黑" => Some("STXihei"),
        _ => None,
    }
}

/// The faces to try for a missing Chinese family Word documents name (lowercased): macOS faces by
/// their Chinese names, then Song, Ming, Hei, Kai or FangSong by name, and other Chinese names by
/// the style they name (方正小标宋简体 is a Song face, 方正黑体_GBK a Hei one). `None` for other
/// families: they are drawn in the sans fallback, the English names KaiTi_GB2312 and
/// FangSong_GB2312 included (the latter at 微软雅黑's line height, [`measured_line_metrics`]).
fn regional_list(f: &str) -> Option<&'static [&'static str]> {
    match f {
        "冬青黑体简体中文" | "冬青黑体" => Some(&["Hiragino Sans GB"]),
        "华文黑体" | "华文细黑" | "stxihei" => Some(&["STXihei", "STHeiti", "Heiti SC"]),
        "华文行楷" | "stxingkai" => Some(&["Xingkai SC", "STXingkai"]),
        "隶书" | "lisu" => Some(&["Baoli SC"]),
        // Japanese names drawn in Hiragino; other Japanese names (MS Gothic, 游明朝, Yu Gothic…)
        // go to the sans fallback.
        "ｍｓ 明朝" | "ＭＳ 明朝" | "ms mincho" | "meiryo" => Some(&["Hiragino Sans", "Hiragino Kaku Gothic ProN"]),
        "ヒラギノ角ゴ pro w3" | "ヒラギノ角ゴ pro" | "ヒラギノ角ゴ pron w3" | "ヒラギノ角ゴ pron" => {
            Some(&["Hiragino Kaku Gothic Pro", "Hiragino Kaku Gothic ProN", "Hiragino Sans"])
        }
        "宋体" | "simsun" | "新宋体" | "nsimsun" | "华文中宋" | "stzhongsong" => Some(SONG),
        "pmingliu" | "mingliu" | "新細明體" | "細明體" | "新细明体" | "细明体" => Some(MING),
        "黑体" | "simhei" => Some(HEI),
        "楷体" | "kaiti" => Some(KAI),
        "仿宋" | "fangsong" => Some(FANGSONG),
        "kaiti_gb2312" | "fangsong_gb2312" => None,
        // 微软雅黑 has a YaHei face of its own: the sans fallback stands in for it.
        _ if f.contains("雅黑") => None,
        _ if f.contains("仿宋") => Some(FANGSONG),
        _ if f.contains('宋') => Some(SONG),
        _ if f.contains('黑') => Some(HEI),
        _ if f.contains('楷') => Some(KAI),
        _ => None,
    }
}

/// Substitutes to try, in order, for a family that isn't installed: Calibri and Aptos in
/// Helvetica Neue (after the metric-compatible Carlito), and every other missing Latin family
/// (Cambria, Consolas, Segoe UI, Garamond…) in PingFang SC. Where PingFang SC isn't installed,
/// open fonts that are metric-compatible or of the same style follow (Caladea ↔ Cambria,
/// Liberation ↔ Arial / Times New Roman / Courier New), then common system fonts, then the kit's
/// own families.
fn substitutes(family: &str) -> &'static [&'static str] {
    const CALIBRI: &[&str] =
        &["Carlito", "Helvetica Neue", "Times New Roman", "Arial", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];
    const SANS: &[&str] = &["PingFang SC", "Helvetica Neue", "Arial", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];
    const SERIF: &[&str] =
        &["PingFang SC", "Caladea", "Times New Roman", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    const MONO: &[&str] = &["PingFang SC", "Cousine", "Liberation Mono", "Menlo", "Courier New", "DejaVu Sans Mono", "JetBrains Mono"];
    const COURIER: &[&str] = &["Courier New", "Cousine", "Liberation Mono", "Menlo", "DejaVu Sans Mono", "JetBrains Mono"];
    // Equations: drawn in a math face, not the missing-family fallback.
    const MATH: &[&str] = &["Caladea", "Times New Roman", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    const ARIAL: &[&str] = &["Arimo", "Liberation Sans", "Helvetica", "Helvetica Neue", "Source Sans 3"];
    const TIMES: &[&str] = &["Tinos", "Liberation Serif", "Times", "Source Serif 4"];
    const SYMBOL: &[&str] = &["Apple Symbols", "Segoe UI Symbol", "DejaVu Sans", "Noto Sans Symbols", "Source Sans 3"];
    // Persian / Arabic document fonts. Naskh (book) faces such as B Nazanin, B Lotus, B Zar and
    // Traditional Arabic, then the sans faces (B Yekan, B Titr, IRANSans) people use for
    // headings and screens. Open fonts with full Persian coverage first.
    const NASKH: &[&str] = &["Noto Naskh Arabic", "XB Zar", "XB Niloofar", "Amiri", "Vazirmatn", "Noto Sans Arabic", "DejaVu Sans", "Source Serif 4"];
    const ARABIC_SANS: &[&str] = &["Vazirmatn", "Sahel", "Shabnam", "Samim", "Noto Sans Arabic", "Noto Naskh Arabic", "DejaVu Sans", "Source Sans 3"];
    let f = family.to_ascii_lowercase();
    if is_persian_naskh(&f) {
        return NASKH;
    }
    if is_persian_sans(&f) {
        return ARABIC_SANS;
    }
    if let Some(list) = regional_list(&f) {
        return list;
    }
    match f.as_str() {
        "calibri" | "calibri light" | "aptos" | "aptos display" | "aptos narrow" => CALIBRI,
        "cambria math" => MATH,
        "arial" | "helvetica" | "arial nova" => ARIAL,
        "times new roman" | "times" => TIMES,
        "courier new" => COURIER,
        "consolas" | "lucida console" | "cascadia code" | "cascadia mono" => MONO,
        // Symbol-encoded fonts keep a symbol face; Segoe UI Symbol, which holds text too, is a
        // missing Latin family like the others.
        "symbol" | "wingdings" | "webdings" => SYMBOL,
        "cambria"
        | "georgia"
        | "garamond"
        | "book antiqua"
        | "palatino linotype"
        | "constantia"
        | "baskerville old face"
        | "century"
        | "century schoolbook"
        | "bookman old style"
        | "sitka text"
        | "sitka"
        | "aptos serif" => SERIF,
        _ if f.contains("mono") || f.contains("code") => MONO,
        _ if f.contains("serif") && !f.contains("sans") => SERIF,
        _ => SANS,
    }
}

/// Whether a Latin family has a face of its own kind to stand in for it ([`substitutes`]) when it
/// is missing, not the fallback for families nobody knows.
fn has_latin_stand_in(family: &str) -> bool {
    matches!(
        family.to_ascii_lowercase().as_str(),
        "calibri"
            | "calibri light"
            | "aptos"
            | "aptos display"
            | "aptos narrow"
            | "cambria math"
            | "arial"
            | "helvetica"
            | "times new roman"
            | "times"
            | "courier new"
    )
}

/// Naskh-style Persian/Arabic document fonts (the "B …" family names come from the common
/// Persian font packs; matched by name only).
fn is_persian_naskh(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b nazanin",
        "b lotus",
        "b zar",
        "b mitra",
        "b badr",
        "b yagut",
        "b roya",
        "b compset",
        "b nazanin bold",
        "b lotus bold",
        "nazanin",
        "lotus",
        "zar",
        "mitra",
        "badr",
        "yagut",
        "roya",
        "ir nazanin",
        "ir lotus",
        "ir zar",
        "ir mitra",
        "ir badr",
        "irnazanin",
        "irlotus",
        "irzar",
        "irmitra",
        "irbadr",
        "traditional arabic",
        "simplified arabic",
        "arabic typesetting",
        "sakkal majalla",
        "adobe arabic",
        "andalus",
        "times new roman (arabic)",
    ];
    NAMES.contains(&f)
}

/// Sans Persian/Arabic fonts for headings and screens.
fn is_persian_sans(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b yekan",
        "b titr",
        "b homa",
        "b koodak",
        "b traffic",
        "b jadid",
        "b elham",
        "b kamran",
        "b davat",
        "b ferdosi",
        "yekan",
        "titr",
        "homa",
        "koodak",
        "traffic",
        "ir titr",
        "ir homa",
        "irtitr",
        "irhoma",
        "iransans",
        "iransansweb",
        "iran sans",
        "iranyekan",
        "iran yekan",
        "iranyekanweb",
        "dana",
        "estedad",
        "dubai",
        "aldhabi",
        "urdu typesetting",
        "arabic transparent",
    ];
    NAMES.contains(&f) || f.starts_with("iransans") || f.starts_with("iranyekan")
}

pub(crate) fn style_name(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    }
}

/// Resolve `family` with bold/italic to a face (memoised).
pub fn resolve(family: &str, bold: bool, italic: bool) -> Resolved {
    static CACHE: OnceLock<Mutex<HashMap<(String, bool, bool), (u64, Resolved)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (family.to_string(), bold, italic);
    let db = FontDb::global();
    let answers = db.answers();
    if let Some((cached_answers, r)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
        && *cached_answers == answers
    {
        return *r;
    }
    // A face without an OS/2 table (the old Courier of macOS) is not used: its family is missing.
    let available = |name: &str| {
        db.has_family(name)
            .then(|| db.face(name, style_name(bold, italic)))
            .filter(|face| face.named(name) && face.skrifa().is_some_and(|f| f.os2().is_ok()))
    };
    let requested = available(family).or_else(|| own_name(family).and_then(available));
    let substituted = requested.is_none();
    let face = requested
        .or_else(|| substitutes(family).iter().find_map(|name| available(name)))
        .unwrap_or_else(|| db.face(crate::FALLBACK_FAMILY, style_name(bold, italic)));
    let r = Resolved { synth_bold: bold && face.weight < 600.0, synth_italic: italic && !face.italic, substituted, face: FaceRef::of(&face) };
    // A font may load while resolving. Keeping what held before the lookup
    // makes that entry stale instead of caching a result across a concurrent registration.
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (answers, r));
    r
}

/// The regional repertoire declared by a Word font-table character set.
pub fn charset_language(charset: u8) -> Option<&'static str> {
    match charset {
        0x80 => Some("ja"),
        0x81 | 0x82 => Some("ko"),
        0x86 => Some("zh-CN"),
        0x88 => Some("zh-TW"),
        _ => None,
    }
}

pub(crate) fn charset_fallback(db: &FontDb, charset: u8, bold: bool, italic: bool) -> Option<Resolved> {
    let language = charset_language(charset)?;
    let sample = match language {
        "ja" => '\u{3042}',
        "ko" => '\u{ac00}',
        _ => '\u{4e2d}',
    };
    east_asian_fallback(db, Some(language), sample, bold, italic)
}

/// A missing declared East Asian family keeps its repertoire for Latin text and
/// paragraph marks too. Installed requested families always take precedence.
pub fn resolve_with_charset(family: &str, charset: Option<u8>, bold: bool, italic: bool) -> Resolved {
    let requested = resolve(family, bold, italic);
    if !requested.substituted {
        return requested;
    }
    if let Some(song) = regional_substitute(FontDb::global(), family, '\u{4e2d}', bold, italic) {
        return song;
    }
    charset.and_then(|value| charset_fallback(FontDb::global(), value, bold, italic)).unwrap_or(requested)
}

/// Whether a missing family of no known style is drawn as Song for Chinese text: the document's
/// font table declares it a Simplified Chinese font (`charset` 0x86) of the Song kind of PANOSE
/// classification (text family, serif style "no fit", a weight). Others go to the sans fallback.
pub fn declared_song(family: &str, charset: Option<u8>, panose: Option<&str>) -> bool {
    let lower = family.to_ascii_lowercase();
    let byte = |i: usize| panose.and_then(|p| p.get(2 * i..2 * i + 2)).and_then(|h| u8::from_str_radix(h, 16).ok());
    charset == Some(0x86)
        && (byte(0), byte(1)) == (Some(2), Some(1))
        && byte(2).is_some_and(|weight| weight != 0)
        && regional_list(&lower).is_none()
        && !matches!(lower.as_str(), "kaiti_gb2312" | "fangsong_gb2312")
        && !lower.contains("雅黑")
        && resolve(family, false, false).substituted
}

/// Resolve an East Asian font slot before falling back by individual character. A
/// Latin face loaded earlier must not choose the regional forms of Han characters.
pub fn resolve_east_asian(family: &str, language: Option<&str>, sample: char, bold: bool, italic: bool) -> Resolved {
    let requested = resolve(family, bold, italic);
    if !requested.substituted && (sample.is_whitespace() || requested.face.covers(sample)) {
        return requested;
    }
    if let Some(song) = regional_substitute(FontDb::global(), family, sample, bold, italic) {
        return song;
    }
    // An installed font without the character (a Latin font named for Chinese text), or the face
    // standing in for a known family without it (Hiragino for MS Mincho has no 导; Calibri's has
    // no Chinese): the Chinese is drawn in a Song face; only other missing families go to the
    // sans fallback.
    if (!requested.substituted || regional_list(&family.to_ascii_lowercase()).is_some() || has_latin_stand_in(family))
        && simplified_chinese(language, sample)
        && let Some(song) = regional_substitute(FontDb::global(), "宋体", sample, bold, italic)
    {
        return song;
    }
    east_asian_fallback(FontDb::global(), language, sample, bold, italic).unwrap_or(requested)
}

/// The families that may stand in for `family` when it is missing (the substitutes Word documents
/// are drawn with here, and, in the East Asian slot, the Song faces Chinese text falls back to):
/// what a host that does not say which families it can lend is asked for besides `family` itself
/// (engine contract E9b), so a document lays out as it does where those faces are installed. One
/// that does is asked only for the first of them it has ([`FontDb::ask_host`]).
pub fn stand_ins(family: &str, east_asian_slot: bool) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = substitutes(family).to_vec();
    if east_asian_slot || is_east_asian_family(family) {
        names.extend(SONG.iter().chain(MING));
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(name.to_ascii_lowercase()));
    names
}

/// Whether `family` is a font for Chinese, Japanese or Korean text: a name written in those
/// scripts (宋体, ＭＳ 明朝), a known one (SimSun, Microsoft YaHei, PingFang SC, Yu Gothic…), or an
/// installed face that declares an East Asian code page. Choosing such a font for text sets its
/// East Asian font too.
pub fn is_east_asian_family(family: &str) -> bool {
    if is_known_east_asian(family) {
        return true;
    }
    let db = FontDb::global();
    db.has_family(family) && {
        let face = db.face(family, "Regular");
        face.named(family) && face.skrifa().is_some_and(|font| declares_east_asian_code_page(&font))
    }
}

/// [`is_east_asian_family`] by the name alone.
pub(crate) fn is_known_east_asian(family: &str) -> bool {
    let f = family.trim().to_ascii_lowercase();
    if f.chars()
        .any(|c| matches!(u32::from(c), 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF01..=0xFF60))
    {
        return true;
    }
    if regional_list(&f).is_some() {
        return true;
    }
    const NAMES: &[&str] = &[
        "simsun",
        "nsimsun",
        "simhei",
        "kaiti",
        "fangsong",
        "kaiti_gb2312",
        "fangsong_gb2312",
        "dengxian",
        "dengxian light",
        "microsoft yahei",
        "microsoft yahei ui",
        "microsoft yahei light",
        "microsoft jhenghei",
        "pmingliu",
        "mingliu",
        "ms gothic",
        "ms pgothic",
        "ms mincho",
        "ms pmincho",
        "ms ui gothic",
        "yu gothic",
        "yu mincho",
        "meiryo",
        "meiryo ui",
        "malgun gothic",
        "batang",
        "gulim",
        "dotum",
        "gungsuh",
        "nanumgothic",
        "stsong",
        "stheiti",
        "stkaiti",
        "stfangsong",
        "stxihei",
        "stzhongsong",
        "stxingkai",
        "droid sans fallback",
        "biz udmincho",
        "biz udpgothic",
        "shippori mincho",
    ];
    const PREFIXES: &[&str] = &[
        "pingfang",
        "hiragino",
        "songti",
        "heiti",
        "kaiti ",
        "noto sans cjk",
        "noto serif cjk",
        "source han",
        "apple sd gothic",
        "lantinghei",
        "yuanti",
        "xingkai",
    ];
    NAMES.contains(&f.as_str()) || PREFIXES.iter().any(|p| f.starts_with(p))
}

/// The family that draws `family` here when it is not that family itself (a missing family's
/// substitute: Carlito for Calibri, Droid Sans Fallback for 宋体 in the web build); `None` when the
/// family is there. `east_asian`: for Chinese text (the face for 中), else for Latin text.
pub fn shown_family(family: &str, east_asian: bool) -> Option<String> {
    let resolved = if east_asian { resolve_east_asian(family, Some("zh-CN"), '\u{4e2d}', false, false) } else { resolve(family, false, false) };
    let face = resolved.face.get();
    (!face.named(family)).then(|| face.family.clone())
}

/// The face for a character the run's font lacks (outside complex scripts): arrows, enclosed
/// numbers and other symbols are drawn in a Song face, then PingFang SC, then Arial Unicode MS
/// (white triangles ◁ ▷, which neither has). The installed one-em STSong stands in for the Song
/// face. `None`: none covers it.
pub fn symbol_fallback(c: char, bold: bool, italic: bool) -> Option<Resolved> {
    symbol_fallback_in(FontDb::global(), c, bold, italic)
}

pub(crate) fn symbol_fallback_in(db: &FontDb, c: char, bold: bool, italic: bool) -> Option<Resolved> {
    ["STSong", "PingFang SC", "Arial Unicode MS"].iter().find_map(|candidate| {
        if !db.has_family(candidate) {
            return None;
        }
        let face = db.face(candidate, style_name(bold, italic));
        (face.named(candidate) && face.covers(c)).then(|| Resolved {
            synth_bold: bold && face.weight < 600.0,
            synth_italic: italic && !face.italic,
            substituted: true,
            face: FaceRef::of(&face),
        })
    })
}

/// Whether `family` is Cambria Math, missing here: what stands in for it has more characters than the
/// math face its text is drawn in ([`in_math_text_face`]).
pub fn stands_for_math_text(family: &str) -> bool {
    family.eq_ignore_ascii_case("Cambria Math") && resolve(family, false, false).substituted
}

/// Whether the math face Cambria Math's text is drawn in has `c`: the letters of English and Greek,
/// digits, math alphabets and the signs of formulas. What it lacks, accented and Cyrillic letters,
/// other punctuation and shapes, is drawn in the face for signs ([`symbol_fallback`]).
pub fn in_math_text_face(c: char) -> bool {
    matches!(u32::from(c),
        0x20..=0x7e | 0xa0 | 0xac..=0xad | 0xb0..=0xb1 | 0xd7 | 0xf0 | 0xf7 | 0x131
        | 0x391..=0x3a9 | 0x3b1..=0x3c9 | 0x3d1 | 0x3d5..=0x3d6 | 0x3dc | 0x3f0..=0x3f1 | 0x3f5
        | 0x2010..=0x2011 | 0x2020..=0x2021 | 0x2102..=0x2103 | 0x2107 | 0x2109..=0x2113 | 0x2115 | 0x2118..=0x211d
        | 0x2124 | 0x2127..=0x2129 | 0x212b..=0x2138 | 0x2190..=0x219e | 0x21a0 | 0x21a2..=0x21a4 | 0x21a6
        | 0x21a9..=0x21ae | 0x21b0..=0x21b3 | 0x21b6..=0x21b7 | 0x21ba..=0x21c4 | 0x21c6..=0x21d5 | 0x21da..=0x21dd
        | 0x21e0 | 0x21e2 | 0x2200..=0x2209 | 0x220b..=0x220c | 0x220e..=0x2222 | 0x2224..=0x2238 | 0x223c..=0x223d
        | 0x2240..=0x2241 | 0x2243..=0x2245 | 0x2247..=0x224a | 0x224d..=0x2253 | 0x2256..=0x2257 | 0x225c
        | 0x2260..=0x2262 | 0x2264..=0x2273 | 0x2276..=0x2277 | 0x227a..=0x228b | 0x228e..=0x229b | 0x229d..=0x22a3
        | 0x22a5 | 0x22a8..=0x22aa | 0x22ac..=0x22af | 0x22b2..=0x22b5 | 0x22b8 | 0x22ba | 0x22be..=0x22e3
        | 0x22e6..=0x22f1 | 0x25b3 | 0x27f5..=0x27fc | 0x2a00..=0x2a06 | 0x1d400..=0x1d7ff)
}

/// Whether [`east_asian_fallback`] would pick a Simplified Chinese face for `sample`.
fn simplified_chinese(language: Option<&str>, sample: char) -> bool {
    let language = language.unwrap_or("").to_ascii_lowercase();
    !(language.starts_with("ja")
        || language.starts_with("ko")
        || language.starts_with("zh-tw")
        || language.starts_with("zh-hk")
        || language.contains("hant")
        || matches!(sample as u32, 0x3040..=0x30ff | 0x31f0..=0x31ff | 0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af))
}

/// A missing Chinese family of a known style (宋体, 新細明體, 黑体, 楷体, 仿宋 and their relatives) drawn in
/// the first installed face of its style that has `sample`, before the sans regional fallback.
/// `None` for other families.
pub(crate) fn regional_substitute(db: &FontDb, family: &str, sample: char, bold: bool, italic: bool) -> Option<Resolved> {
    regional_list(&family.to_ascii_lowercase())?.iter().find_map(|candidate| {
        if !db.has_family(candidate) {
            return None;
        }
        let face = db.face(candidate, style_name(bold, italic));
        (face.named(candidate) && (sample.is_whitespace() || face.covers(sample))).then(|| Resolved {
            synth_bold: bold && face.weight < 600.0,
            synth_italic: italic && !face.italic,
            substituted: true,
            face: FaceRef::of(&face),
        })
    })
}

pub(crate) fn east_asian_fallback(db: &FontDb, language: Option<&str>, sample: char, bold: bool, italic: bool) -> Option<Resolved> {
    let language = language.unwrap_or("").to_ascii_lowercase();
    let candidates: &[&str] = if language.starts_with("ja") || matches!(sample as u32, 0x3040..=0x30ff | 0x31f0..=0x31ff) {
        &[
            "Hiragino Mincho ProN",
            "Yu Mincho",
            "Noto Serif CJK JP",
            "Source Han Serif JP",
            "Hiragino Sans",
            "Noto Sans CJK JP",
            "Source Han Sans JP",
            "BIZ UDMincho",
        ]
    } else if language.starts_with("ko") || matches!(sample as u32, 0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af) {
        &["Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR", "Source Han Sans KR"]
    } else if language.starts_with("zh-tw") || language.starts_with("zh-hk") || language.contains("hant") {
        &["PingFang TC", "Microsoft JhengHei", "Noto Sans CJK TC", "Source Han Sans TC", "Heiti TC"]
    } else {
        &["PingFang SC", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC", "Source Han Sans CN", "Heiti SC", "Droid Sans Fallback"]
    };
    for candidate in candidates {
        if db.has_family(candidate) {
            let face = db.face(candidate, style_name(bold, italic));
            if face.named(candidate) && (sample.is_whitespace() || face.covers(sample)) {
                return Some(Resolved {
                    synth_bold: bold && face.weight < 600.0,
                    synth_italic: italic && !face.italic,
                    substituted: true,
                    face: FaceRef::of(&face),
                });
            }
        }
    }
    None
}

/// The standard Unicode character for a Symbol or Wingdings character stored the way Word stores
/// it, as the private-use code U+F000 + the font's own code (U+F0B7 is the Symbol bullet). Used
/// when that font isn't installed: a substitute draws something else, or nothing, at the
/// private-use code. `None` for other fonts and for codes not in the table.
pub fn symbol_font_char(family: &str, c: char) -> Option<char> {
    let code = u32::from(c).checked_sub(0xF000)?;
    let u = match (family.to_ascii_lowercase().as_str(), code) {
        // Adobe Symbol encoding.
        ("symbol", 0xA7) => '\u{2663}',
        ("symbol", 0xA8) => '\u{2666}',
        ("symbol", 0xA9) => '\u{2665}',
        ("symbol", 0xAA) => '\u{2660}',
        ("symbol", 0xAE) => '\u{2192}',
        ("symbol", 0xB7) => '\u{2022}',
        ("symbol", 0xD7) => '\u{22C5}',
        ("symbol", 0xE0) => '\u{25CA}',
        // Wingdings characters common as list bullets.
        ("wingdings", 0x6C) => '\u{25CF}',
        ("wingdings", 0x6E) => '\u{25A0}',
        ("wingdings", 0x76) => '\u{2756}',
        ("wingdings", 0xA7) => '\u{25AA}',
        ("wingdings", 0xD8) => '\u{27A2}',
        ("wingdings", 0xFC) => '\u{2714}',
        _ => return None,
    };
    Some(u)
}

/// Single line spacing of a font for East Asian text, as a multiple of its Windows ascent plus
/// descent (the same across East Asian fonts).
const EAST_ASIAN_LINE_FACTOR: f64 = 1.3;

/// OS/2 `ulCodePageRange1` bits of the East Asian code pages: 932 (Japanese), 936 (Chinese
/// Simplified), 949 (Korean Wansung), 950 (Chinese Traditional) and 1361 (Korean Johab).
const EAST_ASIAN_CODE_PAGES: u32 = 0b1_1111 << 17;

/// Whether a font declares an East Asian code page, which is what makes a font one for East
/// Asian text in its line height, whatever text it draws.
fn declares_east_asian_code_page(f: &skrifa::FontRef<'_>) -> bool {
    f.os2().ok().and_then(|o| o.ul_code_page_range_1()).is_some_and(|pages| pages & EAST_ASIAN_CODE_PAGES != 0)
}

/// Line metrics for a face in font units: (ascent, descent), both positive, the way word
/// processors measure single line spacing: hhea values plus line gap (OS/2 usWinAscent and
/// usWinDescent when those are missing), and for a font that declares an East Asian code page,
/// Line metrics (ascent, descent, in em) of families drawn in faces of their own that nothing
/// installed here matches (9 to 22 pt, single lines): 仿宋 in a face 1.113 em from Windows
/// ascent to descent with the East Asian single-line factor (about 1.45 em), 微软雅黑 in one
/// 1.58 em tall. `None` for families whose stand-in already has the right metrics.
pub fn measured_line_metrics(family: &str) -> Option<(f64, f64)> {
    let (ascent, descent) = match family.to_ascii_lowercase().as_str() {
        // FangSong_GB2312 (the English name) is drawn in the 微软雅黑 face.
        // It stands 1.097 em above the baseline and 0.484 em below.
        "微软雅黑" | "microsoft yahei" | "微软雅黑 light" | "microsoft yahei light" | "microsoft yahei ui" | "fangsong_gb2312" => {
            return Some((1.097, 0.484));
        }
        "fangsong" => (0.863, 0.25),
        f if f.contains("仿宋") => (0.863, 0.25),
        // 等线 (DengXian) in a face 1.354 em tall, 0.983 em of it above the baseline.
        "dengxian" | "等线" | "dengxian light" | "等线 light" => return Some((0.983, 0.371)),
        // 新宋体 (NSimSun) and 楷体_GB2312, by its Chinese name, in faces of their own.
        "新宋体" | "nsimsun" => return Some((1.064, 0.403)),
        "楷体_gb2312" => return Some((0.945, 0.346)),
        // The face of Cambria Math's text, 1.172 em tall.
        "cambria math" => return Some((0.950, 0.222)),
        // MS Mincho and Meiryo are drawn in a lighter face than the one standing in for them.
        "ＭＳ 明朝" | "ms mincho" | "meiryo" => return Some((1.183, 0.420)),
        // The Song and Hei faces stand 0.975 em above the baseline and 0.325 em below, the Kai
        // face 0.981 and 0.319: each 1.3 em tall.
        f if !f.starts_with("华文") => {
            let is = |list: &[&str]| regional_list(f).is_some_and(|l| std::ptr::eq(l, list));
            return if is(SONG) || is(HEI) {
                Some((0.975, 0.325))
            } else if is(KAI) {
                Some((0.981, 0.319))
            } else {
                None
            };
        }
        _ => return None,
    };
    let extra = (ascent + descent) * (EAST_ASIAN_LINE_FACTOR - 1.0) / 2.0;
    Some((ascent + extra, descent + extra))
}

/// How large superscript and subscript text in `face`, standing for `family`, is next to text of full size:
/// as tall as the font makes superscripts, whatever stands in for it, or 0.6 in a Chinese font and one
/// that gives no size to read.
pub fn script_scale(face: &crate::FontFace, family: &str) -> f64 {
    const USUAL: f64 = 0.6;
    if is_east_asian_family(family) {
        return USUAL;
    }
    if latin_averages(family).is_some() {
        return 1331.0 / 2048.0;
    }
    face.need_file();
    let own = face.skrifa().and_then(|f| f.os2().ok().map(|o| f64::from(o.y_superscript_y_size()) / face.upem.max(1.0)));
    own.filter(|size| (0.5..1.0).contains(size)).unwrap_or(USUAL)
}

/// The kinds of Chinese families whose characters' widths are known ([`crate::advances`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Song,
    NSimSun,
    Hei,
    Kai,
    /// A Kai face by a name other than 楷体 itself (楷体_GB2312, 方正楷体_GBK).
    KaiNamed,
    FangSong,
    YaHei,
    DengXian,
}

fn kind(family: &str) -> Option<Kind> {
    let is = |list: &[&str]| regional_list(family).is_some_and(|l| std::ptr::eq(l, list));
    match family {
        // FangSong_GB2312 (the English name) is drawn in the 微软雅黑 face.
        "微软雅黑" | "microsoft yahei" | "微软雅黑 light" | "microsoft yahei light" | "microsoft yahei ui" | "fangsong_gb2312" => {
            Some(Kind::YaHei)
        }
        "dengxian" | "等线" | "dengxian light" | "等线 light" => Some(Kind::DengXian),
        "新宋体" | "nsimsun" => Some(Kind::NSimSun),
        "楷体" | "kaiti" => Some(Kind::Kai),
        "华文中宋" | "stzhongsong" => Some(Kind::Song),
        _ if family.starts_with("华文") => None,
        _ if is(FANGSONG) => Some(Kind::FangSong),
        _ if is(SONG) => Some(Kind::Song),
        _ if is(HEI) => Some(Kind::Hei),
        _ if is(KAI) => Some(Kind::KaiNamed),
        _ => None,
    }
}

/// Whether `c` is a Greek or Russian letter: most Chinese fonts make them as wide as a Chinese character.
pub fn is_full_width_letter(c: char) -> bool {
    matches!(c, 'Α'..='Ω' | 'α'..='ω' | 'А'..='я' | 'Ё' | 'ё')
}

/// How wide `c` is in a Chinese family that may be missing, in em; `None` for a character or a
/// family whose stand-in's own width is used.
pub fn measured_advance(family: &str, c: char) -> Option<f32> {
    if is_full_width_letter(c) {
        return kind(&family.to_lowercase()).filter(|kind| *kind != Kind::YaHei).map(|_| 1.0);
    }
    if !matches!(c, ' '..='~' | '“' | '”' | '‘' | '’') {
        return None;
    }
    crate::advances::width(kind(&family.to_lowercase())?, c)
}

/// How wide the characters of the Latin families most documents name are on average, in 2048ths of an
/// em: upright, bold, italic, and both. The fonts that stand in for them have widths of their own here.
fn latin_averages(family: &str) -> Option<[u16; 4]> {
    Some(match family.to_lowercase().as_str() {
        "times new roman" => [821, 874, 823, 844],
        "arial" => [904, 980, 904, 980],
        "courier new" => [1229; 4],
        _ => return None,
    })
}

/// How wide the characters of a family that may be missing are on average, as its font says, in em: most
/// Chinese fonts count the Chinese characters alone. `None` for a family it isn't known of.
pub fn measured_average_width(family: &str, bold: bool, italic: bool) -> Option<f32> {
    if let Some([upright, heavy, slanted, both]) = latin_averages(family) {
        let units = match (bold, italic) {
            (false, false) => upright,
            (true, false) => heavy,
            (false, true) => slanted,
            (true, true) => both,
        };
        return Some(f32::from(units) / 2048.0);
    }
    Some(match kind(&family.to_lowercase())? {
        Kind::Song | Kind::Hei | Kind::Kai => 1.0,
        Kind::NSimSun | Kind::FangSong => 0.5,
        Kind::KaiNamed => 0.37,
        Kind::YaHei => 0.98,
        Kind::DengXian => 0.42,
    })
}

/// How wide the characters of `face` are on average, as the font says (OS/2 `xAvgCharWidth`), in em.
pub fn average_width(face: &crate::FontFace) -> Option<f32> {
    face.need_file();
    let units = face.skrifa().and_then(|f| f.os2().ok().map(|o| f64::from(o.x_avg_char_width())))?;
    Some((units / face.upem.max(1.0)) as f32).filter(|width| (0.05..=2.0).contains(width))
}

/// How much wider each character of a Chinese family that may be missing is in bold, in em: such a
/// family is emboldened, which makes its glyphs a unit of the font wider. `None` for other families.
pub fn bold_widening(family: &str) -> Option<f32> {
    Some(match kind(&family.to_lowercase())? {
        Kind::DengXian => 1.0 / 2048.0,
        _ => 0.001,
    })
}

/// How far the lines of a font's own design reach above and below the baseline, in font units: its
/// ascender, and its descender with its line gap (`hhea`). Art text that keeps its lines' room fills
/// its shape by these, not by [`line_metrics`].
pub fn design_metrics(face: &crate::FontFace) -> (f64, f64) {
    face.need_file();
    let own = (face.ascent.max(1.0), face.descent.abs());
    let hhea = face.skrifa().and_then(|f| f.hhea().ok().map(|h| (h.ascender().to_i16(), h.descender().to_i16(), h.line_gap().to_i16())));
    hhea.map_or(own, |(up, down, gap)| (f64::from(up), f64::from(down).abs() + f64::from(gap.max(0))))
}

/// 1.3 times its Windows ascent plus descent with the extra split evenly above and below.
pub fn line_metrics(face: &crate::FontFace) -> (f64, f64) {
    face.need_file();
    static CACHE: OnceLock<Mutex<HashMap<u32, (f64, f64)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&face.id()) {
        return *v;
    }
    let mut v = (face.ascent.max(1.0), face.descent.abs());
    if let Some(f) = face.skrifa() {
        // hhea ascender + descender + line gap (as on macOS); OS/2 win metrics only when the
        // hhea values are missing, and never more than twice the em.
        // The line gap goes above the text: beside an East Asian font, a Latin font's ascent plus
        // its gap is what stands taller.
        let hhea = f.hhea().ok().map(|h| {
            let gap = h.line_gap().to_i16().max(0) as f64;
            (h.ascender().to_i16() as f64 + gap, (h.descender().to_i16() as f64).abs())
        });
        let win = f.os2().ok().map(|o| (o.us_win_ascent() as f64, o.us_win_descent() as f64));
        let ok = |m: &(f64, f64)| m.0 > 0.0 && m.0 + m.1 <= face.upem * 2.0;
        if let Some((a, d)) = win.filter(ok).filter(|_| declares_east_asian_code_page(&f)) {
            let extra = (a + d) * (EAST_ASIAN_LINE_FACTOR - 1.0) / 2.0;
            v = (a + extra, d + extra);
        } else if let Some(m) = hhea.filter(ok) {
            // The Windows ascent and descent when they stand taller (Helvetica's 1.175 em against
            // its hhea 1 em).
            v = win.filter(ok).filter(|w| w.0 + w.1 > m.0 + m.1).unwrap_or(m);
        } else if let Some(m) = win.filter(ok) {
            v = m;
        }
    }
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(face.id(), v);
    v
}

/// What of a text's line box a line's alignment lines up, given the box ([`line_metrics`] or
/// [`measured_line_metrics`], in em): how far its top edge and its middle are above the
/// baseline, and its bottom edge below. The top edge is the face's ascent, without the room a line
/// adds above it; the bottom edge is part of the way down its descent.
pub fn alignment_edges(face: &crate::FontFace, family: &str, (ascent, descent): (f64, f64)) -> (f64, f64, f64) {
    let measured = measured_line_metrics(family).is_some() && !family.eq_ignore_ascii_case("Cambria Math");
    if measured || face.skrifa().is_some_and(|f| declares_east_asian_code_page(&f)) {
        let extra = (ascent + descent) * (1.0 - 1.0 / EAST_ASIAN_LINE_FACTOR) / 2.0;
        let (ascent, descent) = (ascent - extra, descent - extra);
        (ascent, (ascent - descent) / 2.0, descent * 0.75)
    } else {
        (ascent.min(face.ascent / face.upem.max(1.0)), (ascent - descent) / 2.0, descent / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chinese_family_without_a_bold_is_a_unit_wider_in_bold() {
        assert_eq!((bold_widening("宋体"), bold_widening("SimHei"), bold_widening("微软雅黑")), (Some(0.001), Some(0.001), Some(0.001)));
        assert_eq!(bold_widening("等线"), Some(1.0 / 2048.0));
        assert_eq!((bold_widening("Arial"), bold_widening("PingFang SC")), (None, None));
    }

    #[test]
    fn missing_latin_families_fall_back_to_pingfang_except_calibri_and_aptos() {
        // Calibri and Aptos are drawn in Helvetica Neue (after the metric-compatible Carlito) and
        // every other missing Latin family in PingFang SC.
        for family in ["Calibri", "Calibri Light", "Aptos"] {
            assert_eq!(&substitutes(family)[..2], &["Carlito", "Helvetica Neue"], "{family}");
        }
        for family in ["Segoe UI", "Cambria", "Garamond", "Consolas", "Source Code Pro", "Definitely Not A Font 123"] {
            assert_eq!(substitutes(family).first(), Some(&"PingFang SC"), "{family}");
        }
        // Equations keep a serif face; Courier New and Times New Roman their own.
        assert_ne!(substitutes("Cambria Math").first(), Some(&"PingFang SC"));
        assert_eq!(substitutes("Courier New").first(), Some(&"Courier New"));
        assert_eq!(substitutes("Times New Roman").first(), Some(&"Tinos"));
    }

    #[test]
    fn segoe_ui_symbol_is_a_missing_latin_family_and_symbol_fonts_keep_their_symbol_faces() {
        // Segoe UI Symbol holds ordinary text as well as symbols: missing, it is drawn in
        // PingFang SC like any other missing Latin family, so its lines are PingFang's height.
        // The symbol-encoded Symbol, Wingdings and Webdings keep a symbol face.
        assert_eq!(substitutes("Segoe UI Symbol").first(), Some(&"PingFang SC"));
        for family in ["Symbol", "Wingdings", "Webdings"] {
            assert_eq!(substitutes(family).first(), Some(&"Apple Symbols"), "{family}");
        }
    }

    #[test]
    fn song_families_fall_back_to_a_song_face_with_song_metrics() {
        // 宋体 and its relatives are drawn in the installed Songti SC, or else in STSong (华文宋体),
        // in lines of the same height.
        for family in ["宋体", "SimSun", "simsun", "新宋体", "NSimSun", "华文中宋", "STZhongsong"] {
            assert_eq!(substitutes(family)[..2], ["Songti SC", "STSong"], "{family}");
        }
        for family in ["宋体", "SimSun"] {
            assert_eq!(measured_line_metrics(family), Some((0.975, 0.325)), "{family}");
        }
        assert_eq!(measured_line_metrics("新宋体"), Some((1.064, 0.403)), "in a face of its own");
        assert_ne!(substitutes("微软雅黑").first(), Some(&"Songti SC"));
    }

    #[test]
    fn hei_kai_and_fangsong_families_fall_back_to_a_face_of_their_own_style() {
        // 黑体, 楷体 and 仿宋 are drawn in one-em faces of the same style; the installed
        // macOS faces closest in style and height come first.
        for family in ["黑体", "SimHei"] {
            assert_eq!(substitutes(family).first(), Some(&"Heiti SC"), "{family}");
        }
        for family in ["楷体", "KaiTi", "楷体_GB2312"] {
            assert_eq!(substitutes(family).first(), Some(&"STKaiti"), "{family}");
        }
        for family in ["仿宋", "FangSong", "仿宋_GB2312"] {
            assert_eq!(substitutes(family).first(), Some(&"STFangsong"), "{family}");
            assert!(substitutes(family).contains(&"STSong"), "{family}");
        }
    }

    #[test]
    fn chinese_names_resolve_to_the_style_they_name_or_the_macos_face_they_name() {
        // 方正 and other Chinese names are drawn in
        // the Song, FangSong, Hei or Kai face their name says; macOS faces by their Chinese names.
        for (family, expected) in [
            ("方正小标宋简体", "Songti SC"),
            ("方正大标宋公文", "Songti SC"),
            ("方正仿宋_GBK", "STFangsong"),
            ("方正黑体_GBK", "Heiti SC"),
            ("方正楷体_GBK", "STKaiti"),
            ("冬青黑体简体中文", "Hiragino Sans GB"),
            ("华文黑体", "STXihei"),
            ("华文行楷", "Xingkai SC"),
            ("隶书", "Baoli SC"),
        ] {
            assert_eq!(substitutes(family).first(), Some(&expected), "{family}");
        }
        // Names of no style, and 微软雅黑, go to the sans fallback.
        for family in ["幼圆", "方正魏碑", "微软雅黑"] {
            assert_eq!(regional_list(&family.to_ascii_lowercase()), None, "{family}");
        }
        let total = measured_line_metrics("方正仿宋_GBK").map(|(a, d)| a + d);
        assert!(total.is_some_and(|t| (t - 1.45).abs() < 0.01), "{total:?}");
    }

    #[test]
    fn a_missing_family_the_font_table_classes_as_chinese_song_is_drawn_as_song() {
        let song = Some("02010609060101010101");
        assert!(declared_song("FangS-SC", Some(0x86), song));
        assert!(declared_song("随便编的字体名", Some(0x86), Some("02010800040101010101")), "a heavier Song");
        // Without the Chinese character set, or with a sans, a blank or another kind of classification:
        // the sans fallback.
        assert!(!declared_song("FangS-SC", None, song));
        assert!(!declared_song("FangS-SC", Some(0x86), None));
        assert!(!declared_song("FangS-SC", Some(0x86), Some("020B0503020204020204")));
        assert!(!declared_song("字魂卡皮巴拉体", Some(0x86), Some("00000500000000000000")));
        assert!(!declared_song("FangS-SC", Some(0x86), Some("02010000000000000000")), "no weight");
        // Families with rules of their own keep them.
        for family in ["KaiTi_GB2312", "FangSong_GB2312", "微软雅黑", "楷体", "宋体"] {
            assert!(!declared_song(family, Some(0x86), song), "{family}");
        }
    }

    #[test]
    fn the_english_gb2312_names_are_drawn_in_the_sans_fallback() {
        // KaiTi_GB2312 is drawn in PingFang SC and FangSong_GB2312 in the 微软雅黑 face,
        // unlike their Chinese names 楷体_GB2312 and 仿宋_GB2312.
        for family in ["KaiTi_GB2312", "FangSong_GB2312"] {
            assert_eq!(regional_list(&family.to_ascii_lowercase()), None, "{family}");
        }
        assert_eq!(measured_line_metrics("FangSong_GB2312"), measured_line_metrics("微软雅黑"));
        assert_eq!(measured_line_metrics("KaiTi_GB2312"), None);
    }

    #[test]
    fn ms_mincho_and_meiryo_are_drawn_in_hiragino_other_japanese_names_in_the_sans_fallback() {
        // Chinese text at 10.5 and 16 pt: ＭＳ 明朝,
        // MS Mincho and Meiryo in Hiragino Sans (characters it lacks in a Song face); ヒラギノ角ゴ
        // Pro W3 is the installed Hiragino Kaku Gothic Pro; MS Gothic, 游明朝 and the others go to
        // the sans fallback.
        for family in ["ＭＳ 明朝", "MS Mincho", "Meiryo"] {
            assert_eq!(substitutes(family).first(), Some(&"Hiragino Sans"), "{family}");
        }
        assert_eq!(substitutes("ヒラギノ角ゴ Pro W3").first(), Some(&"Hiragino Kaku Gothic Pro"));
        for family in ["ＭＳ ゴシック", "MS Gothic", "游明朝", "Yu Gothic", "メイリオ"] {
            assert_eq!(regional_list(&family.to_ascii_lowercase()), None, "{family}");
        }
    }

    #[test]
    fn ming_families_fall_back_to_a_traditional_song_face() {
        // 新細明體 (PMingLiU) is drawn in the installed Songti TC.
        for family in ["PMingLiU", "MingLiU", "新細明體", "細明體", "新细明体"] {
            assert_eq!(substitutes(family).first(), Some(&"Songti TC"), "{family}");
        }
    }

    #[test]
    fn line_heights_are_fixed_for_families_drawn_in_their_own_faces() {
        // Single lines at 9 to 22 pt: 仿宋
        // about 1.45 em, 微软雅黑 about 1.58 em, whatever face stands in for them here.
        let total = |family: &str| measured_line_metrics(family).map(|(a, d)| a + d);
        for family in ["仿宋", "FangSong", "仿宋_GB2312"] {
            assert!(total(family).is_some_and(|t| (t - 1.45).abs() < 0.01), "{family}: {:?}", total(family));
        }
        for family in ["微软雅黑", "Microsoft YaHei", "微软雅黑 Light", "FangSong_GB2312"] {
            assert!(total(family).is_some_and(|t| (t - 1.58).abs() < 0.01), "{family}: {:?}", total(family));
        }
        // The Song and Hei faces: 0.975 em above the baseline, 0.325 em below, for 宋体 and
        // the names drawn in them (the installed stand-ins stand taller); the Kai face, as tall, a little
        // higher. Installed faces by their Chinese names keep theirs.
        for family in ["宋体", "SimSun", "黑体", "方正小标宋简体", "方正黑体_GBK"] {
            assert_eq!(measured_line_metrics(family), Some((0.975, 0.325)), "{family}");
        }
        assert_eq!(measured_line_metrics("楷体"), Some((0.981, 0.319)));
        assert_eq!(measured_line_metrics("华文宋体"), None, "the installed STSong measures as itself");
    }

    #[test]
    fn baselines_are_fixed_for_families_drawn_in_their_own_faces() {
        // 微软雅黑 stands 1.097 em above the baseline of its 1.58 em line, MS Mincho and Meiryo
        // 1.183 em of 1.603 em, Cambria Math's text 0.95 em of 1.172 em.
        for (family, metrics) in [
            ("微软雅黑", (1.097, 0.484)),
            ("Microsoft YaHei", (1.097, 0.484)),
            ("ＭＳ 明朝", (1.183, 0.420)),
            ("MS Mincho", (1.183, 0.420)),
            ("Meiryo", (1.183, 0.420)),
            ("Cambria Math", (0.950, 0.222)),
        ] {
            assert_eq!(measured_line_metrics(family), Some(metrics), "{family}");
        }
    }

    #[test]
    fn chinese_text_in_a_missing_latin_family_is_drawn_in_a_song_face() {
        // Where a family is installed, or no Song face is, there is nothing to compare.
        let song = resolve_east_asian("宋体", Some("zh-CN"), '中', false, false);
        for family in ["Calibri", "Aptos", "Cambria Math", "Times New Roman", "Arial"] {
            let drawn = resolve_east_asian(family, Some("zh-CN"), '中', false, false);
            if resolve(family, false, false).face.covers('中') || regional_substitute(FontDb::global(), "宋体", '中', false, false).is_none() {
                continue;
            }
            assert_eq!(drawn.face.id(), song.face.id(), "{family}");
        }
        for family in ["Segoe UI", "Consolas", "Definitely Not A Font 123"] {
            assert!(!has_latin_stand_in(family), "{family} goes to the sans fallback");
        }
    }

    #[test]
    fn the_math_face_has_the_signs_of_formulas_only() {
        for c in "xΣαθ09+=∑∫∂√∞≤≠→⇒∈∪∀ℝℏ\u{2011}\u{1d465}\u{1d4d0}".chars() {
            assert!(in_math_text_face(c), "{c:?}");
        }
        for c in "éЯ“…—•①中\u{ac00}€™●★".chars() {
            assert!(!in_math_text_face(c), "{c:?}");
        }
    }

    #[test]
    fn latin_widths_are_fixed_for_missing_chinese_families() {
        let widths = |family: &str| ['2', ' ', 'W', '“'].map(|c| measured_advance(family, c));
        assert_eq!(widths("宋体"), [Some(0.5), Some(0.245), Some(0.887), Some(1.0)]);
        assert_eq!(widths("方正小标宋简体"), widths("SimSun"));
        assert_eq!(widths("黑体"), [Some(0.58), Some(0.5), Some(0.92), Some(1.0)]);
        assert_eq!(widths("仿宋_GB2312"), widths("FangSong"));
        assert_eq!(widths("仿宋")[1], Some(0.449));
        assert_eq!(widths("等线")[3], Some(0.355));
        for (family, c) in [("华文宋体", 'a'), ("KaiTi_GB2312", 'a'), ("Cambria", 'a'), ("宋体", '国'), ("宋体", '\u{7f}')] {
            assert_eq!(measured_advance(family, c), None, "{family}");
        }
    }

    #[test]
    fn an_installed_face_by_its_localized_name_is_no_substitute() {
        for (chinese, own) in [("华文宋体", "STSong"), ("华文楷体", "STKaiti"), ("华文仿宋", "STFangsong"), ("华文细黑", "STXihei")] {
            let (by_chinese, by_own) = (resolve(chinese, false, false), resolve(own, false, false));
            assert_eq!(by_chinese.substituted, by_own.substituted, "{chinese}");
            assert!(by_own.substituted || by_chinese.face.id() == by_own.face.id(), "{chinese}");
        }
    }

    #[test]
    fn a_latin_fonts_line_gap_goes_above_the_text() {
        // Beside an East Asian font a Latin font's ascent plus its whole line gap is what stands
        // taller (a 12 pt Song line with Helvetica Neue text takes two grid rows).
        let font = resolve("Source Sans 3", false, false).face.get();
        let f = font.skrifa().unwrap();
        let h = f.hhea().unwrap();
        let (gap, ascent, descent) = (h.line_gap().to_i16().max(0) as f64, h.ascender().to_i16() as f64, (h.descender().to_i16() as f64).abs());
        assert_eq!(line_metrics(font), (ascent + gap, descent));
    }

    #[test]
    fn unknown_family_substitutes() {
        let r = resolve("Definitely Not A Font 123", false, false);
        assert!(r.substituted);
        let b = resolve("Source Serif 4", true, false);
        assert!(!b.substituted);
        assert!(!b.synth_bold);
        let (a, d) = line_metrics(&b.face);
        assert!(a > 0.0 && d >= 0.0);
    }

    #[test]
    fn symbol_font_chars_map_to_unicode() {
        assert_eq!(symbol_font_char("Symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0A7}'), Some('\u{25AA}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0D8}'), Some('\u{27A2}'));
        // Same code, other font; unknown codes; ordinary characters.
        assert_eq!(symbol_font_char("Arial", '\u{F0B7}'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{F041}'), None);
        assert_eq!(symbol_font_char("Symbol", 'a'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{10FFFF}'), None);
    }

    #[test]
    fn resolves_weights_named_as_their_own_family() {
        // Word stores a Medium face as the family "Inter Medium".
        let r = resolve("Inter Medium", false, false);
        assert!(!r.substituted && !r.synth_bold && !r.synth_italic);
        assert_eq!((r.face.family.as_str(), r.face.style.as_str()), ("Inter", "Medium"));
        // Bold and italic within it are drawn from the Medium face.
        let b = resolve("Inter Medium", true, true);
        assert_eq!(b.face.style, "Medium");
        assert!(!b.substituted && b.synth_bold && b.synth_italic);
    }

    #[test]
    fn synthesizes_missing_styles() {
        // JetBrains Mono ships only Regular here.
        let r = resolve("JetBrains Mono", true, true);
        assert!(r.synth_bold && r.synth_italic);
    }
}
