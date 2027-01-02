//! Blocks, paragraphs, runs, objects and tables → WordprocessingML.

use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, InkStroke};
use kition_doc_doc::graphic::TextFrame;
use kition_doc_doc::para::{Anchor, CodeField, Float, NoteKind, Wrap, WrapPolygon};
use kition_doc_doc::props::{CharProps, LineSpacing, PropChange, Wrapper};
use kition_doc_doc::section::{LineNumberRestart, NoteNumbering, SectionProps, SectionStart};
use kition_doc_doc::styles::StyleSheet;
use kition_doc_doc::table::Table;
use kition_doc_doc::{Block, Blocks, InlineObject, Paragraph, RevisionKind, Run, WrapperKind};

use super::props::{ChangeAttrs, borders, open_change, ppr_inner, rpr, rpr_inner, tblpr, tcpr, trpr};
use super::{PartRels, Writer};
use crate::bands::Bands;
use crate::marks::{self, FieldMark};
use crate::package::rt;
use crate::units::{emu, n, twips};
use crate::xml::W;

const MAX_DEPTH: usize = kition_doc_doc::MAX_TABLE_DEPTH;

enum Piece<'a> {
    Text(String),
    Tab,
    Br(Option<&'static str>),
    NbHyphen,
    SoftHyphen,
    Obj(&'a InlineObject),
}

impl Writer<'_> {
    /// A chart edited or made here, as it is written: its part as it is now, bound to a new
    /// workbook of its data when it no longer names one (its data were edited, or it is new), so
    /// Word's Edit Data opens them as cells. `None` for a graphic read and left alone.
    fn edited_chart(&self, g: &kition_doc_doc::graphic::Graphic) -> Option<super::embed::EditedChart> {
        if !crate::read::chart_edited(self.doc, g) {
            return None;
        }
        let part = crate::read::chart_part(self.doc, g)?;
        if kition_office_core::chart::codec::has_workbook(&part) {
            return Some(super::embed::EditedChart { xml: std::sync::Arc::new(part), workbook: None });
        }
        match (kition_office_core::chart::codec::read(&part), kition_office_core::chart::codec::bind_workbook(&part, super::embed::WORKBOOK_RID)) {
            (Ok(spec), Ok(bound)) => Some(super::embed::EditedChart {
                xml: std::sync::Arc::new(bound),
                workbook: Some(kition_office_core::chart::workbook::workbook(&spec)),
            }),
            _ => Some(super::embed::EditedChart { xml: std::sync::Arc::new(part), workbook: None }),
        }
    }

    /// Write a block list. `top` = body level (sections allowed); `depth`: how many tables of its
    /// story it is in.
    pub fn blocks(&mut self, w: &mut W, bl: &Blocks, rels: &mut PartRels, top: bool, depth: usize) {
        if depth > MAX_DEPTH {
            w.raw("<w:p/>");
            return;
        }
        let toc = if top { toc_span(bl, &self.doc.styles) } else { None };
        // Whether the heading's TOC field was written and still needs its end.
        let mut toc_field_open = false;
        // The content controls and custom XML elements open around the blocks.
        let mut open = OpenWrappers::default();
        for (i, b) in bl.iter().enumerate() {
            open.follow_blocks(w, block_wrap(b), self);
            if matches!(**b, Block::Para(_)) {
                self.field_ends = open.fields_ending(bl.get(i + 1).map_or(&[], |b| block_wrap(b)));
            }
            if let Block::Para(p) = &**b
                && self.chunks(w, p, rels, top)
            {
                continue;
            }
            if let Some((start, end)) = toc {
                if i == start {
                    w.raw(TOC_SDT_OPEN);
                    self.toc_hold_end = true;
                }
                self.toc_begin_here = toc_field_open && i == start + 1;
                self.toc_end_here = toc_field_open && i == end;
            }
            match &**b {
                Block::Para(p) => self.para(w, p, rels, top),
                Block::Table(t) => self.table(w, t, rels, depth),
            }
            if let Some((start, end)) = toc {
                if i == start {
                    // `field` holds the heading's TOC field back for the first entry.
                    self.toc_hold_end = false;
                    toc_field_open = self.toc_field.is_some();
                }
                if i == end {
                    w.raw("</w:sdtContent></w:sdt>");
                }
            }
        }
        let wrapped_table_last =
            bl.last().is_some_and(|b| matches!(**b, Block::Table(_)) && block_wrap(b).iter().any(|w| w.kind() == WrapperKind::Element));
        if wrapped_table_last {
            // The paragraph a story must end with goes outside the table's wrapper.
            open.follow_blocks(w, &[], self);
        }
        // The marks of the template fields that end at a table, or where only another file's content
        // stands, need a paragraph too.
        let chunk_last = !top && bl.last().and_then(|b| b.as_para()).is_some_and(|p| p.objects.iter().any(is_chunk));
        if bl.last().is_none_or(|b| matches!(**b, Block::Table(_))) || chunk_last || !self.field_starts.is_empty() {
            match std::mem::take(&mut self.field_starts) {
                marks if marks.is_empty() => w.raw("<w:p/>"),
                marks => w.raw(&format!("<w:p>{marks}</w:p>")),
            }
        }
        open.follow_blocks(w, &[], self);
    }

    /// A paragraph holding another file's content (`w:altChunk`), which stands beside paragraphs,
    /// not in one: it is written before or after what else the paragraph holds. False for any other.
    fn chunks(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, top: bool) -> bool {
        if !p.objects.iter().any(is_chunk) {
            return false;
        }
        let mut rest = p.clone();
        let (mut before, mut after) = (String::new(), String::new());
        for off in p.object_offsets().into_iter().rev() {
            let Some(InlineObject::Opaque { xml, .. }) = p.object_at(off).filter(|o| is_chunk(o)) else { continue };
            let markup = crate::xml::parse(xml.as_bytes()).ok().and_then(|e| self.related(e, rels)).map(|e| e.to_xml()).unwrap_or_default();
            let _ = rest.delete(off, off + kition_doc_doc::para::OBJ.len_utf8());
            if off == 0 { &mut before } else { &mut after }.insert_str(0, &markup);
        }
        w.raw(&before);
        if !rest.text.is_empty() || rest.section.is_some() {
            self.para(w, &rest, rels, top);
        } else {
            // No paragraph here for the end marks of template fields: the next one has them.
            let ends = std::mem::take(&mut self.field_ends);
            self.field_starts.push_str(&ends);
        }
        w.raw(&after);
        true
    }

    fn para(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, top: bool) {
        // Keep the original frame around a dropped word while it still starts the paragraph.
        if let Some(lines) = p.props.drop_cap.filter(|l| *l > 0)
            && let Some(first) = p.text.chars().next().filter(|c| !matches!(*c, kition_doc_doc::para::OBJ | '\t' | '\n' | '\u{c}' | '\u{e}'))
            && p.text.len() > first.len_utf8()
        {
            let mut head = p.clone();
            let word = p.dropped_word.as_deref().filter(|word| !word.is_empty() && p.text.starts_with(word) && word.len() < p.text.len());
            let tail = head.split_off(word.map_or(first.len_utf8(), str::len)).ok();
            if let Some(mut tail) = tail {
                head.props.drop_cap = Some(lines);
                // An exact height, and an indent, are the letter's own: its paragraph's are not written there.
                if matches!(head.props.line_spacing, Some(LineSpacing::Exactly(_))) {
                    head.props.line_spacing = Some(LineSpacing::Multiple(1.0));
                }
                if let Some(height) = head.props.drop_cap_height {
                    head.props.line_spacing = Some(LineSpacing::Exactly(height));
                    head.props.space_before = Some(head.props.drop_cap_space_before.unwrap_or(0.0));
                    (head.props.space_before_lines, head.props.space_before_auto) = (None, None);
                    (head.props.space_after, head.props.space_after_lines, head.props.space_after_auto) = (Some(0.0), None, None);
                }
                if let Some(indent) = head.props.drop_cap_indent {
                    (head.props.indent_left, head.props.indent_first) = (Some(0.0), Some(indent));
                } else if head.props.drop_cap_in_margin == Some(true) {
                    (head.props.indent_left, head.props.indent_first) = (None, None);
                }
                head.section = None;
                let ends = std::mem::take(&mut self.field_ends);
                self.para_inner(w, &head, rels, false, true);
                self.field_ends = ends;
                tail.props.clear_drop_cap();
                tail.section = p.section.clone();
                self.para_inner(w, &tail, rels, top, false);
                return;
            }
        }
        self.para_inner(w, p, rels, top, false);
    }

    fn para_inner(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, top: bool, framed: bool) {
        // The id is that of the paragraph, not of the frame with its first letter.
        let para_id = if framed { None } else { self.take_para_id(p) };
        match &para_id {
            Some(id) => w.open("w:p", &[("w14:paraId", id), ("w14:textId", "77777777")]),
            None => w.open("w:p", &[]),
        }
        let mut pp = p.props.clone();
        pp.para_id = None;
        if !framed {
            pp.clear_drop_cap();
        }
        let section = if top { p.section.as_deref() } else { None };
        // A tracked paragraph mark: `w:ins` / `w:del` first in the mark's `w:rPr` (CT_ParaRPr).
        let mark_revs: Vec<(u32, &str)> = [(p.mark.ins, "w:ins"), (p.mark.del, "w:del")]
            .into_iter()
            .filter_map(|(idx, tag)| idx.filter(|i| self.rev_kind(Some(*i)).is_some_and(|k| k != RevisionKind::Format)).map(|i| (i, tag)))
            .collect();
        let has_mark = super::props::has_rpr(&p.mark) || !mark_revs.is_empty() || p.mark.fmt_change.is_some();
        if !pp.is_empty() || has_mark || section.is_some() {
            w.open("w:pPr", &[]);
            let num_change = pp.num_change.as_ref().map(|c| {
                let mut a = self.change_attrs(c.rev);
                a.push(("w:original", c.original.clone()));
                a
            });
            ppr_inner(w, &pp, framed, num_change.as_ref(), self.char_indents(&pp));
            if has_mark {
                w.open("w:rPr", &[]);
                for (idx, tag) in mark_revs {
                    let (id, author, date) = self.rev_attrs(idx);
                    if date.is_empty() {
                        w.empty(tag, &[("w:id", &id), ("w:author", &author)]);
                    } else {
                        w.empty(tag, &[("w:id", &id), ("w:author", &author), ("w:date", &date)]);
                    }
                }
                rpr_inner(w, &p.mark);
                if let Some(ch) = p.mark.fmt_change.as_deref() {
                    self.rpr_change(w, ch);
                }
                w.close("w:rPr");
            }
            if let Some(s) = section {
                let kept = marks::find(&p.wrap, WrapperKind::Section);
                self.sectpr(w, s, kept.as_ref(), rels);
            }
            // The paragraph properties before a tracked change come last (§17.13.5.29).
            if let Some(ch) = &pp.fmt_change {
                let a = self.change_attrs(ch.rev);
                open_change(w, "w:pPrChange", &a);
                w.open("w:pPr", &[]);
                ppr_inner(w, &ch.old, false, None, self.char_indents(&ch.old));
                w.close("w:pPr");
                w.close("w:pPrChange");
            }
            w.close("w:pPr");
        }
        // A note's (or a comment's) first paragraph starts with its reference mark. When the paragraph holds the
        // note's reference to itself (notes read from a file, or made by footnote.insert),
        // the mark is written there instead, with that reference's formatting.
        if !self.holds_own_ref(p)
            && let Some(mark) = self.pending_mark.take()
        {
            // A comment's mark takes the comment reference style's look; a note's is superscript.
            if mark == "w:annotationRef" {
                w.raw("<w:r>");
            } else {
                w.raw("<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>");
            }
            w.empty(mark, &[]);
            w.raw("</w:r>");
        }
        // Taken before the content so a nested story (a text box in an entry) can't claim them.
        if std::mem::take(&mut self.toc_begin_here)
            && let Some((instr, locked, props)) = self.toc_field.take()
        {
            self.rev_open(w, &props);
            self.field_start(w, &instr, &[], &[], locked, &props);
            self.rev_close(w, &props);
        }
        let toc_end = std::mem::take(&mut self.toc_end_here);
        let (starts, ends) = (std::mem::take(&mut self.field_starts), std::mem::take(&mut self.field_ends));
        w.raw(&starts);
        self.para_content(w, p, rels);
        w.raw(&ends);
        if toc_end {
            w.raw(r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
        }
        w.close("w:p");
    }

    fn para_content(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels) {
        // Split into pieces with their props.
        let mut pieces: Vec<(Piece, &CharProps)> = Vec::new();
        let mut k = 0usize;
        for (range, props) in p.run_ranges() {
            let Some(text) = p.text.get(range) else { continue };
            let mut buf = String::new();
            for c in text.chars() {
                let special = match c {
                    '\t' => Some(Piece::Tab),
                    '\n' => Some(Piece::Br(None)),
                    '\u{000C}' => Some(Piece::Br(Some("page"))),
                    '\u{000E}' => Some(Piece::Br(Some("column"))),
                    '\u{2011}' => Some(Piece::NbHyphen),
                    '\u{00AD}' => Some(Piece::SoftHyphen),
                    kition_doc_doc::para::OBJ => {
                        let o = p.objects.get(k);
                        k += 1;
                        Some(match o {
                            Some(o) => Piece::Obj(o),
                            None => Piece::Text(String::new()),
                        })
                    }
                    _ => None,
                };
                match special {
                    Some(sp) => {
                        if !buf.is_empty() {
                            pieces.push((Piece::Text(std::mem::take(&mut buf)), props));
                        }
                        pieces.push((sp, props));
                    }
                    None => buf.push(c),
                }
            }
            if !buf.is_empty() {
                pieces.push((Piece::Text(buf), props));
            }
        }

        let mut open_link: Option<(String, Option<u32>)> = None;
        // The content controls and custom XML elements open around the runs (outside a link).
        let mut open_sdt = OpenWrappers::default();
        let mut i = 0;
        while i < pieces.len() {
            let Some((piece, props)) = pieces.get(i) else { break };
            let props: &CharProps = props;
            if !open_sdt.same(&props.sdt) {
                if open_link.is_some() {
                    w.close("w:hyperlink");
                    open_link = None;
                }
                open_sdt.follow(w, &props.sdt, &mut self.field_marks);
            }
            // Hyperlink grouping, with what the file says of the link beside its address.
            let link = props.link.as_deref().filter(|l| !l.is_empty()).map(|l| (l, marks::link_attrs(&props.sdt, l)));
            if link.as_ref().map(|(l, (id, _))| (*l, *id)) != open_link.as_ref().map(|(l, id)| (l.as_str(), *id)) {
                if open_link.is_some() {
                    w.close("w:hyperlink");
                }
                open_link = None;
                if let Some((l, (id, says))) = link {
                    let rid = if l.starts_with('#') { None } else { Some(rels.add(rt::HYPERLINK, l, true)) };
                    let mut attrs = vec![match &rid {
                        Some(rid) => ("r:id", rid.as_str()),
                        None => ("w:anchor", l.trim_start_matches('#')),
                    }];
                    attrs.push(("w:history", "1"));
                    attrs.extend(says.iter().map(|(k, v)| (*k, v.as_str())));
                    w.open("w:hyperlink", &attrs);
                    open_link = Some((l.to_string(), id));
                }
            }
            // The base text of one phonetic guide is written under it.
            let marker = |piece: &Piece| matches!(piece, Piece::Obj(o) if o.is_marker());
            if let Some(guide) = marks::id_of(&props.sdt, WrapperKind::Ruby).filter(|_| !marker(piece)) {
                let base = pieces
                    .iter()
                    .skip(i)
                    .take_while(|(_, pr)| marks::id_of(&pr.sdt, WrapperKind::Ruby) == Some(guide) && pr.link == props.link && open_sdt.same(&pr.sdt));
                let mut j = i + base.count().max(1);
                while j > i + 1 && pieces.get(j - 1).is_some_and(|(piece, _)| marker(piece)) {
                    j -= 1;
                }
                self.ruby(w, pieces.get(i..j).unwrap_or(&[]), rels);
                i = j;
                continue;
            }
            i = self.piece(w, &pieces, i, rels);
        }
        if open_link.is_some() {
            w.close("w:hyperlink");
        }
        open_sdt.follow(w, &[], &mut self.field_marks);
    }

    /// Writes the object at `i` of `pieces`, or the run of simple pieces starting there; answers
    /// where the next one starts.
    fn piece(&mut self, w: &mut W, pieces: &[(Piece, &CharProps)], i: usize, rels: &mut PartRels) -> usize {
        let Some((piece, props)) = pieces.get(i) else { return i + 1 };
        let props: &CharProps = props;
        if let Piece::Obj(o) = piece {
            self.object(w, o, props, rels);
            return i + 1;
        }
        // Gather simple pieces sharing these props into one run.
        let mut j = i;
        while let Some((pc, pr)) = pieces.get(j) {
            if matches!(pc, Piece::Obj(_)) || !(std::ptr::eq(*pr, props) || pr.can_merge(props)) {
                break;
            }
            j += 1;
        }
        let del = self.is_del(props);
        self.rev_open(w, props);
        w.open("w:r", &[]);
        self.rpr(w, props);
        for (pc, _) in pieces.get(i..j).unwrap_or(&[]) {
            match pc {
                Piece::Text(t) if !t.is_empty() => w.words(if del { "w:delText" } else { "w:t" }, t),
                Piece::Tab => w.empty("w:tab", &[]),
                Piece::Br(None) => w.empty("w:br", &[]),
                Piece::Br(Some(t)) => w.empty("w:br", &[("w:type", t)]),
                Piece::NbHyphen => w.empty("w:noBreakHyphen", &[]),
                Piece::SoftHyphen => w.empty("w:softHyphen", &[]),
                _ => {}
            }
        }
        w.close("w:r");
        self.rev_close(w, props);
        j.max(i + 1)
    }

    /// The base text `pieces` under its phonetic guide (`w:ruby`), one run in the line. A tracked
    /// change of the whole goes around the guide, of a part of the base around that part.
    fn ruby(&mut self, w: &mut W, pieces: &[(Piece, &CharProps)], rels: &mut PartRels) {
        let Some((_, first)) = pieces.first() else { return };
        let first: &CharProps = first;
        let guide = marks::find(&first.sdt, WrapperKind::Ruby);
        let whole = guide.is_some() && !self.rev_held && pieces.iter().all(|(_, p)| p.ins == first.ins && p.del == first.del);
        if whole {
            self.rev_open(w, first);
            self.rev_held = true;
        }
        if let Some(guide) = &guide {
            w.open("w:r", &[]);
            rpr(w, first);
            w.open("w:ruby", &[]);
            guide.els().for_each(|e| w.raw(&e.to_xml()));
            w.open("w:rubyBase", &[]);
        }
        let mut i = 0;
        while i < pieces.len() {
            i = self.piece(w, pieces, i, rels);
        }
        if guide.is_some() {
            w.close("w:rubyBase");
            w.close("w:ruby");
            w.close("w:r");
        }
        if whole {
            self.rev_held = false;
            self.rev_close(w, first);
        }
    }

    fn rev_kind(&self, idx: Option<u32>) -> Option<RevisionKind> {
        idx.and_then(|i| self.doc.revisions.get(i as usize)).map(|r| r.kind)
    }

    fn is_del(&self, props: &CharProps) -> bool {
        props.del.is_some() && self.rev_kind(props.del) != Some(RevisionKind::Format)
    }

    fn rev_attrs(&mut self, idx: u32) -> (String, String, String) {
        self.next_rev_id += 1;
        let r = self.doc.revisions.get(idx as usize);
        let author = r.map(|r| r.author.clone()).unwrap_or_default();
        let date = r.map(|r| r.date.clone()).unwrap_or_default();
        (self.next_rev_id.to_string(), author, date)
    }

    /// `w:id`, `w:author` and `w:date` of a tracked change by revision `idx`.
    fn change_attrs(&mut self, idx: u32) -> ChangeAttrs {
        let (id, author, date) = self.rev_attrs(idx);
        let mut a = vec![("w:id", id), ("w:author", author)];
        if !date.is_empty() {
            a.push(("w:date", date));
        }
        a
    }

    /// A run's `w:rPr`, with its tracked formatting change last (§17.13.5.31).
    fn rpr(&mut self, w: &mut W, c: &CharProps) {
        let Some(ch) = c.fmt_change.as_deref() else { return rpr(w, c) };
        w.open("w:rPr", &[]);
        rpr_inner(w, c);
        self.rpr_change(w, ch);
        w.close("w:rPr");
    }

    fn rpr_change(&mut self, w: &mut W, ch: &PropChange<CharProps>) {
        let a = self.change_attrs(ch.rev);
        open_change(w, "w:rPrChange", &a);
        w.open("w:rPr", &[]);
        rpr_inner(w, &ch.old);
        w.close("w:rPr");
        w.close("w:rPrChange");
    }

    /// The tracked insertion, deletion or merge kept among `wrappers` (one of each of `kinds`), as
    /// XML with a fresh revision id.
    fn tracked(&mut self, wrappers: &[Wrapper], kinds: &[WrapperKind]) -> String {
        let mut out = String::new();
        for kind in kinds {
            let Some(mut e) = marks::find(wrappers, *kind) else { continue };
            self.next_rev_id += 1;
            e.attrs.retain(|(k, _)| k != "w:id");
            e.attrs.insert(0, ("w:id".into(), self.next_rev_id.to_string()));
            out.push_str(&e.to_xml());
        }
        out
    }

    fn rev_open(&mut self, w: &mut W, props: &CharProps) {
        if self.rev_held {
            return;
        }
        for (idx, tag) in [(props.ins, "w:ins"), (props.del, "w:del")] {
            let Some(idx) = idx else { continue };
            if self.rev_kind(Some(idx)) == Some(RevisionKind::Format) {
                continue;
            }
            let (id, author, date) = self.rev_attrs(idx);
            if date.is_empty() {
                w.open(tag, &[("w:id", &id), ("w:author", &author)]);
            } else {
                w.open(tag, &[("w:id", &id), ("w:author", &author), ("w:date", &date)]);
            }
        }
    }

    fn rev_close(&mut self, w: &mut W, props: &CharProps) {
        if self.rev_held {
            return;
        }
        for (idx, tag) in [(props.del, "w:del"), (props.ins, "w:ins")] {
            if idx.is_some() && self.rev_kind(idx) != Some(RevisionKind::Format) {
                w.close(tag);
            }
        }
    }

    fn object(&mut self, w: &mut W, o: &InlineObject, props: &CharProps, rels: &mut PartRels) {
        match o {
            InlineObject::BookmarkStart { name } => {
                let id = self.bookmark_id(name);
                w.empty("w:bookmarkStart", &[("w:id", &id), ("w:name", name)]);
            }
            InlineObject::BookmarkEnd { name } => {
                let id = self.bookmark_id(name);
                w.empty("w:bookmarkEnd", &[("w:id", &id)]);
            }
            // A reply without a range of its own has its thread's: its markers and its reference
            // follow those of the comment that opens the thread.
            InlineObject::CommentStart { id } => {
                if self.doc.comments.contains_key(id) {
                    let followers = self.comment_followers.get(id).cloned().unwrap_or_default();
                    for c in std::iter::once(*id).chain(followers) {
                        w.empty("w:commentRangeStart", &[("w:id", &self.comment_number(c))]);
                    }
                }
            }
            InlineObject::CommentEnd { id } => {
                if self.doc.comments.contains_key(id) {
                    let followers = self.comment_followers.get(id).cloned().unwrap_or_default();
                    for c in std::iter::once(*id).chain(followers) {
                        let s = self.comment_number(c);
                        w.empty("w:commentRangeEnd", &[("w:id", &s)]);
                        w.open("w:r", &[]);
                        // The reference run's own formatting (Word's is its comment reference style).
                        if super::props::has_rpr(props) {
                            self.rpr(w, props);
                        }
                        w.empty("w:commentReference", &[("w:id", &s)]);
                        w.close("w:r");
                    }
                }
            }
            InlineObject::Equation { linear, display, math, .. } => {
                // Put in or deleted with changes tracked, it stands in the change as a run does.
                self.rev_open(w, props);
                // Automatic equation numbers become text: Word numbers nothing by itself.
                match kition_office_core::math::resolve_numbers(math, *display, &mut self.eq_number) {
                    Some(m) => super::math::write_equation(w, linear, *display, &m, props),
                    None => super::math::write_equation(w, linear, *display, math, props),
                }
                self.rev_close(w, props);
            }
            InlineObject::Field { instr, result, locked, code_runs, code_fields } => {
                self.field(w, instr, code_runs, code_fields, result, *locked, props)
            }
            InlineObject::FieldStart { instr, locked } => {
                self.rev_open(w, props);
                self.field_start(w, instr, &[], &[], *locked, props);
                self.rev_close(w, props);
            }
            InlineObject::FieldEnd => {
                self.rev_open(w, props);
                field_run(w, props, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
                self.rev_close(w, props);
            }
            InlineObject::NoteRef { kind, id, custom } => {
                let foot = *kind == NoteKind::Footnote;
                if self.current_note == Some((foot, *id)) {
                    // The note's own number is the w:footnoteRef / w:endnoteRef mark, written once
                    // per note: here for its first reference to itself, never as a reference.
                    if let Some(mark) = self.pending_mark.take() {
                        let mut p = props.clone();
                        if p.style.is_none() && p.vert_align.is_none() {
                            p.vert_align = Some(kition_doc_doc::props::VertAlign::Superscript);
                        }
                        self.rev_open(w, props);
                        w.open("w:r", &[]);
                        self.rpr(w, &p);
                        w.empty(mark, &[]);
                        w.close("w:r");
                        self.rev_close(w, props);
                    }
                    return;
                }
                let nid = self.note_id(*id, foot);
                let mut p = props.clone();
                if p.style.is_none() && p.vert_align.is_none() {
                    p.vert_align = Some(kition_doc_doc::props::VertAlign::Superscript);
                }
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, &p);
                let tag = if foot { "w:footnoteReference" } else { "w:endnoteReference" };
                if custom.is_empty() {
                    w.empty(tag, &[("w:id", &nid)]);
                } else {
                    self.custom_marked.insert((foot, *id));
                    w.empty(tag, &[("w:customMarkFollows", "1"), ("w:id", &nid)]);
                    w.leaf("w:t", &[("xml:space", "preserve")], custom);
                }
                w.close("w:r");
                self.rev_close(w, props);
            }
            // A chart or diagram read from a file: its frame from the object's size and position,
            // the graphic inside as read (an edited chart with its part as edited). A chart made
            // here gets a new part; other graphics made some other way have nothing to write.
            InlineObject::Graphic { w: gw, h: gh, alt, float, graphic } => {
                // A chart edited or made here: its part as it is now.
                let edited = self.edited_chart(graphic);
                let inner = match (graphic.source.as_deref(), edited.as_ref()) {
                    (Some(src), chart) => self.embedded_xml(src, rels, None, None, chart),
                    (None, Some(chart)) if graphic.kind == kition_doc_doc::graphic::GraphicKind::Chart => Some(self.new_chart_xml(chart, rels)),
                    _ => None,
                };
                let Some(inner) = inner else { return };
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                let docpr = if graphic.uid > 0 { graphic.uid.to_string() } else { self.next_docpr() };
                let name = match graphic.kind {
                    kition_doc_doc::graphic::GraphicKind::Chart => format!("Chart {docpr}"),
                    kition_doc_doc::graphic::GraphicKind::Diagram => format!("Diagram {docpr}"),
                };
                self.drawing_open(w, float, *gw, *gh, &docpr, &name, alt);
                w.empty("wp:cNvGraphicFramePr", &[]);
                w.raw(&inner);
                rel_size(w, float);
                w.close(if float.wrap == Wrap::Inline { "wp:inline" } else { "wp:anchor" });
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Image { media, w: iw, h: ih, alt, float, ole, uid, .. } => {
                // An OLE object read from a file: the object itself, at its current size.
                if let Some(src) = ole.as_deref()
                    && let Some(obj) = self.embedded_xml(src, rels, Some((*iw, *ih, float)), Some(media), None)
                {
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    w.raw(&obj);
                    w.close("w:r");
                    self.rev_close(w, props);
                    return;
                }
                // Without its image (the document lacks it), the picture is written as its frame alone.
                let file = self.media_files.get(media).cloned();
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                // Its number is its drawing id (its tool id), read back as its number. A picture not
                // numbered yet (a document no session opened: every session numbers its pictures,
                // `Document::assign_object_ids`) is written as `0`, read back as not numbered.
                let docpr = uid.to_string();
                let name = format!("Picture {docpr}");
                self.drawing_open(w, float, *iw, *ih, &docpr, &name, alt);
                w.empty("wp:cNvGraphicFramePr", &[]);
                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", "http://schemas.openxmlformats.org/drawingml/2006/picture")]);
                self.pic(w, o, "0", file.as_deref(), (0.0, 0.0), &props.sdt, rels);
                w.close("a:graphicData");
                w.close("a:graphic");
                rel_size(w, float);
                w.close(if float.wrap == Wrap::Inline { "wp:inline" } else { "wp:anchor" });
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Shape { kind, w: sw, h: sh, float, effects, ink, uid, .. } => {
                // A VML text box read from a file, still as read: its drawing around its text; VML
                // Art text: its drawing with its string.
                if let Some(pict) = self.vml_textbox(o, rels).or_else(|| self.vml_art_text(o, rels)) {
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    w.raw(&pict);
                    w.close("w:r");
                    self.rev_close(w, props);
                    return;
                }
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                // The shape's id in the document is its drawing id, so it comes back on reading.
                let docpr = if *uid > 0 { uid.to_string() } else { self.next_docpr() };
                // Ink is told apart by its name (and its pen), which reading looks for.
                let name = shape_name(*kind, ink.first(), &docpr);
                // The effect extent leaves room for the shadow and glow.
                let mut float = *float;
                for (e, fx) in float.effect.iter_mut().zip(kition_doc_doc::effects::extent(effects)) {
                    *e = kition_doc_geom::finite(*e).max(fx);
                }
                let float = &float;
                self.drawing_open(w, float, *sw, *sh, &docpr, &name, "");
                w.empty("wp:cNvGraphicFramePr", &[]);
                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", "http://schemas.microsoft.com/office/word/2010/wordprocessingShape")]);
                self.wsp(w, o, None, (0.0, 0.0), rels);
                w.close("a:graphicData");
                w.close("a:graphic");
                rel_size(w, float);
                w.close(if float.wrap == Wrap::Inline { "wp:inline" } else { "wp:anchor" });
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Group { w: gw, h: gh, float, ch_w, ch_h, children, uid } => {
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                let docpr = if *uid > 0 { uid.to_string() } else { self.next_docpr() };
                let name = format!("Group {docpr}");
                self.drawing_open(w, float, *gw, *gh, &docpr, &name, "");
                w.empty("wp:cNvGraphicFramePr", &[]);
                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup")]);
                // ECMA-376 §20.1.7.6 (`a:xfrm` of a group): the members' space `a:chOff`/`a:chExt`
                // maps onto the group's `a:off`/`a:ext`.
                w.open("wpg:wgp", &[]);
                w.empty("wpg:cNvGrpSpPr", &[]);
                w.open("wpg:grpSpPr", &[]);
                w.open("a:xfrm", &spin_attrs(float.spin()).iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
                w.empty("a:off", &[("x", "0"), ("y", "0")]);
                w.empty("a:ext", &[("cx", &emu(gw.max(0.0))), ("cy", &emu(gh.max(0.0)))]);
                w.empty("a:chOff", &[("x", "0"), ("y", "0")]);
                w.empty("a:chExt", &[("cx", &emu(ch_w.max(0.0))), ("cy", &emu(ch_h.max(0.0)))]);
                w.close("a:xfrm");
                w.close("wpg:grpSpPr");
                for c in children {
                    let at = (c.x, c.y);
                    match &c.obj {
                        InlineObject::Image { media, uid, .. } => {
                            let file = self.media_files.get(media).cloned();
                            self.pic(w, &c.obj, &uid.to_string(), file.as_deref(), at, &props.sdt, rels);
                        }
                        InlineObject::Shape { uid, .. } => {
                            // A member keeps its id (DR2), as a shape on its own does.
                            let id = if *uid > 0 { uid.to_string() } else { self.next_docpr() };
                            self.wsp(w, &c.obj, Some(&id), at, rels);
                        }
                        InlineObject::Graphic { w: fw, h: fh, alt, graphic, .. } => {
                            // A kept chart or diagram member: its frame around the kept graphic.
                            let Some(src) = graphic.source.as_deref() else { continue };
                            let edited = self.edited_chart(graphic);
                            let Some(inner) = self.embedded_xml(src, rels, None, None, edited.as_ref()) else { continue };
                            let id = self.next_docpr();
                            let name = match graphic.kind {
                                kition_doc_doc::graphic::GraphicKind::Chart => format!("Chart {id}"),
                                kition_doc_doc::graphic::GraphicKind::Diagram => format!("Diagram {id}"),
                            };
                            w.open("wpg:graphicFrame", &[]);
                            let mut nv = vec![("id", id.as_str()), ("name", name.as_str())];
                            if !alt.is_empty() {
                                nv.push(("descr", alt.as_str()));
                            }
                            w.empty("wpg:cNvPr", &nv);
                            w.empty("wpg:cNvFrPr", &[]);
                            w.open("wpg:xfrm", &[]);
                            w.empty("a:off", &[("x", &emu(at.0)), ("y", &emu(at.1))]);
                            w.empty("a:ext", &[("cx", &emu(fw.max(0.0))), ("cy", &emu(fh.max(0.0)))]);
                            w.close("wpg:xfrm");
                            w.raw(&inner);
                            w.close("wpg:graphicFrame");
                        }
                        _ => {}
                    }
                }
                w.close("wpg:wgp");
                w.close("a:graphicData");
                w.close("a:graphic");
                rel_size(w, float);
                w.close(if float.wrap == Wrap::Inline { "wp:inline" } else { "wp:anchor" });
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Opaque { format, xml, text } => {
                if let Some(mark) = crate::doc_field::written(o) {
                    w.raw(&mark);
                    return;
                }
                let kept = if format == "docx" { crate::xml::parse(xml.as_bytes()).ok() } else { None };
                // An end of a range some people may edit: once, while it has its other end.
                if let (Some((start, _)), Some(e)) = (o.permission_range(), &kept) {
                    let id = e.attr("w:id").unwrap_or_default().to_string();
                    if self.permissions.contains(&id) && self.permissions_written.insert((start, id)) {
                        w.raw(&e.to_xml());
                    }
                    return;
                }
                // Kept with the parts and addresses it relates to.
                let related = kept.as_ref().is_some_and(|e| e.child(marks::RELATIONSHIPS).is_some());
                let kept = if related {
                    let Some(e) = kept.and_then(|e| self.related(e, rels)) else { return };
                    Some(e)
                } else {
                    kept
                };
                if let Some(run) = kept.as_ref().filter(|e| e.name == "w:r") {
                    // A kept run (a VML drawing): with the formatting and revision of its place.
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    for kid in run.els().filter(|e| e.name != "w:rPr") {
                        w.raw(&kid.to_xml());
                    }
                    w.close("w:r");
                    self.rev_close(w, props);
                } else if let Some(e) = kept.as_ref().filter(|_| related) {
                    w.raw(&e.to_xml());
                } else if kept.is_some() {
                    w.raw(xml);
                } else if !text.is_empty() {
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    w.words("w:t", text);
                    w.close("w:r");
                    self.rev_close(w, props);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn field(&mut self, w: &mut W, instr: &str, code_runs: &[Run], code_fields: &[CodeField], result: &str, locked: bool, props: &CharProps) {
        if self.toc_hold_end && is_toc(instr) {
            // A TOC heading's field opens in the first entry and closes after the last (see `toc_span`).
            self.toc_hold_end = false;
            self.toc_field = Some((instr.to_string(), locked, props.clone()));
            return;
        }
        let del = self.is_del(props);
        let run = |w: &mut W, f: &dyn Fn(&mut W)| {
            w.open("w:r", &[]);
            rpr(w, props);
            f(w);
            w.close("w:r");
        };
        self.rev_open(w, props);
        self.field_start(w, instr, code_runs, code_fields, locked, props);
        if !result.is_empty() {
            run(w, &|w| {
                let mut buf = String::new();
                let flush = |w: &mut W, buf: &mut String| {
                    if !buf.is_empty() {
                        w.words(if del { "w:delText" } else { "w:t" }, buf);
                        buf.clear();
                    }
                };
                for c in result.chars() {
                    match c {
                        '\t' => {
                            flush(w, &mut buf);
                            w.empty("w:tab", &[]);
                        }
                        '\n' | '\r' => {
                            flush(w, &mut buf);
                            w.empty("w:br", &[]);
                        }
                        kition_doc_doc::para::PAGE_BREAK | kition_doc_doc::para::COLUMN_BREAK => {
                            flush(w, &mut buf);
                            w.empty("w:br", &[("w:type", if c == kition_doc_doc::para::PAGE_BREAK { "page" } else { "column" })]);
                        }
                        c if (c as u32) < 0x20 || c == kition_doc_doc::para::OBJ => {}
                        c => buf.push(c),
                    }
                }
                flush(w, &mut buf);
            });
        }
        run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
        self.rev_close(w, props);
    }

    /// A field's begin, instruction and separate runs; the code is written in its own runs'
    /// formatting when it has any (see [`InlineObject::Field`]).
    fn field_start(&self, w: &mut W, instr: &str, code_runs: &[Run], code_fields: &[CodeField], locked: bool, props: &CharProps) {
        let del = self.is_del(props);
        let run = |w: &mut W, f: &dyn Fn(&mut W)| {
            w.open("w:r", &[]);
            rpr(w, props);
            f(w);
            w.close("w:r");
        };
        let tag = if del { "w:delInstrText" } else { "w:instrText" };
        let begin = |w: &mut W, holds: &str| {
            let attrs: &[(&str, &str)] = if locked { &[("w:fldCharType", "begin"), ("w:fldLock", "1")] } else { &[("w:fldCharType", "begin")] };
            run(w, &|w| {
                if holds.is_empty() {
                    w.empty("w:fldChar", attrs);
                } else {
                    w.open("w:fldChar", attrs);
                    w.raw(holds);
                    w.close("w:fldChar");
                }
            });
        };
        match marks::field_mark(&props.sdt, instr) {
            // The code as the file had it, with the fields nested in it and their data.
            Some(FieldMark::Code(els)) => {
                let mut look: Option<String> = None;
                for (i, e) in els.iter().enumerate() {
                    // The formatting of the next.
                    if e.name == "w:rPr" {
                        look = Some(e.to_xml());
                        continue;
                    }
                    let look = look.take();
                    let run = |w: &mut W, f: &dyn Fn(&mut W)| {
                        let Some(look) = &look else { return run(w, f) };
                        w.open("w:r", &[]);
                        w.raw(look);
                        f(w);
                        w.close("w:r");
                    };
                    match e.name.as_str() {
                        "w:instrText" => run(w, &|w| w.leaf(tag, &[("xml:space", "preserve")], &e.text())),
                        "w:t" => run(w, &|w| w.words(if del { "w:delText" } else { "w:t" }, &e.text())),
                        _ if i == 0 => begin(w, &e.els().map(crate::xml::El::to_xml).collect::<String>()),
                        _ => run(w, &|w| w.raw(&e.to_xml())),
                    }
                }
                run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "separate")]));
                return;
            }
            Some(FieldMark::Start(holds)) => begin(w, &holds),
            None => begin(w, ""),
        }
        if nested_code_fits(instr, code_fields) {
            // Fields nested in the code are written back as fields, each with its cached result.
            let code = |w: &mut W, text: &str| {
                if !text.is_empty() {
                    run(w, &|w| w.leaf(tag, &[("xml:space", "preserve")], text));
                }
            };
            let mut at = 0usize;
            code(w, " ");
            for f in code_fields {
                code(w, instr.get(at..f.start).unwrap_or(""));
                run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "begin")]));
                code(w, &format!(" {} ", f.instr.trim()));
                run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "separate")]));
                let cached = instr.get(f.start..f.start + f.len).unwrap_or("");
                if !cached.is_empty() {
                    run(w, &|w| w.words(if del { "w:delText" } else { "w:t" }, cached));
                }
                run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
                at = f.start + f.len;
            }
            code(w, &format!("{} ", instr.get(at..).unwrap_or("")));
            run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "separate")]));
            return;
        }
        match kition_doc_doc::field_code_runs(instr, code_runs) {
            Some(runs) => {
                let (mut at, last) = (0usize, runs.len().saturating_sub(1));
                for (i, r) in runs.iter().enumerate() {
                    let piece = instr.get(at..at + r.len).unwrap_or("");
                    at += r.len;
                    let text = format!("{}{piece}{}", if i == 0 { " " } else { "" }, if i == last { " " } else { "" });
                    w.open("w:r", &[]);
                    rpr(w, &r.props);
                    w.leaf(tag, &[("xml:space", "preserve")], &text);
                    w.close("w:r");
                }
            }
            None => {
                let instr_text = format!(" {} ", instr.trim());
                run(w, &|w| w.leaf(tag, &[("xml:space", "preserve")], &instr_text));
            }
        }
        run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "separate")]));
    }

    /// A picture's `pic:pic` (the image in `media/{file}`), at `off` in its group (or 0, 0). `id` is
    /// its number in a group; a picture on its own has it on its drawing, and 0 here. A
    /// picture whose image the document lacks has no `file`: its `a:blip` names no part (a
    /// relationship to a part the package does not hold is a damaged file) and its name is the
    /// image's, so the frame reads back as it was. `kept`: the markup kept with it, with the address
    /// it is linked to.
    fn pic(&mut self, w: &mut W, o: &InlineObject, id: &str, file: Option<&str>, off: (f32, f32), kept: &[Wrapper], rels: &mut PartRels) {
        let InlineObject::Image { media, w: iw, h: ih, alt, crop, float, adjust, geometry, stroke, effects, .. } = o else { return };
        let rid = file.map(|file| {
            self.used_media.insert(media.clone());
            rels.add(rt::IMAGE, &format!("media/{file}"), false)
        });
        let link = marks::picture_link(kept, media).map(|address| rels.add(rt::IMAGE, &address, true));
        let embed: Vec<(&str, &str)> =
            rid.iter().map(|rid| ("r:embed", rid.as_str())).chain(link.iter().map(|rid| ("r:link", rid.as_str()))).collect();
        w.open("pic:pic", &[]);
        w.open("pic:nvPicPr", &[]);
        w.empty("pic:cNvPr", &[("id", id), ("name", file.unwrap_or(media)), ("descr", alt)]);
        w.open("pic:cNvPicPr", &[]);
        w.empty("a:picLocks", &[("noChangeAspect", "1"), ("noChangeArrowheads", "1")]);
        w.close("pic:cNvPicPr");
        w.close("pic:nvPicPr");
        w.open("pic:blipFill", &[]);
        if !kition_doc_doc::drawing::changes_colours(adjust) && adjust.opacity >= 1.0 {
            w.empty("a:blip", &embed);
        } else {
            // Its corrections, in thousandths of a percent.
            let k = |v: f64| n(kition_doc_doc::drawing::quant::fraction_units(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }));
            w.open("a:blip", &embed);
            if adjust.opacity < 1.0 {
                w.empty("a:alphaModFix", &[("amt", &k(adjust.opacity.max(0.0)))]);
            }
            if let Some(t) = adjust.bi_level {
                w.empty("a:biLevel", &[("thresh", &k(t.max(0.0)))]);
            }
            if adjust.grayscale {
                w.empty("a:grayscl", &[]);
            }
            if adjust.brightness != 0.0 || adjust.contrast != 0.0 {
                let mut attrs: Vec<(&str, String)> = Vec::new();
                if adjust.brightness != 0.0 {
                    attrs.push(("bright", k(adjust.brightness)));
                }
                if adjust.contrast != 0.0 {
                    attrs.push(("contrast", k(adjust.contrast)));
                }
                w.empty_owned("a:lum", &attrs);
            }
            w.close("a:blip");
        }
        if crop.iter().any(|c| *c != 0.0) {
            let c = |v: f64| n(kition_doc_doc::drawing::quant::fraction_units(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }));
            w.empty("a:srcRect", &[("l", &c(crop[0])), ("t", &c(crop[1])), ("r", &c(crop[2])), ("b", &c(crop[3]))]);
        }
        w.open("a:stretch", &[]);
        w.empty("a:fillRect", &[]);
        w.close("a:stretch");
        w.close("pic:blipFill");
        w.open("pic:spPr", &[("bwMode", "auto")]);
        xfrm(w, off, *iw, *ih, float.spin());
        // The outline it is cut to, with its adjust values.
        let preset = match geometry {
            Geom::Preset { .. } => geometry.clone(),
            Geom::Custom { .. } => kition_doc_doc::drawing::rect(),
        };
        super::dml::geometry(w, &preset, 0.0, 0.0);
        // Its line and effects.
        if matches!(stroke.fill, Some(Fill::Solid(_) | Fill::Gradient(_) | Fill::Pattern(_))) {
            super::dml::line(w, stroke, true);
        }
        super::dml::effects(w, effects);
        w.close("pic:spPr");
        w.close("pic:pic");
    }

    /// A text box read from a VML drawing, written back as that drawing (`w:pict`) at the box's
    /// size and place, holding its current text, while the box is still a text box with the outline, text
    /// frame, fill and pen the drawing gives it and no effects VML can't draw. `None`: write it as DrawingML.
    fn vml_textbox(&mut self, o: &InlineObject, rels: &mut PartRels) -> Option<String> {
        let InlineObject::Shape { kind, geometry, text, w: sw, h: sh, fill, stroke, story, effects, float, vml, .. } = o else { return None };
        let src = vml.as_deref()?;
        if *kind != DrawingKind::TextBox || kition_doc_doc::effects::drawn(effects) {
            return None;
        }
        let shell = crate::xml::parse(src.xml.as_bytes()).ok()?;
        let shape = crate::read::story::vml_shape(&shell)?;
        let (w, h, _) = crate::read::story::vml_frame(shape);
        // The text of such a drawing stays level when its shape is turned: one that turns with it is not written so.
        let spin = float.spin();
        let level = spin.deg != 0.0 || spin.flip_v;
        let frame = TextFrame { upright: level, ..crate::read::vml::text_frame(shape).unwrap_or_default() };
        let framed = frame == text.unwrap_or_default();
        if crate::read::story::vml_look(shape) != (fill.clone(), stroke.clone()) || !framed || crate::read::vml::geometry(shape, w, h) != *geometry {
            return None;
        }
        const HOLE: &str = "<w:txbxContent/>";
        if shell.to_xml().matches(HOLE).count() != 1 {
            return None;
        }
        let id = (*story)?;
        let blocks = self.doc.parts.get(&id).filter(|p| p.kind == kition_doc_doc::PartKind::TextBox)?.blocks.clone();
        let pict = self.embedded_xml(src, rels, Some((*sw, *sh, float)), None, None)?;
        let mut text = W::default();
        // Within the bounds layout shows boxes inside boxes with (past them, an empty box).
        if self.boxes.enter(id) {
            self.blocks(&mut text, &blocks, rels, false, 0);
            self.boxes.leave();
        } else {
            text.empty("w:p", &[]);
        }
        Some(pict.replacen(HOLE, &format!("<w:txbxContent>{}</w:txbxContent>", text.s), 1))
    }

    /// VML art text read from a file (a watermark), written back as that drawing (`w:pict`) at the
    /// box's size and place, its text path's string the story's text, while it is still the
    /// plain stretched text it was read as. `None`: write it as DrawingML.
    fn vml_art_text(&mut self, o: &InlineObject, rels: &mut PartRels) -> Option<String> {
        let InlineObject::Shape { kind, w: sw, h: sh, story, effects, float, vml, warp, .. } = o else { return None };
        let src = vml.as_deref()?;
        if *kind != DrawingKind::TextBox
            || kition_doc_doc::effects::drawn(effects)
            || warp.as_ref().is_none_or(|g| g.preset_name() != Some("textPlain"))
        {
            return None;
        }
        let shell = crate::xml::parse(src.xml.as_bytes()).ok()?;
        let old = crate::read::story::vml_shape(&shell)?.child("v:textpath")?.attr("string")?;
        let id = (*story)?;
        let blocks = &self.doc.parts.get(&id).filter(|p| p.kind == kition_doc_doc::PartKind::TextBox)?.blocks;
        let text: Vec<&str> = blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.as_str()).filter(|t| !t.is_empty()).collect();
        let text: String = text.join(" ").chars().filter(|c| *c != kition_doc_doc::para::OBJ).collect();
        let (old, new) = (format!(r#" string="{}""#, crate::xml::esc(old)), format!(r#" string="{}""#, crate::xml::esc(&text)));
        let pict = self.embedded_xml(src, rels, Some((*sw, *sh, float)), None, None)?;
        // The drawing's one text path with a string (its shape type's has none).
        (pict.matches(&old).count() == 1).then(|| pict.replacen(&old, &new, 1))
    }

    /// A shape's or text box's `wps:wsp`, at `off` in its group (or 0, 0). In a group it carries
    /// its own `wps:cNvPr` with drawing id `id`.
    fn wsp(&mut self, w: &mut W, o: &InlineObject, id: Option<&str>, off: (f32, f32), rels: &mut PartRels) {
        let InlineObject::Shape { kind, w: sw, h: sh, fill, stroke, story, effects, float, ink, geometry, connection, warp, text: body, .. } = o
        else {
            return;
        };
        let ink = ink.first().filter(|_| *kind == DrawingKind::Ink);
        w.open("wps:wsp", &[]);
        if let Some(id) = id {
            let name = shape_name(*kind, ink, id);
            w.empty("wps:cNvPr", &[("id", id), ("name", &name)]);
        }
        if let Some(c) = connection.filter(|c| c.start.is_some() || c.end.is_some()) {
            // A connector names the drawings its ends are glued to.
            w.open("wps:cNvCnPr", &[]);
            for (tag, end) in [("a:stCxn", c.start), ("a:endCxn", c.end)] {
                if let Some((id, site)) = end {
                    w.empty(tag, &[("id", &id.to_string()), ("idx", &site.to_string())]);
                }
            }
            w.close("wps:cNvCnPr");
        } else if *kind == DrawingKind::TextBox {
            w.empty("wps:cNvSpPr", &[("txBox", "1")]);
        } else {
            w.empty("wps:cNvSpPr", &[]);
        }
        w.open("wps:spPr", &[]);
        xfrm(w, off, *sw, *sh, float.spin());
        match ink {
            Some(stroke) => {
                // Ink: its points as a path in its frame, a round pen in its colour at its tool's
                // opacity.
                ink_geom(w, stroke, *sw, *sh);
                w.empty("a:noFill", &[]);
                let width = emu(kition_doc_geom::finite(stroke.width as f32).clamp(0.0, 100.0));
                w.open("a:ln", &[("w", width.as_str()), ("cap", "rnd")]);
                w.open("a:solidFill", &[]);
                let color = kition_doc_doc::drawing::ink_rgb(stroke);
                let alpha = stroke.tool.alpha();
                if alpha < 1.0 {
                    w.open("a:srgbClr", &[("val", &color.hex())]);
                    w.empty("a:alpha", &[("val", &n((alpha.clamp(0.0, 1.0) * 100_000.0).round() as i64))]);
                    w.close("a:srgbClr");
                } else {
                    w.empty("a:srgbClr", &[("val", &color.hex())]);
                }
                w.close("a:solidFill");
                w.empty("a:round", &[]);
                w.close("a:ln");
            }
            None => {
                super::dml::geometry(w, geometry, f64::from(*sw) * 12_700.0, f64::from(*sh) * 12_700.0);
                super::dml::fill(w, fill);
                super::dml::line(w, stroke, true);
            }
        }
        super::dml::effects(w, effects);
        w.close("wps:spPr");
        // Its text, within the same bounds layout shows boxes inside boxes with.
        if let Some(id) = *story
            && let Some(part) = self.doc.parts.get(&id).filter(|p| p.kind == kition_doc_doc::PartKind::TextBox)
            && self.boxes.enter(id)
        {
            w.open("wps:txbx", &[]);
            w.open("w:txbxContent", &[]);
            let blocks = part.blocks.clone();
            // Its tables are counted from here again, as they are read.
            self.blocks(w, &blocks, rels, false, 0);
            w.close("w:txbxContent");
            w.close("wps:txbx");
            self.boxes.leave();
        }
        // Its text frame: anchor and margins.
        let frame: Vec<(&str, String)> = body
            .map(|f| {
                let anchor = match f.vertical_align {
                    kition_doc_doc::graphic::VerticalAlign::Top => "t",
                    kition_doc_doc::graphic::VerticalAlign::Center => "ctr",
                    kition_doc_doc::graphic::VerticalAlign::Bottom => "b",
                };
                let mut attrs: Vec<(&str, String)> = ["lIns", "tIns", "rIns", "bIns"]
                    .into_iter()
                    .zip(f.insets)
                    .map(|(n, v)| (n, emu(kition_doc_geom::finite(v).clamp(0.0, 1584.0))))
                    .collect();
                attrs.push(("anchor", anchor.to_string()));
                if !f.wrap {
                    attrs.push(("wrap", "none".to_string()));
                }
                use kition_office_core::stored::TextDirection;
                let vert = match f.direction {
                    Some(TextDirection::Vertical) => Some("vert"),
                    Some(TextDirection::Vertical270) => Some("vert270"),
                    Some(TextDirection::EastAsianVertical) => Some("eaVert"),
                    Some(TextDirection::MongolianVertical) => Some("mongolianVert"),
                    _ => None,
                };
                attrs.extend(vert.map(|v| ("vert", v.to_string())));
                if f.upright {
                    attrs.push(("upright", "1".to_string()));
                }
                attrs
            })
            .unwrap_or_default();
        let frame: Vec<(&str, &str)> = frame.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let fit = body.is_some_and(|f| f.resize);
        let warp = warp.as_ref().and_then(|g| match g {
            Geom::Preset { preset, adjust } if !preset.is_empty() && preset.chars().all(|c| c.is_ascii_alphanumeric()) => Some((preset, adjust)),
            _ => None,
        });
        match warp {
            Some((preset, adjust)) => {
                w.open("wps:bodyPr", &frame);
                w.open("a:prstTxWarp", &[("prst", preset.as_str())]);
                if adjust.is_empty() {
                    w.open("a:avLst", &[]);
                    w.close("a:avLst");
                } else {
                    super::dml::preset_adjust(w, adjust);
                }
                w.close("a:prstTxWarp");
                if fit {
                    w.empty("a:spAutoFit", &[]);
                }
                w.close("wps:bodyPr");
            }
            // A box that fits its text says so (`a:spAutoFit`), after any warp.
            None if fit => {
                w.open("wps:bodyPr", &frame);
                w.empty("a:spAutoFit", &[]);
                w.close("wps:bodyPr");
            }
            None => w.empty("wps:bodyPr", &frame),
        }
        w.close("wps:wsp");
    }

    #[allow(clippy::too_many_arguments)]
    fn drawing_open(&mut self, w: &mut W, float: &Float, iw: f32, ih: f32, docpr: &str, name: &str, alt: &str) {
        let (cx, cy) = (emu(iw.max(0.0)), emu(ih.max(0.0)));
        if float.wrap == Wrap::Inline {
            w.open("wp:inline", &[("distT", "0"), ("distB", "0"), ("distL", "0"), ("distR", "0")]);
        } else {
            let d = emu(float.dist.clamp(0.0, 1584.0));
            let (dt, db) = (emu(float.dist_top.clamp(0.0, 1584.0)), emu(float.dist_bottom.clamp(0.0, 1584.0)));
            self.z += 1;
            // The object's own place in the stack when it has one; else the next in document order.
            let z = float.z.map_or(i64::from(self.z), |z| z.clamp(0, i64::from(u32::MAX)));
            let behind = if float.wrap == Wrap::BehindText { "1" } else { "0" };
            w.open(
                "wp:anchor",
                &[
                    ("distT", &dt),
                    ("distB", &db),
                    ("distL", &d),
                    ("distR", &d),
                    ("simplePos", "0"),
                    ("relativeHeight", &z.to_string()),
                    ("behindDoc", behind),
                    ("locked", "0"),
                    ("layoutInCell", "1"),
                    ("allowOverlap", if float.keep_apart { "0" } else { "1" }),
                ],
            );
            w.empty("wp:simplePos", &[("x", "0"), ("y", "0")]);
            let rel = |a: Anchor, horiz: bool| match (a, horiz) {
                (Anchor::Margin, _) => "margin",
                (Anchor::Page, _) => "page",
                (Anchor::InsideMargin, _) => "insideMargin",
                (Anchor::OutsideMargin, _) => "outsideMargin",
                (Anchor::LeftMargin, true) => "leftMargin",
                (Anchor::RightMargin, true) => "rightMargin",
                (Anchor::Character, true) => "character",
                (Anchor::TopMargin, false) => "topMargin",
                (Anchor::BottomMargin, false) => "bottomMargin",
                (Anchor::Line, false) => "line",
                (_, true) => "column",
                (_, false) => "paragraph",
            };
            for (tag, horiz, a, rf, off) in
                [("wp:positionH", true, float.h_align, float.h_rel, float.x), ("wp:positionV", false, float.v_align, float.v_rel, float.y)]
            {
                w.open(tag, &[("relativeFrom", rel(rf, horiz))]);
                match a {
                    Some(a) => w.leaf("wp:align", &[], a.ooxml(horiz)),
                    None => w.leaf("wp:posOffset", &[], &emu(off)),
                }
                w.close(tag);
            }
        }
        w.empty("wp:extent", &[("cx", &cx), ("cy", &cy)]);
        let [el, et, er, eb] = float.extent_on_file(iw, ih).map(emu);
        w.empty("wp:effectExtent", &[("l", &el), ("t", &et), ("r", &er), ("b", &eb)]);
        match float.wrap {
            Wrap::Inline => {}
            Wrap::Square => w.empty("wp:wrapSquare", &[("wrapText", "bothSides")]),
            Wrap::Tight | Wrap::Through => {
                let tag = if float.wrap == Wrap::Tight { "wp:wrapTight" } else { "wp:wrapThrough" };
                w.open(tag, &[("wrapText", "bothSides")]);
                // The polygon as read (the whole frame when unknown), in 21600ths of the frame.
                let polygon = float.wrap_polygon.unwrap_or_else(|| WrapPolygon::rect(0.0, 0.0, 1.0, 1.0));
                let unit = |v: f32| ((v.clamp(-1.0, 2.0) * 21_600.0).round() as i64).to_string();
                w.open("wp:wrapPolygon", &[("edited", "0")]);
                for (k, [x, y]) in polygon.points().iter().enumerate() {
                    w.empty(if k == 0 { "wp:start" } else { "wp:lineTo" }, &[("x", &unit(*x)), ("y", &unit(*y))]);
                }
                w.close("wp:wrapPolygon");
                w.close(tag);
            }
            Wrap::TopAndBottom => w.empty("wp:wrapTopAndBottom", &[]),
            Wrap::BehindText | Wrap::InFrontOfText => w.empty("wp:wrapNone", &[]),
        }
        w.empty("wp:docPr", &[("id", docpr), ("name", name), ("descr", alt)]);
    }

    fn table(&mut self, w: &mut W, t: &Table, rels: &mut PartRels, depth: usize) {
        let rows: Vec<_> = t.rows.iter().enumerate().filter(|(_, r)| !r.cells.is_empty()).collect();
        if rows.is_empty() {
            return;
        }
        w.open("w:tbl", &[]);
        let chg = t.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
        tblpr(w, &t.props, chg.as_ref());
        w.open("w:tblGrid", &[]);
        let cols = t.cols().clamp(1, 63);
        for g in 0..cols {
            let gw = t.grid.get(g).copied().unwrap_or(72.0);
            w.empty("w:gridCol", &[("w:w", &twips(gw.max(0.0)))]);
        }
        w.close("w:tblGrid");
        // The content controls open around the rows (a repeating section and its items).
        let mut open = OpenWrappers::default();
        let bands = Bands::of(t, t.rows.len(), &self.doc.styles);
        for (ri, r) in rows {
            open.follow(w, &r.wrap, &mut self.field_marks);
            match self.take_row_id(r) {
                Some(id) => w.open("w:tr", &[("w14:paraId", &id), ("w14:textId", "77777777")]),
                None => w.open("w:tr", &[]),
            }
            if let Some(ex) = r.props.exceptions.as_deref() {
                super::props::tblpr_ex(w, ex);
            }
            let chg = r.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
            let tracked = self.tracked(&r.wrap, &[WrapperKind::Inserted, WrapperKind::Deleted]);
            let mut named = W::default();
            bands.name_row(&mut named, t, ri);
            trpr(w, &r.props, &named.s, &tracked, chg.as_ref());
            for (ci, c) in r.cells.iter().enumerate() {
                w.open("w:tc", &[]);
                let chg = c.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
                let tracked = c.blocks.first().map(|b| self.tracked(block_wrap(b), &[WrapperKind::Cell])).unwrap_or_default();
                let mut named = W::default();
                bands.name_cell(&mut named, t, ri, ci);
                tcpr(w, &c.props, &named.s, &tracked, chg.as_ref());
                self.blocks(w, &c.blocks, rels, false, depth + 1);
                w.close("w:tc");
            }
            w.close("w:tr");
        }
        open.follow(w, &[], &mut self.field_marks);
        w.close("w:tbl");
    }

    /// A section's `w:sectPr`; `kept`: what the file says of it that the model does not hold.
    pub fn sectpr(&mut self, w: &mut W, s: &SectionProps, kept: Option<&crate::xml::El>, rels: &mut PartRels) {
        w.open("w:sectPr", &[]);
        for (set, footer) in [(&s.headers, false), (&s.footers, true)] {
            for (kind, id) in [("default", set.default), ("first", set.first), ("even", set.even)] {
                let Some(id) = id else { continue };
                if let Some(rid) = self.hf_rel(id, footer, rels) {
                    w.empty(if footer { "w:footerReference" } else { "w:headerReference" }, &[("w:type", kind), ("r:id", &rid)]);
                }
            }
        }
        match kept {
            Some(kept) => {
                let mut body = W::default();
                sectpr_body(&mut body, s);
                w.raw(&marks::merge_section(&body.s, kept));
            }
            None => sectpr_body(w, s),
        }
        // The properties before a tracked change come last (§17.13.5.32).
        if let Some(ch) = &s.fmt_change {
            let a = self.change_attrs(ch.rev);
            open_change(w, "w:sectPrChange", &a);
            w.open("w:sectPr", &[]);
            sectpr_body(w, &ch.old);
            w.close("w:sectPr");
            w.close("w:sectPrChange");
        }
        w.close("w:sectPr");
    }
}

