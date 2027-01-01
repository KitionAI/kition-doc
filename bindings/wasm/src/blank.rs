//! New documents: the empty one agents and scripts make (`KitDocument::create`), and the one a
//! person starts, on A4 paper with a font for its Chinese text.

use kition_doc_engine::doc::Document;

use crate::{DocDocument, files, is_kdoc};

/// A4, in points.
const A4: (f32, f32) = (595.3, 841.9);

/// The sizes that ask for no page of their own: none given, and those a host and its tools give a
/// document they make only to ask the kit something (its commands, whether it opens what it saves).
/// Each is smaller than a page can be.
pub(crate) const NO_SIZE: [(u32, u32); 4] = [(0, 0), (64, 64), (64, 40), (64, 36)];

/// The font and the language of the Chinese text of a document a person starts, for the person's
/// `language` (BCP 47). Japanese and Korean text keeps the fonts the layout picks for it.
fn chinese_text(language: &str) -> Option<(&'static str, &'static str)> {
    let language = language.to_ascii_lowercase();
    let mut subtags = language.split(['-', '_']);
    match subtags.next() {
        Some("ja" | "ko") => None,
        Some("zh") if subtags.any(|subtag| matches!(subtag, "hant" | "tw" | "hk" | "mo")) => Some(("新細明體", "zh-TW")),
        _ => Some(("宋体", "zh-CN")),
    }
}

impl DocDocument {
    /// The blank document a person starts (a host's New document, through the page module's
    /// `createBlankDocument`): A4 paper, and Chinese text in the Song font of the person's
    /// `language`. `KitDocument::create` makes the one for agents and scripts.
    pub fn create_blank(name: &str, language: &str) -> Self {
        let mut document = Document::new();
        (document.last_section.page_width, document.last_section.page_height) = A4;
        if let Some((font, language)) = chinese_text(language) {
            document.styles.default_chr.font_ea = Some(font.into());
            document.styles.default_chr.lang_ea = Some(language.into());
        }
        Self::new_document(name, document)
    }

    /// `document` as a new one named `name`: nothing to save yet.
    pub(crate) fn new_document(name: &str, document: Document) -> Self {
        let mut session = files::session(document);
        session.dirty = false;
        if is_kdoc(name) {
            session.path = Some(name.into());
        }
        Self::from_session(session).named(name)
    }
}
