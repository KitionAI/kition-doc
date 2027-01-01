//! Copy the stories a passage shows. Keep the ids that are free where it lands.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::Fragment;
use crate::para::NoteKind;
use crate::{Block, Comment, DocError, Document, InlineObject, Paragraph, Part, PartKind, Result, StoryRef, Wrapper, para_block};

pub(super) fn blocks<'a>(roots: impl Iterator<Item = &'a Block>) -> impl Iterator<Item = &'a Block> {
    let mut work: Vec<_> = roots.collect();
    std::iter::from_fn(move || {
        let b = work.pop()?;
        if let Block::Table(t) = b {
            work.extend(t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).rev().map(AsRef::as_ref));
        }
        Some(b)
    })
}

fn objects(p: &Paragraph) -> impl Iterator<Item = &InlineObject> {
    let mut work: Vec<_> = p.objects.iter().collect();
    std::iter::from_fn(move || {
        let o = work.pop()?;
        if let InlineObject::Group { children, .. } = o {
            work.extend(children.iter().map(|c| &c.obj));
        }
        Some(o)
    })
}

fn story(o: &InlineObject) -> Option<(u32, PartKind)> {
    match o {
        InlineObject::NoteRef { kind: NoteKind::Footnote, id, .. } => Some((*id, PartKind::Footnote)),
        InlineObject::NoteRef { kind: NoteKind::Endnote, id, .. } => Some((*id, PartKind::Endnote)),
        InlineObject::Shape { story: Some(id), .. } => Some((*id, PartKind::TextBox)),
        _ => None,
    }
}

impl Document {
    /// Copy blocks selected in this document, including the stories they use.
    pub fn fragment_from_blocks(&self, body: Vec<Block>) -> Fragment {
        let mut out = Fragment::collect(body, |id, _| self.parts.get(&id), &self.media, &self.comments, |_, c| self.parts.get(&c.part));
        out.not_here = out.media.keys().filter_map(|key| Some((key.clone(), self.picture_not_here(key)?.clone()))).collect();
        out
    }

    /// After cutting a passage, drop just the stories that left with it.
    /// Another reference, including a tracked deletion, keeps its story.
    pub fn release_cut(&mut self, f: &Fragment) {
        // A reference already marked deleted will not be pasted under tracking.
        let visible;
        let f = if self.settings.track_changes && !f.comments.is_empty() {
            visible = self.fragment_from_blocks(super::drop_deleted(f.blocks.clone(), 0));
            &visible
        } else {
            f
        };
        let leaves = |id: &u32| f.parts.get(id).is_some_and(|p| matches!(p.kind, PartKind::Footnote | PartKind::Endnote | PartKind::TextBox));
        let mut moved = BTreeSet::new();
        if f.parts.keys().any(leaves) {
            let follow = |o: &InlineObject| match o {
                InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
                o => o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
            };
            let roots: Vec<_> =
                std::iter::once(StoryRef::Body).chain(self.parts.keys().filter(|id| !leaves(id)).map(|id| StoryRef::Part(*id))).collect();
            let kept: HashSet<_> = self.reachable(roots.clone(), false, &follow).into_iter().collect();
            self.parts.retain(|id, _| !leaves(id) || kept.contains(&StoryRef::Part(*id)));
            if self.settings.track_changes && !f.comments.is_empty() {
                // A deleted reference still needs its story. Move the range to
                // the live copy only if no other live reference uses it.
                let live: HashSet<_> = self.reachable(roots, true, &follow).into_iter().collect();
                for (id, part) in &f.parts {
                    if leaves(id) && self.parts.contains_key(id) && !live.contains(&StoryRef::Part(*id)) {
                        moved.extend(comment_starts(part.blocks.iter().map(AsRef::as_ref)));
                    }
                }
            }
        }
        // The ends that deletion kept at the cut travel with a whole range.
        if !f.comments.is_empty() {
            moved.extend(comment_starts(f.blocks.iter()));
            if !moved.is_empty() {
                self.remove_comment_markers(&moved);
            }
        }
    }
}

fn comment_starts<'a>(roots: impl Iterator<Item = &'a Block>) -> impl Iterator<Item = u32> {
    blocks(roots).filter_map(Block::as_para).flat_map(objects).filter_map(|o| match o {
        InlineObject::CommentStart { id } => Some(*id),
        _ => None,
    })
}