/// `w:sectPr` content after the header and footer references.
/// A floating object's width as a share of an area of the page (`wp14:sizeRelH`), when it has
/// one; written last in its `wp:anchor`.
fn rel_size(w: &mut W, float: &Float) {
    let Some(rel) = float.rel_width.filter(|_| float.wrap != Wrap::Inline) else { return };
    let from = match rel.from {
        Anchor::Page => "page",
        Anchor::LeftMargin => "leftMargin",
        Anchor::RightMargin => "rightMargin",
        Anchor::InsideMargin => "insideMargin",
        Anchor::OutsideMargin => "outsideMargin",
        _ => "margin",
    };
    w.open("wp14:sizeRelH", &[("relativeFrom", from)]);
    w.open("wp14:pctWidth", &[]);
    w.text(&((rel.share.clamp(0.0, 10.0) * 100_000.0).round() as i64).to_string());
    w.close("wp14:pctWidth");
    w.close("wp14:sizeRelH");
}

/// Where notes start counting, inside a `w:footnotePr` or `w:endnotePr`.
pub fn note_numbering(w: &mut W, numbering: NoteNumbering) {
    if let Some(start) = numbering.start {
        w.val("w:numStart", &start.to_string());
    }
    if let Some(restart) = numbering.restart {
        let restart = match restart {
            LineNumberRestart::Page => "eachPage",
            LineNumberRestart::Section => "eachSect",
            LineNumberRestart::Continuous => "continuous",
        };
        w.val("w:numRestart", restart);
    }
}

