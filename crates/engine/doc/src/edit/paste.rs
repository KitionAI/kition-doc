//! Copy the stories a passage shows. Give the copy its own ids before inserting it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::Fragment;
use crate::para::NoteKind;
use crate::{Block, Comment, DocError, Document, InlineObject, Paragraph, Part, PartKind, Result, Wrapper, para_block};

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
        Fragment::collect(body, |id, _| self.parts.get(&id), &self.media, &self.comments, |_, c| self.parts.get(&c.part))
    }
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
            for o in blocks(roots.into_iter()).filter_map(Block::as_para).flat_map(objects) {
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
                        if let Some((id, kind)) = story(o)
                            && !out.parts.contains_key(&id)
                            && let Some(part) = part(id, kind).filter(|p| p.kind == kind)
                        {
                            out.parts.insert(id, part.clone());
                            todo.push(part.blocks.iter().map(AsRef::as_ref).collect());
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
            let keep = out.comments.keys().filter(|id| !partial.contains(id)).map(|&id| (id, id)).collect();
            let _ = out.visit_blocks(|b| {
                if let Block::Para(p) = b {
                    markers(p, &keep, &bookmarks);
                }
                Ok(())
            });
        }
        out
    }

    /// Visit all pasted blocks, including cells, notes, boxes and comment texts.
    pub fn visit_blocks(&mut self, mut visit: impl FnMut(&mut Block) -> Result<()>) -> Result<()> {
        let parts = self.parts.values_mut().chain(self.comment_texts.values_mut());
        let mut todo: Vec<_> = self.blocks.iter_mut().chain(parts.flat_map(|p| &mut p.blocks).map(Arc::make_mut)).collect();
        while let Some(b) = todo.pop() {
            visit(b)?;
            if let Block::Table(t) = b {
                todo.extend(t.rows.iter_mut().flat_map(|r| &mut r.cells).flat_map(|c| &mut c.blocks).map(Arc::make_mut));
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
        let mut last = self.comments.keys().chain(f.comments.keys()).copied().max().unwrap_or(0);
        for &id in f.comments.keys() {
            let mut root = id;
            while let Some(parent) = f.comments.get(&root).and_then(|c| c.parent).filter(|p| f.comments.contains_key(p)) {
                root = parent;
            }
            let own = back.contains(&root) && self.comment_root(id) == root;
            let copy = !own && (self.comments.contains_key(&root) || self.comments.contains_key(&id));
            map.insert(id, if copy { next(&mut last)? } else { id });
        }
        Ok((map, back))
    }

    pub(super) fn pasted_blocks(&mut self, frag: &Fragment) -> Result<Vec<Block>> {
        // After tracked deletions were taken out, only the stories still referred to come along.
        let part = |id, kind| {
            if frag.parts.is_empty() && kind == PartKind::TextBox { self.parts.get(&id) } else { frag.parts.get(&id) }
        };
        let mut f = Fragment::collect(frag.blocks.clone(), part, &frag.media, &frag.comments, |id, _| frag.comment_texts.get(&id));
        let (comments, back) = self.comment_ids(&f)?;
        f.comment_texts.retain(|id, _| comments.get(id) != Some(id) || !self.comments.contains_key(id));
        let mut last = self.parts.keys().next_back().copied().unwrap_or(0);
        let mut ids = PasteIds::new(self);
        for (&id, part) in &f.parts {
            ids.parts.insert(id, (next(&mut last)?, part.kind));
        }
        let mut new_comments = Vec::new();
        for (&id, &new) in &comments {
            if let Some(c) = f.comments.get(&id)
                && !self.comments.contains_key(&new)
            {
                let mut c = c.clone();
                c.part = next(&mut last)?;
                c.parent = c.parent.and_then(|p| comments.get(&p).copied());
                if id != new {
                    c.para_id.clear();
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
            let new = self.add_media(bytes.to_vec(), ext);
            if new != key {
                ids.media.insert(key, new);
            }
        }
        ids.renew(&mut f, &comments)?;
        if !back.is_empty() {
            self.remove_comment_markers(&back);
        }
        for (id, part) in f.parts {
            if let Some(&(new, _)) = ids.parts.get(&id) {
                self.parts.insert(new, part);
            }
        }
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

#[derive(Default)]
struct PasteIds {
    parts: BTreeMap<u32, (u32, PartKind)>,
    media: BTreeMap<String, String>,
    paragraphs: HashSet<u32>,
    tables: HashSet<u32>,
    wrappers: HashMap<u32, u32>,
    last_wrapper: u32,
    control_numbers: HashSet<u32>,
    controls: HashMap<u32, u32>,
    last_control: u32,
    drawings: HashMap<u32, u32>,
    last_drawing: u32,
    names: HashSet<String>,
    bookmarks: HashMap<String, String>,
}

/// The file's control number in the wrapper's saved properties.
fn control_number(w: &Wrapper) -> Option<std::ops::Range<usize>> {
    if !w.xml.starts_with("<w:sdt ") && !w.xml.starts_with("<w:sdt>") {
        return None;
    }
    let element = w.xml.find("<w:id ")?;
    let tag = w.xml.get(element..)?.split('>').next()?;
    let attr = "w:val=\"";
    let start = element + tag.find(attr)? + attr.len();
    let number = w.xml.get(start..)?.split('"').next()?;
    number.parse::<i32>().ok()?;
    Some(start..start + number.len())
}

impl PasteIds {
    fn new(doc: &Document) -> Self {
        let mut ids = Self::default();
        let roots = doc.body.iter().chain(doc.parts.values().flat_map(|p| &p.blocks));
        for b in blocks(roots.map(AsRef::as_ref)) {
            let mut wrapper = |w: &Wrapper| {
                ids.last_wrapper = ids.last_wrapper.max(w.id);
                if let Some(n) = control_number(w).and_then(|r| w.xml.get(r)?.parse::<u32>().ok()) {
                    ids.control_numbers.insert(n);
                }
            };
            match b {
                Block::Para(p) => {
                    ids.paragraphs.extend(p.props.para_id);
                    p.wrap.iter().chain(&p.mark.sdt).chain(p.runs.iter().flat_map(|r| &r.props.sdt)).for_each(&mut wrapper);
                    for o in objects(p) {
                        if let Some(name) = o.bookmark() {
                            ids.names.insert(name.to_owned());
                        }
                        if let Some(uid) = o.tool_uid().filter(|_| !matches!(o, InlineObject::Equation { .. })) {
                            ids.last_drawing = ids.last_drawing.max(uid);
                        }
                    }
                }
                Block::Table(t) => {
                    ids.tables.extend(t.id);
                    t.wrap.iter().chain(t.rows.iter().flat_map(|r| &r.wrap)).for_each(wrapper);
                    ids.paragraphs.extend(t.rows.iter().filter_map(|r| r.props.para_id));
                }
            }
        }
        ids
    }

    fn wrappers(&mut self, wrappers: &mut [Wrapper]) -> Result<()> {
        for w in wrappers {
            if let Some(id) = self.wrappers.get(&w.id) {
                w.id = *id;
            } else {
                let id = next(&mut self.last_wrapper)?;
                self.wrappers.insert(w.id, id);
                w.id = id;
            }
            if let Some(range) = control_number(w) {
                let number = match self.controls.get(&w.id) {
                    Some(&n) => n,
                    None => {
                        // What a cut took out keeps its number where it lands.
                        let own = w.xml.get(range.clone()).and_then(|n| n.parse::<u32>().ok());
                        let mut n = own.unwrap_or(0);
                        while n == 0 || !self.control_numbers.insert(n) {
                            n = next(&mut self.last_control)?;
                        }
                        self.controls.insert(w.id, n);
                        n
                    }
                };
                w.xml.replace_range(range, &number.to_string());
            }
        }
        Ok(())
    }

    fn bookmark(&mut self, name: &str) {
        if self.bookmarks.contains_key(name) {
            return;
        }
        let mut new = name.to_owned();
        let mut n = 1;
        while !self.names.insert(new.clone()) {
            n += 1;
            let suffix = format!("_{n}");
            let end = name.floor_char_boundary(40 - suffix.len());
            new = format!("{}{suffix}", &name[..end]);
        }
        self.bookmarks.insert(name.to_owned(), new);
    }

    fn object(&mut self, o: &mut InlineObject) -> Result<()> {
        if let Some((old, kind)) = story(o) {
            let new = self.parts.get(&old).filter(|(_, k)| *k == kind).map(|&(id, _)| id);
            match o {
                InlineObject::NoteRef { id, .. } => {
                    *id = new.ok_or_else(|| DocError::Invalid(format!("The copied text is missing note {old}.")))?;
                }
                InlineObject::Shape { story, .. } => *story = new,
                _ => {}
            }
        }
        match o {
            InlineObject::BookmarkStart { name } => self.bookmark(name),
            InlineObject::Equation { uid, .. } => *uid = 0,
            _ => {
                if let Some(old) = o.tool_uid() {
                    let new = next(&mut self.last_drawing)?;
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
                    self.object(&mut child.obj)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn renew(&mut self, f: &mut Fragment, comments: &BTreeMap<u32, u32>) -> Result<()> {
        f.visit_blocks(|b| {
            match b {
                Block::Para(p) => {
                    markers(p, comments, &BTreeMap::new());
                    p.props.para_id = p.props.para_id.filter(|id| self.paragraphs.insert(*id));
                    self.wrappers(&mut p.wrap)?;
                    self.wrappers(&mut p.mark.sdt)?;
                    for r in &mut p.runs {
                        self.wrappers(&mut r.props.sdt)?;
                    }
                    for o in &mut p.objects {
                        self.object(o)?;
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
        if !self.bookmarks.is_empty() || !self.drawings.is_empty() {
            f.visit_blocks(|b| {
                if let Block::Para(p) = b {
                    for props in p.runs.iter_mut().map(|r| &mut r.props).chain(std::iter::once(&mut p.mark)) {
                        if let Some(name) = props.link.as_deref().and_then(|s| s.strip_prefix('#')).and_then(|name| self.bookmarks.get(name)) {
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

    /// Whether a field's code changed. A field with a separate copy of the code
    /// must keep the two together.
    fn references(&self, o: &mut InlineObject) -> Result<bool> {
        match o {
            InlineObject::BookmarkStart { name } | InlineObject::BookmarkEnd { name } => {
                if let Some(new) = self.bookmarks.get(name) {
                    name.clone_from(new);
                }
            }
            InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => {
                let Some(range) = bookmark_target(instr) else { return Ok(false) };
                let Some(name) = instr.get(range.clone()) else { return Ok(false) };
                let Some(new) = self.bookmarks.get(name).filter(|s| *s != name) else { return Ok(false) };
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
                    if let Some(new) = self.drawings.get(id) {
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