impl Fragment {
    /// Follow each part once. A note's own number points back to the note.
    fn collect<'a>(
        body: Vec<Block>,
        part: impl Fn(u32, PartKind) -> Option<&'a Part>,
        media: &BTreeMap<String, Arc<Vec<u8>>>,
        comments: &BTreeMap<u32, Comment>,
        text: impl Fn(u32, &Comment) -> Option<&'a Part>,
    ) -> Self {
        let mut out = Self::default();
        let mut replies = None;
        let mut todo = vec![body.iter().collect::<Vec<_>>()];
        let mut partial = BTreeSet::new();
        let mut bookmarks = BTreeMap::<String, u8>::new();
        let mut marked = BTreeSet::new();
        while let Some(roots) = todo.pop() {
            let mut ends = BTreeMap::<u32, u8>::new();
            let mut follow = |id, kind| {
                if !out.parts.contains_key(&id)
                    && let Some(part) = part(id, kind).filter(|p| p.kind == kind)
                {
                    out.parts.insert(id, part.clone());
                    todo.push(part.blocks.iter().map(AsRef::as_ref).collect());
                }
            };
            for p in blocks(roots.into_iter()).filter_map(Block::as_para) {
                if let Some(section) = &p.section {
                    for (set, kind) in [(section.headers, PartKind::Header), (section.footers, PartKind::Footer)] {
                        for id in [set.default, set.first, set.even].into_iter().flatten() {
                            follow(id, kind);
                        }
                    }
                }
                for o in objects(p) {
                    match o {
                        InlineObject::CommentStart { id } => *ends.entry(*id).or_default() |= 1,
                        InlineObject::CommentEnd { id } => *ends.entry(*id).or_default() |= 2,
                        InlineObject::BookmarkStart { name } => *bookmarks.entry(name.clone()).or_default() |= 1,
                        InlineObject::BookmarkEnd { name } => *bookmarks.entry(name.clone()).or_default() |= 2,
                        InlineObject::Image { .. } | InlineObject::Graphic { .. } => o.pictures(&mut |key| {
                            if let Some(data) = media.get(key) {
                                out.media.insert(key.to_owned(), data.clone());
                            }
                        }),
                        _ => {
                            if let Some((id, kind)) = story(o) {
                                follow(id, kind);
                            }
                        }
                    }
                }
            }
            for (id, ends) in ends {
                marked.insert(id);
                if ends != 3 {
                    partial.insert(id);
                    continue;
                }
                if comments.get(&id).is_none_or(|c| c.parent.is_some_and(|parent| comments.contains_key(&parent))) {
                    continue;
                }
                let replies = replies.get_or_insert_with(|| {
                    let mut children = BTreeMap::<u32, Vec<u32>>::new();
                    for (&id, c) in comments {
                        if let Some(parent) = c.parent {
                            children.entry(parent).or_default().push(id);
                        }
                    }
                    children
                });
                let mut thread = vec![id];
                while let Some(id) = thread.pop() {
                    let Some(c) = comments.get(&id) else { continue };
                    if out.comments.insert(id, c.clone()).is_some() {
                        continue;
                    }
                    if let Some(part) = text(id, c) {
                        out.comment_texts.insert(id, part.clone());
                        todo.push(part.blocks.iter().map(AsRef::as_ref).collect());
                    }
                    if let Some(children) = replies.get(&id) {
                        thread.extend(children);
                    }
                }
            }
        }
        out.blocks = body;
        // A range copied in part is no range. A reply goes with its whole thread.
        bookmarks.retain(|_, ends| *ends != 3);
        if !partial.is_empty() || !bookmarks.is_empty() || marked.iter().any(|id| !out.comments.contains_key(id)) {
            let keep: BTreeMap<_, _> = out.comments.keys().filter(|id| !partial.contains(id)).map(|&id| (id, id)).collect();
            // Leave untouched stories shared. A comment's text identifies the
            // original thread even if a nearby range was copied only in part.
            let needs_edit = |b: &Block| {
                blocks(std::iter::once(b)).filter_map(Block::as_para).flat_map(objects).any(|o| match o {
                    InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } => !keep.contains_key(id),
                    _ => o.bookmark().is_some_and(|name| bookmarks.contains_key(name)),
                })
            };
            let _ = out.visit_selected(needs_edit, |b| {
                if let Block::Para(p) = b {
                    markers(p, &keep, &bookmarks);
                }
                Ok(())
            });
        }
        out
    }

    /// The blocks of the passage and all its stories, including cells.
    pub fn all_blocks(&self) -> impl Iterator<Item = &Block> {
        let parts = self.parts.values().chain(self.comment_texts.values());
        blocks(self.blocks.iter().chain(parts.flat_map(|p| &p.blocks).map(AsRef::as_ref)))
    }

    /// Visit all pasted blocks, including cells, notes, boxes and comment texts.
    pub fn visit_blocks(&mut self, visit: impl FnMut(&mut Block) -> Result<()>) -> Result<()> {
        self.visit_selected(|_| true, visit)
    }

    fn visit_selected(&mut self, selected: impl Fn(&Block) -> bool, mut visit: impl FnMut(&mut Block) -> Result<()>) -> Result<()> {
        let parts = self.parts.values_mut().chain(self.comment_texts.values_mut());
        let stories = parts.flat_map(|p| &mut p.blocks).filter(|b| selected(b)).map(Arc::make_mut);
        let mut todo: Vec<_> = self.blocks.iter_mut().chain(stories).rev().collect();
        while let Some(b) = todo.pop() {
            visit(b)?;
            if let Block::Table(t) = b {
                todo.extend(t.rows.iter_mut().flat_map(|r| &mut r.cells).flat_map(|c| &mut c.blocks).rev().map(Arc::make_mut));
            }
        }
        Ok(())
    }
}

