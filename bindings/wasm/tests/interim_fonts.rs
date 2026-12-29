//! A document is readable before the kit's fonts came: the page draws its characters with a font of its
//! system (engine contract E9c). A test binary of its own, in one test: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

const CARLITO: &str = "fonts/carlito/Carlito-Regular.ttf";
const DROID: &str = "fonts/droid-sans-fallback/DroidSansFallbackFull.ttf";

fn picture(doc: &DocDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, 816, 500).unwrap()
}

#[test]
fn a_document_shows_its_text_before_its_fonts_came() {
    kition_doc_fonts::fonts_from_package();
    let mut made = DocDocument::create("Text.docx", 0, 0).unwrap();
    for (font, text) in [("Calibri", "Abcde fghi"), ("Droid Sans Fallback", "\u{4e00}\u{4e8c}\u{4e09}")] {
        made.execute("caret.docEnd", json!({})).unwrap();
        made.execute("text.newParagraph", json!({})).unwrap();
        made.execute("format.fontName", json!({ "fontFamily": font })).unwrap();
        made.execute("text.insert", json!({ "text": text })).unwrap();
    }
    let file = made.save(None).unwrap();
    drop(made);

    let doc = DocDocument::open("Text.docx", &file).unwrap();
    let wanted = doc.package_resources();
    assert!(wanted.iter().any(|path| path == CARLITO) && wanted.iter().any(|path| path == DROID), "{wanted:?}");
    let texts = doc.interim_text();
    let has = |path: &str, characters: &str| texts.iter().any(|text| text.path == path && characters.chars().all(|c| text.characters.contains(c)));
    assert!(has(CARLITO, "Abcdefghi") && has(DROID, "\u{4e00}\u{4e8c}\u{4e09}"), "asked for before it is laid out: {texts:?}");
    let (blank, pages) = (picture(&doc), doc.inspect().unwrap()["pages"].clone());

    for text in &texts {
        let boxes: Vec<i32> =
            text.characters.chars().flat_map(|c| [i32::try_from(u32::from(c)).unwrap(), 1024, 1, 4, 0, 0, 0, 1400, 900, 1400, 900, 0]).collect();
        assert!(DocDocument::add_interim_glyphs(&text.path, text.weight, &boxes));
        assert!(!DocDocument::add_interim_glyphs("instruments/piano.opus", 400, &boxes));
    }
    assert!(picture(&doc) != blank, "the text is there");
    assert!(doc.interim_text().is_empty(), "all of it");
    assert_eq!(doc.inspect().unwrap()["pages"], pages);
    assert_eq!(doc.package_resources(), wanted, "its fonts are still wanted");
}
