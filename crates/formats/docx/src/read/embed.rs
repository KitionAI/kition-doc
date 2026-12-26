//! Objects kept for writing back: charts, smart graphics and OLE objects.
//!
//! Kition Doc draws charts and diagrams and shows an OLE object's picture, but doesn't edit them.
//! So that saving doesn't lose them, the reader keeps each one's own markup (an `a:graphic` or a
//! `w:object`) as a [`kition_doc_doc::graphic::Embedded`] on the object, and every part that markup
//! reaches through relationships (chart, embedded workbook, colours and style; diagram data, layout,
//! quick style, colours and drawing; OLE embedding and its picture…) as opaque bytes in
//! `Document::passthrough`, with their content types and relationships in an
//! [`EmbeddedManifest`](crate::package::EmbeddedManifest).

use std::sync::Arc;

use kition_doc_doc::InlineObject;
use kition_doc_doc::graphic::{Embedded, EmbeddedRef};

use super::{KEPT_UNREAD, Reader};
use crate::marks;
use crate::package::{
    ContentTypes, KEPT_PARTS, MAX_EMBEDDED_PARTS, MAX_EMBEDDED_RELS, MAX_EMBEDDED_XML, OWN_MEDIA, Rel, Rels, WRITTEN_RELS, manifest_field_ok, rel_is,
    rt,
};
use crate::xml::{El, MAX_DEPTH, NAMESPACES, esc};

/// Most relationship ids one object's markup may use.
const MAX_IDS: usize = 64;

