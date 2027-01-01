//! Kition Doc DOCX reader and writer (ECMA-376 / ISO/IEC 29500 WordprocessingML).
//!
//! [`read`] turns a `.docx` package into a [`kition_doc_doc::Document`]; [`write`] does the
//! reverse. Both are written from the public specification. The reader is lenient (unknown
//! markup is skipped, bad numbers fall back to defaults) and bounded (zip entry sizes, total
//! decompressed size, XML depth and element counts are capped), so hostile input yields an
//! error or a best-effort document, never a panic.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod bands;
mod bound;
mod control;
mod crypt;
mod custom;
mod doc_field;
mod doc_id;
mod font_table;
pub mod glossary;
mod grammar;
mod marks;
mod names;
mod over;
mod package;
mod read;
mod settings;
mod sources;
mod theme_fonts;
mod units;
mod watermark;
mod write;
mod xml;

pub use bound::bound_controls;
pub use crypt::{DEFAULT_SPIN_COUNT, MAX_PASSWORD_CHARS, check_password, decrypt, encrypt, encrypt_with_spin_count, is_encrypted};
pub use names::{Flattened, MAX_FIELD_DEPTH, Names};
pub use over::{Named, reread, write_over};
pub use package::{KeptPart, PEOPLE_PART, kept_part_info};
pub use read::{chart_edited, chart_part, chart_part_items, check_repeated_body, read, stored_chart};
pub use sources::unknown_citation_style;
pub use write::{parts_of_deleted_objects, reconcile_people, write, write_as};
pub use xml::xml_char_ok;

/// A field inside a nested field's code. Only the saved markup holds its
/// instruction. The nested field itself holds its last result in that place.
pub fn field_inside_nested_code(wrappers: &[kition_doc_doc::Wrapper], instr: &str) -> Option<String> {
    let marks::FieldMark::Code(elements) = marks::field_mark(wrappers, instr)? else { return None };
    let mut depth = 0usize;
    let mut code = String::new();
    for e in elements {
        match (e.name.as_str(), e.attr("w:fldCharType")) {
            ("w:fldChar", Some("begin")) => depth += 1,
            ("w:fldChar", Some("separate" | "end")) if depth == 3 => return Some(code.trim().to_owned()),
            ("w:fldChar", Some("end")) => depth = depth.saturating_sub(1),
            ("w:instrText", _) if depth == 3 => code.push_str(&e.text()),
            _ => {}
        }
    }
    None
}

/// The PANOSE classification each font of `doc`'s kept font table declares
/// (`Settings::font_panoses`): the table keeps them, so a stored document is given them back here.
pub fn font_panoses(doc: &kition_doc_doc::Document) -> Option<std::collections::BTreeMap<String, String>> {
    let found = font_table::read_panoses(doc.passthrough.get(package::FONT_TABLE_PART)?);
    (!found.is_empty()).then_some(found)
}

/// What [`DocxError::PasswordRequired`] says.
pub const PASSWORD_REQUIRED: &str = "this document is protected with a password";
/// What [`DocxError::WrongPassword`] says.
pub const WRONG_PASSWORD: &str = "the password is incorrect";

/// Read a package that may be password-protected ([`is_encrypted`]): it is decrypted with
/// `password` first. An encrypted package without a password gives
/// [`DocxError::PasswordRequired`]; a wrong one, [`DocxError::WrongPassword`].
pub fn read_with_password(bytes: &[u8], password: Option<&str>) -> Result<kition_doc_doc::Document, DocxError> {
    read_noting(bytes, password).map(|(doc, _)| doc)
}

/// [`read_with_password`], with the names of the parts of the file that could not be read and are
/// not in the document: those whose bytes are damaged (a picture, a font), and those that are not
/// what they should be. A document whose own text, or what its text names (its headers, notes,
/// comments, lists, styles), cannot be read does not open ([`DocxError::Unreadable`]).
pub fn read_noting(bytes: &[u8], password: Option<&str>) -> Result<(kition_doc_doc::Document, Vec<String>), DocxError> {
    let read = if is_encrypted(bytes) { read_named(&zeroize::Zeroizing::new(decrypt(bytes, password)?)) } else { read_named(bytes) };
    read.map(|(doc, unread, _)| (doc, unread))
}

/// [`read_noting`] for a package that is not encrypted (one that is gives
/// [`DocxError::PasswordRequired`]), with what the file calls the things of the document
/// ([`write_over`]).
pub fn read_named(package: &[u8]) -> Result<(kition_doc_doc::Document, Vec<String>, Names), DocxError> {
    if is_encrypted(package) { Err(DocxError::PasswordRequired) } else { read::read_named(package) }
}

