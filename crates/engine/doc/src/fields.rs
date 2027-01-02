//! Range fields: a [`InlineObject::FieldStart`] … [`InlineObject::FieldEnd`] pair whose result is
//! the ordinary content between the two markers, possibly spanning paragraphs (a Zotero
//! bibliography). Pairs nest like brackets. A field may span cells of a table,
//! and a cross-reference may also start or end outside the table. Edits keep these pairs,
//! though a selection in a single block list cannot take them in.
//!
//! A deletion that holds only one end keeps it while something of the result is left
//! ([`Document::cut_field_ends`]). Editing can still leave a marker without its partner (the text of
//! the result all deleted with one end). Such orphans are harmless in the model and in layout;
//! writers call [`Document::balance_field_ranges`] so a saved file always has whole fields.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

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

/// A cross-reference whose saved result can span paragraphs or cells.
pub fn is_ref_instr(instr: &str) -> bool {
    instr.split_whitespace().next().is_some_and(|word| ["REF", "PAGEREF", "NOTEREF"].iter().any(|key| word.eq_ignore_ascii_case(key)))
}

/// A list that a field makes from the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListField {
    /// The sources cited (`BIBLIOGRAPHY`).
    Bibliography,
    /// The entries marked with `XE` (`INDEX`).
    Index,
    /// The captions with one label (`TOC` with a `\c` switch).
    Figures,
    /// The citations marked with `TA` (`TOA`).
    Authorities,
}

impl ListField {
    /// The character style of the field of a list Kition wrote, which shows nothing itself: its entries are the
    /// paragraphs after it. It is what tells such a field from that of another program's list, whose entries
    /// are its result.
    pub const OWN: &str = "ListField";

    /// The list `instr` makes; `None` for any other field, a table of contents too.
    pub fn of(instr: &str) -> Option<Self> {
        let mut words = instr.split_whitespace();
        match words.next()?.to_ascii_uppercase().as_str() {
            "BIBLIOGRAPHY" => Some(Self::Bibliography),
            "INDEX" => Some(Self::Index),
            "TOA" => Some(Self::Authorities),
            "TOC" if words.any(|word| word.get(..2).is_some_and(|switch| switch.eq_ignore_ascii_case("\\c"))) => Some(Self::Figures),
            _ => None,
        }
    }
}

impl Marker {
    /// The block list it is in.
    fn list(&self) -> &[u32] {
        self.path.0.split_last().map_or(&[], |(_, list)| list)
    }

    fn same_table(&self, other: &Self) -> bool {
        let table = |path: &Path| path.cell().map(|(table, _, _)| table);
        self.path.depth() > 0 && table(&self.path) == table(&other.path)
    }

    /// Whether it starts a cross-reference.
    fn is_reference(&self) -> bool {
        self.starts.as_ref().is_some_and(|(instr, _)| is_ref_instr(instr))
    }
}

