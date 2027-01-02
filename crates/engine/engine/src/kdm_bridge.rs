//! The command bridge to the document's KDM state (Kition phase 3e, Task 2; Kition Slide's
//! bridge, same owner and licence).
//!
//! The KDM state ([`DocSession`]) is the document's shared source of truth; [`Session::doc`] is the
//! engine's own view of it. Commands run exactly as before on the in-memory [`Document`]; at the
//! end of every top-level [`Session::run`] (and of [`Session::undo`]/[`Session::redo`],
//! [`Session::restore`] and [`Session::set_document`] called directly) the bridge writes what
//! changed since the KDM state last saw it, one transaction per undo step pushed since, found by
//! [`Session::pushed`] (a counter, not the stack's length: at the limit a push drops the oldest
//! step). A change that pushed no step belongs to the step on top: typing coalesced into one undo
//! step is one transaction per keystroke, all of them that step's; so is a drag's every frame. A
//! nested command pushes no step of its own ([`Session::checkpoint`]), so one top-level command is
//! one transaction; an automatic change undone on its own (AutoCorrect, AutoFormat:
//! [`Session::push_undo`]) is its own.
//!
//! A host's change (origin `system`) and an import are no undo step of anybody's ([`Session::checkpoint`]):
//! they are recorded beside the steps, and an undo or a redo of a step before or after them leaves them.
//!
//! Undo is per person: each undo step remembers how many KDM state undo steps it took (`steps`);
//! undo and redo step the KDM state that many times and take the KDM state's result (with every
//! collaborator's edit since) as the document, not the engine's own snapshot. A step the KDM state
//! does not hold (`None`: taken before a reset, put back by [`Session::restore`], or past what the
//! KDM state still counts) undoes from the engine's snapshot, written as a `system` change. When
//! somebody else changed the document since, that snapshot would take their change back with it: such
//! a step is no longer there to undo ([`Undo::shared`]). The selection, the find state, the
//! clipboard, painters, the view, preferences and versions are this person's own: never written;
//! after an import, undo or redo the selection follows its paragraph and is clamped to what is there.
//!
//! A KDM state that refuses a write or an undo is left ([`Session::kdm_resets`]): the document keeps
//! working from its own history snapshots, and the next edit makes a fresh KDM state.

use std::collections::{BTreeSet, HashMap};

use kdm_model::DocSession;
use kdm_model::kition_kit::kdm::{ObjectId, Origin, OriginKind, UndoScope, Version};
use kdm_model::kition_kit::session::{Damage, MemoryBlobs};
use kition_doc_doc::para::OBJ;
use kition_doc_doc::{Block, Document, InlineObject, Paragraph, Path, Pos, StoryRef};

use crate::opened::Opened;
use crate::session::Undo;
use crate::{CmdError, MathEdit, Selection, Session};

/// The origin of the local person's commands (used when nothing else was set with
/// [`Session::execute_as`]/[`Session::set_origin`]).
pub fn local_person() -> Origin {
    Origin::person("person:local")
}

fn kdm_error(error: impl std::fmt::Display) -> CmdError {
    CmdError::Failed(format!("document KDM state: {error}"))
}

fn no_kdm_state() -> CmdError {
    CmdError::Failed("the document has no KDM state and none could be made".into())
}

/// Restore the ids a `.docx` cannot store before comparing it with the open
/// document. Comment numbers can change on save. Only a unique durable id
/// identifies the same comment, and a different author name wins.
pub fn reconcile_file_comments(before: &Document, read: &mut Document) -> bool {
    fn by_durable_id(doc: &Document) -> HashMap<u32, Option<u32>> {
        let mut ids = HashMap::new();
        for (&id, comment) in &doc.comments {
            if let Some(key) = comment.durable_key() {
                ids.entry(key).and_modify(|held| *held = None).or_insert(Some(id));
            }
        }
        ids
    }

    let mut changed = kition_doc_docx::reconcile_people(before, read);
    let previous = by_durable_id(before);
    for (key, id) in by_durable_id(read) {
        let (Some(Some(was)), Some(id)) = (previous.get(&key), id) else { continue };
        let (Some(old), Some(comment)) = (before.comments.get(was), read.comments.get(&id)) else { continue };
        let author = comment.author_id.is_empty() && !old.author_id.is_empty() && comment.author == old.author;
        let mentions = !old.mentions.is_empty()
            && !comment.mentions.is_empty()
            && before.plain_text(StoryRef::Part(old.part)) == read.plain_text(StoryRef::Part(comment.part));
        if !author && !mentions {
            continue;
        }
        let Some(comment) = read.comments.get_mut(&id) else { continue };
        if author {
            comment.author_id.clone_from(&old.author_id);
            changed = true;
        }
        if mentions {
            for mention in &mut comment.mentions {
                if mention.person == mention.name
                    && let Some(was) = old.mentions.iter().find(|m| m.start == mention.start && m.length == mention.length && m.name == mention.name)
                    && !was.person.is_empty()
                    && was.person != mention.person
                {
                    mention.person.clone_from(&was.person);
                    changed = true;
                }
            }
        }
    }
    changed
}

/// What a file of the document would lack ([`Session::lacking`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lacking {
    /// The pictures the document shows, by their keys in [`Document::media`].
    pub pictures: BTreeSet<String>,
    /// The package parts it keeps verbatim, by their keys in [`Document::passthrough`].
    pub parts: BTreeSet<String>,
}

impl Lacking {
    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty() && self.parts.is_empty()
    }
}

/// How many pages a message names before it only counts the rest.
const PAGES_NAMED: usize = 6;

/// `pages` in a sentence: `page 2`, `pages 1, 3 and 4`, `pages 1, 2, 3, 4, 5, 6 and 12 more`; none
/// is nothing.
pub fn pages_named(pages: &[usize]) -> String {
    let listed = |numbers: &[usize]| numbers.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    match pages {
        [] => String::new(),
        [one] => format!("page {one}"),
        _ if pages.len() > PAGES_NAMED => format!("pages {} and {} more", listed(&pages[..PAGES_NAMED]), pages.len() - PAGES_NAMED),
        [first @ .., last] => format!("pages {} and {last}", listed(first)),
    }
}

/// The document's bridge state.
#[derive(Debug)]
pub(crate) struct Link {
    /// The KDM state, made lazily (the first edit or passthrough); `None` again after a reset.
    pub(crate) kdm: Option<DocSession>,
    /// Without a KDM state: the document one is made from (the document as opened, or as the
    /// KDM state last saw it). With one, the KDM state's view is what it saw.
    base: Document,
    /// [`Session::rev`] and [`Session::pushed`] when the bridge last looked.
    rev: u64,
    mark: u64,
    resets: u64,
    /// KDM state undo steps this session ever recorded, and imports it ever took (only grow).
    recorded: u64,
    imports: u64,
    /// The steps that left the history from between others, by number, with the KDM state steps each
    /// took: the KDM state still counts those ([`Session::trim_kdm`]).
    passed: Vec<(UndoScope, u64, u32)>,
    /// [`Session::set_document`] replaced the document since the last look.
    pub(crate) replaced: bool,
}

/// What [`Session::restore`] needs of the bridge: its counters when the snapshot was taken, and
/// the KDM state steps of the undo step then on top (typing may add to it).
#[derive(Debug, Clone)]
pub(crate) struct Mark {
    recorded: u64,
    imports: u64,
    resets: u64,
    top: Option<Option<u32>>,
}

impl Link {
    pub(crate) fn new(doc: &Document) -> Self {
        Self { kdm: None, base: doc.clone(), rev: 1, mark: 0, resets: 0, recorded: 0, imports: 0, passed: Vec::new(), replaced: false }
    }

