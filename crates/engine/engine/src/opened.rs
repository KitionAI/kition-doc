//! The Word file an open document was read from or last written to, kept in memory so that a save
//! writes what nobody changed as that file has it ([`kition_doc_docx::write_over`]): the very bytes
//! of the parts no one touched, and in the others the paragraphs, with what this kit does not read.
//! It is no part of the document, and a KDM state has none of it.

use std::cell::RefCell;
use std::sync::Arc;

use kdm_model::{DocSession, Pairs, pairs};
use kition_doc_doc::{DocProps, Document};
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
    /// Nothing of what the file says of itself is the document's.
    bare: bool,
    /// That was taken out of the document: what it said of itself before and after. It is the file's
    /// again once that is undone.
    emptied: Option<(DocProps, DocProps)>,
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
        let names = numbered(&file.known.names, &pairs);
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
            let names = |is: &Document| pairs(&known.doc, is).map(|pairs| numbered(&known.names, &pairs));
            Some(Known { names: names(&doc)?, open: names(&stored)?, doc })
        };
        let settled = self.source.borrow().file().and_then(|file| Some(Source::read("", file.bytes.clone(), read(&file.known)?)));
        self.source.replace(settled.unwrap_or_default());
    }

    /// `doc`, the open document as a save writes it, as the Word package `name` names by its
    /// extension, over the one it was read from; `None` where there is none, or `name` names a file of
    /// another kind. The file is that one once the host says it was saved ([`Self::saved`]).
    pub fn write(&self, doc: &Document, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(flavor) = flavor(name) else { return Ok(None) };
        let bare = self.bare || self.is_emptied(&doc.properties);
        self.settle();
        let (bytes, names) = {
            let source = self.source.borrow();
            let Some(file) = source.file() else { return Ok(None) };
            let Known { doc: base, names, open } = &file.known;
            if !bare && flavor == names.flavor() && doc == base {
                (file.bytes.clone(), Some(open.clone()))
            } else {
                let (now, base) = (Named { doc, names: open }, Named { doc: base, names });
                let (bytes, names) = write_over(now, base, file, flavor, bare).map_err(|error| error.to_string())?;
                (Arc::new(bytes), names)
            }
        };
        if let Some(names) = names {
            let known = Known { doc: doc.clone(), open: names.clone(), names };
            self.source.borrow_mut().give("", bytes.clone(), known);
        }
        Ok(Some(bytes.to_vec()))
    }

    /// [`Self::write`] for a copy beside the file, which the next save does not go over, also when it is
    /// made between a save and the host's word that it reached the file.
    pub fn copy(&self, doc: &Document, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.settle();
        self.clone().write(doc, name)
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

    /// Whether the file is signed, which a file of the changed document is not.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        self.source.borrow().file().is_some_and(|file| kition_doc_docx::is_signed(&file.bytes))
    }

    /// What the file reads as, as the open document calls its things.
    #[must_use]
    pub fn reads(&self) -> Option<Document> {
        self.source.borrow().file().map(|file| file.known.doc.clone())
    }

    /// What the file says of itself (who wrote it, for whom) is not to come back: the document said
    /// `was` of itself, and says `is` now.
    pub fn take_properties_out(&mut self, was: &DocProps, is: &DocProps) {
        self.emptied = Some((unstamped(was), unstamped(is)));
    }

    /// Whether what the file says of itself is out of a document that says `is` of itself.
    fn is_emptied(&self, is: &DocProps) -> bool {
        self.emptied.as_ref().is_some_and(|(was, left)| was == left || unstamped(is) != *was)
    }

    /// The bytes last written reached the file.
    pub fn saved(&mut self) {
        self.source.get_mut().saved();
    }
}

fn flavor(name: &str) -> Option<Flavor> {
    Flavor::from_ext(name.rsplit('.').next().unwrap_or_default())
}

/// `names` for a view of the document whose things are those of the one they are of by `pairs`.
fn numbered(names: &Names, pairs: &Pairs) -> Names {
    names.clone().numbered_as(&pairs.parts, &pairs.comments, [&pairs.lists, &pairs.definitions])
}

/// What a document says of itself, without the stamp of its last save.
fn unstamped(says: &DocProps) -> DocProps {
    let mut says = says.clone();
    crate::session::copy_stamp(&DocProps::default(), &mut says);
    says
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
