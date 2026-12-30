//! Comment anchors for a host that keeps comment threads itself (Kit UI protocol 2.6 section 7k,
//! capability `comment-anchors`): the selection as an anchor the host stores with a new thread,
//! and where each stored anchor is in this view now, after any edits since.
//!
//! An anchor is KitCommon's one structure, `{ ids, field?, range?, page?, quote?, label? }` (the
//! same for the kit's own comment threads, `comment.list`). Here `ids` are the paragraph objects the
//! selection covers in the document's KDM state (the first holds `range.start`), `range` is in
//! KDM state text offsets of the first id's text field (comment anchors left out, as presence's
//! positions) and runs on past its end, a paragraph break counting one, and `quote` is the selected
//! text (paragraphs joined by a line break, objects and control characters left out, at most 500
//! characters). Without a KDM state the only id is [`BODY`] (or [`PART`] and the story's number) and
//! `range` counts in the story's text read the same way.
//!
//! The host keeps the anchor as it was made; the document moves on. So an anchor is found again
//! from all it says: the quote where the range says (the KDM state's ids follow their paragraph
//! through edits elsewhere), else the occurrence of the quote nearest there, else its start and
//! end around an edit inside it, else the range in its paragraph while the paragraph is there.

use kdm_model::kition_kit::kdm::ObjectId;
use kition_doc_doc::para::OBJ;
use kition_doc_doc::{InlineObject, Path, Pos, StoryRef};
use serde_json::{Value, json};

use super::presence::{part_of, to_bytes, to_chars};
use crate::{CmdResult, CommandSpec, Session};

/// The id of the body's text when the document has no KDM state.
pub const BODY: &str = "doc:body";
/// The prefix of a header's, footer's or text box's text when the document has no KDM state.
pub const PART: &str = "doc:part:";
/// At most this many ids, and characters of a quote (the protocol's limits).
const MAX_IDS: usize = 256;
const MAX_QUOTE: usize = 500;
/// The comments part cuts a quote at 500 UTF-16 units, one less where the last is half a character.
const CUT_UNITS: usize = 499;
/// At most this many anchors are found in one call, or one for each of the document's comments
/// when it has more: every thread of a document is found at once.
const MAX_ANCHORS: usize = 1024;
/// The members of an anchor: `ids` and `range` a caller writes, the others `comment.anchor` and
/// `comment.list` answer beside them (`label` is the place's name while a comment is written).
const MEMBERS: [&str; 7] = ["ids", "range", "field", "quote", "page", "at", "label"];
/// How a caller writes a place.
const FORM: &str = r#"{"ids": ["para:1A2B3C4D"], "range": {"start": 0, "end": 3}} (`ids` the paragraphs in order, as doc_inspect lists them; `range` the characters from the first one's start, a paragraph's end counted as one, left out for all of their text), or the whole anchor comment.list or comment.anchor answers"#;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("comment.anchor", "Selection as Comment Anchor", "Comments", anchor)
            .params(
                r#"{} → {ids: [object], field, range: {start, end}, quote, page, at: {page, x, y, height}} | null (the selection as a comment anchor, KitCommon CM-C3; page is the page's id, "page:<n>" counted from 1, at is where the selection starts in this view in page points, its page the page's id too; null for a caret)"#,
            )
            .pure(),
        CommandSpec::new("comment.locate", "Locate Comment Anchors", "Comments", locate)
            .params(
                r#"{"anchors": [{ids: [object], field?, range?: {start, end}, quote?, page?}]} → [{found, exact, text, page, at: {page, x, y, height} | null, rects: [{page, x, y, width, height}]}] (where each host comment anchor is in this view now, after edits: exact when its quote is still where its range says; every page is the page's id, "page:<n>" counted from 1)"#,
            )
            .pure(),
    ]
}

/// Whether `c` stays out of a quote: control characters but tabs and line breaks, and the
/// bidirectional formatting characters the protocol refuses (UI-V6).
fn left_out(c: char) -> bool {
    (c.is_control() && c != '\t' && c != '\n')
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}')
}

/// A story's text as quotes read it: each character with its paragraph (an index into `paths`)
/// and byte offset there, a line break (at the paragraph's end) between paragraphs.
struct Flow {
    story: StoryRef,
    paths: Vec<Path>,
    chars: Vec<char>,
    at: Vec<(usize, usize)>,
    /// Where each paragraph is in `paths`.
    index: std::collections::HashMap<Path, usize>,
    /// Each paragraph's length as a range counts it (KDM state characters: objects included,
    /// comment anchors not), and how many such characters and breaks come before it.
    lens: Vec<usize>,
    starts: Vec<usize>,
}