/// Which kind of WordprocessingML package to write. The main part's content type differs per
/// kind, and Word refuses a file whose content type doesn't match its extension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flavor {
    /// `.docx`
    #[default]
    Document,
    /// `.docm`: may carry a VBA project.
    MacroDocument,
    /// `.dotx`
    Template,
    /// `.dotm`: may carry a VBA project.
    MacroTemplate,
}

impl Flavor {
    /// The flavour a file extension (without the dot, any case) names.
    pub fn from_ext(ext: &str) -> Option<Flavor> {
        match ext.to_ascii_lowercase().as_str() {
            "docx" => Some(Flavor::Document),
            "docm" => Some(Flavor::MacroDocument),
            "dotx" => Some(Flavor::Template),
            "dotm" => Some(Flavor::MacroTemplate),
            _ => None,
        }
    }

    /// Content type of the main document part.
    pub fn main_content_type(self) -> &'static str {
        match self {
            Flavor::Document => "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
            Flavor::MacroDocument => "application/vnd.ms-word.document.macroEnabled.main+xml",
            Flavor::Template => "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
            Flavor::MacroTemplate => "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
        }
    }

    /// The flavour whose main document part is of this content type.
    fn of_content_type(content_type: &str) -> Option<Flavor> {
        let all = [Flavor::Document, Flavor::MacroDocument, Flavor::Template, Flavor::MacroTemplate];
        all.into_iter().find(|flavor| flavor.main_content_type().eq_ignore_ascii_case(content_type))
    }

    /// Can this package hold macros?
    pub fn macros(self) -> bool {
        matches!(self, Flavor::MacroDocument | Flavor::MacroTemplate)
    }
}

/// Does `doc` carry a macro project (the VBA project of a `.docm` or `.dotm` it was read from)?
/// Only a flavour that [`Flavor::macros`] writes it; any other leaves it out.
pub fn has_macros(doc: &kition_doc_doc::Document) -> bool {
    doc.passthrough.get(package::VBA_PROJECT_PART).is_some_and(|bytes| !bytes.is_empty())
}

/// Whether the Word package `package` is signed: a signature is of the file as it was, so no save of a
/// changed document has it.
pub fn is_signed(package: &[u8]) -> bool {
    package::Package::open(package).is_ok_and(|package| package.rels("").list.iter().any(|rel| rel.kind.contains("digital-signature")))
}

/// How many of the pictures `doc` shows have no data in it, and are no links to a picture elsewhere: a file
/// written of it has their frames, empty.
pub fn empty_pictures(doc: &kition_doc_doc::Document) -> usize {
    let empty = |key: &str| doc.media.get(key).is_none_or(|bytes| bytes.is_empty());
    let mut of: std::collections::BTreeSet<&str> = doc.shown_media().into_iter().filter(|key| empty(key)).collect();
    if of.is_empty() {
        return 0;
    }
    for story in doc.shown_stories() {
        for paragraph in doc.para_paths(story).iter().filter_map(|path| doc.para(story, path)) {
            for (at, object) in paragraph.object_offsets().into_iter().zip(&paragraph.objects) {
                object.pictures(&mut |key| {
                    if of.contains(key) && marks::picture_link(&paragraph.props_of_char(at).sdt, key).is_some() {
                        of.remove(key);
                    }
                });
            }
        }
    }
    of.len()
}