impl Reader<'_> {
    /// Keep `el` (an object's `a:graphic` or `w:object`, read with `rels`) and the parts it refers
    /// to, so the object can be written back. `extra` names relationships the object's parts use
    /// by id although its markup doesn't (a smart graphic's drawing, named in the diagram's data part).
    /// `None` when it can't be written back faithfully: a relationship it uses is missing, a part
    /// is missing, or it's too big.
    pub(super) fn keep_embedded(&mut self, el: &El, rels: &Rels, extra: &[String]) -> Option<Arc<Embedded>> {
        self.keep_embedded_showing(el, rels, extra, None)
    }

    /// [`Self::keep_embedded`], where relationship `own` (if any) is the object's own picture:
    /// it is not carried as a part but named [`OWN_MEDIA`], written as the picture's media file.
    pub(super) fn keep_embedded_showing(&mut self, el: &El, rels: &Rels, extra: &[String], own: Option<&str>) -> Option<Arc<Embedded>> {
        let mut ids = Vec::new();
        rel_ids(el, &mut ids, 0)?;
        let mut refs = Vec::new();
        for id in &ids {
            let rel = rels.by_id(id)?;
            if own == Some(id.as_str()) && !rel.external {
                refs.push(EmbeddedRef { id: id.clone(), kind: rel.kind.clone(), target: OWN_MEDIA.into(), external: false });
                continue;
            }
            if !rel.external && !self.keep_part_tree(&rel.target) {
                return None;
            }
            refs.push(EmbeddedRef { id: id.clone(), kind: rel.kind.clone(), target: rel.target.clone(), external: rel.external });
        }
        for id in extra.iter().filter(|id| !ids.contains(id)) {
            if let Some(rel) = rels.by_id(id).filter(|r| !r.external)
                && self.keep_part_tree(&rel.target)
            {
                refs.push(EmbeddedRef { id: id.clone(), kind: rel.kind.clone(), target: rel.target.clone(), external: false });
            }
        }
        let xml = standalone_xml(el)?;
        Some(Arc::new(Embedded { xml, refs }))
    }

    /// Keeps every part the package or the main document relates to that the writer does not
    /// write (see [`KEPT_PARTS`]), with the parts it reaches, as the file had them. A part
    /// already kept (for an embedded object, a macro project) or the writer's own is left to
    /// that record; `skip` names parts read as something else (Kition Doc's own document id).
    pub(super) fn keep_unknown_parts(&mut self, root: &Rels, main: &Rels, skip: &[String]) {
        let mut lines = String::new();
        let main_name = self.main.clone();
        for (source, rels) in [("/", root), ("word/document.xml", main)] {
            for r in rels.list.iter().filter(|r| !r.external) {
                // The font table is the writer's, unless it holds fonts.
                let fonts = rel_is(&r.kind, rt::FONT_TABLE) && self.embeds_fonts(&r.target);
                // What could not be read and the writer has none of is written back as it was.
                let unread = self.unread.iter().any(|(kind, part, _)| *part == r.target && KEPT_UNREAD.contains(kind));
                if (WRITTEN_RELS.iter().any(|t| rel_is(&r.kind, t)) && !fonts && !unread)
                    || !manifest_field_ok(&r.kind)
                    || skip.iter().any(|s| s.eq_ignore_ascii_case(&r.target))
                    || r.target.eq_ignore_ascii_case(&main_name)
                    || self.embedded.parts.contains_key(&r.target)
                    || self.doc.passthrough.contains_key(&r.target)
                {
                    continue;
                }
                if !self.keep_part_tree(&r.target) {
                    continue;
                }
                lines.push_str(&format!("{source}\t{}\t{}\n", r.kind, r.target));
            }
        }
        if !lines.is_empty() {
            self.doc.passthrough.insert(KEPT_PARTS.into(), Arc::new(lines.into_bytes()));
        }
    }

    /// Whether the font table `table` holds fonts, all of them in the package.
    fn embeds_fonts(&self, table: &str) -> bool {
        let Some(root) = self.pkg.get(table).filter(|b| crate::font_table::embeds_fonts(b)).and_then(|b| crate::xml::parse(b).ok()) else {
            return false;
        };
        let rels = self.pkg.rels(table);
        let mut ids = Vec::new();
        root.els().flat_map(El::els).for_each(|font| ids.extend(font.attrs.iter().filter(|(k, _)| k == "r:id").map(|(_, id)| id)));
        !ids.is_empty() && ids.iter().all(|id| rels.by_id(id).is_some_and(|r| !r.external && self.pkg.get(&r.target).is_some()))
    }

    /// Keep part `root` and every part it reaches through its relationships. False when `root`
    /// itself can't be kept.
    fn keep_part_tree(&mut self, root: &str) -> bool {
        if self.embedded.parts.contains_key(root) {
            return true;
        }
        if !self.keep_part(root) {
            return false;
        }
        let mut todo = vec![root.to_string()];
        while let Some(part) = todo.pop() {
            let mut kept: Vec<Rel> = Vec::new();
            for r in self.pkg.rels(&part).list {
                if kept.len() >= MAX_EMBEDDED_RELS {
                    log::warn!("docx: part {part} has more than {MAX_EMBEDDED_RELS} relationships; the rest are dropped");
                    break;
                }
                if ![&r.id, &r.kind, &r.target].iter().all(|f| manifest_field_ok(f)) || kept.iter().any(|k| k.id == r.id) {
                    continue;
                }
                if !r.external && !self.embedded.parts.contains_key(&r.target) {
                    if !self.keep_part(&r.target) {
                        continue;
                    }
                    todo.push(r.target.clone());
                }
                kept.push(r);
            }
            if let Some(p) = self.embedded.parts.get_mut(&part) {
                p.rels = kept;
            }
        }
        true
    }

    /// Keep one part's bytes and content type (not its relationships).
    fn keep_part(&mut self, part: &str) -> bool {
        let lower = part.to_ascii_lowercase();
        if !manifest_field_ok(part) || lower.ends_with(".rels") || lower == "[content_types].xml" || part.eq_ignore_ascii_case(&self.main) {
            log::warn!("docx: not carrying part {part:?} for an embedded object");
            return false;
        }
        if self.embedded.parts.len() >= MAX_EMBEDDED_PARTS {
            log::warn!("docx: more than {MAX_EMBEDDED_PARTS} parts for embedded objects; the rest are dropped");
            return false;
        }
        let Some(bytes) = self.pkg.get(part) else {
            log::warn!("docx: part {part} of an embedded object is missing");
            return false;
        };
        let pkg = self.pkg;
        let ct = self.content_types.get_or_insert_with(|| ContentTypes::read(pkg)).of(part).unwrap_or("application/octet-stream");
        let content_type = if manifest_field_ok(ct) { ct.to_string() } else { "application/octet-stream".to_string() };
        self.doc.passthrough.entry(part.to_string()).or_insert_with(|| Arc::new(bytes.to_vec()));
        self.embedded.parts.insert(part.to_string(), crate::package::EmbeddedPart { content_type, rels: Vec::new() });
        true
    }
}