    pub(crate) fn mark(&self, top: Option<Option<u32>>) -> Mark {
        Mark { recorded: self.recorded, imports: self.imports, resets: self.resets, top }
    }
}

/// Where a position's paragraph is, to find it again after the document changed under it: its
/// block's object, and its text then.
pub struct Anchor {
    off: usize,
    object: Option<ObjectId>,
    text: Option<String>,
}

impl Session {
    /// Who the running (or next) command acts for: the origin of [`Session::execute_as`], or the
    /// local person.
    pub fn origin(&self) -> Origin {
        self.origin.clone().unwrap_or_else(local_person)
    }

    /// Sets who the following commands act for (`None`: the local person); answers the previous
    /// setting, to put back.
    pub fn set_origin(&mut self, origin: Option<Origin>) -> Option<Origin> {
        std::mem::replace(&mut self.origin, origin)
    }

    /// [`Session::run`] as `origin` (a person, an agent): the KDM state records the edit as theirs,
    /// and it undoes as this KDM state's own step.
    pub fn execute_as(&mut self, id: &str, params: &serde_json::Value, origin: &Origin) -> Result<serde_json::Value, CmdError> {
        let previous = self.set_origin(Some(origin.clone()));
        let r = self.run(id, params);
        self.set_origin(previous);
        r
    }

    /// Gives the document's comments back what their file holds no place for (a `mirror` comments
    /// part's authors' and mentioned people's user ids, on opening): `edit` changes the comments
    /// and answers whether it changed any. Written as one `system` change labelled `comments` that
    /// no undo takes back: every undo and redo snapshot gets the same edit. Answers whether
    /// anything changed.
    pub fn restore_comments(&mut self, edit: impl Fn(&mut Document) -> bool) -> bool {
        self.sync_kdm();
        if !edit(&mut self.doc) {
            return false;
        }
        for u in self.history.iter_mut().chain(self.redo.iter_mut()) {
            edit(&mut std::sync::Arc::make_mut(u).doc);
        }
        // The file holds them as it can: undone back to it, the document has nothing to save.
        for (held, _) in self.on_file.iter_mut().chain(&mut self.written).chain(&mut self.written_before) {
            edit(held);
        }
        self.rev = self.rev.wrapping_add(1);
        if self.link.kdm.is_some() {
            let doc = self.doc.clone();
            self.record_kdm(&Origin::system("comments"), &doc);
        } else {
            self.link.base = self.doc.clone();
        }
        self.link.rev = self.rev;
        true
    }

    /// The document's KDM state, if it has made one (never makes one).
    pub fn kdm(&self) -> Option<&DocSession> {
        self.link.kdm.as_ref()
    }

    /// The `CommentThread` object of the thread comment `root` opens, as the KDM state last saw the
    /// document: its id is the thread's (`thread:<object id>`, `kition_kit::comments::thread_id`).
    pub fn thread_object(&self, root: u32) -> Option<&ObjectId> {
        self.kdm()?.model().ids().threads.get(&root)
    }

    /// The `Comment` object of comment `id`, as the KDM state last saw the document: its id is the
    /// comment's (`comment:<object id>`).
    pub fn comment_object(&self, id: u32) -> Option<&ObjectId> {
        self.kdm()?.model().ids().comments.get(&id)
    }

    /// The comment that opens the thread whose `CommentThread` object is `object`.
    pub fn thread_of_object(&self, object: &str) -> Option<u32> {
        self.kdm()?.model().ids().threads.iter().find(|(_, o)| o.as_str() == object).map(|(id, _)| *id)
    }

    /// The comment whose `Comment` object is `object`.
    pub fn comment_of_object(&self, object: &str) -> Option<u32> {
        self.kdm()?.model().ids().comments.iter().find(|(_, o)| o.as_str() == object).map(|(id, _)| *id)
    }

    /// Makes every comment of the document an object of the KDM state (written first; the KDM
    /// state made now if there is none), so each has the id the comment commands name it by.
    pub fn hold_comments(&mut self) -> Result<(), CmdError> {
        self.active_kdm().map(|_| ())
    }

    /// How many times the document left its KDM state. Hosts watch this: the next edit's fresh
    /// KDM state is a new KDM document collaborators must join from its snapshot.
    pub fn kdm_resets(&self) -> u64 {
        self.link.resets
    }

    /// The KDM state undo steps of each undo step, oldest first (see the module docs).
    pub fn kdm_undo_steps(&self) -> Vec<Option<u32>> {
        self.history.iter().map(|u| u.steps).collect()
    }

    /// The document's KDM identity, `None` before it has made a KDM state.
    pub fn doc_id(&self) -> Option<String> {
        Some(self.kdm()?.doc_id().to_string())
    }

    /// The document's `.kdoc` file (its KDM state's content, `kdm_model::kdoc::write_carrying`),
    /// with `extra` (entries the file it was opened from had and this build does not know) written
    /// back, and the bytes that are here of the assets `carries` says the file holds itself, by hash:
    /// of the pictures the document shows and the parts something in it needs alone
    /// ([`DocSession::assets_in_use`]). Anything not written to the KDM state yet is written first.
    pub fn kdoc_bytes(&mut self, extra: &[(String, Vec<u8>)], carries: &dyn Fn(&str) -> bool) -> Result<Vec<u8>, CmdError> {
        let used = self.active_kdm()?.assets_in_use().map_err(kdm_error)?;
        let assets = self.assets_here(&|hash| used.contains(hash) && carries(hash));
        kdm_model::kdoc::write_carrying(self.active_kdm()?.kdm_state(), extra, &assets).map_err(kdm_error)
    }

