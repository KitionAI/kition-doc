//! Comments beside the content (Kition platform rule M23).
//!
//! The view keeps comments as Kition Doc always has: `Document::comments`, each comment's text a
//! part of kind `Comment`, and its range two inline objects in the paragraphs (`CommentStart`,
//! `CommentEnd`). The KDM state keeps them beside the content, so a change that only comments
//! touches nothing else (what a sync server lets a commenter push):
//!
//! - every comment that opens a thread (no parent, or a parent that is gone) is a `CommentThread`
//!   object; it and its replies, in order, are the thread's `Comment` objects. A comment's
//!   `author` is the principal id of who wrote it (empty for a comment read from a file, which
//!   names its author only by the name people see, D2), `name` the name people see, `body` its plain text, `created` when it was made (the
//!   file's UTC date when it has one); `initials` and the `props` register keep what the file
//!   format has besides (local date, paragraph and durable ids, a reply's own range and its
//!   resolved flag, the parent of a reply to a reply, and the formatted text when the plain text
//!   does not say it all), and the thread it was written in (`thread`); a comment's `id` is its
//!   durable id and a thread's its first comment's, which the `.docx` keeps. Their tool ids are
//!   their objects' ids (`comment:<object id>`, `thread:<object id>`), the ids the comment
//!   commands name them by; an object made from a comment with a durable id is made under an id
//!   that durable id gives, so the same file read again gives the same ids.
//!   A comment no thread lists
//!   (two KDM states made one thread at once and one's list won, or the thread was emptied while
//!   it was written) still shows, in that thread or opening one, so no comment is ever lost;
//! - the content holds no comment anchor: paragraphs are written without their `CommentStart`
//!   and `CommentEnd` objects ([`Stripped`]), and comment texts are no parts. A thread's `anchor`
//!   says where its range is instead, in M23's keys only: the paragraph objects the range covers
//!   (`ids`, the first holding its start), their `text` field, the `range` (characters of the
//!   first paragraph's text as read, comment anchors left out, running on past its end with a
//!   paragraph break counting one, as `comment.anchor` makes an anchor) and the text it held
//!   (`quote`, paragraphs joined by a line break). What a `.docx` needs beside it is the thread's
//!   `props` ([`ANCHOR_PROPS`]): `end` (characters into the last paragraph) for a range ending in
//!   another paragraph, `only` (`start` or `end`) for a file's range with one end only, `ranks`
//!   (`{start, end}`: the order of each end among the comment anchors at one place),
//!   `startMarks`/`endMarks` (the anchors' run properties). A reply's own range is the same pair in its `props` (`anchor`, `anchorProps`).
//!   A comment with no range is anchored on the document (`{ids: ["document"]}`), with the text it
//!   was on (`quote`) once that text is gone from the document.
//!
//! Reading places each anchor back into its paragraph: at its range while the text there still
//! reads its quote (of a range across paragraphs, the part in the first), the end of a range
//! across paragraphs at `end` in its last paragraph, else at the occurrence of the quote nearest it (as `@kition/base/kdm`'s
//! `relocateAnchorRange`), else nowhere (the comment stays, with no range). A write rewrites an
//! anchor only when the view's range is not where the stored anchor places it, so typing around a
//! comment does not rewrite it.
//!
//! Character offsets count Unicode scalar values, as everywhere in this crate.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use kition_doc_doc::para::OBJ;
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Block, Blocks, Comment, Document, InlineObject, Paragraph, Part, PartKind, Path, StoryRef, para_block};
use kition_kit::kdm::list::sync_list;
use kition_kit::kdm::{KdmState, ObjectId, Tx};
use kition_kit::session::write_text;
use serde_json::{Map, Value, json};

use crate::ids::{BlockIds, Ids, Known, Minter};
use crate::refs::{Locals, Objects};
use crate::text::{TEXT, char_marks, char_props};
use crate::write::{MAX_DEPTH, same_json};
use crate::{KdmResult, kdm_err, root_id};

/// The reserved type of comment threads (rule M23).
pub const THREAD: &str = "CommentThread";
/// The reserved type of comments (rule M23).
pub const COMMENT: &str = "Comment";

/// The `.docx` anchor details beside an anchor: a thread's `props` register, a reply's
/// `props.anchorProps`.
const ANCHOR_PROPS: &str = "props";

/// Most comments of one thread followed up a reply chain.
const MAX_CHAIN: usize = 64;

/// The comment a comment anchor names, and whether it starts the range.
fn marker(o: &InlineObject) -> Option<(u32, bool)> {
    match o {
        InlineObject::CommentStart { id } => Some((*id, true)),
        InlineObject::CommentEnd { id } => Some((*id, false)),
        _ => None,
    }
}

// --- the content without comments ------------------------------------------------------------

/// The content-only form of documents: paragraphs without their comment anchors, no comment
/// texts, no comments. A block without anchors stays the same `Arc` (so the writer still pairs
/// untouched blocks by identity), and one block is stripped into the same `Arc` every time (so a
/// block both `before` and `after` hold stays one).
/// Each entry keeps its source block (so its address names no other block while it is here) and
/// the write that last used it; a write forgets the entries neither of its documents used.
#[derive(Default)]
pub(crate) struct Stripped {
    done: HashMap<usize, (Arc<Block>, Arc<Block>, u64)>,
    write: u64,
}

impl Stripped {
    /// A new write: [`Stripped::forget_unused`] keeps what it uses from here on.
    pub(crate) fn next_write(&mut self) {
        self.write = self.write.wrapping_add(1);
    }

    /// Forgets the blocks this write did not use.
    pub(crate) fn forget_unused(&mut self) {
        let write = self.write;
        self.done.retain(|_, (_, _, used)| *used == write);
    }

    pub(crate) fn doc(&mut self, doc: &Document) -> Document {
        let body = self.blocks(&doc.body, 0);
        let parts = doc
            .parts
            .iter()
            .filter(|(_, part)| part.kind != PartKind::Comment)
            .map(|(id, part)| (*id, Part { kind: part.kind, blocks: self.blocks(&part.blocks, 0) }))
            .collect();
        // Every other member as it is (the comments not even copied).
        let Document {
            body: _,
            last_section,
            parts: _,
            styles,
            numbering,
            comments: _,
            revisions,
            settings,
            properties,
            sources,
            custom_props_kept,
            theme,
            color_map,
            media,
            passthrough,
            not_here,
        } = doc;
        Document {
            body,
            last_section: last_section.clone(),
            parts,
            styles: styles.clone(),
            numbering: numbering.clone(),
            comments: Default::default(),
            revisions: revisions.clone(),
            settings: settings.clone(),
            properties: properties.clone(),
            sources: sources.clone(),
            custom_props_kept: custom_props_kept.clone(),
            theme: theme.clone(),
            color_map: *color_map,
            media: media.clone(),
            passthrough: passthrough.clone(),
            not_here: not_here.clone(),
        }
    }

    fn blocks(&mut self, blocks: &Blocks, depth: usize) -> Blocks {
        blocks.iter().map(|b| self.block(b, depth)).collect()
    }

    fn block(&mut self, b: &Arc<Block>, depth: usize) -> Arc<Block> {
        let key = Arc::as_ptr(b) as usize;
        if let Some((source, done, used)) = self.done.get_mut(&key)
            && Arc::ptr_eq(source, b)
        {
            *used = self.write;
            return done.clone();
        }
        let out = match &**b {
            Block::Para(p) => match strip_para(p) {
                Some(p) => Arc::new(Block::Para(p)),
                None => b.clone(),
            },
            Block::Table(t) if depth < MAX_DEPTH => {
                let mut table = t.clone();
                let mut changed = false;
                for row in &mut table.rows {
                    for cell in &mut row.cells {
                        let blocks = self.blocks(&cell.blocks, depth + 1);
                        changed |= blocks.iter().zip(&cell.blocks).any(|(x, y)| !Arc::ptr_eq(x, y));
                        cell.blocks = blocks;
                    }
                }
                if changed { Arc::new(Block::Table(table)) } else { b.clone() }
            }
            Block::Table(_) => b.clone(),
        };
        self.done.insert(key, (b.clone(), out.clone(), self.write));
        out
    }
}

