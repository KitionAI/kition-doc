//! Fonts that are not here until a text needs them: a text gets the face it would get with every
//! one here, and only what it is laid out with is asked for.

use std::path::Path;

use kition_fontbook::packaged::describe;
use kition_fontbook::testing::TestFont;

use super::*;
use crate::{FontDb, shape, word};

const FAMILIES: &[&str] = &[
    "Source Sans 3",
    "Source Sans 3 Semibold",
    "Source Serif 4",
    "source serif 4",
    "Inter",
    "Inter Medium",
    "JetBrains Mono",
    "Droid Sans Fallback",
    "Carlito",
    "Caladea",
    "Arimo",
    "Arimo SemiBold",
    "Tinos",
    "Cousine",
    "BIZ UDMincho",
    "BIZ UDPGothic",
    "Shippori Mincho",
    "NanumGothic",
    crate::KOREAN_FALLBACK_LOCAL_NAME,
    crate::ARABIC_FALLBACK_FAMILY,
    crate::THAI_FALLBACK_FAMILY,
    crate::DEVANAGARI_FALLBACK_FAMILY,
    crate::MATH_SIGNS_FAMILY,
    crate::SIGNS_FAMILIES[0],
    crate::SIGNS_FAMILIES[1],
    crate::EMOJI_FAMILY,
    "Calibri",
    "No Such Font",
];
const STYLES: &[&str] = &["Regular", "Bold", "Italic", "Bold Italic", "Semibold", "Light"];
/// Latin, Greek, Cyrillic, Hebrew, Chinese, Japanese, Korean, a sign, an arrow, Thai, a picture.
const CHARACTERS: &str = "Aé…αЖשﬁ中文の한안→■☑ก😀";

/// The files of the kit: Kition Doc's own fonts, and those of the kition-resources checkout next to the
/// repository. `None` (and a note) without one.
fn files() -> Option<Vec<(&'static str, Vec<u8>)>> {
    let found = crate::repository::fonts();
    if found.len() < PACKAGE.len() {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return None;
    }
    Some(found.iter().map(|(file, data)| (*file, data.to_vec())).collect())
}

/// What a face is, whether its file is here or not.
fn said(face: &FontFace) -> (String, String, String, i32, bool) {
    (face.family.clone(), face.style.clone(), face.legacy_family.clone(), face.weight.round() as i32, face.italic)
}

/// Every answer the database gives to the lookups above.
fn answers(db: &FontDb) -> Vec<String> {
    let mut all = vec![format!("{:?}", db.families())];
    for family in FAMILIES {
        all.push(format!("{family}: {} {:?}", db.has_family(family), db.styles(family)));
        for style in STYLES {
            let face = db.face(family, style);
            all.push(format!("{family} {style}: {:?}", said(&face)));
            for c in CHARACTERS.chars() {
                let instead = db.fallback_for(c, face.id()).map(|face| said(&face));
                all.push(format!("{family} {style} {c}: {} {instead:?}", face.covers(c)));
            }
        }
    }
    all
}

fn wants(db: &FontDb) -> Vec<&'static str> {
    db.package_wants()
}

#[test]
fn the_package_is_described_as_its_files_are() {
    let compiled_in = &kition_fonts::SOURCE_SANS3_REGULAR;
    let data = std::fs::read(Path::new(env!("KITION_RESOURCES_DIR")).join("fonts").join(compiled_in.file)).unwrap();
    assert!(describe(compiled_in.file, &data).is_some_and(|description| description == *compiled_in));
    for (file, data) in files().unwrap_or_default() {
        let font = PACKAGE.iter().find(|font| font.file == file).unwrap();
        assert!(describe(file, &data).is_some_and(|description| description == **font), "{file}");
    }
}

/// The page is built with every file the engine may ask for: those the kit's lock lists.
#[test]
fn the_page_is_built_with_the_whole_package() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let listed = kition_resources::Lock::beside(&root).unwrap().unwrap();
    for font in PACKAGE {
        assert!(listed.file(&format!("fonts/{}", font.file)).is_some(), "{}", font.file);
    }
    let script = std::fs::read_to_string(root.join("web/scripts/build-engine.sh")).unwrap();
    assert!(script.contains("tools/resources.mjs\" folder"));
    assert!(PACKAGE.iter().all(|font| font.file != kition_fonts::SOURCE_SANS3_REGULAR.file), "the font compiled in");
}