    /// The bytes that are here of the assets the document names that `wanted` picks, by hash, those
    /// of a deleted picture or object too (undo brings it back); none without a KDM state.
    pub fn assets_here(&self, wanted: &dyn Fn(&str) -> bool) -> MemoryBlobs {
        let mut here = MemoryBlobs::default();
        let Some(kdm) = self.kdm() else { return here };
        let mut document = None;
        for hash in kdm.assets().into_iter().filter(|hash| wanted(hash)) {
            let held = kdm.blobs().0.get(&hash).cloned();
            let bytes = held.or_else(|| document.get_or_insert_with(|| kdm_model::document_blobs(&self.doc)).0.remove(&hash));
            if let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty()) {
                here.0.insert(hash, bytes);
            }
        }
        here
    }

    /// The KDM state, made now if there is none yet (anything not written yet is written first).
    fn active_kdm(&mut self) -> Result<&mut DocSession, CmdError> {
        self.sync_kdm();
        if self.link.kdm.is_none() {
            let kdm = DocSession::create(&self.doc).map_err(kdm_error)?;
            self.link.kdm = Some(kdm);
        }
        self.link.kdm.as_mut().ok_or_else(no_kdm_state)
    }

    pub(crate) fn live_history(&self) -> Option<&DocSession> {
        self.kdm().filter(|kdm| kdm.live())
    }

    pub(crate) fn step_live(&mut self, undo: bool, scope: UndoScope) -> bool {
        let anchors = self.anchors();
        let Some(kdm) = self.link.kdm.as_mut() else { return false };
        match kdm.step_in(scope, undo) {
            Ok((outcome, _)) => {
                if outcome.is_done() {
                    let before = self.doc.clone();
                    self.follow_kdm(anchors);
                    self.may_be_another(&before);
                }
                outcome.steps() != 0
            }
            Err(error) => {
                log::warn!("live history: {error}");
                false
            }
        }
    }

    /// The KDM state's version.
    pub fn version(&mut self) -> Result<Version, CmdError> {
        Ok(self.active_kdm()?.version())
    }

    /// The KDM state as a snapshot, for a peer ([`Session::open_snapshot`]).
    pub fn snapshot(&mut self) -> Result<Vec<u8>, CmdError> {
        self.active_kdm()?.snapshot().map_err(kdm_error)
    }

    /// SHA-256 of the replicated state: equal on KDM states that converged.
    pub fn state_hash(&mut self) -> Result<String, CmdError> {
        self.active_kdm()?.state_hash().map_err(kdm_error)
    }

    /// The changes since `since` (`Version::empty()` for all of them).
    pub fn export_changes(&mut self, since: &Version) -> Result<Vec<u8>, CmdError> {
        self.active_kdm()?.export_changes(since).map_err(kdm_error)
    }

    /// The bytes the session holds by hash (pictures and kept parts: the host's assets, handed
    /// over by the editor or read from a file).
    pub fn blobs(&mut self) -> Result<MemoryBlobs, CmdError> {
        Ok(self.active_kdm()?.blobs().clone())
    }

    /// Adds asset bytes by hash, read from the host's asset store: a picture a collaborator
    /// inserted (its change carried only the reference) is shown once its bytes arrive.
    pub fn add_blobs(&mut self, blobs: &MemoryBlobs) -> Result<(), CmdError> {
        let anchors = self.anchors();
        // Bytes that arrive after their changes: the document reads them now.
        if self.active_kdm()?.add_blobs(blobs).map_err(kdm_error)? {
            self.follow_kdm(anchors);
        }
        Ok(())
    }

    /// The hashes of the assets the KDM state references whose bytes the engine was not given (the
    /// editor reads them from the host); empty without a KDM state (a file's bytes are the
    /// document's own).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.kdm().map(DocSession::missing_assets).unwrap_or_default()
    }

    /// What of the document is named and not here: the pictures it shows and the package parts it
    /// keeps whose bytes the engine was not given ([`Session::wanted_assets`]). A picture no longer
    /// in the text (undo keeps it) is in no file either, nor are the parts of a deleted object, and a
    /// part that holds nothing lacks nothing.
    pub fn lacking(&self) -> Lacking {
        let Some(missing) = self.kdm().map(|kdm| kdm.model().missing()).filter(|missing| !missing.blobs.is_empty()) else {
            return Lacking::default();
        };
        let empty =
            |held: &std::collections::BTreeMap<String, std::sync::Arc<Vec<u8>>>, key: &str| held.get(key).is_some_and(|bytes| bytes.is_empty());
        let shown = self.doc.shown_media();
        let deleted = if missing.parts.is_empty() { BTreeSet::new() } else { self.parts_of_deleted_objects() };
        Lacking {
            pictures: missing.media.iter().filter(|key| shown.contains(key.as_str()) && empty(&self.doc.media, key)).cloned().collect(),
            parts: missing.parts.iter().filter(|key| !deleted.contains(*key) && empty(&self.doc.passthrough, key)).cloned().collect(),
        }
    }

    /// The parts kept for objects the document no longer has ([`kition_doc_docx::parts_of_deleted_objects`]),
    /// by their keys in [`Document::passthrough`].
    pub fn parts_of_deleted_objects(&self) -> BTreeSet<String> {
        kition_doc_docx::parts_of_deleted_objects(&self.doc)
    }

    /// Whether the document may keep a glossary, by what its KDM state says of the parts it keeps
    /// ([`DocSession::may_keep_a_glossary`]), also where their bytes are not here.
    pub(crate) fn may_keep_a_glossary(&self) -> bool {
        self.kdm().is_none_or(DocSession::may_keep_a_glossary)
    }

    /// What of that is one of the assets `hashes`.
    pub fn lacking_of(&self, hashes: &BTreeSet<String>) -> Lacking {
        let Some(missing) = self.kdm().map(|kdm| kdm.model().missing()) else { return Lacking::default() };
        let keys: BTreeSet<&String> = hashes.iter().filter_map(|hash| missing.keys.get(hash)).flatten().collect();
        let mut lacking = self.lacking();
        lacking.pictures.retain(|key| keys.contains(key));
        lacking.parts.retain(|key| keys.contains(key));
        lacking
    }

    /// The pages (counted from 1) that show `pictures` (keys in [`Document::media`]), each picture
    /// by the first page it is on.
    pub fn pages_with(&mut self, pictures: &BTreeSet<String>) -> Vec<usize> {
        if pictures.is_empty() {
            return Vec::new();
        }
        // A view without pages has none to name: those the document prints on, then.
        let layout = if self.view.mode == crate::layout::ViewMode::Print { self.layout() } else { self.export_layout() };
        layout.pages_with(&self.doc, pictures)
    }

    /// Refuses a file that would go out with empty pictures ([`Session::lacking`]), saying which
    /// pages they are on. `parts`: the file also carries the package parts the document keeps
    /// verbatim (a Word file; a PDF shows none of them). For a copy, an export and a print; the
    /// document's own file is never held back by a picture.
    pub fn has_its_pictures(&mut self, parts: bool) -> Result<(), CmdError> {
        let lacking = self.lacking();
        let kept = if parts { lacking.parts.len() } else { 0 };
        let (what, them) = match (lacking.pictures.len(), kept) {
            (0, 0) => return Ok(()),
            (0, 1) => ("1 part of this document".to_owned(), "it"),
            (0, n) => (format!("{n} parts of this document"), "them"),
            (1, _) => ("1 picture of this document".to_owned(), "it"),
            (n, _) => (format!("{n} pictures of this document"), "them"),
        };
        let on = match pages_named(&self.pages_with(&lacking.pictures)) {
            pages if pages.is_empty() => pages,
            pages => format!(", on {pages},"),
        };
        Err(CmdError::Failed(format!("{what}{on} could not be loaded, so no file was written: the file would lack {them}")))
    }

    /// Imports a collaborator's (or stored) changes (their blobs added first,
    /// [`Session::add_blobs`]). Local edits not written yet are written first. The document
    /// follows the KDM state and the selection follows its paragraphs; a view that could not be
    /// loaded leaves the KDM state (a reset) rather than diff against it later.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, CmdError> {
        let anchors = self.anchors();
        let kdm = self.active_kdm()?;
        let before = kdm.version();
        let result = kdm.import_changes(bytes);
        let changed = kdm.version() != before;
        let follow = result.is_ok() || (changed && kdm.view_loaded());
        if changed {
            self.link.imports = self.link.imports.saturating_add(1);
            self.changed_by_others();
            if follow {
                self.follow_kdm(anchors);
            } else {
                self.detach_kdm();
            }
        }
        self.trim_kdm();
        result.map_err(kdm_error)
    }

    /// Takes a draft's changes (made on a KDM state forked from this one, `mergeChanges`) into the
    /// document as one undo step, as a command's edit is: local edits not written yet are written
    /// first, the document and its selection follow the KDM state, and one Undo takes the whole
    /// draft (and the repair of the merged state, which the KDM makes part of it) back. The step's
    /// scope is the one the KDM recorded it in, the person's even for an agent's draft (they
    /// approved it, M12a). Add the draft's blobs first ([`Session::add_blobs`]). A refused merge
    /// changes nothing. Answers the scope and the damage.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage), CmdError> {
        self.take_in("Merge Draft", origin, |kdm| kdm.merge_changes(bytes, origin))
    }

    /// Writes the state a snapshot holds (a checkpoint of this document, `kdm_state/restore`) over
    /// the document by object id, as one undo step of `origin`'s scope, taken in as a merged draft
    /// is ([`Session::merge_changes`]). Nothing changes when the states are equal; another
    /// document's snapshot is refused.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage, CmdError> {
        self.take_in("Restore Version", origin, |kdm| kdm.restore_state(snapshot, origin)).map(|(_, damage)| damage)
    }

    /// One transaction `write` makes on the KDM state (for `origin`), taken into the document as a
    /// command's step: the document follows the KDM state as after an import, and the history gets
    /// the step (its one KDM state step) in the scope the transaction's undo step went to, if any.
    fn take_in(
        &mut self,
        label: &str,
        origin: &Origin,
        write: impl FnOnce(&mut DocSession) -> kdm_model::kition_kit::session::Result<(Option<UndoScope>, Damage)>,
    ) -> Result<(Option<UndoScope>, Damage), CmdError> {
        if self.comment_only {
            return Err(CmdError::Disabled(
                "the document is open for commenting only: a draft or an earlier version is not a commenter's to take in".into(),
            ));
        }
        self.close_typing();
        // Local edits not written yet are written first; the selection's paragraphs are found
        // on what that wrote.
        self.active_kdm()?;
        let anchors = self.anchors();
        let kdm = self.link.kdm.as_mut().ok_or_else(no_kdm_state)?;
        let before_version = kdm.version();
        let result = write(&mut *kdm);
        let changed = kdm.version() != before_version;
        let follow = changed && (result.is_ok() || kdm.view_loaded());
        let scope = result.as_ref().ok().and_then(|(scope, _)| *scope);
        if changed && scope.is_none() {
            self.link.imports = self.link.imports.saturating_add(1);
            self.changed_by_others();
        }
        let (before, sel) = (self.doc.clone(), self.sel.clone());
        if follow {
            self.follow_kdm(anchors);
        } else if changed {
            self.detach_kdm();
        }
        if let (true, Some(scope)) = (follow, scope) {
            let step = Undo { label: label.to_owned(), doc: before, sel, steps: Some(1), scope, number: 0, shared: false, made_over: None };
            self.push_step(step);
            // A new step clears its own history's redo, never the other scope's.
            self.redo.retain(|u| u.scope != scope);
            self.link.recorded = self.link.recorded.saturating_add(1);
            // The step is written already: the bridge has nothing of it left to record.
            self.link.mark = self.pushed;
            self.dirty = true;
            // Both sides may have numbered a new paragraph, row or drawing object alike (each
            // numbers from the same state): the ids are made unique now and written into the
            // KDM state's own undo step of the merge (`KdmState::transact_in_step`), not a change of
            // their own, so the merged document holds each tool id once, one Undo gives back the
            // exact state before the merge and one Redo the merged state with the ids.
            if self.stable_ids && self.doc.ensure_tool_ids() {
                self.rev = self.rev.wrapping_add(1);
                let doc = self.doc.clone();
                let own = if scope == UndoScope::Agent { origin.clone() } else { local_person() };
                let joined = self.link.kdm.as_mut().map(|kdm| kdm.record_in_step(scope, &own, &doc));
                match joined {
                    Some(Ok(Some(_))) | None => {}
                    // With the ids the step changes nothing any more: the KDM state dropped it, so
                    // the history keeps no step of it either.
                    Some(Ok(None)) => {
                        self.history.pop();
                    }
                    // Refused (the step no longer holds the KDM state's newest change): nothing was
                    // written, so the ids are written onto the history's step as a change of
                    // their own.
                    Some(Err(error)) => {
                        log::warn!("the merge's undo step did not take the tool ids: {error}");
                        self.record_onto(self.history.len().checked_sub(1), &own, &doc);
                    }
                }
                self.link.rev = self.rev;
            }
        }
        self.trim_kdm();
        result.map_err(kdm_error)
    }

    /// Imports only the saved-file difference, retaining the live KDM state and its undo scopes.
    /// A file whose format has no place for comments (the session's path is an `.html`) brings
    /// only its content: the KDM state's comments stay ([`kdm_model::holds_comments`]).
    pub fn reread_document(&mut self, after: &Document) -> Result<Damage, CmdError> {
        let anchors = self.anchors();
        let content_only = self
            .path
            .as_deref()
            .filter(|path| path.extension().is_some())
            .and_then(|path| path.to_str())
            .is_some_and(|name| !kdm_model::holds_comments(name, &[]));
        let kdm = self.active_kdm()?;
        let (before, lacked) = (kdm.version(), kdm.missing_assets());
        let origin = Origin::new(OriginKind::Import, "file reread");
        if content_only {
            kdm.record_content(&origin, after).map_err(kdm_error)?;
        } else {
            kdm.record(&origin, after).map_err(kdm_error)?;
        }
        // The file may only name a picture whose bytes are here, and may bring those of one it was named by.
        kdm.show_held().map_err(kdm_error)?;
        if kdm.version() == before {
            if kdm.missing_assets() != lacked {
                self.follow_kdm(anchors);
            }
            return Ok(Damage::None);
        }
        self.link.imports = self.link.imports.saturating_add(1);
        self.changed_by_others();
        self.follow_kdm(anchors);
        Ok(Damage::Full)
    }

    /// Opens another KDM state's snapshot (with the blobs it references) as the document: a KDM state
    /// of the same KDM document under a fresh actor, clean, with an empty history.
    pub fn open_snapshot(&mut self, bytes: &[u8], blobs: MemoryBlobs) -> Result<(), CmdError> {
        let kdm = DocSession::open_snapshot(bytes, blobs).map_err(kdm_error)?;
        self.attach(kdm);
        Ok(())
    }

    /// [`Session::open_snapshot`] for a host that keeps a document's KDM state beside its saved
    /// file. The file is what the person saved: when `file` is not empty and the KDM state does not
    /// hold its content (id-blind, and apart from the save stamp a save writes into the file but
    /// not the KDM state, [`Session::save_stamped`]), the file wins, recorded onto the KDM state as
    /// one `import` change (not an undo step) under the KDM state's own identity, so collaborators
    /// get it as ordinary changes. The document opens clean either way.
    pub fn open_with_kdm_state(&mut self, file: &[u8], snapshot: &[u8], blobs: MemoryBlobs) -> Result<(), CmdError> {
        let name = if file.starts_with(b"PK\x03\x04") { "document.docx" } else { "" };
        self.open_named_with_kdm_state(name, file, snapshot, blobs)
    }

    /// Open a checkpoint using the same format that produced the saved file. The file wins, its
    /// comments with it: [`Session::open_named_with_kdm_state_keeping`] keeps the KDM state's when the
    /// file is unchanged since.
    pub fn open_named_with_kdm_state(&mut self, name: &str, file: &[u8], snapshot: &[u8], blobs: MemoryBlobs) -> Result<(), CmdError> {
        self.open_named_with_kdm_state_keeping(name, file, snapshot, blobs, false).map(|_| ())
    }

    /// [`Session::open_named_with_kdm_state`], with `file_unchanged` (the frame's `fileUnchanged`):
    /// the file is as it was when the KDM state was stored, so the KDM state is the file's content
    /// plus its comments and opens as it is, without the import. A commenter's comments live in
    /// the KDM state alone, since a read-only document's file is never written (Kit UI protocol
    /// UI-R7); recording the file would delete them. A file changed since wins whole, its
    /// comments with it; a file whose format has no place for comments (`.html`) brings only its
    /// content, and the KDM state's comments stay ([`kdm_model::holds_comments`]).
    ///
    /// Answers whether the document opened is the file's content: `false` only when the KDM state
    /// kept for an unchanged file holds more than the file (a commenter's comments), so the file's
    /// bytes are not what saving it writes.
    pub fn open_named_with_kdm_state_keeping(
        &mut self,
        name: &str,
        file: &[u8],
        snapshot: &[u8],
        blobs: MemoryBlobs,
        file_unchanged: bool,
    ) -> Result<bool, CmdError> {
        let (loaded, unread, names) = if file.is_empty() {
            (None, Vec::new(), None)
        } else {
            let decoded = kdm_model::decode_noting(name, file).map_err(kdm_error)?;
            (Some(decoded.doc), decoded.unread, decoded.names)
        };
        // The file brings the bytes of the assets its KDM state names (its pictures and kept parts).
        let mut blobs = blobs;
        if let Some(doc) = &loaded {
            for (hash, bytes) in kdm_model::document_blobs(doc).0 {
                blobs.0.entry(hash).or_insert(bytes);
            }
        }
        let mut kdm = DocSession::open_snapshot(snapshot, blobs).map_err(kdm_error)?;
        let file_core = loaded.as_ref().map(|doc| doc.properties.clone());
        let mut is_file = true;
        let word_package = names.is_some();
        let flattened = names.as_ref().map(|names| names.flattened()).unwrap_or_default();
        let opened = loaded.as_ref().zip(names).map(|(doc, names)| Opened::read(file, names, doc.clone())).unwrap_or_default();
        if let Some(mut doc) = loaded {
            let mut unstamped = doc.clone();
            crate::session::copy_stamp(&kdm.document().properties, &mut unstamped.properties);
            // As the file alone opens: what has no id in it has the one its place there gives it, and
            // a KDM state, which numbers comments its own way, was made with those.
            if self.stable_ids {
                unstamped.ensure_nonempty();
                unstamped.ensure_tool_ids();
            }
            if !kdm.holds(&unstamped).map_err(kdm_error)? && !same_file_projection(name, kdm.document(), &doc, file)? {
                if file_unchanged {
                    is_file = false;
                } else if kdm_model::holds_comments(name, file) {
                    if word_package {
                        reconcile_file_comments(kdm.document(), &mut doc);
                    }
                    kdm.record(&Origin::system("import"), &doc).map_err(kdm_error)?;
                } else {
                    // A format with no place for comments (`.html`): the stored comments are the
                    // document's whatever the file says (data model 7.3), so only its content is
                    // taken.
                    kdm.record_content(&Origin::system("import"), &doc).map_err(kdm_error)?;
                }
                // The file may only name a picture whose bytes the host gave.
                kdm.show_held().map_err(kdm_error)?;
            }
        }
        self.attach(kdm);
        self.unread_parts = unread;
        self.flattened = flattened;
        // The file's save stamp is the last save's: saving with nothing new writes it again.
        if let Some(core) = file_core {
            let mut saved = self.doc.clone();
            crate::session::copy_stamp(&core, &mut saved.properties);
            self.opened = if is_file { opened.numbered_as(saved.clone()) } else { opened.beside(self.doc.clone()) };
            self.on_file = is_file.then(|| (self.doc.clone(), None));
            if !core.modified.is_empty() || self.opened.reads().is_some() {
                self.saved = Some(saved);
            }
        }
        Ok(is_file)
    }

    /// Makes `kdm`'s view the document, as a new document (see [`Session::set_document`]).
    fn attach(&mut self, kdm: DocSession) {
        self.set_document(kdm.document().clone());
        self.link.replaced = false;
        self.link.kdm = Some(kdm);
        self.link.mark = self.pushed;
        // `set_document` may have made the view nonempty: the next look writes that.
        self.link.rev = self.rev.wrapping_sub(1);
        self.dirty = false;
        if self.depth == 0 {
            self.sync_kdm();
        }
    }

    /// The undo stack's indexes of the steps pushed since [`Session::pushed`] was `mark` that are
    /// still on it (the newest ones).
    fn pushed_since(&self, mark: u64) -> std::ops::Range<usize> {
        let new = usize::try_from(self.pushed.saturating_sub(mark)).unwrap_or(usize::MAX);
        let len = self.history.len();
        len.saturating_sub(new)..len
    }

    fn set_steps(&mut self, i: usize, steps: Option<u32>) {
        if let Some(u) = self.history.get_mut(i) {
            std::sync::Arc::make_mut(u).steps = steps;
        }
    }

    /// Writes what the document changed since the KDM state last saw it (see the module docs).
    pub(crate) fn sync_kdm(&mut self) {
        if self.link.rev == self.rev && self.link.mark == self.pushed && !self.link.replaced {
            return;
        }
        self.link.rev = self.rev;
        let origin = self.origin();
        if UndoScope::of(origin.kind).is_none() && !self.link.replaced {
            self.changed_by_others();
        }
        let pushed = self.pushed_since(self.link.mark);
        self.link.mark = self.pushed;
        if std::mem::take(&mut self.link.replaced) {
            // A new document: nobody's undo step, and no step on the stacks holds anything of it.
            let doc = self.doc.clone();
            if self.link.kdm.is_some() {
                self.record_kdm(&Origin::system("replace"), &doc);
            } else {
                self.link.base = doc;
            }
            self.unhold(|_| true);
        } else if pushed.is_empty() {
            let top = self.history.len().checked_sub(1).filter(|_| self.redo.is_empty());
            let doc = self.doc.clone();
            self.record_onto(top, &origin, &doc);
        } else {
            // What changed before the first new step (the protection check's track-changes
            // switch) belongs to the step below it.
            let resets = self.link.resets;
            if let Some(first) = self.history.get(pushed.start).map(|u| u.doc.clone()) {
                self.record_onto(pushed.start.checked_sub(1), &origin, &first);
            }
            for i in pushed {
                if self.link.resets != resets {
                    // The KDM state refused a write and was left: the next edit starts afresh.
                    break;
                }
                let after = self.history.get(i + 1).map(|u| u.doc.clone()).unwrap_or_else(|| self.doc.clone());
                let steps = self.record_kdm(&origin, &after);
                self.set_steps(i, steps);
            }
        }
        self.trim_kdm();
    }

    /// Writes `after` as part of undo step `onto` (adding to its KDM state steps), or as a `system`
    /// change when there is no such step or the KDM state does not hold it.
    fn record_onto(&mut self, onto: Option<usize>, origin: &Origin, after: &Document) {
        let held = onto.and_then(|i| self.history.get(i)).and_then(|u| u.steps);
        match (onto, held) {
            (Some(i), Some(had)) => {
                if let Some(n) = self.record_kdm(origin, after) {
                    self.set_steps(i, Some(had.saturating_add(n)));
                }
            }
            // A host's change is recorded as the host's.
            _ if UndoScope::of(origin.kind).is_none() => {
                self.record_kdm(origin, after);
            }
            _ => {
                self.record_kdm(&Origin::system("view"), after);
            }
        }
    }

    /// Writes `after` on top of the KDM state (made now, from [`Link::base`], if there is none) and
    /// answers the undo steps that took; `None` when the KDM state refused and was left.
    fn record_kdm(&mut self, origin: &Origin, after: &Document) -> Option<u32> {
        if self.link.kdm.is_none() {
            match DocSession::create(&self.link.base) {
                Ok(kdm) => {
                    self.link.kdm = Some(kdm);
                }
                Err(error) => {
                    log::warn!("the document can't be held in a KDM state: {error}");
                    self.link.base = after.clone();
                    return Some(0);
                }
            }
        }
        let kdm = self.link.kdm.as_mut()?;
        match kdm.record(origin, after) {
            Ok(steps) => {
                self.link.recorded = self.link.recorded.saturating_add(u64::from(steps));
                Some(steps)
            }
            Err(error) => {
                log::warn!("the document KDM state refused an edit: {error}");
                self.detach_kdm();
                None
            }
        }
    }

    /// Leaves the KDM state: every step's KDM state steps were the dropped KDM state's, and a fresh one
    /// never holds them.
    fn detach_kdm(&mut self) {
        self.link.kdm = None;
        self.link.resets = self.link.resets.saturating_add(1);
        self.link.base = self.doc.clone();
        self.link.rev = self.rev;
        self.link.mark = self.pushed;
        self.unhold(|_| true);
    }

    /// The KDM state does not hold the steps `which` names (any more): they undo from their
    /// snapshots, and those whose snapshot would take somebody else's change back leave the history.
    pub(crate) fn unhold(&mut self, which: impl Fn(&Undo) -> bool) {
        for (stack, undo) in [(&mut self.history, true), (&mut self.redo, false)] {
            stack.retain_mut(|u| {
                if !which(u) {
                    return true;
                }
                if let Some(steps) = u.steps.filter(|steps| *steps > 0 && undo) {
                    self.link.passed.push((u.scope, u.number, steps));
                }
                if !u.shared && u.steps.is_some() {
                    std::sync::Arc::make_mut(u).steps = None;
                }
                !u.shared
            });
        }
    }

    /// Somebody else changed the document (a host, a collaborator, a file read again): no snapshot
    /// taken before may come back, since it would take that change back with it. The steps the KDM
    /// state holds stay, for it to take; the others are gone. It keeps the newest of each scope.
    fn changed_by_others(&mut self) {
        for (undo, scope) in [(true, UndoScope::Person), (true, UndoScope::Agent), (false, UndoScope::Person), (false, UndoScope::Agent)] {
            // While others edit, the steps are the KDM state's own, which joins them as it sends them.
            let mut left = if self.live_history().is_some() { usize::MAX } else { self.steps_held(undo, scope) };
            let stack = if undo { &mut self.history } else { &mut self.redo };
            let mut held = true;
            for u in stack.iter_mut().rev().filter(|u| u.scope == scope) {
                let steps = u.steps.unwrap_or(0);
                held = held && u.steps.is_some() && steps as usize <= left;
                left = left.saturating_sub(steps as usize);
                if held && u.shared {
                    continue;
                }
                let u = std::sync::Arc::make_mut(u);
                u.shared = true;
                if !held {
                    u.steps = None;
                    if undo && steps > 0 {
                        self.link.passed.push((u.scope, u.number, steps));
                    }
                }
            }
            stack.retain(|u| u.scope != scope || u.steps.is_some());
        }
    }

    /// Only their snapshots are left of `scope`'s steps, which somebody else changed the document
    /// after: there are none to undo (or to redo) any more.
    pub(crate) fn drop_steps(&mut self, undo: bool, scope: UndoScope) {
        let stack = if undo { &mut self.history } else { &mut self.redo };
        if undo {
            self.link.passed.extend(stack.iter().filter(|u| u.scope == scope).filter_map(|u| Some((u.scope, u.number, u.steps?))));
        }
        stack.retain(|u| u.scope != scope);
        self.trim_kdm();
    }

    /// Lets the KDM state forget the steps the history can no longer take, and their blobs.
    pub(crate) fn trim_kdm(&mut self) {
        let Some(kdm) = self.link.kdm.as_mut() else { return };
        kdm.retain_steps_by(|scope| {
            // A step that left the history from between others still counts for those below it in its scope.
            let held = |u: &&std::sync::Arc<Undo>| u.scope == scope && u.steps.is_some_and(|steps| steps > 0);
            let oldest = self.history.iter().find(held).map_or(u64::MAX, |u| u.number);
            self.link.passed.retain(|&(owner, number, _)| owner != scope || number > oldest);
            let passed = self.link.passed.iter().filter(|(owner, _, _)| *owner == scope).map(|(_, _, steps)| *steps as usize);
            let sum =
                |stack: &[std::sync::Arc<Undo>]| stack.iter().filter(held).map(|u| u.steps.unwrap_or(0) as usize).fold(0usize, usize::saturating_add);
            (passed.fold(sum(&self.history), usize::saturating_add), sum(&self.redo))
        });
    }

    /// After [`Session::undo`] or [`Session::redo`] set the document to the step's own snapshot
    /// (`reference`): steps the KDM state too and takes its view, with every collaborator's edit
    /// since, instead. A step the KDM state does not hold (or no longer counts) keeps the snapshot,
    /// which the next look writes as a `system` change. Answers whether the KDM state took the step.
    pub(crate) fn step_kdm(&mut self, steps: Option<u32>, undo: bool, scope: UndoScope, reference: &Document) -> bool {
        let Some(kdm) = self.link.kdm.as_mut() else { return false };
        let Some(steps) = steps else { return false };
        let available = if undo { kdm.steps_in(scope).0 } else { kdm.steps_in(scope).1 };
        if usize::try_from(steps).unwrap_or(usize::MAX) > available {
            // The KDM state no longer counts the steps this one took (the history limit trimmed
            // them, a restore brought the step back): this and every older step undo from their
            // snapshots.
            self.unhold(|u| u.scope == scope || !u.shared);
            self.trim_kdm();
            return false;
        }
        let (taken, past) = match step_kdm_state(kdm, steps, undo, scope) {
            Ok(counts) => counts,
            Err(true) => {
                self.detach_kdm();
                return false;
            }
            Err(false) => {
                // The KDM state no longer holds the step (it keeps fewer steps than the history):
                // this and every older step undo from their snapshots, which the next look writes
                // as a `system` change.
                self.unhold(|u| u.scope == scope || !u.shared);
                self.trim_kdm();
                return false;
            }
        };
        let view = kdm.document().clone();
        // The step, now on the other stack, holds the KDM state steps that one took back; steps
        // the KDM state passed over beyond this one's were older steps'.
        self.set_moved_steps(undo, taken);
        self.consume_older(undo, scope, past);
        let sel = self.sel.clone();
        self.doc = view;
        self.sel.anchor = follow_by_content(reference, &self.doc, &sel.anchor);
        self.sel.focus = follow_by_content(reference, &self.doc, &sel.focus);
        true
    }

    /// [`Session::step`] under the other scope's later steps: the KDM state undoes (or redoes) the
    /// step's `steps` transactions of `scope` and the document becomes its view, with the other
    /// scope's later edits and every collaborator's. Answers the KDM state steps it took back (what
    /// the step holds on the other stack) and how many it passed over beyond the step's, which
    /// were older steps' ([`Session::consume_older`]); `None`, changing nothing, when the KDM state
    /// does not hold them.
    pub(crate) fn replay_kdm(&mut self, steps: u32, undo: bool, scope: UndoScope) -> Option<(u32, usize)> {
        if steps == 0 || !self.holds(Some(steps), undo, scope) {
            return None;
        }
        let kdm = self.link.kdm.as_mut()?;
        let Ok((taken, past)) = step_kdm_state(kdm, steps, undo, scope) else {
            self.detach_kdm();
            return None;
        };
        let view = kdm.document().clone();
        let before = std::mem::replace(&mut self.doc, view);
        let sel = self.sel.clone();
        self.sel.anchor = follow_by_content(&before, &self.doc, &sel.anchor);
        self.sel.focus = follow_by_content(&before, &self.doc, &sel.focus);
        Some((taken, past))
    }

    /// How many steps of `scope` the KDM state holds, to undo or to redo one by one: it keeps fewer
    /// than the history, whose one step may be many of its (typing is one a key).
    fn steps_held(&self, undo: bool, scope: UndoScope) -> usize {
        self.kdm().map_or(0, |kdm| match (kdm.steps_in(scope), kdm.kdm_state()) {
            ((steps, _), state) if undo => steps.min(state.undo_depth(scope)),
            ((_, steps), state) => steps.min(state.redo_depth(scope)),
        })
    }

    /// Whether the KDM state holds the last step of `scope`, which took `steps` of its own.
    pub(crate) fn holds(&self, steps: Option<u32>, undo: bool, scope: UndoScope) -> bool {
        self.kdm().is_some() && steps.is_some_and(|steps| usize::try_from(steps).is_ok_and(|steps| steps <= self.steps_held(undo, scope)))
    }

    /// Takes step `i` out of the undo (or redo) stack, its changes taken back (or done again) under
    /// the steps after it: their snapshots are of the document as it was with (or without) them.
    pub(crate) fn take_from_under(&mut self, undo: bool, i: usize) -> std::sync::Arc<Undo> {
        let from = if undo { &mut self.history } else { &mut self.redo };
        for later in from.iter_mut().skip(i + 1).filter(|later| !later.shared) {
            std::sync::Arc::make_mut(later).shared = true;
        }
        from.remove(i)
    }

    /// The KDM state takes the person's last `steps` steps back for good ([`DocSession::take_back_step`])
    /// and the document becomes its view. The selection is that of `step`, the step the history held, or
    /// else stays with its paragraphs. Answers whether it did.
    pub(crate) fn take_back_kdm(&mut self, steps: u32, step: Option<&Undo>) -> bool {
        let anchors = self.anchors();
        let Some(kdm) = self.link.kdm.as_mut() else { return false };
        for _ in 0..steps {
            match kdm.take_back_step(UndoScope::Person) {
                Ok(true) => {}
                Ok(false) => return false,
                Err(error) => {
                    log::warn!("the document KDM state did not take a step back: {error}");
                    if self.live_history().is_none() {
                        self.detach_kdm();
                    }
                    return false;
                }
            }
        }
        self.follow_kdm(anchors);
        if let Some(step) = step {
            self.sel.anchor = follow_by_content(&step.doc, &self.doc, &step.sel.anchor);
            self.sel.focus = follow_by_content(&step.doc, &self.doc, &step.sel.focus);
            self.clamp_selection();
        }
        true
    }

    /// The step [`Session::step`] just moved to the other stack holds `taken` KDM state steps.
    fn set_moved_steps(&mut self, undo: bool, taken: u32) {
        let to = if undo { &mut self.redo } else { &mut self.history };
        if let Some(u) = to.last_mut()
            && u.steps.is_some()
        {
            std::sync::Arc::make_mut(u).steps = Some(taken);
        }
    }

    /// The KDM state passed over `past` steps beyond the ones an undo (or redo) step held: they were
    /// the next older steps' of `scope` on the same stack. A history step whose KDM state steps all
    /// went with them is taken back with it (it leaves its stack); one only partly taken holds that
    /// many fewer.
    pub(crate) fn consume_older(&mut self, undo: bool, scope: UndoScope, mut past: usize) {
        while past > 0 {
            let from = if undo { &mut self.history } else { &mut self.redo };
            let Some(i) = from.iter().rposition(|u| u.scope == scope && u.steps.is_some_and(|n| n > 0)) else { break };
            let Some(u) = from.get_mut(i) else { break };
            let held = u.steps.unwrap_or(0) as usize;
            if held <= past {
                self.take_from_under(undo, i);
                past -= held;
            } else {
                std::sync::Arc::make_mut(u).steps = Some(u32::try_from(held - past).unwrap_or(u32::MAX));
                past = 0;
            }
        }
    }

    /// [`Session::restore`]'s part: the KDM state undoes what it recorded since the snapshot, the
    /// step then on top gets its KDM state steps back, and steps the KDM state no longer holds (redo
    /// steps a new transaction cleared) undo from their snapshots.
    pub(crate) fn restore_kdm(&mut self, mark: &Mark) {
        if self.link.imports != mark.imports {
            // The snapshots put back are from before a collaborator's change.
            for u in self.history.iter_mut().chain(self.redo.iter_mut()).filter(|u| !u.shared) {
                std::sync::Arc::make_mut(u).shared = true;
            }
        }
        if self.link.resets != mark.resets {
            self.unhold(|_| true);
            return;
        }
        let k = self.link.recorded.saturating_sub(mark.recorded);
        if let Some(top) = mark.top
            && let Some(last) = self.history.len().checked_sub(1)
        {
            self.set_steps(last, top);
        }
        let scope = self.undo_scope();
        if k > 0 {
            for u in self.redo.iter_mut().filter(|u| u.scope == scope) {
                std::sync::Arc::make_mut(u).steps = None;
            }
        }
        let Some(kdm) = self.link.kdm.as_mut() else { return };
        let Ok((_, past)) = step_kdm_state(kdm, u32::try_from(k).unwrap_or(u32::MAX), true, scope) else {
            self.detach_kdm();
            return;
        };
        // A collaborator's edit came in meanwhile: it stays.
        let view = (self.link.imports != mark.imports).then(|| kdm.document().clone());
        self.consume_older(true, scope, past);
        self.link.recorded = mark.recorded;
        if let Some(view) = view {
            self.doc = view;
            self.clamp_selection();
        }
        self.trim_kdm();
    }

    /// Where the selection's ends are, by object, before an import.
    fn anchors(&self) -> [Anchor; 2] {
        [self.anchor_position(&self.sel.anchor), self.anchor_position(&self.sel.focus)]
    }

    pub fn anchor_position(&self, p: &Pos) -> Anchor {
        Anchor {
            object: self.kdm().and_then(|k| k.model().ids().block_at(part_of(p.story), &p.path.0)).cloned(),
            text: self.doc.para_at(p).map(|q| q.text.clone()),
            off: p.off,
        }
    }

    pub fn resolve_position(&self, anchor: &Anchor) -> Option<Pos> {
        let kdm = self.kdm()?;
        let (part, path) = kdm.model().ids().find_block(anchor.object.as_ref()?)?;
        let mut pos = Pos::new(part.map_or(StoryRef::Body, StoryRef::Part), Path(path), anchor.off);
        if let (Some(old), Some(new)) = (anchor.text.as_deref(), kdm.document().para_at(&pos)) {
            pos.off = shift_offset(old, &new.text, anchor.off);
        }
        Some(pos)
    }

    /// After an import: the document follows the KDM state, and the selection follows its
    /// paragraphs (by object), its offsets past what changed before them.
    fn follow_kdm(&mut self, anchors: [Anchor; 2]) {
        let Some(kdm) = self.link.kdm.as_ref() else { return };
        let doc = kdm.document().clone();
        let [a, f] = anchors;
        // An ordinary file reread can be the first operation to create the
        // KDM state. Its pre-import positions then have text but no object ID.
        let follow = |at: &Pos, anchor: &Anchor| {
            let pos = self.resolve_position(anchor).unwrap_or_else(|| {
                let mut pos = at.clone();
                if let (Some(old), Some(para)) = (&anchor.text, doc.para_at(at)) {
                    pos.off = shift_offset(old, &para.text, anchor.off);
                }
                pos
            });
            doc.clamp(&pos)
        };
        let anchor = follow(&self.sel.anchor, &a);
        let focus = follow(&self.sel.focus, &f);
        // The equation being edited stays the one being edited: the one in its paragraph with what it
        // holds, where another was put in beside it. One that somebody changed meanwhile is found by the
        // place right after it, which goes with it when text is put in on either side; nothing is left
        // between its two sides when it was deleted.
        let equation = self.math.as_ref().filter(|m| self.sel == Selection::caret(m.at.clone())).and_then(|m| {
            let size = OBJ.len_utf8();
            let after = follow(&Pos { off: m.at.off + size, ..m.at.clone() }, &Anchor { off: f.off + size, ..f });
            let same = self.doc.para_at(&m.at).zip(doc.para_at(&after)).and_then(|(old, new)| same_equation(old, m.at.off, new));
            let off = same.or_else(|| after.off.checked_sub(size).filter(|off| *off >= focus.off))?;
            Some(Pos { off, ..after })
        });
        self.doc = doc;
        // Two KDM states that each made a drawing object or picture gave both the same number (and
        // an equation's number is its place): the view renumbers as a document opened from the
        // KDM state does (`set_document`), the later one in story order taking the next
        // free number, the same in every KDM state; the next local write records it.
        self.doc.assign_object_ids();
        self.sel.anchor = anchor;
        self.sel.focus = focus;
        if let Some(math) = self.math.take()
            && let Some(at) = equation
        {
            self.sel = Selection::caret(at.clone());
            self.math = Some(MathEdit { at, ..math });
        }
        self.also_selected.clear();
        self.column = None;
        self.find.results.clear();
        self.clamp_selection();
        self.touch();
        self.link.rev = self.rev;
    }
}

