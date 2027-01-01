//! Kition Doc's collaboration members (engine contract 2, Kition phase 3e Task 3): the document
//! as a KDM state.
//!
//! The engine keeps its own `Session` (the command bridge to the KDM state,
//! `kition_doc_engine::kdm_bridge`), not a `kition_kit::session::KitSession` directly, so
//! `kition_kit::export_kit_session!` does not apply here; these members are added by hand with
//! the exact JS names and shapes `kition-sdk`'s `session::web` gives
//! (`crates/kition-kit/src/session/web.rs`), so Kition's host code is the same for every kit (this
//! mirrors Kition Slide's `bindings/wasm/src/collab.rs`, same owner and licence). The wasm
//! bindings live in [`crate::web`].
//!
//! A document's changes carry no bytes: a picture or a package part kept verbatim is a reference
//! to an asset the host keeps (`kition-asset:<sha256>`, the kit asset standard), so the blob
//! bundles of the SDK's contract (`blobs`, `blobsSince`, `addBlobs`) are always empty. The editor
//! keeps the document's assets in the host's store ([`DocDocument::assets`],
//! [`DocDocument::asset_bytes`]) and hands the engine the bytes it lacks
//! ([`DocDocument::wanted_assets`], [`DocDocument::add_asset`]).

use std::sync::Arc;

use kition_doc_engine::{Damage, MemoryBlobs, Origin, Session, Version};
use kition_kit::KitDocument;
use serde_json::{Value, json};

use crate::DocDocument;

