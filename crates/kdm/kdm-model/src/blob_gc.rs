//! Which blobs a [`crate::DocSession`] still needs, so the rest can be dropped (copied from
//! Kition Slide's `kdm-model`, itself ported from Kition Photo's, same licence; only
//! [`object_blobs`] and [`BlobIndex::build`] are this kit's own).
//!
//! A blob is kept while the KDM state's current state references it, while an undo or redo step
//! this session can still take might bring it back, or while it waits to be imported (blobs a
//! peer sent before its changes). Everything else (the bytes of a picture deleted and its undo
//! step trimmed from history) is garbage: without this a long session keeps every picture it ever
//! held.
//!
//! The current state's references are counted per object, updated from the objects each
//! transaction, undo, redo or import changed, so nothing rescans the whole document. Each undo
//! step keeps the blobs its transaction displaced (to undo it) and added (to redo it after an
//! undo, even if a collaborator overwrote them meanwhile); a redo step keeps the same for the undo
//! that made it.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use kition_kit::kdm::{KdmState, ObjectId, UndoScope};
use kition_kit::session::MemoryBlobs;
use serde_json::Value;

/// The blob hashes a step can restore in either direction.
pub(crate) type Moved = HashSet<String>;

#[derive(Default)]
pub(crate) struct BlobIndex {
    by_object: HashMap<ObjectId, Vec<String>>,
    refs: HashMap<String, u32>,
    person: History,
    agent: History,
    /// Blobs added for changes not imported yet.
    pending: HashSet<String>,
}

#[derive(Default)]
pub(crate) struct History {
    /// What each undo step can bring back, oldest first.
    undo: VecDeque<Moved>,
    /// What each redo step can bring back, the next redo last.
    redo: Vec<Moved>,
}

/// The hash of every asset reference (`kition-asset:<sha256>`) inside `value`.
fn collect(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(reference) => {
            if let Some(hash) = kition_kit::kdm::asset::asset_hash_of(reference) {
                out.push(hash.to_owned());
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect(item, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, out)),
        _ => {}
    }
}

/// The assets object `id` references (none if it no longer exists): a `Media` object's `asset` and
/// the `Document`'s `passthrough` (the package parts kept verbatim), the asset fields of
/// `kit.doc`'s schema.
fn object_blobs(kdm_state: &KdmState, id: &ObjectId) -> Vec<String> {
    let mut out = Vec::new();
    if !kdm_state.exists(id) {
        return out;
    }
    let field = match kdm_state.object_type(id).as_deref() {
        Ok("Media") => "asset",
        Ok("Document") => "passthrough",
        _ => return out,
    };
    if let Ok(value) = kdm_state.get(id, field) {
        collect(&value, &mut out);
    }
    out
}

impl BlobIndex {
    /// Indexes every object of a freshly loaded or created KDM state.
    pub fn build(kdm_state: &KdmState) -> Self {
        let mut index = Self::default();
        let mut all: BTreeSet<ObjectId> = kdm_state.objects_of_type("Media").into_iter().collect();
        all.insert(crate::root_id());
        index.update(kdm_state, &all);
        index
    }

