//! What a file of the document lacks: the pictures it shows and the package parts it keeps whose
//! bytes the engine was not given, or that the host's store did not take (a `.kdoc` only names
//! them). The document's own file is written all the same ([`KitDocument::save`]), so what a person
//! wrote is never held back by a picture; the editor tells the person ([`DocDocument::lacking`])
//! and the one line on the document tells an agent ([`KitDocument::summary`]).

use std::collections::BTreeSet;

use kition_doc_engine::kdm_bridge::{Lacking, pages_named};
use kition_kit::KitDocument;
use serde_json::{Value, json};

use crate::DocDocument;

/// What the document's own file was written without.
#[derive(Default)]
pub(crate) struct LeftOut {
    /// What was named and not here as the file was written.
    pub(crate) lacking: Lacking,
    /// The assets the host's store did not take (their hashes), as the editor said after the write.
    refused: BTreeSet<String>,
    /// The document is a state its host keeps with the bytes of its assets, not a file.
    pub(crate) host_keeps: bool,
}

/// The format of a file named `name`: its extension, a Word document without one.
pub(crate) fn format_of(name: &str) -> String {
    match std::path::Path::new(name).extension().and_then(|extension| extension.to_str()) {
        Some(extension) => extension.to_ascii_lowercase(),
        None => "docx".to_owned(),
    }
}

/// `n` of `one`, in words.
pub(crate) fn counted(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl DocDocument {
    /// The document whose own file is `name`.
    pub(crate) fn named(mut self, name: &str) -> Self {
        self.format = format_of(name);
        self
    }

    /// Whether a file `name` is the document's own, by its format: what it was opened from or is
    /// saved to. Any other is a copy.
    pub(crate) fn is_own_file(&self, name: &str) -> bool {
        format_of(name) == self.format
    }

    /// The document as a copy in the format of `name`, for the editor to write beside its file. A
    /// picture whose bytes are not here refuses it, in the document's own format too; a `.kdoc` only
    /// names its pictures, which the editor sees to.
    pub fn copy_as(&self, name: &str) -> Result<Vec<u8>, String> {
        if !matches!(format_of(name).as_str(), "kdoc" | "txt") {
            self.session().has_its_pictures(kition_doc_engine::io::can_encrypt(name)).map_err(|error| error.to_string())?;
        }
        self.save(Some(name))
    }

    /// What a file of the document lacks: `{"pictures", "pages", "parts", "names"}`, how many of the
    /// pictures it shows, the pages they are on (each by its first), how many of the package parts it
    /// keeps, and what they are called inside, by which the editor knows one it has told of. Of the
    /// document as it is, or with `written` of its own file as it was last written. `refused`: the
    /// references the host's store did not take, which lack in a `.kdoc` as well.
    pub fn lacking(&self, refused: &[String], written: bool) -> Value {
        let refused: BTreeSet<String> =
            refused.iter().filter_map(|reference| kition_kit::kdm::asset::asset_hash_of(reference)).map(str::to_owned).collect();
        let mut lacking = if written { self.left_out.borrow().lacking.clone() } else { self.session.borrow().lacking() };
        let held = self.with_bytes(Some(&refused));
        lacking.pictures.extend(held.pictures);
        lacking.parts.extend(held.parts);
        if written {
            self.left_out.borrow_mut().refused = refused;
        }
        let pages = self.session().pages_with(&lacking.pictures);
        let names: Vec<&String> = lacking.pictures.iter().chain(&lacking.parts).collect();
        json!({ "pictures": lacking.pictures.len(), "pages": pages, "parts": lacking.parts.len(), "names": names })
    }

    /// The pictures the document shows and the parts it keeps whose bytes are here, of the assets
    /// `of` (hashes) alone when given.
    fn with_bytes(&self, of: Option<&BTreeSet<String>>) -> Lacking {
        if of.is_some_and(BTreeSet::is_empty) {
            return Lacking::default();
        }
        let session = self.session.borrow();
        let hashes = self.asset_hashes.borrow();
        let wanted = |bytes: &std::sync::Arc<Vec<u8>>| {
            !bytes.is_empty()
                && of.is_none_or(|of| match hashes.iter().find(|(held, _)| std::sync::Arc::ptr_eq(held, bytes)) {
                    Some((_, hash)) => of.contains(hash),
                    None => of.contains(&kition_kit::session::sha256_hex(bytes)),
                })
        };
        let shown = session.doc.shown_media();
        Lacking {
            pictures: session
                .doc
                .media
                .iter()
                .filter(|(key, bytes)| shown.contains(key.as_str()) && wanted(bytes))
                .map(|(key, _)| key.clone())
                .collect(),
            parts: session.doc.passthrough.iter().filter(|(_, bytes)| wanted(bytes)).map(|(key, _)| key.clone()).collect(),
        }
    }

    /// The end of the one line on the document: the pictures its file lacks, by page. Nothing when it
    /// lacks none.
    pub(crate) fn pictures_left_out(&self) -> String {
        let said = |pictures: &BTreeSet<String>, one: &str, more: &str| {
            if pictures.is_empty() {
                return String::new();
            }
            let on = match pages_named(&self.session().pages_with(pictures)) {
                pages if pages.is_empty() => pages,
                pages => format!(" on {pages}"),
            };
            format!("; {}{on} {}", counted(pictures.len(), "picture"), if pictures.len() == 1 { one } else { more })
        };
        let lacking = self.session.borrow().lacking().pictures;
        if self.format != "kdoc" {
            return said(&lacking, "could not be loaded: a file saved now lacks it", "could not be loaded: a file saved now lacks them");
        }
        let left_out = self.left_out.borrow();
        // Served for agents there is no store to keep a picture in: the file only names it.
        let unstored = if crate::files::served() && !left_out.host_keeps { self.with_bytes(None) } else { self.with_bytes(Some(&left_out.refused)) };
        let lacking = said(&lacking, "is not loaded here: the file still names it", "are not loaded here: the file still names them");
        let unstored = said(&unstored.pictures, "could not be stored: the file only names it", "could not be stored: the file only names them");
        lacking + &unstored
    }
}