fn markers(p: &mut Paragraph, map: &BTreeMap<u32, u32>, partial: &BTreeMap<String, u8>) {
    if !p.objects.iter().any(InlineObject::is_range_end) {
        return;
    }
    let mut drop = Vec::new();
    for (off, o) in p.object_offsets().into_iter().zip(&mut p.objects) {
        if o.bookmark().is_some_and(|name| partial.contains_key(name)) {
            drop.push(off);
        } else if let InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } = o {
            match map.get(id) {
                Some(new) => *id = *new,
                None => drop.push(off),
            }
        }
    }
    for off in drop.into_iter().rev() {
        let _ = p.delete(off, off + crate::para::OBJ.len_utf8());
    }
    p.touch();
}

fn next(id: &mut u32) -> Result<u32> {
    *id = id.checked_add(1).ok_or_else(|| DocError::Invalid("There is no room for another id.".into()))?;
    Ok(*id)
}

impl Document {
    /// A cut keeps its comments. A copy gets new comments, including the replies.
    fn comment_ids(&self, f: &Fragment) -> Result<(BTreeMap<u32, u32>, BTreeSet<u32>)> {
        let mut map = BTreeMap::new();
        if f.comments.is_empty() {
            return Ok((map, BTreeSet::new()));
        }
        // Only our own thread can return to the empty range left after a move.
        let held: BTreeSet<_> = f
            .comments
            .iter()
            .filter_map(|(&id, c)| {
                let old = self.comments.get(&id)?;
                let here = self.parts.get(&old.part)?.blocks.first()?;
                let copied = f.comment_texts.get(&id)?.blocks.first()?;
                (c.parent.is_none() && Arc::ptr_eq(here, copied)).then_some(id)
            })
            .collect();
        let filled = self.comment_ranges_filled(&held);
        let back: BTreeSet<_> = held.difference(&filled).copied().collect();
        let mut ids = Ids { used: self.comments.keys().copied().collect(), reserved: f.comments.keys().copied().collect(), last: 0 };
        for &id in f.comments.keys() {
            let mut root = id;
            while let Some(parent) = f.comments.get(&root).and_then(|c| c.parent).filter(|p| f.comments.contains_key(p)) {
                root = parent;
            }
            let own = back.contains(&root) && self.comment_root(id) == root;
            map.insert(id, if own { id } else { ids.take(Some(id))? });
        }
        Ok((map, back))
    }

