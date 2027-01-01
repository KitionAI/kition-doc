//! The `.kdoc` file as a KDM state: the file holds the document's **content** (`content.json`, the
//! KDM content encoding: the state and nothing else, no history, rule M16b) and its document id
//! (`meta.json`), its pictures as references to the host's assets. [`read`] opens it as the same
//! document (same docId, same object ids); [`write`] writes a KDM state's content. The container
//! itself is kition-sdk's `kition-container` (`KitModel` M25 to M27, bytes only), for the format
//! [`KDOC`].
//!
//! Where nobody else keeps the bytes the file carries them itself ([`write_carrying`]), as entries
//! `assets/<sha256>` beside the content. An entry counts only while its bytes hash to its name: any
//! other is dropped, and what the content names by it is missing.

use kition_container::{ASSETS, ContainerError, Format, Meta, Parts};
use kition_kit::kdm::asset::is_asset_hash;
use kition_kit::kdm::list::sync_set;
use kition_kit::kdm::{ActorId, KDM_VERSION, KdmError, KdmState, ObjectId};
use kition_kit::session::{KitError, KitModel, MemoryBlobs, Result, sha256_hex};

use crate::{DocModel, SCHEMA_VERSION};

/// The `.kdoc` format: everything that tells it from another kit's Kition document file.
pub const KDOC: Format = Format {
    media_type: "application/vnd.kition.doc+zip",
    name: "kition.doc",
    kit: "kit.doc",
    product: "Kition Doc",
    not_ours: "not-a-doc",
    too_new: "too-new",
};

/// Whether `bytes` start like a `.kdoc` file (a ZIP whose first entry is its stored `mimetype`).
pub fn is_kdoc(bytes: &[u8]) -> bool {
    KDOC.is_container(bytes)
}

/// A `.kdoc` file, read: its content (KDM content), the assets it carries itself, by hash, and the
/// entries this build does not know.
pub struct KdocFile {
    pub content: Vec<u8>,
    pub assets: MemoryBlobs,
    pub extra: Vec<(String, Vec<u8>)>,
}

impl KdocFile {
    /// The KDM state the file opens as, for `actor`.
    pub fn kdm_state(&self, actor: ActorId) -> Result<KdmState> {
        load_content(&self.content, actor)
    }
}

/// The assets among a file's other entries, and the entries this build does not know.
fn apart(entries: Vec<(String, Vec<u8>)>) -> (MemoryBlobs, Vec<(String, Vec<u8>)>) {
    let (mut assets, mut extra) = (MemoryBlobs::default(), Vec::new());
    for (name, bytes) in entries {
        match name.strip_prefix(ASSETS).filter(|hash| is_asset_hash(hash)) {
            Some(hash) if sha256_hex(&bytes) == hash => {
                assets.0.insert(hash.to_owned(), bytes.into());
            }
            Some(_) => {}
            None => extra.push((name, bytes)),
        }
    }
    (assets, extra)
}

fn container_error(error: ContainerError) -> KitError {
    KitError::new(error.to_string())
}

/// Why a file's content or a host's snapshot does not load: `too-new: …`, `not-a-doc: …` or
/// `damaged: …`.
fn refused(error: KdmError) -> KitError {
    match error {
        KdmError::NewerSchema { .. } => KitError::new(format!("too-new: {error}")),
        KdmError::Schema(_) => KitError::new(format!("not-a-doc: {error}")),
        other => KitError::new(format!("damaged: {other}")),
    }
}

/// A file's content loaded as a KDM state of `actor`. A file holds content, never a host's
/// snapshot (data model 7.4, C10): one with a `version` is `damaged`.
fn load_content(content: &[u8], actor: ActorId) -> Result<KdmState> {
    KdmState::load_content(DocModel::schema(), content, actor).map_err(refused)
}