/// The first answer that differs, with what was expected.
fn first_difference(found: &[String], expected: &[String]) -> Option<String> {
    let other = found.iter().zip(expected).find(|(found, expected)| found != expected);
    other
        .map(|(found, expected)| format!("{found}\nexpected {expected}"))
        .or_else(|| (found.len() != expected.len()).then(|| "more answers".to_owned()))
}

/// Whichever files are here, and in whatever order they came, a lookup answers as with all of them.
#[test]
fn a_lookup_answers_as_with_every_file_here() {
    let Some(files) = files() else { return };
    let none = FontDb::from_package();
    let expected = answers(&none);
    for (at, (file, data)) in files.iter().enumerate().rev() {
        assert!(none.add_package_font(file, data.clone()) > 0, "{file}");
        if at % 7 == 0 {
            assert_eq!(first_difference(&answers(&none), &expected), None, "after {file}");
        }
    }
    assert_eq!(first_difference(&answers(&none), &expected), None, "with every file here");
    assert!(wants(&none).is_empty());

    // The same fonts, in memory from the start.
    let every = FontDb::with_font_dirs(Vec::new());
    every.set_system_fallback(false);
    assert_eq!(first_difference(&answers(&every), &expected), None, "as with every font in memory");
}

#[test]
fn only_what_a_text_is_shaped_with_is_asked_for() {
    let db = FontDb::from_package();
    answers(&db);
    assert!(wants(&db).is_empty(), "a lookup asks for nothing");
    assert!(shape(&db.face("Source Sans 3", "Regular"), "Report", &[], |c| c).iter().all(|glyph| glyph.gid != 0));
    assert!(wants(&db).is_empty(), "the face everything falls back to is always here");

    shape(&db.face("Carlito", "Bold"), "Report", &[], |c| c);
    assert_eq!(wants(&db), ["carlito/Carlito-Bold.ttf"]);
    let latin = db.face("Carlito", "Regular");
    let chinese = db.fallback_for('中', latin.id()).unwrap();
    assert_eq!(wants(&db), ["carlito/Carlito-Bold.ttf"]);
    word::line_metrics(&chinese);
    assert_eq!(wants(&db), ["droid-sans-fallback/DroidSansFallbackFull.ttf", "carlito/Carlito-Bold.ttf"], "in the package's order");
    assert!(db.outline(&chinese, 0).elements().is_empty(), "no missing-glyph box while the font is on its way");
}

#[test]
fn a_file_brings_its_faces_and_is_asked_for_no_more() {
    let Some(files) = files() else { return };
    let give = |db: &FontDb, file: &str| db.add_package_font(file, files.iter().find(|(name, _)| *name == file).unwrap().1.clone());
    let db = FontDb::from_package();
    let to_come = db.face("Arimo", "Bold");
    shape(&to_come, "Report", &[], |c| c);
    assert_eq!(wants(&db), ["arimo/Arimo-Variable.ttf"]);
    let revision = db.revision();
    assert_eq!(give(&db, "arimo/Arimo-Variable.ttf"), 4, "every style the variable font names");
    assert!(db.revision() > revision, "layouts are made again");
    assert!(wants(&db).is_empty());
    let bold = db.face("Arimo", "Bold");
    assert!(bold.is_variable() && bold.id() != to_come.id());
    let advance = |face: &FontFace| shape(face, "Report", &[], |c| c).iter().map(|glyph| glyph.x_advance).sum::<i32>();
    assert!(advance(&bold) > advance(&db.face("Arimo", "Regular")), "at its own weight");
    assert_eq!(give(&db, "arimo/Arimo-Variable.ttf"), 0, "a file comes once");
    // A style with axis settings is made of the font's file.
    assert_eq!(db.face("Inter", "SemiBold {wght:650}").style, "SemiBold");
    assert_eq!(wants(&db), ["inter-static/Inter-SemiBold.ttf"]);
    assert_eq!(db.add_package_font("arimo/Arial.ttf", Vec::new()), 0, "and only one of the package");
}

