//! Paste Special: paste the clipboard in a chosen format (formatted, RTF, HTML, unformatted).
//!
//! The clipboard can hold several representations of the same content. Kition Doc's own copy keeps
//! a rich fragment; the system clipboard gives text, and callers (agents, the CLI, a front end
//! with a richer clipboard) may pass `html` or `rtf` too. Text that is itself RTF or HTML source
//! can also be pasted as that format.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use kition_doc_doc::edit::{ClipboardSource, Fragment};
use kition_doc_doc::{Block, DocError, Document, ParaProps, Paragraph, PartKind, Pos};
use serde_json::{Value, json};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Largest clipboard payload Paste Special accepts, in bytes.
pub const MAX_PASTE_BYTES: usize = 16 << 20;
/// Nesting depth we follow when adjusting pasted tables.
const MAX_DEPTH: usize = 64;

/// The formats, in the order the dialog lists them: (id, label).
pub const FORMATS: [(&str, &str); 4] =
    [("formatted", "Formatted Text"), ("rtf", "Rich Text Format (RTF)"), ("html", "HTML Format"), ("text", "Unformatted Text")];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.pasteSpecial", "Paste Special", "Home › Clipboard › Paste", paste_special)
            .key("Mod+Alt+V")
            .params(r#"{"as"?: "formatted"|"rtf"|"html"|"text", "text"?: string, "html"?: string, "rtf"?: string}"#),
    ]
}

/// Clipboard text from the params (system clipboard), else Kition Doc's own copy.
fn clip_text(s: &Session, v: &Value) -> Option<String> {
    match p::str(v, "text") {
        Some(t) => Some(t.replace("\r\n", "\n")),
        None => s.clipboard.as_ref().map(|f| f.plain_text()),
    }
}

fn looks_like_rtf(t: &str) -> bool {
    t.trim_start().starts_with("{\\rtf")
}

fn looks_like_html(t: &str) -> bool {
    let t = t.trim_start();
    t.starts_with('<') && (t.contains("</") || t.contains("/>"))
}

/// The source for a format, if the clipboard has it.
fn source(s: &Session, v: &Value, fmt: &str) -> Option<String> {
    let non_empty = |t: String| if t.is_empty() { None } else { Some(t) };
    match fmt {
        "formatted" => {
            let f = s.clipboard.as_ref()?;
            // System clipboard text that isn't our own copy means someone else copied since.
            match p::str(v, "text") {
                Some(t) if f.plain_text() != t.replace("\r\n", "\n") => None,
                _ => Some(String::new()),
            }
        }
        "rtf" => p::str(v, "rtf").map(str::to_string).or_else(|| clip_text(s, v).filter(|t| looks_like_rtf(t))).and_then(non_empty),
        "html" => p::str(v, "html").map(str::to_string).or_else(|| clip_text(s, v).filter(|t| looks_like_html(t))).and_then(non_empty),
        "text" => clip_text(s, v).and_then(non_empty),
        _ => None,
    }
}

/// Formats the clipboard can be pasted as, best first.
pub fn available(s: &Session, v: &Value) -> Vec<&'static str> {
    FORMATS.iter().map(|(id, _)| *id).filter(|id| source(s, v, id).is_some()).collect()
}

fn formats_json(ids: &[&str]) -> Value {
    json!(ids.iter().map(|id| json!({"id": id, "label": FORMATS.iter().find(|(f, _)| f == id).map(|(_, l)| *l).unwrap_or(*id)})).collect::<Vec<_>>())
}