impl Flow {
    /// Where paragraph `path` is among the story's paragraphs.
    fn para(&self, path: &Path) -> Option<usize> {
        self.index.get(path).copied()
    }

    fn new(s: &Session, story: StoryRef) -> Self {
        let paths = s.doc.para_paths(story);
        let mut chars = Vec::new();
        let mut at = Vec::new();
        let mut before = 0usize;
        let (mut lens, mut starts) = (Vec::with_capacity(paths.len()), Vec::with_capacity(paths.len()));
        let mut counted = 0usize;
        for (i, path) in paths.iter().enumerate() {
            if i > 0 {
                // The break is the end of the paragraph before it.
                chars.push('\n');
                at.push((i - 1, before));
                counted = counted.saturating_add(1);
            }
            starts.push(counted);
            let Some(p) = s.doc.para(story, path) else {
                lens.push(0);
                before = 0;
                continue;
            };
            let len = to_chars(p, p.text.len());
            lens.push(len);
            counted = counted.saturating_add(len);
            before = p.text.len();
            for (off, c) in p.text.char_indices() {
                if c == OBJ || left_out(c) {
                    continue;
                }
                chars.push(c);
                at.push((i, off));
            }
        }
        // The end of the story, so a range may end there.
        let last = paths.len().saturating_sub(1);
        at.push((last, paths.last().and_then(|path| s.doc.para(story, path)).map_or(0, |p| p.text.len())));
        let index = paths.iter().enumerate().map(|(i, p)| (p.clone(), i)).collect();
        Self { story, paths, chars, at, index, lens, starts }
    }

    /// The flow index of byte offset `off` of paragraph `para`: its first character at or after it.
    fn index(&self, para: usize, off: usize) -> usize {
        self.at.partition_point(|&(p, o)| (p, o) < (para, off)).min(self.chars.len())
    }

    /// The position of flow index `i` (the story's end past the last character).
    fn pos(&self, s: &Session, i: usize) -> Option<Pos> {
        let &(para, off) = self.at.get(i).or(self.at.last())?;
        let path = self.paths.get(para)?.clone();
        Some(s.doc.clamp(&Pos { story: self.story, path, off }))
    }

    /// The characters before byte offset `off` of paragraph `para`, counted as a range counts them:
    /// KDM state characters (objects included, comment anchors not) and one per paragraph break.
    fn count(&self, s: &Session, para: usize, off: usize) -> usize {
        let before = self.paths.get(para).and_then(|path| s.doc.para(self.story, path)).map_or(0, |p| to_chars(p, off));
        self.starts.get(para).copied().unwrap_or(0).saturating_add(before)
    }

    /// The position `count` such characters into the story, after the comment anchors there.
    fn place(&self, s: &Session, count: usize) -> Option<Pos> {
        let (para, mut off) = story_offset(s, self, count)?;
        let path = self.paths.get(para)?.clone();
        let p = s.doc.para(self.story, &path)?;
        while p.object_at(off).is_some_and(InlineObject::is_comment_marker) {
            off += OBJ.len_utf8();
        }
        Some(s.doc.clamp(&Pos { story: self.story, path, off }))
    }

    fn text(&self, from: usize, to: usize) -> String {
        self.chars.get(from.min(to)..to.min(self.chars.len())).map(|c| c.iter().collect()).unwrap_or_default()
    }

    /// Every flow index where `needle` starts.
    fn find_all(&self, needle: &[char]) -> Vec<usize> {
        let Some(first) = needle.first() else { return Vec::new() };
        if needle.len() > self.chars.len() {
            return Vec::new();
        }
        (0..=self.chars.len() - needle.len())
            .filter(|&i| self.chars.get(i) == Some(first) && self.chars.get(i..i + needle.len()) == Some(needle))
            .collect()
    }

    /// Characters from `from` to `to`, counted as a range counts them ([`Self::count`]).
    fn range_len(&self, s: &Session, from: &Pos, to: &Pos) -> usize {
        let Some(a) = self.para(&from.path) else { return 0 };
        let Some(b) = self.para(&to.path) else { return 0 };
        self.count(s, b, to.off).saturating_sub(self.count(s, a, from.off))
    }
}