/// `p` without its comment anchors, or `None` when it has none.
fn strip_para(p: &Paragraph) -> Option<Paragraph> {
    if !p.objects.iter().any(|o| marker(o).is_some()) {
        return None;
    }
    let mut out = p.clone();
    out.text = String::with_capacity(p.text.len());
    out.objects = Vec::with_capacity(p.objects.len());
    // Bytes each run loses.
    let mut cut = vec![0usize; p.runs.len()];
    let (mut k, mut run, mut run_end) = (0usize, 0usize, p.runs.first().map_or(0, |r| r.len));
    for (at, c) in p.text.char_indices() {
        while run + 1 < p.runs.len() && at >= run_end {
            run += 1;
            run_end = run_end.saturating_add(p.runs.get(run).map_or(0, |r| r.len));
        }
        if c == OBJ {
            let object = p.objects.get(k);
            k += 1;
            if object.and_then(marker).is_some() {
                if let Some(slot) = cut.get_mut(run) {
                    *slot += c.len_utf8();
                }
                continue;
            }
            if let Some(o) = object {
                out.objects.push(o.clone());
            }
        }
        out.text.push(c);
    }
    out.runs = p
        .runs
        .iter()
        .zip(cut)
        .filter_map(|(r, cut)| {
            let len = r.len.saturating_sub(cut);
            (len > 0).then(|| kition_doc_doc::para::Run { len, props: r.props.clone() })
        })
        .collect();
    Some(out)
}

// --- where the view's anchors are --------------------------------------------------------------

/// A comment anchor in the view: its comment, which end, its paragraph's object, its place in
/// the paragraph's text without comment anchors, its rank among the comment anchors at that
/// place, and its run properties.
#[derive(Clone, Debug)]
struct Marker {
    comment: u32,
    start: bool,
    object: ObjectId,
    offset: usize,
    rank: u32,
    props: CharProps,
}

/// The view's comment anchors, and the text (comment anchors left out) of each paragraph that
/// holds one, by object.
#[derive(Default)]
struct Placed {
    markers: Vec<Marker>,
    texts: HashMap<ObjectId, Vec<char>>,
    wanted: Option<HashSet<u32>>,
}

impl Placed {
    /// The anchors of `doc` (only the paragraphs holding an anchor of a comment `wanted` names,
    /// when it is given).
    fn of(doc: &Document, ids: &Ids, wanted: Option<&HashSet<u32>>) -> Self {
        let mut placed = Self { wanted: wanted.cloned(), ..Self::default() };
        placed.blocks(&doc.body, &ids.body, 0);
        for (id, part) in &doc.parts {
            if let Some(part_ids) = ids.parts.get(id) {
                placed.blocks(&part.blocks, &part_ids.blocks, 0);
            }
        }
        placed
    }

    fn blocks(&mut self, blocks: &Blocks, ids: &[BlockIds], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for (block, block_ids) in blocks.iter().zip(ids) {
            match &**block {
                Block::Para(p) => self.para(p, &block_ids.object),
                Block::Table(t) => {
                    let Some(table) = &block_ids.table else { continue };
                    for (row, row_ids) in t.rows.iter().zip(&table.rows) {
                        for (cell, cell_ids) in row.cells.iter().zip(&row_ids.cells) {
                            self.blocks(&cell.blocks, &cell_ids.blocks, depth + 1);
                        }
                    }
                }
            }
        }
    }

    fn para(&mut self, p: &Paragraph, object: &ObjectId) {
        let wanted = |o: &InlineObject| marker(o).is_some_and(|(id, _)| self.wanted.as_ref().is_none_or(|w| w.contains(&id)));
        if !p.objects.iter().any(wanted) {
            return;
        }
        let mut text = Vec::with_capacity(p.text.len());
        let (mut k, mut last): (usize, Option<(usize, u32)>) = (0, None);
        for (at, c) in p.text.char_indices() {
            if c == OBJ {
                let found = p.objects.get(k).and_then(marker);
                k += 1;
                if let Some((comment, start)) = found {
                    let offset = text.len();
                    let rank = match last {
                        Some((o, r)) if o == offset => r + 1,
                        _ => 0,
                    };
                    last = Some((offset, rank));
                    self.markers.push(Marker { comment, start, object: object.clone(), offset, rank, props: props_at(p, at) });
                    continue;
                }
            }
            text.push(c);
        }
        self.texts.insert(object.clone(), text);
    }

    /// Each comment's first start and first end anchor.
    fn ends(&self) -> HashMap<u32, (Option<&Marker>, Option<&Marker>)> {
        let mut out: HashMap<u32, (Option<&Marker>, Option<&Marker>)> = HashMap::new();
        for m in &self.markers {
            let entry = out.entry(m.comment).or_default();
            if m.start {
                entry.0.get_or_insert(m);
            } else {
                entry.1.get_or_insert(m);
            }
        }
        out
    }
}

/// The run properties at byte `at` of `p`.
fn props_at(p: &Paragraph, at: usize) -> CharProps {
    let mut start = 0usize;
    for r in &p.runs {
        if at < start + r.len {
            return r.props.clone();
        }
        start += r.len;
    }
    p.runs.last().map(|r| r.props.clone()).unwrap_or_default()
}

// --- anchors -----------------------------------------------------------------------------------

fn text_of(chars: &[char], start: usize, end: usize) -> String {
    chars.get(start.min(chars.len())..end.min(chars.len())).map(|s| s.iter().collect()).unwrap_or_default()
}

/// The paragraphs of a document in order (body, then each part; tables row by row), each with
/// its story's number and its paragraph: made only when a comment range crosses paragraphs.
struct Flow<'a> {
    order: Vec<(ObjectId, usize, &'a Paragraph)>,
    at: HashMap<ObjectId, usize>,
}

impl<'a> Flow<'a> {
    fn of(doc: &'a Document, ids: &Ids) -> Self {
        fn walk<'a>(blocks: &'a Blocks, ids: &[BlockIds], story: usize, out: &mut Vec<(ObjectId, usize, &'a Paragraph)>, depth: usize) {
            if depth > MAX_DEPTH {
                return;
            }
            for (block, block_ids) in blocks.iter().zip(ids) {
                match &**block {
                    Block::Para(p) => out.push((block_ids.object.clone(), story, p)),
                    Block::Table(t) => {
                        let Some(table) = &block_ids.table else { continue };
                        for (row, row_ids) in t.rows.iter().zip(&table.rows) {
                            for (cell, cell_ids) in row.cells.iter().zip(&row_ids.cells) {
                                walk(&cell.blocks, &cell_ids.blocks, story, out, depth + 1);
                            }
                        }
                    }
                }
            }
        }
        let mut order = Vec::new();
        walk(&doc.body, &ids.body, 0, &mut order, 0);
        for (n, (id, part)) in doc.parts.iter().enumerate() {
            if let Some(part_ids) = ids.parts.get(id) {
                walk(&part.blocks, &part_ids.blocks, n + 1, &mut order, 0);
            }
        }
        let at = order.iter().enumerate().map(|(i, (o, _, _))| (o.clone(), i)).collect();
        Self { order, at }
    }

    /// The paragraphs from `from` to `to`, in order: both and the ones between in one story, else
    /// the two alone.
    fn span(&self, from: &ObjectId, to: &ObjectId) -> Vec<(ObjectId, Option<&'a Paragraph>)> {
        if let (Some(&a), Some(&b)) = (self.at.get(from), self.at.get(to))
            && a < b
            && self.order.get(a).map(|x| x.1) == self.order.get(b).map(|x| x.1)
        {
            return self.order.get(a..=b).unwrap_or_default().iter().map(|(o, _, p)| (o.clone(), Some(*p))).collect();
        }
        let para = |o: &ObjectId| self.at.get(o).and_then(|i| self.order.get(*i)).map(|x| x.2);
        vec![(from.clone(), para(from)), (to.clone(), para(to))]
    }
}

