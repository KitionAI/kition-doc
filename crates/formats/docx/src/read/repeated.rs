//! Count the stories of a repeated body before making the copies.

use super::story::{MAX_BOOKMARK_BYTES, graphic_work};
use super::{MAX_GRAPHIC_WORK, MAX_PARTS};
use crate::DocxError;
use crate::package::{MAX_ENTRIES, MAX_PART};
use crate::xml::MAX_ELEMENTS;
use kition_doc_doc::{Block, Blocks, BoxBudget, Document, InlineObject, PartKind, StoryRef};

/// Each reference to a text box writes its own copy, even if two boxes share a story.
/// Notes, headers and comment threads are copied once per letter only when the body uses them.
pub fn check_repeated_body(doc: &Document, copies: usize) -> Result<(), DocxError> {
    let repeated = doc.fragment_from_blocks(doc.body.iter().map(|b| (**b).clone()).collect());
    let copied_comments: std::collections::HashSet<_> = repeated.comments.values().map(|c| c.part).collect();
    let mut total =
        Total { parts: doc.comments.len().saturating_add(repeated.comments.len().saturating_mul(copies.saturating_sub(1))), ..Default::default() };
    Size::default().count(doc, &doc.body, copies, &mut total, &mut BoxBudget::default())?;
    let mut notes = Size::default();
    let mut ends = Size::default();
    let mut comments = Size::default();
    for story in doc.shown_stories() {
        let StoryRef::Part(id) = story else { continue };
        let Some(part) = doc.parts.get(&id) else { continue };
        let times = if repeated.parts.contains_key(&id) || copied_comments.contains(&id) { copies } else { 1 };
        let mut single = Size { separate: true, ..Default::default() };
        let size = match part.kind {
            PartKind::TextBox => continue,
            PartKind::Footnote => &mut notes,
            PartKind::Endnote => &mut ends,
            PartKind::Comment => &mut comments,
            PartKind::Header | PartKind::Footer => {
                total.files = total.files.saturating_add(times);
                &mut single
            }
        };
        if part.kind != PartKind::Comment {
            total.parts = total.parts.saturating_add(times);
        }
        size.count(doc, &part.blocks, times, &mut total, &mut BoxBudget::default())?;
    }
    if total.parts > MAX_PARTS {
        return Err(DocxError::Limit(format!("the merged document would have more than {MAX_PARTS} parts")));
    }
    if total.files > MAX_ENTRIES {
        return Err(DocxError::Limit(format!("the merged file would have more than {MAX_ENTRIES} entries")));
    }
    if total.graphics > MAX_GRAPHIC_WORK {
        return Err(DocxError::Limit(format!("the merged charts would exceed {MAX_GRAPHIC_WORK} items and path segments")));
    }
    Ok(())
}

#[derive(Default)]
struct Total {
    parts: usize,
    files: usize,
    graphics: usize,
}

// Lower bounds for one XML part. The finished package is checked with the actual
// field results and markup before it can replace the letter.
#[derive(Default)]
struct Size {
    // Each header and footer gets its own XML file.
    separate: bool,
    elements: usize,
    bytes: u64,
}

impl Size {
    fn count(&mut self, doc: &Document, blocks: &Blocks, times: usize, total: &mut Total, boxes: &mut BoxBudget) -> Result<(), DocxError> {
        let in_file = if self.separate { 1 } else { times };
        let mut todo: Vec<_> = blocks.iter().collect();
        while let Some(block) = todo.pop() {
            self.elements = self.elements.saturating_add(in_file);
            match &**block {
                Block::Table(t) => todo.extend(t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks)),
                Block::Para(p) => {
                    let text = p.text.len().saturating_sub(p.objects.len().saturating_mul(kition_doc_doc::para::OBJ.len_utf8()));
                    self.bytes = self.bytes.saturating_add((text as u64).saturating_mul(in_file as u64));
                    for o in &p.objects {
                        if let InlineObject::BookmarkStart { name } = o
                            && (name.is_empty() || name.len() > MAX_BOOKMARK_BYTES)
                        {
                            return Err(DocxError::Limit(format!("a bookmark name must have 1 to {MAX_BOOKMARK_BYTES} bytes")));
                        }
                        if o.bookmark().is_some() {
                            self.elements = self.elements.saturating_add(in_file);
                        }
                        // A chart has a separate drawing id and is built again for each copy.
                        if let InlineObject::Graphic { graphic, .. } = o
                            && graphic.kind == kition_doc_doc::graphic::GraphicKind::Chart
                        {
                            total.graphics = total.graphics.saturating_add(graphic_work(&graphic.items).saturating_mul(times));
                            if graphic.source.is_none() && graphic.chart.is_some() {
                                total.files = total.files.saturating_add(times);
                            }
                        }
                        for id in o.text_boxes() {
                            if let Some(part) = doc.parts.get(&id) {
                                if !boxes.enter(id) {
                                    return Err(DocxError::Limit("the merged letter has too many nested text boxes".into()));
                                }
                                total.parts = total.parts.saturating_add(times);
                                self.count(doc, &part.blocks, times, total, boxes)?;
                                boxes.leave();
                            }
                        }
                    }
                }
            }
        }
        if self.elements > MAX_ELEMENTS || self.bytes > MAX_PART {
            return Err(DocxError::Limit(format!("a merged part would exceed {MAX_ELEMENTS} XML elements or {MAX_PART} bytes")));
        }
        Ok(())
    }
}
