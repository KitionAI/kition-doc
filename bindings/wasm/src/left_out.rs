//! What a file of the document lacks: the pictures it shows and the package parts it keeps whose
//! bytes the engine was not given, or that the host's store did not take (the editor's `.kdoc` only
//! names them, unless it carries them itself: [`DocDocument::kdoc_file`]). The document's own file is
//! written all the same ([`KitDocument::save`]), so what a person wrote is never held back by a
//! picture; the editor tells the person ([`DocDocument::lacking`]) and the one line on the document
//! tells an agent ([`KitDocument::summary`]).
//!
//! And what could not be read of a damaged file as it was opened ([`DocDocument::unread_parts`]):
//! the document does not have it, so neither will a file saved from it. The person and the agent are told as it opens.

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
    /// The document was opened from a state (an agent's draft, a shared document), not from a file.
    pub(crate) from_state: bool,
}

/// How many parts of a damaged file the one line on the document names, and how much of a name.
const PARTS_NAMED: usize = 5;
const PART_NAME_CHARS: usize = 80;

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
    /// names its pictures, which the editor sees to. What is known of the document's own file stays as it
    /// is, a save of it that nobody answered with the rest.
    pub fn copy_as(&self, name: &str) -> Result<Vec<u8>, String> {
        if self.encrypted() {
            kition_doc_engine::io::keeps_password(name)?;
        }
        if !matches!(format_of(name).as_str(), "kdoc" | "txt") {
            self.session().has_its_pictures(kition_doc_engine::io::can_encrypt(name)).map_err(|error| error.to_string())?;
        }
        if let Some(file) = self.unchanged_file(name) {
            return Ok(file);
        }
        if crate::is_kdoc(name) {
            return self.kdoc_file();
        }
        self.session().copy_to_keep(name, crate::files::served())
    }

    /// The document as a `.kdoc`, with the bytes whoever opens it next would not find otherwise (the
    /// rule: `docs/architecture.md`, "Which bytes a `.kdoc` carries"). Served for agents and servers
    /// there is no store to hand them to, so the file carries all that are here; the editor hands them
    /// to the host's store, and its file goes on carrying those it was opened with. However the document
    /// came to be open makes no difference.
    pub(crate) fn kdoc_file(&self) -> Result<Vec<u8>, String> {
        let carries = |hash: &str| crate::files::served() || self.kdoc_assets.contains(hash);
        self.session().kdoc_bytes(&self.kdoc_extra, &carries).map_err(|error| error.to_string())
    }

    /// What a file of the document lacks: `{"pictures", "pages", "parts", "names"}`, how many of the
    /// pictures it shows, the pages they are on (each by its first), how many of the package parts it
    /// keeps, and what they are called inside, by which the editor knows one it has told of. Of the
    /// document as it is, or with `written` of its own file as it was last written. `refused`: the
    /// references the host's store did not take, which lack in a `.kdoc` as well.
    pub fn lacking(&self, refused: &[String], written: bool) -> Value {
        let refused: BTreeSet<String> =
            refused.iter().filter_map(|reference| kition_kit::kdm::asset::asset_hash_of(reference)).map(str::to_owned).collect();
        // One the file carries itself is in it, whatever the store did.
        let refused: BTreeSet<String> = refused.difference(&self.kdoc_assets).cloned().collect();
        let mut lacking = if written { self.left_out.borrow().lacking.clone() } else { self.session.borrow().lacking() };
        let held = self.with_bytes(&refused);
        lacking.pictures.extend(held.pictures);
        lacking.parts.extend(held.parts);
        if written {
            self.left_out.borrow_mut().refused = refused;
        }
        self.told(&lacking)
    }

    /// The same, of the assets `references` alone: what the host's store has not got, while others are
    /// still on their way.
    pub fn lacking_of(&self, references: &[String]) -> Value {
        let hashes = references.iter().filter_map(|reference| kition_kit::kdm::asset::asset_hash_of(reference)).map(str::to_owned).collect();
        let lacking = self.session.borrow().lacking_of(&hashes);
        self.told(&lacking)
    }

    fn told(&self, lacking: &Lacking) -> Value {
        let pages = self.session().pages_with(&lacking.pictures);
        let names: Vec<&String> = lacking.pictures.iter().chain(&lacking.parts).collect();
        json!({ "pictures": lacking.pictures.len(), "pages": pages, "parts": lacking.parts.len(), "names": names })
    }

    /// Refuses to save a Quick Part in a `.kdoc` served for agents, without the editor, but not in a
    /// state the document was opened from.
    pub(crate) fn refuse_unstored_part(&self, command: &str, params: &Value) -> Result<(), String> {
        let saves = matches!(command, "quickPart.insert" | "autoText.insert") && params.get("save").is_some_and(Value::is_string);
        if !saves || self.format != "kdoc" || !crate::files::served() || self.left_out.borrow().from_state {
            return Ok(());
        }
        Err(format!(
            "{command}: a .kdoc only names the parts saved with it, and nothing here stores them: the part would be gone once the file is \
             closed. Save it in a Word document (.docx), which holds its parts itself"
        ))
    }

    /// The pictures the document shows and the parts it keeps whose bytes are here, of the assets
    /// `of` (hashes) alone.
    fn with_bytes(&self, of: &BTreeSet<String>) -> Lacking {
        if of.is_empty() {
            return Lacking::default();
        }
        let session = self.session.borrow();
        let hashes = self.asset_hashes.borrow();
        let wanted = |bytes: &std::sync::Arc<Vec<u8>>| {
            !bytes.is_empty()
                && match hashes.iter().find(|(held, _)| std::sync::Arc::ptr_eq(held, bytes)) {
                    Some((_, hash)) => of.contains(hash),
                    None => of.contains(&kition_kit::session::sha256_hex(bytes)),
                }
        };
        let (shown, deleted) = (session.doc.shown_media(), session.parts_of_deleted_objects());
        Lacking {
            pictures: session
                .doc
                .media
                .iter()
                .filter(|(key, bytes)| shown.contains(key.as_str()) && wanted(bytes))
                .map(|(key, _)| key.clone())
                .collect(),
            parts: session
                .doc
                .passthrough
                .iter()
                .filter(|(key, bytes)| !deleted.contains(*key) && wanted(bytes))
                .map(|(key, _)| key.clone())
                .collect(),
        }
    }

    /// The parts of the file the document was opened from that could not be read and are not in it,
    /// by name (a damaged file).
    pub fn unread_parts(&self) -> Vec<String> {
        self.session.borrow().unread_parts.clone()
    }

    /// In the one line on the document: what could not be read of the file it was opened from.
    /// Nothing when all of it was.
    pub(crate) fn parts_not_read(&self) -> String {
        let session = self.session.borrow();
        let unread = &session.unread_parts;
        if unread.is_empty() {
            return String::new();
        }
        // The names are the file's own words: a few of them, on one line.
        let name = |part: &String| part.chars().filter(|c| !c.is_control()).take(PART_NAME_CHARS).collect::<String>();
        let mut names: Vec<String> = unread.iter().take(PARTS_NAMED).map(name).collect();
        if unread.len() > PARTS_NAMED {
            names.push(format!("{} more", unread.len() - PARTS_NAMED));
        }
        let (parts, are) = if unread.len() == 1 { ("a part", "is") } else { ("parts", "are") };
        format!("; the file it was opened from was damaged: {parts} of it could not be read and {are} not in the document ({})", names.join(", "))
    }

    /// What was found nested too deep to be kept apart in the file the document was opened from:
    /// `{"fields", "tables"}`, how many of each.
    pub fn flattened(&self) -> Value {
        let of = self.session.borrow().flattened;
        json!({ "fields": of.fields, "tables": of.tables })
    }

    /// In the one line on the document: what was found nested too deep to be kept apart in its file, with
    /// the limit. Nothing when nothing was. (The line on a document with an empty body is `empty` alone.)
    pub(crate) fn nested_too_deep(&self) -> String {
        use kition_doc_engine::io::MAX_FIELD_DEPTH;
        let of = self.session.borrow().flattened;
        let said = |n: usize, one: &str, how: String| match n {
            0 => String::new(),
            n => format!("; {} of the file it was opened from {} {how}", counted(n, one), if n == 1 { "is" } else { "are" }),
        };
        // Controls around tables take some of the levels, so fewer tables may be kept.
        let tables = format!("nested too deep: at most {} levels of tables are kept", kition_doc_doc::MAX_TABLE_DEPTH);
        said(of.fields, "field", format!("deeper than the {MAX_FIELD_DEPTH} levels kept")) + &said(of.tables, "table", tables)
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
        let unstored = self.with_bytes(&self.left_out.borrow().refused);
        let lacking = said(&lacking, "is not loaded here: the file still names it", "are not loaded here: the file still names them");
        let unstored = said(&unstored.pictures, "could not be stored: the file only names it", "could not be stored: the file only names them");
        lacking + &unstored
    }
}
