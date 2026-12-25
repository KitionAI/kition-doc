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
    "Calibri",
    "No Such Font",
];
const STYLES: &[&str] = &["Regular", "Bold", "Italic", "Bold Italic", "Semibold", "Light"];
/// Latin, Greek, Cyrillic, Hebrew, Chinese, Japanese, Korean, a sign, an arrow, Thai, a picture.
const CHARACTERS: &str = "Aé…αЖשﬁ中文の한안→■☑ก😀";

/// The files of the kit: Kition Doc's own fonts, and those of the kition-fonts checkout next to the
/// repository. `None` (and a note) without one.
fn files() -> Option<Vec<(&'static str, Vec<u8>)>> {
    let found = crate::repository::fonts();
    if found.len() < PACKAGE.len() {
        eprintln!("skipped: no kition-fonts checkout next to the repository");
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
    // Kition Doc's own fonts are in the repository; the others are in its kition-fonts checkout.
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    for font in own::ALL {
        let data = std::fs::read(assets.join(font.file)).unwrap();
        assert!(describe(font.file, &data).is_some_and(|description| description == **font), "{}", font.file);
    }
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
    assert!(PACKAGE.iter().all(|font| font.file != own::SOURCE_SANS3_REGULAR.file), "the font compiled in");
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

fn family(name: &str, local_name: Option<&str>) -> (String, Option<String>) {
    (name.to_owned(), local_name.map(str::to_owned))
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
    assert_eq!(stand_in.face.family, "STSong");
    word::line_metrics(&stand_in.face);
    assert_eq!(asked(&db), [("STSong".to_owned(), false, false), ("SimSun".to_owned(), true, false)], "what was asked for stays in the answer");

    // The host lends one of them. The other it turns out not to have: the next one is asked for.
    assert_eq!(lend(&db, &[TestFont::new("SimSun").named("宋体").style("Bold", 700, false).chars("中")]), 1);
    assert_eq!(db.face("宋体", "Bold").style, "Bold");
    let next = word::regional_substitute(&db, "方正小标宋简体", '中', false, false).unwrap();
    assert_eq!(next.face.family, "Songti SC");
}

/// A lent face draws the text that names it, not a character another document's font lacks: what a
/// page looks like does not depend on what was open before it.
#[test]
fn a_lent_face_fills_in_for_no_other_font() {
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_system_fallback(false);
    let latin = db.face("Source Sans 3", "Regular");
    let c = '\u{0E01}';
    assert!(db.fallback_for(c, latin.id()).is_none());
    assert_eq!(lend(&db, &[TestFont::new("Opened Before").chars("ก")]), 1);
    assert!(db.face("Opened Before", "Regular").is_lent() && db.face("Opened Before", "Regular").covers(c));
    assert!(db.fallback_for(c, latin.id()).is_none(), "the document before it named that font");

    // A font for the script is found by its name, on a host that has one.
    db.set_lendable(vec![family("Thonburi", None), family("Opened Before", None)]);
    let thai = db.fallback_for(c, latin.id()).unwrap();
    assert_eq!(thai.family, "Thonburi");
    shape(&thai, "ก", &[], |c| c);
    assert_eq!(asked(&db), [("Thonburi".to_owned(), false, false)]);
    assert_eq!(lend(&db, &[TestFont::new("Thonburi").chars("ก")]), 1);
    assert!(db.fallback_for(c, latin.id()).is_some_and(|face| face.is_lent() && face.family == "Thonburi"));
    // A picture is no character of a script, whose fonts are known by name.
    assert!(db.fallback_for('😀', latin.id()).is_none());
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