/// Each character as a page draws it for a font to come: a box half an em high, half an em wide.
fn drawn(characters: &str) -> Vec<i32> {
    let half = kition_fontbook::interim::EM / 2;
    characters.chars().flat_map(|c| [u32::from(c) as i32, half, 1, 4, 0, 0, 0, half, half, half, half, 0]).collect()
}

/// Until a file came a text is set in what the page drew for it: at the file's widths and on its lines, bold at
/// its own weight. Lookups answer as before, and the file is wanted as before.
#[test]
fn a_text_is_drawn_before_its_font_came() {
    let db = FontDb::from_package();
    let expected = answers(&db);
    let text = |db: &FontDb, family: &str, style: &str, text: &str| {
        let face = db.face(family, style);
        let glyphs = shape(&face, text, &[], |c| c);
        (face, glyphs)
    };
    text(&db, "Arimo", "Regular", "Hi");
    text(&db, "Arimo", "Bold", "H");
    text(&db, "Droid Sans Fallback", "Regular", "\u{4e09}");
    let asked = |db: &FontDb| db.interim_text().into_iter().map(|text| (text.family, text.weight, text.characters)).collect::<Vec<_>>();
    assert_eq!(asked(&db), [("Droid Sans Fallback", 400, "\u{4e09}".to_owned()), ("Arimo", 400, "Hi".to_owned()), ("Arimo", 700, "H".to_owned())]);

    let (arimo, droid) = ("arimo/Arimo-Variable.ttf", "droid-sans-fallback/DroidSansFallbackFull.ttf");
    let (before, revision) = (db.face("Arimo", "Regular"), db.revision());
    assert!(
        db.add_interim_glyphs(arimo, 400, &drawn("Hi"))
            && db.add_interim_glyphs(arimo, 700, &drawn("H"))
            && db.add_interim_glyphs(droid, 400, &drawn("\u{4e09}"))
    );
    assert!(!db.add_interim_glyphs("arimo/Arial.ttf", 400, &drawn("Hi")), "only for a font of the package");
    assert!(db.revision() > revision, "layouts are made again");
    assert_eq!(first_difference(&answers(&db), &expected), None, "a lookup answers as before");
    assert!(asked(&db).is_empty());
    assert_eq!(wants(&db), [droid, arimo], "the files are wanted as before");

    let (face, glyphs) = text(&db, "Arimo", "Regular", "Hi");
    assert!(face.id() != before.id(), "what was measured with the other shapes is not kept");
    let font = &kition_fonts::ARIMO_VARIABLE;
    let widths = |glyphs: &[crate::ShapedGlyph]| glyphs.iter().map(|glyph| glyph.x_advance).collect::<Vec<_>>();
    assert_eq!(widths(&glyphs), ['H', 'i'].map(|c| i32::from(font.advance(c, 400).unwrap())), "as wide as the font has them");
    let bounds = kurbo::Shape::bounding_box(&*db.outline(&face, glyphs[0].gid));
    assert_eq!((bounds.y0, bounds.y1, bounds.x1), (-face.upem / 2.0, 0.0, f64::from(glyphs[0].x_advance)));
    let (bold, heavy) = text(&db, "Arimo", "Bold", "H");
    assert_eq!(widths(&heavy), [i32::from(font.advance('H', 700).unwrap())]);
    assert!(bold.weight >= 700.0 && !db.outline(&bold, heavy[0].gid).elements().is_empty());
    let (chinese, square) = text(&db, "Droid Sans Fallback", "Regular", "\u{4e09}");
    assert_eq!(f64::from(square[0].x_advance), chinese.upem);

    // What was not drawn keeps its room, and is asked for.
    let (_, more) = text(&db, "Droid Sans Fallback", "Regular", "\u{4e09}\u{4e8c}");
    assert!(more[1].x_advance == more[0].x_advance && db.outline(&chinese, more[1].gid).elements().is_empty());
    assert_eq!(asked(&db), [("Droid Sans Fallback", 400, "\u{4e8c}".to_owned())]);

    // Its lines and its width stay when the file comes, and it is drawn with that.
    let lines = word::line_metrics(&face);
    let Some(files) = files() else { return };
    assert_eq!(db.add_package_font(arimo, files.iter().find(|(file, _)| *file == arimo).unwrap().1.clone()), 4);
    let (real, set) = text(&db, "Arimo", "Regular", "Hi");
    assert!(!real.is_to_come() && !db.add_interim_glyphs(arimo, 400, &drawn("x")), "too late for a drawing");
    assert_eq!((word::line_metrics(&real), widths(&set)), (lines, widths(&glyphs)));
}