/// Steps `kdm` back (or forward) over `steps` of its steps in `scope`, one undo (or redo) at a
/// time, counting what each took off its stack (a step passed over counts too, [`UndoOutcome`]):
/// answers how many it took back and how many it went past `steps`. Fails with `true` when the
/// KDM state refused, `false` when it ran out of steps before it took `steps` off (it keeps fewer
/// than the history: the oldest of a scope's steps beyond its limit go).
///
/// [`UndoOutcome`]: kdm_model::kition_kit::kdm::UndoOutcome
fn step_kdm_state(kdm: &mut DocSession, steps: u32, undo: bool, scope: UndoScope) -> Result<(u32, usize), bool> {
    let want = usize::try_from(steps).unwrap_or(usize::MAX);
    let (mut consumed, mut taken) = (0usize, 0u32);
    while consumed < want {
        match kdm.step_in(scope, undo) {
            Ok((outcome, _)) if outcome.steps() > 0 => {
                consumed = consumed.saturating_add(outcome.steps());
                taken = taken.saturating_add(u32::from(outcome.is_done()));
            }
            Ok(_) => return Err(false),
            Err(_) => return Err(true),
        }
    }
    Ok((taken, consumed.saturating_sub(want)))
}

fn part_of(story: StoryRef) -> Option<u32> {
    match story {
        StoryRef::Body => None,
        StoryRef::Part(id) => Some(id),
    }
}

