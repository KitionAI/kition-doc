//! What an open file calls the things of its document: the parts its headers and footers are in,
//! the numbers of its notes and comments, and its default paragraph style. A document written over
//! that file ([`crate::write_over`]) says the same of them, so that what nobody changed is as the
//! file has it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use kition_doc_doc::{Block, Blocks, Document};

use crate::Flavor;

/// The names of one file. Those of a document read from no file are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// The kind of file it is by the content type of its main part, whatever its extension says.
    pub(crate) flavor: Flavor,
    /// The part each header and footer is in.
    pub(crate) stories: BTreeMap<u32, String>,
    /// The number of each footnote and endnote.
    pub(crate) notes: [BTreeMap<u32, i64>; 2],
    /// The number of each comment, as the file writes it.
    pub(crate) comments: BTreeMap<u32, String>,
    /// Numbers of comments that no other gets, though the document has none by them.
    pub(crate) taken: BTreeSet<String>,
    /// The ids its paragraphs and rows have (`w14:paraId`).
    pub(crate) paragraphs: HashSet<u32>,
    /// The id of the default paragraph style where that is not `Normal`.
    pub(crate) normal: Option<String>,
    /// The part of Kition's own with what comments mention and suggest.
    pub(crate) mentions: Option<String>,
}

impl Names {
    /// The kind of file these are of.
    pub fn flavor(&self) -> Flavor {
        self.flavor
    }

    /// The number of the footnote (or endnote) `part`: the file's, or the next no note has.
    pub(crate) fn note(&mut self, part: u32, foot: bool) -> i64 {
        let [feet, ends] = &mut self.notes;
        let notes = if foot { feet } else { ends };
        if let Some(number) = notes.get(&part) {
            return *number;
        }
        let next = notes.values().max().map_or(1, |last| last.saturating_add(1).max(1));
        notes.insert(part, next);
        next
    }

    /// Gives each comment of `doc` a number: the file's, its own where no other has that, or the
    /// next.
    pub(crate) fn number_comments(&mut self, doc: &Document) {
        let mut taken: BTreeSet<String> = self.comments.values().chain(&self.taken).cloned().collect();
        let mut next = taken.iter().filter_map(|id| id.parse::<u32>().ok()).max().map_or(0, |last| last.saturating_add(1));
        for id in doc.comments.keys().filter(|id| !self.comments.contains_key(id)).copied().collect::<Vec<_>>() {
            let mut number = id;
            while !taken.insert(number.to_string()) {
                number = next;
                next = next.saturating_add(1);
            }
            self.comments.insert(id, number.to_string());
        }
    }

    /// The same names for another view of the document, whose headers, footers, notes and comments
    /// are those of this one by `parts` and `comments`: a KDM state numbers them its own way.
    #[must_use]
    pub fn numbered_as(self, parts: &BTreeMap<u32, u32>, comments: &BTreeMap<u32, u32>) -> Names {
        let part = |id: u32| parts.get(&id).copied();
        Names {
            stories: self.stories.into_iter().filter_map(|(id, name)| Some((part(id)?, name))).collect(),
            notes: self.notes.map(|notes| notes.into_iter().filter_map(|(id, number)| Some((part(id)?, number))).collect()),
            comments: self.comments.into_iter().filter_map(|(id, number)| Some((*comments.get(&id)?, number))).collect(),
            ..self
        }
    }
}

/// The ids of the paragraphs and rows in `blocks`, in their order; nought where one has none.
pub(crate) fn para_ids(blocks: &Blocks, depth: usize, out: &mut Vec<u32>) {
    for block in blocks {
        match &**block {
            Block::Para(para) => out.push(para.props.para_id.unwrap_or(0)),
            Block::Table(table) if depth < 16 => {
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

/// `doc` with none of the ids `gone`.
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
    doc
}
