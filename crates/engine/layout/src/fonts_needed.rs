//! Which fonts a document needs, before it is laid out.
//!
//! A layout asks for the font files its text needs that are not here
//! ([`kition_doc_fonts::FontFace::need_file`]) and is done again with them. Of a long document that is
//! as long again; this goes through its text first and only looks each character's face up.

use kition_doc_doc::Block;
use kition_doc_doc::numbering::Counters;
use kition_doc_doc::{Blocks, Document, PartKind, StoryRef};

use crate::para::{self, CellText, ParaEnv};
use crate::{FieldCtx, LayoutOptions, table};

/// Tables in tables beyond this deep are left to the layout.
const MAX_DEPTH: usize = kition_doc_doc::MAX_TABLE_DEPTH;

/// Asks for the font files `doc`'s text needs that are not here. What only a layout finds out (the
/// font of an equation field, a line's number) it asks for itself.
pub fn want_fonts(doc: &Document, opts: &LayoutOptions) {
    let shown = doc.parts.iter().filter(|(_, part)| part.kind != PartKind::Comment).map(|(id, _)| StoryRef::Part(*id));
    let fields = FieldCtx { page: 1, pages: 1, section_pages: 1, section: 1, ..FieldCtx::default() };
    let mut walk = Walk { doc, opts, fields, counters: Counters::default() };
    for story in std::iter::once(StoryRef::Body).chain(shown) {
        if let Some(blocks) = doc.story(story) {
            walk.blocks(blocks, None, 0);
        }
    }
}

struct Walk<'a> {
    doc: &'a Document,
    opts: &'a LayoutOptions,
    fields: FieldCtx,
    counters: Counters,
}

impl Walk<'_> {
    fn blocks(&mut self, blocks: &Blocks, table: Option<&CellText>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for block in blocks.iter() {
            match &**block {
                Block::Para(p) => {
                    let list = p.props.numbering.or_else(|| self.doc.styles.resolve_para(&p.props).numbering).filter(|list| list.num != 0);
                    let label = list.and_then(|list| self.counters.next_label(&self.doc.numbering, list.num, list.level));
                    let env = ParaEnv {
                        doc: self.doc,
                        width: 0.0,
                        margins: (0.0, 0.0),
                        label,
                        fields: &self.fields,
                        show_hidden: self.opts.show_hidden,
                        hide_deleted: self.opts.hide_deleted,
                        table,
                        proofing: false,
                        exclusions: &[],
                        eq_number: 0,
                        grid_pitch: None,
                        char_grid: None,
                        vertical: false,
                        upright: para::Upright::default(),
                        kern_marks: false,
                        held: crate::para::Held::Page,
                        widths: &[],
                        fitted: &[],
                    };
                    para::want_fonts(p, &env);
                }
                Block::Table(t) => table::each_cell(self.doc, t, &mut |cell, text| self.blocks(&cell.blocks, text, depth + 1)),
            }
        }
    }
}