/// A radical of Chinese characters, which a text copied out of a PDF often holds for the ideograph,
/// is drawn with the ideograph by a font without it, before the font came and after. The text keeps
/// its own character.
#[test]
fn a_radical_is_drawn_with_the_ideograph_it_looks_like() {
    let db = FontDb::from_package();
    let (radicals, ideographs) = ("\u{2f45}\u{2f2f}\u{2ed3}", "\u{65b9}\u{5de5}\u{957f}");
    let latin = db.face("Arimo", "Regular");
    for (radical, ideograph) in radicals.chars().zip(ideographs.chars()) {
        assert!(!latin.covers(radical) && latin.drawn_as(radical) == radical, "a font with neither draws neither");
        let face = db.fallback_for(radical, latin.id()).unwrap();
        assert_eq!((face.family.as_str(), face.drawn_as(radical)), ("Droid Sans Fallback", ideograph));
    }
    let set = |text: &str| {
        let face = db.face("Droid Sans Fallback", "Regular");
        shape(&face, text, &[], |c| c).into_iter().map(|glyph| (glyph.gid, glyph.cluster, glyph.x_advance)).collect::<Vec<_>>()
    };
    assert_eq!(set(radicals), set(ideographs));
    let asked: Vec<_> = db.interim_text().into_iter().map(|text| text.characters).collect();
    assert!(asked.iter().any(|text| text.contains('\u{65b9}')) && !asked.iter().any(|text| text.contains('\u{2f45}')), "{asked:?}");

    let Some(files) = files() else { return };
    let droid = "droid-sans-fallback/DroidSansFallbackFull.ttf";
    db.add_package_font(droid, files.iter().find(|(file, _)| *file == droid).unwrap().1.clone());
    let drawn = set(radicals);
    assert!(drawn == set(ideographs) && drawn.iter().all(|(gid, ..)| *gid != 0), "{drawn:?}");
}

/// The hyphens with codes of their own (U+2010, and U+2011, where no line breaks) are drawn with
/// the keyboard's by a font that has only that one, not in another face of another height.
#[test]
fn a_coded_hyphen_is_drawn_with_the_fonts_own_hyphen() {
    let db = FontDb::from_package();
    let (without, with) = (db.face("Cousine", "Regular"), db.face("Arimo", "Regular"));
    for hyphen in ['\u{2010}', '\u{2011}'] {
        assert!(without.covers(hyphen) && without.drawn_as(hyphen) == '-', "{hyphen:?}");
        assert!(with.covers(hyphen) && with.drawn_as(hyphen) == hyphen, "a font with the sign draws it itself");
    }
    let set = |text: &str| shape(&without, text, &[], |c| c).into_iter().map(|glyph| (glyph.gid, glyph.x_advance)).collect::<Vec<_>>();
    assert_eq!(set("a\u{2011}b\u{2010}c"), set("a-b-c"));
}