/// The anchor of a range between `start` and `end` (either may be missing), in M23's keys only,
/// and the `.docx` details beside it (see the module docs).
fn anchor_of(
    start: Option<&Marker>,
    end: Option<&Marker>,
    placed: &Placed,
    flow: Option<&Flow<'_>>,
    objects: &Objects,
) -> KdmResult<(Value, Option<Value>)> {
    let empty = Vec::new();
    let text = |o: &ObjectId| placed.texts.get(o).unwrap_or(&empty);
    let mut a = Map::new();
    let mut props = Map::new();
    let (ids, range, quote): (Vec<ObjectId>, (usize, usize), String) = match (start, end) {
        (None, None) => return Ok((json!({ "ids": [root_id().as_str()] }), None)),
        (Some(s), Some(e)) if s.object == e.object => (vec![s.object.clone()], (s.offset, e.offset), text_of(text(&s.object), s.offset, e.offset)),
        (Some(s), Some(e)) => {
            let span = flow.map_or_else(|| vec![(s.object.clone(), None), (e.object.clone(), None)], |f| f.span(&s.object, &e.object));
            let chars = |o: &ObjectId, p: Option<&Paragraph>| -> Vec<char> {
                match placed.texts.get(o) {
                    Some(t) => t.clone(),
                    None => p.map(|p| p.text.chars().collect()).unwrap_or_default(),
                }
            };
            let last = span.len().saturating_sub(1);
            let (mut length, mut lines) = (0usize, Vec::with_capacity(span.len()));
            for (i, (o, p)) in span.iter().enumerate() {
                let t = chars(o, *p);
                let (from, to) = (if i == 0 { s.offset.min(t.len()) } else { 0 }, if i == last { e.offset.min(t.len()) } else { t.len() });
                if i < last {
                    length += t.len() + 1;
                }
                lines.push(text_of(&t, from, to));
            }
            props.insert("end".into(), json!(e.offset));
            // Every paragraph but the last whole, each with its break, then the end in the last;
            // counted from the first paragraph's start, as `range.start` is.
            let range_end = length.saturating_add(e.offset);
            (span.into_iter().map(|(o, _)| o).collect(), (s.offset, range_end.max(s.offset)), lines.join("\n"))
        }
        (Some(s), None) => {
            props.insert("only".into(), json!("start"));
            (vec![s.object.clone()], (s.offset, s.offset), String::new())
        }
        (None, Some(e)) => {
            props.insert("only".into(), json!("end"));
            (vec![e.object.clone()], (e.offset, e.offset), String::new())
        }
    };
    a.insert("ids".into(), Value::Array(ids.iter().map(object_str).collect()));
    a.insert("field".into(), json!(TEXT));
    a.insert("range".into(), json!({ "start": range.0, "end": range.1 }));
    if !quote.is_empty() {
        a.insert("quote".into(), json!(quote));
    }
    let ranks = (start.map_or(0, |m| m.rank), end.map_or(0, |m| m.rank));
    if ranks != (0, 0) {
        props.insert("ranks".into(), json!({ "start": ranks.0, "end": ranks.1 }));
    }
    for (key, m) in [("startMarks", start), ("endMarks", end)] {
        if let Some(m) = m
            && !m.props.is_empty()
        {
            let marks = char_marks(&m.props, objects)?;
            props.insert(key.into(), Value::Object(marks.into_iter().collect()));
        }
    }
    Ok((Value::Object(a), (!props.is_empty()).then_some(Value::Object(props))))
}

/// Where `range` is in `text` now: itself while the text there still reads `quote`, else the
/// occurrence of `quote` nearest its start, else `None`. Without a quote, the range as it is if
/// it still fits. Kition platform rule M23; `@kition/base/kdm`'s `relocateAnchorRange`.
pub(crate) fn relocate(start: usize, end: usize, quote: Option<&str>, text: &[char]) -> Option<(usize, usize)> {
    let quote: Vec<char> = quote.unwrap_or("").chars().collect();
    if quote.is_empty() {
        return (start.max(end) <= text.len()).then_some((start, end));
    }
    if text.get(start..end).is_some_and(|s| s == quote.as_slice()) {
        return Some((start, end));
    }
    let mut best: Option<usize> = None;
    if quote.len() <= text.len() {
        for at in 0..=text.len() - quote.len() {
            if text.get(at..at + quote.len()) == Some(quote.as_slice()) && best.is_none_or(|b| at.abs_diff(start) < b.abs_diff(start)) {
                best = Some(at);
            }
        }
    }
    best.map(|at| (at, at + quote.len()))
}

fn range_of(anchor: &Value) -> Option<(usize, usize)> {
    let r = anchor.get("range")?;
    let n = |key: &str| r.get(key).and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok());
    Some((n("start")?, n("end")?))
}

/// An anchor's ids.
fn ids_of(anchor: &Value) -> Vec<ObjectId> {
    anchor.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(ObjectId::from_string).collect()
}

/// What of `anchor` (with its `range`) is looked for in its first paragraph: the range and the
/// quote there (of a range across paragraphs, the quote's first line, up to the paragraph's end).
fn first_part(anchor: &Value, range: (usize, usize)) -> (usize, usize, Option<&str>) {
    let quote = anchor.get("quote").and_then(Value::as_str);
    if ids_of(anchor).len() > 1 {
        let line = quote.map(|q| q.split('\n').next().unwrap_or(""));
        (range.0, range.0 + line.map_or(0, |l| l.chars().count()), line)
    } else {
        (range.0, range.1, quote)
    }
}

/// `stored` with its range moved to where it is in `texts` now (unchanged when it cannot be
/// placed): what [`write`] compares a freshly made anchor with.
fn relocated(stored: &Value, texts: &HashMap<ObjectId, Vec<char>>) -> Value {
    let mut out = stored.clone();
    let Some(object) = ids_of(stored).into_iter().next() else { return out };
    let (Some(range), Some(text)) = (range_of(stored), texts.get(&object)) else { return out };
    let (from, to, quote) = first_part(stored, range);
    if let Some((s, e)) = relocate(from, to, quote, text)
        && let Some(map) = out.as_object_mut()
    {
        let end = if ids_of(stored).len() > 1 { (range.1 + s).saturating_sub(range.0) } else { e };
        map.insert("range".into(), json!({ "start": s, "end": end }));
    }
    out
}

/// The anchor of a thread with no range in the content: on the document, with the words `stored`
/// says it was on, so a thread whose text is gone still says what it was about.
fn placeless(stored: &Value) -> Value {
    let mut anchor = Map::new();
    anchor.insert("ids".into(), json!([root_id().as_str()]));
    if let Some(quote) = stored.get("quote").filter(|quote| quote.as_str().is_some_and(|quote| !quote.is_empty())) {
        anchor.insert("quote".into(), quote.clone());
    }
    Value::Object(anchor)
}

/// `fresh`, or `stored` when that places the range at the same place.
fn keep_stored(stored: &Value, fresh: Value, texts: &HashMap<ObjectId, Vec<char>>) -> Value {
    if !stored.is_null() && (same_json(stored, &fresh) || same_json(&relocated(stored, texts), &fresh)) { stored.clone() } else { fresh }
}

// --- plain text of a comment -------------------------------------------------------------------

/// A comment's text as plain text: its paragraphs' text (inline objects left out), one per line.
fn plain(blocks: &Blocks) -> String {
    fn walk(blocks: &Blocks, out: &mut Vec<String>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for b in blocks {
            match &**b {
                Block::Para(p) => out.push(p.text.chars().filter(|c| *c != OBJ).collect()),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, out, depth + 1)),
            }
        }
    }
    let mut lines = Vec::new();
    walk(blocks, &mut lines, 0);
    lines.join("\n")
}

/// The text Kition Doc makes a comment of from plain text: a paragraph per line.
fn blocks_of(text: &str) -> Blocks {
    text.split('\n').map(|line| para_block(Paragraph::with_text(line, CharProps::default()))).collect()
}

// --- write -------------------------------------------------------------------------------------