fn story_id(story: StoryRef) -> String {
    match story {
        StoryRef::Body => BODY.to_owned(),
        StoryRef::Part(id) => format!("{PART}{id}"),
    }
}

/// The story an id without a KDM state names.
fn story_of(id: &str) -> Option<StoryRef> {
    if id == BODY {
        return Some(StoryRef::Body);
    }
    id.strip_prefix(PART)?.parse().ok().map(StoryRef::Part)
}

/// KDM state offset `chars` of `story`'s text read as one (paragraphs joined by a break) as a place.
fn story_offset(s: &Session, flow: &Flow, chars: usize) -> Option<(usize, usize)> {
    // The last paragraph that starts at or before it: each starts after the one before it.
    let i = flow.starts.partition_point(|&start| start <= chars).checked_sub(1)?;
    let within = chars.saturating_sub(flow.starts.get(i).copied()?);
    if within > flow.lens.get(i).copied()? {
        return None;
    }
    let p = s.doc.para(flow.story, flow.paths.get(i)?)?;
    Some((i, to_bytes(p, within)))
}

/// Where a range of `length` characters from `from` (a place as [`story_offset`] counts it) ends in
/// the flow. A range counts the objects it covers and the flow does not, so its end is looked for
/// in the range's own count.
fn range_end(s: &Session, flow: &Flow, from: usize, length: usize) -> usize {
    story_offset(s, flow, from.saturating_add(length)).map_or(flow.chars.len(), |(para, off)| flow.index(para, off))
}

/// `a`..`b` (one story) as an anchor (KitCommon CM-C3): the paragraph objects it covers, the
/// text range in the first one's text, the quoted text and its page (from 1, as a string). A
/// caret's anchor has an empty range and quote. None where the story has no such paragraph.
pub fn anchor_of(s: &mut Session, a: &Pos, b: &Pos) -> Option<Value> {
    if a.story != b.story {
        return None;
    }
    let page = s.layout().caret_on(a, s.page_hint).map_or(s.page_hint, |c| c.page);
    anchor_in(s, &mut Flows::default(), a, b, page)
}

/// [`anchor_of`] on page `page` (from 0), with the stories' flows `flows` read once for many
/// anchors (`comment.list`'s every thread).
pub(crate) fn anchor_in<'s>(s: &'s Session, flows: &mut Flows<'s>, a: &Pos, b: &Pos, page: usize) -> Option<Value> {
    if a.story != b.story {
        return None;
    }
    let (pa, pb, quote, length) = {
        let flow = flows.of(s, a.story);
        let pa = flow.para(&a.path)?;
        let pb = flow.para(&b.path)?;
        let (fa, fb) = (flow.index(pa, a.off), flow.index(pb, b.off));
        let quote: String = flow.text(fa, fb).chars().take(MAX_QUOTE).collect();
        (pa, pb, quote, flow.range_len(s, a, b))
    };
    let mut ids: Vec<String> = Vec::new();
    let start;
    let kdm_state = s.kdm().map(|kdm| kdm.model().ids());
    let offset = s.doc.para_at(a).map_or(0, |p| to_chars(p, a.off));
    let first = flows.positions(s).and_then(|positions| positions.text_position(part_of(a.story), &a.path.0, offset));
    let flow = flows.of(s, a.story);
    if let (Some(model), Some((object, offset))) = (kdm_state, first) {
        start = offset;
        ids.push(object.as_str().to_owned());
        for path in flow.paths.get(pa..=pb).unwrap_or_default() {
            if ids.len() >= MAX_IDS {
                break;
            }
            if let Some(object) = model.block_at(part_of(a.story), &path.0) {
                let object = object.as_str().to_owned();
                if !ids.contains(&object) {
                    ids.push(object);
                }
            }
        }
    } else {
        // No KDM state: the story's text read as one.
        let before = Pos { story: a.story, path: flow.paths.first().cloned().unwrap_or_else(|| Path::top(0)), off: 0 };
        start = flow.range_len(s, &before, a);
        ids.push(story_id(a.story));
    }
    let mut anchor = json!({
        "ids": ids,
        "field": "text",
        "range": { "start": start, "end": start.saturating_add(length) },
        // The page by its part id (`page:2`), as a link and a target name it.
        "page": kition_doc_doc::ids::page(page + 1),
    });
    if !quote.is_empty() {
        anchor["quote"] = json!(quote);
    }
    Some(anchor)
}