fn paste_special(s: &mut Session, v: &Value) -> CmdResult {
    for k in ["text", "html", "rtf"] {
        if p::str(v, k).is_some_and(|t| t.len() > MAX_PASTE_BYTES) {
            return Err(CmdError::Params(format!("`{k}` is larger than {} MB", MAX_PASTE_BYTES >> 20)));
        }
    }
    let ids = available(s, v);
    let Some(fmt) = p::str(v, "as") else {
        // No format chosen: list them and ask a front end (if any) to show the dialog.
        let mut req = json!({"open": "pasteSpecial", "formats": ids});
        for k in ["text", "html", "rtf"] {
            if let Some(t) = p::str(v, k) {
                req[k] = json!(t);
            }
        }
        s.ui_requests.push(req);
        return Ok(json!({"formats": formats_json(&ids)}));
    };
    let fmt = match fmt.to_ascii_lowercase().as_str() {
        "formatted" | "keep" | "kition-doc" => "formatted",
        "rtf" => "rtf",
        "html" => "html",
        "text" | "unformatted" | "plain" => "text",
        other => return Err(CmdError::Params(format!("unknown format `{other}` (formatted, rtf, html or text)"))),
    };
    let Some(src) = source(s, v, fmt) else {
        return Err(CmdError::Failed(if ids.is_empty() {
            "the clipboard is empty".into()
        } else {
            format!("the clipboard has no {fmt} content (available: {})", ids.join(", "))
        }));
    };
    let frag = match fmt {
        "text" => {
            super::type_text(s, &src.replace('\n', "\r"))?;
            let mut r = sel_result(s)?;
            r["pastedAs"] = json!(fmt);
            return Ok(r);
        }
        "formatted" => s.clipboard.as_deref().cloned().ok_or_else(|| CmdError::Failed("the clipboard is empty".into()))?,
        _ => {
            let imported = if fmt == "html" {
                kition_doc_formats::html::import(&src)
            } else {
                kition_doc_formats::rtf::import(src.as_bytes()).map_err(|e| CmdError::Failed(format!("bad RTF: {e}")))?
            };
            if let Some((c, _)) = kition_doc_docx::unwritable(&imported) {
                return Err(super::unwritable_character(c));
            }
            adopt(s, imported)?
        }
    };
    // Content that comes to nothing (a picture that is only an address) must not replace the
    // selection with nothing. Several empty paragraphs are blank lines someone copied.
    let picture = src.to_ascii_lowercase().contains(if fmt == "html" { "<img" } else { "\\pict" });
    let nothing = fmt != "formatted" && (picture || frag.blocks.len() <= 1);
    if nothing && frag.blocks.iter().all(|b| matches!(b, Block::Para(p) if p.is_empty())) {
        return match p::str(v, "text").filter(|t| !t.trim().is_empty()) {
            Some(_) => paste_special(s, &json!({ "as": "text", "text": v["text"] })),
            None if picture => Err(CmdError::Failed(
                "nothing was pasted: the clipboard names a picture without the picture itself; copy the picture, or save it and insert the file"
                    .into(),
            )),
            None => Err(CmdError::Failed("nothing was pasted: there is nothing in the clipboard to paste".into())),
        };
    }
    insert(s, frag)?;
    let mut r = sel_result(s)?;
    r["pastedAs"] = json!(fmt);
    Ok(r)
}

/// Replace the selection with `frag`, marking it as an insertion under Track Changes.
pub fn insert(s: &mut Session, mut frag: Fragment) -> Result<(), CmdError> {
    if let Some(src) = frag.source.take().filter(|src| src.document_id != s.document_id()) {
        let lists = s.doc.numbering.import_lists(&src.numbering)?;
        let mut revisions = BTreeMap::new();
        for (&id, rev) in &src.revisions {
            let new = u32::try_from(s.doc.revisions.len()).map_err(|_| CmdError::Failed("There is no room for another tracked change.".into()))?;
            revisions.insert(id, new);
            s.doc.revisions.push(rev.clone());
        }
        remap(
            &mut frag,
            |props| {
                if props.numbering.is_none() {
                    props.numbering = src.inherited.get(props.style.as_deref().unwrap_or("Normal")).copied();
                }
                map_list(props, &lists);
            },
            |id| {
                *id = *revisions.get(id).ok_or_else(|| DocError::Invalid("The copied text is missing a tracked change.".into()))?;
                Ok(())
            },
        )?;
    }
    let at = delete_selection(s)?;
    let end = insert_at(s, &at, frag)?;
    s.sel = Selection::caret(end);
    Ok(())
}