/// [`write`] when only ranges may have moved (`same`'s comments and their texts are `after`'s):
/// the anchors of the threads, and the own ranges of the replies, whose markers are in a paragraph
/// that changed. `None` (nothing written) when `ids` does not know every comment and thread.
fn ranges_only(tx: &mut Tx<'_>, same: &Same<'_>, after: &Document, ids: &Ids, objects: &Objects) -> KdmResult<Option<bool>> {
    let known = after.comments.keys().all(|id| {
        ids.comments.get(id).is_some_and(|o| tx.exists(o)) && (root_of(after, *id) != *id || ids.threads.get(id).is_some_and(|t| tx.exists(t)))
    });
    if !known {
        return Ok(None);
    }
    let moved: HashSet<u32> = same.moved.iter().copied().filter(|id| after.comments.contains_key(id)).collect();
    if moved.is_empty() {
        return Ok(Some(false));
    }
    let placed = Placed::of(after, ids, Some(&moved));
    let ends = placed.ends();
    let across = ends.values().any(|(s, e)| matches!((s, e), (Some(s), Some(e)) if s.object != e.object));
    let flow = across.then(|| Flow::of(after, ids));
    let anchor = |id: u32| -> KdmResult<Option<(Value, Option<Value>)>> {
        match ends.get(&id) {
            Some((s, e)) => anchor_of(*s, *e, &placed, flow.as_ref(), objects).map(Some),
            None => Ok(None),
        }
    };
    let empty: Blocks = Vec::new();
    let mut wrote = false;
    for id in &moved {
        let Some(c) = after.comments.get(id) else { continue };
        let root = root_of(after, *id);
        if root == *id {
            let Some(thread) = ids.threads.get(id) else { continue };
            crate::counters::thread_anchor();
            let stored = tx.get(thread, "anchor")?;
            let (fresh_anchor, fresh_props) = anchor(*id)?.unwrap_or_else(|| (placeless(&stored), None));
            wrote |= set(tx, thread, "anchor", keep_stored(&stored, fresh_anchor, &placed.texts))?;
            wrote |= set(tx, thread, ANCHOR_PROPS, fresh_props.unwrap_or(Value::Null))?;
            continue;
        }
        // A reply's own range is in its registers.
        let Some(object) = ids.comments.get(id) else { continue };
        let parent = c.parent.filter(|p| *p != root && after.comments.contains_key(p)).and_then(|p| ids.comments.get(&p));
        let blocks = after.parts.get(&c.part).map_or(&empty, |p| &p.blocks);
        let mut fields = registers(c, ids.threads.get(&root), parent, anchor(*id)?, blocks, objects, false)?;
        if let Some(Value::Object(props)) = fields.get_mut("props")
            && let Some(fresh_anchor) = props.get("anchor").cloned()
        {
            let stored = tx.get(object, "props")?.get("anchor").cloned().unwrap_or(Value::Null);
            props.insert("anchor".into(), keep_stored(&stored, fresh_anchor, &placed.texts));
        }
        for (field, v) in fields {
            wrote |= set(tx, object, &field, v)?;
        }
    }
    Ok(Some(wrote))
}

/// Each thread's comments in `doc`, by the comment that opens it, in comment order.
fn members_of(doc: &Document) -> BTreeMap<u32, Vec<u32>> {
    let mut members: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for id in doc.comments.keys() {
        members.entry(root_of(doc, *id)).or_default().push(*id);
    }
    members
}

/// What two views of a document have alike for the comments (see [`write`]).
struct Same<'a> {
    before: &'a Document,
    after: &'a Document,
    /// Comments whose range markers are in a paragraph that is not the same in both (an edit
    /// there, or the markers come or gone), or whose range runs across paragraphs.
    moved: HashSet<u32>,
}

/// A paragraph holding comment markers: by its tool id, else by its `Arc`'s address.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ParaKey {
    Id(u32),
    At(usize),
}

impl<'a> Same<'a> {
    fn of(before: Option<&'a Document>, after: &'a Document, remap: bool) -> Option<Self> {
        let before = before.filter(|_| !remap)?;
        let mut moved = HashSet::new();
        // The usual edit: the same stories with the same number of blocks, most the same `Arc`s.
        if let Some(changed) = Self::side_by_side(before, after, &mut moved) {
            if changed {
                // A range across paragraphs reads the paragraphs between its ends too.
                Self::across(before, &mut moved);
                Self::across(after, &mut moved);
            }
            return Some(Self { before, after, moved });
        }
        let (was, now) = (Self::paragraphs(before, &mut moved), Self::paragraphs(after, &mut moved));
        for (mine, other) in [(&was, &now), (&now, &was)] {
            for (key, (block, markers)) in mine {
                let same = other.get(key).is_some_and(|(o, _)| Arc::ptr_eq(o, block) || o == block);
                if !same {
                    moved.extend(markers.iter().map(|(id, _)| *id));
                }
            }
        }
        // A range across paragraphs: its quote reads the paragraphs between, which are not
        // looked at here.
        for markers in [&was, &now] {
            let mut first: HashMap<u32, ParaKey> = HashMap::new();
            for (key, (_, list)) in markers.iter() {
                for (id, _) in list {
                    if *first.entry(*id).or_insert(*key) != *key {
                        moved.insert(*id);
                    }
                }
            }
        }
        Some(Self { before, after, moved })
    }

    /// Compares the stories block by block when they have the same blocks in number (else `None`):
    /// the comments with a marker in a block that is not the same `Arc` go into `moved`. Answers
    /// whether some block differs.
    fn side_by_side(before: &Document, after: &Document, moved: &mut HashSet<u32>) -> Option<bool> {
        fn markers(b: &Block, moved: &mut HashSet<u32>, depth: usize) {
            match b {
                Block::Para(p) => moved.extend(p.objects.iter().filter_map(marker).map(|(id, _)| id)),
                Block::Table(t) if depth <= MAX_DEPTH => {
                    t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).for_each(|b| markers(b, moved, depth + 1))
                }
                Block::Table(_) => {}
            }
        }
        fn stories(doc: &Document) -> impl Iterator<Item = &Blocks> {
            std::iter::once(&doc.body).chain(doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(_, p)| &p.blocks))
        }
        let keys = |doc: &Document| {
            doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(k, p)| (*k, p.kind, p.blocks.len())).collect::<Vec<_>>()
        };
        if before.body.len() != after.body.len() || keys(before) != keys(after) {
            return None;
        }
        let mut changed = false;
        for (was, now) in stories(before).zip(stories(after)) {
            for (x, y) in was.iter().zip(now) {
                if !Arc::ptr_eq(x, y) {
                    changed = true;
                    markers(x, moved, 0);
                    markers(y, moved, 0);
                }
            }
        }
        Some(changed)
    }

    /// The comments of `doc` whose markers are in two paragraphs go into `moved`.
    fn across(doc: &Document, moved: &mut HashSet<u32>) {
        fn walk(blocks: &Blocks, first: &mut HashMap<u32, usize>, moved: &mut HashSet<u32>, n: &mut usize, depth: usize) {
            if depth > MAX_DEPTH {
                return;
            }
            for b in blocks {
                match &**b {
                    Block::Para(p) => {
                        *n += 1;
                        for (id, _) in p.objects.iter().filter_map(marker) {
                            if *first.entry(id).or_insert(*n) != *n {
                                moved.insert(id);
                            }
                        }
                    }
                    Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, first, moved, n, depth + 1)),
                }
            }
        }
        let (mut first, mut n) = (HashMap::new(), 0usize);
        walk(&doc.body, &mut first, moved, &mut n, 0);
        for part in doc.parts.values().filter(|p| p.kind != PartKind::Comment) {
            walk(&part.blocks, &mut first, moved, &mut n, 0);
        }
    }

    /// Whether every comment's text is the same blocks in both.
    fn texts(&self) -> bool {
        self.after.comments.values().all(|c| match (self.before.parts.get(&c.part), self.after.parts.get(&c.part)) {
            (Some(x), Some(y)) => x.blocks.len() == y.blocks.len() && x.blocks.iter().zip(&y.blocks).all(|(p, q)| Arc::ptr_eq(p, q) || p == q),
            (None, None) => true,
            _ => false,
        })
    }

    /// The paragraphs holding comment markers, with their markers. Comments in two paragraphs with one tool id go into `clash` (neither is known to be as it
    /// was).
    fn paragraphs<'d>(doc: &'d Document, clash: &mut HashSet<u32>) -> HashMap<ParaKey, (&'d Arc<Block>, Vec<(u32, bool)>)> {
        type Out<'d> = HashMap<ParaKey, (&'d Arc<Block>, Vec<(u32, bool)>)>;
        fn walk<'d>(blocks: &'d Blocks, out: &mut Out<'d>, clash: &mut HashSet<u32>, depth: usize) {
            if depth > MAX_DEPTH {
                return;
            }
            for b in blocks {
                match &**b {
                    Block::Para(p) => {
                        let markers: Vec<(u32, bool)> = p.objects.iter().filter_map(marker).collect();
                        if !markers.is_empty() {
                            let key = p.props.para_id.map_or(ParaKey::At(Arc::as_ptr(b) as usize), ParaKey::Id);
                            clash.extend(markers.iter().map(|(id, _)| *id).filter(|_| out.contains_key(&key)));
                            if let Some((_, other)) = out.get(&key) {
                                clash.extend(other.iter().map(|(id, _)| *id));
                            }
                            out.entry(key).or_insert((b, markers));
                        }
                    }
                    Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, out, clash, depth + 1)),
                }
            }
        }
        let mut out = HashMap::new();
        walk(&doc.body, &mut out, clash, 0);
        for part in doc.parts.values().filter(|p| p.kind != PartKind::Comment) {
            walk(&part.blocks, &mut out, clash, 0);
        }
        out
    }

    /// Whether comment `id` is in both, the same, with the same text, its range where it was.
    fn comment(&self, id: u32) -> bool {
        let (Some(was), Some(now)) = (self.before.comments.get(&id), self.after.comments.get(&id)) else { return false };
        fn text(doc: &Document, part: u32) -> Option<&Blocks> {
            doc.parts.get(&part).map(|p| &p.blocks)
        }
        was == now
            && !self.moved.contains(&id)
            && match (text(self.before, was.part), text(self.after, now.part)) {
                (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| Arc::ptr_eq(p, q) || p == q),
                (None, None) => true,
                _ => false,
            }
    }
}