fn engine_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl DocDocument {
    /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm_state`
    /// capability: `.docx` cannot carry its own KDM state): the document is the KDM state's, so it
    /// keeps its KDM identity across saves. The host vouches that the KDM state was saved with
    /// these bytes; when they disagree (an older save, a document edited outside the KDM state) the
    /// engine records the file on top as one import. A KDM state that does not open (damaged, a
    /// newer schema) is ignored and the file opens as [`DocDocument::open`] opens it.
    ///
    /// Empty `bytes` mean there is no file yet, only the KDM state (a host opening a shared
    /// document for the first time from its sync room's snapshot, to save it as a new file): the
    /// document is the KDM state's alone.
    ///
    /// The file wins, its comments with it: [`DocDocument::open_with_kdm_state_keeping`] keeps the
    /// KDM state's when the file is unchanged since.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, false)
    }

    /// [`DocDocument::open_with_kdm_state`], with `file_unchanged` (the frame's `fileUnchanged`, the
    /// fifth argument of `openWithKdmState`): the file is as it was when the KDM state was stored,
    /// so the KDM state's comment threads and comments are the document's and stay. A commenter's
    /// live there alone, since a read-only document's file is never written (Kit UI protocol
    /// UI-R7). A file changed since wins whole, its comments with it.
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        match restore(name, bytes, snapshot, blobs, file_unchanged) {
            Ok((mut session, is_file)) => {
                // What a `.kdoc` holds that this build does not know, the KDM state does not say.
                let kdoc_extra = if kdm_model::kdoc::is_kdoc(bytes) {
                    kdm_model::kdoc::KDOC.read(bytes).map_err(|error| error.to_string())?.extra
                } else {
                    Vec::new()
                };
                session.unknown_entries = kdoc_extra.len();
                // Saved with nothing new, the document writes the file's bytes again, unless the
                // KDM state holds more than the file (a commenter's comments).
                let checkpoint_file = if bytes.is_empty() || !is_file {
                    None
                } else {
                    Some(crate::CheckpointFile { name: name.to_owned(), version: session.version().map_err(engine_error)?, bytes: bytes.to_vec() })
                };
                Ok(Self { checkpoint_file, kdoc_extra, ..Self::from_session(session).named(name) })
            }
            Err(_) => Self::open(name, bytes),
        }
    }

    /// Whether the document has made its KDM state yet: it makes one lazily, on the first shared
    /// edit or when asked for it ([`DocDocument::version`] and the rest).
    pub fn has_kdm_state(&self) -> bool {
        self.session().kdm().is_some()
    }

    /// The KDM state's own document id (a `kition-sdk` `DocId`, stable across saves and across
    /// opening another KDM state of the same document — never Kition Doc's own `.docx` path/name):
    /// Kit UI's generic runtime reads this for the Kit UI protocol's `kdm_state/info` message.
    /// `None` (`undefined` in JS, through [`crate::web`]) before the document has made a KDM state
    /// yet ([`DocDocument::has_kdm_state`]).
    pub fn doc_id(&self) -> Option<String> {
        self.session().doc_id()
    }

    /// The document's KDM state version (empty before it has made one).
    pub fn version(&mut self) -> Result<Vec<u8>, String> {
        Ok(self.session().version().map_err(engine_error)?.encode())
    }

    /// The document's changes since `since` (empty bytes: every change).
    pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(engine_error)? };
        self.session().export_changes(&since).map_err(engine_error)
    }

    /// Imports a peer's (or stored) changes; add their blobs first with
    /// [`DocDocument::add_blobs`]. Answers what went stale on screen.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, String> {
        let received = self.session.borrow().kdm().map_or(0, |kdm| kdm.received());
        let saved = self.editor_state();
        let composing = self.shown_preedit().map(|p| (p.text.clone(), p.cursor));
        let selected = {
            let session = self.session.borrow();
            let pos = &session.sel.focus;
            let part = match pos.story {
                kition_doc_engine::doc::StoryRef::Body => None,
                kition_doc_engine::doc::StoryRef::Part(id) => Some(id),
            };
            session.kdm().and_then(|kdm| kdm.model().ids().block_at(part, &pos.path.0)).cloned()
        };
        let session = self.session.borrow();
        let mut gesture = self.text_tool.gesture.clone();
        let positions: Vec<_> = gesture.as_mut().into_iter().flat_map(|g| g.positions()).map(|pos| session.anchor_position(pos)).collect();
        let table = self.table_tool.gesture.as_ref().map(|g| session.anchor_position(&g.cell_start()));
        let body_return = session.body_return.as_ref().map(|p| session.anchor_position(p));
        let column = session.column.as_ref().filter(|c| c.sel == session.sel).map(|c| {
            let segments: Vec<_> = c.segments.iter().map(|(a, b)| (session.anchor_position(a), session.anchor_position(b))).collect();
            (c.clone(), segments)
        });
        let other = session.also_selected.iter().map(|pos| session.anchor_position(pos)).collect::<Vec<_>>();
        let selected_frame = saved.pointer("/identities/anchor/object").and_then(Value::as_u64);
        drop(session);
        let damage = self.session().import_changes(bytes).map_err(engine_error)?;
        if self.session.borrow().kdm().is_some_and(|kdm| kdm.received() != received) {
            let mut session = self.session.borrow_mut();
            session.also_selected = other.iter().filter_map(|anchor| session.resolve_position(anchor)).collect();
            session.body_return = body_return.as_ref().and_then(|anchor| session.resolve_position(anchor));
            session.column = column.and_then(|(mut column, anchors)| {
                column.segments =
                    anchors.into_iter().filter_map(|(a, b)| Some((session.resolve_position(&a)?, session.resolve_position(&b)?))).collect();
                column.sel = session.sel.clone();
                (!column.segments.is_empty()).then_some(column)
            });
            let table_gone = table.is_some_and(|anchor| {
                let followed = session.resolve_position(&anchor).is_some_and(|pos| self.table_tool.gesture.as_mut().is_some_and(|g| g.follow(pos)));
                if !followed {
                    self.table_tool.gesture = None;
                }
                !followed
            });
            if let Some(uid) = saved.pointer("/identities/math/object").and_then(Value::as_u64) {
                let at = session.doc.numbered().into_iter().find(|(_, o)| o.tool_uid().map(u64::from) == Some(uid)).map(|(pos, _)| pos);
                if let (Some(math), Some(at)) = (&mut session.math, at) {
                    math.at = at;
                } else {
                    session.math = None;
                }
            }
            let mut gesture_gone = false;
            for (pos, anchor) in gesture.as_mut().into_iter().flat_map(|g| g.positions()).zip(positions) {
                if let Some(next) = session.resolve_position(&anchor) {
                    *pos = next;
                } else {
                    gesture_gone = true;
                }
            }
            self.text_tool.gesture = gesture.filter(|_| !gesture_gone);
            let frame_gone = selected_frame.is_some_and(|uid| !session.doc.numbered().iter().any(|(_, o)| o.tool_uid().map(u64::from) == Some(uid)));
            drop(session);
            self.before_live_receive = Some(saved);
            let deleted = frame_gone
                || table_gone
                || selected.is_some_and(|id| self.session.borrow().kdm().is_some_and(|kdm| kdm.model().ids().find_block(&id).is_none()));
            if deleted {
                self.preedit = None;
                self.object_drag = None;
                self.cancel_table_gesture();
                self.cancel_text_gesture();
                let mut session = self.session();
                session.math = None;
                session.sel = kition_doc_engine::Selection::caret(session.sel.focus.clone());
                session.status = "Another editor removed the content you were editing.".into();
            } else if let Some((text, cursor)) = composing {
                self.set_preedit(&text, cursor);
            }
        }
        Ok(damage)
    }

    /// The document's KDM state as a snapshot, for a peer to open as a new KDM state of the same
    /// document ([`DocDocument::open`]'ing the saved bytes does not: `.docx` carries no
    /// KDM state).
    pub fn snapshot(&mut self) -> Result<Vec<u8>, String> {
        self.session().snapshot().map_err(engine_error)
    }

    /// Undoes the document's last local step on its KDM state. `done` is `false`, not an error,
    /// when there is nothing to undo.
    pub fn undo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.can_undo();
        if done {
            self.execute("edit.undo", json!({}))?;
        }
        Ok((done, if done { Damage::Full } else { Damage::None }))
    }

    pub fn redo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.can_redo();
        if done {
            self.execute("edit.redo", json!({}))?;
        }
        Ok((done, if done { Damage::Full } else { Damage::None }))
    }

    pub fn can_undo(&self) -> bool {
        self.session().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.session().can_redo()
    }

    /// Runs a command as `origin` (a person, an agent): the KDM state records it as theirs, and it
    /// undoes as that KDM state's own step. Contract 1's [`DocDocument::execute`](kition_kit::KitDocument::execute)
    /// is this with the local person.
    pub fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        // An agent calls each thing one way (`agent`): the forms it may not use are refused
        // first, naming the one to write; its ids are the ones the reads answer. So does a host's
        // step through the tools (`origin: "system"`), on a closed document and on an open one;
        // the editor's own commands have the editor's form alone.
        let agent = origin.kind == kition_kit::kdm::OriginKind::Agent
            || crate::agent::allowed(command) && kition_kit::dispatch::takes_listed_form(origin.kind);
        let params = if agent {
            // The kit's own check is an allow-list: an agent runs only what is offered to it.
            crate::agent::refuse_unoffered(command)?;
            let named = crate::agent::Named { on: self.context_named, selected: self.agent_selected.get() };
            crate::agent::check(&self.session.borrow().doc, command, &params, named)?;
            self.refuse_plain(command, &params)?;
            crate::agent::resolve(&self.session.borrow().doc, command, params)?
        } else {
            // A host's step and another person's are in the editor's form here, but not the own person's.
            if !kition_doc_engine::cmd::review::is_own_person(&self.session.borrow(), origin) {
                crate::comments::refuse_writer(command, &params)?;
            }
            params
        };
        self.refuse_unknown(command, &params)?;
        self.refuse_unstored_part(command, &params)?;
        let params = self.comment_named(command, params)?;
        self.clipboard_gate(command, &params, agent)?;
        let params = self.resolved(command, params);
        self.aim(command, &params)?;
        let selection = self.session.borrow().sel.clone();
        let marks = self.shown_marks();
        let scope = kition_kit::kdm::UndoScope::of(origin.kind);
        let paste = self.paste_start(command, &params, Some(scope.unwrap_or(kition_kit::kdm::UndoScope::Person)));
        let answer = self.on_clipboard_of(agent, |session| session.execute_as(command, &params, origin)).map_err(engine_error)?;
        self.note_paste(paste);
        self.selection_active |= self.session.borrow().sel != selection || matches!(command, "select.range" | "caret.set");
        self.note_inserted_chart(command, &params, &answer);
        // The origin is back to the session's own here: a call given another's drops its dialogs.
        if kition_kit::kdm::UndoScope::of(origin.kind) != Some(kition_kit::kdm::UndoScope::Person) {
            self.session().ui_requests.clear();
        }
        self.after_run(marks);
        if agent {
            if crate::agent::selects(command) {
                self.agent_selected.set(true);
            }
            return Ok(crate::agent::answer(&self.session.borrow().doc, command, answer));
        }
        Ok(answer)
    }

    /// The call of a comment command as the engine takes it ([`crate::comments::to_engine`]). The ids
    /// of comments and of an anchor's paragraphs are those of the KDM state's objects, so there is one
    /// first.
    pub(crate) fn comment_named(&self, command: &str, params: Value) -> Result<Value, String> {
        let by_object = matches!(command, "comment.edit" | "comment.delete")
            || matches!(command, "comment.add" | "comment.move") && params.get("anchor").is_some_and(Value::is_object);
        if by_object {
            self.session().hold_comments().map_err(engine_error)?;
        }
        crate::comments::to_engine(&self.session.borrow(), command, params)
    }

    /// The blobs a change needs: none, an empty bundle. A picture or a kept package part is a
    /// reference to an asset the host keeps (`kition-asset:<sha256>`), and every KDM state reads the
    /// bytes by hash from the host ([`DocDocument::add_asset`]).
    pub fn blobs(&mut self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    /// Takes a peer's blobs: changes carry none, so only an empty bundle is accepted.
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), String> {
        check_no_blobs(bytes)
    }

    /// The blobs newly needed since `since`: none, an empty bundle (see [`DocDocument::blobs`]).
    pub fn blobs_since(&mut self, _since: &[u8]) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    /// Every asset the document names, `[{"ref", "mime"}]` sorted by reference: its pictures and
    /// the package parts it keeps verbatim, as the KDM state names them (`kition-asset:<sha256>`).
    /// The editor keeps each in the host's store (`asset.put`, with [`DocDocument::asset_bytes`])
    /// so other KDM states and later sessions read them from there.
    pub fn assets(&self) -> Value {
        let session = self.session.borrow();
        let doc = &session.doc;
        let mut cache = self.asset_hashes.borrow_mut();
        let mut out = std::collections::BTreeMap::new();
        let mut kept = Vec::new();
        let named = doc
            .media
            .iter()
            .map(|(key, bytes)| (kdm_model::media_mime(key), bytes))
            .chain(doc.passthrough.values().map(|bytes| ("application/octet-stream", bytes)));
        for (mime, bytes) in named {
            if bytes.is_empty() {
                continue;
            }
            let hash = match cache.iter().find(|(held, _)| Arc::ptr_eq(held, bytes)) {
                Some((_, hash)) => hash.clone(),
                None => kition_kit::session::sha256_hex(bytes),
            };
            kept.push((bytes.clone(), hash.clone()));
            out.entry(kdm_model::kition_kit::kdm::asset::asset_ref(&hash)).or_insert(mime);
        }
        *cache = kept;
        Value::Array(out.into_iter().map(|(reference, mime)| json!({ "ref": reference, "mime": mime })).collect())
    }

    /// The bytes of the asset `reference` names, when the document holds them (empty otherwise).
    pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
        let Some(hash) = kdm_model::kition_kit::kdm::asset::asset_hash_of(reference) else { return Vec::new() };
        let session = self.session.borrow();
        let doc = &session.doc;
        doc.media
            .values()
            .chain(doc.passthrough.values())
            .find(|bytes| !bytes.is_empty() && kition_kit::session::sha256_hex(bytes) == hash)
            .map(|bytes| bytes.to_vec())
            .unwrap_or_default()
    }

    /// The references of the assets the KDM state names whose bytes the engine was not given (a
    /// picture a collaborator inserted, a document opened from its content): the editor reads
    /// them from the host's store and hands them over ([`DocDocument::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.session.borrow().wanted_assets().iter().map(|hash| kdm_model::kition_kit::kdm::asset::asset_ref(hash)).collect()
    }

    /// Gives the engine the bytes of the asset `reference` names, read from the host's store; not
    /// an edit. Answers whether the document now shows them (it was waiting for them). Bytes that
    /// do not hash to the reference are refused.
    pub fn add_asset(&mut self, reference: &str, bytes: &[u8]) -> Result<bool, String> {
        let hash = kdm_model::kition_kit::kdm::asset::asset_hash_of(reference)
            .ok_or_else(|| format!("invalid-params: {reference:?} is not a kition-asset:<sha256> reference"))?
            .to_owned();
        if kition_kit::session::sha256_hex(bytes) != hash {
            return Err(format!("invalid-params: the bytes do not hash to {hash}"));
        }
        let wanted = self.session.borrow().wanted_assets().contains(&hash);
        if !wanted {
            return Ok(false);
        }
        let mut blobs = MemoryBlobs::default();
        blobs.0.insert(hash, Arc::from(bytes));
        self.session().add_blobs(&blobs).map_err(engine_error)?;
        Ok(true)
    }

    /// The replicated state, the KDM state made first if there is none yet.
    fn replicated_state(&mut self) -> Result<Value, String> {
        self.session().version().map_err(engine_error)?;
        let session = self.session();
        let kdm = session.kdm().ok_or("the document has no KDM state")?;
        kdm.kdm_state().state_json().map_err(engine_error)
    }

    /// Takes a draft's changes (from a KDM state forked from this one) in as one undo step of the
    /// person (`mergeChanges`, as `kition-sdk`'s `export_kit_session!` answers it): the engine's
    /// document follows, and one Undo takes the whole draft back. Add the draft's blobs first.
    /// Answers `{"damage", "summary", "scope"}`, `summary` the `StateDiff` of the replicated state
    /// before and after, `scope` the undo scope the merge's step went to (`"person"`, also for an
    /// agent's draft, or `null` for none). A refused merge changes nothing and fails with the KDM's
    /// message.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<Value, String> {
        let before = self.replicated_state()?;
        let (scope, damage) = self.session().merge_changes(bytes, origin).map_err(engine_error)?;
        let after = self.replicated_state()?;
        Ok(json!({
            "damage": damage,
            "summary": kition_kit::kdm::diff::diff_states(&before, &after).to_json(),
            "scope": scope.map(kition_kit::kdm::UndoScope::as_str),
        }))
    }

    /// What merging a draft's changes would change in the document now, as `StateDiff` JSON;
    /// nothing changes. Refuses what [`DocDocument::merge_changes`] refuses.
    pub fn compare_changes(&self, bytes: &[u8]) -> Result<Value, String> {
        let session = self.session();
        let kdm = session.kdm().ok_or("the document has no KDM state, so no draft of it")?;
        let before = kdm.kdm_state().state_json().map_err(engine_error)?;
        let after = kdm.merged_state(bytes).map_err(engine_error)?;
        Ok(kition_kit::kdm::diff::diff_states(&before, &after).to_json())
    }

    /// Writes the state a snapshot holds (a checkpoint of this document, the Kit UI protocol's
    /// `kdm_state/restore`) over the document by object id, as one undo step of `origin`'s scope:
    /// the engine's document follows. Add the blobs it references first. Nothing changes when the
    /// states are equal; another document's snapshot is refused.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage, String> {
        self.session().restore_state(snapshot, origin).map_err(engine_error)
    }

    /// An agent's reply (JSON text) with every object id it holds as a value or a key named as
    /// the tool interface names it (its tool id, KitObjectModel OM9); unchanged without a KDM state,
    /// when the schema declares no tool ids, or when it names no object. The editor sends every
    /// `ai/inspect`, `document/check` and `ai/run` reply through it, so the tool ids are read at the
    /// objects the reply names alone (`ToolIds::show_reply`), not for the whole document.
    pub fn model_reply(&self, value: &str) -> Result<String, String> {
        let value: Value = serde_json::from_str(value).map_err(|error| format!("the reply is not JSON: {error}"))?;
        let session = self.session();
        let Some(kdm) = session.kdm() else { return Ok(value.to_string()) };
        Ok(kition_kit::kdm::tool_ids::ToolIds::show_reply(kdm.kdm_state(), &value).to_string())
    }

    /// What changed since the version `since` (empty bytes: since the KDM state began), a receipt as
    /// `kition-sdk`'s `changesSince` answers it: `{"changes": StateDiff}`, or `{"changes": null,
    /// "unavailable": "<why>"}` when the kdm_state's log does not hold `since` (or there is no
    /// KDM state yet).
    pub fn changes_since(&self, since: &[u8]) -> Value {
        let session = self.session();
        let Some(kdm) = session.kdm() else { return json!({ "changes": null, "unavailable": "the document has no KDM state yet" }) };
        let kdm_state = kdm.kdm_state();
        let since = if since.is_empty() { Ok(Version::empty()) } else { Version::decode(since) };
        match since.and_then(|since| kdm_state.changes_since(&since)) {
            Ok(changes) => json!({ "changes": changes.to_recorded_json(kdm_state.schema()) }),
            Err(error) => json!({ "changes": null, "unavailable": error.to_string() }),
        }
    }

    /// How many times the document left its KDM state because it refused a write or an undo (a
    /// document it cannot hold, or a bug). The document keeps working, undoing from its own
    /// history; the next shared edit makes a fresh KDM state, which collaborators must resync (its
    /// full [`DocDocument::snapshot`]). Hosts watch this.
    pub fn kdm_resets(&self) -> u32 {
        u32::try_from(self.session().kdm_resets()).unwrap_or(u32::MAX)
    }
}

