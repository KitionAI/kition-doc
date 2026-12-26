//! A new Word document made from a Word file people start documents from (`KitTemplates 1.0`
//! TF2, TI4, TI5): the part of making it that depends on the format. The SDK forks the file before
//! (a Word package carries no Kition id, so its fork is its bytes) and carries attachments after.
//!
//! - **The format.** A `.dotx` or `.dotm` is written as a `.docx`: the main part's content type and
//!   `[Content_Types].xml` are the document's, as the writer gives them for the flavour. A `.docx`
//!   stays a `.docx`. A macro project (a `.dotm`'s) has no place in a `.docx`, so it is left out and
//!   [`Instance::macros_dropped`] says so; nothing else is dropped.
//! - **Nothing of the past.** The core properties' created and modified times are `now`, and a
//!   revision number starts again at 1. Who saved the file last (`cp:lastModifiedBy`) is the person
//!   who made the new document when one is named (`author`), and nobody otherwise.
//! - **Properties.** `author` is the core properties' creator (`dc:creator`), `title` their title
//!   (`dc:title`).
//! - **Comments.** Without `keep_comments` every comment goes, with its range in every story and
//!   its text, so the people part names no one for them; with it they stay as they are. Tracked
//!   changes are content and stay.
//!
//! A pure function: no file, no clock, no host.

use crate::io::open_file;

/// What the new document is asked to be.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    /// The time of making it, ISO 8601 in UTC (`2026-12-19T09:30:00Z`).
    pub now: &'a str,
    /// The author's name, written as the creator.
    pub author: Option<&'a str>,
    /// The title.
    pub title: Option<&'a str>,
    /// Keep the comments the file holds.
    pub keep_comments: bool,
}

/// The new document and what making it did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instance {
    /// The new document's bytes, in the format asked for.
    pub bytes: Vec<u8>,
    /// The file held a macro project the format written cannot hold, and it was left out.
    pub macros_dropped: bool,
    /// The author's name was written.
    pub author: bool,
    /// The title was written.
    pub title: bool,
    /// How many comments were left out.
    pub comments_dropped: usize,
}

/// The Word package `bytes`, of the format `from` (`docx`, `dotx`, `dotm`), as a new document of
/// the format `to` (`docx`), as [`Ask`] says. An error is bytes that do not read as `from`, or a
/// format that is no Word package.
pub fn word_instance(bytes: &[u8], from: &str, to: &str, ask: Ask<'_>) -> Result<Instance, String> {
    let (Some(_), Some(written)) = (kition_doc_docx::Flavor::from_ext(from), kition_doc_docx::Flavor::from_ext(to)) else {
        return Err(format!("{from} to {to}: only Word packages are made into Word documents here"));
    };
    let opening = open_file(&format!("document.{from}"), bytes, None)?;
    let mut doc = opening.doc;
    let macros_dropped = kition_doc_docx::has_macros(&doc) && !written.macros();
    let comments_dropped = if ask.keep_comments { 0 } else { doc.remove_all_comments() };
    let properties = &mut doc.properties;
    properties.created = ask.now.to_owned();
    properties.modified = ask.now.to_owned();
    if properties.revision > 0 {
        properties.revision = 1;
    }
    properties.last_modified_by = ask.author.unwrap_or_default().to_owned();
    if let Some(author) = ask.author {
        properties.author = author.to_owned();
    }
    if let Some(title) = ask.title {
        properties.title = title.to_owned();
    }
    let bytes = opening.file.new_from(&doc, &format!("document.{to}"))?;
    Ok(Instance { bytes, macros_dropped, author: ask.author.is_some(), title: ask.title.is_some(), comments_dropped })
}

#[cfg(test)]
mod tests {
    use kition_doc_doc::Document;

    use super::*;
    use crate::io::save_bytes;

    const NOW: &str = "2026-12-19T09:30:00Z";

    fn dotx(doc: &Document) -> Vec<u8> {
        save_bytes("start.dotx", doc).unwrap()
    }

    fn main_content_type(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name("[Content_Types].xml").unwrap().read_to_string(&mut text).unwrap();
        let at = text.find("PartName=\"/word/document.xml\"").unwrap();
        let tag = &text[text[..at].rfind('<').unwrap()..];
        let tag = &tag[..tag.find('>').unwrap()];
        tag.split("ContentType=\"").nth(1).unwrap().split('"').next().unwrap().to_owned()
    }