fn sectpr_body(w: &mut W, s: &SectionProps) {
    {
        for (tag, numbering) in [("w:footnotePr", s.footnote_numbering), ("w:endnotePr", s.endnote_numbering)] {
            if !numbering.is_unset() {
                w.open(tag, &[]);
                note_numbering(w, numbering);
                w.close(tag);
            }
        }
        let start = match s.start {
            SectionStart::NextPage => "nextPage",
            SectionStart::Continuous => "continuous",
            SectionStart::EvenPage => "evenPage",
            SectionStart::OddPage => "oddPage",
            SectionStart::NextColumn => "nextColumn",
        };
        w.val("w:type", start);
        let (pw, ph) = (s.page_width.clamp(36.0, crate::units::MAX_LEN_PT), s.page_height.clamp(36.0, crate::units::MAX_LEN_PT));
        if s.landscape {
            w.empty("w:pgSz", &[("w:w", &twips(pw)), ("w:h", &twips(ph)), ("w:orient", "landscape")]);
        } else {
            w.empty("w:pgSz", &[("w:w", &twips(pw)), ("w:h", &twips(ph))]);
        }
        w.empty(
            "w:pgMar",
            &[
                ("w:top", &twips(s.margin_top)),
                ("w:right", &twips(s.margin_right.max(0.0))),
                ("w:bottom", &twips(s.margin_bottom)),
                ("w:left", &twips(s.margin_left.max(0.0))),
                ("w:header", &twips(s.header.max(0.0))),
                ("w:footer", &twips(s.footer.max(0.0))),
                ("w:gutter", &twips(s.gutter.max(0.0))),
            ],
        );
        if let Some(b) = &s.page_borders {
            borders(w, "w:pgBorders", b, None, &[("w:offsetFrom", s.page_borders_relative_to.ooxml())]);
        }
        if let Some(l) = &s.line_numbers {
            let restart = match l.restart {
                LineNumberRestart::Page => "newPage",
                LineNumberRestart::Section => "newSection",
                LineNumberRestart::Continuous => "continuous",
            };
            let mut a = vec![
                ("w:countBy", n(l.count_by.clamp(1, 100) as i64)),
                ("w:start", n(l.start.saturating_sub(1).min(32_767) as i64)),
                ("w:restart", restart.to_string()),
            ];
            if l.distance > 0.0 {
                a.push(("w:distance", twips(l.distance)));
            }
            let refs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:lnNumType", &refs);
        }
        if s.page_number_start.is_some() || s.page_number_format != kition_doc_doc::section::NumFormat::Decimal {
            let mut a = vec![("w:fmt", s.page_number_format.ooxml().to_string())];
            if let Some(st) = s.page_number_start {
                a.push(("w:start", st.to_string()));
            }
            let refs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:pgNumType", &refs);
        }
        let c = &s.columns;
        let count = c.count.clamp(1, 45);
        let mut ca = vec![("w:space", twips(c.space.max(0.0))), ("w:num", n(count as i64))];
        if c.separator {
            ca.push(("w:sep", "1".into()));
        }
        let unequal = !c.widths.is_empty() && c.widths.len() == count as usize;
        if unequal {
            ca.push(("w:equalWidth", "0".into()));
            let refs: Vec<(&str, &str)> = ca.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.open("w:cols", &refs);
            for (cw, sp) in &c.widths {
                w.empty("w:col", &[("w:w", &twips(cw.max(0.0))), ("w:space", &twips(sp.max(0.0)))]);
            }
            w.close("w:cols");
        } else {
            let refs: Vec<(&str, &str)> = ca.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:cols", &refs);
        }
        match s.vertical_align {
            kition_doc_doc::props::VAlign::Top => {}
            kition_doc_doc::props::VAlign::Center => w.val("w:vAlign", "center"),
            kition_doc_doc::props::VAlign::Bottom => w.val("w:vAlign", "bottom"),
        }
        if s.title_page {
            w.empty("w:titlePg", &[]);
        }
        if s.text_direction.is_turned() {
            w.val("w:textDirection", s.text_direction.ooxml());
        }
        if s.rtl {
            w.empty("w:bidi", &[]);
        }
        if let Some(grid) = &s.grid {
            let mut attributes = Vec::new();
            if let Some(kind) = &grid.kind {
                attributes.push(("w:type", kind.clone()));
            }
            if let Some(pitch) = grid.line_pitch {
                attributes.push(("w:linePitch", pitch.to_string()));
            }
            if let Some(space) = grid.char_space {
                attributes.push(("w:charSpace", space.to_string()));
            }
            let refs: Vec<(&str, &str)> = attributes.iter().map(|(key, value)| (*key, value.as_str())).collect();
            w.empty("w:docGrid", &refs);
        }
    }
}