    pub(super) fn pasted_blocks(&mut self, frag: &Fragment) -> Result<Vec<Block>> {
        // After tracked deletions were taken out, only the stories still referred to come along.
        let part = |id, kind| {
            if frag.parts.is_empty() && kind == PartKind::TextBox { self.parts.get(&id) } else { frag.parts.get(&id) }
        };
        let mut body = frag.blocks.clone();
        // The final paragraph joins the destination and keeps its section break.
        if let Some(Block::Para(p)) = body.last_mut() {
            p.section = None;
        }
        let mut f = Fragment::collect(body, part, &frag.media, &frag.comments, |id, _| frag.comment_texts.get(&id));
        f.not_here.clone_from(&frag.not_here);
        let (comments, back) = self.comment_ids(&f)?;
        f.comment_texts.retain(|id, _| comments.get(id) != Some(id) || !self.comments.contains_key(id));
        let mut ids = PasteIds::new(self, &f);
        self.import_blocks(f, &mut ids, &comments, &back)
    }

    /// Repeat whole blocks in place. Keep the first item and its outside links.
    /// Later items get the same independent stories as pasted text. Only the
    /// wrappers around the whole section stay common to all its items.
    pub fn repeat_blocks(
        &mut self,
        template: Vec<Block>,
        count: usize,
        outer: &[u32],
        mut emit: impl FnMut(usize, Vec<Block>, HashMap<u32, u32>) -> Result<()>,
    ) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        if count == 1 {
            return emit(0, template, HashMap::new());
        }
        let f = self.fragment_from_blocks(template.clone());
        let mut ids = PasteIds::new(self, &f);
        ids.outer_wrappers.extend(outer);
        let mut comments = Ids::default();
        if !f.comments.is_empty() {
            comments.used.extend(self.comments.keys().copied());
        }
        emit(0, template, HashMap::new())?;
        for i in 1..count {
            let mut map = BTreeMap::new();
            for &id in f.comments.keys() {
                map.insert(id, comments.take(None)?);
            }
            let blocks = self.import_blocks(f.clone(), &mut ids, &map, &BTreeSet::new())?;
            emit(i, blocks, std::mem::take(&mut ids.wrappers))?;
        }
        Ok(())
    }

    /// The comments of `back` leave the empty range they have here for the one that comes in.
    fn import_blocks(&mut self, mut f: Fragment, ids: &mut PasteIds, comments: &BTreeMap<u32, u32>, back: &BTreeSet<u32>) -> Result<Vec<Block>> {
        ids.begin_copy();
        for (&id, part) in &f.parts {
            ids.parts.insert(id, (ids.part_ids.take(Some(id))?, part.kind));
        }
        let mut new_comments = Vec::new();
        for (&id, &new) in comments {
            if let Some(c) = f.comments.get(&id)
                && !self.comments.contains_key(&new)
            {
                let mut c = c.clone();
                c.part = ids.part_ids.take(Some(c.part))?;
                c.parent = c.parent.and_then(|p| comments.get(&p).copied());
                if id != new {
                    c.para_id.clear();
                }
                if c.durable_key().is_some_and(|key| !ids.durable.insert(key)) {
                    c.durable_id.clear();
                }
                new_comments.push((id, new, c));
            }
        }
        for (key, bytes) in std::mem::take(&mut f.media) {
            if self.media.get(&key).is_some_and(|here| Arc::ptr_eq(here, &bytes)) {
                continue;
            }
            let ext = key.rsplit_once('.').map_or("png", |(_, ext)| ext);
            let new = self.add_picture(bytes.to_vec(), f.not_here.get(&key), ext);
            if new != key {
                ids.media.insert(key, new);
            }
        }
        let originals: BTreeMap<_, _> = f.parts.iter().filter(|(_, part)| part.kind == PartKind::TextBox).map(|(&id, p)| (id, p.clone())).collect();
        ids.renew(&mut f, comments)?;
        let wrappers = std::mem::take(&mut ids.wrappers);
        let extra = ids.extra_boxes(&originals)?;
        ids.wrappers = wrappers;
        // Before the notes and boxes come in: theirs are the new ranges.
        if !back.is_empty() {
            self.remove_comment_markers(back);
        }
        for (id, part) in f.parts {
            if let Some(&(new, _)) = ids.parts.get(&id) {
                self.parts.insert(new, part);
            }
        }
        self.parts.extend(extra);
        for (id, new, c) in new_comments {
            let mut part = f.comment_texts.remove(&id).unwrap_or_default();
            part.kind = PartKind::Comment;
            if part.blocks.is_empty() {
                part.blocks.push(para_block(Paragraph::new()));
            }
            self.parts.insert(c.part, part);
            self.comments.insert(new, c);
        }
        Ok(f.blocks)
    }
}

