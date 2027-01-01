//! The fonts the host lends (engine contract E9b): a document asks for the faces its text is set in
//! and no others, is drawn in them once they are here, and in the kit's own until then. A test
//! binary of its own, in one test: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_fontbook::testing::TestFont;
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontFile, FontUse};
use serde_json::json;

fn entry(family: &str, local_name: Option<&str>) -> FontFamilyEntry {
    FontFamilyEntry { font_family: family.into(), local_names: local_name.map(str::to_owned).into_iter().collect() }
}

fn face(family: &str, weight: u16) -> FontUse {
    FontUse { font_family: family.into(), weight: Some(weight), italic: Some(false) }
}

/// What the document asks its host for that `asked` has not: a host is asked for each once.
fn new_uses(doc: &DocDocument, asked: &mut Vec<FontUse>) -> Vec<FontUse> {
    let new: Vec<FontUse> = doc.font_families().into_iter().filter(|font| !asked.contains(font)).collect();
    asked.extend(new.iter().cloned());
    new
}

fn lend(fonts: &[TestFont]) -> usize {
    DocDocument::add_fonts(fonts.iter().map(|font| FontFile { bytes: font.build(), indices: Vec::new() }).collect())
}

fn write(doc: &mut DocDocument, font: &str, text: &str) {
    doc.execute("caret.docEnd", json!({})).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("format.fontName", json!({ "fontFamily": font })).unwrap();
    doc.execute("text.insert", json!({ "text": text })).unwrap();
}

fn picture(doc: &DocDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, 900, 700).unwrap()
}

#[test]
fn a_document_is_lent_the_faces_its_text_is_set_in() {
    kition_doc_fonts::no_system_fonts();
    let mut asked = Vec::new();
    DocDocument::set_font_families(&[
        entry("PingFang SC", Some("苹方-简")),
        entry("STSong", Some("华文宋体")),
        entry("SimSun", Some("宋体")),
        entry("Songti SC", Some("宋体-简")),
        entry("Songti TC", None),
        entry("Lao Sangam MN", None),
    ]);

    // A Chinese font by its Chinese name: its regular face, and none of the fonts that would stand in
    // for it. The Latin font no one has is asked for by its own name, which the host may know.
    let mut doc = DocDocument::create("Lent.docx", 0, 0).unwrap();
    write(&mut doc, "宋体", "季度报告");
    let uses = new_uses(&doc, &mut asked);
    assert!(uses.contains(&face("SimSun", 400)), "{uses:?}");
    assert!(uses.iter().all(|font| font.weight.is_none() || *font == face("SimSun", 400)), "one face of the host's: {uses:?}");

    // Until the host lent it, and if it never does, the text is in the kit's own fonts.
    let waiting = picture(&doc);
    assert!(waiting == picture(&doc));
    assert_eq!(lend(&[TestFont::new("SimSun").named("宋体").chars("季度报告增长")]), 1);
    assert!(new_uses(&doc, &mut asked).is_empty(), "nothing else is missing");
    let lent = picture(&doc);
    assert!(waiting != lent, "the text is in the font it names");

    // The bold face once a text is bold, and the regular one is not asked for again.
    doc.execute("edit.selectAll", json!({})).unwrap();
    doc.execute("format.bold", json!({ "value": true })).unwrap();
    assert_eq!(new_uses(&doc, &mut asked), [face("SimSun", 700)]);
    assert_eq!(lend(&[TestFont::new("SimSun").named("宋体").style("Bold", 700, false).chars("季度报告增长")]), 1);
    assert!(new_uses(&doc, &mut asked).is_empty());

    // A family nobody has: the first of its stand-ins the host has, and the next one only once that
    // turns out to lack the text.
    let mut doc = DocDocument::create("Stand-in.docx", 0, 0).unwrap();
    write(&mut doc, "方正小标宋简体", "公告");
    let of_the_host = |uses: Vec<FontUse>| uses.into_iter().filter(|font| font.weight.is_some()).collect::<Vec<_>>();
    assert_eq!(of_the_host(new_uses(&doc, &mut asked)), [face("Songti SC", 400)]);
    assert_eq!(lend(&[TestFont::new("Songti SC").chars("公")]), 1);
    let uses = of_the_host(new_uses(&doc, &mut asked));
    assert!(!uses.contains(&face("Songti SC", 400)) && uses.iter().all(|font| font.weight == Some(400)), "{uses:?}");

    // A host that answers nothing: the page is asked once more, and then drawn with what is here.
    let mut doc = DocDocument::create("Silent.docx", 0, 0).unwrap();
    write(&mut doc, "Calibri", "Report \u{0E81}");
    assert_eq!(of_the_host(new_uses(&doc, &mut asked)), [face("Lao Sangam MN", 400)]);
    let drawn = picture(&doc);
    assert!(of_the_host(new_uses(&doc, &mut asked)).is_empty());
    assert!(picture(&doc) == drawn);
    DocDocument::set_font_families(&[]);
}