    /// Re-reads the references of the `changed` objects.
    ///
    /// Count a hash as many times as this object lists it. Only a net change in
    /// that count makes the step responsible for keeping the hash.
    pub fn update(&mut self, kdm_state: &KdmState, changed: &BTreeSet<ObjectId>) -> Moved {
        // Another object's reference can disappear independently in the other scope.
        // Each step must keep the hashes it could restore even when they are shared.
        let mut moved = Moved::default();
        for id in changed {
            let now = object_blobs(kdm_state, id);
            let before = if now.is_empty() { self.by_object.remove(id) } else { self.by_object.insert(id.clone(), now.clone()) }.unwrap_or_default();
            let mut before_counts: HashMap<&str, i64> = HashMap::new();
            for hash in &before {
                *before_counts.entry(hash.as_str()).or_insert(0) += 1;
            }
            let mut now_counts: HashMap<&str, i64> = HashMap::new();
            for hash in &now {
                *now_counts.entry(hash.as_str()).or_insert(0) += 1;
            }
            let mut hashes: BTreeSet<&str> = before_counts.keys().copied().collect();
            hashes.extend(now_counts.keys().copied());
            for hash in hashes {
                let delta = now_counts.get(hash).copied().unwrap_or(0) - before_counts.get(hash).copied().unwrap_or(0);
                if delta > 0 {
                    let count = self.refs.entry(hash.to_owned()).or_insert(0);
                    moved.insert(hash.to_owned());
                    *count += u32::try_from(delta).unwrap_or(u32::MAX);
                } else if delta < 0
                    && let Some(count) = self.refs.get_mut(hash)
                {
                    moved.insert(hash.to_owned());
                    *count = count.saturating_sub(u32::try_from(-delta).unwrap_or(u32::MAX));
                    if *count == 0 {
                        self.refs.remove(hash);
                    }
                }
            }
        }
        moved
    }

    pub fn history(&mut self, scope: UndoScope) -> &mut History {
        match scope {
            UndoScope::Person => &mut self.person,
            UndoScope::Agent => &mut self.agent,
        }
    }

    pub fn steps(&self, scope: UndoScope) -> (usize, usize) {
        let history = match scope {
            UndoScope::Person => &self.person,
            UndoScope::Agent => &self.agent,
        };
        (history.undo.len(), history.redo.len())
    }
}

impl History {
    /// A transaction that became a new undo step.
    pub fn push_step(&mut self, moved: Moved) {
        self.undo.push_back(moved);
        self.redo.clear();
    }

    /// A transaction that joined the top undo step (`KdmState::transact_in_step`): that step keeps
    /// its blobs too.
    pub fn join_step(&mut self, moved: Moved) {
        match self.undo.back_mut() {
            Some(top) => top.extend(moved),
            None => self.undo.push_back(moved),
        }
        self.redo.clear();
    }

    /// The step was cancelled, either by a change that joined it or by taking it back.
    pub fn drop_step(&mut self) {
        self.undo.pop_back();
    }

    /// An undo that passed over `passed` steps and took one back (`taken`) or none: the steps
    /// leave the undo stack, and the one redo step a taken undo leaves keeps the blobs of all of
    /// them.
    pub fn undone(&mut self, passed: usize, taken: bool, mut all: Moved) {
        for _ in 0..passed + usize::from(taken) {
            all.extend(self.undo.pop_back().unwrap_or_default());
        }
        if taken {
            self.redo.push(all);
        }
    }

    /// [`History::undone`] for a redo.
    pub fn redone(&mut self, passed: usize, taken: bool, mut all: Moved) {
        for _ in 0..passed + usize::from(taken) {
            all.extend(self.redo.pop().unwrap_or_default());
        }
        if taken {
            self.undo.push_back(all);
        }
    }

    fn keeps(&self, hash: &str) -> bool {
        self.undo.iter().chain(&self.redo).any(|step| step.contains(hash))
    }

    /// Keeps only the newest `undo` undo steps and the next `redo` redo steps: the older ones
    /// can no longer be taken, so their blobs can go.
    pub fn retain(&mut self, undo: usize, redo: usize) {
        while self.undo.len() > undo {
            self.undo.pop_front();
        }
        if self.redo.len() > redo {
            self.redo.drain(..self.redo.len() - redo);
        }
    }
}

impl BlobIndex {
    /// The hashes in the document itself, which a new peer needs.
    pub fn referenced(&self) -> Vec<String> {
        self.refs.keys().cloned().collect()
    }

    pub fn protect(&mut self, hashes: impl IntoIterator<Item = String>) {
        self.pending.extend(hashes);
    }

    pub fn imported(&mut self) {
        self.pending.clear();
    }

    /// Drops every blob nothing above needs.
    pub fn collect_garbage(&self, blobs: &mut MemoryBlobs) {
        blobs.0.retain(|hash, _| self.refs.contains_key(hash) || self.pending.contains(hash) || self.person.keeps(hash) || self.agent.keeps(hash));
    }
}
