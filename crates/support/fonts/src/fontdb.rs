//! Font database: the kit's OFL fonts, those a host lends, in tests the installed system fonts
//! (cataloged the first time a lookup needs them), outline cache.
//!
//! One face is compiled in. The kit's others are files, and the host lends its own: neither is here
//! until a text needs it ([`crate::to_come`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use kition_fontbook::ideograph_of_radical;
use kition_fontbook::interim::InterimText;
use kurbo::BezPath;
use skrifa::instance::{Location, LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::FileRef;
use skrifa::string::StringId;
use skrifa::{GlyphId, MetadataProvider};

use crate::to_come::{self, HostFace, Lendable, ToCome, Wants};

/// The family used when a requested family is unknown (the UI sans).
pub const FALLBACK_FAMILY: &str = "Source Sans 3";

/// The one font compiled into the engine, as the bytes of its file: Source Sans 3 Regular, which
/// everything falls back to. The others are files the kit brings ([`to_come::PACKAGE`]).
pub fn compiled_in() -> &'static [u8] {
    COMPILED_IN
}

static COMPILED_IN: &[u8] = include_bytes!(concat!(env!("KITION_RESOURCES_DIR"), "/fonts/source-sans-3/SourceSans3-Regular.ttf"));

#[derive(Clone)]
enum FontBytes {
    Static(&'static [u8]),
    Owned(Arc<Vec<u8>>),
}

impl FontBytes {
    fn owned(data: Vec<u8>) -> Self {
        Self::Owned(Arc::new(data))
    }
    fn data(&self) -> &[u8] {
        match self {
            Self::Static(data) => data,
            Self::Owned(data) => data.as_slice(),
        }
    }
}

/// One loaded font face.
pub struct FontFace {
    id: u32,
    /// Typographic family name (e.g. "Source Sans 3").
    pub family: String,
    /// Typographic style name (e.g. "Semibold", "Italic").
    pub style: String,
    /// The family name documents store for the face (name ID 1 style, e.g. "Source Sans 3
    /// Semibold"): the typographic family for Regular, Bold and Italic faces, the family plus the
    /// other style words for the rest. See [`legacy_family`].
    pub legacy_family: String,
    /// The family's names in other languages ("宋体" for SimSun): a document names the family by any
    /// of them (engine contract E9b).
    pub aliases: Vec<String>,
    /// usWeightClass-style weight (400 = regular).
    pub weight: f32,
    pub italic: bool,
    bytes: FontBytes,
    index: u32,
    pub upem: f64,
    /// Ascender in font units (positive = up).
    pub ascent: f64,
    /// Descender in font units (positive = down).
    pub descent: f64,
    /// Cap height and x height in font units (estimated from the ascent when the font has no OS/2
    /// values).
    pub cap_height: f64,
    pub x_height: f64,
    pub shaper: harfrust::ShaperData,
    /// Variable fonts: the named instance's axis settings (user units; empty = default instance),
    /// the normalised location and the shaper's view of it.
    pub coords: Vec<([u8; 4], f32)>,
    location: Location,
    pub instance: Option<harfrust::ShaperInstance>,
    /// Basic Multilingual Plane coverage bitset, built on first use.
    bmp: std::sync::OnceLock<Box<[u64]>>,
    /// The host lent it: it draws only text that names its family (engine contract E9b).
    lent: bool,
    /// Its file is not here yet: what is known of it, and what to do when a text needs it.
    to_come: Option<ToCome>,
}

/// A cheap `Copy` handle to a face. Faces are never unloaded, so the handle lives for the rest of
/// the process; unlike cloning an `Arc`, copying it touches no shared reference count (which made
/// parallel composition scale negatively).
#[derive(Clone, Copy)]
pub struct FaceRef(&'static FontFace);

impl FaceRef {
    /// The handle for a loaded face (memoised per face).
    pub fn of(face: &Arc<FontFace>) -> FaceRef {
        static LEAKED: RwLock<Vec<Option<&'static FontFace>>> = RwLock::new(Vec::new());
        let id = face.id as usize;
        if let Some(Some(f)) = LEAKED.read().unwrap_or_else(|e| e.into_inner()).get(id) {
            return FaceRef(f);
        }
        let mut w = LEAKED.write().unwrap_or_else(|e| e.into_inner());
        if w.len() <= id {
            w.resize(id + 1, None);
        }
        let f: &'static FontFace = w[id].unwrap_or_else(|| {
            let keep: &'static Arc<FontFace> = Box::leak(Box::new(face.clone()));
            keep
        });
        w[id] = Some(f);
        FaceRef(f)
    }
    pub fn get(self) -> &'static FontFace {
        self.0
    }
}

impl std::ops::Deref for FaceRef {
    type Target = FontFace;
    fn deref(&self) -> &FontFace {
        self.0
    }
}

impl std::fmt::Debug for FaceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq for FaceRef {
    fn eq(&self, o: &FaceRef) -> bool {
        self.0.id == o.0.id
    }
}

impl std::fmt::Debug for FontFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FontFace({} {})", self.family, self.style)
    }
}

