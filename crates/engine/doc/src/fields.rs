//! Range fields: a [`InlineObject::FieldStart`] … [`InlineObject::FieldEnd`] pair whose result is
//! the ordinary content between the two markers, possibly spanning paragraphs (a Zotero
//! bibliography). Pairs nest like brackets and never cross a block list: a pair opened in a
//! table cell closes in that cell. A cross-reference alone may end in another one, as a file has
//! it whose bookmark ends in a table: its two markers stay, and no [`FieldRange`] is made of them.
//!
//! A deletion that holds only one end keeps it while something of the result is left
//! ([`Document::cut_field_ends`]). Editing can still leave a marker without its partner (the text of
//! the result all deleted with one end). Such orphans are harmless in the model and in layout;
//! writers call [`Document::balance_field_ranges`] so a saved file always has whole fields.

use std::collections::{HashMap, HashSet};

use crate::para::OBJ;
use crate::{Block, Blocks, Document, InlineObject, Path, Pos, StoryRef};

/// Deepest table nesting scanned (matches `walk` in the crate root).
const MAX_DEPTH: usize = 16;

/// A whole range field.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldRange {
    pub instr: String,
    pub locked: bool,
    /// Where the `FieldStart` marker is.
    pub start: Pos,
    /// Where the `FieldEnd` marker is (the result is everything between the two).
    pub end: Pos,
    /// Number of enclosing range fields.
    pub depth: usize,
}

/// A marker, in the reading order of its story.
struct Marker {
    path: Path,
    off: usize,
    /// The instruction of a start, and whether it is locked; none for an end.
    starts: Option<(String, bool)>,
}

impl Marker {
    /// The block list it is in.
    fn list(&self) -> &[u32] {
        self.path.0.split_last().map_or(&[], |(_, list)| list)
    }

    /// Whether it starts a cross-reference.
    fn is_reference(&self) -> bool {
        self.starts.as_ref().is_some_and(|(instr, _)| instr.split_whitespace().next().is_some_and(|word| word.eq_ignore_ascii_case("REF")))
    }
}

#[derive(Default)]
struct Scan {
    ranges: Vec<FieldRange>,
    orphans: Vec<Marker>,
}

fn markers(bl: &Blocks, prefix: &mut Vec<u32>, depth: usize, out: &mut Vec<Marker>) {
    if depth > MAX_DEPTH {
        return;
    }
    for (i, b) in bl.iter().enumerate() {
        prefix.push(u32::try_from(i).unwrap_or(u32::MAX));
        match &**b {
            Block::Para(p) => {
                for off in p.object_offsets() {
                    let starts = match p.object_at(off) {
                        Some(InlineObject::FieldStart { instr, locked }) => Some((instr.clone(), *locked)),
                        Some(InlineObject::FieldEnd) => None,
                        _ => continue,
                    };
                    out.push(Marker { path: Path(prefix.clone()), off, starts });
                }
            }
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        prefix.push(u32::try_from(r).unwrap_or(u32::MAX));
                        prefix.push(u32::try_from(c).unwrap_or(u32::MAX));
                        markers(&cell.blocks, prefix, depth + 1, out);
                        prefix.pop();
                        prefix.pop();
                    }
                }
            }
        }
        prefix.pop();
    }
}

/// The pairs of `markers` in reading order, as a file has them: an end closes the last start that is
/// open. `None` where one is left alone, or a field that is no cross-reference goes from one block list
/// to another: something was edited.
fn in_order(markers: &[Marker]) -> Option<Vec<(usize, usize)>> {
    let (mut open, mut pairs) = (Vec::new(), Vec::new());
    for (i, marker) in markers.iter().enumerate() {
        if marker.starts.is_some() {
            open.push((i, marker));
            continue;
        }
        let (start, of) = open.pop()?;
        if of.list() != marker.list() && !of.is_reference() {
            return None;
        }
        pairs.push((start, i));
    }
    open.is_empty().then_some(pairs)
}

/// The pairs of `markers` in each block list by itself, and those of the cross-references that are
/// left, which begin in one list and end in another.
fn in_lists(markers: &[Marker]) -> Vec<(usize, usize)> {
    let mut open: HashMap<&[u32], Vec<usize>> = HashMap::new();
    let (mut pairs, mut paired) = (Vec::new(), HashSet::new());
    for (i, marker) in markers.iter().enumerate() {
        let open = open.entry(marker.list()).or_default();
        if marker.starts.is_some() {
            open.push(i);
        } else if let Some(start) = open.pop() {
            pairs.push((start, i));
            paired.extend([start, i]);
        }
    }
    let mut references = Vec::new();
    for (i, marker) in markers.iter().enumerate().filter(|(i, _)| !paired.contains(i)) {
        if marker.is_reference() {
            references.push(i);
        } else if marker.starts.is_none()
            && let Some(start) = references.pop()
        {
            pairs.push((start, i));
        }
    }
    pairs
}

fn scan_story(story: StoryRef, bl: &Blocks) -> Scan {
    let mut all = Vec::new();
    markers(bl, &mut Vec::new(), 0, &mut all);
    let mut out = Scan::default();
    let mut pairs = in_order(&all).unwrap_or_else(|| in_lists(&all));
    pairs.sort_unstable();
    // The whole fields of a list that are open around the next one.
    let mut around: Vec<(usize, usize)> = Vec::new();
    let mut paired = vec![false; all.len()];
    for (start, end) in pairs {
        for at in [start, end] {
            if let Some(paired) = paired.get_mut(at) {
                *paired = true;
            }
        }
        let (Some(from), Some(to)) = (all.get(start), all.get(end)) else { continue };
        let Some((instr, locked)) = from.starts.clone().filter(|_| from.list() == to.list()) else { continue };
        around.retain(|(_, end)| *end > start);
        let depth = around.iter().filter(|(other, _)| all.get(*other).is_some_and(|other| other.list() == from.list())).count();
        around.push((start, end));
        let at = |marker: &Marker| Pos::new(story, marker.path.clone(), marker.off);
        out.ranges.push(FieldRange { instr, locked, start: at(from), end: at(to), depth });
    }
    let mut paired = paired.into_iter();
    out.orphans = all.into_iter().filter(|_| !paired.next().unwrap_or(false)).collect();
    out
}

impl Document {
    fn story_refs(&self) -> Vec<StoryRef> {
        std::iter::once(StoryRef::Body).chain(self.parts.keys().map(|k| StoryRef::Part(*k))).collect()
    }

    /// The whole range fields of a story, in document order of their starts.
    pub fn field_ranges(&self, story: StoryRef) -> Vec<FieldRange> {
        self.story(story).map(|bl| scan_story(story, bl).ranges).unwrap_or_default()
    }

    /// Whether any story holds a range-field marker without its partner.
    pub fn has_unbalanced_field_ranges(&self) -> bool {
        self.story_refs().into_iter().any(|s| self.story(s).is_some_and(|bl| !scan_story(s, bl).orphans.is_empty()))
    }

    /// Remove range-field markers that have no partner. Returns how many were removed.
    pub fn balance_field_ranges(&mut self) -> usize {
        let mut removed = 0;
        for s in self.story_refs() {
            let Some(bl) = self.story(s) else { continue };
            // Last first, so earlier offsets in the same paragraph stay valid.
            for Marker { path, off, .. } in scan_story(s, bl).orphans.into_iter().rev() {
                if let Ok(p) = self.para_mut(s, &path)
                    && p.delete(off, off + OBJ.len_utf8()).is_ok()
                {
                    removed += 1;
                }
            }
        }
        removed
    }
}