/// Reads a `.kdoc` file: refuses (`not-a-doc: …`, `damaged: …`, `too-new: …`) what is not one,
/// and a file whose `meta.json` names another document than its content holds.
pub fn read(bytes: &[u8]) -> Result<KdocFile> {
    let parts = KDOC.read(bytes).map_err(container_error)?;
    let kdm_state = load_content(&parts.content, ActorId::random())?;
    let doc_id = kdm_state.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(KitError::new(format!("damaged: meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    let (assets, extra) = apart(parts.extra);
    Ok(KdocFile { content: parts.content, assets, extra })
}

/// The KDM state a `.kdoc` file opens as, for `actor`.
pub fn open(bytes: &[u8], actor: ActorId) -> Result<KdmState> {
    read(bytes)?.kdm_state(actor)
}

/// The `.kdoc` file holding `kdm_state`'s content, with `extra` (entries a file it was opened from
/// had and this build does not know) written back. The same state gives the same bytes.
pub fn write(kdm_state: &KdmState, extra: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    write_carrying(kdm_state, extra, &MemoryBlobs::default())
}

/// [`write`] with `assets` in the file, each under its hash: those the content names, which is the
/// caller's to see to.
pub fn write_carrying(kdm_state: &KdmState, extra: &[(String, Vec<u8>)], assets: &MemoryBlobs) -> Result<Vec<u8>> {
    let meta = Meta { kdm: KDM_VERSION, schema_version: SCHEMA_VERSION, doc_id: kdm_state.doc_id().to_string(), ..Default::default() };
    let content = kdm_state.content_snapshot()?;
    let mut carried: Vec<(String, &[u8])> = assets.0.iter().map(|(hash, bytes)| (format!("{ASSETS}{hash}"), &bytes[..])).collect();
    carried.sort();
    let entries: Vec<(&str, &[u8])> = carried
        .iter()
        .map(|(name, bytes)| (name.as_str(), *bytes))
        .chain(extra.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())))
        .collect();
    let written = KDOC.write_parts(Parts { meta: &meta, content: &content, extra: &entries }, None).map_err(container_error)?;
    Ok(written.into_bytes())
}

/// `bytes` (a `.kdoc` file) holding the document `snapshot` holds instead of its own (`file.fork`):
/// its content and `meta.json`'s docId the snapshot's; its other entries kept, and of the assets it
/// carries those the document uses still (one without the comments has no use for their pictures).
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    let parts = KDOC.read(bytes).map_err(container_error)?;
    let kdm_state = KdmState::load(DocModel::schema(), snapshot, ActorId::random()).map_err(refused)?;
    let (mut assets, extra) = apart(parts.extra);
    if !assets.0.is_empty() {
        let (document, ids) = crate::read_document(&kdm_state, &assets).map_err(crate::kit_err)?;
        let used = crate::assets_in_use(&kdm_state, &document, &ids)?;
        assets.0.retain(|hash, _| used.contains(hash));
    }
    write_carrying(&kdm_state, &extra, &assets)
}

/// What [`with_new_properties`] wrote of the properties it was given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WrittenProperties {
    pub author: bool,
    pub title: bool,
}

/// `bytes` (a `.kdoc` file) as a new document made from it (`KitTemplates 1.0` TI4, TI5): its
/// document properties' created and modified times `now`, a revision number started again at 1,
/// who saved it last the person named by `author` (nobody without one), and `author` and `title`
/// written as its author and title. A picture the document no longer shows and the parts of an object
/// it no longer has, kept for undo, are none of the new document's, which has nothing to undo: they are
/// not named, and nobody looks for their bytes.
/// Everything else, the document id included, stays as it is; a file is the same bytes for the same
/// arguments.
pub fn with_new_properties(bytes: &[u8], now: &str, author: Option<&str>, title: Option<&str>) -> Result<(Vec<u8>, WrittenProperties)> {
    let file = read(bytes)?;
    let mut kdm_state = file.kdm_state(ActorId::random())?;
    let root = crate::root_id();
    let mut properties = match kdm_state.get(&root, "properties")? {
        serde_json::Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    properties.insert("created".into(), now.into());
    properties.insert("modified".into(), now.into());
    if properties.get("revision").and_then(serde_json::Value::as_u64).is_some_and(|revision| revision > 0) {
        properties.insert("revision".into(), 1.into());
    }
    match author {
        Some(author) => {
            properties.insert("author".into(), author.into());
            properties.insert("lastModifiedBy".into(), author.into());
        }
        None => {
            properties.remove("lastModifiedBy");
        }
    }
    if let Some(title) = title {
        properties.insert("title".into(), title.into());
    }
    let (document, ids) = crate::read_document(&kdm_state, &file.assets).map_err(crate::kit_err)?;
    let shown = document.shown_media();
    let (left, gone): (Vec<_>, Vec<_>) = ids.media.iter().partition(|(key, _)| shown.contains(key.as_str()));
    let left: Vec<ObjectId> = left.into_iter().map(|(_, object)| object.clone()).collect();
    let deleted = kition_doc_docx::parts_of_deleted_objects(&document);
    let parts = match kdm_state.get(&root, "passthrough")? {
        serde_json::Value::Object(mut parts) if parts.keys().any(|key| deleted.contains(key)) => {
            parts.retain(|key, _| !deleted.contains(key));
            Some(serde_json::Value::Object(parts))
        }
        _ => None,
    };
    kdm_state.transact(&kition_kit::kdm::Origin::system("template.instantiate"), |tx| {
        for (_, object) in &gone {
            tx.delete(object)?;
        }
        if !gone.is_empty() {
            sync_set(tx, &root, "media", &left)?;
        }
        if let Some(parts) = parts {
            tx.set(&root, "passthrough", parts)?;
        }
        tx.set(&root, "properties", serde_json::Value::Object(properties))
    })?;
    let used = crate::assets_in_use(&kdm_state, &document, &ids)?;
    let mut assets = file.assets;
    assets.0.retain(|hash, _| used.contains(hash));
    let bytes = write_carrying(&kdm_state, &file.extra, &assets)?;
    Ok((bytes, WrittenProperties { author: author.is_some(), title: title.is_some() }))
}
