//! `template.instantiate` (`KitTemplates 1.0`, the kits' engine row of section 12) on the Doc kit,
//! as a host calls it: kition-headless's conformance check (`template_ready`) with sample files.
//! A `.dotx` and a `.dotm` become a `.docx` (the main part's content type the document's; a
//! `.dotm`'s macro project left out and reported as `macros_dropped`); a `.docx` stays one and,
//! like every Word package, carries no Kition id; a `.kdoc` embeds its KDM state, so a new document
//! made from one is a fork under a new internal id with no history. In each the comments are left
//! out by default and kept on request, the created and modified times are the time of making it
//! and the revision number starts again (TI4). A file of another format and a package of another
//! kit's document are refused, and an existing target is never replaced (TI6). The engine's own
//! `fork_file` and `instantiate_format`, the editor's steps, are checked on the same samples
//! (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod given_fonts;

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use kition_doc::DocFiles;
use kition_doc_kit::DocDocument;
use kition_headless::template_ready::{self, Page, Template, TemplateProbe};
use kition_kit::KitDocument;
use serde_json::json;

const MANIFEST: &str = include_str!("../../../kit.json");

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().to_owned(), data)
        })
        .collect()
}

fn rezip(entries: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let first = entries.iter().filter(|(name, _)| *name == "[Content_Types].xml");
    for (name, data) in first.chain(entries.iter().filter(|(name, _)| *name != "[Content_Types].xml")) {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn text(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8_lossy(entries.get(name).map(Vec::as_slice).unwrap_or_default()).into_owned()
}

/// The number in `<tag>…</tag>` of `xml`, if it has one.
fn number_in(xml: &str, tag: &str) -> Option<usize> {
    let start = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    xml[start..].split('<').next()?.trim().parse().ok()
}

/// What a Doc file holds of comments and past: the comments of a Word package's comments part or
/// of a `.kdoc`'s KDM state, and how far its revision number is past the first.
struct Probe;

impl TemplateProbe for Probe {
    fn comments(&self, file: &[u8], format: &str) -> Result<usize, String> {
        if format == "kdoc" {
            return template_ready::kdm_comments(&DocFiles, file);
        }
        Ok(text(&unzip(file), "word/comments.xml").matches("<w:comment ").count())
    }

    fn history(&self, file: &[u8], format: &str) -> Result<usize, String> {
        let revision = if format == "kdoc" {
            let state = kition_doc_kit::kdm_model::kdoc::open(file, kition_kit::kdm::ActorId::random()).map_err(|error| error.to_string())?;
            let properties = state.get(&kition_kit::kdm::ObjectId::from_string("document"), "properties").map_err(|error| error.to_string())?;
            properties["revision"].as_u64().unwrap_or(0) as usize
        } else {
            number_in(&text(&unzip(file), "docProps/core.xml"), "cp:revision").unwrap_or(0)
        };
        Ok(revision.saturating_sub(1))
    }
}

/// A letter in `name`'s format, its greeting carrying a comment when `comment` is set.
fn letter(name: &str, comment: bool) -> Vec<u8> {
    let mut doc = DocDocument::create(name, 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Dear customer, please sign below." })).unwrap();
    if comment {
        doc.execute("select.text", json!({ "text": "sign below" })).unwrap();
        doc.execute("comment.add", json!({ "body": "Name the place to sign." })).unwrap();
    }
    doc.save(Some(name)).unwrap()
}

/// A `.dotx` with a comment, saved seven times by someone else: revision 7, a creator and a last
/// saver of its own.
fn dotx() -> Vec<u8> {
    let mut entries = unzip(&letter("Letter.dotx", true));
    let core = text(&entries, "docProps/core.xml");
    let core = match (core.find("<cp:revision>"), core.find("</cp:revision>")) {
        (Some(start), Some(end)) => format!("{}{}", &core[..start], &core[end + "</cp:revision>".len()..]),
        _ => core,
    };
    let saver = if core.contains("<cp:lastModifiedBy>") { "" } else { "<cp:lastModifiedBy>Office</cp:lastModifiedBy>" };
    let core = core.replace("</cp:coreProperties>", &format!("<cp:revision>7</cp:revision>{saver}</cp:coreProperties>"));
    entries.insert("docProps/core.xml".into(), core.into_bytes());
    rezip(&entries)
}

/// A `.dotm` the way one is laid out: the macro-enabled template's main part and
/// `word/vbaProject.bin` related from the document.
fn dotm() -> Vec<u8> {
    const DOTX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";
    const DOTM: &str = "application/vnd.ms-word.template.macroEnabledTemplate.main+xml";
    let mut entries = unzip(&letter("Macros.dotx", false));
    let types = text(&entries, "[Content_Types].xml");
    assert!(types.contains(DOTX), "{types}");
    let types = types
        .replace(DOTX, DOTM)
        .replace("</Types>", r#"<Override PartName="/word/vbaProject.bin" ContentType="application/vnd.ms-office.vbaProject"/></Types>"#);
    entries.insert("[Content_Types].xml".into(), types.into_bytes());
    let rels = text(&entries, "word/_rels/document.xml.rels").replace(
        "</Relationships>",
        r#"<Relationship Id="rIdVba" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/></Relationships>"#,
    );
    entries.insert("word/_rels/document.xml.rels".into(), rels.into_bytes());
    let mut vba = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    vba.extend((0..512u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8));
    entries.insert("word/vbaProject.bin".into(), vba);
    rezip(&entries)
}

#[test]
fn documents_instantiate_as_templates_by_the_rules() {
    given_fonts::give();
    let templates = [
        Template::new("letter.dotx", dotx()).comments(1).history(6),
        Template::new("macros.dotm", dotm()).lossy(&["macros_dropped"]),
        Template::new("contract.docx", letter("contract.docx", true)).comments(1),
        Template::new("plain.docx", letter("plain.docx", false)),
        Template::new("brief.kdoc", letter("brief.kdoc", true)).comments(1),
        Template::new("note.kdoc", letter("note.kdoc", false)),
    ];
    let kit = || kition_doc::backend(&kition_doc::kit().unwrap());
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &Probe, Page::of::<DocDocument>(), kit) {
        panic!("template.instantiate breaks the rules:\n{}", failures.join("\n"));
    }
}

/// What the engine writes beside the conversion (TI4, TI5): the times are the time asked for, the
/// revision starts again, the author and title asked for are written and said, and who saved the
/// template last is not kept.
#[test]
fn a_new_document_has_the_time_and_properties_it_is_given() {
    use kition_kit::template::{InstantiateFormatParams, TemplateProperties};
    given_fonts::give();
    let params = InstantiateFormatParams {
        instantiates_as: Some("docx".into()),
        now: "2026-12-19T09:30:00Z".into(),
        properties: TemplateProperties { author: Some("Ada Park".into()), title: Some("Lease 42".into()) },
        ..InstantiateFormatParams::default()
    };
    let made = DocDocument::instantiate_format(&dotx(), "dotx", &params).unwrap();
    assert_eq!(made.format, "docx");
    assert!(made.lossy.is_empty(), "{:?}", made.lossy);
    assert_eq!(made.properties, params.properties);
    let entries = unzip(&made.bytes);
    let core = text(&entries, "docProps/core.xml");
    for written in ["2026-12-19T09:30:00Z</dcterms:created>", "2026-12-19T09:30:00Z</dcterms:modified>", "<cp:revision>1</cp:revision>"] {
        assert!(core.contains(written), "{written} in {core}");
    }
    for written in ["<dc:creator>Ada Park</dc:creator>", "<dc:title>Lease 42</dc:title>", "<cp:lastModifiedBy>Ada Park</cp:lastModifiedBy>"] {
        assert!(core.contains(written), "{written} in {core}");
    }
    assert!(text(&entries, "[Content_Types].xml").contains("wordprocessingml.document.main+xml"));
    assert!(!entries.contains_key("word/comments.xml") || text(&entries, "word/comments.xml").matches("<w:comment ").count() == 0);

    let kdoc = InstantiateFormatParams { instantiates_as: None, ..params.clone() };
    let made = DocDocument::instantiate_format(&letter("brief.kdoc", true), "kdoc", &kdoc).unwrap();
    assert_eq!((made.format.as_str(), &made.properties), ("kdoc", &params.properties));
    let state = kition_doc_kit::kdm_model::kdoc::open(&made.bytes, kition_kit::kdm::ActorId::random()).unwrap();
    let properties = state.get(&kition_kit::kdm::ObjectId::from_string("document"), "properties").unwrap();
    assert_eq!(
        (&properties["created"], &properties["modified"], &properties["author"], &properties["title"]),
        (&json!("2026-12-19T09:30:00Z"), &json!("2026-12-19T09:30:00Z"), &json!("Ada Park"), &json!("Lease 42"))
    );

    let refused = DocDocument::instantiate_format(b"<p>x</p>", "html", &params).unwrap_err();
    assert!(matches!(refused, kition_kit::template::TemplateError::Unsupported(_)), "{refused:?}");
}