impl FontFace {
    pub fn data(&self) -> &[u8] {
        self.bytes.data()
    }
    pub fn skrifa(&self) -> Option<skrifa::FontRef<'_>> {
        skrifa::FontRef::from_index(self.data(), self.index).ok()
    }
    pub fn hb(&self) -> Option<harfrust::FontRef<'_>> {
        self.need_file();
        harfrust::FontRef::from_index(self.data(), self.index).ok()
    }
    /// The face's file is about to be read: to shape, measure or draw a text with it. One that is
    /// still to come is asked for, and the text is laid out again when it is here; until then it
    /// is the fallback face's shapes and measures.
    pub fn need_file(&self) {
        if let Some(to_come) = &self.to_come {
            to_come.want();
        }
    }
    /// `text` is about to be set in the face ([`FontFace::need_file`]): the page draws its characters until the
    /// file is here.
    pub fn need_text(&self, text: impl IntoIterator<Item = char>) {
        if let Some(to_come) = &self.to_come {
            to_come.want_text(self.weight, text.into_iter().map(|c| self.drawn_as(c)));
        }
    }
    /// Is only the face's name, style and repertoire known, its file still to come?
    pub(crate) fn is_to_come(&self) -> bool {
        self.to_come.is_some()
    }
    /// Is it a face the host may lend, of which only the family is known?
    pub(crate) fn is_of_host_to_come(&self) -> bool {
        self.to_come.as_ref().is_some_and(ToCome::is_of_host)
    }
    /// Whether the host lent it ([`FontDb::add_lent_fonts`]).
    pub fn is_lent(&self) -> bool {
        self.lent
    }
    /// Whether the font's licence lets a file carry the glyphs it uses (`OS/2` fsType: not the
    /// restricted licence alone, not "no subsetting", and not bitmap embedding only).
    pub fn embeddable(&self) -> bool {
        use skrifa::raw::TableProvider;
        self.skrifa().and_then(|f| f.os2().ok().map(|os2| os2.fs_type())).is_none_or(|kind| kind & 0x000F != 0x0002 && kind & 0x0300 == 0)
    }
    /// Where in the design space glyphs, metrics and outlines come from.
    pub fn location(&self) -> LocationRef<'_> {
        (&self.location).into()
    }
    /// Is this a named instance of a variable font?
    pub fn is_variable(&self) -> bool {
        !self.coords.is_empty()
    }
    /// Face index within the font file (collections); 0 for plain fonts.
    pub fn index(&self) -> u32 {
        self.index
    }
    /// Unique id of this face within the process.
    pub fn id(&self) -> u32 {
        self.id
    }
    /// Is `family` this face's typographic or legacy family name?
    pub fn named(&self, family: &str) -> bool {
        self.family.eq_ignore_ascii_case(family)
            || self.legacy_family.eq_ignore_ascii_case(family)
            || self.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(family))
    }
    /// Can the face draw `c`: has it a glyph for it, or for what it looks like
    /// ([`FontFace::drawn_as`])?
    pub fn covers(&self, c: char) -> bool {
        self.has(c) || self.has(self.drawn_as(c))
    }
    /// The character whose glyph draws `c`: itself, or what it looks like when the face has that and
    /// not `c`: for a radical of Chinese characters (U+2F00 and on, which some programs write for the
    /// ideograph) the ideograph, for the two hyphens of their own codes the one of the keyboard. The
    /// text keeps its own character.
    pub fn drawn_as(&self, c: char) -> char {
        let like = match c {
            '\u{2010}' | '\u{2011}' => Some('-'),
            _ => ideograph_of_radical(c),
        };
        like.filter(|like| !self.has(c) && self.has(*like)).unwrap_or(c)
    }
    /// Does the face map `c` itself to a glyph?
    fn has(&self, c: char) -> bool {
        if let Some(to_come) = &self.to_come {
            return to_come.covers(c);
        }
        let cp = c as u32;
        if cp < 0x1_0000 {
            let bits = self.bmp.get_or_init(|| {
                let mut b = vec![0u64; 1024].into_boxed_slice();
                if let Some(f) = self.skrifa() {
                    for (cp, _) in f.charmap().mappings() {
                        if cp < 0x1_0000 {
                            b[(cp / 64) as usize] |= 1 << (cp % 64);
                        }
                    }
                }
                b
            });
            return bits[(cp / 64) as usize] & (1 << (cp % 64)) != 0;
        }
        self.skrifa().is_some_and(|f| f.charmap().map(c).is_some())
    }
    /// May the face draw `c` in place of a font without it? Any face that has the character does,
    /// but those there for one kind of text ([`FOR_ONE_KIND`]), which change no other character.
    pub fn stands_in_for(&self, c: char) -> bool {
        self.covers(c) && FOR_ONE_KIND.iter().find(|(family, _)| self.named(family)).is_none_or(|(_, draws)| draws(c))
    }
    /// Whether glyph `gid` is a picture in colours of its own, as an emoji is: its outline is empty.
    pub fn is_in_colour(&self, gid: u32) -> bool {
        self.to_come.is_none() && self.skrifa().is_some_and(|font| font.color_glyphs().get(GlyphId::new(gid)).is_some())
    }
    /// Units per em.
    pub fn units_per_em(&self) -> f64 {
        self.upem
    }
    /// (ascent, descent) in font units, both positive.
    pub fn vertical_metrics(&self) -> (f64, f64) {
        (self.ascent, self.descent)
    }
    /// Every mapped character and its glyph id, sorted by code point (the Glyphs panel).
    pub fn chars(&self) -> Vec<(char, u32)> {
        self.need_file();
        let Some(f) = self.skrifa() else { return vec![] };
        let mut v: Vec<(char, u32)> = f.charmap().mappings().filter_map(|(cp, g)| char::from_u32(cp).map(|c| (c, g.to_u32()))).collect();
        v.sort_unstable_by_key(|x| x.0);
        v.dedup_by_key(|x| x.0);
        v
    }
    /// Advance width of glyph `gid` in font units.
    pub fn advance(&self, gid: u32) -> f64 {
        self.need_file();
        self.skrifa()
            .and_then(|f| f.glyph_metrics(Size::unscaled(), self.location()).advance_width(GlyphId::new(gid)))
            .map(|a| a as f64)
            .unwrap_or(self.upem * 0.5)
    }
    /// The room, in font units, `c` takes while the face's file is on its way, when the file is known
    /// to give it another than the fallback face has: a character of East Asian text.
    pub(crate) fn room_to_come(&self, c: char) -> Option<f64> {
        self.to_come.as_ref()?.room(c).map(|thousandths| f64::from(thousandths) * self.upem / 1000.0)
    }
    /// Glyph id for `c` (0 = .notdef), as the face draws it ([`FontFace::drawn_as`]).
    pub fn glyph_for(&self, c: char) -> u32 {
        let c = self.drawn_as(c);
        self.need_text([c]);
        self.skrifa().and_then(|f| f.charmap().map(c)).map(|g| g.to_u32()).unwrap_or(0)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
struct CatalogEntry {
    family: String,
    style: String,
    legacy: String,
    /// The family's names in other languages ("圆体-简" for Yuanti SC).
    aliases: Vec<String>,
    path: std::path::PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl CatalogEntry {
    fn named(&self, family: &str) -> bool {
        self.family.eq_ignore_ascii_case(family)
            || self.legacy.eq_ignore_ascii_case(family)
            || self.aliases.iter().any(|a| a.eq_ignore_ascii_case(family))
    }
}

/// Process-wide font database.
pub struct FontDb {
    faces: RwLock<Vec<Arc<FontFace>>>,
    revision: AtomicU64,
    outlines: Mutex<HashMap<(u32, u32), Arc<BezPath>>>,
    /// Fallback faces found per (character, excluded face), valid while the face count is the
    /// one stored and lookups answer as they did ([`FontDb::answers`]). Layout asks once per uncovered character, and the
    /// search sorts every loaded face, so without this text in a script the requested font lacks
    /// (Thai) got slower with every font loaded.
    fallbacks: RwLock<FallbackCache>,
    /// The files texts need that are not here ([`crate::to_come`]).
    wants: Arc<Mutex<Wants>>,
    /// The kit's fonts are files given one by one ([`FontDb::from_package`]).
    from_package: bool,
    #[cfg(not(target_arch = "wasm32"))]
    catalog: RwLock<Vec<CatalogEntry>>,
    /// The folders the system font scan reads (the platform's font folders for [`FontDb::global`]).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    font_dirs: Vec<std::path::PathBuf>,
    /// Set once the font folders have been scanned. Lookups by family name wait for the first
    /// scan, so what they find doesn't depend on what ran before them.
    #[cfg(not(target_arch = "wasm32"))]
    cataloged: std::sync::OnceLock<()>,
    /// Held while an installed family's files load, so two lookups don't load it twice.
    #[cfg(not(target_arch = "wasm32"))]
    loading: Mutex<()>,
    /// System fallback state: enabled, and characters no system font covers.
    #[cfg(not(target_arch = "wasm32"))]
    sys: Mutex<SysFallback>,
    /// The (family, style) of each face the host lent (engine contract E9b), lower case: lent
    /// again, a face is skipped.
    lent: Mutex<std::collections::HashSet<(String, String)>>,
    /// The families the host can lend, with their names in another language when the fonts have
    /// them: what the font lists offer besides the faces loaded here, and what a text may be drawn
    /// in once the host was asked.
    lendable: RwLock<Lendable>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct SysFallback {
    enabled: bool,
    misses: std::collections::HashSet<char>,
}

/// Families preferred for right-to-left scripts (Persian, Arabic, Urdu, Hebrew) when the
/// document's font lacks them: open fonts with full Persian coverage first (the Persian-only
/// letters پ چ ژ گ, the Persian digits), then the platforms' own.
pub const RTL_FALLBACKS: &[&str] = &[
    "Vazirmatn",
    "Noto Naskh Arabic",
    "Noto Sans Arabic",
    "Noto Sans Arabic UI",
    "Sahel",
    "Shabnam",
    "Samim",
    "Noto Sans Hebrew",
    "Segoe UI",
    "Tahoma",
    "Geeza Pro",
    "SF Arabic",
    "Arial",
    "DejaVu Sans",
];

/// Families tried (when installed) for characters the loaded fonts lack: CJK, symbols, emoji.
#[cfg(not(target_arch = "wasm32"))]
const SYSTEM_FALLBACKS: &[&str] = &[
    "Helvetica Neue",
    "Arial",
    "Segoe UI",
    "Noto Sans",
    "DejaVu Sans",
    "PingFang SC",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Apple SD Gothic Neo",
    "Heiti SC",
    "STHeiti",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "Arial Unicode MS",
    "Apple Symbols",
    "Segoe UI Symbol",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Noto Emoji",
    "Segoe UI Emoji",
    "Apple Color Emoji",
    "Noto Color Emoji",
];

/// Arabic-script marks and digits (bidi classes NSM / AN): they belong with the Arabic letters
/// around them when choosing a fallback font.
/// The kit's faces that are there for one kind of text, and the characters they draw in place of another
/// font: they have letters, digits or signs too that another one draws.
const FOR_ONE_KIND: &[(&str, fn(char) -> bool)] = &[
    (crate::KOREAN_FALLBACK_FAMILY, crate::is_hangul),
    (crate::ARABIC_FALLBACK_FAMILY, arabic_block),
    (crate::THAI_FALLBACK_FAMILY, |c| matches!(c, '\u{0E00}'..='\u{0E7F}')),
    (crate::DEVANAGARI_FALLBACK_FAMILY, devanagari_block),
    (crate::MATH_SIGNS_FAMILY, text_sign),
    (crate::SIGNS_FAMILIES[0], text_sign),
    (crate::SIGNS_FAMILIES[1], text_sign),
    (crate::EMOJI_FAMILY, sign),
];

/// A sign, a picture or a letter of a math alphabet: no letter, digit or ideograph.
fn sign(c: char) -> bool {
    matches!(u32::from(c), 0x2000..=0x1_FFFF)
}

/// A sign in the text's colour: not one that is an emoji by itself, which has colours of its own.
fn text_sign(c: char) -> bool {
    sign(c) && !kition_fontbook::is_emoji(c)
}

fn devanagari_block(c: char) -> bool {
    matches!(u32::from(c), 0x0900..=0x097F | 0x1CD0..=0x1CFF | 0xA830..=0xA83F | 0xA8E0..=0xA8FF | 0x1_1B00..=0x1_1B09)
}

fn arabic_block(c: char) -> bool {
    matches!(u32::from(c), 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

#[derive(Default)]
struct FallbackCache {
    faces: usize,
    /// [`FontDb::answers`] when they were found.
    answers: u64,
    map: HashMap<(char, u32), Option<Arc<FontFace>>>,
}

const FALLBACK_CACHE_MAX: usize = 20_000;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
const OUTLINE_CACHE_MAX: usize = 50_000;

fn name(font: &skrifa::FontRef<'_>, ids: &[StringId]) -> Option<String> {
    ids.iter().find_map(|id| font.localized_strings(*id).english_or_first().map(|s| s.to_string()).filter(|s| !s.is_empty()))
}

/// A face's family and style names (the default instance's style for a variable font), and its
/// legacy family name (name ID 1) when it has one.
pub(crate) fn face_names(f: &skrifa::FontRef<'_>) -> Option<(String, String, Option<String>)> {
    let family = name(f, &[StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME])?;
    let style = name(f, &[StringId::TYPOGRAPHIC_SUBFAMILY_NAME, StringId::SUBFAMILY_NAME]).unwrap_or_else(|| "Regular".into());
    Some((family, style, name(f, &[StringId::FAMILY_NAME])))
}

/// The family name documents use for a face that has no legacy name (name ID 1) of its own, such as a
/// variable font's named instance: the family plus the style's words other than Regular, Bold and
/// Italic, which stay styles within it (OpenType `name` table, IDs 1/2 vs 16/17). "Roboto" +
/// "Light Italic" → "Roboto Light"; "Roboto" + "Bold Italic" → "Roboto".
pub(crate) fn legacy_family(family: &str, style: &str) -> String {
    const RIBBI: &[&str] = &["regular", "normal", "bold", "italic", "oblique"];
    let extra: Vec<&str> = base_style(style).split_whitespace().filter(|w| !RIBBI.iter().any(|r| w.eq_ignore_ascii_case(r))).collect();
    if extra.is_empty() { family.to_string() } else { format!("{family} {}", extra.join(" ")) }
}

/// (family, style, legacy family) of every face in the font file at `path`, reading only its
/// table directories and `name` and `fvar` tables: a scan opens hundreds of font files, many of
/// them megabytes long. A variable font yields one entry per named instance, as it does loaded.
#[cfg(all(test, not(target_arch = "wasm32")))]
fn file_face_names(path: &std::path::Path) -> Vec<(String, String, String)> {
    file_faces(path).into_iter().map(|(family, style, legacy, _)| (family, style, legacy)).collect()
}

/// [`file_face_names`] with each face's family names in other languages.
#[cfg(not(target_arch = "wasm32"))]
fn file_faces(path: &std::path::Path) -> Vec<(String, String, String, Vec<String>)> {
    use std::io::{Read, Seek, SeekFrom};
    /// Caps on what a (possibly damaged) file can make the scan read.
    const MAX_FACES: u32 = 256;
    const MAX_TABLE: u32 = 1 << 20;
    let Ok(mut file) = std::fs::File::open(path) else { return vec![] };
    let mut read_at = |offset: u64, len: usize| -> Option<Vec<u8>> {
        let mut buf = vec![0; len];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    };
    let be32 = |b: &[u8], at: usize| b.get(at..at + 4).and_then(|s| s.try_into().ok()).map(u32::from_be_bytes);
    let Some(head) = read_at(0, 12) else { return vec![] };
    // A collection lists where each face's table directory starts.
    let starts: Vec<u32> = if head.starts_with(b"ttcf") {
        let n = be32(&head, 8).unwrap_or(0).min(MAX_FACES) as usize;
        read_at(12, n * 4).map(|b| b.as_chunks::<4>().0.iter().map(|c| u32::from_be_bytes(*c)).collect()).unwrap_or_default()
    } else {
        vec![0]
    };
    starts
        .into_iter()
        .filter_map(|start| {
            let dir = read_at(start.into(), 12)?;
            let tables = u16::from_be_bytes(dir.get(4..6)?.try_into().ok()?) as usize;
            let records = read_at(u64::from(start) + 12, tables * 16)?;
            // A cmap is not enough: some installed faces use platform-only outline
            // formats. Advertising those makes text shape successfully but draw blank.
            if !records.as_chunks::<16>().0.iter().any(|r| matches!(&r[..4], b"glyf" | b"CFF " | b"CFF2" | b"VARC")) {
                return None;
            }
            let mut table = |tag: &[u8; 4]| -> Option<Vec<u8>> {
                let rec = records.as_chunks::<16>().0.iter().find(|r| r.starts_with(tag))?;
                let (offset, len) = (be32(rec, 8)?, be32(rec, 12)?);
                if len > MAX_TABLE {
                    return None;
                }
                read_at(offset.into(), len as usize)
            };
            let name = table(b"name")?;
            // Variable fonts: the named instances.
            let mut tables: Vec<([u8; 4], Vec<u8>)> = table(b"fvar").map(|t| (*b"fvar", t)).into_iter().collect();
            tables.push((*b"name", name));
            // A font holding just those tables, to read them as the font itself would.
            let font = mini_font(&tables);
            let font = skrifa::FontRef::new(&font).ok()?;
            let faces = font_faces(&font, 0);
            let names = localized_families(&font);
            Some(
                faces
                    .into_iter()
                    .map(|f| {
                        let aliases =
                            names.iter().filter(|n| !n.eq_ignore_ascii_case(&f.family) && !n.eq_ignore_ascii_case(&f.legacy)).cloned().collect();
                        (f.family, f.style, f.legacy, aliases)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .collect()
}

/// A font file holding just `tables` (sorted by tag), each padded to four bytes.
#[cfg(not(target_arch = "wasm32"))]
fn mini_font(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut font = Vec::new();
    font.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    // numTables, then searchRange, entrySelector and rangeShift (which readers don't need).
    font.extend_from_slice(&u16::try_from(tables.len()).unwrap_or(0).to_be_bytes());
    font.extend_from_slice(&[0; 6]);
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in tables {
        font.extend_from_slice(tag);
        font.extend_from_slice(&[0; 4]);
        for v in [offset, data.len()] {
            font.extend_from_slice(&u32::try_from(v).unwrap_or(0).to_be_bytes());
        }
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        font.extend_from_slice(data);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    font
}

/// Whether this process reads the machine's font folders (`no_system_fonts`).
static SYSTEM_FONTS: AtomicBool = AtomicBool::new(true);

#[cfg(any(test, feature = "testing"))]
thread_local! {
    static REPOSITORY_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Use just the kit's test fonts on this thread until the guard is dropped.
/// The process-wide database may already have loaded faces from the machine.
#[cfg(any(test, feature = "testing"))]
#[must_use]
pub fn repository_fonts_only() -> impl Drop {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            REPOSITORY_ONLY.set(self.0);
        }
    }
    Restore(REPOSITORY_ONLY.replace(true))
}

/// Whether this process draws with the files the kit brings ([`fonts_from_package`]).
static FROM_PACKAGE: AtomicBool = AtomicBool::new(cfg!(target_arch = "wasm32"));

/// From now on, before the first font is looked up, this process draws with the kit's fonts and those
/// a host lends, each asked for once a text needs it ([`FontDb::package_wants`], engine contract E9c):
/// what a page does from the start, and `kition-doc` before it serves. It reads no font folder of the
/// machine (KHP A29: it reads only its workspace's files, through its host; A26: what it draws does
/// not depend on the machine). Without it a process has the face compiled in, the installed fonts,
/// and those added ([`FontDb::add_font`]).
pub fn fonts_from_package() {
    FROM_PACKAGE.store(true, Ordering::Relaxed);
}

/// From now on, this process reads no font folder of the machine: for a test that draws with the
/// kit's fonts alone.
#[cfg(any(test, feature = "testing"))]
pub fn no_system_fonts() {
    SYSTEM_FONTS.store(false, Ordering::Relaxed);
    FontDb::global().set_system_fallback(false);
}

/// The platform's font folders (the system's and the user's) and those `KITION_FONT_DIRS` names,
/// scanned by [`FontDb::global`]. Empty on wasm and after `no_system_fonts`.
pub fn system_font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if cfg!(target_arch = "wasm32") || !SYSTEM_FONTS.load(Ordering::Relaxed) {
        return dirs;
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if cfg!(target_os = "macos") {
        dirs.extend(
            [
                "/System/Library/Fonts",
                "/Library/Fonts",
                // Recent macOS versions keep full reserved faces (including PingFang) here.
                "/System/Library/PrivateFrameworks/FontServices.framework/Versions/A/Resources/Reserved",
            ]
            .map(Into::into),
        );
        if let Some(h) = &home {
            dirs.push(h.join("Library/Fonts"));
        }
        // Fonts macOS ships as assets (PingFang, Yu Mincho, …): com_apple_MobileAsset_Font<N>.
        for parent in ["/System/Library/AssetsV2", "/System/Library/AssetsV2/PreinstalledAssetsV2/InstallWithOs"] {
            let Ok(entries) = std::fs::read_dir(parent) else { continue };
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("com_apple_MobileAsset_Font") {
                    dirs.push(e.path());
                }
            }
        }
    } else if cfg!(windows) {
        let root = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
        dirs.push(root.join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(std::path::PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
        }
    } else {
        dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(Into::into));
        if let Some(h) = &home {
            dirs.push(h.join(".fonts"));
            dirs.push(h.join(".local/share/fonts"));
        }
    }
    // More folders scanned like the installed ones (`:`-separated), for tools laying documents
    // out with another machine's fonts.
    if let Some(more) = std::env::var_os("KITION_FONT_DIRS") {
        dirs.extend(std::env::split_paths(&more));
    }
    dirs
}

/// Whether `family` is macOS's last resort font. It has a glyph for every character, a box that
/// only names the character's script, so it stands in for none.
#[cfg(not(target_arch = "wasm32"))]
fn is_placeholder_family(family: &str) -> bool {
    family.trim().trim_start_matches('.').eq_ignore_ascii_case("LastResort")
}

/// One face found in a font file.
struct Found {
    /// Face index within the file.
    index: u32,
    family: String,
    style: String,
    /// The legacy family name ([`FontFace::legacy_family`]).
    legacy: String,
    /// Variable fonts: the named instance's axis settings.
    coords: Vec<([u8; 4], f32)>,
}

/// The faces of `f` (face `index` of its file): one per named instance of a variable font
/// (InDesign lists them as styles), otherwise the font itself.
fn font_faces(f: &skrifa::FontRef<'_>, index: u32) -> Vec<Found> {
    let Some((family, style, id1)) = face_names(f) else { return vec![] };
    let axes = f.axes();
    let mut named: Vec<Found> = Vec::new();
    for ni in f.named_instances().iter() {
        let Some(style) = name(f, &[ni.subfamily_name_id()]) else { continue };
        if named.iter().any(|n| n.style.eq_ignore_ascii_case(&style)) {
            continue;
        }
        let coords: Vec<([u8; 4], f32)> = axes.iter().zip(ni.user_coords()).map(|(a, v)| (a.tag().to_be_bytes(), v)).collect();
        // Name ID 1 names the default instance only.
        let legacy = legacy_family(&family, &style);
        named.push(Found { index, family: family.clone(), style, legacy, coords });
    }
    if !named.is_empty() {
        return named;
    }
    let legacy = id1.filter(|n| !n.eq_ignore_ascii_case(&family)).unwrap_or_else(|| legacy_family(&family, &style));
    vec![Found { index, family, style, legacy, coords: Vec::new() }]
}

/// Parse every face in `data` (a font file or collection); a variable font yields one face per
/// named instance.
fn enumerate_faces(data: &[u8]) -> Vec<Found> {
    let count = match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(c)) => c.len(),
        Err(_) => 0,
    };
    (0..count).filter_map(|i| skrifa::FontRef::from_index(data, i).ok().map(|f| font_faces(&f, i))).flatten().collect()
}

/// The compiled-in Source Sans 3 Regular, for a database that somehow has no faces at all.
pub(crate) fn last_resort_face() -> Arc<FontFace> {
    static FACE: std::sync::OnceLock<Arc<FontFace>> = std::sync::OnceLock::new();
    FACE.get_or_init(|| {
        // The font is compiled in (`include_bytes!`), so parsing it can't depend on input; the
        // `last_resort_face_parses` test proves it on every run.
        #[allow(clippy::expect_used)]
        let face = make_face(FontBytes::Static(COMPILED_IN), 0, FALLBACK_FAMILY.into(), "Regular".into(), FALLBACK_FAMILY.into(), Vec::new())
            .expect("the compiled-in Source Sans 3 Regular parses");
        Arc::new(face)
    })
    .clone()
}

fn make_face(bytes: FontBytes, index: u32, family: String, style: String, legacy_family: String, coords: Vec<([u8; 4], f32)>) -> Option<FontFace> {
    let data = bytes.data();
    let f = skrifa::FontRef::from_index(data, index).ok()?;
    f.outline_glyphs().format()?;
    let settings: Vec<(skrifa::Tag, f32)> = coords.iter().map(|(t, v)| (skrifa::Tag::new(t), *v)).collect();
    let location = if coords.is_empty() { Location::default() } else { f.axes().location(settings.iter().copied()) };
    let m = f.metrics(Size::unscaled(), &location);
    let a = f.attributes();
    let hb = harfrust::FontRef::from_index(data, index).ok()?;
    let shaper = harfrust::ShaperData::new(&hb);
    let instance = (!coords.is_empty())
        .then(|| harfrust::ShaperInstance::from_variations(&hb, settings.iter().map(|(t, v)| harfrust::Variation { tag: *t, value: *v })));
    let axis = |tag: &[u8; 4]| coords.iter().find(|(t, _)| t == tag).map(|(_, v)| *v);
    let weight = axis(b"wght").unwrap_or(if coords.is_empty() { a.weight.value() } else { style_weight(&style) });
    let italic = axis(b"ital")
        .map(|v| v >= 0.5)
        .or(axis(b"slnt").map(|v| v.abs() > 0.1))
        .unwrap_or(!matches!(a.style, skrifa::attribute::Style::Normal) || style_italic(&style));
    Some(FontFace {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        family,
        style,
        legacy_family,
        aliases: Vec::new(),
        weight,
        italic,
        upem: m.units_per_em.max(1) as f64,
        ascent: m.ascent as f64,
        descent: -(m.descent as f64),
        cap_height: m.cap_height.map(|v| v as f64).filter(|v| *v > 0.0).unwrap_or(m.ascent as f64 * 0.72),
        x_height: m.x_height.map(|v| v as f64).filter(|v| *v > 0.0).unwrap_or(m.ascent as f64 * 0.5),
        shaper,
        coords,
        location,
        instance,
        bytes,
        index,
        bmp: std::sync::OnceLock::new(),
        lent: false,
        to_come: None,
    })
}

/// A face known before its file is here: it answers by its names, style and repertoire, and has the
/// fallback face's bytes until the page drew its characters or the file comes.
pub(crate) struct Known {
    pub family: String,
    pub style: String,
    pub legacy_family: String,
    pub aliases: Vec<String>,
    pub weight: f32,
    pub italic: bool,
}

pub(crate) fn face_to_come(known: Known, to_come: ToCome) -> Option<Arc<FontFace>> {
    let face = make_face(FontBytes::Static(COMPILED_IN), 0, known.family, known.style, known.legacy_family, Vec::new())?;
    Some(Arc::new(FontFace { aliases: known.aliases, weight: known.weight, italic: known.italic, to_come: Some(to_come), ..face }))
}

/// The faces of a font file: each answers to its family's names in every language.
fn named_faces(bytes: &FontBytes, take: impl Fn(u32) -> bool) -> Vec<FontFace> {
    let data = bytes.data();
    let found = enumerate_faces(data).into_iter().filter(|f| take(f.index));
    found
        .filter_map(|f| {
            let index = f.index;
            let face = make_face(bytes.clone(), index, f.family, f.style, f.legacy, f.coords)?;
            let aliases = skrifa::FontRef::from_index(data, index).map(|font| family_aliases(&font, &face)).unwrap_or_default();
            Some(FontFace { aliases, ..face })
        })
        .collect()
}

/// A face's family names in every language its name table has, but the ones it is known by.
fn family_aliases(font: &skrifa::FontRef<'_>, face: &FontFace) -> Vec<String> {
    localized_families(font).into_iter().filter(|name| !face.named(name)).collect()
}

/// A font's typographic and legacy family names in every language its name table has, once each.
fn localized_families(font: &skrifa::FontRef<'_>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for id in [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME] {
        for name in font.localized_strings(id) {
            let name = name.to_string();
            if !name.is_empty() && !names.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
    }
    names
}

/// The named style part of a style with axis settings (`Bold {wght:650}` → `Bold`).
pub fn base_style(style: &str) -> &str {
    style.split('{').next().unwrap_or(style).trim()
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Weight implied by a style name.
pub(crate) fn style_weight(style: &str) -> f32 {
    let s = norm(style);
    const TABLE: &[(&str, f32)] = &[
        ("extralight", 200.0),
        ("ultralight", 200.0),
        ("semibold", 600.0),
        ("demibold", 600.0),
        ("extrabold", 800.0),
        ("ultrabold", 800.0),
        ("hairline", 100.0),
        ("thin", 100.0),
        ("light", 300.0),
        ("medium", 500.0),
        ("bold", 700.0),
        ("black", 900.0),
        ("heavy", 900.0),
    ];
    TABLE.iter().find(|(k, _)| s.contains(k)).map(|(_, w)| *w).unwrap_or(400.0)
}

pub(crate) fn style_italic(style: &str) -> bool {
    let s = norm(style);
    s.contains("italic") || s.contains("oblique") || s == "it"
}

impl FontDb {
    /// A database holding the face compiled in, whose system font scan reads `font_dirs`; in tests also
    /// the kit's other fonts, out of its repository (feature `testing`).
    pub fn with_font_dirs(font_dirs: Vec<std::path::PathBuf>) -> Self {
        let mut faces = Self::faces_compiled_in();
        faces.extend(crate::repository_fonts().iter().flat_map(|data| named_faces(&FontBytes::Static(data), |_| true)).map(Arc::new));
        Self::holding(faces, font_dirs)
    }

    /// A database with the face compiled in, and the files of the kit ([`to_come::PACKAGE`]) to come:
    /// a lookup answers as if they were all here, and names the ones it needs
    /// ([`FontDb::package_wants`]).
    pub fn from_package() -> Self {
        let mut db = Self::holding(Self::faces_compiled_in(), Vec::new());
        db.from_package = true;
        lock(&db.wants).package = kition_fontbook::Package::new(to_come::PACKAGE);
        let faces = to_come::package_faces(&db.wants);
        db.faces.write().unwrap_or_else(|e| e.into_inner()).extend(faces);
        db
    }

    fn faces_compiled_in() -> Vec<Arc<FontFace>> {
        named_faces(&FontBytes::Static(COMPILED_IN), |_| true).into_iter().map(Arc::new).collect()
    }

    fn holding(faces: Vec<Arc<FontFace>>, font_dirs: Vec<std::path::PathBuf>) -> Self {
        Self {
            faces: RwLock::new(faces),
            revision: AtomicU64::new(0),
            outlines: Mutex::new(HashMap::new()),
            fallbacks: RwLock::new(FallbackCache::default()),
            wants: Arc::default(),
            from_package: false,
            #[cfg(not(target_arch = "wasm32"))]
            catalog: RwLock::new(Vec::new()),
            font_dirs,
            #[cfg(not(target_arch = "wasm32"))]
            cataloged: std::sync::OnceLock::new(),
            #[cfg(not(target_arch = "wasm32"))]
            loading: Mutex::new(()),
            #[cfg(not(target_arch = "wasm32"))]
            sys: Mutex::new(SysFallback { enabled: true, ..Default::default() }),
            lent: Mutex::default(),
            lendable: RwLock::default(),
        }
    }

    /// Enable or disable the lazy system-font fallback for characters the loaded fonts lack
    /// (native only; on by default).
    pub fn set_system_fallback(&self, on: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.sys.lock().unwrap_or_else(|e| e.into_inner()).enabled = on;
        }
        // Misses remembered while it was off may be found now.
        self.fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        #[cfg(target_arch = "wasm32")]
        let _ = on;
    }

    /// Process-wide database: the kit's fonts, their files to come ([`fonts_from_package`]). In a
    /// process that did not say so (a test, a tool), [`FontDb::with_font_dirs`] over the installed system fonts, cataloged the
    /// first time a lookup by family name needs them (or ahead of time by [`FontDb::scan_in_background`]).
    pub fn global() -> &'static FontDb {
        #[cfg(any(test, feature = "testing"))]
        if REPOSITORY_ONLY.get() {
            static FIXTURE: std::sync::OnceLock<FontDb> = std::sync::OnceLock::new();
            return FIXTURE.get_or_init(|| FontDb::with_font_dirs(Vec::new()));
        }
        static DB: std::sync::OnceLock<FontDb> = std::sync::OnceLock::new();
        DB.get_or_init(|| if FROM_PACKAGE.load(Ordering::Relaxed) { FontDb::from_package() } else { FontDb::with_font_dirs(system_font_dirs()) })
    }

    fn read_faces(&self) -> std::sync::RwLockReadGuard<'_, Vec<Arc<FontFace>>> {
        self.faces.read().unwrap_or_else(|e| e.into_inner())
    }

    /// The system font catalog, scanned first if it hasn't been yet.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_catalog(&self) -> std::sync::RwLockReadGuard<'_, Vec<CatalogEntry>> {
        self.ensure_catalog();
        self.catalog.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Family names available (loaded plus cataloged system fonts), sorted and deduplicated. Like
    /// a word processor's font list, this holds each face's legacy family name too ("Roboto Light", "Inter
    /// SemiBold"), which [`FontDb::face`] resolves to that face.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self.read_faces().iter().flat_map(|f| [f.family.clone(), f.legacy_family.clone()]).collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(self.read_catalog().iter().flat_map(|c| [c.family.clone(), c.legacy.clone()]));
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// Style names available for `family` (Regular first, then by weight). For a legacy family
    /// name ("Roboto Light"), the styles of the faces it names ("Light", "Light Italic").
    pub fn styles(&self, family: &str) -> Vec<String> {
        let mut v: Vec<(bool, f32, String)> = Vec::new();
        for legacy in [false, true] {
            let named = |typographic: &str, legacy_name: &str| (if legacy { legacy_name } else { typographic }).eq_ignore_ascii_case(family);
            v.extend(
                self.read_faces()
                    .iter()
                    .filter(|f| named(&f.family, &f.legacy_family) && !f.style.contains('{'))
                    .map(|f| (f.italic, f.weight, f.style.clone())),
            );
            #[cfg(not(target_arch = "wasm32"))]
            for c in self.read_catalog().iter() {
                if named(&c.family, &c.legacy) && !v.iter().any(|(_, _, s)| s.eq_ignore_ascii_case(&c.style)) {
                    v.push((style_italic(&c.style), style_weight(&c.style), c.style.clone()));
                }
            }
            if !v.is_empty() {
                break;
            }
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        v.dedup_by(|a, b| a.2 == b.2);
        v.into_iter().map(|t| t.2).collect()
    }

    /// Add a user font (TTF/OTF/TTC bytes). Returns the number of faces added (0 if unparseable or
    /// every face was already present).
    pub fn add_font(&self, bytes: Vec<u8>) -> usize {
        self.add_fonts(vec![bytes])
    }

    /// Adds the faces of font files the host lent (engine contract E9b), all at once: a lookup sees
    /// the whole batch or none of it. `index` takes one face of a collection, `None` every face.
    /// A lent face comes before a face of the same family and style shipped with the kit, and one
    /// lent before is skipped. Returns how many faces were added.
    pub fn add_lent_fonts(&self, files: Vec<(Vec<u8>, Vec<u32>)>) -> usize {
        // The host answered: a text may be drawn in another font of its own.
        lock(&self.wants).offers = true;
        let faces = files
            .into_iter()
            .flat_map(|(bytes, indices)| named_faces(&FontBytes::owned(bytes), |index| indices.is_empty() || indices.contains(&index)));
        let mut new: Vec<Arc<FontFace>> = faces.map(|face| Arc::new(FontFace { lent: true, ..face })).collect();
        let mut lent = self.lent.lock().unwrap_or_else(|e| e.into_inner());
        new.retain(|f| lent.insert((f.family.to_lowercase(), f.style.to_lowercase())));
        if new.is_empty() {
            return 0;
        }
        let added = new.len();
        {
            let mut faces = self.faces.write().unwrap_or_else(|e| e.into_inner());
            faces.splice(0..0, new);
        }
        self.moved();
        added
    }

    /// Lookups answer otherwise from now on.
    fn moved(&self) {
        self.fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        self.revision.fetch_add(1, Ordering::AcqRel);
    }

    /// Sets the families the host can lend (engine contract E9b), each with every name the font
    /// gives it in other languages. From then on a text is drawn in the family it names, or the
    /// first of its stand-ins, that the host has: the face is asked for once a text needs it
    /// ([`FontDb::ask_host`]).
    pub fn set_lendable(&self, families: Vec<(String, Vec<String>)>) {
        let mut lendable = self.lendable.write().unwrap_or_else(|e| e.into_inner());
        if lendable.families() == families {
            return;
        }
        *lendable = Lendable::new(families);
        drop(lendable);
        self.moved();
    }

    /// The families the host can lend ([`FontDb::set_lendable`]).
    pub fn lendable(&self) -> Vec<(String, Vec<String>)> {
        self.lendable.read().unwrap_or_else(|e| e.into_inner()).families().to_vec()
    }

    /// Whether the host told of a family it can lend.
    pub(crate) fn hosted(&self) -> bool {
        !self.lendable.read().unwrap_or_else(|e| e.into_inner()).families().is_empty()
    }

    /// Whether the kit's fonts are files given one by one ([`FontDb::from_package`]).
    pub fn is_from_package(&self) -> bool {
        self.from_package
    }

    /// Whether a text needs a file that is not here and that nobody was asked for.
    pub fn wants_more(&self) -> bool {
        let wants = lock(&self.wants);
        !wants.host.is_empty() || !wants.package.wanted().is_empty()
    }

    /// The files of the kit texts were laid out with before they were here, in the order of
    /// [`to_come::PACKAGE`] (engine contract E9c). They stay until they come ([`FontDb::add_package_font`]).
    pub fn package_wants(&self) -> Vec<&'static str> {
        lock(&self.wants).package.wanted()
    }

    /// Adds a file of the kit, where its faces were expected; empty bytes when it could not be
    /// read: its text takes the next font. Returns how many faces were added.
    pub fn add_package_font(&self, file: &str, bytes: Vec<u8>) -> usize {
        let Some(at) = lock(&self.wants).package.settle(file) else { return 0 };
        let new: Vec<Arc<FontFace>> = named_faces(&FontBytes::owned(bytes), |_| true).into_iter().map(Arc::new).collect();
        let added = new.len();
        {
            let mut faces = self.faces.write().unwrap_or_else(|e| e.into_inner());
            let is_of_file = |face: &Arc<FontFace>| face.to_come.as_ref().is_some_and(|to_come| to_come.is_file(at));
            // A file's faces stand together.
            let start = faces.iter().position(is_of_file).unwrap_or(faces.len());
            let count = faces.iter().skip(start).take_while(|face| is_of_file(face)).count();
            faces.splice(start..start + count, new);
        }
        self.moved();
        added
    }

    /// The characters texts need of files of the kit that are not here and that the page did not draw yet (engine
    /// contract E9c).
    pub fn interim_text(&self) -> Vec<InterimText> {
        lock(&self.wants).package.interim_text()
    }

    /// Takes characters the page drew for the kit's `file` at `weight` with a font of its system: until the file
    /// came, its faces of that weight have these shapes, at the widths and with the line height the file has.
    /// Answers whether it took any.
    pub fn add_interim_glyphs(&self, file: &str, weight: u16, glyphs: &[i32]) -> bool {
        let (at, drawn) = {
            let mut wants = lock(&self.wants);
            let Some(at) = wants.package.add_interim(file, weight, glyphs) else { return false };
            let Some(drawn) = wants.package.interim(at, weight) else { return false };
            (at, drawn)
        };
        let is_drawn = |face: &FontFace| {
            face.to_come.as_ref().is_some_and(|to_come| to_come.is_file(at))
                && lock(&self.wants).package.interim(at, face.weight.round() as u16).is_some_and(|file| Arc::ptr_eq(&file, &drawn))
        };
        for face in self.faces.write().unwrap_or_else(|e| e.into_inner()).iter_mut().filter(|face| is_drawn(face)) {
            // Another face, with an id of its own: what was measured with the one before stays with that.
            let names = (face.family.clone(), face.style.clone(), face.legacy_family.clone());
            if let Some(new) = make_face(FontBytes::Owned(Arc::clone(&drawn)), 0, names.0, names.1, names.2, Vec::new()) {
                *face = Arc::new(FontFace {
                    aliases: face.aliases.clone(),
                    weight: face.weight,
                    italic: face.italic,
                    to_come: face.to_come.clone(),
                    ..new
                });
            }
        }
        self.moved();
        true
    }

    /// Lookups may answer with a face the host has not lent yet, if they could not since the last
    /// [`FontDb::ask_host`].
    pub fn offer_host_fonts(&self) {
        if !std::mem::replace(&mut lock(&self.wants).offers, true) {
            self.moved();
        }
    }

    /// The faces to ask the host for: those texts were laid out with before they were here, and
    /// those asked for before (whoever asks leaves out what was answered). Until the host lends one
    /// ([`FontDb::add_lent_fonts`]) or is asked again ([`FontDb::offer_host_fonts`]), text is drawn
    /// in the fonts that are here.
    pub fn ask_host(&self) -> Vec<HostFace> {
        let mut wants = lock(&self.wants);
        let new = std::mem::take(&mut wants.host);
        let asks = !new.is_empty();
        if asks {
            wants.asked.extend(new);
            wants.offers = false;
        }
        let asked = wants.asked.iter().cloned().collect();
        drop(wants);
        if asks {
            self.moved();
        }
        asked
    }

    /// The face the host is to lend for `family` in `style`, when it has the family and was not
    /// asked for that style of it.
    fn host_face(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        if to_come::is_for_output() {
            return None;
        }
        let lendable = self.lendable.read().unwrap_or_else(|e| e.into_inner());
        let (family, local_names) = lendable.find(family)?;
        let face = HostFace { family: family.clone(), bold: style_weight(style) >= 600.0, italic: style_italic(style) };
        to_come::host_face(&self.wants, face, local_names)
    }

    /// Moves whenever faces are added, the installed-font catalog changes or a font still to come is
    /// given up: resolution and layout caches are valid only while it stays.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// What a lookup's answer depends on besides its question: the key of a cache of answers.
    pub(crate) fn answers(&self) -> u64 {
        let revision = self.revision();
        // Resolution caches are shared even when a test selects a different database.
        #[cfg(any(test, feature = "testing"))]
        let revision = revision << 1 | u64::from(REPOSITORY_ONLY.get());
        revision << 1 | u64::from(to_come::is_for_output())
    }

    /// Add the faces of several font files at once: lookups see all of them or none, never a
    /// family with only some of its styles (which would resolve, and be cached as, the wrong
    /// face). Faces already present (same family and style) are skipped. Returns how many were
    /// added.
    fn add_fonts(&self, files: Vec<Vec<u8>>) -> usize {
        let new = files.into_iter().flat_map(|bytes| named_faces(&FontBytes::owned(bytes), |_| true)).map(Arc::new).collect::<Vec<_>>();
        let mut faces = self.faces.write().unwrap_or_else(|e| e.into_inner());
        let mut added = 0;
        for f in new {
            if !faces.iter().any(|g| g.family.eq_ignore_ascii_case(&f.family) && g.style.eq_ignore_ascii_case(&f.style)) {
                faces.push(f);
                added += 1;
            }
        }
        if added > 0 {
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
        added
    }

    /// Catalog the installed fonts unless that has been done: the first caller scans the font
    /// folders, any other waits for that scan to finish.
    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_catalog(&self) {
        self.cataloged.get_or_init(|| {
            self.scan_font_dirs();
        });
    }

    /// Catalog the installed fonts on a background thread, so the first lookup by family name
    /// (opening a file, the font menus) doesn't wait for the scan. A no-op once they are
    /// cataloged, and on wasm.
    pub fn scan_in_background(&'static self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.cataloged.get().is_none() {
            // A failed spawn leaves the scan to the first lookup that needs it.
            let _ = std::thread::Builder::new().name("font-scan".into()).spawn(move || self.ensure_catalog());
        }
    }

    /// Scan the font folders again (fonts installed or removed since), cataloging the faces
    /// found (native only). Font data is loaded when a cataloged family is first resolved.
    /// Returns the number of faces cataloged.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_system_fonts(&self) -> usize {
        // The first scan, or a rescan once it is done (never both at once).
        let mut first = None;
        self.cataloged.get_or_init(|| first = Some(self.scan_font_dirs()));
        first.unwrap_or_else(|| self.scan_font_dirs())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn scan_font_dirs(&self) -> usize {
        if self.font_dirs.is_empty() || !SYSTEM_FONTS.load(Ordering::Relaxed) {
            return 0;
        }
        let mut found = Vec::new();
        let mut stack = self.font_dirs.clone();
        // Each folder once, however links lead back to it.
        let mut visited = std::collections::HashSet::new();
        while let Some(d) = stack.pop() {
            if !visited.insert(std::fs::canonicalize(&d).unwrap_or_else(|_| d.clone())) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) {
                    continue;
                }
                for (family, style, legacy, aliases) in file_faces(&p) {
                    if is_placeholder_family(&family) {
                        continue;
                    }
                    found.push(CatalogEntry { family, style, legacy, aliases, path: p.clone() });
                }
            }
        }
        let n = found.len();
        log::debug!("cataloged {n} system font faces");
        *self.catalog.write().unwrap_or_else(|e| e.into_inner()) = found;
        self.revision.fetch_add(1, Ordering::AcqRel);
        // A font installed since may cover characters no font covered before: look again.
        self.sys.lock().unwrap_or_else(|e| e.into_inner()).misses.clear();
        self.fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        n
    }

    /// Load the files of the installed `family`: the whole typographic family, also when asked for
    /// by a legacy name ("Roboto Light" loads Roboto), so a family never loads with only some of
    /// its styles. Returns whether any face was added.
    #[cfg(not(target_arch = "wasm32"))]
    fn load_cataloged(&self, family: &str) -> bool {
        let _loading = self.loading.lock().unwrap_or_else(|e| e.into_inner());
        // Another lookup may have loaded it while this one waited.
        if self.is_loaded(family) {
            return true;
        }
        let paths: Vec<std::path::PathBuf> = {
            let cat = self.read_catalog();
            let families: Vec<&str> = cat.iter().filter(|c| c.named(family)).map(|c| c.family.as_str()).collect();
            let mut p: Vec<_> = cat.iter().filter(|c| families.iter().any(|f| c.family.eq_ignore_ascii_case(f))).map(|c| c.path.clone()).collect();
            p.sort();
            p.dedup();
            p
        };
        let files = paths.iter().filter_map(|p| std::fs::read(p).ok()).collect();
        self.add_fonts(files) > 0
    }

    /// Resolve a family + style to a face, falling back to the closest style of the family, then to
    /// Source Sans 3 Regular. `family` is a typographic family ("Roboto") or a face's legacy family
    /// name ("Roboto Light", whose styles are Light and Light Italic). Installed system fonts are
    /// found by name whatever ran before.
    pub fn face(&self, family: &str, style: &str) -> Arc<FontFace> {
        if let Some(f) = self.find(family, style) {
            return f;
        }
        // Look again even when this load added nothing: another thread may have just loaded it.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.load_cataloged(family);
            if let Some(f) = self.find(family, style) {
                return f;
            }
        }
        self.find(FALLBACK_FAMILY, style)
            .or_else(|| self.find(FALLBACK_FAMILY, "Regular"))
            .or_else(|| self.read_faces().first().cloned())
            .unwrap_or_else(last_resort_face)
    }

    /// Is `family` available (loaded, installed on the system, or the host's to lend)?
    pub fn has_family(&self, family: &str) -> bool {
        if self.is_loaded(family) {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.read_catalog().iter().any(|c| c.named(family)) {
            return true;
        }
        self.host_face(family, "Regular").is_some()
    }

    /// Is a face named `family` (its typographic or legacy family) loaded?
    fn is_loaded(&self, family: &str) -> bool {
        self.read_faces().iter().any(|f| f.named(family))
    }

    /// A variable font's axes: (tag, name, min, default, max), empty for static fonts.
    pub fn axes(&self, family: &str, style: &str) -> Vec<(String, String, f32, f32, f32)> {
        let face = self.face(family, base_style(style));
        face.need_file();
        let Some(f) = face.skrifa() else { return vec![] };
        f.axes()
            .iter()
            .map(|a| {
                let tag = String::from_utf8_lossy(&a.tag().to_be_bytes()).to_string();
                let name = f.localized_strings(a.name_id()).english_or_first().map(|s| s.to_string()).unwrap_or_else(|| tag.clone());
                (tag, name, a.min_value(), a.default_value(), a.max_value())
            })
            .collect()
    }

    /// `Style {wght:650,wdth:90}`: the named style's font at those axis values, made on first use.
    fn instance(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        let open = style.find('{')?;
        let base = self.find(family, style[..open].trim())?;
        base.need_file();
        if base.skrifa().is_none_or(|f| f.axes().is_empty()) {
            return Some(base);
        }
        let mut coords = base.coords.clone();
        for kv in style[open + 1..].trim_end_matches('}').split(',') {
            let (k, v) = kv.split_once(':')?;
            let k = k.trim().as_bytes();
            let v: f32 = v.trim().parse().ok()?;
            if k.len() != 4 {
                return None;
            }
            let tag = [k[0], k[1], k[2], k[3]];
            match coords.iter_mut().find(|(t, _)| *t == tag) {
                Some(c) => c.1 = v,
                None => coords.push((tag, v)),
            }
        }
        let f = make_face(base.bytes.clone(), base.index, base.family.clone(), style.to_string(), base.legacy_family.clone(), coords)?;
        let f = Arc::new(FontFace { lent: base.lent, ..f });
        self.faces.write().unwrap_or_else(|e| e.into_inner()).push(f.clone());
        self.revision.fetch_add(1, Ordering::AcqRel);
        Some(f)
    }

    fn find(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        if style.contains('{') {
            {
                let faces = self.read_faces();
                if let Some(f) = faces.iter().find(|f| f.named(family) && f.style == style) {
                    return Some(f.clone());
                }
            }
            return self.instance(family, style);
        }
        // The host's own font comes before one of the same name the kit ships.
        if let Some(face) = self.host_face(family, style) {
            return Some(face);
        }
        let faces = self.read_faces();
        let mut cands: Vec<&Arc<FontFace>> = faces.iter().filter(|f| f.family.eq_ignore_ascii_case(family)).collect();
        if cands.is_empty() {
            // A legacy family name: choose among the faces it names (bold and italic as usual).
            cands = faces.iter().filter(|f| f.legacy_family.eq_ignore_ascii_case(family)).collect();
        }
        if cands.is_empty() {
            // A lent family's name in another language ("宋体" for SimSun).
            cands = faces.iter().filter(|f| f.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(family))).collect();
        }
        if cands.is_empty() {
            return None;
        }
        let ns = norm(style);
        if let Some(f) = cands.iter().find(|f| norm(&f.style) == ns) {
            return Some((*f).clone());
        }
        let (tw, ti) = (style_weight(style), style_italic(style));
        cands
            .iter()
            .min_by(|a, b| {
                let sa = (a.weight - tw).abs() + if a.italic != ti { 1000.0 } else { 0.0 };
                let sb = (b.weight - tw).abs() + if b.italic != ti { 1000.0 } else { 0.0 };
                // Lent faces stand in the order the host was asked for them: of two as near, the
                // lighter one, whichever came first.
                let lighter = if a.lent && b.lent { a.weight.total_cmp(&b.weight) } else { std::cmp::Ordering::Equal };
                sa.total_cmp(&sb).then(lighter)
            })
            .map(|f| (*f).clone())
    }

    /// First face (fallback family first, then load order) that covers `c`; on native, system
    /// fonts are cataloged and loaded lazily the first time no loaded face covers a character.
    pub fn fallback_for(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        self.fallback_styled(c, exclude, false, false)
    }

    /// [`Self::fallback_for`], preferring a bold and/or italic face of the chosen family (so
    /// bold Persian text in a font without Persian letters stays bold).
    pub fn fallback_styled(&self, c: char, exclude: u32, bold: bool, italic: bool) -> Option<Arc<FontFace>> {
        let base = self.cached_fallback(c, exclude)?;
        if !bold && !italic {
            return Some(base);
        }
        let style = match (bold, italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            _ => "Italic",
        };
        let styled = self.face(&base.family, style);
        Some(if styled.family.eq_ignore_ascii_case(&base.family) && styled.covers(c) && styled.id != exclude { styled } else { base })
    }

    /// The fallback search, cached per (character, excluded face) until more faces load or the
    /// font folders are scanned again.
    fn cached_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        let now = || (self.read_faces().len(), self.answers());
        let (n, answers) = now();
        {
            let cache = self.fallbacks.read().unwrap_or_else(|e| e.into_inner());
            if (cache.faces, cache.answers) == (n, answers)
                && let Some(hit) = cache.map.get(&(c, exclude))
            {
                return hit.clone();
            }
        }
        let found = self.search_fallback(c, exclude);
        // Keyed by the face count after the search (a system fallback may have loaded fonts).
        let (n, answers) = now();
        let mut cache = self.fallbacks.write().unwrap_or_else(|e| e.into_inner());
        if (cache.faces, cache.answers) != (n, answers) || cache.map.len() >= FALLBACK_CACHE_MAX {
            cache.map.clear();
            (cache.faces, cache.answers) = (n, answers);
        }
        cache.map.insert((c, exclude), found.clone());
        found
    }

    fn search_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        self.loaded_fallback(c, exclude)
            .or_else(|| {
                #[cfg(not(target_arch = "wasm32"))]
                if self.system_fallback(c) {
                    return self.loaded_fallback(c, exclude);
                }
                None
            })
            .or_else(|| self.host_fallback(c, exclude))
    }

    /// A font of the host's for a character of a script nothing here has. It is found by its name,
    /// never among the faces lent for other text: what a document looks like does not depend on what
    /// another one opened before it was lent.
    fn host_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        if !self.hosted() {
            return None;
        }
        to_come::host_fallbacks(c).iter().find_map(|family| {
            let face = self.has_family(family).then(|| self.face(family, "Regular"))?;
            (face.id != exclude && face.named(family) && face.covers(c)).then_some(face)
        })
    }

    fn loaded_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        let faces = self.read_faces();
        let mut order: Vec<&Arc<FontFace>> = faces.iter().filter(|f| f.id != exclude && !f.lent).collect();
        // Right-to-left letters prefer a font made for the script, so a word isn't split across
        // fonts (that breaks Arabic joining).
        let rank = |f: &FontFace| {
            if crate::is_rtl(c) || arabic_block(c) {
                RTL_FALLBACKS.iter().position(|n| f.family.eq_ignore_ascii_case(n)).unwrap_or(RTL_FALLBACKS.len())
            } else {
                0
            }
        };
        order.sort_by_key(|f| (rank(f), !f.family.eq_ignore_ascii_case(FALLBACK_FAMILY), f.italic, (f.weight - 400.0).abs() as i32));
        order.into_iter().find(|f| f.stands_in_for(c)).cloned()
    }

    /// Load a system font covering `c` (preferred fallback families first, then any cataloged
    /// file under 40 MB). Returns true if one was loaded. Misses are remembered.
    #[cfg(not(target_arch = "wasm32"))]
    fn system_fallback(&self, c: char) -> bool {
        if c.is_control() || c.is_whitespace() {
            return false;
        }
        {
            let sys = self.sys.lock().unwrap_or_else(|e| e.into_inner());
            if !sys.enabled || sys.misses.contains(&c) {
                return false;
            }
        }
        let covered = |db: &FontDb| db.read_faces().iter().any(|f| f.stands_in_for(c));
        let cataloged: Vec<String> = self.read_catalog().iter().map(|e| e.family.clone()).collect();
        let rtl = crate::is_rtl(c) || arabic_block(c);
        let preferred = RTL_FALLBACKS.iter().filter(|_| rtl);
        for fam in preferred.chain(SYSTEM_FALLBACKS.iter()) {
            if !self.is_loaded(fam) && cataloged.iter().any(|f| f.eq_ignore_ascii_case(fam)) {
                self.load_cataloged(fam);
                if covered(self) {
                    return true;
                }
            }
        }
        let mut paths: Vec<std::path::PathBuf> = self.catalog.read().unwrap_or_else(|e| e.into_inner()).iter().map(|e| e.path.clone()).collect();
        paths.sort();
        paths.dedup();
        for p in paths {
            if std::fs::metadata(&p).map(|m| m.len() > 40 << 20).unwrap_or(true) {
                continue;
            }
            let Ok(data) = std::fs::read(&p) else { continue };
            let hit = enumerate_faces(&data).iter().any(|f| skrifa::FontRef::from_index(&data, f.index).is_ok_and(|f| f.charmap().map(c).is_some()));
            if hit && self.add_font(data) > 0 && covered(self) {
                return true;
            }
        }
        self.sys.lock().unwrap_or_else(|e| e.into_inner()).misses.insert(c);
        false
    }

    /// Glyph outline in font units, y-down (flipped), cached per (face, glyph).
    pub fn outline(&self, face: &FontFace, gid: u32) -> Arc<BezPath> {
        let key = (face.id, gid);
        if let Some(p) = self.outlines.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return p.clone();
        }
        face.need_file();
        if gid == 0 && face.is_to_come() {
            // The fallback face's missing-glyph box, for a character it stands in for a moment.
            return Arc::default();
        }
        let mut pen = FlipPen(BezPath::new());
        if let Some(f) = face.skrifa()
            && let Some(g) = f.outline_glyphs().get(GlyphId::new(gid))
        {
            let _ = g.draw(DrawSettings::unhinted(Size::unscaled(), face.location()), &mut pen);
        }
        let p = Arc::new(pen.0);
        let mut cache = self.outlines.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= OUTLINE_CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, p.clone());
        p
    }
}