/// Emoji, and Arabic letters, are drawn with fonts of the kit's own; those fonts change no other
/// character, though they have digits, letters and signs too.
#[test]
fn emoji_and_arabic_have_fonts_of_the_kit() {
    let db = FontDb::from_package();
    let latin = db.face("Source Sans 3", "Regular");
    let family = |c: char| db.fallback_for(c, latin.id()).map(|face| face.family.clone());
    for c in ['\u{1f680}', '\u{1f600}', '\u{2705}', '\u{2b50}', '\u{1f1e8}'] {
        assert_eq!(family(c).as_deref(), Some(crate::EMOJI_FAMILY), "{c:?}");
    }
    for c in ['\u{633}', '\u{644}', '\u{6cc}', '\u{663}'] {
        assert_eq!(family(c).as_deref(), Some(crate::ARABIC_FALLBACK_FAMILY), "{c:?}");
    }
    let (emoji, arabic) = (db.face(crate::EMOJI_FAMILY, "Regular"), db.face(crate::ARABIC_FALLBACK_FAMILY, "Regular"));
    for c in ['1', '#', '\u{a9}'] {
        assert!(emoji.covers(c) && !emoji.stands_in_for(c), "{c:?}");
    }
    assert!(arabic.covers('A') && !arabic.stands_in_for('A') && !arabic.stands_in_for('\u{2026}'));

    let Some(files) = files() else { return };
    let file = "noto-color-emoji/Noto-COLRv1.ttf";
    db.add_package_font(file, files.iter().find(|(name, _)| *name == file).unwrap().1.clone());
    let emoji = db.face(crate::EMOJI_FAMILY, "Regular");
    assert!(emoji.is_in_colour(emoji.glyph_for('\u{1f680}')) && !emoji.is_in_colour(emoji.glyph_for(' ')));
    // A family of three, a flag and a number in a key are one picture each.
    for text in ["\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}", "\u{1f1e8}\u{1f1f3}", "1\u{fe0f}\u{20e3}"] {
        let drawn = shape(&emoji, text, &[], |c| c);
        assert_eq!(drawn.iter().filter(|glyph| emoji.is_in_colour(glyph.gid)).count(), 1, "{text:?}: {drawn:?}");
    }
}

/// Signs that are no emoji by themselves are drawn in the text's colour, and Thai and Hindi with their
/// letters, by fonts of the kit's own, which change no other character.
#[test]
fn signs_thai_and_devanagari_have_fonts_of_the_kit() {
    let db = FontDb::from_package();
    let latin = db.face("Source Sans 3", "Regular");
    let family = |c: char| db.fallback_for(c, latin.id()).map(|face| face.family.clone());
    let [signs, more_signs] = crate::SIGNS_FAMILIES;
    for (c, of) in [
        ('\u{27a4}', signs),                     // an arrowhead of a list
        ('\u{2726}', signs),                     // a star with four points
        ('\u{2699}', more_signs),                // a gear, which has an emoji form too
        ('\u{22c5}', crate::MATH_SIGNS_FAMILY),  // a dot operator
        ('\u{1d465}', crate::MATH_SIGNS_FAMILY), // an italic x of the math alphabets
        ('\u{0e01}', crate::THAI_FALLBACK_FAMILY),
        ('\u{0915}', crate::DEVANAGARI_FALLBACK_FAMILY),
        ('\u{0964}', crate::DEVANAGARI_FALLBACK_FAMILY),
        ('\u{1f4bb}', crate::EMOJI_FAMILY), // a computer
    ] {
        assert_eq!(family(c).as_deref(), Some(of), "{c:?}");
    }
    for (name, others) in [
        (crate::THAI_FALLBACK_FAMILY, "A1"),
        (crate::DEVANAGARI_FALLBACK_FAMILY, "A1"),
        (crate::MATH_SIGNS_FAMILY, "A1\u{3b1}"),
        (signs, "1\u{2b50}"),
        (more_signs, "A1"),
    ] {
        let face = db.face(name, "Regular");
        assert!(face.named(name) && others.chars().all(|c| !face.stands_in_for(c)), "{name}");
    }
    assert!(db.package_wants().is_empty(), "a lookup asks for no file");

    // A word is one run, with the joiners in it.
    let runs = crate::face_runs("\u{915}\u{94d}\u{200d}\u{937}", crate::FaceRef::of(&latin), false, false);
    assert_eq!(runs.len(), 1, "{runs:?}");

    let Some(files) = files() else { return };
    for (name, file, text, glyphs) in [
        // Three letters that join in one, and a vowel sign that stands before its letter.
        (crate::DEVANAGARI_FALLBACK_FAMILY, "noto-sans-devanagari/NotoSansDevanagari-Variable.ttf", "\u{915}\u{94d}\u{937}", 1),
        (crate::DEVANAGARI_FALLBACK_FAMILY, "noto-sans-devanagari/NotoSansDevanagari-Variable.ttf", "\u{915}\u{93f}", 2),
        (crate::THAI_FALLBACK_FAMILY, "noto-sans-thai/NotoSansThai-Variable.ttf", "\u{e01}\u{e49}", 2),
    ] {
        db.add_package_font(file, files.iter().find(|(name, _)| *name == file).unwrap().1.clone());
        let drawn = shape(&db.face(name, "Regular"), text, &[], |c| c);
        assert!(drawn.len() == glyphs && drawn.iter().all(|glyph| glyph.gid != 0), "{text:?}: {drawn:?}");
    }
}

