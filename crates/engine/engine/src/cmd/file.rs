//! File tab (Backstage): new, open, save, export, print, properties; document inspection.

use kition_doc_doc::drawing::{INK_PRESSURE, InkStroke};
use kition_doc_doc::{Block, Comment, Document, InlineObject, Path, Pos, StoryRef};
use kition_doc_layout::Shown;
use serde_json::{Value, json};

use super::{pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Longest user name kept, in characters; longer names are cut, not refused.
pub const MAX_AUTHOR_CHARS: usize = 255;

/// Sets the user name that new tracked changes and comments are recorded under. The name is
/// trimmed, stripped of control characters (they can't go into the saved XML) and cut to
/// [`MAX_AUTHOR_CHARS`]; a blank name is refused so revisions always carry an author.
fn set_author(s: &mut Session, v: &Value) -> CmdResult {
    let name: String = p::req_str(v, "name")?.trim().chars().filter(|c| !c.is_control()).take(MAX_AUTHOR_CHARS).collect();
    let name = name.trim_end();
    if name.is_empty() {
        return Err(CmdError::Params("file.setAuthor: `name` is the author of new changes, such as \"Mei Chen\"; got a blank one".into()));
    }
    s.author = name.to_string();
    let mut r = sel_result(s)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("name".into(), json!(s.author));
    }
    Ok(r)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New", "File", new).key("Mod+N").pure(),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+O")
            .params(r#"{"path": string, "data"?: base64 (the file's bytes; `path` then only names it), "password"?: string (for a password-protected Word document)}"#)
            .pure(),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S")
            .params(r#"{"path"?: string, "password"?: string (encrypt this and later saves with it, as file.encrypt does)}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save_as)
            .key("F12")
            .params(r#"{"path": string, "format"?: "docx|docm|dotx|dotm|odt|rtf" (the format written; default the path's extension), "password"?: string}"#)
            .pure(),
        CommandSpec::new("file.saveCopy", "Save a Copy", "File", save_copy).pure(),
        // Pure: the password must not land in Repeat or a recorded macro, and it isn't an edit
        // to undo; it marks the document as changed itself.
        CommandSpec::new("file.encrypt", "Encrypt with Password", "File › Info › Protect Document", encrypt)
            .params(r#"{"password": string (Word documents are saved encrypted with it) | null or "" (saved unencrypted)}"#)
            .pure(),
        // Every format the kit writes (kit.json `exports`): the editor's Export dialog and the
        // agent's `doc_export` get the file as base64, and the host writes it as a new file; the
        // engine writes no file by path.
        CommandSpec::new("file.export", "Export", "File › Export", export_file)
            .params(r#"{"format": "pdf|png|docx", "pages"?: string (PDF and PNG: a range from 1, such as 1-3,5), "scale"?: number (PNG: pixels per point, 0.1 to 8; 2 by default)} → {format, extension, mime, bytes, data (base64), note? (DOCX: what of the document the file does not hold)}"#)
            .pure(),
        // Printing (KitCommon CM-F15): the pages as the PDF the editor hands to the host's print.
        CommandSpec::new("file.print", "Print", "File", print_file)
            .key("Mod+P")
            .params(r#"{"pages"?: string (a range from 1, such as 1-3,5), "copies"?: n (1 to 99)}"#)
            .pure(),
        CommandSpec::new("file.close", "Close", "File", |s, _| {
            s.ui_requests.push(json!({"close": true}));
            sel_result(s)
        })
        .key("Mod+W")
        .pure(),
        // KitCommon CM-S10: without `set` a read; with it the metadata changes.
        CommandSpec::new("file.properties", "Properties", "File › Info", properties)
            // A read (no `set`, no `custom`) is no edit: no undo step, the document unchanged.
            .moves_only_when(|_, v| v.get("set").is_none_or(Value::is_null) && v.get("custom").is_none())
            .params(r#"{"set"?: {title?, subject?, author?, keywords?, comments?, category?}, "custom"?: {name: string | null (removes)}} → {facts: [{label, value}], metadata: {title, subject, author, keywords, comments, category}, custom}"#),
        // A picture for an agent (KitCommon section 3): one page as PNG.
        CommandSpec::new("file.render", "Render Page", "Agents", render_file)
            .params(r#"{"target"?: {"id"?: string (a part by its id as doc_inspect lists it: a page, "page:1" for the first, or a paragraph's, table's, picture's or equation's for that object alone), "objectId"?: string (a doc_check diagnostic's target.objectId: the paragraph, table, picture or equation), "part"?: string (a doc_check diagnostic's target.part: its page, "page:1")} (a page by its id, or an object, such as a doc_check diagnostic's target as it is: only the object is drawn, or its page when it shows nothing itself; default the caret's page), "scale"?: number (pixels per point, 0.1 to 8; 1 by default), "maxSize"?: n (the longer side's largest pixel count)}"#)
            .pure(),
        CommandSpec::new("file.options", "Options", "File", |s, _| {
            s.ui_requests.push(json!({"open": "options"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("file.setAuthor", "User Name", "File › Options › General", set_author)
            .params(r#"{"name": string (author of new tracked changes and comments)}"#)
            .pure(),
        CommandSpec::new("file.inspect", "Describe Document", "Agents", inspect).params(r#"{"text"?: bool}"#).pure(),
        CommandSpec::new("file.text", "Document Text", "Agents", |s, v| {
            let story = super::story_param(s, v)?;
            Ok(json!({"text": s.doc.plain_text(story)}))
        })
        .pure(),
        CommandSpec::new("file.paragraph", "Paragraph Details", "Agents", paragraph).params(r#"{"path": [n], "story"?: Story}"#).pure(),
        CommandSpec::new("file.selection", "Selection", "Agents", |s, _| {
            let mut r = sel_result(s)?;
            if let Some(o) = r.as_object_mut() {
                o.insert("text".into(), json!(s.selected_text()));
                o.insert("format".into(), super::format::state(s));
            }
            Ok(r)
        })
        .pure(),
        CommandSpec::new("file.layout", "Layout Summary", "Agents", layout_summary).pure(),
        CommandSpec::new("file.setText", "Replace Document Text", "Agents", |s, v| {
            let text = p::req_str(v, "text")?;
            super::check_text(text, false)?;
            let d = Document::from_text(text);
            s.doc.body = d.body;
            s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Body));
            sel_result(s)
        })
        .params(r#"{"text": string}"#),
        CommandSpec::new("paragraph.insert", "Insert Paragraph", "Agents", para_insert)
            .params(r#"{"after"?: n, "before"?: n, "text": string}  (n is the paragraph's position in the body, counting from zero and including tables)"#),
        CommandSpec::new("paragraph.text", "Set Paragraph Text", "Agents", para_text)
            .params(r#"{"index": n, "text": string}  (the paragraph's text replaced, its style kept)"#),
        CommandSpec::new("paragraph.delete", "Delete Paragraph", "Agents", para_delete),
    ]
}

/// The length of body paragraph `i` in characters (as positions count), or why there
/// is none.
fn para_len(s: &Session, i: usize) -> Result<usize, CmdError> {
    match s.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => Ok(p.scalar_len()),
        Some(_) => Err(CmdError::Params(format!("block {i} is a table, not a paragraph"))),
        None => Err(CmdError::Params(format!("no paragraph {i} (the document has {} blocks)", s.doc.body.len()))),
    }
}

fn index_param(v: &Value, key: &str) -> Option<usize> {
    v.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())
}

/// `paragraph.insert`: a paragraph split off at the end (or the start) of the one named, as Enter
/// does there, with `text` in it. The paragraph named stays as it is, its list and formatting too
/// (Enter in an empty list item only ends the list). Nothing is corrected as when typing.
fn para_insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?.to_owned();
    super::check_text(&text, true)?;
    if let Some(after) = index_param(v, "after") {
        let len = para_len(s, after)?;
        s.run("caret.set", &json!({"pos": {"block": after, "off": len}}))?;
        let at = s.sel.focus.clone();
        s.sel = crate::Selection::caret(super::break_para(s, &at)?);
    } else if let Some(before) = index_param(v, "before") {
        para_len(s, before)?;
        s.run("caret.set", &json!({"pos": {"block": before, "off": 0}}))?;
        let at = s.sel.focus.clone();
        // The new paragraph is the one before. One with no text is split at its end as well, and the
        // second of the two is what follows it, with a new id: that one is the paragraph named.
        let empty = s.doc.para_at(&at).filter(|p| p.is_empty()).cloned();
        let next = super::break_para(s, &at)?;
        if let Some(named) = empty {
            let id = named.props.para_id;
            *s.doc.para_mut(next.story, &next.path)? = named;
            if id.is_some() {
                s.doc.para_mut(at.story, &at.path)?.props.para_id = None;
                s.doc.ensure_para_ids();
            }
        }
        s.run("caret.set", &json!({"pos": {"block": before, "off": 0}}))?;
    } else {
        return Err(CmdError::Params("Give after or before. Tools take a body paragraph id from content.paragraphs[].id. The editor takes its zero-based position in the body.".into()));
    }
    if !text.is_empty() {
        s.run("text.insert", &json!({"text": text, "raw": true}))?;
    }
    sel_result(s)
}

/// `paragraph.text`: select the paragraph's text and type over it, so its paragraph style stays.
fn para_text(s: &mut Session, v: &Value) -> CmdResult {
    let index = index_param(v, "index").ok_or_else(|| CmdError::Params("`index` is a paragraph index".into()))?;
    let text = p::req_str(v, "text")?.to_owned();
    super::check_text(&text, true)?;
    let len = para_len(s, index)?;
    if len > 0 {
        s.run("select.range", &json!({"anchor": {"block": index, "off": 0}, "focus": {"block": index, "off": len}}))?;
        // The paragraph's text is replaced, not typed over: the comments on it go with it, as its
        // bookmarks and note references do. Their markers may stand at its ends, outside the
        // selection of its text.
        let whole = |off| kition_doc_doc::Pos { off, ..s.sel.focus.clone() };
        let (a, b) = (whole(0), whole(s.doc.para_at(&s.sel.focus).map_or(0, |p| p.len())));
        super::review::delete_comments_within(s, &a, &b)?;
        let len = para_len(s, index)?;
        s.run("select.range", &json!({"anchor": {"block": index, "off": 0}, "focus": {"block": index, "off": len}}))?;
    } else {
        s.run("caret.set", &json!({"pos": {"block": index, "off": 0}}))?;
    }
    if text.is_empty() {
        if len > 0 {
            s.run("text.delete", &json!({}))?;
        }
    } else {
        s.run("text.insert", &json!({"text": text, "raw": true}))?;
    }
    sel_result(s)
}

/// `paragraph.delete`: the paragraphs the selection is in, whole: their text, what is anchored in
/// them and the paragraphs themselves, where `text.delete` leaves an emptied one. The paragraphs
/// around them keep their formatting. One emptied paragraph stays where the document has to have
/// one: all a story or a cell has, after its last table, and between two tables. A table is not
/// deleted: the paragraphs selected in its cells are.
fn para_delete(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let mut paths = s.doc.paths_between(&a, &b);
    // A selection that ends where a paragraph starts has none of its text (`select.paragraph` ends
    // so): that paragraph is not selected. An empty one is, as its start is its end.
    if a.path != b.path && b.off == 0 && s.doc.para_at(&b).is_some_and(|p| !p.is_empty()) {
        paths.pop();
    }
    let Some(first) = paths.first().cloned() else { return Err(CmdError::Failed("paragraph.delete: no paragraph is selected".into())) };
    // Stretches of neighbours in one container, from the last one back: what is before stays put.
    let mut stretches: Vec<(Path, Path)> = Vec::new();
    for path in paths {
        match stretches.last_mut() {
            Some((_, last)) if last.with_last(last.last().saturating_add(1)) == path => *last = path,
            _ => stretches.push((path.clone(), path)),
        }
    }
    for (from, to) in stretches.iter().rev() {
        if s.doc.settings.track_changes {
            for i in (from.last()..=to.last()).rev() {
                mark_deleted(s, a.story, &from.with_last(i))?;
            }
        } else {
            delete_stretch(s, a.story, from, to)?;
        }
    }
    s.pending = None;
    s.goal_x = None;
    s.sel = crate::Selection::caret(s.doc.clamp(&Pos { story: a.story, path: first, off: 0 }));
    sel_result(s)
}

/// Marks the paragraph at `path` deleted, its text and its mark; one this author put in while
/// tracking is taken out.
fn mark_deleted(s: &mut Session, story: StoryRef, path: &Path) -> Result<(), CmdError> {
    let Some(p) = s.doc.para(story, path) else { return Ok(()) };
    let own = |props: &kition_doc_doc::CharProps| {
        props.ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|revision| revision.author == s.author)
    };
    let own_text = p.run_ranges().all(|(_, props)| own(props));
    if own_text && own(&p.mark) {
        return delete_stretch(s, story, path, path);
    }
    // Enter at the end of a paragraph puts the new break in that one, and the new paragraph has the
    // break that was there: with its text gone, the two are one paragraph again.
    let before = path.last().checked_sub(1).map(|i| path.with_last(i));
    if own_text
        && let Some(before) = before
        && s.doc.para(story, &before).is_some_and(|p| own(&p.mark))
    {
        let at = |off: usize| Pos { story, path: path.clone(), off };
        let (len, mark) = (p.len(), p.mark.clone());
        super::review::delete_comments_within(s, &at(0), &at(len))?;
        let len = s.doc.para(story, path).map_or(0, |p| p.len());
        s.doc.delete_range(&at(0), &at(len))?;
        // The break that was there is nobody's insertion, as the deleted text was.
        s.doc.para_mut(story, path)?.mark = mark;
        super::join_next_para(s, story, &before)?;
        return Ok(());
    }
    let end = Pos { story, path: path.clone(), off: p.len() };
    super::track_delete(s, &Pos { off: 0, ..end.clone() }, &end)?;
    if super::has_next_para(s, story, path) {
        let revision = super::new_revision(s, kition_doc_doc::RevisionKind::Delete);
        let p = s.doc.para_mut(story, path)?;
        if p.mark.del.is_none() {
            p.mark.del = Some(revision);
            p.touch();
        }
    }
    Ok(())
}

/// Deletes the paragraphs `from` to `to`, neighbours in one container (see [`para_delete`]).
fn delete_stretch(s: &mut Session, story: StoryRef, from: &Path, to: &Path) -> Result<(), CmdError> {
    let at = |path: &Path, off: usize| Pos { story, path: path.clone(), off };
    for i in from.last()..=to.last() {
        let path = from.with_last(i);
        let len = s.doc.para(story, &path).map_or(0, |p| p.len());
        super::review::delete_comments_within(s, &at(&path, 0), &at(&path, len))?;
    }
    let before = from.last().checked_sub(1).map(|i| from.with_last(i));
    let after = to.with_last(to.last().saturating_add(1));
    let is_para = |s: &Session, path: &Path| matches!(s.doc.block(story, path), Some(Block::Para(_)));
    let para_before = before.clone().filter(|path| is_para(s, path));
    // The first section break among them ends the section of what is before them. That section goes
    // on to the paragraph before; with none, or one that ends a section itself, nothing is left of it.
    let section =
        (from.last()..=to.last()).find_map(|i| s.doc.para(story, &from.with_last(i)).and_then(|p| p.section.clone())).filter(|_| before.is_some());
    // Two tables with no paragraph between them are one table, and a story or a cell ends in a
    // paragraph.
    let needed = para_before.is_none() && !is_para(s, &after) && (before.is_some() || s.doc.block(story, &after).is_none());
    let after_a_table = before.is_some() && para_before.is_none();
    if needed || (section.is_some() && after_a_table) {
        let len = s.doc.para(story, to).map_or(0, |p| p.len());
        s.doc.delete_range(&at(from, 0), &at(to, len))?;
        s.doc.para_mut(story, from)?.section = section;
        return Ok(());
    }
    if let (Some(section), Some(path)) = (section, &para_before) {
        let p = s.doc.para_mut(story, path)?;
        if p.section.is_none() {
            p.section = Some(section);
            p.touch();
        }
    }
    // The one end of a comment, a bookmark or a field whose other end is outside them.
    let len = s.doc.para(story, to).map_or(0, |p| p.len());
    let markers = s.doc.kept_markers_in(&at(from, 0), &at(to, len));
    if let Some(next) = s.doc.para(story, &after).cloned() {
        // The next paragraph's text takes the first one's place, with its own formatting.
        s.doc.delete_range(&at(from, 0), &at(&after, 0))?;
        let p = s.doc.para_mut(story, from)?;
        p.delete(0, p.len().saturating_sub(next.text.len()))?;
        (p.props, p.mark, p.section, p.wrap) = (next.props, next.mark, next.section, next.wrap);
        p.touch();
        return close_up(s, story, markers, para_before.as_ref(), Some(from));
    }
    s.doc.delete_range(&at(from, 0), &at(to, len))?;
    s.doc.remove_block(story, from)?;
    // The next text is that of the table after them, or what comes after their cell.
    let next = if markers.is_empty() { None } else { s.doc.para_paths(story).into_iter().find(|path| path >= from) };
    close_up(s, story, markers, para_before.as_ref(), next.as_ref())
}

/// Puts `markers`, of the comments, bookmarks and fields with one end in deleted paragraphs, around what is
/// left of their text: an end at the end of the paragraph before, `before`, and a start at the start of
/// the next text, `next`. With no such paragraph it goes to the other one, as do both ends of a comment
/// whose text is all gone, side by side.
fn close_up(
    s: &mut Session,
    story: StoryRef,
    markers: Vec<(InlineObject, kition_doc_doc::CharProps)>,
    before: Option<&Path>,
    next: Option<&Path>,
) -> Result<(), CmdError> {
    let comment = |o: &InlineObject| match o {
        InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } => Some(*id),
        _ => None,
    };
    let both: Vec<bool> =
        markers.iter().map(|(o, _)| comment(o).is_some_and(|id| markers.iter().filter(|(o, _)| comment(o) == Some(id)).count() > 1)).collect();
    let mut last = before.map(|path| Pos { story, path: path.clone(), off: s.doc.para(story, path).map_or(0, |p| p.len()) });
    let mut first = next.map(|path| Pos { story, path: path.clone(), off: 0 });
    for ((marker, props), both) in markers.into_iter().zip(both) {
        let start = matches!(marker, InlineObject::CommentStart { .. } | InlineObject::BookmarkStart { .. } | InlineObject::FieldStart { .. });
        let to = if first.is_some() && (last.is_none() || (start && !both)) { &mut first } else { &mut last };
        if let Some(at) = to {
            *at = s.doc.insert_object(at, marker, &props)?;
        }
    }
    Ok(())
}

/// `file.new`: a blank document in place of the open one. A document from another file is the
/// host's to make (`KitTemplates 1.0`): the kit has no documents of its own to start from.
fn new(s: &mut Session, _: &Value) -> CmdResult {
    // No command that changes a document (`CommandSpec::pure`) but in a host's document, whose step this is.
    s.checkpoint("New");
    s.make_over(Document::new());
    sel_result(s)
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let Some(path) = p::str(v, "path") else {
        s.ui_requests.push(json!({"open": "openFile"}));
        return sel_result(s);
    };
    let password = p::str(v, "password");
    let crate::io::Opening { doc, unread, flattened, encrypted, file } = if let Some(data) = p::str(v, "data") {
        let bytes = super::insert::base64_decode(data).ok_or_else(|| super::insert::not_base64("file.open", data))?;
        crate::io::open_file(path, &bytes, password).map_err(CmdError::Failed)?
    } else {
        crate::io::open_path_file(std::path::Path::new(path), password).map_err(CmdError::Failed)?
    };
    s.set_document(doc);
    s.unread_parts = unread;
    s.flattened = flattened;
    // What it gives its paragraphs is no change to the file.
    if s.stable_ids {
        s.doc.ensure_tool_ids();
    }
    s.read_from(file.numbered_as(s.doc.clone()));
    s.path = Some(path.into());
    // A document opened with a password is saved with it again.
    if encrypted {
        s.password = password.map(crate::io::Password::new);
    }
    let mut opened = json!({"path": path, "paragraphs": s.doc.paragraph_count(), "words": s.doc.word_count(), "encrypted": encrypted});
    // What the document's own line and the editor say of the file, whoever opens it is told here.
    tell_not_read(&mut opened, &s.unread_parts, s.flattened);
    Ok(opened)
}

/// Adds to the answer of a command that read a file what could not be read of the file (`unreadParts`)
/// and what was found nested too deep to be kept apart (`flattened`); nothing where all of it was.
pub(crate) fn tell_not_read(answer: &mut Value, unread: &[String], flattened: kition_doc_docx::Flattened) {
    if !unread.is_empty() {
        answer["unreadParts"] = json!(unread);
    }
    if flattened != Default::default() {
        answer["flattened"] = json!({"fields": flattened.fields, "tables": flattened.tables});
    }
}

/// File › Info › Protect Document › Encrypt with Password: the password Word documents are saved
/// with from now on, or none.
fn encrypt(s: &mut Session, v: &Value) -> CmdResult {
    let password = match v.get("password") {
        Some(Value::Null) => None,
        Some(Value::String(pw)) if pw.is_empty() => None,
        Some(Value::String(pw)) => {
            kition_doc_docx::check_password(pw).map_err(|e| CmdError::Params(e.to_string()))?;
            // Never a document said to be encrypted whose file has no place for a password.
            let ext = s.path.as_ref().and_then(|path| path.extension()).map(|ext| ext.to_string_lossy().to_ascii_lowercase());
            if let Some(ext) = ext.filter(|ext| !crate::io::is_word_package(ext)) {
                return Err(CmdError::Disabled(format!(
                    "a .{ext} file takes no password: only Word documents (.docx, .docm, .dotx, .dotm) can be saved with one"
                )));
            }
            Some(crate::io::Password::new(pw))
        }
        _ => return Err(CmdError::Params("`password` must be a string, or null to remove the password".into())),
    };
    if password != s.password {
        s.password = password;
        // The document as it is now is on no file: a save on its way was made with the password
        // before, so that it arrived is not taken for a save of this.
        s.touch();
    }
    Ok(json!({"encrypted": s.password.is_some()}))
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let path = match p::str(v, "path").map(std::path::PathBuf::from).or_else(|| s.path.clone()) {
        Some(p) => p,
        None => {
            s.ui_requests.push(json!({"open": "saveAs"}));
            return Ok(json!({"saved": false}));
        }
    };
    // A hosted session writes no file by path, not even the document's own (KHP A29): the host
    // saves it.
    crate::disk::need("Saving to a file by its path")?;
    if let Some(pw) = v.get("password").filter(|pw| !pw.is_null()) {
        let Some(pw) = pw.as_str().filter(|pw| !pw.is_empty()) else {
            return Err(CmdError::Params("`password` must be a non-empty string (file.encrypt removes a password)".into()));
        };
        if !crate::io::can_encrypt(&path.to_string_lossy()) {
            return Err(CmdError::Params("only Word documents (.docx, .docm, .dotx, .dotm) can be saved with a password".into()));
        }
        kition_doc_docx::check_password(pw).map_err(|e| CmdError::Params(e.to_string()))?;
        s.password = Some(crate::io::Password::new(pw));
    }
    // The password in force, be it given here or the one the document was opened with.
    if s.password.is_some() {
        crate::io::keeps_password(&path.to_string_lossy()).map_err(CmdError::Disabled)?;
    }
    s.stamp_save();
    if let Err(error) = s.file_bytes(&path.to_string_lossy(), &s.doc).and_then(|bytes| crate::io::write_path(&path, &bytes)) {
        s.save_dropped();
        return Err(CmdError::Failed(error));
    }
    let encrypted = s.password.is_some();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ["docx", "docm", "dotx", "dotm", "odt", "rtf", "json"].contains(&ext.as_str()) {
        s.path = Some(path.clone());
        s.file_saved();
    } else {
        // A copy: the document's own file is as it was.
        s.save_dropped();
    }
    Ok(json!({"saved": true, "path": path.to_string_lossy(), "encrypted": encrypted}))
}

/// The formats `file.saveAs { format }` writes: the editable ones, a `.dotx` among them (a
/// document to start others from is an ordinary document in that format).
const SAVE_AS_FORMATS: [&str; 6] = ["docx", "docm", "dotx", "dotm", "odt", "rtf"];

fn save_as(s: &mut Session, v: &Value) -> CmdResult {
    let format = match p::str(v, "format") {
        Some(format) if SAVE_AS_FORMATS.contains(&format) => Some(format),
        Some(other) => {
            return Err(CmdError::Params(format!("file.saveAs: `format` is one of {}; got `{other}`", SAVE_AS_FORMATS.join(", "))));
        }
        None => None,
    };
    let Some(path) = p::str(v, "path") else {
        s.ui_requests.push(match format {
            Some(format) => json!({"open": "saveAs", "format": format}),
            None => json!({"open": "saveAs"}),
        });
        return Ok(json!({"saved": false}));
    };
    let Some(format) = format else { return save(s, v) };
    // The path takes the format's extension: in place of one of the formats', else added.
    let stem = match path.rsplit_once('.') {
        Some((stem, ext)) if crate::io::SAVE_EXTS.contains(&ext.to_ascii_lowercase().as_str()) => stem,
        _ => path,
    };
    let mut params = v.clone();
    if let Some(o) = params.as_object_mut() {
        o.insert("path".into(), json!(format!("{stem}.{format}")));
        o.remove("format");
    }
    save(s, &params)
}

/// Page indexes (from 0) of a range written from 1 (`1-3,5`, `4-`, `-2`) in a document of `count`
/// pages, in order, each once.
pub fn page_range(text: &str, count: usize) -> Result<Vec<usize>, CmdError> {
    let bad = || CmdError::Params(format!("`pages`: `{text}` is no page range of this document (pages 1 to {count}, such as 1-3,5)"));
    let mut out: Vec<usize> = Vec::new();
    for part in text.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let number = |t: &str| t.trim().parse::<usize>().ok();
        let (from, to) = match part.split_once('-') {
            Some((a, b)) => (if a.trim().is_empty() { Some(1) } else { number(a) }, if b.trim().is_empty() { Some(count) } else { number(b) }),
            None => (number(part), number(part)),
        };
        let (Some(from), Some(to)) = (from, to) else { return Err(bad()) };
        if let Some(missing) = [from, to].into_iter().find(|n| !(1..=count).contains(n)) {
            return Err(CmdError::Params(format!("`pages`: no page {missing} (the document has {count} pages)")));
        }
        if to < from {
            return Err(bad());
        }
        for page in from..=to {
            if !out.contains(&(page - 1)) {
                out.push(page - 1);
            }
        }
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok(out)
}

/// The document as PDF, every page or the pages `pages` names, `copies` times over.
fn pdf_bytes(s: &mut Session, pages: Option<&str>, copies: usize) -> Result<Vec<u8>, CmdError> {
    let printed = crate::print::printed(&s.doc, true);
    let doc = printed.as_ref().unwrap_or(&s.doc);
    let mut opts = kition_doc_pdf::PdfOptions::default();
    // The page numbers asked for, and those the contents show, are the PDF's own.
    let layout = kition_doc_pdf::lay_out(doc, &opts);
    let once = pages.map(|range| page_range(range, layout.pages.len())).transpose()?;
    opts.pages = match once {
        None if copies == 1 => None,
        once => {
            let once = once.unwrap_or_else(|| (0..layout.pages.len()).collect());
            Some((0..copies).flat_map(|_| once.iter().copied()).collect())
        }
    };
    kition_doc_pdf::export_layout(doc, &layout, &opts).map_err(|e| CmdError::Failed(format!("PDF: {e}")))
}

/// One page, or only the part of it that shows `only` (the whole page when nothing of that is on
/// it), as PNG at `scale` pixels per point, at most `max_side` pixels on its longer side.
fn png_bytes(s: &mut Session, page: usize, only: Option<&Shown>, scale: f32, max_side: Option<u32>) -> Result<(Vec<u8>, u32, u32), CmdError> {
    let (doc, l) = s.export_document();
    let pg = l.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {} (the document has {} pages)", page + 1, l.pages.len())))?;
    let area = only.and_then(|what| l.area_of(&doc, page, what));
    let longer = area.map_or(pg.w.max(pg.h), |area| area.w.max(area.h)).max(1.0);
    let scale = match max_side {
        Some(side) if longer * scale > side as f32 => (side as f32 / longer).max(0.01),
        _ => scale,
    };
    let img = kition_doc_render::render_page(&doc, pg, scale, &Default::default());
    let img = match area {
        Some(area) => {
            // Whole pixels around the area, at least one.
            let pixel = |v: f32, limit: u32| (v.max(0.0) as u32).min(limit);
            let (x0, y0) =
                (pixel((area.x * scale).floor(), img.width.saturating_sub(1)), pixel((area.y * scale).floor(), img.height.saturating_sub(1)));
            let (x1, y1) = (pixel((area.right() * scale).ceil(), img.width), pixel((area.bottom() * scale).ceil(), img.height));
            img.cropped(x0, y0, x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1))
        }
        None => img,
    };
    Ok((img.to_png(), img.width, img.height))
}

/// The page the caret is on (from 0).
fn caret_page(s: &mut Session) -> usize {
    let layout = s.layout();
    layout.caret_on(&s.sel.focus, s.page_hint).map_or(s.page_hint, |c| c.page)
}

/// `bytes` as the answer of a file command: base64 (`data`) and what it is.
fn file_answer(format: &str, mime: &str, bytes: Vec<u8>) -> CmdResult {
    use base64::Engine as _;
    Ok(json!({
        "format": format,
        "extension": format,
        "mime": mime,
        "bytes": bytes.len(),
        "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
    }))
}

/// The working document for the host to write as a separate DOCX, including its save password.
fn save_copy(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("path").is_some_and(|path| !path.is_null()) {
        return Err(crate::disk::refusal("Saving a copy by its path"));
    }
    let bytes = word_bytes(s).and_then(|bytes| s.with_password(WORD_COPY, bytes).map_err(CmdError::Failed))?;
    file_answer("docx", DOCX_MIME, bytes)
}

/// The document as a Word document beside its file, without its password. Refused when it would lack a
/// picture still to come, or a character the person wrote.
fn word_bytes(s: &mut Session) -> Result<Vec<u8>, CmdError> {
    s.has_its_pictures(true)?;
    s.copy_bytes(WORD_COPY).map_err(CmdError::Failed)
}

/// The media type of a Word document (`.docx`).
const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
/// A copy as one; the host names the file.
const WORD_COPY: &str = "document.docx";

/// What of a document a `.docx` of it does not hold.
#[derive(Default)]
struct NotInWord {
    macros: bool,
    /// The content controls that show data of the document, and do not in the file: it is not sure
    /// there which data that is (`crates/formats/docx/src/bound.rs`).
    controls: usize,
    /// The pictures the document has no data of (they were damaged in the file it came from).
    pictures: usize,
    /// The signature of the file the document was opened from.
    signature: bool,
    /// The pen strokes whose pressure is not the one a stroke has that says none.
    strokes: usize,
    /// The comments of people with an account, who are in the file by name alone.
    comments: usize,
    /// The comments that mention such a person.
    mentions: usize,
    /// What else the `.kdoc` holds that this kit does not know.
    entries: usize,
}

impl NotInWord {
    /// Of the document, `file` being its copy, without a password. An error when that cannot be read.
    fn of(s: &Session, file: &[u8]) -> Result<Self, CmdError> {
        let bound = kition_doc_docx::bound_controls(&s.doc);
        let kept = match bound {
            0 => 0,
            _ => kition_doc_docx::read(file).map(|read| kition_doc_docx::bound_controls(&read)).map_err(|error| {
                CmdError::Failed(format!("The Word document made of this one cannot be read again ({error}), so no file was written"))
            })?,
        };
        let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|part| StoryRef::Part(*part)));
        let strokes = stories
            .flat_map(|story| s.doc.para_paths(story).into_iter().map(move |path| (story, path)))
            .filter_map(|(story, path)| s.doc.para(story, &path))
            .flat_map(|paragraph| &paragraph.objects)
            .map(pressed)
            .sum();
        let mentions = |comment: &Comment| comment.mentions.iter().any(|mention| !mention.person.is_empty() && mention.person != mention.name);
        Ok(NotInWord {
            macros: kition_doc_docx::has_macros(&s.doc),
            controls: bound.saturating_sub(kept),
            pictures: kition_doc_docx::empty_pictures(&s.doc),
            signature: s.opened.is_signed() && !kition_doc_docx::is_signed(file),
            strokes,
            // The person of a page nobody signed in to has no account to leave out.
            comments: s
                .doc
                .comments
                .values()
                .filter(|comment| !comment.author_id.is_empty() && comment.author_id != super::review::LOCAL_PERSON)
                .count(),
            mentions: s.doc.comments.values().filter(|comment| mentions(comment)).count(),
            entries: s.unknown_entries,
        })
    }

    /// As an agent reads it, and a person who gets the answer.
    fn note(&self) -> Option<String> {
        let some = |n: usize, one: &str, more: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {more}")),
        };
        let left: Vec<String> = [
            self.macros.then(|| "the document's macros".to_owned()),
            some(self.controls, "content control", "content controls")
                .map(|n| format!("the data that {n} showed: the text is there, and is tied to it no more")),
            some(self.pictures, "picture", "pictures").map(|n| format!("the image of {n}, which this document has not either: the frame is there")),
            self.signature.then(|| "the digital signature of the file it was opened from, which was of that file as it was".to_owned()),
            some(self.strokes, "pen stroke", "pen strokes").map(|n| format!("the pressure of {n}")),
            some(self.comments, "comment", "comments").map(|n| format!("the account of who wrote {n}: the name is there")),
            some(self.mentions, "comment", "comments").map(|n| format!("the account of whom {n} mentioned: the name is there")),
            some(self.entries, "entry", "entries").map(|n| format!("{n} of the .kdoc that Kition Doc does not know")),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!left.is_empty()).then(|| format!("The .docx does not hold {}.", left.join("; ")))
    }
}

/// How many strokes of `object` say how hard the pen was pressed: a file has the line alone, which is
/// read with the pressure of a stroke that says none.
fn pressed(object: &InlineObject) -> usize {
    match object {
        InlineObject::Group { children, .. } => children.iter().map(|child| pressed(&child.obj)).sum(),
        object => {
            let said = |stroke: &InkStroke| stroke.points.iter().any(|[.., pressure]| (pressure - INK_PRESSURE).abs() > 1e-6);
            usize::from(object.ink().is_some_and(said))
        }
    }
}

/// `file.export` as a `.docx`: the document as the Word document a save would write, with a `note` of
/// what it does not hold. The person at the editor is told what of that they would miss.
fn export_word(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(name) = ["pages", "scale"].into_iter().find(|name| v.get(name).is_some_and(|value| !value.is_null())) {
        return Err(CmdError::Params(format!("`{name}` does not apply to docx, which holds the whole document")));
    }
    let bytes = word_bytes(s)?;
    let left = NotInWord::of(s, &bytes)?;
    let mut answer = file_answer("docx", DOCX_MIME, s.with_password(WORD_COPY, bytes).map_err(CmdError::Failed)?)?;
    if let Some(note) = left.note() {
        answer["note"] = json!(note);
    }
    if left.macros || left.controls > 0 || left.pictures > 0 || left.signature || left.entries > 0 {
        let mut request = json!({"open": "wordWithout", "macros": left.macros, "controls": left.controls});
        for (name, n) in [("pictures", left.pictures), ("signature", usize::from(left.signature)), ("entries", left.entries)] {
            if n > 0 {
                request[name] = json!(n);
            }
        }
        s.ui_requests.push(request);
    }
    Ok(answer)
}

/// `file.export`: the document as PDF (every page, or `pages`), one page as PNG (the one
/// `pages` names, else the caret's), or the whole of it as a Word document, answered as base64
/// (`data`) without writing a file or changing the document. A parameter that does not apply to the
/// format is refused (KitCommon CM-F3).
fn export_file(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("path").is_some_and(|path| !path.is_null()) {
        return Err(crate::disk::refusal("Exporting to a file by its path"));
    }
    let format = p::req_str(v, "format")?.to_ascii_lowercase();
    if format == "docx" {
        return export_word(s, v);
    }
    let pages = p::str(v, "pages").filter(|pages| !pages.trim().is_empty());
    s.has_its_pictures(false)?;
    match format.as_str() {
        "pdf" => {
            if v.get("scale").is_some_and(|scale| !scale.is_null()) {
                return Err(CmdError::Params("`scale` applies to png, not pdf".into()));
            }
            let bytes = pdf_bytes(s, pages, 1)?;
            file_answer("pdf", "application/pdf", bytes)
        }
        "png" => {
            let page = match pages {
                Some(range) => {
                    let count = s.export_document().1.pages.len();
                    let chosen = page_range(range, count)?;
                    if chosen.len() > 1 {
                        return Err(CmdError::Params("`pages`: a PNG is one page; name one".into()));
                    }
                    chosen[0]
                }
                None => caret_page(s),
            };
            let scale = p::f32(v, "scale").unwrap_or(2.0).clamp(0.1, 8.0);
            let (png, width, height) = png_bytes(s, page, None, scale, None)?;
            let mut answer = file_answer("png", "image/png", png)?;
            if let Some(o) = answer.as_object_mut() {
                o.insert("pixelWidth".into(), json!(width));
                o.insert("pixelHeight".into(), json!(height));
            }
            Ok(answer)
        }
        other => Err(CmdError::Params(format!("`format` must be `pdf`, `png` or `docx`, not `{other}`"))),
    }
}

/// `file.print`: the pages (every one, or `pages`) as the PDF the editor gives the host's print,
/// `copies` times over.
fn print_file(s: &mut Session, v: &Value) -> CmdResult {
    let copies = match v.get("copies").filter(|c| !c.is_null()) {
        Some(c) => c.as_u64().filter(|n| (1..=99).contains(n)).ok_or_else(|| CmdError::Params("`copies` is a whole number from 1 to 99".into()))?,
        None => 1,
    };
    let pages = p::str(v, "pages").filter(|pages| !pages.trim().is_empty()).map(str::to_owned);
    s.has_its_pictures(false)?;
    let bytes = pdf_bytes(s, pages.as_deref(), copies as usize)?;
    file_answer("pdf", "application/pdf", bytes)
}

/// The members a render target takes: a part's `id`, or a check's target as `doc_check` gives it,
/// `{objectId, part}` (the paragraph, table, picture or equation, and its page).
const RENDER_TARGET_MEMBERS: [&str; 3] = ["id", "objectId", "part"];

/// The forms of a render target, for a refusal.
const RENDER_TARGET_FORMS: &str = "{\"id\": \"page:1\"} (a page, or a paragraph's, table's, picture's or equation's id for that object alone), or a doc_check diagnostic's target as it is, {\"objectId\": \"para:…\", \"part\": \"page:1\"}";

/// The first and last page (from 0) of the paragraph, table, picture or equation `id` names
/// (`para:…`, `table:…`, `shape:<n>`, `equation:<n>`), for one in a header or footer the first page
/// that shows it, and what it is on them; `Ok(None)` for one on no page (a note, a text box, a
/// header no page shows), `Err` when `id` names nothing in the document.
fn object_pages(s: &mut Session, id: &str) -> Result<Option<(usize, usize, Shown)>, ()> {
    use kition_doc_doc::{Pos, ids};
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    // The positions the object starts and ends at.
    let (start, end, what) = if let Some(want) = ids::parse_paragraph(id) {
        stories
            .iter()
            .find_map(|story| {
                s.doc.para_paths(*story).into_iter().find_map(|path| {
                    let p = s.doc.para(*story, &path).filter(|p| p.props.para_id == Some(want))?;
                    let what = Shown::Paragraph(*story, path.clone());
                    Some((Pos::new(*story, path.clone(), 0), Pos::new(*story, path, p.len()), what))
                })
            })
            .ok_or(())?
    } else if let Some(want) = ids::parse_table(id) {
        let index = s.doc.body.iter().position(|block| matches!(&**block, Block::Table(t) if t.id == Some(want))).ok_or(())?;
        let inside: Vec<_> = s.doc.para_paths(StoryRef::Body).into_iter().filter(|path| path.0.first() == Some(&(index as u32))).collect();
        let first = inside.first().cloned().ok_or(())?;
        let last = inside.last().cloned().ok_or(())?;
        let len = s.doc.para(StoryRef::Body, &last).map_or(0, |p| p.len());
        let what = Shown::Table(StoryRef::Body, kition_doc_doc::Path::top(index));
        (Pos::new(StoryRef::Body, first, 0), Pos::new(StoryRef::Body, last, len), what)
    } else {
        let (uid, equation) = match (ids::parse_shape(id), ids::parse_equation(id)) {
            (Some(uid), _) => (uid, false),
            (None, Some(uid)) => (uid, true),
            (None, None) => return Err(()),
        };
        let at = stories
            .iter()
            .find_map(|story| {
                s.doc.para_paths(*story).into_iter().find_map(|path| {
                    let p = s.doc.para(*story, &path)?;
                    p.objects.iter().zip(p.object_offsets()).find_map(|(object, off)| {
                        (object.tool_uid() == Some(uid) && matches!(object, kition_doc_doc::para::InlineObject::Equation { .. }) == equation)
                            .then(|| Pos::new(*story, path.clone(), off))
                    })
                })
            })
            .ok_or(())?;
        // An equation is part of its line: its paragraph is what shows it.
        let what = if equation { Shown::Paragraph(at.story, at.path.clone()) } else { Shown::Object(at.story, at.path.clone(), at.off) };
        (at.clone(), at, what)
    };
    let layout = s.layout();
    if let StoryRef::Part(part) = start.story {
        // A header's or footer's: the first page that shows it.
        let shown = layout.pages.iter().position(|page| page.header_story == Some(part) || page.footer_story == Some(part));
        return Ok(shown.map(|page| (page, page, what)));
    }
    Ok(layout.page_of(&start).map(|first| (first, layout.page_of(&end).unwrap_or(first).max(first), what)))
}

/// The page (from 0) render target `target` names, and what of it to draw (`None`: all of it):
/// `{"id": "page:2"}`; a paragraph's, table's, picture's or equation's id, that object on the page
/// it starts on; or a check's target as the check gives it, `{"objectId": …, "part": "page:2"}`
/// (the object on the page `part` names, which it is on), or `{"objectId": …}` alone (on its first
/// page). A member that names nothing drawable is refused, naming it. `count` is the number of
/// pages.
fn render_target(s: &mut Session, target: &Value, count: usize) -> Result<(usize, Option<Shown>), CmdError> {
    use kition_doc_doc::ids;
    let refuse = |what: String| CmdError::Params(format!("file.render: {what}; a target is {RENDER_TARGET_FORMS}"));
    let Some(members) = target.as_object() else { return Err(refuse(format!("`target` is an object, got {target}"))) };
    if let Some(other) = members.keys().find(|key| !RENDER_TARGET_MEMBERS.contains(&key.as_str())) {
        return Err(refuse(format!("`target.{other}` names no view of a document")));
    }
    if members.contains_key("id") && (members.contains_key("objectId") || members.contains_key("part")) {
        return Err(refuse("`target` names its page twice: give `id`, or a check's `objectId` and `part`, not both".to_owned()));
    }
    let text = |name: &str| -> Result<Option<&str>, CmdError> {
        match members.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.as_str())),
            Some(other) => Err(refuse(format!("`target.{name}` is an id (a string), got {other}"))),
        }
    };
    let page_in = |name: &str, id: &str| -> Result<usize, CmdError> {
        ids::parse_page(id)
            .map(|number| number - 1)
            .filter(|n| *n < count)
            .ok_or_else(|| refuse(format!("`target.{name}` is {id:?}, which is no page of this document: \"page:1\" to \"page:{count}\"")))
    };
    if let Some(id) = text("id")? {
        if ids::parse_page(id).is_some() {
            return page_in("id", id).map(|page| (page, None));
        }
        return match object_pages(s, id) {
            Ok(Some((first, _, what))) if first < count => Ok((first, Some(what))),
            Ok(_) => Err(refuse(format!("`target.id` {id:?} is on no page of its own (a note or a text box)"))),
            Err(()) => Err(refuse(format!("`target.id` {id:?} names no page, paragraph, table, picture or equation of this document"))),
        };
    }
    let part = text("part")?.map(|id| page_in("part", id)).transpose()?;
    let Some(object) = text("objectId")? else {
        return part.map(|page| (page, None)).ok_or_else(|| refuse("`target` names no page".to_owned()));
    };
    match (object_pages(s, object), part) {
        (Err(()), _) => Err(refuse(format!("`target.objectId` {object:?} names no paragraph, table, picture or equation of this document"))),
        (Ok(Some((first, last, _))), Some(page)) if page < first || page > last => Err(refuse(format!(
            "`target.objectId` {object:?} is on {}, not on `target.part` \"page:{}\"",
            if first == last { format!("page {}", first + 1) } else { format!("pages {} to {}", first + 1, last + 1) },
            page + 1
        ))),
        (Ok(None), Some(_)) => {
            Err(refuse(format!("`target.objectId` {object:?} is on no page of its own (a note or a text box), not on the page `target.part` names")))
        }
        (Ok(Some((_, _, what))), Some(page)) => Ok((page, Some(what))),
        (Ok(Some((first, _, what))), None) if first < count => Ok((first, Some(what))),
        (Ok(_), None) => Err(refuse(format!("`target.objectId` {object:?} is on no page of its own (a note or a text box)"))),
    }
}

/// `file.render`: one page, or one object of it, as a PNG picture for an agent. An object that
/// shows nothing itself (an empty heading, a shape off the page) is shown by its page.
fn render_file(s: &mut Session, v: &Value) -> CmdResult {
    let (page, only) = match v.get("target").filter(|t| !t.is_null()) {
        Some(target) => {
            let count = s.export_document().1.pages.len();
            render_target(s, target, count)?
        }
        None => (caret_page(s), None),
    };
    let scale = p::f32(v, "scale").unwrap_or(1.0).clamp(0.1, 8.0);
    let max_side = p::u64(v, "maxSize").and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    let (png, width, height) = png_bytes(s, page, only.as_ref(), scale, max_side)?;
    // `{png}` at the top, as a render command answers (`agent.render`).
    use base64::Engine as _;
    Ok(json!({ "png": base64::engine::general_purpose::STANDARD.encode(png), "page": page + 1, "pixelWidth": width, "pixelHeight": height }))
}

/// The metadata a person may change (`file.properties`' `metadata`, and its `set`), by name, with
/// the core property each is.
const METADATA: [&str; 6] = ["title", "subject", "author", "keywords", "comments", "category"];

fn metadata_field<'a>(core: &'a mut kition_doc_doc::DocProps, name: &str) -> Option<&'a mut String> {
    Some(match name {
        "title" => &mut core.title,
        "subject" => &mut core.subject,
        "author" => &mut core.author,
        "keywords" => &mut core.keywords,
        "comments" => &mut core.description,
        "category" => &mut core.category,
        _ => return None,
    })
}

/// `file.properties` (KitCommon CM-S10): the file's facts and its metadata; `set` changes metadata
/// (`title`, `subject`, `author`, `keywords`, `comments`, `category`), `custom` the custom
/// properties.
fn properties(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(set) = v.get("set").filter(|set| !set.is_null()) {
        let Some(set) = set.as_object() else { return Err(CmdError::Params("`set` is an object of metadata names and strings".into())) };
        for (name, value) in set {
            let Some(value) = value.as_str() else { return Err(CmdError::Params(format!("`set.{name}` must be a string"))) };
            let Some(field) = metadata_field(&mut s.doc.properties, name) else {
                return Err(CmdError::Params(format!("`set.{name}`: the metadata are {}", METADATA.join(", "))));
            };
            *field = value.to_string();
        }
    }
    if let Some(custom) = v.get("custom") {
        let Some(m) = custom.as_object() else {
            return Err(CmdError::Params("`custom` must be an object of name → string or null".into()));
        };
        for (name, val) in m {
            if name.trim().is_empty() || name.chars().count() > MAX_CUSTOM_NAME {
                return Err(CmdError::Params(format!("custom property names are 1–{MAX_CUSTOM_NAME} characters")));
            }
            match val {
                Value::Null => {
                    s.doc.remove_custom_prop(name);
                }
                Value::String(x) if x.len() <= MAX_CUSTOM_VALUE => s.doc.set_custom_prop(name, x),
                _ => return Err(CmdError::Params(format!("custom property `{name}` must be a string (≤ {MAX_CUSTOM_VALUE} bytes) or null"))),
            }
        }
    }
    let mut metadata = serde_json::Map::new();
    let mut core = s.doc.properties.clone();
    for name in METADATA {
        if let Some(value) = metadata_field(&mut core, name) {
            metadata.insert(name.to_owned(), json!(value));
        }
    }
    let custom = serde_json::to_value(&s.doc.properties.custom).unwrap_or(Value::Null);
    // A change is written blind: it answers what it wrote, not the file's facts.
    if v.get("set").is_some_and(|set| !set.is_null()) || v.get("custom").is_some() {
        return Ok(json!({ "metadata": metadata, "custom": custom }));
    }
    let l = s.layout();
    let core = &s.doc.properties;
    let mut facts = vec![
        json!({"label": "Pages", "value": l.pages.len()}),
        json!({"label": "Words", "value": s.doc.word_count()}),
        json!({"label": "Paragraphs", "value": s.doc.paragraph_count()}),
        json!({"label": "Sections", "value": s.doc.sections().len()}),
        json!({"label": "Comments", "value": s.doc.comments.len()}),
        json!({"label": "Track Changes", "value": if s.doc.settings.track_changes { "On" } else { "Off" }}),
        json!({"label": "Encrypted", "value": if s.password.is_some() { "Yes" } else { "No" }}),
    ];
    for (label, value) in [("Created", &core.created), ("Modified", &core.modified), ("Last Modified By", &core.last_modified_by)] {
        if !value.is_empty() {
            facts.push(json!({"label": label, "value": value}));
        }
    }
    Ok(json!({
        "facts": facts,
        "metadata": metadata,
        "custom": custom,
        "trackChanges": s.doc.settings.track_changes,
        "encrypted": s.password.is_some(),
    }))
}

/// Longest custom property name.
const MAX_CUSTOM_NAME: usize = 255;
/// Largest custom property value we accept from a command.
const MAX_CUSTOM_VALUE: usize = 1024 * 1024;

/// Structure for agents: blocks with text and formatting summary, selection, stats.
fn inspect(s: &mut Session, v: &Value) -> CmdResult {
    let with_text = p::bool(v, "text").unwrap_or(true);
    let mut blocks = Vec::new();
    for (i, b) in s.doc.body.iter().enumerate().take(2000) {
        match &**b {
            Block::Para(p) => {
                let style = p.props.style.clone().unwrap_or_else(|| "Normal".into());
                let mut o = json!({"index": i, "kind": "paragraph", "style": style, "len": p.scalar_len()});
                // The paragraph's id, as an agent names it (`para:` and its eight hex digits).
                if let Some(id) = p.props.para_id {
                    o["id"] = json!(kition_doc_doc::ids::paragraph(id));
                }
                if with_text {
                    o["text"] = json!(p.plain_text());
                }
                if let Some(n) = p.props.numbering.filter(|n| n.num != 0) {
                    o["list"] = json!({"list": n.num, "level": n.level});
                }
                if !p.props.is_empty() {
                    o["props"] = serde_json::to_value(&p.props).unwrap_or(Value::Null);
                }
                let runs: Vec<Value> = p
                    .run_ranges()
                    .filter(|(_, c)| !c.is_empty())
                    .map(|(r, c)| (p.scalar_of_byte(r.start), p.scalar_of_byte(r.end), c))
                    // A run of comment markers alone is no text.
                    .filter(|(start, end, _)| start < end)
                    .map(|(start, end, c)| json!({"start": start, "end": end, "props": c}))
                    .take(50)
                    .collect();
                if !runs.is_empty() {
                    o["runs"] = json!(runs);
                }
                let objects: Vec<_> = p.objects.iter().filter(|o| !o.is_comment_marker()).collect();
                if !objects.is_empty() {
                    o["objects"] = serde_json::to_value(&objects).unwrap_or(Value::Null);
                }
                if p.section.is_some() {
                    o["sectionBreak"] = json!(true);
                }
                blocks.push(o);
            }
            Block::Table(t) => {
                let cells: Vec<Vec<String>> = t
                    .rows
                    .iter()
                    .map(|r| {
                        r.cells
                            .iter()
                            .map(|c| c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.plain_text())).collect::<Vec<_>>().join("\n"))
                            .collect()
                    })
                    .collect();
                let id = t.id.map(kition_doc_doc::ids::table);
                blocks.push(
                    json!({"index": i, "id": id, "kind": "table", "rows": t.rows.len(), "columns": t.cols(), "style": t.props.style, "cells": cells}),
                );
            }
        }
    }
    let l = s.layout();
    let parts: Vec<Value> =
        s.doc.parts.iter().map(|(id, p)| json!({"id": id, "kind": p.kind, "text": s.doc.plain_text(StoryRef::Part(*id))})).collect();
    Ok(json!({
        "blocks": blocks,
        "content": super::content::content(&s.doc, &l),
        "parts": parts,
        "selection": {"anchor": pos_json(&s.doc, &s.sel.anchor), "focus": pos_json(&s.doc, &s.sel.focus), "text": s.selected_text()},
        "pages": l.pages.len(),
        "words": s.doc.word_count(),
        "sections": s.doc.sections().iter().map(|(end, sp)| json!({"endBlock": end, "props": sp})).collect::<Vec<_>>(),
        "commentCount": s.doc.comments.len(),
        "trackChanges": s.doc.settings.track_changes,
        "properties": s.doc.properties,
        "canUndo": s.can_undo(),
        "canRedo": s.can_redo(),
    }))
}

