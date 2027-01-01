//! Bridges Kition Doc's [`Document`] ([`kition_doc_doc`]) to a `kit.doc` KDM state.
//!
//! [`DocModel`] implements [`KitModel`]: the engine's materialised view of a KDM state, the same
//! [`Document`] the rest of the engine already knows. Blocks (paragraphs and tables, at every
//! depth), table rows and cells, parts (headers, footers, notes, comment texts, text boxes),
//! comments, revisions and media become KDM objects with their own identity, so concurrent edits
//! of different paragraphs, rows or comments merge; [`write_document`] and [`write_changes`] are
//! the engine command bridge's entry points: writing a whole document in one creating
//! transaction, or only what a command changed.
//!
//! What lives where (`model/schema.json`, schema version 1):
//! - a paragraph's text is a KDM `text` field with marks, so
//!   concurrent typing in one paragraph merges by character: one mark per run property, unknown
//!   ones in one `extra` mark, each U+FFFC anchor marked with the `Inline` object holding its
//!   inline object (`text`); the paragraph's properties, mark and section are its `para` register.
//!   A split keeps the first half's object and its text field: the moved text is deleted there
//!   and inserted into the new paragraph, in one transaction, and a split anchor at the split
//!   point names the new paragraph, so text typed concurrently at the paragraph's end shows at
//!   the end of the second half (`pieces`). A merge (Backspace at a paragraph's start) keeps the
//!   second paragraph's object, text and place in the list and puts a merge anchor naming the
//!   first at the start of its field: the reader shows its text at the end of the first, so text
//!   typed into it concurrently is kept. A paragraph whose `para` register was never written
//!   (a script's) reads with the default properties;
//! - a table's properties, a row's and a cell's properties are registers; the table's columns
//!   (`cols`, one `Col` object with its `width` per grid column), rows, cells and each story's
//!   blocks are lists, so two people resizing two columns at once both keep theirs;
//! - the document's settings, properties, sources, custom properties and last section are `json`
//!   registers; each style is an entry of the `styles` map, keyed by its style id
//!   (`{order, style}`), and the document defaults are the `styleDefaults` register, so styles
//!   made or changed concurrently are all kept; each list (a `Num` with its abstract list) is an
//!   entry of the `lists` map, keyed by the list's UUID, so lists made concurrently are all kept
//!   (the rest of the numbering is the `numbering` register); pictures and the package parts
//!   kept verbatim (`passthrough`) are references to the host's assets (asset references,
//!   `kition_kdm::asset`, rule M30), their bytes kept by hash in the session only ([`BlobSink`]/[`BlobSource`]); what
//!   serde skips (OLE objects and charts kept from a file) is added to the paragraph's JSON, so
//!   nothing is lost on a round trip.
//!
//! - comments are beside the content (Kition platform rule M23, `comments`): a `CommentThread`
//!   per thread, a `Comment` per comment, the thread's `anchor` naming the paragraph and range it
//!   comments on; paragraphs hold no comment anchor and comment texts are no parts, so a change
//!   that only comments touches only those two types.
//!
//! **Identity.** The engine's blocks have no ids: [`write_changes`] infers which object each
//! block is (see `write`), and [`Ids`] keeps the objects of the view.
//!
//! **Ids.** Part, comment, list and abstract list ids, revision indexes and media keys are
//! local: the reader mints them (keeping, through [`Known`], the ones a session's view already gave
//! an object). Every one stored as data is written as the object id it names (a UUID for a list or
//! an abstract list, which have no object) and translated back on read (`refs`).
//!
//! **Repair.** [`KitModel::validate`] clears what a merge left dangling (`validate`); what
//! only a read can see in a text field (an anchor whose note is gone, a mark naming a
//! deleted revision) [`DocSession`] writes back in a `system` transaction after each import,
//! undo or redo and when it opens a KDM state (`repair`).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod blob_gc;
mod caret;
mod charts;
mod comments;
mod compare;
#[doc(hidden)]
pub mod counters;
mod frames;
mod ids;
pub mod kdoc;
mod pieces;
mod read;
mod refs;
mod repair;
mod reuse;
mod session;
mod text;
mod validate;
mod write;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kition_doc_doc::Document;
use kition_kit::kdm::{ActorId, DocId, KdmError, KdmState, ObjectId, Origin, Schema, Tx};
use kition_kit::session::{BlobSink, BlobSource, Damage, KitError, KitModel};

pub use caret::Positions;
pub use compare::{Pairs, normalize, pairs};
pub use ids::{BlockIds, CellIds, Ids, Known, PartIds, RowIds, TableIds};
pub use read::{Missing, read_document, read_document_known};
pub use session::DocSession;
pub use text::ParaText;
pub use write::{mime_of as media_mime, write_changes, write_document};