/// Chinese, Japanese and Korean text takes, before its font came, the room it takes in it: its lines
/// and pages stay when it comes.
#[test]
fn east_asian_text_keeps_its_width_when_its_font_comes() {
    let Some(files) = files() else { return };
    let db = FontDb::from_package();
    for (family, text) in [("Droid Sans Fallback", "中文字体，"), ("BIZ UDMincho", "日本語の文書"), ("NanumGothic", "한국어문서")] {
        let width = || {
            let face = db.face(family, "Regular");
            let ems = shape(&face, text, &[], |c| c).iter().map(|glyph| f64::from(glyph.x_advance)).sum::<f64>() / face.units_per_em();
            (ems * 1000.0).round()
        };
        let before = width();
        let wanted = wants(&db);
        assert_eq!(wanted.len(), 1, "{family}: {wanted:?}");
        let (file, data) = files.iter().find(|(file, _)| *file == wanted[0]).unwrap();
        assert!(db.add_package_font(file, data.clone()) > 0);
        assert_eq!(width(), before, "{family}");
    }
}

/// A file that cannot be read leaves its text to the next font that would do.
#[test]
fn a_file_that_cannot_be_read_is_done_without() {
    let db = FontDb::from_package();
    let latin = db.face("Source Sans 3", "Regular");
    let said = |db: &FontDb, c: char| db.fallback_for(c, latin.id()).map(|face| face.family.clone());
    assert_eq!(said(&db, '中').as_deref(), Some("Droid Sans Fallback"));
    assert_eq!(db.add_package_font("droid-sans-fallback/DroidSansFallbackFull.ttf", Vec::new()), 0);
    assert_eq!(said(&db, '中').as_deref(), Some("BIZ UDMincho"), "the next that has it");
    for japanese in ["biz-udmincho/BIZUDMincho-Regular.ttf", "shippori-mincho/ShipporiMincho-Regular.ttf", "biz-udpgothic/BIZUDPGothic-Regular.ttf"] {
        assert_eq!(db.add_package_font(japanese, Vec::new()), 0);
    }
    assert_eq!(said(&db, '中'), None, "nothing else has it");
    assert_eq!(db.add_package_font("carlito/Carlito-Bold.ttf", b"not a font".to_vec()), 0);
    assert_eq!(db.face("Carlito", "Bold").style, "Regular", "the family's nearest face");
}

fn lend(db: &FontDb, fonts: &[TestFont]) -> usize {
    db.add_lent_fonts(fonts.iter().map(|font| (font.build(), Vec::new())).collect())
}

fn family(name: &str, local_name: Option<&str>) -> (String, Vec<String>) {
    (name.to_owned(), local_name.map(str::to_owned).into_iter().collect())
}

fn asked(db: &FontDb) -> Vec<(String, bool, bool)> {
    db.ask_host().into_iter().map(|face| (face.family, face.bold, face.italic)).collect()
}

/// Of the host's fonts only the face a text is laid out with is asked for: not a family's other
/// styles, not the stand-ins after the first one the host has.
#[test]
fn the_host_is_asked_for_the_one_face_a_text_needs() {
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_system_fallback(false);
    assert_eq!(db.face("SimSun", "Regular").family, "Source Sans 3", "a host that lists nothing");
    db.set_lendable(vec![family("SimSun", Some("宋体")), family("Songti SC", None), family("STSong", None)]);
    assert!(asked(&db).is_empty());

    let song = db.face("宋体", "Bold");
    assert!(song.named("SimSun") && song.covers('中') && !song.covers('😀'));
    assert!(asked(&db).is_empty(), "a lookup asks for nothing");
    shape(&song, "中", &[], |c| c);
    assert_eq!(asked(&db), [("SimSun".to_owned(), true, false)]);

    // The first stand-in the host has draws the text; the one after it is not looked at.
    let stand_in = word::regional_substitute(&db, "方正小标宋简体", '中', false, false);
    assert!(stand_in.is_none(), "nobody waits for a font between the asking and the answer");
    db.offer_host_fonts();
    let stand_in = word::regional_substitute(&db, "方正小标宋简体", '中', false, false).unwrap();
    assert_eq!(stand_in.face.family, "Songti SC");
    word::line_metrics(&stand_in.face);
    assert_eq!(asked(&db), [("SimSun".to_owned(), true, false), ("Songti SC".to_owned(), false, false)], "what was asked for stays in the answer");

    // The host lends one of them. The other it turns out not to have: the next one is asked for.
    assert_eq!(lend(&db, &[TestFont::new("SimSun").named("宋体").style("Bold", 700, false).chars("中")]), 1);
    assert_eq!(db.face("宋体", "Bold").style, "Bold");
    let next = word::regional_substitute(&db, "方正小标宋简体", '中', false, false).unwrap();
    assert_eq!(next.face.family, "STSong");
}

