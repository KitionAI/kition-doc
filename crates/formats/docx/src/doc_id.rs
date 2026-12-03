//! The Kition document id a `.docx` carries (D5): a custom XML part of Kition's own,
//! `customXml/item<N>.xml` holding `<kition xmlns="urn:kition:doc:1"><docId>…</docId></kition>`,
//! with its properties part (`itemProps<N>.xml`, a fixed `ds:itemID`), related from the main
//! document by a `customXml` relationship. This is where OOXML keeps a program's own data: it is
//! not shown, and other programs keep it when they save. Opened, the id is the document's
//! (`Document::passthrough` under [`DOC_ID_KEY`], which the replica made for the document takes
//! as its id); saved, the document's replica id is written there.

use std::io::{Cursor, Write};

use crate::DocxError;
use crate::package::{Package, rel_is};
use crate::xml::esc;

/// The namespace of Kition's part.
pub const NAMESPACE: &str = "urn:kition:doc:1";
/// `Document::passthrough` key of the document id a file carried (the bytes of the id). Not a
/// package part, and not content: the replica keeps no copy (it is the replica's own id).
pub const DOC_ID_KEY: &str = "kition-doc:docId";
/// The `customXml` relationship type.
pub(crate) const CUSTOM_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
/// The `customXmlProps` relationship type.
pub(crate) const CUSTOM_XML_PROPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
/// The content type of a custom XML properties part.
pub(crate) const CT_ITEM_PROPS: &str = "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
/// The fixed `ds:itemID` of Kition's part.
const ITEM_ID: &str = "{6B1F2C9E-5D3A-4C47-9E0B-4B697469306E}";
/// Longest id read.
const MAX_ID: usize = 128;

/// The id Kition's part `bytes` holds, when they are Kition's part.
pub(crate) fn read_part(bytes: &[u8]) -> Option<String> {
    let root = crate::xml::parse(bytes).ok()?;
    if root.name != "kdoc:kition" {
        return None;
    }
    let id = root.child("kdoc:docId")?.text();
    let id = id.trim();
    (!id.is_empty() && id.len() <= MAX_ID && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| id.to_string())
}

/// Kition's part holding `id`.
pub(crate) fn item_xml(id: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<kition xmlns="{NAMESPACE}"><docId>{}</docId></kition>"#, "\n", esc(id))
        .into_bytes()
}

/// Kition's part's properties part.
pub(crate) fn props_xml() -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>{}<ds:datastoreItem ds:itemID="{ITEM_ID}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="{NAMESPACE}"/></ds:schemaRefs></ds:datastoreItem>"#,
        "\n"
    )
    .into_bytes()
}

/// The part names of Kition's part in `pkg` (the main document's `customXml` relationship whose
/// target is Kition's part), with the id it holds.
pub(crate) fn find(pkg: &Package, main_rels: &crate::package::Rels) -> Option<(String, String)> {
    main_rels
        .list
        .iter()
        .filter(|r| !r.external && rel_is(&r.kind, CUSTOM_XML))
        .find_map(|r| pkg.get(&r.target).and_then(read_part).map(|id| (r.target.clone(), id)))
}

/// The main document's part name.
fn main_of(pkg: &Package) -> String {
    pkg.rels("")
        .by_type(crate::package::rt::OFFICE_DOC)
        .filter(|r| !r.external)
        .map(|r| r.target.clone())
        .unwrap_or_else(|| "word/document.xml".to_string())
}

/// The Kition document id a `.docx` carries, `None` when it carries none (a file another
/// program made, or not a package).
pub fn doc_id_of(package: &[u8]) -> Option<String> {
    let pkg = Package::open(package).ok()?;
    let main = main_of(&pkg);
    find(&pkg, &pkg.rels(&main)).map(|(_, id)| id)
}

/// `package` (a `.docx` carrying a Kition document id) carrying `id` instead, every other entry as
/// it was. Errs when the package carries no id (a fork of such a file is the file itself).
pub fn with_doc_id(package: &[u8], id: &str) -> Result<Vec<u8>, DocxError> {
    let pkg = Package::open(package)?;
    let main = main_of(&pkg);
    let (part, _) = find(&pkg, &pkg.rels(&main)).ok_or_else(|| DocxError::MissingPart("the Kition document id part".into()))?;
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).map_err(|e| DocxError::Zip(e.to_string()))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let zip_err = |e: zip::result::ZipError| DocxError::Zip(e.to_string());
    for i in 0..zip.len() {
        let raw = zip.by_index_raw(i).map_err(zip_err)?;
        let name = raw.name().to_string();
        if name.trim_start_matches('/').eq_ignore_ascii_case(&part) {
            drop(raw);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            out.start_file(name.as_str(), options).map_err(zip_err)?;
            out.write_all(&item_xml(id)).map_err(|e| DocxError::Zip(e.to_string()))?;
        } else {
            // Every other entry is copied as it is, compressed bytes and all.
            out.raw_copy_file(raw).map_err(zip_err)?;
        }
    }
    Ok(out.finish().map_err(|e| DocxError::Zip(e.to_string()))?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_round_trips_and_refuses_other_parts() {
        assert_eq!(read_part(&item_xml("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b")).as_deref(), Some("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b"));
        assert_eq!(read_part(br#"<b:Sources xmlns:b="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"/>"#), None);
        assert_eq!(read_part(br#"<kition xmlns="urn:other"><docId>x</docId></kition>"#), None, "another namespace");
        assert_eq!(read_part(br#"<kition xmlns="urn:kition:doc:1"><docId>a b</docId></kition>"#), None, "not an id");
        assert!(crate::xml::parse(&props_xml()).is_ok());
    }
}