/// Re-exported so downstream crates (the engine command bridge) share this crate's exact pin.
pub use kition_kit;

type Result<T> = kition_kit::session::Result<T>;
pub(crate) type KdmResult<T> = std::result::Result<T, KdmError>;

const SCHEMA: &str = include_str!("../model/schema.json");

/// `model/schema.json`'s schema version. There is no migration from the shapes earlier builds
/// wrote: their KDM states are rebuilt from their files.
pub const SCHEMA_VERSION: u32 = 1;

/// The `Document` object's id: one per KDM state, minted by [`write_document`] with
/// [`Tx::create_with_id`], so every reader finds it without an index.
pub(crate) fn root_id() -> ObjectId {
    ObjectId::from_string("document")
}

fn kit_err(error: impl std::fmt::Display) -> KitError {
    KitError::new(error.to_string())
}

pub(crate) fn kdm_err(error: impl std::fmt::Display) -> KdmError {
    KdmError::Engine(error.to_string())
}

/// Blob bytes the view already holds, by hash, so a reload does not copy them again.
pub(crate) type MediaCache = HashMap<String, Arc<Vec<u8>>>;

/// The bytes a document holds (its pictures and the package parts it keeps), by hash: what a
/// file brings of the assets its KDM state names.
pub fn document_blobs(document: &Document) -> kition_kit::session::MemoryBlobs {
    let mut out = kition_kit::session::MemoryBlobs::default();
    for bytes in document.media.values().chain(document.passthrough.values()) {
        if bytes.is_empty() {
            continue;
        }
        out.0.entry(kition_kit::session::sha256_hex(bytes)).or_insert_with(|| Arc::from(bytes.as_slice()));
    }
    out
}

/// The assets (by hash) a file of `document`, which `kdm_state` holds under `ids`, needs: the
/// pictures it shows ([`Document::shown_media`]) and the package parts it keeps, but for those of
/// deleted objects ([`kition_doc_docx::parts_of_deleted_objects`]). What was deleted or replaced stays
/// in the KDM state, where undo finds it, but whoever is given the file is not given that.
pub fn assets_in_use(kdm_state: &KdmState, document: &Document, ids: &Ids) -> Result<BTreeSet<String>> {
    let hash =
        |reference: Option<&serde_json::Value>| reference.and_then(|r| r.as_str()).and_then(kition_kit::kdm::asset::asset_hash_of).map(str::to_owned);
    let mut out = BTreeSet::new();
    for object in document.shown_media().into_iter().filter_map(|key| ids.media.get(key)) {
        out.extend(hash(Some(&kdm_state.get(object, "asset")?)));
    }
    if let serde_json::Value::Object(parts) = kdm_state.get(&root_id(), "passthrough")? {
        let deleted = kition_doc_docx::parts_of_deleted_objects(document);
        out.extend(parts.iter().filter(|(key, _)| !deleted.contains(*key)).filter_map(|(_, part)| hash(part.get("asset"))));
    }
    Ok(out)
}

fn ext_of(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains('.') { lower.rsplit('.').next().unwrap_or("").to_owned() } else { String::new() }
}

/// A file's document, as [`KitModel::import`] reads it: a Word package (`.docx`, `.docm`,
/// `.dotx`, `.dotm`, or any zip by content but an OpenDocument one), a Word 97-2003 `.doc`, the
/// engine's JSON, plain text, or any other format the engine opens (Markdown, HTML, RTF, ODT,
/// LaTeX), by `name`'s extension. List ids are made unique (a KDM state names each list once).
pub fn decode(name: &str, bytes: &[u8]) -> Result<Document> {
    decode_noting(name, bytes).map(|decoded| decoded.doc)
}

/// What a file reads as ([`decode_noting`]).
#[derive(Clone, Debug, Default)]
pub struct Decoded {
    pub doc: Document,
    /// The names of the parts of a Word package that could not be read and are not in the document
    /// ([`kition_doc_docx::read_noting`]).
    pub unread: Vec<String>,
    /// What a Word package calls the things of the document.
    pub names: Option<kition_doc_docx::Names>,
}