/// The KDM state a file of this kit embeds (`file.identity` and `file.fork`, Kit Process Protocol
/// section 5.6): a `.kdoc` holds it (its content); `None` for any other file (a `.docx` carries no
/// Kition identity, document-data A1; an empty file). The KDM state is the KDM content
/// (`KdmState::content_snapshot`).
pub fn embedded_kdm_state(file: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if file.is_empty() || !kdm_model::kdoc::is_kdoc(file) {
        return Ok(None);
    }
    // Kition Doc's own file holds the content itself.
    kdm_model::kdoc::read(file).map(|read| Some(read.content)).map_err(engine_error)
}

/// `file` (a `.kdoc`) carrying the document `snapshot` (KDM content) instead (`file.fork`). Only a
/// `.kdoc` embeds a KDM state; any other file is refused.
pub fn replace_kdm_state(file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, String> {
    if !kdm_model::kdoc::is_kdoc(file) {
        return Err("only a .kdoc embeds a KDM state: this file carries no document identity".into());
    }
    kdm_model::kdoc::replace_kdm_state(file, snapshot).map_err(engine_error)
}

/// A document's changes carry no blobs: an empty bundle is fine, anything else is refused.
fn check_no_blobs(blobs: &[u8]) -> Result<(), String> {
    if blobs.is_empty() {
        Ok(())
    } else {
        Err("a document's changes carry no blobs (pictures are the host's assets); the bundle must be empty".into())
    }
}

/// The comments as a `mirror` comments part matches them (Kit UI protocol UI-R8): by the id
/// `comment.list` gives (`comment:<object id>`; a comment read from a `.docx` is made under an
/// object id its durable id gives, so the same file read again names it the same). The file holds
/// the comments; the part gives back only the authors' and mentioned people's user ids, which a
/// `.docx` holds no place for.
impl kition_kit::comments::OwnComments for DocDocument {
    fn comment_list(&self) -> kition_kit::session::Result<Value> {
        Ok(kition_doc_engine::cmd::review::comments_listed(&self.session.borrow()))
    }

    fn restore_comments(&mut self, restorations: &[kition_kit::comments::Restoration]) -> kition_kit::session::Result<()> {
        let by_id: std::collections::HashMap<u32, &kition_kit::comments::Restoration> = {
            let session = self.session.borrow();
            restorations
                .iter()
                .filter_map(|restored| kition_doc_engine::cmd::review::comment_by_key(&session, &restored.id).map(|id| (id, restored)))
                .collect()
        };
        self.session().restore_comments(|doc| {
            let mut changed = false;
            for (id, comment) in doc.comments.iter_mut() {
                let Some(restored) = by_id.get(id) else { continue };
                if let Some(author) = restored.author.as_ref().filter(|author| **author != comment.author_id) {
                    comment.author_id = author.clone();
                    changed = true;
                }
                if let Some(mentions) = &restored.mentions {
                    let mentions: Vec<kition_doc_engine::doc::Mention> = mentions
                        .iter()
                        .map(|mention| kition_doc_engine::doc::Mention {
                            person: mention.person.clone(),
                            name: mention.name.clone(),
                            start: u32::try_from(mention.start).unwrap_or(u32::MAX),
                            length: u32::try_from(mention.length).unwrap_or(u32::MAX),
                        })
                        .collect();
                    if mentions != comment.mentions {
                        comment.mentions = mentions;
                        changed = true;
                    }
                }
            }
            changed
        });
        Ok(())
    }
}

impl kition_kit::comments::CommentMembers for DocDocument {
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Value, String> {
        use kition_kit::comments::{OwnComments, Restoration, restorations};

        // Every comment an object of the KDM state first: the part names them by their objects' ids.
        self.session().hold_comments().map_err(engine_error)?;
        let edits = restorations(&self.comment_list().map_err(engine_error)?, part).map_err(engine_error)?;
        let mut edits: std::collections::HashMap<_, _> = edits.into_iter().map(|edit| (edit.id.clone(), edit)).collect();
        // An unnamed writer's id is also the name in the file. The two lists
        // show the same author even when the file has lost the principal.
        {
            let session = self.session.borrow();
            for written in part.threads.iter().flat_map(|t| &t.comments).filter(|c| c.name.is_none() && !c.author.is_empty()) {
                let Some(id) = kition_doc_engine::cmd::review::comment_by_key(&session, &written.id) else { continue };
                if session.doc.comments.get(&id).is_some_and(|c| c.author_id.is_empty() && c.author == written.author) {
                    let edit = edits.entry(written.id.clone()).or_insert_with_key(|id| Restoration { id: id.clone(), author: None, mentions: None });
                    edit.author = Some(written.author.clone());
                }
            }
        }
        if edits.is_empty() {
            return serde_json::to_value(Damage::None).map_err(engine_error);
        }
        self.restore_comments(&edits.into_values().collect::<Vec<_>>()).map_err(engine_error)?;
        serde_json::to_value(Damage::Full).map_err(engine_error)
    }

    /// `edit`: no limit beyond the engine's own; `comment`: only comments are written, and only
    /// one's own changed ([`DocDocument::set_comment_only`]); `view`: no comment is written either.
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        use kition_kit::comments::Role;
        let mut session = self.session();
        session.set_comment_only(role != Role::Edit);
        session.set_comment_view(role == Role::View);
    }

    /// The person's display name: a comment read from the `.docx` under that name is theirs.
    fn set_comment_name(&mut self, name: &str) {
        self.session().set_comment_name(name);
    }
}

