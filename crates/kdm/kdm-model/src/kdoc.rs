//! The `.kdoc` file as a KDM state: the file holds the document's **content** (`content.json`, the
//! KDM content encoding: the state and nothing else, no history, rule M16b) and its document id
//! (`meta.json`), its pictures as references to the host's assets. [`read`] opens it as the same
//! document (same docId, same object ids); [`write`] writes a KDM state's content. The container
//! itself is kition-sdk's `kition-container` (`KitModel` M25 to M27, bytes only), for the format
//! [`KDOC`].

use kition_container::{Container, ContainerError, Format, Meta};
use kition_kit::kdm::{ActorId, KDM_VERSION, KdmError, KdmState};
use kition_kit::session::{KitError, KitModel, Result};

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

/// A `.kdoc` file, read: its content (KDM content) and the entries this build does not know.
pub struct KdocFile {
    pub content: Vec<u8>,
    pub extra: Vec<(String, Vec<u8>)>,
}

fn container_error(error: ContainerError) -> KitError {
    KitError::new(error.to_string())
}

/// A snapshot or content loaded as a KDM state of `actor`: `too-new: …`, `not-a-doc: …` or
/// `damaged: …` when it does not load.
pub(crate) fn load(content: &[u8], actor: ActorId) -> Result<KdmState> {
    KdmState::load(DocModel::schema(), content, actor).map_err(|error| match error {
        KdmError::NewerSchema { .. } => KitError::new(format!("too-new: {error}")),
        KdmError::Schema(_) => KitError::new(format!("not-a-doc: {error}")),
        other => KitError::new(format!("damaged: {other}")),
    })
}

/// Reads a `.kdoc` file: refuses (`not-a-doc: …`, `damaged: …`, `too-new: …`) what is not one,
/// and a file whose `meta.json` names another document than its content holds.
pub fn read(bytes: &[u8]) -> Result<KdocFile> {
    let parts = KDOC.read(bytes).map_err(container_error)?;
    let kdm_state = load(&parts.content, ActorId::random())?;
    let doc_id = kdm_state.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(KitError::new(format!("damaged: meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    Ok(KdocFile { content: parts.content, extra: parts.extra })
}

/// The KDM state a `.kdoc` file opens as, for `actor`.
pub fn open(bytes: &[u8], actor: ActorId) -> Result<KdmState> {
    load(&read(bytes)?.content, actor)
}

/// The `.kdoc` file holding `kdm_state`'s content, with `extra` (entries a file it was opened from
/// had and this build does not know) written back. The same state gives the same bytes.
pub fn write(kdm_state: &KdmState, extra: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let meta = Meta { kdm: KDM_VERSION, schema_version: SCHEMA_VERSION, doc_id: kdm_state.doc_id().to_string(), ..Default::default() };
    let content = kdm_state.content_snapshot()?;
    KDOC.write(&Container { meta, content, extra: extra.to_vec() }).map_err(container_error)
}

/// `bytes` (a `.kdoc` file) holding the document `snapshot` holds instead of its own (`file.fork`):
/// its content and `meta.json`'s docId the snapshot's; unknown entries kept.
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    let parts = KDOC.read(bytes).map_err(container_error)?;
    let kdm_state = load(snapshot, ActorId::random())?;
    write(&kdm_state, &parts.extra)
}