/// Where `anchor` (the one structure, as [`anchor_of`] makes it) is in the document now: its start
/// and end, found as [`locate`] finds a host's anchors.
pub fn range_of(s: &Session, anchor: &Value) -> Option<(Pos, Pos)> {
    let mut flows = Flows::default();
    let (story, from, to, _) = resolve(s, &mut flows, anchor)?;
    let flow = flows.of(s, story);
    Some((flow.pos(s, from)?, flow.pos(s, to)?))
}

/// Where the `anchor` a caller gives a comment is, or why it is no place. One that has its words (as
/// `comment.list` and `comment.anchor` answer it) is found by them as [`range_of`] finds it. Any
/// other is where its `ids` and `range` say and nowhere else: what it leaves out or gets wrong is not
/// filled in, and a range that does not fit is not cut. So is one whose words are gone. What a caller
/// gives beside the words is checked first: only the paragraphs of a whole one may be gone.
pub fn given(s: &Session, anchor: &Value) -> Result<(Pos, Pos), String> {
    named(s, anchor).map_err(|why| format!("`anchor`: {why}; write {FORM}"))
}

fn named(s: &Session, anchor: &Value) -> Result<(Pos, Pos), String> {
    let nowhere = || "no such place in the document".to_owned();
    let (range, whole) = written(anchor)?;
    let mut flows = Flows::default();
    let mut said = within(s, &mut flows, anchor, range, whole);
    if !words_of(anchor).is_empty() {
        if !whole {
            said = Ok(said?);
        }
        let gone = |why: &str| format!("the document does not have its `quote`{why}");
        let (story, from, to, fit) = resolve(s, &mut flows, anchor).ok_or_else(|| gone(""))?;
        let flow = flows.of(s, story);
        let index = |count: usize| story_offset(s, flow, count).map(|(para, off)| flow.index(para, off));
        if fit == Fit::Gone {
            range.ok_or_else(|| gone(""))?;
            said = said.map_err(|why| gone(&format!(", and {why}")));
        } else if !matches!(said, Ok((at, a, b)) if at == story && index(a) == Some(from) && index(b) == Some(to)) {
            // Its range has other words now, or more of them.
            return flow.pos(s, from).zip(flow.pos(s, to)).ok_or_else(nowhere);
        }
    }
    // Its range counts the objects in it and beside its words, which the words do not tell.
    let (story, from, to) = said?;
    let flow = flows.of(s, story);
    flow.place(s, from).zip(flow.place(s, to)).ok_or_else(nowhere)
}

/// The `range` of an anchor a caller gives, checked with the anchor's other members: only those an
/// anchor has, `ids` a list of ids, the page a page's id, and both ends of a range, the end after the
/// start. And whether the anchor is a whole one, as [`anchor_in`] makes it: with its range and its page.
/// One without words is a caret where a comment is on an empty paragraph, or on a point.
fn written(anchor: &Value) -> Result<(Option<(usize, usize)>, bool), String> {
    let members = anchor.as_object().ok_or("it is an object")?;
    if let Some(other) = members.keys().find(|name| !MEMBERS.contains(&name.as_str())) {
        return Err(format!("it has no `{other}`"));
    }
    let ids = members.get("ids").ok_or("`ids` names no paragraph")?;
    match ids.as_array() {
        Some(ids) if ids.is_empty() => return Err("`ids` names no paragraph".into()),
        Some(ids) if ids.iter().all(Value::is_string) => {}
        _ => return Err(format!("`ids` is {ids}: a list of ids")),
    }
    let page = members.get("page").filter(|page| !page.is_null());
    if let Some(page) = page.filter(|page| page.as_str().and_then(kition_doc_doc::ids::parse_page).is_none()) {
        return Err(format!("`page` is {page}: a page's id, \"page:1\""));
    }
    let Some(range) = members.get("range").filter(|range| !range.is_null()) else { return Ok((None, false)) };
    let end = |name: &str| range.get(name).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    let (Some(start), Some(stop), Some(2)) = (end("start"), end("end"), range.as_object().map(serde_json::Map::len)) else {
        return Err(format!("`range` is {range}: it has a `start` and an `end`, characters counted from 0"));
    };
    if stop < start || stop == start && (page.is_none() || !words_of(anchor).is_empty()) {
        return Err(no_characters(start, stop));
    }
    Ok((Some((start, stop)), page.is_some()))
}

fn no_characters(start: usize, stop: usize) -> String {
    format!("`range` starts at {start} and ends at {stop}: the end is after the start")
}