/// Reserve incoming ids before resolving collisions, so a replacement cannot
/// take an id belonging to a later object.
#[derive(Default)]
struct Ids<T = u32> {
    used: HashSet<T>,
    reserved: HashSet<T>,
    last: u32,
}

impl<T: Copy + Eq + std::hash::Hash + TryFrom<u32>> Ids<T> {
    fn take(&mut self, id: Option<T>) -> Result<T> {
        if let Some(id) = id
            && self.used.insert(id)
        {
            return Ok(id);
        }
        loop {
            let n = T::try_from(next(&mut self.last)?).map_err(|_| DocError::Invalid("There is no room for another id.".into()))?;
            if !self.reserved.contains(&n) && self.used.insert(n) {
                return Ok(n);
            }
        }
    }
}

impl crate::Numbering {
    /// Bring in the pasted lists and return their numbers in this document.
    pub fn import_lists(&mut self, src: &Self) -> Result<BTreeMap<u32, u32>> {
        let mut defs = Ids::default();
        defs.used.extend(self.abstracts.iter().map(|a| a.id));
        defs.reserved.extend(src.abstracts.iter().map(|a| a.id));
        let mut definitions = HashMap::new();
        for a in &src.abstracts {
            let id = defs.take(Some(a.id))?;
            definitions.insert(a.id, id);
            self.abstracts.push(crate::numbering::AbstractNum { id, ..a.clone() });
        }
        let mut numbers = Ids::default();
        numbers.used.extend(self.nums.iter().map(|n| n.id));
        numbers.reserved.extend(src.nums.iter().map(|n| n.id));
        let mut lists = BTreeMap::new();
        for n in &src.nums {
            let id = numbers.take(Some(n.id))?;
            let abstract_id = match definitions.entry(n.abstract_id) {
                Entry::Occupied(e) => *e.get(),
                // A list with only overrides must not pick up an unrelated definition.
                Entry::Vacant(e) => *e.insert(defs.take(Some(n.abstract_id))?),
            };
            lists.insert(n.id, id);
            self.nums.push(crate::numbering::Num { id, abstract_id, ..n.clone() });
        }
        Ok(lists)
    }
}

#[derive(Default)]
struct PasteIds {
    part_ids: Ids,
    durable: HashSet<u32>,
    outer_wrappers: HashSet<u32>,
    suffixes: HashMap<String, usize>,
    boxes: HashSet<u32>,
    pending: Vec<(u32, u32)>,
    ancestors: Vec<u32>,
    parts: BTreeMap<u32, (u32, PartKind)>,
    media: BTreeMap<String, String>,
    paragraphs: HashSet<u32>,
    tables: HashSet<u32>,
    wrappers: HashMap<u32, u32>,
    wrapper_ids: Ids,
    control_numbers: Ids<i32>,
    controls: HashMap<u32, i32>,
    drawings: HashMap<u32, u32>,
    drawing_ids: Ids,
    names: HashSet<String>,
    reserved_names: HashSet<String>,
    bookmarks: HashMap<String, String>,
    // A link in another copy of a box may point outside the box.
    outer_bookmarks: HashMap<String, String>,
    outer_drawings: HashMap<u32, u32>,
}

/// The file's control number in the wrapper's saved properties.
fn control_number(w: &Wrapper) -> Option<(std::ops::Range<usize>, i32)> {
    if !w.xml.starts_with("<w:sdt ") && !w.xml.starts_with("<w:sdt>") {
        return None;
    }
    let element = w.xml.find("<w:id ")?;
    let tag = w.xml.get(element..)?.split('>').next()?;
    let attr = "w:val=\"";
    let start = element + tag.find(attr)? + attr.len();
    let number = w.xml.get(start..)?.split('"').next()?;
    Some((start..start + number.len(), number.parse().ok()?))
}