fn same_file_projection(name: &str, kdm_state: &Document, file_doc: &Document, file: &[u8]) -> Result<bool, CmdError> {
    // Compare only what the file can represent. For example, TXT drops marks and DOCX
    // rounds geometry to integer units and assigns package-local list numbers.
    let mut stamped = kdm_state.clone();
    crate::session::copy_stamp(&file_doc.properties, &mut stamped.properties);
    let Ok(bytes) = crate::io::save_bytes(name, &stamped) else { return Ok(false) };
    if bytes == file {
        return Ok(true);
    }
    let projected = kdm_model::decode(name, &bytes).map_err(kdm_error)?;
    Ok(kdm_model::normalize(&projected) == kdm_model::normalize(file_doc))
}

/// `off` (in `old`) in `new`, one paragraph's text before and after a change: unchanged before
/// what changed, moved with the text after it, at the end of the change inside it.
fn shift_offset(old: &str, new: &str, off: usize) -> usize {
    if old == new {
        return off.min(new.len());
    }
    let original = old.char_indices().take_while(|(at, _)| *at < off).count();
    let mut moved = original;
    // Work back from the end so each operation still uses its original index.
    for edit in kdm_model::kition_kit::session::diff_text(old, new).into_iter().rev() {
        if moved > edit.index {
            moved = moved.saturating_sub((moved - edit.index).min(edit.delete)) + edit.insert.chars().count();
        }
    }
    new.char_indices().nth(moved).map_or(new.len(), |(at, _)| at)
}

