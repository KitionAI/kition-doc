//! What an open file calls the things of its document: the parts its headers and footers are in,
//! the numbers of its notes, comments and lists, and its default paragraph style. A document written over
//! that file ([`crate::write_over`]) says the same of them, so that what nobody changed is as the
//! file has it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use kition_doc_doc::{Block, Blocks, Document};

use crate::Flavor;

/// How much the reading of a file found nested deeper than Kition Doc keeps apart. The fields inside
/// a table that is itself too deep are not looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flattened {
    /// Fields inside [`MAX_FIELD_DEPTH`] others.
    pub fields: usize,
    /// Tables read as text, with those inside them. At most [`kition_doc_doc::MAX_TABLE_DEPTH`] levels are
    /// kept: a control or another wrapper around a table takes a quarter of one.
    pub tables: usize,
}

/// Deepest field nesting a file is read with.
pub const MAX_FIELD_DEPTH: usize = 32;

/// The names of one file. Those of a document read from no file are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// The kind of file it is by the content type of its main part, whatever its extension says.
    pub(crate) flavor: Flavor,
    /// The part each header and footer is in.
    pub(crate) stories: BTreeMap<u32, String>,
    /// The number of each footnote and endnote.
    pub(crate) notes: [BTreeMap<u32, i64>; 2],
    /// Of the footnotes and of the endnotes: what stands there beside the notes of the text (the line
    /// above them), each by its type and its number.
    pub(crate) marks: [Vec<(String, i64)>; 2],
    /// The highest number any footnote or endnote has there.
    pub(crate) last_note: [i64; 2],
    /// The number of each comment, as the file writes it.
    pub(crate) comments: BTreeMap<u32, String>,
    /// Numbers of comments that no other gets, though the document has none by them.
    pub(crate) taken: BTreeSet<String>,
    /// The number of each list, and of each definition lists are made by.
    pub(crate) lists: BTreeMap<u32, u32>,
    pub(crate) definitions: BTreeMap<u32, u32>,
    /// The ids its paragraphs and rows have (`w14:paraId`).
    pub(crate) paragraphs: HashSet<u32>,
    /// The id of the default paragraph style where that is not `Normal`.
    pub(crate) normal: Option<String>,
    /// The part of Kition's own with what comments mention and suggest.
    pub(crate) mentions: Option<String>,
    /// The bound controls filled in since the file was opened, whose data says so there, and those
    /// that are bound to nothing there any more ([`crate::bound`]).
    pub(crate) filled: BTreeSet<u32>,
    pub(crate) freed: BTreeSet<u32>,
    /// What the reading of the file found nested too deep to be kept apart.
    pub(crate) flattened: Flattened,
}

impl Names {
    /// The kind of file these are of.
    pub fn flavor(&self) -> Flavor {
        self.flavor
    }

    /// What the reading of the file found nested too deep to be kept apart.
    pub fn flattened(&self) -> Flattened {
        self.flattened
    }

    /// The number of the footnote (or endnote) `part`: the file's, or the next no note has.
    pub(crate) fn note(&mut self, part: u32, foot: bool) -> i64 {
        let at = usize::from(!foot);
        let (Some(notes), Some(last)) = (self.notes.get_mut(at), self.last_note.get(at)) else { return 0 };
        if let Some(number) = notes.get(&part) {
            return *number;
        }
        let next = notes.values().chain([last]).max().map_or(1, |last| last.saturating_add(1).max(1));
        notes.insert(part, next);
        next
    }

    /// Gives each comment of `doc` a number: the file's, its own where no other has that, or the
    /// next.
    pub(crate) fn number_comments(&mut self, doc: &Document) {
        let mut taken: BTreeSet<String> = self.comments.values().chain(&self.taken).cloned().collect();
        let mut next = taken.iter().filter_map(|id| id.parse::<u32>().ok()).max().map_or(0, |last| last.wrapping_add(1));
        for id in doc.comments.keys().filter(|id| !self.comments.contains_key(id)).copied().collect::<Vec<_>>() {
            let mut number = id;
            while !taken.insert(number.to_string()) {
                number = next;
                next = next.wrapping_add(1);
            }
            self.comments.insert(id, number.to_string());
        }
    }

    /// Gives each list of `doc` and each definition a number: the file's, its own where nothing there
    /// has that, or the next. `there`: the numbers its lists and its definitions have in the file.
    pub(crate) fn number_lists(&mut self, doc: &Document, there: [BTreeSet<u32>; 2]) {
        fn number(known: &mut BTreeMap<u32, u32>, is: &BTreeSet<u32>, mut taken: BTreeSet<u32>) {
            taken.extend(known.values());
            taken.insert(0);
            known.retain(|id, _| is.contains(id));
            let mut next = taken.last().map_or(1, |last| last.wrapping_add(1));
            for id in is {
                if known.contains_key(id) {
                    continue;
                }
                let mut own = *id;
                while !taken.insert(own) {
                    own = next;
                    next = next.wrapping_add(1);
                }
                known.insert(*id, own);
            }
        }
        let [lists, definitions] = there;
        number(&mut self.lists, &doc.numbering.nums.iter().map(|list| list.id).filter(|id| *id != 0).collect(), lists);
        number(&mut self.definitions, &doc.numbering.abstracts.iter().map(|one| one.id).collect(), definitions);
    }