/// Where character `start` of the text field of object `id` shows: its story, and the characters
/// before it there ([`Flow::count`]). None past the text the field shows.
fn of_field<'s>(s: &'s Session, flows: &mut Flows<'s>, id: &str, start: usize) -> Option<(StoryRef, usize)> {
    let object = object_named(s, id)?;
    let positions = flows.positions(s)?;
    let (part, path, chars) = positions.view_position(&object, start)?;
    // It answers the nearest place that shows for one that does not.
    positions.text_position(part, &path, chars).filter(|(shown, at)| *shown == object && *at == start)?;
    let story = part.map_or(StoryRef::Body, StoryRef::Part);
    let flow = flows.of(s, story);
    let para = flow.para(&Path(path))?;
    Some((story, flow.starts.get(para)?.saturating_add(chars)))
}

/// Whether a comment is on the point before character `at` of `flow`'s story ([`Flow::count`]): a file
/// can have one there, without words, and its anchor is a place when it is given back.
fn comment_at(s: &Session, flow: &Flow, at: usize) -> bool {
    let count = |pos: &Pos| flow.para(&pos.path).filter(|_| pos.story == flow.story).map(|para| flow.count(s, para, pos.off));
    super::review::thread_places(s).iter().any(|(a, b)| count(a) == Some(at) && count(b) == Some(at))
}

/// Whether `id` names an object merged into paragraph `para` of `flow`, not the paragraph's own.
fn merged(s: &Session, flow: &Flow, para: usize, id: &str) -> bool {
    let own = flow.paths.get(para).zip(s.kdm()).and_then(|(path, kdm)| kdm.model().ids().block_at(part_of(flow.story), &path.0));
    own.zip(object_named(s, id)).is_some_and(|(own, object)| object != *own)
}

/// Where the paragraphs `anchor` names, or characters `range` of them, are in their story, counted as
/// a range counts ([`Flow::count`]), or why there is no such place: every id is a paragraph's, each
/// paragraph follows the one before it, and the range ends in their text. The range of a `whole` anchor
/// starts in the text field of the first one's object ([`anchor_in`]), which can show anywhere in a
/// paragraph, and so does one on an object merged into another paragraph; any other a caller writes, in
/// the paragraph as it reads. A story's id is a whole one's, or one for its words.
fn within<'s>(
    s: &'s Session,
    flows: &mut Flows<'s>,
    anchor: &Value,
    range: Option<(usize, usize)>,
    whole: bool,
) -> Result<(StoryRef, usize, usize), String> {
    let ids: Vec<&str> = anchor.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let first = *ids.first().ok_or("`ids` names no paragraph")?;
    let in_story = story_of(first).filter(|_| ids.len() == 1 && (whole || !words_of(anchor).is_empty()));
    // The first paragraph, how far into it its object's text starts (one merged into another
    // paragraph starts inside it), and the last.
    let (story, a, before, b) = if let Some(story) = in_story {
        let last = flows.of(s, story).paths.len().checked_sub(1).ok_or_else(|| format!("`{first}` is not in the document"))?;
        (story, 0, 0, last)
    } else {
        let mut places = Vec::with_capacity(ids.len());
        for id in &ids {
            let place = object_named(s, id).and_then(|object| flows.positions(s)?.view_position(&object, 0));
            let place = place.and_then(|(part, path, before)| {
                let story = part.map_or(StoryRef::Body, StoryRef::Part);
                Some((story, flows.of(s, story).para(&Path(path))?, before))
            });
            places.push(place.ok_or_else(|| format!("`{id}` is no paragraph of the document"))?);
        }
        for (pair, id) in places.windows(2).zip(ids.iter().skip(1)) {
            if let [(story, at, _), (next_story, next, _)] = pair
                && (story != next_story || !(*at..=at.saturating_add(1)).contains(next))
            {
                return Err(format!("`{id}` is not the paragraph after the one named before it"));
            }
        }
        let (Some(&(story, a, before)), Some(&(_, b, _))) = (places.first(), places.last()) else { return Err("`ids` names no paragraph".into()) };
        (story, a, before, b)
    };
    let by_field = in_story.is_none() && (whole || merged(s, flows.of(s, story), a, first));
    let shown = range.filter(|_| by_field).map(|(start, _)| of_field(s, flows, first, start));
    let flow = flows.of(s, story);
    let start_of = |para: usize| flow.starts.get(para).copied().unwrap_or(0);
    let end = start_of(b).saturating_add(flow.lens.get(b).copied().unwrap_or(0));
    let text = start_of(a).saturating_add(before);
    let Some((start, stop)) = range else { return Ok((story, start_of(a), end)) };
    let from = match shown {
        None => Some(text.saturating_add(start)),
        Some(shown) => shown.filter(|(at, _)| *at == story).map(|(_, from)| from),
    };
    let to = from.unwrap_or_else(|| text.saturating_add(start)).saturating_add(stop - start);
    if to > end {
        let count = end.saturating_sub(text);
        return Err(format!("`range` ends at {stop}, and the text `ids` names has {count} characters"));
    }
    let from = from.ok_or_else(|| format!("`range` starts at {start}, where `{first}` has no text"))?;
    let empty = || story_offset(s, flow, from).is_some_and(|(para, _)| flow.lens.get(para) == Some(&0));
    if start == stop && !empty() && !comment_at(s, flow, from) {
        return Err(no_characters(start, stop));
    }
    Ok((story, from, to))
}

