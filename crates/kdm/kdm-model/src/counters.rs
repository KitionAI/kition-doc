//! How often the costly steps of keeping the KDM state in step with the view ran on this thread:
//! the guard tests count them per edit (a structural check where wall-clock time is unreliable).

use std::cell::Cell;

thread_local! {
    static WRITES: Cell<u64> = const { Cell::new(0) };
    static REGISTERS: Cell<u64> = const { Cell::new(0) };
    static THREAD_ANCHORS: Cell<u64> = const { Cell::new(0) };
    static LIST_SHAPES: Cell<u64> = const { Cell::new(0) };
    static BLOCK_INDEXES: Cell<u64> = const { Cell::new(0) };
    static RELOADS: Cell<u64> = const { Cell::new(0) };
    static PATCHES: Cell<u64> = const { Cell::new(0) };
}

fn bump(counter: &'static std::thread::LocalKey<Cell<u64>>) {
    counter.with(|c| c.set(c.get().wrapping_add(1)));
}

pub(crate) fn wrote() {
    bump(&WRITES);
}

pub(crate) fn registers() {
    bump(&REGISTERS);
}

pub(crate) fn thread_anchor() {
    bump(&THREAD_ANCHORS);
}

pub(crate) fn list_shape() {
    bump(&LIST_SHAPES);
}

pub(crate) fn block_index() {
    bump(&BLOCK_INDEXES);
}

pub(crate) fn reload() {
    bump(&RELOADS);
}

pub(crate) fn patch() {
    bump(&PATCHES);
}

/// The counts so far on this thread: transactions that compared the view with the KDM state
/// (`write_changes`), comments whose registers were built, threads whose anchor was worked out
/// again, block lists whose text shape was built, object-to-place indexes built, and views read
/// again from the KDM state after a change it took (an undo, a redo, another writer's change): in
/// full, or only the paragraphs it changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub writes: u64,
    pub registers: u64,
    pub thread_anchors: u64,
    pub list_shapes: u64,
    pub block_indexes: u64,
    pub reloads: u64,
    pub patches: u64,
}

pub fn counts() -> Counts {
    Counts {
        writes: WRITES.with(Cell::get),
        registers: REGISTERS.with(Cell::get),
        thread_anchors: THREAD_ANCHORS.with(Cell::get),
        list_shapes: LIST_SHAPES.with(Cell::get),
        block_indexes: BLOCK_INDEXES.with(Cell::get),
        reloads: RELOADS.with(Cell::get),
        patches: PATCHES.with(Cell::get),
    }
}

impl Counts {
    /// What ran between `before` and `self`.
    pub fn since(self, before: Counts) -> Counts {
        Counts {
            writes: self.writes.saturating_sub(before.writes),
            registers: self.registers.saturating_sub(before.registers),
            thread_anchors: self.thread_anchors.saturating_sub(before.thread_anchors),
            list_shapes: self.list_shapes.saturating_sub(before.list_shapes),
            block_indexes: self.block_indexes.saturating_sub(before.block_indexes),
            reloads: self.reloads.saturating_sub(before.reloads),
            patches: self.patches.saturating_sub(before.patches),
        }
    }
}