/// A shape's `cNvPr`/`docPr` name: ink is "Ink <pen> <id>", which reading looks for.
fn shape_name(kind: DrawingKind, ink: Option<&InkStroke>, id: &str) -> String {
    match ink.filter(|_| kind == DrawingKind::Ink) {
        Some(stroke) => format!("Ink {} {id}", ink_name(stroke.tool)),
        None => format!("Shape {id}"),
    }
}

fn ink_name(tool: kition_doc_doc::drawing::InkTool) -> &'static str {
    match tool {
        kition_doc_doc::drawing::InkTool::Pen => "Pen",
        kition_doc_doc::drawing::InkTool::Pencil => "Pencil",
        kition_doc_doc::drawing::InkTool::Highlighter => "Highlighter",
    }
}

/// An ink stroke's geometry as DrawingML custom geometry (`a:custGeom`): one unfilled path in EMU
/// of the shape's frame (`sw` × `sh` points), from `a:moveTo` along `a:lnTo`; a tap is a
/// zero-length line, so it shows as a dot.
fn ink_geom(w: &mut W, stroke: &InkStroke, sw: f32, sh: f32) {
    w.open("a:custGeom", &[]);
    w.empty("a:avLst", &[]);
    w.empty("a:gdLst", &[]);
    w.empty("a:ahLst", &[]);
    w.empty("a:cxnLst", &[]);
    w.empty("a:rect", &[("l", "0"), ("t", "0"), ("r", "r"), ("b", "b")]);
    w.open("a:pathLst", &[]);
    w.open("a:path", &[("w", &emu(sw.max(0.0))), ("h", &emu(sh.max(0.0))), ("fill", "none")]);
    let pt = |w: &mut W, tag: &str, p: &[f64; 3]| {
        w.open(tag, &[]);
        w.empty("a:pt", &[("x", &emu(p[0] as f32)), ("y", &emu(p[1] as f32))]);
        w.close(tag);
    };
    for (i, p) in stroke.points.iter().take(kition_doc_doc::drawing::MAX_INK_POINTS).enumerate() {
        pt(w, if i == 0 { "a:moveTo" } else { "a:lnTo" }, p);
    }
    if let (1, Some(p)) = (stroke.points.len(), stroke.points.first()) {
        pt(w, "a:lnTo", p);
    }
    w.close("a:path");
    w.close("a:pathLst");
    w.close("a:custGeom");
}