#[derive(Default)]
struct Scan {
    ranges: Vec<FieldRange>,
    orphans: Vec<Marker>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn paragraph_markers(p: &crate::Paragraph, path: &[u32], out: &mut Vec<Marker>) {
    #[cfg(test)]
    VISITS.set(VISITS.get() + 1);
    if p.objects.is_empty() {
        return;
    }
    for (off, object) in p.object_offsets().into_iter().zip(&p.objects) {
        let starts = match object {
            InlineObject::FieldStart { instr, locked } => Some((instr.clone(), *locked)),
            InlineObject::FieldEnd => None,
            _ => continue,
        };
        out.push(Marker { path: Path(path.to_vec()), off, starts });
    }
}

fn markers(bl: &Blocks, prefix: &mut Vec<u32>, depth: usize, out: &mut Vec<Marker>) {
    if depth > MAX_DEPTH {
        return;
    }
    for (i, b) in bl.iter().enumerate() {
        prefix.push(u32::try_from(i).unwrap_or(u32::MAX));
        match &**b {
            Block::Para(p) => paragraph_markers(p, prefix, out),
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

/// The pairs of `markers`, which are in reading order, as a file has them: an end closes the last start
/// that is open in the same list or table. A cross-reference may also cross a table edge.
///
/// Where something was edited one may be left without its partner. It takes none from the others: only a
/// pair that alone goes from one list to another gives way to one in a list, and cross-references are
/// made of what is left then.
fn in_order(markers: &[Marker]) -> Vec<(usize, usize)> {
    let list = |at: usize| markers.get(at).map_or(&[][..], Marker::list);
    let (mut open, mut left, mut pairs): (Vec<usize>, Vec<usize>, Vec<(usize, usize)>) = Default::default();
    for (i, marker) in markers.iter().enumerate() {
        if marker.starts.is_some() {
            open.push(i);
            continue;
        }
        let start = loop {
            let Some((at, last)) = open.last().and_then(|at| Some((*at, markers.get(*at)?))) else { break None };
            if last.list() == marker.list() || last.is_reference() || last.same_table(marker) {
                break open.pop();
            }
            // It may end after this one, but not once its cell is over.
            if marker.path.0.starts_with(last.list()) {
                break None;
            }
            left.push(at);
            open.pop();
        };
        match start {
            Some(start) => pairs.push((start, i)),
            None => left.push(i),
        }
    }
    left.extend(open);
    if left.is_empty() {
        return pairs;
    }
    // A marker left alone can take the place of one end of a crossing pair. Look up
    // the nearest one in that list. The original crossing pairs are in end order.
    let crossing: Vec<_> = pairs.iter().copied().enumerate().filter(|(_, (a, b))| list(*a) != list(*b)).collect();
    let mut starts: Vec<_> = crossing.iter().map(|(_, (start, _))| *start).collect();
    starts.sort_unstable();
    let key = |i: usize| (list(i), markers.get(i).is_some_and(|m| m.starts.is_some()));
    let mut loose = BTreeMap::<_, BTreeSet<usize>>::new();
    for i in left {
        loose.entry(key(i)).or_default().insert(i);
    }
    for &(index, (start, end)) in &crossing {
        let before = loose.get(&(list(end), true)).and_then(|set| set.range(..start).next_back());
        let after = loose.get(&(list(start), false)).and_then(|set| set.range(end + 1..).next());
        let Some((from, to, take, give)) = before.map(|&i| (i, end, i, start)).or_else(|| after.map(|&i| (start, i, i, end))) else { continue };
        // Exactly one pair starts by 'to' without ending before 'from'.
        let ended = crossing.partition_point(|(_, (_, b))| *b < from);
        if starts.partition_point(|a| *a <= to) == ended + 1
            && let Some(pair) = pairs.get_mut(index)
        {
            *pair = (from, to);
            loose.entry(key(take)).or_default().remove(&take);
            loose.entry(key(give)).or_default().insert(give);
        }
    }
    let mut left: Vec<_> = loose.into_values().flatten().collect();
    left.sort_unstable();
    let mut references = Vec::new();
    for (i, marker) in left.into_iter().filter_map(|i| Some((i, markers.get(i)?))) {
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

fn scan_story(story: StoryRef, bl: &Blocks, across: bool) -> Scan {
    let mut all = Vec::new();
    markers(bl, &mut Vec::new(), 0, &mut all);
    scan(story, all, across)
}

fn scan(story: StoryRef, all: Vec<Marker>, across: bool) -> Scan {
    let mut out = Scan::default();
    let mut pairs = in_order(&all);
    pairs.sort_unstable();
    // The whole fields of a list that are open around the next one.
    let mut around = BTreeMap::<_, BinaryHeap<Reverse<usize>>>::new();
    let mut paired = vec![false; all.len()];
    for (start, end) in pairs {
        for at in [start, end] {
            if let Some(paired) = paired.get_mut(at) {
                *paired = true;
            }
        }
        let (Some(from), Some(to)) = (all.get(start), all.get(end)) else { continue };
        let Some((instr, locked)) = from.starts.clone().filter(|_| across || from.list() == to.list()) else { continue };
        let open = around.entry(from.list()).or_default();
        while open.peek().is_some_and(|Reverse(end)| *end <= start) {
            open.pop();
        }
        let depth = open.len();
        open.push(Reverse(end));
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
        self.story(story).map(|bl| scan_story(story, bl, false).ranges).unwrap_or_default()
    }

    /// All pairs an edit must keep, even when the other marker is in another cell.
    pub(crate) fn fields_for_edit(&self, a: &Pos, b: &Pos) -> Vec<FieldRange> {
        if a.path == b.path
            && let Some(p) = self.para_at(a)
        {
            let mut markers = Vec::new();
            paragraph_markers(p, &a.path.0, &mut markers);
            if !markers.iter().any(|m| a.off <= m.off && m.off < b.off) {
                return Vec::new();
            }
            // A balanced paragraph pairs the same way inside any surrounding field.
            let local = scan(a.story, markers, true);
            if local.orphans.is_empty() {
                return local.ranges;
            }
        }
        self.story(a.story).map(|bl| scan_story(a.story, bl, true).ranges).unwrap_or_default()
    }

    /// Whether any story holds a range-field marker without its partner.
    pub fn has_unbalanced_field_ranges(&self) -> bool {
        self.story_refs().into_iter().any(|s| self.story(s).is_some_and(|bl| !scan_story(s, bl, false).orphans.is_empty()))
    }

    /// Remove range-field markers that have no partner. Returns how many were removed.
    pub fn balance_field_ranges(&mut self) -> usize {
        let mut removed = 0;
        for s in self.story_refs() {
            let Some(bl) = self.story(s) else { continue };
            // Last first, so earlier offsets in the same paragraph stay valid.
            for Marker { path, off, .. } in scan_story(s, bl, false).orphans.into_iter().rev() {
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