    /// The same names for another view of the document, whose headers, footers, notes and comments
    /// are those of this one by `parts` and `comments`, and its lists and their definitions by
    /// `lists`: a KDM state numbers them its own way.
    #[must_use]
    pub fn numbered_as(self, parts: &BTreeMap<u32, u32>, comments: &BTreeMap<u32, u32>, lists: [&BTreeMap<u32, u32>; 2]) -> Names {
        let part = |id: u32| parts.get(&id).copied();
        let list = |numbers: BTreeMap<u32, u32>, is: &BTreeMap<u32, u32>| {
            numbers.into_iter().filter_map(|(id, number)| Some((*is.get(&id)?, number))).collect()
        };
        let [own, definitions] = lists;
        Names {
            stories: self.stories.into_iter().filter_map(|(id, name)| Some((part(id)?, name))).collect(),
            notes: self.notes.map(|notes| notes.into_iter().filter_map(|(id, number)| Some((part(id)?, number))).collect()),
            comments: self.comments.into_iter().filter_map(|(id, number)| Some((*comments.get(&id)?, number))).collect(),
            lists: list(self.lists, own),
            definitions: list(self.definitions, definitions),
            ..self
        }
    }
}

/// The ids of the paragraphs and rows in `blocks`, in their order; nought where one has none.
pub(crate) fn para_ids(blocks: &Blocks, depth: usize, out: &mut Vec<u32>) {
    for block in blocks {
        match &**block {
            Block::Para(para) => out.push(para.props.para_id.unwrap_or(0)),
            Block::Table(table) if depth < kition_doc_doc::MAX_TABLE_DEPTH => {
                for row in &table.rows {
                    out.push(row.props.para_id.unwrap_or(0));
                    row.cells.iter().for_each(|cell| para_ids(&cell.blocks, depth + 1, out));
                }
            }
            Block::Table(_) => {}
        }
    }
}

/// Every such id in `doc`.
pub(crate) fn all_para_ids(doc: &Document) -> HashSet<u32> {
    let mut out = Vec::new();
    para_ids(&doc.body, 0, &mut out);
    doc.parts.values().for_each(|part| para_ids(&part.blocks, 0, &mut out));
    out.into_iter().filter(|id| *id != 0).collect()
}

/// `doc` with none of the ids `gone`, for its comments either.
pub(crate) fn without_para_ids(doc: &Document, gone: &HashSet<u32>) -> Document {
    fn clear(blocks: &mut Blocks, gone: &HashSet<u32>, depth: usize) {
        for block in blocks.iter_mut() {
            let mut ids = Vec::new();
            para_ids(&Blocks::from(vec![block.clone()]), depth, &mut ids);
            // The others stay shared.
            if !ids.iter().any(|id| gone.contains(id)) {
                continue;
            }
            let own = |id: &mut Option<u32>| *id = id.filter(|id| !gone.contains(id));
            match Arc::make_mut(block) {
                Block::Para(para) => own(&mut para.props.para_id),
                Block::Table(table) => {
                    for row in &mut table.rows {
                        own(&mut row.props.para_id);
                        row.cells.iter_mut().for_each(|cell| clear(&mut cell.blocks, gone, depth + 1));
                    }
                }
            }
        }
    }
    let mut doc = doc.clone();
    clear(&mut doc.body, gone, 0);
    doc.parts.values_mut().for_each(|part| clear(&mut part.blocks, gone, 0));
    let of_comment = |id: &str| u32::from_str_radix(id, 16).is_ok_and(|id| gone.contains(&id));
    let unmarked: Vec<u32> = doc.comments.iter().filter(|(_, comment)| of_comment(&comment.para_id)).map(|(id, _)| *id).collect();
    for id in unmarked {
        if let Some(comment) = doc.comments.get_mut(&id) {
            comment.para_id = String::new();
        }
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_doc_doc::Comment;
    use kition_doc_doc::numbering::{AbstractNum, Num};

    #[test]
    fn a_new_comment_finds_a_number_also_after_the_last_there_is() {
        let mut names = Names { comments: BTreeMap::from([(1, "3".into()), (2, "4294967295".into())]), ..Names::default() };
        let mut doc = Document::new();
        for id in [1, 2, 3] {
            doc.comments.insert(id, Comment::default());
        }
        names.number_comments(&doc);
        assert_eq!(names.comments[&3], "0");
    }

    #[test]
    fn lists_have_the_numbers_of_the_file_and_new_ones_none_of_them() {
        // The document numbers its lists from one; the file has them as 7 and 9, and one more.
        let mut names = Names { lists: BTreeMap::from([(1, 7), (2, 9)]), definitions: BTreeMap::from([(1, 4)]), ..Names::default() };
        let mut doc = Document::new();
        doc.numbering.nums = [1, 3, 9].map(|id| Num { id, abstract_id: 1, ..Num::default() }).to_vec();
        doc.numbering.abstracts = vec![AbstractNum { id: 1, name: None, levels: Vec::new() }, AbstractNum { id: 2, name: None, levels: Vec::new() }];
        names.number_lists(&doc, [BTreeSet::from([3, 7, 9]), BTreeSet::from([4])]);
        assert_eq!(names.lists, BTreeMap::from([(1, 7), (3, 10), (9, 11)]), "none by the number of the one that went");
        assert_eq!(names.definitions, BTreeMap::from([(1, 4), (2, 2)]));
    }

    #[test]
    fn a_new_note_comes_after_all_that_is_there() {
        let mut names = Names { last_note: [1, 0], ..Names::default() };
        assert_eq!((names.note(5, true), names.note(6, true), names.note(7, false)), (2, 3, 1));
        assert_eq!(Names::default().note(5, true), 1);
    }
}