/// A lent face draws the text that names it, not a character another document's font lacks: what a
/// page looks like does not depend on what was open before it.
#[test]
fn a_lent_face_fills_in_for_no_other_font() {
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_system_fallback(false);
    let latin = db.face("Source Sans 3", "Regular");
    let c = '\u{0E81}';
    assert!(db.fallback_for(c, latin.id()).is_none());
    assert_eq!(lend(&db, &[TestFont::new("Opened Before").chars("\u{0E81}")]), 1);
    assert!(db.face("Opened Before", "Regular").is_lent() && db.face("Opened Before", "Regular").covers(c));
    assert!(db.fallback_for(c, latin.id()).is_none(), "the document before it named that font");

    // A font for the script is found by its name, on a host that has one.
    db.set_lendable(vec![family("Lao Sangam MN", None), family("Opened Before", None)]);
    let lao = db.fallback_for(c, latin.id()).unwrap();
    assert_eq!(lao.family, "Lao Sangam MN");
    shape(&lao, "\u{0E81}", &[], |c| c);
    assert_eq!(asked(&db), [("Lao Sangam MN".to_owned(), false, false)]);
    assert_eq!(lend(&db, &[TestFont::new("Lao Sangam MN").chars("\u{0E81}")]), 1);
    assert!(db.fallback_for(c, latin.id()).is_some_and(|face| face.is_lent() && face.family == "Lao Sangam MN"));
    // A picture is no character of a script, whose fonts are known by name: no font of the host draws it.
    assert!(!db.fallback_for('😀', latin.id()).is_some_and(|face| face.is_lent()));
}

/// Which of two faces as near a text's weight draws it does not depend on which was lent first.
#[test]
fn the_order_faces_were_lent_in_does_not_matter() {
    let (light, medium) = (TestFont::new("Heiti SC").style("Light", 300, false), TestFont::new("Heiti SC").style("Medium", 500, false));
    for order in [[light.clone(), medium.clone()], [medium, light]] {
        let db = FontDb::with_font_dirs(Vec::new());
        for font in order {
            assert_eq!(lend(&db, &[font]), 1);
        }
        assert_eq!((db.face("Heiti SC", "Regular").style.as_str(), db.face("Heiti SC", "Bold").style.as_str()), ("Light", "Medium"));
    }
}

/// Pages for a file or a printer are laid out with the fonts that are here.
#[test]
fn output_waits_for_no_font_of_the_host() {
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_lendable(vec![family("SimSun", None)]);
    assert!(db.has_family("SimSun"));
    assert!(!for_output(|| db.has_family("SimSun")));
    assert_eq!(for_output(|| db.face("SimSun", "Regular").family.clone()), "Source Sans 3");
    assert!(db.has_family("SimSun"));
}

#[test]
fn a_font_whose_licence_forbids_embedding_says_so() {
    let db = FontDb::with_font_dirs(Vec::new());
    for (fs_type, embeddable) in [(0, true), (4, true), (8, true), (2, false), (0x0100, false), (0x0200, false)] {
        let name = format!("Licence {fs_type}");
        assert_eq!(lend(&db, &[TestFont::new(&name).fs_type(fs_type)]), 1);
        assert_eq!(db.face(&name, "Regular").embeddable(), embeddable, "fsType {fs_type:#06x}");
    }
}