    #[test]
    fn a_dotx_is_written_as_a_docx_with_the_times_now_and_its_revision_started_again() {
        let mut doc = Document::from_text("Dear customer,");
        doc.properties.created = "2020-01-01T00:00:00Z".into();
        doc.properties.modified = "2021-01-01T00:00:00Z".into();
        doc.properties.revision = 7;
        doc.properties.author = "Office".into();
        doc.properties.last_modified_by = "Office".into();
        doc.properties.title = "Letter".into();
        let made = word_instance(&dotx(&doc), "dotx", "docx", Ask { now: NOW, ..Ask::default() }).unwrap();
        assert_eq!(main_content_type(&made.bytes), kition_doc_docx::Flavor::Document.main_content_type());
        assert!(!made.macros_dropped && !made.author && !made.title);
        let back = kition_doc_docx::read(&made.bytes).unwrap();
        let p = &back.properties;
        assert_eq!((p.created.as_str(), p.modified.as_str(), p.revision), (NOW, NOW, 1));
        assert_eq!((p.author.as_str(), p.last_modified_by.as_str(), p.title.as_str()), ("Office", "", "Letter"));
        assert!(back.plain_text(kition_doc_doc::StoryRef::Body).contains("Dear customer,"));
    }

    #[test]
    fn the_author_and_title_asked_for_are_written() {
        let made = word_instance(
            &dotx(&Document::from_text("x")),
            "dotx",
            "docx",
            Ask { now: NOW, author: Some("Ada"), title: Some("Lease"), keep_comments: false },
        )
        .unwrap();
        assert!(made.author && made.title);
        let back = kition_doc_docx::read(&made.bytes).unwrap();
        assert_eq!(
            (back.properties.author.as_str(), back.properties.last_modified_by.as_str(), back.properties.title.as_str()),
            ("Ada", "Ada", "Lease")
        );
    }

    #[test]
    fn a_macro_project_is_left_out_and_said() {
        let mut doc = Document::from_text("Macro host");
        doc.passthrough.insert("word/vbaProject.bin".into(), std::sync::Arc::new(vec![0xD0, 0xCF, 0x11, 0xE0, 1, 2, 3]));
        let dotm = save_bytes("start.dotm", &doc).unwrap();
        assert!(kition_doc_docx::has_macros(&kition_doc_docx::read(&dotm).unwrap()));
        let made = word_instance(&dotm, "dotm", "docx", Ask { now: NOW, ..Ask::default() }).unwrap();
        assert!(made.macros_dropped);
        assert!(!kition_doc_docx::has_macros(&kition_doc_docx::read(&made.bytes).unwrap()));
        let plain = word_instance(&dotx(&Document::from_text("x")), "dotx", "docx", Ask { now: NOW, ..Ask::default() }).unwrap();
        assert!(!plain.macros_dropped, "no macro project, nothing dropped");
    }

    #[test]
    fn comments_go_unless_kept() {
        let mut s = crate::Session::new(Document::from_text("Pay within 30 days."));
        s.run("select.text", &serde_json::json!({"text": "30 days"})).unwrap();
        s.run("comment.add", &serde_json::json!({"body": "Check the term."})).unwrap();
        let bytes = dotx(&s.doc);
        assert_eq!(kition_doc_docx::read(&bytes).unwrap().comments.len(), 1);
        let dropped = word_instance(&bytes, "dotx", "docx", Ask { now: NOW, ..Ask::default() }).unwrap();
        assert_eq!(dropped.comments_dropped, 1);
        let back = kition_doc_docx::read(&dropped.bytes).unwrap();
        assert!(back.comments.is_empty());
        assert!(back.para_paths(kition_doc_doc::StoryRef::Body).iter().all(|p| {
            back.para(kition_doc_doc::StoryRef::Body, p).is_some_and(|p| !p.objects.iter().any(kition_doc_doc::para::InlineObject::is_comment_marker))
        }));
        assert!(back.plain_text(kition_doc_doc::StoryRef::Body).contains("Pay within 30 days."));
        let kept = word_instance(&bytes, "dotx", "docx", Ask { now: NOW, keep_comments: true, ..Ask::default() }).unwrap();
        assert_eq!(kition_doc_docx::read(&kept.bytes).unwrap().comments.len(), 1);
    }
}