/// Puts `frag` at `at` (marked as an insertion under Track Changes); answers where it ends.
pub fn insert_at(s: &mut Session, at: &Pos, mut frag: Fragment) -> Result<Pos, CmdError> {
    if s.doc.settings.track_changes {
        let rid = super::new_revision(s, kition_doc_doc::RevisionKind::Insert);
        // What was deleted where it was copied is not inserted here.
        frag = frag.without_deletions();
        for b in &mut frag.blocks {
            each_para(b, 0, &mut |p| {
                for r in &mut p.runs {
                    r.props.ins = Some(rid);
                    r.props.del = None;
                    r.props.fmt_change = None;
                }
            });
        }
    }
    let end = s.doc.insert_fragment(at, &frag)?;
    let first = if end.path == at.path { end.clone() } else { Pos { off: usize::MAX, ..at.clone() } };
    if first.off > at.off {
        super::forms::has_words(&mut s.doc, at, &first);
    }
    Ok(end)
}

/// Every paragraph in a block, tables included (bounded depth).
fn each_para(b: &mut Block, depth: usize, f: &mut dyn FnMut(&mut Paragraph)) {
    if depth > MAX_DEPTH {
        return;
    }
    match b {
        Block::Para(p) => f(p),
        Block::Table(t) => {
            for row in &mut t.rows {
                for cell in &mut row.cells {
                    for cb in &mut cell.blocks {
                        each_para(Arc::make_mut(cb), depth + 1, f);
                    }
                }
            }
        }
    }
}

/// Keep the definitions this passage uses, including in its notes and comments.
pub(super) fn remember(s: &Session, f: &mut Fragment) {
    let mut src = ClipboardSource { document_id: s.document_id(), ..Default::default() };
    let mut lists = BTreeSet::new();
    let mut list = |props: &ParaProps| {
        let mut number = props.numbering;
        if number.is_none() && !s.doc.numbering.nums.is_empty() {
            let style = props.style.as_deref().unwrap_or("Normal");
            number = s.doc.styles.resolve_para(props).numbering;
            if let Some(n) = number {
                src.inherited.insert(style.to_owned(), n);
            }
        }
        if let Some(n) = number {
            lists.insert(n.num);
        }
    };
    let mut revision = |id: u32| {
        if let Some(rev) = s.doc.revisions.get(id as usize) {
            src.revisions.entry(id).or_insert_with(|| rev.clone());
        }
    };
    for b in f.all_blocks() {
        match b {
            Block::Para(p) => {
                list(&p.props);
                if let Some(change) = &p.props.fmt_change {
                    list(&change.old);
                    revision(change.rev);
                }
                if let Some(change) = &p.props.num_change {
                    revision(change.rev);
                }
                if let Some(change) = p.section.as_ref().and_then(|s| s.fmt_change.as_ref()) {
                    revision(change.rev);
                }
                for props in p.runs.iter().map(|r| &r.props).chain([&p.mark]) {
                    for id in [props.ins, props.del, props.fmt_change.as_ref().map(|c| c.rev)].into_iter().flatten() {
                        revision(id);
                    }
                }
            }
            Block::Table(t) => {
                if let Some(change) = &t.props.fmt_change {
                    revision(change.rev);
                }
                for row in &t.rows {
                    if let Some(change) = &row.props.fmt_change {
                        revision(change.rev);
                    }
                    for cell in &row.cells {
                        if let Some(change) = &cell.props.fmt_change {
                            revision(change.rev);
                        }
                    }
                }
            }
        }
    }
    src.numbering.nums.extend(s.doc.numbering.nums.iter().filter(|n| lists.contains(&n.id)).cloned());
    let used: BTreeSet<_> = src.numbering.nums.iter().map(|n| n.abstract_id).collect();
    src.numbering.abstracts.extend(s.doc.numbering.abstracts.iter().filter(|a| used.contains(&a.id)).cloned());
    f.source = Some(Arc::new(src));
}