/// The comment that opens `id`'s thread: up its parents while they are comments of `doc`.
/// Creates a thread's or comment's object (`ty`) under the id its comment's durable id
/// (`w16cid:durableId`, hex digits, read without regard to case) gives: [`ObjectId::derived`] of the
/// object's type and that id, so a file read again into a new KDM state gives its comments the
/// same objects, and the ids the comment commands name them by (`thread:<object id>`,
/// `comment:<object id>`) stay those a `mirror` comments part holds; under a fresh id when it has
/// no durable id, or when that id is taken. The durable id itself stays the file's, in the
/// comment's `props`.
fn create_keyed(tx: &mut Tx<'_>, ty: &str, durable: &str, fields: Map<String, Value>) -> KdmResult<ObjectId> {
    let key = durable.trim().to_ascii_uppercase();
    if !key.is_empty()
        && let Ok(object) = tx.create_with_id(ty, &ObjectId::derived(ty, &key), fields.clone())
    {
        return Ok(object);
    }
    tx.create(ty, fields)
}

fn root_of(doc: &Document, id: u32) -> u32 {
    let mut at = id;
    for _ in 0..MAX_CHAIN {
        match doc.comments.get(&at).and_then(|c| c.parent) {
            Some(parent) if parent != at && doc.comments.contains_key(&parent) => at = parent,
            _ => break,
        }
    }
    at
}

fn object_str(o: &ObjectId) -> Value {
    Value::String(o.as_str().to_owned())
}

/// Sets `object.field` to `v` unless it holds it. Answers whether it wrote.
fn set(tx: &mut Tx<'_>, object: &ObjectId, field: &str, v: Value) -> KdmResult<bool> {
    if same_json(&tx.get(object, field)?, &v) {
        return Ok(false);
    }
    tx.set(object, field, v)?;
    Ok(true)
}

/// A comment's registers (rule M23 and this kit's own), as written.
fn registers(
    c: &Comment,
    thread: Option<&ObjectId>,
    parent: Option<&ObjectId>,
    own_anchor: Option<(Value, Option<Value>)>,
    blocks: &Blocks,
    objects: &Objects,
    root: bool,
) -> KdmResult<Map<String, Value>> {
    crate::counters::registers();
    // The author is who wrote it (a principal id); a comment read from a file has only the name
    // people see (D2), so its author is empty and the name is `name`.
    let author = c.author_id.clone();
    // When it was made, one ISO 8601 time: the file's UTC time where it gave one. The file's own
    // spelling of its local time is kept beside it (written back) only where it differs.
    let created = if c.date_utc.is_empty() { c.date.clone() } else { c.date_utc.clone() };
    let mut props = Map::new();
    // Beside a UTC time the local one is kept even when the two read alike (a writer in UTC), so
    // the UTC time is still known as one.
    if c.date != created || !c.date_utc.is_empty() {
        props.insert("date".into(), json!(c.date));
    }
    // Its author is among the people without an account (the file says it, or a save will).
    if c.in_people {
        props.insert("inPeople".into(), json!(true));
    }
    if !c.para_id.is_empty() {
        props.insert("paragraphId".into(), json!(c.para_id));
    }
    if !c.durable_id.is_empty() {
        props.insert("durableId".into(), json!(c.durable_id));
    }
    if !root && c.resolved {
        props.insert("resolved".into(), json!(true));
    }
    if let Some(thread) = thread {
        props.insert("thread".into(), object_str(thread));
    }
    if let Some(parent) = parent {
        props.insert("replyTo".into(), object_str(parent));
    }
    if let Some((anchor, details)) = own_anchor {
        props.insert("anchor".into(), anchor);
        if let Some(details) = details {
            props.insert("anchorProps".into(), details);
        }
    }
    if *blocks != blocks_of(&plain(blocks)) {
        let mut v = serde_json::to_value(blocks).map_err(kdm_err)?;
        crate::text::tidy(&mut v);
        props.insert("blocks".into(), objects.translated(v));
    }
    let mut out = Map::new();
    // Its tool id: its durable id, which the file keeps.
    out.insert("id".into(), if c.durable_id.is_empty() { Value::Null } else { json!(c.durable_id) });
    out.insert("author".into(), json!(author));
    out.insert("name".into(), if c.author.is_empty() { Value::Null } else { json!(c.author) });
    // When it was made: left out when the file gave no date.
    out.insert("created".into(), if created.is_empty() { Value::Null } else { json!(created) });
    out.insert("initials".into(), if c.initials.is_empty() { Value::Null } else { json!(c.initials) });
    out.insert("props".into(), if props.is_empty() { Value::Null } else { Value::Object(props) });
    // Who its text mentions, and what it suggests its thread's text become.
    out.insert("mentions".into(), if c.mentions.is_empty() { Value::Null } else { serde_json::to_value(&c.mentions).map_err(kdm_err)? });
    out.insert(
        "suggest".into(),
        match &c.suggest {
            Some(suggest) => serde_json::to_value(suggest).map_err(kdm_err)?,
            None => Value::Null,
        },
    );
    Ok(out)
}

/// The number in `before` of each comment of `after` that was there. A file read again may number its
/// comments anew, and the durable id it keeps says which is which. One that has no such id, there or
/// here, keeps its number, unless that is another's by its durable id.
fn numbers_before(before: &Document, after: &Document) -> HashMap<u32, u32> {
    fn by_key(doc: &Document) -> HashMap<u32, Option<u32>> {
        let mut out = HashMap::new();
        for (id, c) in &doc.comments {
            if let Some(key) = c.durable_key() {
                out.entry(key).and_modify(|held| *held = None).or_insert(Some(*id));
            }
        }
        out
    }
    let (old, new) = (by_key(before), by_key(after));
    let mut out: HashMap<u32, u32> = new.iter().filter_map(|(key, id)| Some(((*id)?, old.get(key).copied().flatten()?))).collect();
    let taken: HashSet<u32> = out.values().copied().collect();
    // A comment whose durable id is its own is that one, not another of the same number.
    let own = |keys: &HashMap<u32, Option<u32>>, c: &Comment| c.durable_key().is_some_and(|key| keys.get(&key).is_some_and(Option::is_some));
    for (id, c) in &after.comments {
        let Some(was) = before.comments.get(id).filter(|_| !taken.contains(id)) else { continue };
        if !(own(&old, was) && own(&new, c)) {
            out.entry(*id).or_insert(*id);
        }
    }
    out
}