struct FlipPen(BezPath);

impl OutlinePen for FlipPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, -y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, -y as f64));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0 as f64, -cy0 as f64), (x as f64, -y as f64));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0 as f64, -cy0 as f64), (cx1 as f64, -cy1 as f64), (x as f64, -y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[path = "tests_sysfonts.rs"]
mod tests_sysfonts;

#[cfg(test)]
#[path = "tests_line_metrics.rs"]
mod tests_line_metrics;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_family_keeps_the_style_words_that_are_not_regular_bold_or_italic() {
        for (family, style, legacy) in [
            ("Roboto", "Regular", "Roboto"),
            ("Roboto", "Bold Italic", "Roboto"),
            ("Roboto", "italic", "Roboto"),
            ("Roboto", "Light", "Roboto Light"),
            ("Roboto", "Light Italic", "Roboto Light"),
            ("Roboto", "Condensed Bold", "Roboto Condensed"),
            ("Inter", "SemiBold", "Inter SemiBold"),
            ("Inter", "ExtraBold  Italic", "Inter ExtraBold"),
            ("Inter", "Medium {wght:520}", "Inter Medium"),
            ("Inter", "", "Inter"),
        ] {
            assert_eq!(legacy_family(family, style), legacy, "{family} {style}");
        }
    }

    #[test]
    fn faces_are_found_by_their_legacy_family_name() {
        // Bundled static fonts whose name ID 1 differs from the typographic family.
        let db = FontDb::with_font_dirs(vec![]);
        let families = db.families();
        for name in ["Inter", "Inter Medium", "Inter SemiBold", "Source Sans 3 Semibold", "Source Serif 4 Semibold"] {
            assert!(families.iter().any(|f| f == name), "{name} in {families:?}");
            assert!(db.has_family(name));
        }
        let semibold = db.face("Source Serif 4 Semibold", "Regular");
        assert_eq!((semibold.family.as_str(), semibold.style.as_str()), ("Source Serif 4", "Semibold"));
        assert_eq!(db.face("inter medium", "Regular").style, "Medium");
        assert_eq!(db.face("Inter SemiBold", "Regular").style, "SemiBold");
        // Bold and italic choose within the faces the legacy name covers; the family's own Bold
        // isn't one of them.
        assert_eq!(db.face("Source Serif 4 Semibold", "Bold").style, "Semibold");
        assert_eq!(db.face("Source Serif 4 Semibold", "Italic").style, "Semibold");
        assert_eq!(db.styles("Source Sans 3 Semibold"), ["Semibold"]);
        // The typographic family is unchanged.
        assert_eq!(db.face("Source Serif 4", "Bold").style, "Bold");
        assert_eq!(db.face("Source Serif 4", "Regular").style, "Regular");
        assert_eq!(db.face("Source Serif 4", "Regular").legacy_family, "Source Serif 4");
        // Not a name any face has.
        assert!(!db.has_family("Source Serif 4 Light"));
        assert_eq!(db.face("Source Serif 4 Light", "Regular").family, FALLBACK_FAMILY);
    }

    #[test]
    fn a_legacy_named_instance_with_axis_settings_is_made_once() {
        let db = FontDb::with_font_dirs(vec![]);
        let a = db.face("Inter Medium", "Medium {wght:520}");
        let b = db.face("Inter Medium", "Medium {wght:520}");
        assert_eq!(a.id(), b.id());
        assert_eq!(a.legacy_family, "Inter Medium");
    }
}