fn xfrm(w: &mut W, (x, y): (f32, f32), cw: f32, ch: f32, spin: kition_doc_geom::Spin) {
    w.open("a:xfrm", &spin_attrs(spin).iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
    w.empty("a:off", &[("x", &emu(x)), ("y", &emu(y))]);
    w.empty("a:ext", &[("cx", &emu(cw.max(0.0))), ("cy", &emu(ch.max(0.0)))]);
    w.close("a:xfrm");
}

/// The `a:xfrm` attributes of a rotation and flips (ECMA-376 §20.1.7.6: `rot` in 60000ths of a
/// degree, clockwise), none for an unturned object.
pub(super) fn spin_attrs(spin: kition_doc_geom::Spin) -> Vec<(&'static str, String)> {
    let mut a = Vec::new();
    let rot = (kition_doc_geom::normalize_degrees(spin.deg) as f64 * 60_000.0).round() as i64 % 21_600_000;
    if rot != 0 {
        a.push(("rot", rot.to_string()));
    }
    if spin.flip_h {
        a.push(("flipH", "1".to_string()));
    }
    if spin.flip_v {
        a.push(("flipV", "1".to_string()));
    }
    a
}

/// One `w:r` with `props`, holding what `f` writes (a field character or code).
fn field_run(w: &mut W, props: &CharProps, f: &dyn Fn(&mut W)) {
    w.open("w:r", &[]);
    rpr(w, props);
    f(w);
    w.close("w:r");
}

/// Word's Table of Contents content control, which gives the TOC its frame and Update Table.
/// The wrappers kept around block `b` (see [`kition_doc_doc::Wrapper`]).
fn block_wrap(b: &Block) -> &[Wrapper] {
    match b {
        Block::Para(p) => &p.wrap,
        Block::Table(t) => &t.wrap,
    }
}

/// A kept wrapper open at a point of the markup, with what closes it. A template field
/// ([`crate::doc_field`]) is closed by its end mark, which goes in a paragraph.
struct OpenWrapper {
    id: u32,
    close: String,
    field: bool,
}

/// The kept wrappers open at a point of the markup, outermost first.
#[derive(Default)]
struct OpenWrappers(Vec<OpenWrapper>);

impl OpenWrappers {
    /// The wrappers of `want` that are elements around the content.
    fn elements(want: &[Wrapper]) -> impl Iterator<Item = &Wrapper> {
        want.iter().filter(|w| w.kind() == WrapperKind::Element)
    }

    /// Whether exactly the elements of `want` are open.
    fn same(&self, want: &[Wrapper]) -> bool {
        self.0.iter().map(|o| o.id).eq(Self::elements(want).map(|w| w.id))
    }

    /// Closes the open wrappers `want` does not continue and opens the rest of `want`, around runs
    /// or rows.
    fn follow(&mut self, w: &mut W, want: &[Wrapper], marks: &mut crate::doc_field::Marks) {
        self.go(w, want, marks, None);
    }

    /// The same around blocks: a template field's marks wait for the next paragraph, whose content
    /// they start (`Writer::field_starts`).
    fn follow_blocks(&mut self, w: &mut W, want: &[Wrapper], wr: &mut Writer<'_>) {
        self.go(w, want, &mut wr.field_marks, Some(&mut wr.field_starts));
    }

    fn go(&mut self, w: &mut W, want: &[Wrapper], marks: &mut crate::doc_field::Marks, mut waiting: Option<&mut String>) {
        let keep = self.0.iter().zip(Self::elements(want)).take_while(|(o, wr)| o.id == wr.id).count();
        let mut put = |field: bool, markup: &str| match waiting.as_deref_mut().filter(|_| field) {
            Some(waiting) => waiting.push_str(markup),
            None => w.raw(markup),
        };
        while self.0.len() > keep {
            if let Some(o) = self.0.pop() {
                put(o.field, &o.close);
            }
        }
        for wr in Self::elements(want).skip(keep) {
            let field = wr.is_template_field();
            // A wrapper that no longer reads is left out (its content is still written): nothing to
            // close, but its place is held so the ones inside it still match.
            let markup = if field { marks.markup(wr) } else { wrapper_markup(wr).map(|(open, close)| (open, close.to_owned())) };
            let (open, close) = markup.unwrap_or_default();
            put(field, &open);
            self.0.push(OpenWrapper { id: wr.id, close, field });
        }
    }

    /// The end marks of the open template fields that `next`, the wrappers around the next block, does
    /// not go on with, for the end of the paragraph about to be written; they are closed with it.
    fn fields_ending(&mut self, next: &[Wrapper]) -> String {
        let keep = self.0.iter().zip(Self::elements(next)).take_while(|(o, wr)| o.id == wr.id).count();
        self.0.iter_mut().skip(keep).rev().filter(|o| o.field).map(|o| std::mem::take(&mut o.close)).collect()
    }
}

/// A wrapper's opening markup (the element, its properties, and `w:sdtContent` for a content
/// control) and closing markup. A content control's properties the model holds are written into
/// its kept `w:sdtPr` ([`crate::control::merge`]). `None` when its `xml` is not a content control
/// or custom XML element.
fn wrapper_markup(wr: &Wrapper) -> Option<(String, &'static str)> {
    let mut el = crate::xml::parse(wr.xml.as_bytes()).ok()?;
    if el.name == "w:sdt"
        && let Some(c) = &wr.content_control
    {
        use crate::xml::{El, Node};
        match el.kids.iter_mut().find_map(|n| match n {
            Node::El(k) if k.name == "w:sdtPr" => Some(k),
            _ => None,
        }) {
            Some(pr) => *pr = crate::control::merge(pr, c),
            None => {
                let pr = crate::control::merge(&El { name: "w:sdtPr".into(), ..El::default() }, c);
                if !pr.kids.is_empty() {
                    el.kids.insert(0, Node::El(pr));
                }
            }
        }
    }
    let close = match el.name.as_str() {
        "w:sdt" => "</w:sdtContent></w:sdt>",
        "w:customXml" => "</w:customXml>",
        _ => return None,
    };
    let mut open = format!("<{}", el.name);
    for (k, v) in &el.attrs {
        if k.starts_with("?:") || k.starts_with("xmlns") {
            continue;
        }
        open.push_str(&format!(" {k}=\"{}\"", crate::xml::esc(v)));
    }
    open.push('>');
    for k in el.els() {
        open.push_str(&k.to_xml());
    }
    if el.name == "w:sdt" {
        open.push_str("<w:sdtContent>");
    }
    Some((open, close))
}

const TOC_SDT_OPEN: &str =
    r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#;

/// Whether `o` is another file's content brought in where it stands (`w:altChunk`).
fn is_chunk(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Opaque { xml, .. } if xml.starts_with("<w:altChunk"))
}