/// Where the equation at `off` of `old` is in `new`, the paragraph after somebody else's changes: in the
/// text every equation is the same one character, so this one is told from the others by what it holds.
fn same_equation(old: &Paragraph, off: usize, new: &Paragraph) -> Option<usize> {
    /// Stands for an equation like this one; as long as the character it stands for.
    const THIS: char = '\u{E000}';
    let Some(InlineObject::Equation { linear, math, .. }) = old.object_at(off) else { return None };
    let alike = |object: &InlineObject| matches!(object, InlineObject::Equation { linear: l, math: m, .. } if l == linear && m.nodes == math.nodes);
    let told = |para: &Paragraph| -> String {
        let mut objects = para.objects.iter();
        para.text.chars().map(|c| if c == OBJ && objects.next().is_some_and(alike) { THIS } else { c }).collect()
    };
    let after = shift_offset(&told(old), &told(new), off + OBJ.len_utf8());
    after.checked_sub(OBJ.len_utf8()).filter(|at| new.object_at(*at).is_some_and(alike))
}

/// `pos` (made on `old`) on `new` after an undo or redo through the KDM state: the top-level block
/// it is in, found by `Arc` identity or equal content near its old place (a collaborator may
/// have added or removed blocks before it); the rest of its path as it was. Clamped afterwards.
fn follow_by_content(old: &Document, new: &Document, pos: &Pos) -> Pos {
    const NEAR: usize = 64;
    let (Some(was), Some(blocks)) =
        (old.story(pos.story).and_then(|b| b.get(pos.path.0.first().copied().unwrap_or(0) as usize)), new.story(pos.story))
    else {
        return pos.clone();
    };
    let at = pos.path.0.first().copied().unwrap_or(0) as usize;
    let same = |b: &std::sync::Arc<Block>| std::sync::Arc::ptr_eq(b, was);
    let equal = |b: &std::sync::Arc<Block>| **b == **was;
    let near = |test: &dyn Fn(&std::sync::Arc<Block>) -> bool| -> Option<usize> {
        (0..=NEAR).find_map(|d| {
            let up = at.checked_sub(d).filter(|i| blocks.get(*i).is_some_and(test));
            up.or_else(|| Some(at + d).filter(|i| blocks.get(*i).is_some_and(test)))
        })
    };
    match near(&same).or_else(|| near(&equal)) {
        Some(i) => {
            let mut path = pos.path.clone();
            if let Some(first) = path.0.first_mut() {
                *first = u32::try_from(i).unwrap_or(u32::MAX);
            }
            Pos { story: pos.story, path, off: pos.off }
        }
        None => pos.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::shift_offset;

    #[test]
    fn offsets_follow_text_changed_before_them() {
        assert_eq!(shift_offset("hello world", "hello brave world", 8), 14, "after an insert before it");
        assert_eq!(shift_offset("hello world", "hello brave world", 3), 3, "before the change");
        assert_eq!(shift_offset("hello world", "world", 8), 2, "after a deletion before it");
        assert_eq!(shift_offset("abc", "", 2), 0);
        assert_eq!(shift_offset("abc", "xabc", 3), 4, "a letter added at the start");
    }
}
