//! Emoji are drawn in their colours, and Arabic with its letters joined, with the kit's own fonts, as the
//! editor and the headless kit draw them (this machine's fonts are never read). A test binary of its own:
//! fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// The first page of a document saying `text`, as pixels.
fn page(text: &str) -> Vec<u8> {
    let mut doc = DocDocument::create("Fonts.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": text })).unwrap();
    doc.render(0.0, 0.0, 1.0, 800, 400).unwrap()
}

/// The pixels that are neither paper nor ink nor a mix of the two.
fn coloured(pixels: &[u8]) -> usize {
    pixels.as_chunks::<4>().0.iter().filter(|[r, g, b, _]| r.max(g).max(b) - r.min(g).min(b) > 80).count()
}

#[test]
fn emoji_and_arabic_draw_with_the_kits_own_fonts() {
    kition_doc_fonts::no_system_fonts();
    let fonts = kition_doc_fonts::FontDb::global();
    if !fonts.has_family(kition_doc_fonts::EMOJI_FAMILY) || !fonts.has_family(kition_doc_fonts::ARABIC_FALLBACK_FAMILY) {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    }
    let plain = coloured(&page("Done"));
    for emoji in ["\u{2705}", "\u{1f680}", "\u{2764}\u{fe0f}"] {
        assert!(coloured(&page(emoji)) > plain + 20, "{emoji:?} is drawn in its colours");
    }
    assert!(page("\u{1f680}") != page("\u{1f600}"), "each emoji is its own picture");
    // Two letters that differ: missing glyphs would be the same box twice.
    assert!(page("\u{633}") != page("\u{645}"), "each letter is its own glyph");
    assert!(page("\u{628}\u{628}") != page("\u{628}\u{200c}\u{628}"), "the letters of a word are joined");
}