/// The object model (`KitObjectModel 1.0`) over the document's change exchange: `kition-doc` serves
/// `model.describe` and `model.batch` headless through `kition_kit::session::model::Exchange`,
/// and `model.open`, `model.import` and `model.export` with the media the changes reference.
impl kition_kit::session::model::KdmStatePort for DocDocument {
    fn model_schema(&self) -> std::sync::Arc<kition_kit::kdm::Schema> {
        <kdm_model::DocModel as kition_kit::session::KitModel>::schema()
    }

    fn model_export(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        self.export_changes(since)
    }

    fn model_import(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.import_changes(bytes).map(|_| ())
    }

    fn model_command(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        self.execute_as(command, params, origin)
    }

    fn model_commands(&self) -> Vec<kition_kit::KitCommand> {
        self.commands()
    }

    /// A headless host keeps no asset store, so its bundle carries the bytes of the assets the
    /// changes reference ([`encode_assets`]); the engine takes them as it takes the host's.
    fn model_add_blobs(&mut self, blobs: &[u8]) -> Result<(), String> {
        let blobs = decode_assets(blobs)?;
        if blobs.0.is_empty() {
            return Ok(());
        }
        self.session().add_blobs(&blobs).map_err(engine_error)
    }

    /// The bytes of every asset the KDM state's current state references, for a headless host that
    /// keeps no asset store: whatever `since` held, a KDM state opened from the changes alone (an
    /// agent's draft) shows its pictures.
    fn model_blobs_since(&mut self, _since: &[u8]) -> Result<Vec<u8>, String> {
        let session = self.session();
        let Some(kdm) = session.kdm() else { return Ok(Vec::new()) };
        let held = kdm.blobs();
        let mut assets = MemoryBlobs::default();
        for hash in kdm.assets() {
            let bytes = held.0.get(&hash).cloned().or_else(|| kdm_model::document_blobs(&session.doc).0.remove(&hash));
            if let Some(bytes) = bytes {
                assets.0.insert(hash, bytes);
            }
        }
        Ok(encode_assets(&assets))
    }

    /// A document with no file yet (an agent's headless draft, a server's headless kit opening a
    /// sync room): the KDM state alone, failing rather than falling back to an empty document.
    fn model_open_kdm_state(name: &str, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        let assets = decode_assets(blobs)?;
        let (session, _) = restore_with(name, &[], snapshot, assets, false)?;
        let doc = Self::from_session(session).named(name);
        doc.left_out.borrow_mut().host_keeps = true;
        Ok(doc)
    }
}