/// Writes the comments of `after` (the view; `before` the view `ids` described) as threads, with
/// `ids`' content objects already those of `after`; leaves `ids`' comment maps describing `after`.
/// Answers whether it wrote.
pub(crate) fn write(tx: &mut Tx<'_>, before: Option<&Document>, after: &Document, ids: &mut Ids, objects: &Objects, remap: bool) -> KdmResult<bool> {
    // What `before` and `after` have alike is not written again: a comment whose fields and text
    // are the same and whose range markers sit in the same paragraphs (the same `Arc`s), a thread
    // whose comments all are. With no comment changed, nothing is read either.
    let same = Same::of(before, after, remap);
    // The comments and their texts as they were, each known: only the threads and replies whose
    // markers sit in a paragraph that changed are written, and nothing else is read.
    if let Some(same) = &same
        && same.before.comments == after.comments
        && same.texts()
        && let Some(wrote) = ranges_only(tx, same, after, ids, objects)?
    {
        return Ok(wrote);
    }
    let kept: HashSet<u32> = same.as_ref().map(|same| after.comments.keys().copied().filter(|id| same.comment(*id)).collect()).unwrap_or_default();
    let unchanged = |id: u32| kept.contains(&id);
    // Threads: one per comment that opens one, holding it and its replies.
    let members = members_of(after);
    // A thread all of whose comments are as they were, the same ones as before.
    let before_members = before.map(members_of).unwrap_or_default();
    let thread_unchanged = |root: u32, members: &[u32]| {
        before_members.get(&root).is_some_and(|was| was.as_slice() == members) && members.iter().all(|id| unchanged(*id))
    };
    if same.is_some()
        && before.is_some_and(|b| b.comments.len() == after.comments.len())
        && kept.len() == after.comments.len()
        && after.comments.keys().all(|id| ids.comments.contains_key(id))
        && members.keys().all(|root| ids.threads.contains_key(root))
    {
        return Ok(false);
    }
    // Only the anchors of the threads written again are worked out.
    let wanted: Option<HashSet<u32>> = same
        .as_ref()
        .map(|_| members.iter().filter(|(root, list)| !thread_unchanged(**root, list)).flat_map(|(_, list)| list.iter().copied()).collect());
    let placed = Placed::of(after, ids, wanted.as_ref());
    let ends = placed.ends();
    // The paragraphs in order, when a range crosses paragraphs.
    let across = ends.values().any(|(s, e)| matches!((s, e), (Some(s), Some(e)) if s.object != e.object));
    let flow = across.then(|| Flow::of(after, ids));
    let old_comments = std::mem::take(&mut ids.comments);
    let old_threads = std::mem::take(&mut ids.threads);
    let mut old_bodies = std::mem::take(&mut ids.comment_bodies);
    let mut wrote = false;
    let anchor = |id: u32| -> KdmResult<Option<(Value, Option<Value>)>> {
        match ends.get(&id) {
            Some((s, e)) => anchor_of(*s, *e, &placed, flow.as_ref(), objects).map(Some),
            None => Ok(None),
        }
    };

    // Comments: the same object while the comment is.
    let was = before.map(|before| numbers_before(before, after)).unwrap_or_default();
    let mut comments: BTreeMap<u32, ObjectId> = BTreeMap::new();
    let mut fresh: Vec<u32> = Vec::new();
    for id in after.comments.keys() {
        match was.get(id).and_then(|was| old_comments.get(was)) {
            Some(object) if tx.exists(object) => {
                comments.insert(*id, object.clone());
            }
            _ => fresh.push(*id),
        }
    }

    let mut threads: BTreeMap<u32, ObjectId> = BTreeMap::new();
    for (root, list) in &members {
        let Some(c) = after.comments.get(root) else { continue };
        let old_root = was.get(root).copied();
        let kept = old_root.and_then(|root| old_threads.get(&root)).filter(|t| comments.contains_key(root) && tx.exists(t)).cloned();
        // The comment that opened the thread is gone and an answer opens it now: the same thread.
        let kept = kept.or_else(|| {
            let old_root = old_root?;
            let opened = before.map(|b| root_of(b, old_root)).filter(|opener| *opener != old_root && !was.values().any(|kept| kept == opener))?;
            old_threads.get(&opened).filter(|t| tx.exists(t) && !threads.values().any(|taken| taken == *t)).cloned()
        });
        if let Some(thread) = kept.as_ref().filter(|_| thread_unchanged(*root, list)) {
            threads.insert(*root, thread.clone());
            continue;
        }
        crate::counters::thread_anchor();
        let stored = kept.as_ref().map(|thread| tx.get(thread, "anchor")).transpose()?.unwrap_or(Value::Null);
        let (fresh_anchor, fresh_props) = anchor(*root)?.unwrap_or_else(|| (placeless(&stored), None));
        // Its first comment's durable id, which the `.docx` keeps (`w16cid:durableId`).
        let thread_id = if c.durable_id.is_empty() { Value::Null } else { json!(c.durable_id) };
        let thread = match kept {
            Some(thread) => {
                wrote |= set(tx, &thread, "anchor", keep_stored(&stored, fresh_anchor, &placed.texts))?;
                wrote |= set(tx, &thread, ANCHOR_PROPS, fresh_props.unwrap_or(Value::Null))?;
                wrote |= set(tx, &thread, "resolved", json!(c.resolved))?;
                wrote |= set(tx, &thread, "id", thread_id)?;
                thread
            }
            None => {
                let mut fields = Map::new();
                fields.insert("anchor".into(), fresh_anchor);
                if let Some(details) = fresh_props {
                    fields.insert(ANCHOR_PROPS.into(), details);
                }
                fields.insert("resolved".into(), json!(c.resolved));
                if !thread_id.is_null() {
                    fields.insert("id".into(), thread_id);
                }
                wrote = true;
                create_keyed(tx, THREAD, &c.durable_id, fields)?
            }
        };
        threads.insert(*root, thread);
    }

    let empty: Blocks = Vec::new();
    let blocks_for = |c: &Comment| after.parts.get(&c.part).map_or(&empty, |p| &p.blocks);
    let thread_of = |id: u32| threads.get(&root_of(after, id));
    let fresh_set: HashSet<u32> = fresh.iter().copied().collect();
    // New comments first, so a reply can name its parent's object.
    for id in &fresh {
        let Some(c) = after.comments.get(id) else { continue };
        let mut fields = registers(c, thread_of(*id), None, None, blocks_for(c), objects, true)?;
        fields.retain(|_, v| !v.is_null());
        let object = create_keyed(tx, COMMENT, &c.durable_id, fields)?;
        comments.insert(*id, object);
        wrote = true;
    }
    let mut bodies: BTreeMap<u32, String> = BTreeMap::new();
    for (id, c) in &after.comments {
        let Some(object) = comments.get(id).cloned() else { continue };
        let is_new = fresh_set.contains(id);
        let root = root_of(after, *id);
        // As it was, in the thread and under the parent it was: its registers and text are.
        let parent_kept = c.parent.is_none_or(|p| p == root || !after.comments.contains_key(&p) || unchanged(p));
        if !is_new
            && unchanged(*id)
            && parent_kept
            && threads.get(&root) == old_threads.get(&root)
            && let Some(body) = old_bodies.remove(id)
        {
            bodies.insert(*id, body);
            continue;
        }
        let parent = c.parent.filter(|p| *p != root && after.comments.contains_key(p)).and_then(|p| comments.get(&p));
        let blocks = blocks_for(c);
        let mut fields = registers(c, thread_of(*id), parent, if root == *id { None } else { anchor(*id)? }, blocks, objects, root == *id)?;
        // A reply's own range stays as stored while it is where the stored one places it.
        if let Some(Value::Object(props)) = fields.get_mut("props")
            && let Some(fresh_anchor) = props.get("anchor").cloned()
        {
            let stored = if is_new { Value::Null } else { tx.get(&object, "props")?.get("anchor").cloned().unwrap_or(Value::Null) };
            props.insert("anchor".into(), keep_stored(&stored, fresh_anchor, &placed.texts));
        }
        for (field, v) in fields {
            if !(is_new && v.is_null()) {
                wrote |= set(tx, &object, &field, v)?;
            }
        }
        let body = plain(blocks);
        let old = if is_new { "" } else { was.get(id).and_then(|was| old_bodies.get(was)).map_or("", String::as_str) };
        if body != old {
            write_text(tx, &object, "body", old, &body).map_err(kdm_err)?;
            wrote = true;
        }
        bodies.insert(*id, body);
    }
    let live: HashSet<&ObjectId> = comments.values().collect();
    for object in old_comments.values() {
        if !live.contains(object) && tx.exists(object) {
            tx.delete(object)?;
            wrote = true;
        }
    }

    // Each thread lists its comments: in the order it lists them, then the new ones in the
    // view's order; the comment that opens it first.
    for (root, members) in &members {
        let Some(thread) = threads.get(root) else { continue };
        if threads.get(root) == old_threads.get(root) && thread_unchanged(*root, members) {
            continue;
        }
        let wanted: Vec<ObjectId> = members.iter().filter_map(|id| comments.get(id).cloned()).collect();
        let wanted_set: HashSet<&ObjectId> = wanted.iter().collect();
        let opener = comments.get(root).cloned();
        let mut order: Vec<ObjectId> = opener.iter().cloned().collect();
        let mut listed: HashSet<ObjectId> = order.iter().cloned().collect();
        for o in tx.list_items(thread, "comments")? {
            if wanted_set.contains(&o) && listed.insert(o.clone()) {
                order.push(o);
            }
        }
        for o in wanted {
            if listed.insert(o.clone()) {
                order.push(o);
            }
        }
        wrote |= sync_list(tx, thread, "comments", &order)? > 0;
    }
    // A thread whose opening comment is gone is emptied, not deleted: a reply someone made to it
    // concurrently still lands in its list, and then opens it (a comment is never lost to a
    // concurrent delete of its thread). A reader skips a thread with no comment.
    let live: HashSet<&ObjectId> = threads.values().collect();
    for thread in old_threads.values() {
        if !live.contains(thread) && tx.exists(thread) {
            wrote |= sync_list(tx, thread, "comments", &[])? > 0;
        }
    }
    ids.comments = comments;
    ids.threads = threads;
    ids.comment_bodies = bodies;
    Ok(wrote)
}

