//! `kition-doc`: the Doc kit for Kition's agent. The same document the in-page editor runs
//! (`kition-doc-kit`), served headless over the Kit Protocol by `kition-headless`, as the kit's
//! `kit.json` declares it, with the object model (`model.describe`, `model.batch`) and the KDM state
//! methods (`model.open`, `model.import`, `model.export`, `model.save`) over the document's change
//! exchange, and the identity a file carries (`file.identity`, `file.fork`): only a `.kdoc` embeds
//! its document; a `.docx` carries no Kition identity ([`DocFiles`]).
//!
//! The executable's `main` serves [`backend`]; tests drive the same backend in-process.
//!
//! Its documents reach files only through the host (KHP A29, A45, section 10.6): every document
//! it makes is hosted (`kition_doc_kit::files::serve_hosted`), so its engine reads a file a
//! command names only through the host, by its path in the workspace, reaches nothing else by
//! path, starts no program, and the process reads no font folder of the machine. Its fonts are files
//! the kit brings (`resources.lock.json`), asked of the host once a document's text needs one.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use kition_doc_kit::DocDocument;
use kition_headless::{FileIdentity, Headless, KitInfo};

/// The kit's manifest.
pub const MANIFEST: &str = include_str!("../../../kit.json");
/// Commands with file parameters an agent may run: none (the host opens, saves and exports).
const SANDBOXED: &[&str] = &[];

/// The files the kit brings.
const RESOURCES: &str = include_str!("../../../resources.lock.json");

/// The kit as `kit.json` declares it, with the files it brings.
pub fn kit() -> Result<KitInfo, String> {
    KitInfo::from_manifest(MANIFEST, SANDBOXED, kition_doc_kit::context::EDITOR_STATE)?.with_resources(RESOURCES)
}

/// The backend the executable serves: from now on every document this process makes is hosted.
pub fn backend(kit: &KitInfo) -> Headless<DocDocument> {
    kition_doc_kit::files::serve_hosted();
    Headless::<DocDocument>::with_kdm_state_port(kit.clone())
        .with_comment_members()
        .with_file_identity(FileIdentity::Embedded(std::sync::Arc::new(DocFiles)))
}

/// Where a file of this kit keeps its document's identity (`file.identity`, `file.fork`): a
/// `.kdoc` holds its document's KDM state; a `.docx` carries no Kition identity (document-data
/// A1), so it is a new document each time it opens and forks as the same bytes.
pub struct DocFiles;

fn unsupported(error: impl std::fmt::Display) -> kition_kit_server::RpcError {
    kition_kit_server::RpcError::kit_detail(kition_kit_server::ErrorReason::UnsupportedFormat, error.to_string())
}

impl kition_headless::EmbeddedKdmState for DocFiles {
    fn schema(&self) -> std::sync::Arc<kition_kit::kdm::Schema> {
        <kition_doc_kit::kdm_model::DocModel as kition_kit::session::KitModel>::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, kition_kit_server::RpcError> {
        kition_doc_kit::collab::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, kition_kit_server::RpcError> {
        kition_doc_kit::collab::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}