/// [`decode`], with what it says of the file.
pub fn decode_noting(name: &str, bytes: &[u8]) -> Result<Decoded> {
    let ext = ext_of(name);
    let (mut unread, mut names) = (Vec::new(), None);
    // Kition Doc's own file: the document its content holds (a picture it does not carry reads as
    // empty until the editor hands its bytes over).
    if ext == "kdoc" || kdoc::is_kdoc(bytes) {
        let file = kdoc::read(bytes)?;
        return read_document(&file.kdm_state(ActorId::random())?, &file.assets)
            .map(|(doc, _)| Decoded { doc, ..Decoded::default() })
            .map_err(kit_err);
    }
    let package = matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm") || (bytes.starts_with(b"PK\x03\x04") && ext != "odt");
    let mut doc = if package || kition_doc_docx::is_encrypted(bytes) {
        // One that needs a password is refused.
        let (doc, not_read, theirs) = kition_doc_docx::read_named(bytes).map_err(kit_err)?;
        (unread, names) = (not_read, Some(theirs));
        doc
    } else {
        match ext.as_str() {
            "doc" | "dot" => kition_doc_docbin::read(bytes).map_err(kit_err)?,
            "json" => serde_json::from_slice::<Document>(bytes).map_err(kit_err)?,
            "txt" | "text" | "" => Document::from_text(&String::from_utf8_lossy(bytes)),
            other => match kition_doc_formats::import(other, bytes) {
                Some(result) => result.map_err(kit_err)?,
                None => return Err(kit_err(format!("{name}: unsupported format `.{other}`"))),
            },
        }
    };
    doc.ensure_nonempty();
    dedupe_nums(&mut doc);
    Ok(Decoded { doc, unread, names })
}

/// Whether the file [`decode`] reads from `name` and `bytes` has a place for comments: Kition
/// Doc's own file, a Word package or `.doc`, and the engine's JSON. The others (HTML, Markdown,
/// plain text, RTF, ODT and LaTeX as the engine reads them) hold none, so the stored comments are
/// the document's whatever such a file says (data model 7.3, [`DocSession::record_content`]).
pub fn holds_comments(name: &str, bytes: &[u8]) -> bool {
    let ext = ext_of(name);
    ext == "kdoc"
        || kdoc::is_kdoc(bytes)
        || matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "doc" | "dot" | "json")
        || (bytes.starts_with(b"PK\x03\x04") && ext != "odt")
        || kition_doc_docx::is_encrypted(bytes)
}

/// Gives a list whose id another list already has (or 0, which means "no list") a fresh id. A
/// paragraph naming that id meant the first list, and still does.
fn dedupe_nums(doc: &mut Document) {
    let mut next = doc.numbering.nums.iter().map(|n| n.id).max().unwrap_or(0);
    let mut seen = HashSet::new();
    for num in &mut doc.numbering.nums {
        if num.id == 0 || !seen.insert(num.id) {
            next = next.saturating_add(1);
            num.id = next;
            seen.insert(next);
        }
    }
}

/// The document as file bytes in `name`'s format: a Word package for `.docx`, `.docm`, `.dotx`
/// and `.dotm` (and any name the engine has no other format for), else the engine's other formats.
pub fn encode(name: &str, doc: &Document) -> Result<Vec<u8>> {
    let ext = ext_of(name);
    if ext == "kdoc" {
        return Err(kit_err(format!("{name}: a .kdoc file is written from the document's KDM state (kdoc::write)")));
    }
    if let Some(flavor) = kition_doc_docx::Flavor::from_ext(&ext) {
        return kition_doc_docx::write_as(doc, flavor).map_err(kit_err);
    }
    match ext.as_str() {
        "json" => serde_json::to_vec_pretty(doc).map_err(kit_err),
        "txt" | "text" => Ok(doc.plain_text(kition_doc_doc::StoryRef::Body).replace('\n', "\r\n").into_bytes()),
        other => match kition_doc_formats::export(other, doc) {
            Some(result) => result.map_err(kit_err),
            None => kition_doc_docx::write_as(doc, kition_doc_docx::Flavor::Document).map_err(kit_err),
        },
    }
}

/// The engine's view of a `kit.doc` KDM state: the same [`Document`] the rest of the engine knows,
/// plus the objects [`write_changes`] needs to find each piece again.
pub struct DocModel {
    pub document: Document,
    ids: Ids,
    known: Known,
    media: MediaCache,
    missing: Missing,
}

impl DocModel {
    /// A view built by the caller itself: `document` as written by [`write_document`] or
    /// [`write_changes`], with the ids they filled.
    pub fn from_parts(document: Document, ids: Ids) -> Self {
        let mut known = Known::default();
        known.remember(&document, &ids);
        let missing = Missing::of(&document);
        Self { document, ids, known, media: MediaCache::new(), missing }
    }

    /// Replaces the view after the caller wrote `document` to the KDM state itself (a diff bridge's
    /// [`write_changes`]), with the ids that write left.
    pub fn adopt(&mut self, document: Document, ids: Ids) {
        self.known.remember(&document, &ids);
        self.missing = Missing::of(&document);
        self.document = document;
        self.ids = ids;
    }

    /// The objects of the view, current as of the last `load`/`apply`/`adopt`. A diff bridge
    /// clones them into its own working copy for a [`write_changes`] transaction, then hands them
    /// back through [`DocModel::adopt`].
    pub fn ids(&self) -> &Ids {
        &self.ids
    }