/// `pos` as a count of its story's characters before it, comment markers left out (what
/// [`pos_at`] reads back after markers are taken out or put in).
pub fn index_of(s: &Session, pos: &Pos) -> usize {
    let flow = Flow::new(s, pos.story);
    flow.para(&pos.path).map_or(0, |para| flow.count(s, para, pos.off))
}

/// The place `index` characters into `story` (as [`index_of`] counts them).
pub fn pos_at(s: &Session, story: StoryRef, index: usize) -> Option<Pos> {
    Flow::new(s, story).place(s, index)
}

/// `comment.anchor`: the selection as an anchor for a new comment thread a host keeps, with where
/// it starts in this view (`at`); null for a caret.
fn anchor(s: &mut Session, _: &Value) -> CmdResult {
    if s.sel.is_collapsed() {
        return Ok(Value::Null);
    }
    let (a, b) = s.sel.ordered();
    let Some(mut anchor) = anchor_of(s, &a, &b) else { return Ok(Value::Null) };
    let caret = s.layout().caret_on(&a, s.page_hint);
    anchor["at"] = caret.map_or(Value::Null, |c| json!({ "page": kition_doc_doc::ids::page(c.page + 1), "x": c.x, "y": c.top, "height": c.height }));
    Ok(anchor)
}

/// The stories' flows a call has read, each read once, and the KDM state's text positions found
/// through one shared [`Positions`] (each block list's shape built once).
#[derive(Default)]
pub(crate) struct Flows<'s>(Vec<Flow>, Option<kdm_model::Positions<'s>>);

