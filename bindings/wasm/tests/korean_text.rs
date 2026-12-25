//! Korean text, and a watermark in Chinese, Japanese or Korean, draws with the kit's own fonts, as
//! the headless kit draws previews and exports (this machine's fonts are never read), and a face the
//! engine is given after it drew is drawn from then on, at every zoom. A test binary of its own:
//! fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

fn document(text: &str) -> DocDocument {
    kition_doc_fonts::no_system_fonts();
    let mut doc = DocDocument::create("Fonts.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": text })).unwrap();
    doc
}

/// Whether the kit's font `family` was found where the repository has it.
fn in_memory(family: &str) -> bool {
    kition_doc_fonts::no_system_fonts();
    kition_doc_fonts::FontDb::global().has_family(family)
}

/// The first page of a document saying `text`, as a PNG.
fn page(text: &str) -> Vec<u8> {
    let answer = document(text).execute("file.export", json!({ "format": "png", "pages": "1", "scale": 1 })).unwrap();
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()
}

#[test]
fn korean_text_draws_with_the_kits_own_fonts() {
    if !in_memory("NanumGothic") {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    }
    // Two syllables that differ: missing glyphs would be the same box twice.
    let (empty, an, nyeong) = (page(" "), page("\u{C548}"), page("\u{B155}"));
    assert_ne!(an, empty, "the syllable leaves ink");
    assert_ne!(an, nyeong, "each syllable is its own glyph");
    let fonts = kition_doc_fonts::FontDb::global();
    let latin = fonts.face("Source Sans 3", "Regular").id();
    assert!("\u{C548}\u{B155}".chars().all(|c| fonts.fallback_for(c, latin).is_some()), "every character has a face");
}

/// A watermark takes the letters its font lacks from the same faces as the text.
#[test]
fn a_watermark_draws_with_the_kits_own_fonts() {
    if !in_memory("NanumGothic") || !in_memory("Droid Sans Fallback") {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    }
    let watermark = |text: &str| {
        let mut doc = document("Body");
        doc.execute("page.watermark", json!({ "text": text })).unwrap();
        doc.render(0.0, 0.0, 0.5, 400, 500).unwrap()
    };
    // Two characters of each script: missing glyphs would be the same box twice.
    for (script, one, other) in [("Chinese", "\u{673a}", "\u{5bc6}"), ("Japanese", "\u{304b}", "\u{306a}"), ("Korean", "\u{c548}", "\u{b155}")] {
        assert!(watermark(one) != watermark(other), "{script}: each character is its own glyph");
    }
}

#[test]
fn a_face_added_after_a_draw_shows_at_every_zoom() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../kition-resources/fonts/caladea/Caladea-Regular.ttf");
    let Ok(bytes) = std::fs::read(&file) else {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    };
    let mut doc = document("Quarterly report");
    doc.execute("edit.selectAll", json!({})).unwrap();
    doc.execute("format.fontName", json!({ "fontFamily": "Caladea" })).unwrap();
    doc.execute("caret.docEnd", json!({})).unwrap();
    // 1 : 1 comes from the pages kept whole, any other zoom from the bands kept (bands.rs).
    let zooms = [1.0, 1.5];
    let draw = |doc: &DocDocument| zooms.map(|zoom| doc.render(0.0, 0.0, zoom, 900, 400).unwrap());
    let before = draw(&doc);
    assert!(before == draw(&doc), "nothing changed");
    assert_eq!(kition_doc_fonts::FontDb::global().add_font(bytes), 1);
    let after = draw(&doc);
    for (index, zoom) in zooms.iter().enumerate() {
        assert!(before[index] != after[index], "the text is in its own font at {zoom}");
    }
}
