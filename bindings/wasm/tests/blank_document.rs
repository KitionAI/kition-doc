//! The document a person starts (`DocDocument::create_blank`) and the one agents and scripts make
//! (`KitDocument::create`).

mod common;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// The paper's width and height, the font and the language of the Chinese text.
fn made(doc: &mut DocDocument) -> ((f32, f32), Option<String>, Option<String>) {
    let document = common::document(doc).unwrap();
    let text = &document.styles.default_chr;
    ((document.last_section.page_width, document.last_section.page_height), text.font_ea.clone(), text.lang_ea.clone())
}

const A4: (f32, f32) = (595.3, 841.9);

#[test]
fn a_persons_new_document_is_a4_with_a_chinese_font() {
    for (language, font, tag) in [
        ("zh-CN", Some("宋体"), Some("zh-CN")),
        ("en-US", Some("宋体"), Some("zh-CN")),
        ("", Some("宋体"), Some("zh-CN")),
        ("zh-TW", Some("新細明體"), Some("zh-TW")),
        ("zh-Hant-HK", Some("新細明體"), Some("zh-TW")),
        ("ja-JP", None, None),
        ("ko", None, None),
    ] {
        for name in ["Untitled.kdoc", "Untitled.docx"] {
            let mut doc = DocDocument::create_blank(name, language);
            assert!(!doc.dirty(), "{name}: nothing to save yet");
            assert_eq!(made(&mut doc), (A4, font.map(str::to_owned), tag.map(str::to_owned)), "{language} {name}");
        }
    }
}

#[test]
fn a_persons_new_document_keeps_its_paper_and_font_in_its_file() {
    for name in ["Untitled.kdoc", "Untitled.docx"] {
        let mut doc = DocDocument::create_blank(name, "zh-CN");
        doc.execute("text.insert", json!({ "text": "你好 hello" })).unwrap();
        let bytes = doc.save(Some(name)).unwrap();
        let mut again = DocDocument::open(name, &bytes).unwrap();
        let (paper, font, language) = made(&mut again);
        assert!((paper.0 - A4.0).abs() < 0.1 && (paper.1 - A4.1).abs() < 0.1, "{name}: {paper:?}");
        assert_eq!((font.as_deref(), language.as_deref()), (Some("宋体"), Some("zh-CN")), "{name}");
    }
}

#[test]
fn the_document_agents_make_stays_letter() {
    let mut doc = DocDocument::create("Untitled.kdoc", 0, 0).unwrap();
    assert_eq!(made(&mut doc), ((612.0, 792.0), None, None));
}
