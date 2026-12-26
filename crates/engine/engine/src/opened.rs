//! The Word file an open document was read from or last written to, kept in memory so that a save
//! writes what nobody changed as that file has it ([`kition_doc_docx::write_over`]): the very bytes
//! of the parts no one touched, and in the others the paragraphs, with what this kit does not read.
//! It is no part of the document, and a KDM state has none of it.

use std::cell::RefCell;
use std::sync::Arc;

use kdm_model::{DocSession, pairs};
use kition_doc_doc::Document;
use kition_doc_docx::{Flavor, Named, Names, write_over};
use kition_office_core::original::Source;

/// What is known of the file.
#[derive(Clone, Debug)]
struct Known {
    /// The document as the file reads, and what the file calls the things of it.
    doc: Document,
    names: Names,
    /// What it calls the things of the open document, which may number them its own way.
    open: Names,
}

/// The file beside an open document; empty for a new one and one read from a file of another kind.
#[derive(Clone, Debug, Default)]
pub struct Opened {
    source: RefCell<Source<Known>>,
    /// The document of a KDM state stored beside the file, as it was opened, where that holds more
    /// than the file (a commenter's comments) and it is not known yet what is what.
    stored: RefCell<Option<Document>>,
    /// What the file says of itself was taken out: nothing of that is the file's any more.
    bare: bool,
}

impl Opened {
    /// For `doc`, read from the Word package `package`, which calls things by `names`.
    pub fn read(package: &[u8], names: Names, doc: Document) -> Self {
        let known = Known { doc, open: names.clone(), names };
        Opened { source: RefCell::new(Source::read("", package.to_vec(), known)), ..Opened::default() }
    }

    /// The same file for `is`, the document it reads as under other numbers for its parts and
    /// comments. Empty when the two cannot be told to hold the same things.
    #[must_use]
    pub fn numbered_as(&self, is: Document) -> Self {
        let source = self.source.borrow();
        let Some(file) = source.file() else { return Opened::default() };
        let Some(pairs) = pairs(&file.known.doc, &is) else { return Opened::default() };
        let names = file.known.names.clone().numbered_as(&pairs.parts, &pairs.comments);
        Opened { source: RefCell::new(Source::read("", file.bytes.clone(), Known { doc: is, open: names.clone(), names })), ..Opened::default() }
    }

    /// For the document `stored` of a KDM state kept beside this file, which holds more than the
    /// file does. What the file reads as costs a KDM state of it, so it is seen to when the document
    /// is first saved.
    #[must_use]
    pub fn beside(self, stored: Document) -> Self {
        self.stored.replace(Some(stored));
        self
    }

    /// Settles what the file reads as, seen through a KDM state like the document open now.
    fn settle(&self) {
        let Some(stored) = self.stored.take() else { return };
        let read = |known: &Known| {
            let doc = through_a_kdm_state(&known.doc)?;
            let numbered = |is: &Document| pairs(&known.doc, is).map(|pairs| known.names.clone().numbered_as(&pairs.parts, &pairs.comments));
            Some(Known { names: numbered(&doc)?, open: numbered(&stored)?, doc })
        };
        let settled = self.source.borrow().file().and_then(|file| Some(Source::read("", file.bytes.clone(), read(&file.known)?)));
        self.source.replace(settled.unwrap_or_default());
    }

    /// `doc`, the open document as a save writes it, as the Word package `name` names by its
    /// extension, over the one it was read from; `None` where there is none, or `name` names a file of
    /// another kind. The file is that one once the host says it was saved ([`Self::saved`]).
    pub fn write(&self, doc: &Document, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(flavor) = flavor(name) else { return Ok(None) };
        self.settle();
        let (bytes, names) = {
            let source = self.source.borrow();
            let Some(file) = source.file() else { return Ok(None) };
            let Known { doc: base, names, open } = &file.known;
            if !self.bare && flavor == names.flavor() && doc == base {
                (file.bytes.clone(), Some(open.clone()))
            } else {
                let (now, base) = (Named { doc, names: open }, Named { doc: base, names });
                let (bytes, names) = write_over(now, base, file, flavor, self.bare).map_err(|error| error.to_string())?;
                (Arc::new(bytes), names)
            }
        };
        if let Some(names) = names {
            let known = Known { doc: doc.clone(), open: names.clone(), names };
            self.source.borrow_mut().give("", bytes.clone(), known);
        }
        Ok(Some(bytes.to_vec()))
    }

    /// `doc`, a new document made from the one of this file, as the Word package `name` names: the
    /// text, pictures and styles that are the same are the file's, what the file says of itself is
    /// not.
    pub fn new_from(&self, doc: &Document, name: &str) -> Result<Vec<u8>, String> {
        let made = Opened { bare: true, ..self.clone() };
        made.write(doc, name)?.map_or_else(|| crate::io::save_bytes(name, doc), Ok)
    }

    /// `doc`, the document of this file, as a save of it reads, and the file for that.
    pub fn reread(&self, doc: &Document) -> Result<(Document, Self), String> {
        let source = self.source.borrow();
        let Some(file) = source.file() else { return Err("no file".to_owned()) };
        let (mut doc, names) = kition_doc_docx::reread(Named { doc, names: &file.known.open }).map_err(|error| error.to_string())?;
        doc.ensure_nonempty();
        let known = Known { doc: doc.clone(), open: names.clone(), names };
        Ok((doc, Opened { source: RefCell::new(Source::read("", file.bytes.clone(), known)), ..Opened::default() }))
    }

    /// What the file reads as, as the open document calls its things.
    #[must_use]
    pub fn reads(&self) -> Option<Document> {
        self.source.borrow().file().map(|file| file.known.doc.clone())
    }

    /// What the file says of itself (who wrote it, for whom) is not to come back.
    pub fn take_properties_out(&mut self) {
        self.bare = true;
    }

    /// The bytes last written reached the file.
    pub fn saved(&mut self) {
        self.source.get_mut().saved();
    }
}

fn flavor(name: &str) -> Option<Flavor> {
    Flavor::from_ext(name.rsplit('.').next().unwrap_or_default())
}

/// `doc`, read from a file, as a KDM state made of it gives it back.
fn through_a_kdm_state(doc: &Document) -> Option<Document> {
    let ids = |mut doc: Document| {
        doc.ensure_nonempty();
        doc.ensure_tool_ids();
        doc
    };
    let made = DocSession::create(&ids(doc.clone())).ok()?;
    let read = DocSession::open_snapshot(&made.snapshot().ok()?, made.blobs().clone()).ok()?;
    Some(ids(read.document().clone()))
}