fn paragraph(s: &mut Session, v: &Value) -> CmdResult {
    let path: Vec<u32> = serde_json::from_value(v.get("path").cloned().unwrap_or(json!([0]))).map_err(|e| CmdError::Params(e.to_string()))?;
    let story = super::story_param(s, v)?;
    let p = s.doc.para(story, &kition_doc_doc::Path(path)).ok_or_else(|| {
        CmdError::Params(
            "file.paragraph: `path` names no paragraph; give a paragraph's path counted from 0, such as [0], or [3, 0, 1, 0] in a table cell".into(),
        )
    })?;
    let resolved = s.doc.styles.resolve_para(&p.props);
    // The view's paragraph, comment markers and all (in its `text`, its `objects` and its runs), the
    // runs counted in characters.
    let mut paragraph = serde_json::to_value(p).unwrap_or(Value::Null);
    if let Some(runs) = paragraph.get_mut("runs").and_then(Value::as_array_mut) {
        for (run, (range, _)) in runs.iter_mut().zip(p.run_ranges()) {
            run["len"] = json!(p.text.get(range).map_or(0, |t| t.chars().count()));
        }
    }
    Ok(json!({"paragraph": paragraph, "resolved": resolved}))
}

fn layout_summary(s: &mut Session, _: &Value) -> CmdResult {
    let l = s.layout();
    let pages: Vec<Value> = l
        .pages
        .iter()
        .map(|p| {
            let lines: usize = p.items.iter().map(|it| if let kition_doc_layout::Placed::Lines { l0, l1, .. } = it { l1 - l0 } else { 0 }).sum();
            json!({"number": p.number, "width": p.w, "height": p.h, "section": p.section, "lines": lines, "firstBlock": p.first_block, "header": p.header_story, "footer": p.footer_story})
        })
        .collect();
    let caret = l.caret_on(&s.sel.focus, s.page_hint).map(|c| json!({"page": c.page, "x": c.x, "y": c.top, "height": c.height}));
    Ok(json!({"pages": pages, "caret": caret, "duration": l.ms.round() as i64}))
}