impl<'s> Flows<'s> {
    /// The KDM state's text positions, when the document has a KDM state.
    fn positions(&mut self, s: &'s Session) -> Option<&mut kdm_model::Positions<'s>> {
        if self.1.is_none() {
            self.1 = s.kdm().map(|kdm| kdm_model::Positions::new(kdm.model().ids()));
        }
        self.1.as_mut()
    }

    fn of(&mut self, s: &Session, story: StoryRef) -> &Flow {
        let i = match self.0.iter().position(|f| f.story == story) {
            Some(i) => i,
            None => {
                self.0.push(Flow::new(s, story));
                self.0.len() - 1
            }
        };
        &self.0[i]
    }
}

/// The object `id` names: a paragraph's by the id an agent reads it by (`para:1F3542F4`, as every
/// reply to one names objects), any other by its own.
fn object_named(s: &Session, id: &str) -> Option<ObjectId> {
    if kition_doc_doc::ids::parse_paragraph(id).is_none() {
        return Some(ObjectId::from_string(id));
    }
    let state = s.kdm()?.kdm_state();
    state.tool_ids().resolve(id, |object| state.exists(object)).ok()
}

fn range_start_and_length(value: &Value) -> (Option<usize>, Option<usize>) {
    let range = value.get("range");
    let bound = |key: &str| range.and_then(|r| r.get(key)).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    let (start, end) = (bound("start"), bound("end"));
    (start, start.zip(end).map(|(a, b)| b.saturating_sub(a)))
}

/// Where an anchor's range says it is now: its story, and where the range starts and ends in
/// that story's flow (`None` for an anchor whose ids name nothing shown here).
fn expected<'s>(s: &'s Session, flows: &mut Flows<'s>, value: &Value) -> Option<(StoryRef, Option<usize>, Option<usize>)> {
    let ids: Vec<&str> = value.get("ids").and_then(Value::as_array).map(|ids| ids.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let first = *ids.first()?;
    let (start, length) = range_start_and_length(value);
    if let Some(story) = story_of(first) {
        let flow = flows.of(s, story);
        let from = start.unwrap_or(0);
        let at = story_offset(s, flow, from).map(|(p, off)| flow.index(p, off));
        return Some((story, at, at.map(|_| range_end(s, flow, from, length.unwrap_or(0)))));
    }
    let positions = flows.positions(s)?;
    let (part, path, chars) = positions.view_position(&object_named(s, first)?, start.unwrap_or(0))?;
    let last = ids.last().and_then(|id| positions.view_position(&object_named(s, id)?, usize::MAX)).map(|(_, path, _)| path);
    let story = part.map_or(StoryRef::Body, StoryRef::Part);
    let flow = flows.of(s, story);
    let para = flow.para(&Path(path))?;
    let p = s.doc.para(story, flow.paths.get(para)?)?;
    let at = flow.index(para, to_bytes(p, chars));
    let to = match length {
        Some(length) => range_end(s, flow, flow.starts.get(para).copied()?.saturating_add(chars.min(flow.lens.get(para).copied()?)), length),
        // No range: the paragraphs the ids name, whole.
        None => {
            let last = last.and_then(|path| flow.para(&Path(path))).filter(|&last| last >= para).unwrap_or(para);
            let len = flow.paths.get(last).and_then(|path| s.doc.para(story, path)).map_or(0, |p| p.text.len());
            flow.index(last, len)
        }
    };
    let at = if start.is_some() { at } else { flow.index(para, 0) };
    Some((story, Some(at), Some(to.min(flow.chars.len()))))
}

/// The occurrence in `found` nearest `near` (the first without it).
fn nearest(found: &[usize], near: Option<usize>) -> Option<usize> {
    match near {
        Some(near) => found.iter().copied().min_by_key(|&i| i.abs_diff(near)),
        None => found.first().copied(),
    }
}

/// How the place an anchor is found at fits what it says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// Its quote is where its range says (or it has none).
    Exact,
    /// Its quote is elsewhere, or was edited.
    Moved,
    /// Its quote is nowhere: the place is only the one its range gives.
    Gone,
}

/// The words an anchor quotes, as a story's flow reads them.
fn words_of(anchor: &Value) -> Vec<char> {
    let quoted = anchor.get("quote").and_then(Value::as_str).unwrap_or("");
    quoted.chars().filter(|&c| !left_out(c) && c != OBJ).collect()
}

