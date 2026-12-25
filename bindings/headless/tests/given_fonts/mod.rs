//! The fonts the kit brings, for a test that serves the backend in its own process, where no host
//! brings them.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Once;

use kition_doc_kit::DocDocument;

/// Gives them, once for the process: before its first document, which is when it takes its fonts.
pub fn give() {
    static GIVEN: Once = Once::new();
    GIVEN.call_once(|| {
        kition_doc_kit::fonts_from_package();
        kition_headless::give_resources::<DocDocument>(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    });
}