impl Reader<'_> {
    /// `el` (a drawing Kition Doc does not model) kept whole in a run, written back as it was: with
    /// the parts and addresses it relates to, if any.
    pub(super) fn keep_run(&mut self, el: &El, rels: &Rels) -> Option<InlineObject> {
        el.els().next()?;
        let mut ids = Vec::new();
        rel_ids(el, &mut ids, 0)?;
        if ids.is_empty() && el.name == "w:pict" {
            return kept_run(el);
        }
        self.keep(marks::element("w:r", &[], vec![el.clone()]), rels)
    }

    /// `el` (an element beside runs or paragraphs) kept whole, written back where it stands.
    pub(super) fn keep_element(&mut self, el: &El, rels: &Rels) -> Option<InlineObject> {
        self.keep(el.clone(), rels)
    }

    /// `el` as an object: its relationships travel in it ([`marks::RELATIONSHIPS`]), the parts
    /// they lead to are kept beside it.
    fn keep(&mut self, mut el: El, rels: &Rels) -> Option<InlineObject> {
        if !known(&el, 0) {
            log::warn!("docx: a {} holding elements of an unknown kind is left out", el.name);
            return None;
        }
        // An empty id names no relationship. One the file does not have leaves the element out:
        // it could not be written back whole.
        drop_rel(&mut el, "", 0);
        let mut ids = Vec::new();
        rel_ids(&el, &mut ids, 0)?;
        let mut list = Vec::new();
        for id in &ids {
            let rel = rels.by_id(id)?;
            if !rel.external && !self.keep_part_tree(&rel.target) {
                return None;
            }
            let mut attrs = vec![("Id", id.as_str()), ("Type", rel.kind.as_str()), ("Target", rel.target.as_str())];
            if rel.external {
                attrs.push(("TargetMode", "External"));
            }
            list.push(marks::element("rel:Relationship", &attrs, Vec::new()));
        }
        if !list.is_empty() {
            el.kids.insert(0, crate::xml::Node::El(marks::element(marks::RELATIONSHIPS, &[], list)));
        }
        Some(InlineObject::Opaque { format: "docx".into(), xml: marks::markup(&el)?, text: String::new() })
    }
}

/// Whether every element in `e` is in a namespace we can name (one that is not would be dropped).
fn known(e: &El, depth: usize) -> bool {
    depth <= MAX_DEPTH && !e.name.starts_with("?:") && e.els().all(|c| known(c, depth + 1))
}

/// Takes the attributes naming relationship `id` out of `e`.
fn drop_rel(e: &mut El, id: &str, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    e.attrs.retain(|(k, v)| !((k.starts_with("r:") || k == "o:relid") && v == id));
    for k in &mut e.kids {
        if let crate::xml::Node::El(c) = k {
            drop_rel(c, id, depth + 1);
        }
    }
}

/// A drawing kept whole as a run (`w:r` holding `el`) that Kition Doc writes back as it was,
/// when it uses no relationships (they would not travel with it).
fn kept_run(el: &El) -> Option<InlineObject> {
    let mut ids = Vec::new();
    rel_ids(el, &mut ids, 0)?;
    if !ids.is_empty() {
        return None;
    }
    let run = El { name: "w:r".into(), attrs: Vec::new(), kids: vec![crate::xml::Node::El(el.clone())] };
    let xml = standalone_xml(&run)?;
    Some(InlineObject::Opaque { format: "docx".into(), xml, text: String::new() })
}

/// The relationship ids `e` uses (attributes in the relationships namespace, and VML's
/// `o:relid`), in document order. `None` past [`MAX_IDS`].
fn rel_ids(e: &El, out: &mut Vec<String>, depth: usize) -> Option<()> {
    if depth > MAX_DEPTH {
        return Some(());
    }
    for (k, v) in &e.attrs {
        if (k.starts_with("r:") || k == "o:relid") && !out.contains(v) {
            if out.len() >= MAX_IDS {
                return None;
            }
            out.push(v.clone());
        }
    }
    for c in e.els() {
        rel_ids(c, out, depth + 1)?;
    }
    Some(())
}

/// `e` as a standalone element: its XML with the namespace declarations its canonical prefixes
/// need. `None` when too long, or in a namespace we can't name.
pub(crate) fn standalone_xml(e: &El) -> Option<String> {
    let xml = e.to_xml();
    let rest = xml.get(1 + e.name.len()..).filter(|_| !xml.is_empty())?;
    let mut s = format!("<{}", e.name);
    for (p, u) in NAMESPACES {
        s.push_str(&format!(" xmlns:{p}=\"{}\"", esc(u)));
    }
    s.push_str(rest);
    (s.len() <= MAX_EMBEDDED_XML).then_some(s)
}