/// Where `value` (an anchor) is in this view: its story, and the start and end in the story's
/// flow, and how they fit what it says.
fn resolve<'s>(s: &'s Session, flows: &mut Flows<'s>, value: &Value) -> Option<(StoryRef, usize, usize, Fit)> {
    let quoted = value.get("quote").and_then(Value::as_str).unwrap_or("");
    let cut = quoted.chars().count() >= MAX_QUOTE || quoted.encode_utf16().count() >= CUT_UNITS;
    let quote = words_of(value);
    let place = expected(s, flows, value);
    let story = place.map_or(StoryRef::Body, |(story, _, _)| story);
    let (at, to) = place.map_or((None, None), |(_, at, to)| (at, to));
    let flow = flows.of(s, story);
    let len = flow.chars.len();
    if quote.is_empty() {
        let at = at?.min(len);
        return Some((story, at, to.unwrap_or(at).clamp(at, len), Fit::Exact));
    }
    let n = quote.len();
    // A cut quote can have more after it. Count the original range from where the quote
    // was found, since the objects at the old offsets need no longer be the same.
    let range_from = |start: usize| {
        if at == Some(start) {
            return to;
        }
        let length = range_start_and_length(value).1?;
        let &(para, off) = flow.at.get(start)?;
        let p = s.doc.para(story, flow.paths.get(para)?)?;
        let from = flow.starts.get(para)?.saturating_add(to_chars(p, off));
        Some(range_end(s, flow, from, length))
    };
    let end = |start: usize, quoted: usize| {
        // When the quote itself was edited, the rest still follows its matched tail.
        let rest = if cut { range_from(start).unwrap_or(start).saturating_sub(start + n) } else { 0 };
        quoted.saturating_add(rest).min(len)
    };
    // Where the range says.
    if let Some(at) = at
        && flow.chars.get(at..at.saturating_add(n)) == Some(quote.as_slice())
    {
        return Some((story, at, end(at, at + n), Fit::Exact));
    }
    // The quote moved (edits before it, or offsets from a KDM state that has seen other edits):
    // its occurrence nearest where the range says.
    if let Some(i) = nearest(&flow.find_all(&quote), at) {
        return Some((story, i, end(i, i + n), Fit::Moved));
    }
    // Edited inside: its start and its end, around the edit, near where it was: the longest of
    // the quote's first and last characters (half of it, then fewer, at least 3) still there.
    if n >= 6 && at.is_some() {
        let mut head: Option<(usize, usize)> = None;
        let mut tail: Option<(usize, usize)> = None;
        let mut k = (n / 2).min(32);
        while k >= 3 && (head.is_none() || tail.is_none()) {
            if head.is_none() {
                head = nearest(&flow.find_all(quote.get(..k).unwrap_or_default()), at).map(|h| (h, k));
            }
            if tail.is_none() {
                let from = n - k;
                tail = nearest(&flow.find_all(quote.get(from..).unwrap_or_default()), at.map(|a| a + from)).map(|t| (t, k));
            }
            k /= 2;
        }
        match (head, tail) {
            (Some((h, _)), Some((t, l))) if t >= h && t + l <= h + 2 * n + 32 => return Some((story, h, end(h, t + l), Fit::Moved)),
            (Some((h, l)), _) => return Some((story, h, h + l, Fit::Moved)),
            (None, Some((t, l))) => return Some((story, t, t + l, Fit::Moved)),
            (None, None) => {}
        }
    }
    // The quoted text is gone, but its paragraph is there: where it was, to its paragraph's end.
    let at = at?.min(len);
    let to = to.unwrap_or(at).clamp(at, len);
    let end = flow.chars.get(at..to).and_then(|c| c.iter().position(|&c| c == '\n')).map_or(to, |p| at + p);
    Some((story, at, end, Fit::Gone))
}

/// `comment.locate`: where each host comment anchor is in this view now.
fn locate(s: &mut Session, v: &Value) -> CmdResult {
    let anchors = v.get("anchors").and_then(Value::as_array).cloned().unwrap_or_default();
    let most = MAX_ANCHORS.max(s.doc.comments.len());
    let layout = s.layout();
    let s = &*s;
    let mut flows = Flows::default();
    let mut out = Vec::with_capacity(anchors.len().min(most));
    let missing = || json!({ "found": false, "exact": false, "text": "", "page": null, "at": null, "rects": [] });
    for value in anchors.iter().take(most) {
        let Some((story, from, to, fit)) = resolve(s, &mut flows, value) else {
            out.push(missing());
            continue;
        };
        let flow = flows.of(s, story);
        let (Some(a), Some(b)) = (flow.pos(s, from), flow.pos(s, to)) else {
            out.push(missing());
            continue;
        };
        let text = flow.text(from, to);
        let caret = layout.caret_on(&a, s.page_hint);
        let rects: Vec<Value> = if a == b {
            Vec::new()
        } else {
            layout
                .selection_rects(&s.doc, &a, &b, s.page_hint)
                .into_iter()
                .map(|(page, r)| json!({ "page": kition_doc_doc::ids::page(page + 1), "x": r.x, "y": r.y, "width": r.w, "height": r.h }))
                .collect()
        };
        out.push(json!({
            "found": true,
            "exact": fit == Fit::Exact,
            "text": text,
            "page": caret.as_ref().map(|c| kition_doc_doc::ids::page(c.page + 1)),
            "at": caret.map(|c| json!({ "page": kition_doc_doc::ids::page(c.page + 1), "x": c.x, "y": c.top, "height": c.height })),
            "rects": rects,
        }));
    }
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_leave_out_controls_and_bidi_formatting() {
        assert!(left_out('\u{0}'));
        assert!(left_out('\u{202e}'));
        assert!(left_out('\u{200f}'));
        assert!(!left_out('\t'));
        assert!(!left_out('\n'));
        assert!(!left_out('é'));
    }

    #[test]
    fn ids_without_a_kdm_state_name_their_story() {
        assert_eq!(story_of(&story_id(StoryRef::Body)), Some(StoryRef::Body));
        assert_eq!(story_of(&story_id(StoryRef::Part(7))), Some(StoryRef::Part(7)));
        assert_eq!(story_of("doc:part:x"), None);
        assert_eq!(story_of("4f0c"), None);
    }
}