// --- read --------------------------------------------------------------------------------------

/// The local id minters a read shares with the rest of the reader.
pub(crate) struct Minters {
    pub comments: Minter,
    pub parts: Minter,
}

/// A comment anchor to place in a paragraph: where, which end of which comment, its rank, its
/// run properties.
struct Placement {
    offset: usize,
    rank: u32,
    /// The comment's object: orders anchors at one place the same in every KDM state.
    key: String,
    comment: u32,
    start: bool,
    props: CharProps,
}

fn string(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Reads the comment threads into `doc` (its comments, their texts as parts) and places their
/// anchors in its paragraphs (`ids` describes `doc`'s content).
pub(crate) fn read(
    kdm_state: &KdmState,
    doc: &mut Document,
    ids: &mut Ids,
    minters: &mut Minters,
    known: &Known,
    locals: &mut Locals,
    seen: &mut HashSet<ObjectId>,
) -> KdmResult<()> {
    let types = &kdm_state.schema().types;
    if !types.contains_key(THREAD) {
        return Ok(());
    }
    // Every thread with its comments: each comment once (a concurrent delete may leave a deleted
    // one listed).
    let mut threads: Vec<(ObjectId, Vec<ObjectId>)> = Vec::new();
    let mut listed: HashSet<ObjectId> = HashSet::new();
    let mut found = kdm_state.objects_of_type(THREAD);
    found.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for thread in found {
        let mut items = Vec::new();
        for item in kdm_state.list(&thread, "comments")? {
            if kdm_state.exists(&item) && kdm_state.object_type(&item).is_ok_and(|ty| ty == COMMENT) && listed.insert(item.clone()) {
                items.push(item);
            }
        }
        threads.push((thread, items));
    }
    // A comment no thread lists (its thread's list was replaced by a concurrent one: two
    // KDM states made one thread at once; or it was deleted while the comment was made) is never
    // lost: it shows in the thread it was made in (its `props.thread`), else opens one.
    let mut orphans: Vec<(String, ObjectId)> = kdm_state
        .objects_of_type(COMMENT)
        .into_iter()
        .filter(|o| !listed.contains(o) && !seen.contains(o))
        .map(|o| (kdm_state.get(&o, "created").ok().and_then(|c| c.as_str().map(str::to_owned)).unwrap_or_default(), o))
        .collect();
    orphans.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.as_str().cmp(b.1.as_str())));
    for (_, orphan) in orphans {
        let home = kdm_state.get(&orphan, "props").ok().and_then(|p| string(&p, "thread")).map(ObjectId::from_string);
        match home.as_ref().and_then(|h| threads.iter_mut().find(|(t, _)| t == h)) {
            Some((_, items)) => items.push(orphan),
            None => threads.push((home.filter(|h| kdm_state.exists(h)).unwrap_or_else(|| orphan.clone()), vec![orphan])),
        }
    }
    // In the order they were opened (their first comment's `created`, then id).
    let mut threads: Vec<(String, ObjectId, Vec<ObjectId>)> = threads
        .into_iter()
        .filter_map(|(thread, items)| {
            let opened = kdm_state.get(items.first()?, "created").ok()?.as_str().unwrap_or("").to_owned();
            Some((opened, thread, items))
        })
        .collect();
    threads.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.as_str().cmp(b.1.as_str())));

    let mut placements: Vec<(ObjectId, Value, Value, u32)> = Vec::new();
    for (_, thread, items) in threads {
        let local: Vec<u32> = items
            .iter()
            .map(|item| {
                let id = minters.comments.mint(known.comments.get(item).copied());
                locals.comments.insert(item.as_str().to_owned(), id);
                id
            })
            .collect();
        let root = local.first().copied().unwrap_or(0);
        // A comment that opens a thread no object holds (see above) has no thread's fields.
        let is_thread = kdm_state.exists(&thread) && kdm_state.object_type(&thread).is_ok_and(|ty| ty == THREAD);
        let resolved = is_thread && kdm_state.get(&thread, "resolved")?.as_bool().unwrap_or(false);
        for (n, (item, id)) in items.iter().zip(&local).enumerate() {
            seen.insert(item.clone());
            let props = kdm_state.get(item, "props")?;
            let author = kdm_state.get(item, "author")?.as_str().unwrap_or("").to_owned();
            let name = kdm_state.get(item, "name")?.as_str().map(str::to_owned);
            let created = kdm_state.get(item, "created")?.as_str().unwrap_or("").to_owned();
            let body = kdm_state.text(item, "body")?;
            let blocks = props
                .get("blocks")
                .cloned()
                .and_then(|mut v| {
                    locals.translate(&mut v);
                    serde_json::from_value::<Blocks>(v).ok()
                })
                .filter(|b| plain(b) == body)
                .unwrap_or_else(|| blocks_of(&body));
            let part = minters.parts.mint(known.parts.get(item).copied());
            doc.parts.insert(part, Part { kind: PartKind::Comment, blocks });
            let parent = (n > 0).then(|| {
                string(&props, "replyTo").and_then(|o| locals.comments.get(&o).copied()).filter(|p| local.contains(p) && p != id).unwrap_or(root)
            });
            let comment = Comment {
                // A file supplies only the name. Keep the stored principal even when
                // an unnamed agent uses its id as its display name.
                author: name.unwrap_or_default(),
                author_id: author,
                initials: kdm_state.get(item, "initials")?.as_str().unwrap_or("").to_owned(),
                date: string(&props, "date").unwrap_or_else(|| created.clone()),
                parent,
                resolved: if n == 0 { resolved } else { props.get("resolved").and_then(Value::as_bool).unwrap_or(false) },
                part,
                para_id: string(&props, "paragraphId").unwrap_or_default(),
                durable_id: string(&props, "durableId").unwrap_or_default(),
                // A local time kept beside `created` says the file gave a UTC time too.
                date_utc: if props.get("date").is_some() { created.clone() } else { String::new() },
                in_people: props.get("inPeople").and_then(Value::as_bool).unwrap_or(false),
                mentions: serde_json::from_value(kdm_state.get(item, "mentions")?).unwrap_or_default(),
                suggest: serde_json::from_value(kdm_state.get(item, "suggest")?).ok().flatten(),
            };
            doc.comments.insert(*id, comment);
            ids.comments.insert(*id, item.clone());
            ids.comment_bodies.insert(*id, body);
            let (anchor, details) = match n {
                0 if is_thread => (kdm_state.get(&thread, "anchor")?, kdm_state.get(&thread, ANCHOR_PROPS)?),
                0 => (Value::Null, Value::Null),
                _ => (props.get("anchor").cloned().unwrap_or(Value::Null), props.get("anchorProps").cloned().unwrap_or(Value::Null)),
            };
            if anchor.is_object() {
                placements.push((item.clone(), anchor, details, *id));
            }
        }
        if is_thread {
            ids.threads.insert(root, thread);
        }
    }
    place(doc, ids, &placements, locals);
    Ok(())
}

