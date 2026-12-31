//! Signs are drawn in the text's colour, and Thai and Hindi with their letters, with the kit's own fonts, as the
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
fn signs_thai_and_hindi_draw_with_the_kits_own_fonts() {
    kition_doc_fonts::no_system_fonts();
    let fonts = kition_doc_fonts::FontDb::global();
    if !fonts.has_family(kition_doc_fonts::MATH_SIGNS_FAMILY) || !fonts.has_family(kition_doc_fonts::THAI_FALLBACK_FAMILY) {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    }
    let plain = coloured(&page("Done"));
    // A heart, a gear, an arrowhead and a computer in the text's colour, then the heart asked for as an emoji.
    for sign in ["\u{2764}", "\u{2699}", "\u{27a4}", "\u{1f5b3}"] {
        assert!(coloured(&page(sign)) <= plain, "{sign:?} is drawn in the text's colour");
    }
    assert!(coloured(&page("\u{2764}\u{fe0f}")) > plain + 20, "an emoji keeps its colours");
    // Two signs or letters that differ: missing glyphs would be the same box twice.
    for (one, other) in [("\u{2699}", "\u{27a4}"), ("\u{22c5}", "\u{2295}"), ("\u{e01}", "\u{e02}"), ("\u{915}", "\u{916}")] {
        assert!(page(one) != page(other), "{one:?} and {other:?} are each a glyph of their own");
    }
    assert!(page("\u{915}\u{94d}\u{937}") != page("\u{915}\u{94d}\u{200c}\u{937}"), "the letters of a syllable are joined");
}