/// Whether `instr` makes a table of contents; a `TOC` of captions makes a table of figures.
fn is_toc(instr: &str) -> bool {
    instr.trim_start().get(..3).is_some_and(|k| k.eq_ignore_ascii_case("TOC")) && kition_doc_doc::ListField::of(instr).is_none()
}

/// The engine's TOC: a paragraph holding an empty `TOC` field, then its TOC-styled entries.
/// Returns (heading, last entry) so the field can be written spanning the entries.
fn toc_span(bl: &Blocks, styles: &StyleSheet) -> Option<(usize, usize)> {
    let start = bl.iter().position(|b| {
        b.as_para().is_some_and(|p| {
            p.section.is_none()
                && p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, result, .. } if is_toc(instr) && result.is_empty()))
        })
    })?;
    let entries = bl[start + 1..]
        .iter()
        .take_while(|b| b.as_para().is_some_and(|p| p.section.is_none() && p.props.style.as_deref().is_some_and(|st| styles.is_toc_entry(st))))
        .count();
    (entries > 0).then_some((start, start + entries))
}

/// Whether `code_fields` describe fields nested in `instr`: in order, apart, and on character
/// boundaries of the code.
fn nested_code_fits(instr: &str, code_fields: &[CodeField]) -> bool {
    if code_fields.is_empty() {
        return false;
    }
    let mut at = 0usize;
    code_fields.iter().all(|f| {
        let Some(end) = f.start.checked_add(f.len) else { return false };
        let fits = f.start >= at && end <= instr.len() && instr.is_char_boundary(f.start) && instr.is_char_boundary(end);
        at = end;
        fits
    })
}