/// Where each paragraph object is in `doc` (its story and path), with its text.
fn paragraphs(doc: &Document, ids: &Ids) -> HashMap<ObjectId, (StoryRef, Path)> {
    fn walk(blocks: &[BlockIds], story: StoryRef, path: &mut Vec<u32>, out: &mut HashMap<ObjectId, (StoryRef, Path)>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for (i, b) in blocks.iter().enumerate() {
            path.push(u32::try_from(i).unwrap_or(u32::MAX));
            match &b.table {
                None => {
                    out.insert(b.object.clone(), (story, Path(path.clone())));
                    // A merged paragraph shows in its holder.
                    for m in &b.merged {
                        out.insert(m.object.clone(), (story, Path(path.clone())));
                    }
                }
                Some(t) => {
                    for (r, row) in t.rows.iter().enumerate() {
                        for (c, cell) in row.cells.iter().enumerate() {
                            path.push(u32::try_from(r).unwrap_or(u32::MAX));
                            path.push(u32::try_from(c).unwrap_or(u32::MAX));
                            walk(&cell.blocks, story, path, out, depth + 1);
                            path.truncate(path.len().saturating_sub(2));
                        }
                    }
                }
            }
            path.pop();
        }
    }
    let mut out = HashMap::new();
    walk(&ids.body, StoryRef::Body, &mut Vec::new(), &mut out, 0);
    for (id, part) in &ids.parts {
        if doc.parts.contains_key(id) {
            walk(&part.blocks, StoryRef::Part(*id), &mut Vec::new(), &mut out, 0);
        }
    }
    out
}

/// How many paragraphs, from an anchor's own on, its range is looked for in.
const FOLLOWING: usize = 32;

/// The paragraph of `run` (paragraphs and their lengths, in order) that place `pos` of their
/// texts put together, a paragraph break counting one, is in, and the place in it. The place
/// before a break is the end of the paragraph, as a file puts an anchor there.
fn locate(run: &[((StoryRef, Path), usize)], pos: usize) -> ((StoryRef, Path), usize) {
    let mut at = pos;
    for (i, (place, len)) in run.iter().enumerate() {
        if at <= *len || i + 1 == run.len() {
            return (place.clone(), at.min(*len));
        }
        at -= len + 1;
    }
    run.first().map_or(((StoryRef::Body, Path::top(0)), 0), |(place, _)| (place.clone(), 0))
}

/// Places the anchors (`(comment object, anchor, its .docx details, comment)`) in `doc`'s
/// paragraphs.
pub(crate) fn place(doc: &mut Document, ids: &Ids, anchors: &[(ObjectId, Value, Value, u32)], locals: &Locals) {
    if anchors.is_empty() {
        return;
    }
    let where_is = paragraphs(doc, ids);
    let text = |doc: &Document, at: &(StoryRef, Path)| -> Option<Vec<char>> { Some(doc.para(at.0, &at.1)?.text.chars().collect()) };
    let marks = |v: Option<&Value>| -> CharProps {
        match v {
            Some(Value::Object(map)) => char_props(&map.clone().into_iter().collect(), locals),
            _ => CharProps::default(),
        }
    };
    let mut by_para: BTreeMap<(StoryRef, Path), Vec<Placement>> = BTreeMap::new();
    for (key, anchor, details, comment) in anchors {
        let ids = ids_of(anchor);
        let Some(object) = ids.first() else { continue };
        let (Some(range), Some(at)) = (range_of(anchor), where_is.get(object).cloned()) else { continue };
        // The paragraph and the ones after it in its story or cell, joined by a break: a
        // paragraph split since the anchor was made (here or concurrently) holds the rest of its
        // text in the next ones.
        // A range across paragraphs is found by its part in the first one; its end moves with it.
        let (from, to, quote) = first_part(anchor, range);
        // The paragraph alone when the range is still exactly where it says (nearly always), so
        // the paragraphs after it are not read for every thread.
        let alone = text(doc, &at).is_some_and(|t| match quote.filter(|q| !q.is_empty()) {
            Some(q) => t.get(from..to).is_some_and(|s| s.iter().copied().eq(q.chars())),
            None => from.max(to) <= t.len(),
        });
        let mut run: Vec<((StoryRef, Path), usize)> = Vec::new();
        let mut chars: Vec<char> = Vec::new();
        for i in 0..if alone { 1 } else { FOLLOWING } {
            let next = (at.0, at.1.with_last(at.1.last() + i));
            let Some(t) = text(doc, &next) else { break };
            if i > 0 {
                chars.push('\n');
            }
            run.push((next, t.len()));
            chars.extend(t);
        }
        let Some((start, found_to)) = relocate(from, to, quote, &chars) else { continue };
        let end = if ids.len() > 1 { (range.1 + start).saturating_sub(range.0) } else { found_to };
        let ranks = details.get("ranks");
        let rank = |end: &str| ranks.and_then(|r| r.get(end)).and_then(Value::as_u64).and_then(|r| u32::try_from(r).ok()).unwrap_or(0);
        let only = details.get("only").and_then(Value::as_str);
        if only != Some("end") {
            let (place, offset) = locate(&run, start);
            by_para.entry(place).or_default().push(Placement {
                offset,
                rank: rank("start"),
                key: key.as_str().to_owned(),
                comment: *comment,
                start: true,
                props: marks(details.get("startMarks")),
            });
        }
        if only == Some("start") {
            continue;
        }
        // A range across paragraphs ends `end` characters into its last one.
        let other = ids.last().filter(|_| ids.len() > 1).and_then(|last| {
            let place = where_is.get(last)?.clone();
            let len = text(doc, &place)?.len();
            Some((place, details.get("end").and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok()).unwrap_or(len).min(len)))
        });
        let (place, offset) = match other {
            Some(found) => found,
            None => locate(&run, if only == Some("end") { start } else { end }),
        };
        by_para.entry(place).or_default().push(Placement {
            offset,
            rank: rank("end"),
            key: key.as_str().to_owned(),
            comment: *comment,
            start: false,
            props: marks(details.get("endMarks")),
        });
    }
    for ((story, path), mut list) in by_para {
        // In order, then inserted last first, so every offset still counts in the text as read.
        list.sort_by(|a, b| (a.offset, a.rank, &a.key, !a.start).cmp(&(b.offset, b.rank, &b.key, !b.start)));
        let Ok(p) = doc.para_mut(story, &path) else { continue };
        let chars: Vec<usize> = p.text.char_indices().map(|(at, _)| at).chain(std::iter::once(p.text.len())).collect();
        for m in list.iter().rev() {
            let Some(&at) = chars.get(m.offset.min(chars.len().saturating_sub(1))) else { continue };
            let object = if m.start { InlineObject::CommentStart { id: m.comment } } else { InlineObject::CommentEnd { id: m.comment } };
            let _ = p.insert_object(at, object, &m.props);
        }
    }
}