impl PasteIds {
    fn new(doc: &Document, f: &Fragment) -> Self {
        let mut ids = Self::default();
        ids.part_ids.used.extend(doc.parts.keys().copied());
        ids.part_ids.reserved.extend(f.parts.keys().copied().chain(f.comments.values().map(|c| c.part)));
        if !f.comments.is_empty() {
            ids.durable.extend(doc.comments.values().filter_map(Comment::durable_key));
        }
        let here = doc.body.iter().chain(doc.parts.values().flat_map(|p| &p.blocks)).map(AsRef::as_ref);
        for (b, pasted) in blocks(here).map(|b| (b, false)).chain(f.all_blocks().map(|b| (b, true))) {
            let mut wrapper = |w: &Wrapper| {
                let (wrappers, controls) = if pasted {
                    (&mut ids.wrapper_ids.reserved, &mut ids.control_numbers.reserved)
                } else {
                    (&mut ids.wrapper_ids.used, &mut ids.control_numbers.used)
                };
                wrappers.insert(w.id);
                if let Some((_, n)) = control_number(w) {
                    controls.insert(n);
                }
            };
            match b {
                Block::Para(p) => {
                    if !pasted {
                        ids.paragraphs.extend(p.props.para_id);
                    }
                    p.wrap.iter().chain(p.runs.iter().flat_map(|r| &r.props.sdt)).for_each(&mut wrapper);
                    for o in objects(p) {
                        if let Some(name) = o.bookmark() {
                            let names = if pasted { &mut ids.reserved_names } else { &mut ids.names };
                            names.insert(name.to_owned());
                        }
                        if let Some(uid) = o.tool_uid().filter(|_| !matches!(o, InlineObject::Equation { .. })) {
                            let drawings = if pasted { &mut ids.drawing_ids.reserved } else { &mut ids.drawing_ids.used };
                            drawings.insert(uid);
                        }
                    }
                }
                Block::Table(t) => {
                    if !pasted {
                        ids.tables.extend(t.id);
                        ids.paragraphs.extend(t.rows.iter().filter_map(|r| r.props.para_id));
                    }
                    t.wrap.iter().chain(t.rows.iter().flat_map(|r| &r.wrap)).for_each(wrapper);
                }
            }
        }
        ids
    }

    /// Keep the numbers already taken, but start a fresh map for this copy.
    fn begin_copy(&mut self) {
        self.parts.clear();
        self.boxes.clear();
        self.ancestors.clear();
        self.media.clear();
        self.controls.clear();
        self.wrappers.clear();
        self.drawings.clear();
        self.bookmarks.clear();
        self.outer_bookmarks.clear();
        self.outer_drawings.clear();
    }