/// Encodes asset bytes for a headless host ([`kition_kit::session::model::KdmStatePort`]):
/// `(64-byte ASCII-hex sha256, u64 LE length, bytes) * N`, in hash order.
fn encode_assets(assets: &MemoryBlobs) -> Vec<u8> {
    let mut sorted: Vec<_> = assets.0.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = Vec::new();
    for (hash, data) in sorted {
        out.extend_from_slice(hash.as_bytes());
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// Reverses [`encode_assets`], checking every hash against its bytes; truncated, malformed or
/// mislabelled input is an error, never a panic.
fn decode_assets(bytes: &[u8]) -> Result<MemoryBlobs, String> {
    let mut assets = MemoryBlobs::default();
    let mut i = 0usize;
    while i < bytes.len() {
        let hash_end = i.checked_add(64).ok_or("asset bundle: overflow")?;
        let hash = bytes.get(i..hash_end).ok_or("truncated asset bundle: hash")?;
        let hash = std::str::from_utf8(hash).map_err(|_| "asset bundle: hash is not ASCII".to_owned())?.to_owned();
        let len_end = hash_end.checked_add(8).ok_or("asset bundle: overflow")?;
        let len_bytes: [u8; 8] =
            bytes.get(hash_end..len_end).ok_or("truncated asset bundle: length")?.try_into().map_err(|_| "asset bundle: length".to_owned())?;
        let len = usize::try_from(u64::from_le_bytes(len_bytes)).map_err(|_| "asset bundle: length too large".to_owned())?;
        let data_end = len_end.checked_add(len).ok_or("asset bundle: overflow")?;
        let data = bytes.get(len_end..data_end).ok_or("truncated asset bundle: data")?;
        if kition_kit::session::sha256_hex(data) != hash {
            return Err(format!("asset bundle: the bytes do not hash to {hash}"));
        }
        assets.0.insert(hash, Arc::from(data));
        i = data_end;
    }
    Ok(assets)
}

/// A session with the document `snapshot` holds (and `bytes` on top, when given), saved to `name`.
/// `file_unchanged`: `bytes` are as they were when the KDM state was stored, so the KDM state's
/// comments stay ([`kition_doc_engine::Session::open_named_with_kdm_state_keeping`]). With the
/// session, whether the document is the file's content (not when the KDM state holds more).
fn restore(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<(Session, bool), String> {
    check_no_blobs(blobs)?;
    restore_with(name, bytes, snapshot, MemoryBlobs::default(), file_unchanged)
}

/// [`restore`] with the asset bytes the engine is given up front.
fn restore_with(name: &str, bytes: &[u8], snapshot: &[u8], blobs: MemoryBlobs, file_unchanged: bool) -> Result<(Session, bool), String> {
    let mut session = crate::files::session(kition_doc_engine::doc::Document::new());
    let is_file = session.open_named_with_kdm_state_keeping(name, bytes, snapshot, blobs, file_unchanged).map_err(engine_error)?;
    // The new document is the active one, as after `open`, and is saved to `name`.
    session.path = Some(std::path::PathBuf::from(name));
    Ok((session, is_file))
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;
    use serde_json::json;

    use super::*;

    fn fixture() -> Vec<u8> {
        let mut doc = DocDocument::create("Document.docx", 0, 0).unwrap();
        doc.execute("text.insert", json!({ "text": "Hello world" })).unwrap();
        doc.save(None).unwrap()
    }

    fn extra_edit(doc: &mut DocDocument) {
        doc.execute("text.insert", json!({ "text": " and more" })).unwrap();
        doc.execute("format.bold", json!({})).unwrap();
    }

    #[test]
    fn version_and_snapshot_force_a_kdm_state_lazily() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        assert!(!doc.has_kdm_state(), "opening a .docx plainly makes no KDM state");
        let version = doc.version().unwrap();
        assert!(doc.has_kdm_state());
        assert_eq!(doc.version().unwrap(), version, "asking twice makes no further KDM state");
        let snap = doc.snapshot().unwrap();
        assert!(!snap.is_empty());
    }

    #[test]
    fn undo_redo_report_done_and_damage() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        assert!(!doc.can_undo());
        doc.execute("text.insert", json!({ "text": "more text" })).unwrap();
        assert!(doc.can_undo());
        let (done, damage) = doc.undo().unwrap();
        assert!(done);
        assert_ne!(damage, Damage::None);
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        let (done, _) = doc.redo().unwrap();
        assert!(done);
        // Undoing with nothing to undo is a normal `false`, not an error.
        doc.undo().unwrap();
        let (done, damage) = doc.undo().unwrap();
        assert!(!done);
        assert_eq!(damage, Damage::None);
    }

    #[test]
    fn execute_as_records_the_given_origin() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let origin = Origin::person("user:agent-1");
        doc.execute_as("text.insert", json!({ "text": "agent text" }), &origin).unwrap();
        assert!(doc.can_undo());
    }

    /// `docId` is `None` before any KDM state exists, and the KDM state's own id (not the file's
    /// `name`, and stable across a save/reopen with that same KDM state) once one does.
    #[test]
    fn doc_id_is_none_until_a_kdm_state_exists_then_the_kdm_states_own_id() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        assert_eq!(doc.doc_id(), None, "no KDM state yet");
        doc.version().unwrap(); // makes the KDM state lazily
        let id = doc.doc_id().unwrap_or_else(|| panic!("doc_id should be set once a KDM state exists"));
        assert!(!id.is_empty());
        assert_eq!(doc.doc_id().as_deref(), Some(id.as_str()), "stable across further asks");

        let bytes = doc.save(None).unwrap();
        let snapshot = doc.snapshot().unwrap();
        let blobs = doc.blobs().unwrap();
        let reopened = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        assert_eq!(reopened.doc_id(), Some(id), "the reopened KDM state keeps the same document id");
    }

    #[test]
    fn a_reread_keeps_comment_ids_without_trusting_a_name_alone() {
        use kition_kit::comments::CommentMembers;

        let name = "Document.docx";
        let mut doc = DocDocument::open(name, &fixture()).unwrap();
        doc.set_comment_identity("user:cy", "Cy");
        doc.execute("edit.selectAll", json!({})).unwrap();
        let mention = json!([{ "person": "user:ann", "name": "Ann", "start": 4, "length": 4 }]);
        let thread = doc.execute("comment.add", json!({ "body": "Ask @Ann", "mentions": mention })).unwrap();
        let agent = Origin::agent("person:local");
        let reply = doc.execute_as("comment.reply", json!({ "id": thread["id"], "body": "On it" }), &agent).unwrap();
        let edit = json!({ "id": reply["id"], "body": "Done" });
        let threads = doc.execute("comment.list", json!({})).unwrap();
        let part = json!({ "format": "kition-comments/1", "role": "mirror", "file": { "sha256": "0".repeat(64) }, "threads": threads });
        let part = kition_kit::kdm::comments_part::parse(part.to_string().as_bytes()).unwrap();
        let bytes = doc.save(None).unwrap();
        doc.mark_saved();
        let snapshot = doc.snapshot().unwrap();
        let mut outside = DocDocument::open(name, &bytes).unwrap();
        assert!(outside.execute_as("comment.edit", edit.clone(), &agent).unwrap_err().contains("somebody else's"));
        outside.execute("text.insert", json!({ "text": "New " })).unwrap();
        let changed = outside.save(None).unwrap();
        outside.reconcile_comments(&part).unwrap();
        outside.execute_as("comment.edit", edit.clone(), &agent).unwrap();
        let mut fresh = DocDocument::open(name, &changed).unwrap();
        fresh.carry_kdm_state_objects(&doc).unwrap();
        assert!(!fresh.dirty() && !fresh.can_undo());
        assert!(doc.reconcile_reread(&fresh).unwrap());
        let mut reopened = DocDocument::open_with_kdm_state(name, &changed, &snapshot, &[]).unwrap();
        for current in [&mut doc, &mut reopened] {
            let listed = current.execute("comment.list", json!({})).unwrap();
            let comments = &listed[0]["comments"];
            assert_eq!(comments[0]["author"], "user:cy");
            assert_eq!(comments[0]["mentions"][0]["person"], "user:ann");
            assert_eq!(comments[1]["author"], "agent:local");
            assert!(comments[1].get("name").is_none());
            assert!(!current.session.borrow().doc.passthrough.contains_key("word/people.xml"));
            current.execute_as("comment.edit", edit.clone(), &agent).unwrap();
        }
    }

    #[test]
    fn a_new_author_or_a_reused_comment_number_gets_no_old_id() {
        let name = "Document.docx";
        let mut doc = DocDocument::open(name, &fixture()).unwrap();
        doc.set_comment_identity("user:cy", "Cy");
        doc.execute("comment.add", json!({ "body": "First" })).unwrap();
        let bytes = doc.save(None).unwrap();
        for renamed in [true, false] {
            let mut read = DocDocument::open(name, &bytes).unwrap();
            {
                let mut session = read.session();
                let comment = session.doc.comments.values_mut().next().unwrap();
                if renamed {
                    comment.author = "Ann".into();
                } else {
                    comment.durable_id = format!("{:08X}", u32::from_str_radix(&comment.durable_id, 16).unwrap() ^ 1);
                }
            }
            read.carry_kdm_state_objects(&doc).unwrap();
            assert!(read.session.borrow().doc.comments.values().next().unwrap().author_id.is_empty());
        }
    }

    /// A `.docx` opened alone names its comments' authors and mentioned people by name only; the
    /// `mirror` comments part stored with it gives their user ids back by comment id, the mentions
    /// only while the body is the part's. Nothing is made or deleted, and no undo takes it back.
    #[test]
    fn a_mirror_comments_part_gives_back_the_user_ids_the_docx_has_no_place_for() {
        use kition_kit::comments::CommentMembers;
        let mut doc = DocDocument::create("Document.docx", 0, 0).unwrap();
        doc.set_comment_identity("user:cy", "Cy");
        doc.execute("text.insert", json!({ "text": "Hello world" })).unwrap();
        doc.execute("edit.selectAll", json!({})).unwrap();
        let mention = json!([{ "person": "user:ann", "name": "Ann", "start": 4, "length": 4 }]);
        doc.execute("comment.add", json!({ "body": "Ask @Ann", "mentions": mention })).unwrap();
        doc.execute("comment.add", json!({ "body": "Ask @Ann again", "mentions": mention })).unwrap();
        let threads = doc.execute("comment.list", json!({})).unwrap();
        let bytes = doc.save(None).unwrap();
        let part = json!({ "format": "kition-comments/1", "role": "mirror", "file": { "sha256": "0".repeat(64) }, "threads": threads });
        let part = kition_kit::kdm::comments_part::parse(part.to_string().as_bytes()).unwrap();

        let mut again = DocDocument::open("Document.docx", &bytes).unwrap();
        // The second comment's body changed since the part was taken: it keeps its mention by name
        // (an edit gives the mentions it keeps).
        let second = again.execute("comment.list", json!({})).unwrap()[1]["id"].clone();
        let by_name = json!([{ "person": "Ann", "name": "Ann", "start": 4, "length": 4 }]);
        again.execute("comment.edit", json!({ "id": second, "body": "Ask @Ann later", "mentions": by_name })).unwrap();
        let comments = |doc: &mut DocDocument| -> Vec<Value> {
            let listed = doc.execute("comment.list", json!({})).unwrap();
            listed.as_array().unwrap().iter().map(|thread| thread["comments"][0].clone()).collect()
        };
        let before = comments(&mut again);
        assert_eq!(before[0]["author"], "Cy", "the file names the author only");
        assert_eq!(before[0]["mentions"][0]["person"], "Ann", "the file names the mentioned person only");

        again.reconcile_comments(&part).unwrap();
        let after = comments(&mut again);
        assert_eq!(after.len(), 2, "a mirror part makes and deletes nothing");
        assert_eq!(after[0]["author"], "user:cy");
        assert_eq!(after[0]["name"], "Cy");
        assert_eq!(after[0]["mentions"][0]["person"], "user:ann");
        assert_eq!(after[1]["mentions"][0]["person"], "Ann", "a changed body keeps its mentions as they are");
        // A second time there is nothing left to give back.
        let none = json!(serde_json::to_value(Damage::None).unwrap());
        assert_eq!(again.reconcile_comments(&part).unwrap(), none);
        // Undo takes back the edit of the second comment, not the ids given back.
        again.execute("edit.undo", json!({})).unwrap();
        assert_eq!(comments(&mut again)[0]["author"], "user:cy");
        assert_eq!(comments(&mut again)[1]["author"], "user:cy");
        // Its body is the part's again, so the part gives back its mention too, and then nothing.
        assert_ne!(again.reconcile_comments(&part).unwrap(), none);
        assert_eq!(comments(&mut again)[1]["mentions"][0]["person"], "user:ann");
        assert_eq!(again.reconcile_comments(&part).unwrap(), none);
    }

    /// With no file yet (empty bytes), the KDM state alone opens: a peer's full change export
    /// becomes the same document, same identity, and it saves as a new `.docx`.
    #[test]
    fn a_kdm_state_opens_without_a_file() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let changes = a.export_changes(&[]).unwrap();
        let mut b = DocDocument::open_with_kdm_state("Shared.docx", &[], &changes, &a.blobs().unwrap()).unwrap();
        assert_eq!(b.doc_id(), a.doc_id());
        assert_eq!(b.version().unwrap(), a.version().unwrap());
        assert!(!b.dirty());
        assert!(DocDocument::open("Shared.docx", &b.save(None).unwrap()).is_ok());
        assert!(DocDocument::open_with_kdm_state("Shared.docx", &[], b"not a KDM state", &[]).is_err());
    }

    /// Changes carry no blobs: the bundles are empty, and a bundle with bytes is refused.
    #[test]
    fn the_blob_bundles_are_empty_and_bytes_are_refused() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        assert!(a.blobs().unwrap().is_empty());
        assert!(a.blobs_since(&[]).unwrap().is_empty());
        assert!(a.add_blobs(&[]).is_ok());
        assert!(a.add_blobs(&[1, 2, 3]).is_err());
        assert!(DocDocument::open_with_kdm_state("Document.docx", &[], &a.export_changes(&[]).unwrap(), &[1]).is_err());
    }

    /// A `.docx` saved with its KDM state reopens as that KDM state: same version, same rendered
    /// pixels, not dirty, and it takes new edits (which undo) at once.
    #[test]
    fn a_document_reopens_with_its_stored_kdm_state() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        let version = a.version().unwrap();

        let mut b = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        assert!(b.has_kdm_state());
        assert_eq!(b.version().unwrap(), version);
        assert_eq!(b.render(0.0, 0.0, 1.0, b.width(), b.height()).unwrap(), a.render(0.0, 0.0, 1.0, a.width(), a.height()).unwrap());
        assert!(!b.dirty());
        assert!(!b.can_undo());
        extra_edit(&mut b);
        assert!(b.dirty());
        assert_ne!(b.version().unwrap(), version);
        assert!(b.undo().unwrap().0);
        assert!(DocDocument::open("Document.docx", &b.save(None).unwrap()).is_ok(), "it still saves as .docx");
    }

    /// A host saves the way Kit UI does (`save`, then `snapshot` and `blobs`, then `mark_saved`):
    /// the save's stamp (modified time, revision) is in the file but is no edit of the KDM state,
    /// so the version stays, and the file reopens with its stored KDM state as that version.
    #[test]
    fn a_save_stamps_the_file_and_leaves_the_kdm_state_alone() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let revision = a.session().doc.properties.revision;
        let before = a.version().unwrap();
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        a.mark_saved();
        assert!(!a.dirty());
        assert_eq!(a.version().unwrap(), before, "saving is not an edit of the KDM state");

        let plain = DocDocument::open("Document.docx", &bytes).unwrap();
        assert_eq!(plain.session().doc.properties.revision, revision.saturating_add(1), "the file carries its save's stamp");
        assert!(!plain.session().doc.properties.modified.is_empty());
        let mut b = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        assert_eq!(b.version().unwrap(), before, "the file reopens as its stored KDM state, stamp and all");
        assert!(!b.dirty());
    }

    /// Saving with nothing new writes the same bytes (Kition One saw a second Save write a
    /// version differing only in `dcterms:modified`): after a save, after opening the file
    /// plainly or with its stored KDM state. An edit stamps the next save.
    #[test]
    fn saving_with_nothing_new_writes_the_same_bytes() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        a.mark_saved();
        assert_eq!(a.save(None).unwrap(), bytes, "saving again with nothing new");

        let plain = DocDocument::open("Document.docx", &bytes).unwrap();
        assert_eq!(plain.save(None).unwrap(), bytes, "the file opened plainly saves as it was");
        let mut b = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        let version = b.version().unwrap();
        assert_eq!(b.save(None).unwrap(), bytes, "the file opened with its KDM state saves as it was");
        assert_eq!(b.version().unwrap(), version);

        let revision = DocDocument::open("Document.docx", &bytes).unwrap().session().doc.properties.revision;
        extra_edit(&mut b);
        let edited = b.save(None).unwrap();
        assert_ne!(edited, bytes);
        let stamped = DocDocument::open("Document.docx", &edited).unwrap();
        assert_eq!(stamped.session().doc.properties.revision, revision.saturating_add(1), "an edit stamps the next save");
        assert_eq!(b.save(None).unwrap(), edited);
    }

    /// An unchanged document reopened with its stored KDM state keeps every object id and saves
    /// the same bytes.
    #[test]
    fn reopening_with_the_stored_kdm_state_keeps_every_object_id() {
        use kition_kit::kdm::{ActorId, KdmState};
        use kition_kit::session::KitModel;
        let ids = |doc: &mut DocDocument| -> Vec<String> {
            let kdm_state = KdmState::load(kdm_model::DocModel::schema(), &doc.snapshot().unwrap(), ActorId::random()).unwrap();
            kdm_state.state_json().unwrap()["objects"].as_object().map(|objects| objects.keys().cloned().collect()).unwrap_or_default()
        };
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        let before = ids(&mut a);
        assert!(before.len() > 1, "the document's objects: {before:?}");
        let mut b = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        assert_eq!(ids(&mut b), before, "the same object ids after reopening");
        assert_eq!(b.save(None).unwrap(), bytes, "and the same bytes when saved unchanged");
        let mut c = DocDocument::open_with_kdm_state("Document.docx", &b.save(None).unwrap(), &b.snapshot().unwrap(), &b.blobs().unwrap()).unwrap();
        assert_eq!(ids(&mut c), before, "and again after a second reopening");
    }

    /// A damaged (or missing) stored KDM state never stops the file from opening: it opens plainly,
    /// never as a blank document.
    #[test]
    fn a_damaged_stored_kdm_state_opens_the_file_plainly() {
        let bytes = fixture();
        let a = DocDocument::open("Document.docx", &bytes).unwrap();
        for (snapshot, blobs) in [(&b"not a snapshot"[..], &[][..]), (&[][..], &[1u8, 2, 3][..])] {
            let doc = DocDocument::open_with_kdm_state("Document.docx", &bytes, snapshot, blobs).unwrap();
            assert_eq!((doc.width(), doc.height()), (a.width(), a.height()));
            assert!(!doc.has_kdm_state(), "the file opened plainly");
        }
        assert!(DocDocument::open_with_kdm_state("Document.docx", b"not a word document", b"not a snapshot", &[]).is_err());
    }

    /// `a` saves with its KDM state; `b` opens with it, so both start from the same KDM state
    /// identity. `a` edits further;
    /// `b.importChanges(a.exportChanges(b.version()))` converges `b` to the same replicated
    /// state as `a`, through the public SDK surface alone.
    #[test]
    fn two_documents_converge_through_export_and_import_changes() {
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let snapshot = a.snapshot().unwrap();
        let blobs = a.blobs().unwrap();

        let mut b = DocDocument::open_with_kdm_state("Document.docx", &bytes, &snapshot, &blobs).unwrap();
        assert_eq!(b.version().unwrap(), a.version().unwrap(), "b starts from a's own KDM state");

        a.execute("text.insert", json!({ "text": " even more" })).unwrap();

        let since = b.version().unwrap();
        let changes = a.export_changes(&since).unwrap();
        b.add_blobs(&a.blobs().unwrap()).unwrap();
        b.import_changes(&changes).unwrap();

        assert_eq!(a.version().unwrap(), b.version().unwrap());
        assert_eq!(
            a.render(0.0, 0.0, 1.0, a.width(), a.height()).unwrap(),
            b.render(0.0, 0.0, 1.0, b.width(), b.height()).unwrap(),
            "converged KDM states render the same document"
        );
    }

    /// Changes from a newer build that raised the document's minimum schema version (rule M20)
    /// are refused with an error the host can show as is, and change nothing.
    #[test]
    fn changes_needing_a_newer_schema_are_refused_with_a_clear_error() {
        use kition_kit::kdm::{ActorId, KdmState, Origin, Schema};
        let mut a = DocDocument::open("Document.docx", &fixture()).unwrap();
        let snapshot = a.snapshot().unwrap();
        let mut schema: Value = serde_json::from_str(include_str!("../../../crates/kdm/kdm-model/model/schema.json")).unwrap();
        let (ours, next) = (kdm_model::SCHEMA_VERSION, kdm_model::SCHEMA_VERSION + 1);
        schema["schemaVersion"] = json!(next);
        let schema = std::sync::Arc::new(Schema::parse(&schema.to_string()).unwrap());
        let mut newer = KdmState::load(schema, &snapshot, ActorId::random()).unwrap();
        assert!(newer.transact(&Origin::system("migrate"), |tx| tx.raise_schema_version(next)).unwrap());

        let before = a.version().unwrap();
        let error = a.import_changes(&newer.export_changes(&Version::decode(&before).unwrap()).unwrap()).unwrap_err();
        assert!(error.contains(&format!("the document needs schema version {next}; this kit reads schema versions up to {ours}")), "{error}");
        assert_eq!(a.version().unwrap(), before, "a refused import changes nothing");
        // The document stays editable and shared.
        a.execute("text.insert", json!({ "text": "!" })).unwrap();
        assert_ne!(a.version().unwrap(), before);
        assert!(DocDocument::open_with_kdm_state("Document.docx", &[], &newer.snapshot().unwrap(), &[]).is_err(), "nor opens it");
    }
    /// The body's text, read without moving the person.
    fn body(doc: &DocDocument) -> String {
        doc.session().doc.plain_text(kition_doc_engine::doc::StoryRef::Body)
    }

    /// The engine's document, canonical, for exact comparisons.
    fn view(doc: &DocDocument) -> Value {
        serde_json::to_value(kdm_model::normalize(&doc.session().doc)).unwrap()
    }

    /// An agent's draft (a KDM state forked from the document's) merges in as one step of the
    /// person's Undo (M12a), as the host merges one (`draft/merge` records the agent's origin):
    /// the comparison beforehand names what the merge does and changes nothing, the engine's
    /// document follows the merge, the person's edits made here meanwhile stay (a paragraph added
    /// to the same body list, and the title), the person's Undo gives back the exact state and
    /// document before the merge and Redo the merged ones, the agent's Undo does not take it, the
    /// KDM state's and the engine's histories agree, and a refused merge changes nothing.
    #[test]
    fn a_draft_merges_in_as_one_undo_step_and_the_document_follows() {
        use kition_kit::kdm::UndoScope;
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let base = doc.version().unwrap();
        let mut draft = DocDocument::open_with_kdm_state("Document.docx", &[], &doc.snapshot().unwrap(), &doc.blobs().unwrap()).unwrap();
        draft.execute("caret.docEnd", json!({})).unwrap();
        draft.execute("text.newParagraph", json!({})).unwrap();
        draft.execute("text.insert", json!({ "text": "From the draft" })).unwrap();
        let changes = draft.export_changes(&base).unwrap();
        // Here meanwhile: a paragraph added to the same body list (at its start, so the two new
        // paragraphs are numbered apart), and the document's title.
        doc.execute("caret.docStart", json!({})).unwrap();
        doc.execute("text.newParagraph", json!({})).unwrap();
        doc.execute("caret.docStart", json!({})).unwrap();
        doc.execute("text.insert", json!({ "text": "Meanwhile" })).unwrap();
        doc.execute("file.properties", json!({ "set": { "title": "Meanwhile title" } })).unwrap();
        let version = doc.version().unwrap();
        let (state, before) = (doc.replicated_state().unwrap(), view(&doc));
        let preview = doc.compare_changes(&changes).unwrap();
        assert_eq!(doc.version().unwrap(), version, "comparing changes nothing");
        assert_eq!(body(&doc), "Meanwhile\nHello world");
        let agent = Origin::agent("agent:writer");
        let answer = doc.merge_changes(&changes, &agent).unwrap();
        assert_eq!(answer["summary"], preview, "the comparison named what the merge did: {answer}");
        assert_ne!(answer["damage"], json!("none"), "{answer}");
        assert_eq!(answer["scope"], json!("person"), "the person's step, though an agent made the draft: {answer}");
        assert_eq!(body(&doc), "Meanwhile\nHello world\nFrom the draft", "both paragraphs");
        assert!(doc.replicated_state().unwrap().to_string().contains("Meanwhile title"), "the title set here stays");
        assert!(doc.dirty());
        let (merged_state, merged) = (doc.replicated_state().unwrap(), view(&doc));
        // Each paragraph keeps a tool id of its own.
        let tool_ids: Vec<&Value> =
            merged_state["objects"].as_object().unwrap().values().filter(|object| object["$type"] == "Block").map(|object| &object["id"]).collect();
        let unique: std::collections::BTreeSet<String> = tool_ids.iter().map(|id| id.to_string()).collect();
        assert_eq!(unique.len(), tool_ids.len(), "each paragraph its own tool id: {tool_ids:?}");
        // The merge is the person's step, in the KDM state and in the engine alike.
        {
            let session = doc.session();
            let kdm = session.kdm().unwrap();
            assert!(!kdm.can_undo_in(UndoScope::Agent) && !session.can_undo_in(UndoScope::Agent), "no step of the agent's");
            assert!(kdm.can_undo_in(UndoScope::Person) && session.can_undo_in(UndoScope::Person));
        }
        let _ = doc.execute_as("edit.undo", json!({}), &agent);
        assert_eq!(doc.replicated_state().unwrap(), merged_state, "the agent's undo does not take the merge back");
        assert_eq!(view(&doc), merged);
        assert!(doc.undo().unwrap().0);
        assert_eq!(doc.replicated_state().unwrap(), state, "one undo gives back the exact state before the merge");
        assert_eq!(view(&doc), before, "and the document");
        assert!(doc.redo().unwrap().0);
        assert_eq!(doc.replicated_state().unwrap(), merged_state, "one redo gives back the merged state");
        assert_eq!(view(&doc), merged);
        let at = doc.version().unwrap();
        assert!(doc.merge_changes(b"not changes", &agent).is_err());
        assert_eq!(doc.version().unwrap(), at, "a refused merge changes nothing");
    }

    /// A draft and the document each add a paragraph at the end: both number it from the same
    /// state, so the merged paragraphs would share a tool id. The merge's own step makes them
    /// unique (the summary names that too): the ids are written into the KDM state's one undo step
    /// of the merge (`record_in_step`), not a change of their own, so the next command, here an
    /// agent's Undo with nothing of its own to take, writes nothing; one Undo of the person gives
    /// back the exact state (hash) before the merge, and one Redo the exact merged state.
    #[test]
    fn paragraphs_numbered_alike_on_both_sides_get_their_own_tool_ids_in_the_merge() {
        use kition_kit::kdm::UndoScope;
        let kdm_state_depth = |doc: &DocDocument| doc.session().kdm().unwrap().kdm_state().undo_depth(UndoScope::Person);
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let base = doc.version().unwrap();
        let mut draft = DocDocument::open_with_kdm_state("Document.docx", &[], &doc.snapshot().unwrap(), &doc.blobs().unwrap()).unwrap();
        for (side, text) in [(&mut draft, "From the draft"), (&mut doc, "Meanwhile")] {
            side.execute("caret.docEnd", json!({})).unwrap();
            side.execute("text.newParagraph", json!({})).unwrap();
            side.execute("text.insert", json!({ "text": text })).unwrap();
        }
        let changes = draft.export_changes(&base).unwrap();
        let (state, before) = (doc.replicated_state().unwrap(), view(&doc));
        let hash = doc.session().state_hash().unwrap();
        let depth = kdm_state_depth(&doc);
        let agent = Origin::agent("agent:writer");
        doc.merge_changes(&changes, &agent).unwrap();
        assert_eq!(body(&doc), "Hello world\nMeanwhile\nFrom the draft");
        assert_eq!(kdm_state_depth(&doc), depth + 1, "the merge and its ids are one undo step of the KDM state");
        assert_eq!(doc.session().kdm_undo_steps().last().copied(), Some(Some(1)), "the history's step is that one KDM state step");
        let merged_state = doc.replicated_state().unwrap();
        let merged_hash = doc.session().state_hash().unwrap();
        let tool_ids: Vec<&Value> =
            merged_state["objects"].as_object().unwrap().values().filter(|object| object["$type"] == "Block").map(|object| &object["id"]).collect();
        let unique: std::collections::BTreeSet<String> = tool_ids.iter().map(|id| id.to_string()).collect();
        assert_eq!(unique.len(), tool_ids.len(), "each paragraph its own tool id: {tool_ids:?}");
        let merged = view(&doc);
        let _ = doc.execute_as("edit.undo", json!({}), &agent);
        assert_eq!(doc.replicated_state().unwrap(), merged_state, "the next command writes nothing of the merge");
        assert_eq!(view(&doc), merged);
        assert!(doc.undo().unwrap().0);
        assert_eq!(doc.replicated_state().unwrap(), state, "one undo gives back the exact state before the merge");
        assert_eq!(doc.session().state_hash().unwrap(), hash);
        assert_eq!(kdm_state_depth(&doc), depth);
        assert_eq!(view(&doc), before);
        assert!(doc.redo().unwrap().0);
        assert_eq!(doc.replicated_state().unwrap(), merged_state, "one redo gives back the merged state, the ids with it");
        assert_eq!(doc.session().state_hash().unwrap(), merged_hash);
        assert_eq!(view(&doc), merged);
    }

    /// An earlier state (a checkpoint's snapshot) is written over the document by object id as
    /// one undo step: the KDM state holds that state again, with the same ids, and one Undo takes
    /// it back.
    #[test]
    fn a_restored_state_keeps_the_ids_and_undoes_as_one_step() {
        use kition_kit::kdm::{ActorId, KdmState};
        use kition_kit::session::KitModel;
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        doc.version().unwrap();
        let checkpoint = doc.snapshot().unwrap();
        let before = body(&doc);
        extra_edit(&mut doc);
        let edited = body(&doc);
        assert_ne!(edited, before);
        let origin = Origin::person("person:local");
        let damage = doc.restore_state(&checkpoint, &origin).unwrap();
        assert_ne!(damage, Damage::None);
        assert_eq!(body(&doc), before, "the engine's document follows the restore");
        let then = KdmState::load(kdm_model::DocModel::schema(), &checkpoint, ActorId::random()).unwrap().state_json().unwrap();
        assert_eq!(doc.replicated_state().unwrap()["objects"], then["objects"], "the checkpoint's objects, under their ids");
        let at = doc.version().unwrap();
        assert_eq!(doc.restore_state(&checkpoint, &origin).unwrap(), Damage::None, "the same state again changes nothing");
        assert_eq!(doc.version().unwrap(), at);
        assert!(doc.undo().unwrap().0);
        assert_eq!(body(&doc), edited, "one undo takes the restore back");
        let other = DocDocument::open("Document.docx", &fixture()).unwrap().snapshot().unwrap();
        assert!(doc.restore_state(&other, &origin).is_err(), "another document's state is refused");
    }

    /// An agent's reply names objects by their tool ids; text that merely holds an id stays.
    #[test]
    fn a_reply_names_objects_by_their_tool_ids() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let state = doc.replicated_state().unwrap();
        let block = state["objects"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(_, object)| object["$type"] == "Block")
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| panic!("a block object: {state}"));
        let tool_id = {
            let session = doc.session();
            let ids = kition_kit::kdm::tool_ids::ToolIds::of_kdm_state(session.kdm().unwrap().kdm_state());
            ids.tool_id(&kition_kit::kdm::ObjectId::from_string(block.as_str())).map(str::to_owned)
        };
        let tool_id = tool_id.unwrap_or_else(|| panic!("block {block} has a tool id"));
        assert_ne!(tool_id, block);
        let shown: Value =
            serde_json::from_str(&doc.model_reply(&json!({ "target": block, "note": format!("about {block}") }).to_string()).unwrap()).unwrap();
        assert_eq!(shown["target"], json!(tool_id), "{shown}");
        assert_eq!(shown["note"], json!(format!("about {block}")), "text that holds an id stays");
        assert!(doc.model_reply("not json").is_err());
    }

    /// A reply naming one object of a document with many is named as the whole document's tool
    /// ids name it, though only that object's are read; a reply naming none comes back unchanged.
    #[test]
    fn a_reply_reads_the_tool_ids_of_the_objects_it_names() {
        let mut doc = DocDocument::create("Document.docx", 0, 0).unwrap();
        for i in 0..300 {
            if i > 0 {
                doc.execute("text.newParagraph", json!({})).unwrap();
            }
            doc.execute("text.insert", json!({ "text": format!("Paragraph {i}") })).unwrap();
        }
        let state = doc.replicated_state().unwrap();
        let blocks: Vec<String> =
            state["objects"].as_object().unwrap().iter().filter(|(_, object)| object["$type"] == "Block").map(|(id, _)| id.clone()).collect();
        assert!(blocks.len() >= 300, "{}", blocks.len());
        let whole = {
            let session = doc.session();
            kition_kit::kdm::tool_ids::ToolIds::of_kdm_state(session.kdm().unwrap().kdm_state())
        };
        let one = &blocks[blocks.len() / 2];
        let about: serde_json::Map<String, Value> = std::iter::once((one.clone(), json!("a paragraph"))).collect();
        let reply = json!({ "target": one, "range": [one], "about": about });
        let shown: Value = serde_json::from_str(&doc.model_reply(&reply.to_string()).unwrap()).unwrap();
        assert_eq!(shown, whole.show_json(&reply), "the same tool ids as the whole document's");
        assert_ne!(shown, reply, "the object is named by its tool id: {shown}");
        let plain = json!({ "summary": "Hello", "blocks": ["p1", "p2"], "count": 3 });
        assert_eq!(serde_json::from_str::<Value>(&doc.model_reply(&plain.to_string()).unwrap()).unwrap(), plain, "a reply naming no object stays");
    }

    /// A receipt names what changed since a version the KDM state's log holds, and says so when it
    /// cannot (no KDM state yet, a version of another line).
    #[test]
    fn changes_since_answers_a_receipt_or_why_not() {
        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        assert!(doc.changes_since(&[])["changes"].is_null(), "no KDM state yet");
        let since = doc.version().unwrap();
        extra_edit(&mut doc);
        let receipt = doc.changes_since(&since);
        assert!(receipt["changes"].is_object(), "{receipt}");
        let now = doc.version().unwrap();
        assert_ne!(receipt["changes"], doc.changes_since(&now)["changes"], "the edit is in the receipt: {receipt}");
        let other = DocDocument::open("Document.docx", &fixture()).unwrap().version().unwrap();
        let refused = doc.changes_since(&other);
        assert!(refused["changes"].is_null() && refused["unavailable"].is_string(), "{refused}");
    }

    /// `kition-doc` serves the object model through `KdmStatePort`: a command and a model edit in
    /// batches reach the engine, and a read-only batch refuses writes.
    #[test]
    fn serves_the_object_model_over_its_change_exchange() {
        use kition_kit::session::model::{Exchange, ModelErrorCode};
        use serde_json::{Value, json};

        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let mut exchange = Exchange::new();
        let described = exchange.describe(&mut doc).unwrap();
        assert_eq!(described["capability"], "KitObjectModel 1.0");
        assert!(described["commands"].as_array().unwrap().iter().any(|command| command["id"] == "text.insert"));

        let command = json!({ "ops": [{ "op": "command", "id": "text.insert", "params": { "text": "agent text" } }] });
        assert_eq!(exchange.batch(&mut doc, &command, true).unwrap_err().code, ModelErrorCode::ReadOnly);
        let before = doc.version().unwrap();
        exchange.batch(&mut doc, &command, false).unwrap();
        assert_ne!(doc.version().unwrap(), before, "the command ran in the engine");

        let load = |exchange: &mut Exchange, doc: &mut DocDocument, target: &str, field: &str| -> Value {
            let answer = exchange.batch(doc, &json!({ "ops": [], "load": [{ "target": target, "fields": [field] }] }), false).unwrap();
            answer["loaded"][0]["fields"][field].clone()
        };
        let body = load(&mut exchange, &mut doc, "root", "body");
        let block = body[0].as_str().unwrap().to_owned();
        let insert = json!({ "ops": [{ "op": "text.insert", "target": block, "field": "text", "index": 0, "text": "Scripted " }] });
        exchange.batch(&mut doc, &insert, false).unwrap();
        let text = load(&mut Exchange::new(), &mut doc, &block, "text");
        // Text with marks loads as its runs.
        let plain = text.as_str().map_or_else(|| text.as_array().unwrap().iter().filter_map(|run| run["insert"].as_str()).collect(), str::to_owned);
        assert!(plain.starts_with("Scripted "), "{text}");
    }

    /// A script that creates a paragraph block with only its text (`para` null or left out) adds a
    /// paragraph with the default properties and that text, which the document saves.
    #[test]
    fn a_scripted_paragraph_without_its_register_keeps_its_text() {
        use kition_kit::session::model::Exchange;

        let mut doc = DocDocument::open("Document.docx", &fixture()).unwrap();
        let mut exchange = Exchange::new();
        let batch = json!({ "ops": [
            { "op": "create", "type": "Block", "in": "root.body", "ref": "$a", "fields": { "kind": "paragraph", "paragraph": null } },
            { "op": "text.insert", "target": "$a", "field": "text", "index": 0, "text": "Null register" },
            { "op": "create", "type": "Block", "in": "root.body", "ref": "$b", "fields": { "kind": "paragraph" } },
            { "op": "text.insert", "target": "$b", "field": "text", "index": 0, "text": "No register" },
        ] });
        exchange.batch(&mut doc, &batch, false).unwrap();
        let text = doc.session().doc.plain_text(kition_doc_engine::doc::StoryRef::Body);
        assert!(text.contains("Null register") && text.contains("No register"), "{text:?}");
        let saved = DocDocument::open("Document.docx", &doc.save(None).unwrap()).unwrap();
        let text = saved.session().doc.plain_text(kition_doc_engine::doc::StoryRef::Body);
        assert!(text.contains("Null register") && text.contains("No register"), "{text:?}");
    }
}