/// The first character of `doc` that no Word document can hold (a control character, which XML has not),
/// with some of the text it is in: in its paragraphs, and in all else that is written of it.
pub fn unwritable(doc: &kition_doc_doc::Document) -> Option<(char, String)> {
    type Found = Option<(char, String)>;
    /// In a paragraph (and in what a field shows there) a page's and a column's break are written as what
    /// they are.
    fn in_text(text: &str, breaks: bool) -> Found {
        let is_break = |c: char| breaks && matches!(c, kition_doc_doc::para::PAGE_BREAK | kition_doc_doc::para::COLUMN_BREAK);
        let at = text.chars().position(|c| !xml::xml_char_ok(c) && !is_break(c))?;
        let near = text.chars().skip(at.saturating_sub(20)).take(40).filter(|c| xml::xml_char_ok(*c) && *c != kition_doc_doc::para::OBJ);
        Some((text.chars().nth(at)?, near.collect::<String>()))
    }
    fn walk(value: &serde_json::Value) -> Found {
        match value {
            serde_json::Value::String(text) => in_text(text, false),
            serde_json::Value::Array(all) => all.iter().find_map(walk),
            serde_json::Value::Object(all) => all.iter().find_map(|(name, value)| match value {
                serde_json::Value::String(text) if name == "result" && all.contains_key("code") => in_text(text, true),
                value => in_text(name, false).or_else(|| walk(value)),
            }),
            _ => None,
        }
    }
    let inside = |value: serde_json::Result<serde_json::Value>| walk(&value.ok()?);
    let paragraph = |p: &kition_doc_doc::Paragraph| {
        in_text(&p.text, true).or_else(|| inside(serde_json::to_value((&p.objects, &p.runs, &p.props, &p.mark, &p.section, &p.wrap))))
    };
    fn blocks(all: &kition_doc_doc::Blocks, paragraph: &dyn Fn(&kition_doc_doc::Paragraph) -> Found) -> Found {
        all.iter().find_map(|block| match &**block {
            kition_doc_doc::Block::Para(p) => paragraph(p),
            kition_doc_doc::Block::Table(t) => {
                let own = serde_json::to_value((&t.props, &t.wrap)).ok();
                own.and_then(|own| walk(&own)).or_else(|| {
                    t.rows.iter().find_map(|row| {
                        let own = serde_json::to_value((&row.props, &row.wrap)).ok();
                        let cell = |cell: &kition_doc_doc::Cell| {
                            let own = serde_json::to_value(&cell.props).ok();
                            own.and_then(|own| walk(&own)).or_else(|| blocks(&cell.blocks, paragraph))
                        };
                        own.and_then(|own| walk(&own)).or_else(|| row.cells.iter().find_map(cell))
                    })
                })
            }
        })
    }
    let stories = std::iter::once(&doc.body).chain(doc.parts.values().map(|part| &part.blocks));
    stories.into_iter().find_map(|story| blocks(story, &paragraph)).or_else(|| {
        let comments = doc.comments.values().find_map(|comment| inside(serde_json::to_value(comment)));
        comments
            .or_else(|| inside(serde_json::to_value((&doc.properties, &doc.custom_props_kept, &doc.sources))))
            .or_else(|| inside(serde_json::to_value((&doc.styles, &doc.numbering, &doc.settings, &doc.last_section, &doc.theme))))
    })
}

/// Errors from reading or writing a DOCX package.
#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum DocxError {
    /// The bytes are not a readable zip archive.
    #[error("not a valid zip package: {0}")]
    Zip(String),
    /// A required part is absent.
    #[error("missing part: {0}")]
    MissingPart(String),
    /// A part is not well-formed XML.
    #[error("malformed XML: {0}")]
    Xml(String),
    /// A part that holds what the document shows cannot be read: saving the document would lose it.
    #[error("the document's part {part} cannot be read, and saving the document would lose it: {why}")]
    Unreadable { part: String, why: String },
    /// The input exceeds a safety limit (size, nesting, element count).
    #[error("limit exceeded: {0}")]
    Limit(String),
    /// An XML character that escaping would discard.
    #[error(
        "The text \"{near}\" has a control character (U+{code:04X}) this format cannot hold, so no file was written. Delete it or keep the document as a .kdoc."
    )]
    Unwritable { code: u32, near: String },
    /// The package would be larger than one that is read again, so it is not written.
    #[error("no file was written: {what} would be larger than the {limit} MB that can be opened again. Divide the document, or make it smaller")]
    TooLarge { what: String, limit: u64 },
    /// The package is readable but isn't a WordprocessingML document.
    #[error("not a Word document: {0}")]
    NotWord(String),
    /// The package is encrypted and no password was given.
    #[error("{}", PASSWORD_REQUIRED)]
    PasswordRequired,
    /// The password doesn't open the package.
    #[error("{}", WRONG_PASSWORD)]
    WrongPassword,
    /// The package is encrypted in a way Kition Doc can't read, or its encryption data is damaged
    /// (or encrypting failed).
    #[error("encrypted document: {0}")]
    Encryption(String),
}

/// The people a people part (`word/people.xml`, `w15:people`) lists, by author name, each with
/// whether it names an account (a `w15:providerId` other than `None`). Empty when the bytes are no
/// people part.
pub fn people_accounts(bytes: &[u8]) -> std::collections::HashMap<String, bool> {
    let Ok(root) = xml::parse(bytes) else { return Default::default() };
    if root.name != "w15:people" {
        return Default::default();
    }
    root.children("w15:person")
        .filter_map(|p| {
            let author = p.attr("w15:author")?.to_owned();
            let provider = p.child("w15:presenceInfo").and_then(|i| i.attr("w15:providerId")).unwrap_or("None");
            Some((author, provider != "None"))
        })
        .collect()
}