    fn wrappers(&mut self, wrappers: &mut [Wrapper]) -> Result<()> {
        for w in wrappers {
            if self.outer_wrappers.contains(&w.id) {
                continue;
            }
            w.id = match self.wrappers.entry(w.id) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => *e.insert(self.wrapper_ids.take(Some(w.id))?),
            };
            if let Some((range, old)) = control_number(w) {
                let number = match self.controls.entry(w.id) {
                    Entry::Occupied(e) => *e.get(),
                    Entry::Vacant(e) => *e.insert(self.control_numbers.take(Some(old))?),
                };
                if number != old {
                    w.xml.replace_range(range, &number.to_string());
                }
            }
        }
        Ok(())
    }

    fn bookmark(&mut self, name: &str) {
        if self.bookmarks.contains_key(name) {
            return;
        }
        let mut new = name.to_owned();
        let n = self.suffixes.entry(name.to_owned()).or_insert(1);
        while (new != name && self.reserved_names.contains(&new)) || !self.names.insert(new.clone()) {
            *n += 1;
            let suffix = format!("_{n}");
            let end = name.floor_char_boundary(40 - suffix.len());
            new = format!("{}{suffix}", &name[..end]);
        }
        self.bookmarks.insert(name.to_owned(), new);
    }

    fn object(&mut self, o: &mut InlineObject, in_group: bool) -> Result<()> {
        if let Some((old, kind)) = story(o) {
            let new = self.parts.get(&old).filter(|(_, k)| *k == kind).map(|&(id, _)| id);
            match o {
                InlineObject::NoteRef { id, .. } => {
                    *id = new.ok_or_else(|| DocError::Invalid(format!("The copied text is missing note {old}.")))?;
                }
                InlineObject::Shape { story, .. } => {
                    *story = if self.ancestors.contains(&old) {
                        None
                    } else if new.is_some() && !self.boxes.insert(old) {
                        let id = self.part_ids.take(None)?;
                        self.pending.push((old, id));
                        Some(id)
                    } else {
                        new
                    };
                }
                _ => {}
            }
        }
        match o {
            InlineObject::BookmarkStart { name } => self.bookmark(name),
            InlineObject::Equation { uid, .. } => *uid = 0,
            // A chart in a group has none until it is ungrouped: a file does not keep it.
            InlineObject::Graphic { .. } if in_group => {
                if o.tool_uid().is_some_and(|uid| uid != 0) {
                    o.set_tool_uid(0);
                }
            }
            _ => {
                if let Some(old) = o.tool_uid() {
                    let new = self.drawing_ids.take((old != 0).then_some(old))?;
                    if old != 0 {
                        self.drawings.insert(old, new);
                    }
                    o.set_tool_uid(new);
                }
            }
        }
        let picture = |key: &mut String| {
            if let Some(new) = self.media.get(key) {
                key.clone_from(new);
            }
        };
        match o {
            InlineObject::Image { media, .. } => picture(media),
            InlineObject::Graphic { graphic, .. } if !self.media.is_empty() => {
                for item in &mut Arc::make_mut(graphic).items {
                    if let crate::graphic::GraphicItem::Image { media, .. } = item {
                        picture(media);
                    }
                }
            }
            InlineObject::Group { children, .. } => {
                for child in children {
                    self.object(&mut child.obj, true)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A shared text box needs another story for each additional shape.
    /// Each copy has its own drawings, controls and bookmarks. A thread
    /// stays on the first occurrence of its range.
    fn extra_boxes(&mut self, originals: &BTreeMap<u32, Part>) -> Result<BTreeMap<u32, Part>> {
        let mut extra = BTreeMap::new();
        self.outer_bookmarks = std::mem::take(&mut self.bookmarks);
        self.outer_drawings = std::mem::take(&mut self.drawings);
        let mut todo: Vec<_> = self.pending.drain(..).map(|pair| (pair, Vec::new())).collect();
        while let Some(((old, new), mut path)) = todo.pop() {
            if extra.len() >= 4096 || path.len() >= crate::MAX_TEXT_BOX_DEPTH {
                return Err(DocError::Invalid("There are too many nested copies of a text box.".into()));
            }
            let Some(part) = originals.get(&old) else { continue };
            path.push(old);
            self.ancestors = path;
            self.wrappers.clear();
            self.drawings.clear();
            self.bookmarks.clear();
            let mut copy = Fragment::default();
            copy.parts.insert(new, part.clone());
            self.renew(&mut copy, &BTreeMap::new())?;
            extra.extend(copy.parts);
            todo.extend(self.pending.drain(..).map(|pair| (pair, self.ancestors.clone())));
        }
        Ok(extra)
    }

    fn renew(&mut self, f: &mut Fragment, comments: &BTreeMap<u32, u32>) -> Result<()> {
        f.visit_blocks(|b| {
            match b {
                Block::Para(p) => {
                    markers(p, comments, &BTreeMap::new());
                    if let Some(section) = &mut p.section {
                        for (set, kind) in [(&mut section.headers, PartKind::Header), (&mut section.footers, PartKind::Footer)] {
                            for id in set.default.iter_mut().chain(&mut set.first).chain(&mut set.even) {
                                *id = self
                                    .parts
                                    .get(id)
                                    .filter(|(_, k)| *k == kind)
                                    .map(|&(new, _)| new)
                                    .ok_or_else(|| DocError::Invalid("The copied section is missing a header or footer.".into()))?;
                            }
                        }
                    }
                    p.props.para_id = p.props.para_id.filter(|id| self.paragraphs.insert(*id));
                    self.wrappers(&mut p.wrap)?;
                    p.mark.sdt.retain(|w| w.element() != "w:sdt" && !w.is_template_field());
                    self.wrappers(&mut p.mark.sdt)?;
                    for r in &mut p.runs {
                        self.wrappers(&mut r.props.sdt)?;
                    }
                    for o in &mut p.objects {
                        self.object(o, false)?;
                    }
                    p.touch();
                }
                Block::Table(t) => {
                    t.id = t.id.filter(|id| self.tables.insert(*id));
                    self.wrappers(&mut t.wrap)?;
                    for row in &mut t.rows {
                        row.props.para_id = row.props.para_id.filter(|id| self.paragraphs.insert(*id));
                        self.wrappers(&mut row.wrap)?;
                    }
                }
            }
            Ok(())
        })?;
        // A link may precede the bookmark or drawing it points at.
        if !self.bookmarks.is_empty() || !self.drawings.is_empty() || !self.outer_bookmarks.is_empty() || !self.outer_drawings.is_empty() {
            f.visit_blocks(|b| {
                if let Block::Para(p) = b {
                    for props in p.runs.iter_mut().map(|r| &mut r.props).chain(std::iter::once(&mut p.mark)) {
                        if let Some(name) = props.link.as_deref().and_then(|s| s.strip_prefix('#')).and_then(|name| self.bookmark_name(name)) {
                            props.link = Some(format!("#{name}"));
                        }
                    }
                    let offsets = p.object_offsets();
                    for (i, off) in offsets.into_iter().enumerate() {
                        let Some(o) = p.objects.get_mut(i) else { continue };
                        if self.references(o)? && p.props_of_char(off).sdt.iter().any(|w| w.element() == "w:r") {
                            return Err(DocError::Invalid("The pasted bookmark needs a new name, but its field has a saved code.".into()));
                        }
                    }
                    p.touch();
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn bookmark_name(&self, name: &str) -> Option<&String> {
        self.bookmarks.get(name).or_else(|| self.outer_bookmarks.get(name))
    }

    fn target(&self, instr: &str) -> Option<(std::ops::Range<usize>, &str)> {
        let range = bookmark_target(instr)?;
        let name = instr.get(range.clone())?;
        let new = self.bookmark_name(name).filter(|s| *s != name)?;
        Some((range, new))
    }

    /// Whether a field's code changed. A field with a separate copy of the code
    /// must keep the two together.
    fn references(&self, o: &mut InlineObject) -> Result<bool> {
        let mut changed = false;
        if let InlineObject::Field { code_fields, .. } = o {
            // Only the nested instruction changes. Its result stays in the outer code.
            for f in code_fields {
                if let Some((range, new)) = self.target(&f.instr) {
                    f.instr.replace_range(range, new);
                    changed = true;
                }
            }
        }
        match o {
            InlineObject::BookmarkStart { name } | InlineObject::BookmarkEnd { name } => {
                if let Some(new) = self.bookmarks.get(name) {
                    name.clone_from(new);
                }
            }
            InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => {
                let Some((range, new)) = self.target(instr) else { return Ok(changed) };
                instr.replace_range(range.clone(), new);
                if let InlineObject::Field { code_runs, code_fields, .. } = o {
                    for f in code_fields {
                        if f.start >= range.end {
                            f.start = f.start - range.len() + new.len();
                        } else if f.start.saturating_add(f.len) > range.start {
                            return Err(DocError::Invalid("The pasted bookmark name comes from another field.".into()));
                        }
                    }
                    let mut at = 0;
                    for run in code_runs.iter_mut() {
                        let end = at + run.len;
                        let overlap = end.min(range.end).saturating_sub(at.max(range.start));
                        run.len -= overlap;
                        if (at..end).contains(&range.start) {
                            run.len += new.len();
                        }
                        at = end;
                    }
                    code_runs.retain(|run| run.len > 0);
                }
                return Ok(true);
            }
            InlineObject::Shape { connection: Some(c), .. } => {
                for (id, _) in c.start.iter_mut().chain(&mut c.end) {
                    if let Some(new) = self.drawings.get(id).or_else(|| self.outer_drawings.get(id)) {
                        *id = *new;
                    }
                }
            }
            InlineObject::Group { children, .. } => {
                for child in children {
                    self.references(&mut child.obj)?;
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

/// The bookmark argument of a reference or a local link, without its quotes.
fn bookmark_target(instr: &str) -> Option<std::ops::Range<usize>> {
    let (keyword, mut rest) = instr.trim_start().split_once(char::is_whitespace)?;
    if keyword.eq_ignore_ascii_case("HYPERLINK") {
        loop {
            let (token, tail) = rest.trim_start().split_once(char::is_whitespace)?;
            rest = tail;
            if token.eq_ignore_ascii_case("\\l") {
                break;
            }
        }
    } else if !crate::fields::is_ref_instr(instr) {
        return None;
    }
    let rest = rest.trim_start().trim_start_matches('"');
    let name = rest.split(|c: char| c.is_whitespace() || c == '"').next()?;
    let at = instr.len() - rest.len();
    Some(at..at + name.len())
}