fn map_list(props: &mut ParaProps, lists: &BTreeMap<u32, u32>) {
    if let Some(n) = props.numbering.as_mut()
        && n.num != 0
    {
        n.num = lists.get(&n.num).copied().unwrap_or(0);
    }
}

/// Import lists, styles and tracked changes. The fragment carries the stories and pictures.
pub(crate) fn adopt(s: &mut Session, src: Document) -> Result<Fragment, CmdError> {
    let lists = s.doc.numbering.import_lists(&src.numbering)?;
    let list = |props: &mut ParaProps| map_list(props, &lists);
    for st in &src.styles.styles {
        if s.doc.styles.get(&st.id).is_none() {
            let mut st = st.clone();
            list(&mut st.para);
            s.doc.styles.upsert(st);
        }
    }
    let mut frag = src.body_fragment();
    for c in frag.comments.values_mut() {
        c.para_id.clear();
        c.durable_id.clear();
    }
    let revision = |id: &mut u32| -> Result<(), DocError> {
        *id = s
            .doc
            .revisions
            .len()
            .checked_add(*id as usize)
            .and_then(|n| n.try_into().ok())
            .ok_or_else(|| DocError::Invalid("There is no room for another tracked change.".into()))?;
        Ok(())
    };
    for p in frag.all_blocks().filter_map(Block::as_para) {
        for o in &p.objects {
            let mut missing = None;
            o.pictures(&mut |key| {
                if !src.media.contains_key(key) {
                    missing = Some(key);
                }
            });
            if let Some(key) = missing {
                return Err(DocError::Invalid(format!("The copied document is missing picture {key}.")).into());
            }
            for id in o.text_boxes() {
                if src.parts.get(&id).is_none_or(|part| part.kind != PartKind::TextBox) {
                    return Err(DocError::Invalid(format!("The copied document is missing text box {id}.")).into());
                }
            }
        }
    }
    remap(&mut frag, list, revision)?;
    s.doc.revisions.extend(src.revisions);
    Ok(frag)
}

/// Both file insertion and the clipboard use the same references in every story.
fn remap(frag: &mut Fragment, list: impl Fn(&mut ParaProps), revision: impl Fn(&mut u32) -> Result<(), DocError>) -> Result<(), DocError> {
    frag.visit_blocks(|b| {
        match b {
            Block::Para(p) => {
                list(&mut p.props);
                if let Some(change) = p.section.as_mut().and_then(|s| s.fmt_change.as_mut()) {
                    revision(&mut change.rev)?;
                }
                if let Some(change) = &mut p.props.fmt_change {
                    revision(&mut change.rev)?;
                    list(&mut change.old);
                }
                if let Some(change) = &mut p.props.num_change {
                    revision(&mut change.rev)?;
                }
                for props in p.runs.iter_mut().map(|r| &mut r.props).chain(std::iter::once(&mut p.mark)) {
                    for id in props.ins.iter_mut().chain(&mut props.del) {
                        revision(id)?;
                    }
                    if let Some(change) = &mut props.fmt_change {
                        revision(&mut change.rev)?;
                    }
                }
                p.touch();
            }
            Block::Table(t) => {
                if let Some(change) = &mut t.props.fmt_change {
                    revision(&mut change.rev)?;
                }
                for row in &mut t.rows {
                    if let Some(change) = &mut row.props.fmt_change {
                        revision(&mut change.rev)?;
                    }
                    for cell in &mut row.cells {
                        if let Some(change) = &mut cell.props.fmt_change {
                            revision(&mut change.rev)?;
                        }
                    }
                }
            }
        }
        Ok(())
    })
}