    /// The local ids the view ever gave objects, for [`read_document_known`].
    pub fn known(&self) -> &Known {
        &self.known
    }

    /// The hashes of the blobs the view holds as empty bytes because they had not arrived yet: once
    /// they do, the view is read again ([`DocSession::add_blobs`]).
    pub fn missing_blobs(&self) -> &BTreeSet<String> {
        &self.missing.blobs
    }

    /// The same, with the pictures and package parts they are.
    pub fn missing(&self) -> &Missing {
        &self.missing
    }

    fn reload(&mut self, kdm_state: &KdmState, blobs: &dyn BlobSource) -> Result<()> {
        let (mut document, ids, media) = read::read_with(kdm_state, blobs, &self.known, &self.media).map_err(kit_err)?;
        reuse::reuse(&self.document, &self.ids, &mut document, &ids);
        self.adopt(document, ids);
        self.media = media;
        Ok(())
    }
}

impl std::fmt::Debug for DocModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocModel").field("blocks", &self.document.body.len()).field("parts", &self.document.parts.len()).finish_non_exhaustive()
    }
}

impl KitModel for DocModel {
    fn schema() -> Arc<Schema> {
        #[allow(clippy::expect_used)]
        Arc::new(Schema::parse(SCHEMA).expect("model/schema.json is a fixed, tested file"))
    }

    fn load(kdm_state: &KdmState, blobs: &dyn BlobSource) -> Result<Self> {
        let (document, ids, media) = read::read_with(kdm_state, blobs, &Known::default(), &MediaCache::new()).map_err(kit_err)?;
        let mut model = Self::from_parts(document, ids);
        model.media = media;
        Ok(model)
    }

    /// Reloads the whole view (keeping every surviving object's local id, the blob bytes it
    /// already holds, and the old `Arc` of every block that reads back unchanged, so its
    /// paragraphs keep their `rev` and the engine's layout cache stays warm).
    /// A change of a few text paragraphs only (an undo or redo of typing, another writer's
    /// typing) reads just those paragraphs again ([`read::patch_paragraphs`]).
    fn apply(&mut self, kdm_state: &KdmState, changed: &BTreeSet<ObjectId>, blobs: &dyn BlobSource) -> Result<Damage> {
        let (mut document, mut ids) = (std::mem::take(&mut self.document), std::mem::take(&mut self.ids));
        let patched = read::patch_paragraphs(kdm_state, changed, &mut document, &mut ids);
        (self.document, self.ids) = (document, ids);
        if patched.map_err(kit_err)? {
            crate::counters::patch();
            return Ok(Damage::Full);
        }
        crate::counters::reload();
        self.reload(kdm_state, blobs)?;
        Ok(Damage::Full)
    }

    /// The state repair (`validate`), then the text repair (`repair`) on what it leaves, in
    /// the same transaction: a merge's or a restore's own change and undo step. The text repair
    /// checks every paragraph when the state repair wrote (it may delete a note reference) or
    /// when `changed` is empty (a restore names no objects).
    fn validate(tx: &mut Tx<'_>, changed: &BTreeSet<ObjectId>) -> Result<bool> {
        let wrote = validate::validate(tx, changed).map_err(kit_err)?;
        let scope = (!wrote && !changed.is_empty()).then_some(changed);
        let repaired = repair::repair(tx, scope).map_err(kit_err)?;
        Ok(wrote || repaired)
    }

    fn import(name: &str, bytes: &[u8], blobs: &mut dyn BlobSink, actor: ActorId) -> Result<KdmState> {
        // A `.kdoc` is the document's content: the same document, same ids.
        if ext_of(name) == "kdoc" || kdoc::is_kdoc(bytes) {
            let file = kdoc::read(bytes)?;
            for bytes in file.assets.0.values() {
                blobs.put(bytes, "application/octet-stream");
            }
            return file.kdm_state(actor);
        }
        let document = decode(name, bytes)?;
        let mut ids = Ids::default();
        let (kdm_state, ()) = KdmState::create_with(Self::schema(), DocId::new(), actor, &Origin::system("import"), |tx| {
            write_document(tx, &document, &mut ids, blobs)?;
            Ok(())
        })
        .map_err(kit_err)?;
        Ok(kdm_state)
    }

    /// The file in `name`'s format. A Word package carries no Kition identity (document-data A1):
    /// the KDM state's document id stays the state's own.
    fn export(&self, kdm_state: &KdmState, name: &str, _blobs: &dyn BlobSource) -> Result<Vec<u8>> {
        if ext_of(name) == "kdoc" {
            return kdoc::write(kdm_state, &[]);
        }
        encode(name, &self.document)
    }
}
