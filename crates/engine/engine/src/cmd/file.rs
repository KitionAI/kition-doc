//! File tab (Backstage): new, open, save, export, print, properties; document inspection.

use kition_doc_doc::{Block, Document, StoryRef};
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
        CommandSpec::new("file.new", "New", "File", new).key("Mod+N").params(r#"{"template"?: "blank|sample|letter|resume|report"}"#).pure(),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+O")
            .params(r#"{"path": string, "data"?: base64 (the file's bytes; `path` then only names it), "password"?: string (for a password-protected Word document)}"#)
            .pure(),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S")
            .params(r#"{"path"?: string, "password"?: string (encrypt this and later saves with it, as file.encrypt does)}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save_as).key("F12").params(r#"{"path": string, "password"?: string}"#).pure(),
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
            .params(r#"{"format": "pdf|png", "pages"?: string (a range from 1, such as 1-3,5), "scale"?: number (PNG: pixels per point, 0.1 to 8; 2 by default)}"#)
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
            .params(r#"{"target"?: {"id": string} (a part by its id as doc_inspect lists it: a page, "page:1" for the first, or a paragraph's or table's for its page; default the caret's), "scale"?: number (pixels per point, 0.1 to 8; 1 by default), "maxSize"?: n (the longer side's largest pixel count)}"#)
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
            let story = super::story_param(s, v);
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
            let d = Document::from_text(text);
            s.doc.body = d.body;
            s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Body));
            sel_result(s)
        })
        .params(r#"{"text": string}"#),
        CommandSpec::new("paragraph.insert", "Insert Paragraph", "Agents", para_insert)
            .params(r#"{"after"?: n, "before"?: n, "text": string}  (n: a paragraph's index, as file.inspect lists it)"#),
        CommandSpec::new("paragraph.text", "Set Paragraph Text", "Agents", para_text)
            .params(r#"{"index": n, "text": string}  (the paragraph's text replaced, its style kept)"#),
    ]
}

/// The length of body paragraph `i` in Unicode scalar values (as positions count), or why there
/// is none.
fn para_len(s: &Session, i: usize) -> Result<usize, CmdError> {
    match s.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => Ok(p.scalar_len()),
        Some(_) => Err(CmdError::Params(format!("block {i} is a table, not a paragraph"))),
        None => Err(CmdError::Params(format!("no paragraph {i} (the document has {} blocks)", s.doc.body.len()))),
    }
}

/// The id of body block `i` when it is a paragraph.
fn body_para_id(s: &Session, i: usize) -> Option<u32> {
    match s.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => p.props.para_id,
        _ => None,
    }
}

fn index_param(v: &Value, key: &str) -> Option<usize> {
    v.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())
}

/// `paragraph.insert`: the caret steps a person would take (end of the paragraph, Enter, type).
fn para_insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?.to_owned();
    if let Some(after) = index_param(v, "after") {
        let len = para_len(s, after)?;
        s.run("caret.set", &json!({"pos": {"block": after, "off": len}}))?;
        s.run("text.newParagraph", &json!({}))?;
    } else if let Some(before) = index_param(v, "before") {
        para_len(s, before)?;
        let named = body_para_id(s, before);
        s.run("caret.set", &json!({"pos": {"block": before, "off": 0}}))?;
        s.run("text.newParagraph", &json!({}))?;
        // The new paragraph is the one before: the paragraph named keeps its id after it. (Enter
        // at the start of an empty paragraph leaves the id on the first of the two.)
        if named.is_some() && body_para_id(s, before) == named {
            let path = kition_doc_doc::Path::top(before);
            s.doc.para_mut(StoryRef::Body, &path).map_err(|e| CmdError::Failed(e.to_string()))?.props.para_id = None;
            let next = kition_doc_doc::Path::top(before + 1);
            s.doc.para_mut(StoryRef::Body, &next).map_err(|e| CmdError::Failed(e.to_string()))?.props.para_id = named;
            s.doc.ensure_para_ids();
        }
        s.run("caret.set", &json!({"pos": {"block": before, "off": 0}}))?;
    } else {
        return Err(CmdError::Params("give `after` or `before` (a paragraph index)".into()));
    }
    if !text.is_empty() {
        s.run("text.insert", &json!({"text": text}))?;
    }
    sel_result(s)
}

/// `paragraph.text`: select the paragraph's text and type over it, so its paragraph style stays.
fn para_text(s: &mut Session, v: &Value) -> CmdResult {
    let index = index_param(v, "index").ok_or_else(|| CmdError::Params("`index` is a paragraph index".into()))?;
    let text = p::req_str(v, "text")?.to_owned();
    let len = para_len(s, index)?;
    if len > 0 {
        s.run("select.range", &json!({"anchor": {"block": index, "off": 0}, "focus": {"block": index, "off": len}}))?;
        // The paragraph's text is replaced, not typed over: the comments on it go with it, as its
        // bookmarks and note references do.
        let (a, b) = s.sel.ordered();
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
        s.run("text.insert", &json!({"text": text}))?;
    }
    sel_result(s)
}

fn new(s: &mut Session, v: &Value) -> CmdResult {
    let doc = match p::str(v, "template").unwrap_or("blank") {
        "sample" => crate::sample::sample_document(),
        "letter" => crate::sample::letter(),
        "resume" => crate::sample::resume(),
        "report" => crate::sample::report(),
        "blank" => Document::new(),
        other => return Err(CmdError::Params(format!("file.new: `template` is one of blank, sample, letter, resume, report; got `{other}`"))),
    };
    s.set_document(doc);
    s.path = None;
    sel_result(s)
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let Some(path) = p::str(v, "path") else {
        s.ui_requests.push(json!({"open": "openFile"}));
        return sel_result(s);
    };
    let password = p::str(v, "password");
    let (doc, encrypted) = if let Some(data) = p::str(v, "data") {
        let bytes = super::insert::base64_decode(data).ok_or_else(|| super::insert::not_base64("file.open", data))?;
        crate::io::open_bytes_with(path, &bytes, password).map_err(CmdError::Failed)?
    } else {
        crate::io::open_path_with(std::path::Path::new(path), password).map_err(CmdError::Failed)?
    };
    s.set_document(doc);
    s.path = Some(path.into());
    // A document opened with a password is saved with it again.
    if encrypted {
        s.password = password.map(crate::io::Password::new);
    }
    Ok(json!({"path": path, "paragraphs": s.doc.paragraph_count(), "words": s.doc.word_count(), "encrypted": encrypted}))
}

/// File › Info › Protect Document › Encrypt with Password: the password Word documents are saved
/// with from now on, or none.
fn encrypt(s: &mut Session, v: &Value) -> CmdResult {
    let password = match v.get("password") {
        Some(Value::Null) => None,
        Some(Value::String(pw)) if pw.is_empty() => None,
        Some(Value::String(pw)) => {
            kition_doc_docx::check_password(pw).map_err(|e| CmdError::Params(e.to_string()))?;
            Some(crate::io::Password::new(pw))
        }
        _ => return Err(CmdError::Params("`password` must be a string, or null to remove the password".into())),
    };
    if password != s.password {
        s.password = password;
        s.dirty = true;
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
    s.stamp_save();
    let password = s.password.as_ref().map(crate::io::Password::as_str);
    crate::io::save_path_with(&path, &s.doc, password).map_err(CmdError::Failed)?;
    let encrypted = password.is_some() && crate::io::can_encrypt(&path.to_string_lossy());
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ["docx", "docm", "dotx", "dotm", "odt", "rtf", "json"].contains(&ext.as_str()) {
        s.path = Some(path.clone());
        s.dirty = false;
    }
    Ok(json!({"saved": true, "path": path.to_string_lossy(), "encrypted": encrypted}))
}

fn save_as(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "path").is_none() {
        s.ui_requests.push(json!({"open": "saveAs"}));
        return Ok(json!({"saved": false}));
    }
    save(s, v)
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

/// The document as PDF, every page or the pages `pages` names.
fn pdf_bytes(s: &mut Session, pages: Option<&str>) -> Result<Vec<u8>, CmdError> {
    let pages = match pages {
        Some(range) => {
            let count = s.export_document().1.pages.len();
            Some(page_range(range, count)?)
        }
        None => None,
    };
    let doc = crate::print::printed(&s.doc);
    let opts = kition_doc_pdf::PdfOptions { pages, ..Default::default() };
    kition_doc_pdf::export(doc.as_ref().unwrap_or(&s.doc), &opts).map_err(|e| CmdError::Failed(format!("PDF: {e}")))
}

/// One page as PNG at `scale` pixels per point (at most `max_side` pixels on its longer side).
fn png_bytes(s: &mut Session, page: usize, scale: f32, max_side: Option<u32>) -> Result<(Vec<u8>, u32, u32), CmdError> {
    let (doc, l) = s.export_document();
    let pg = l.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {} (the document has {} pages)", page + 1, l.pages.len())))?;
    let longer = pg.w.max(pg.h).max(1.0);
    let scale = match max_side {
        Some(side) if longer * scale > side as f32 => (side as f32 / longer).max(0.01),
        _ => scale,
    };
    let img = kition_doc_render::render_page(&doc, pg, scale, &Default::default());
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
    let bytes =
        crate::io::save_bytes_with("document.docx", &s.doc, s.password.as_ref().map(crate::io::Password::as_str)).map_err(CmdError::Failed)?;
    file_answer("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", bytes)
}

/// `file.export`: the document as PDF (every page, or `pages`), or one page as PNG (the one
/// `pages` names, else the caret's), answered as base64 (`data`) without writing a file or
/// changing the document. A parameter that does not apply to the format is refused (KitCommon
/// CM-F3).
fn export_file(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("path").is_some_and(|path| !path.is_null()) {
        return Err(crate::disk::refusal("Exporting to a file by its path"));
    }
    let format = p::req_str(v, "format")?.to_ascii_lowercase();
    let pages = p::str(v, "pages").filter(|pages| !pages.trim().is_empty());
    match format.as_str() {
        "pdf" => {
            if v.get("scale").is_some_and(|scale| !scale.is_null()) {
                return Err(CmdError::Params("`scale` applies to png, not pdf".into()));
            }
            let bytes = pdf_bytes(s, pages)?;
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
            let (png, width, height) = png_bytes(s, page, scale, None)?;
            let mut answer = file_answer("png", "image/png", png)?;
            if let Some(o) = answer.as_object_mut() {
                o.insert("pixelWidth".into(), json!(width));
                o.insert("pixelHeight".into(), json!(height));
            }
            Ok(answer)
        }
        other => Err(CmdError::Params(format!("`format` must be `pdf` or `png`, not `{other}`"))),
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
    let bytes = if copies > 1 {
        let count = s.export_document().1.pages.len();
        let once = match &pages {
            Some(range) => page_range(range, count)?,
            None => (0..count).collect(),
        };
        let indexes: Vec<usize> = (0..copies).flat_map(|_| once.iter().copied()).collect();
        let doc = crate::print::printed(&s.doc);
        kition_doc_pdf::export(doc.as_ref().unwrap_or(&s.doc), &kition_doc_pdf::PdfOptions { pages: Some(indexes), ..Default::default() })
            .map_err(|e| CmdError::Failed(format!("PDF: {e}")))?
    } else {
        pdf_bytes(s, pages.as_deref())?
    };
    file_answer("pdf", "application/pdf", bytes)
}

/// The page (from 0) render target `target` names: `{"id": "page:2"}`, or a paragraph's or
/// table's id (`para:…`, `table:…`) for the page it starts on.
fn render_target(s: &mut Session, target: &Value) -> Option<usize> {
    use kition_doc_doc::{Pos, ids};
    let members = target.as_object().filter(|members| members.len() == 1)?;
    let id = members.get("id")?.as_str()?;
    if let Some(number) = ids::parse_page(id) {
        return Some(number - 1);
    }
    let pos = if let Some(want) = ids::parse_paragraph(id) {
        let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect::<Vec<_>>();
        stories.into_iter().find_map(|story| {
            s.doc
                .para_paths(story)
                .into_iter()
                .map(|path| Pos::new(story, path, 0))
                .find(|pos| s.doc.para_at(pos).is_some_and(|p| p.props.para_id == Some(want)))
        })?
    } else {
        let want = ids::parse_table(id)?;
        let index = s.doc.body.iter().position(|block| matches!(&**block, Block::Table(t) if t.id == Some(want)))?;
        Pos::new(StoryRef::Body, kition_doc_doc::Path(vec![index as u32, 0, 0, 0]), 0)
    };
    s.layout().page_of(&pos)
}

/// `file.render`: one page as a PNG picture for an agent.
fn render_file(s: &mut Session, v: &Value) -> CmdResult {
    let page = match v.get("target").filter(|t| !t.is_null()) {
        Some(target) => {
            let count = s.export_document().1.pages.len();
            match render_target(s, target).filter(|n| *n < count) {
                Some(n) => n,
                None => {
                    return Err(CmdError::Params(format!(
                        "`target` is {target}: a part by its id, as doc_inspect lists it: {{\"id\": \"page:1\"}} to {{\"id\": \"page:{count}\"}}, or a paragraph's or table's id (its page)"
                    )));
                }
            }
        }
        None => caret_page(s),
    };
    let scale = p::f32(v, "scale").unwrap_or(1.0).clamp(0.1, 8.0);
    let max_side = p::u64(v, "maxSize").and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    let (png, width, height) = png_bytes(s, page, scale, max_side)?;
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
                    .map(|(r, c)| json!({"start": p.scalar_of_byte(r.start), "end": p.scalar_of_byte(r.end), "props": c}))
                    .take(50)
                    .collect();
                if !runs.is_empty() {
                    o["runs"] = json!(runs);
                }
                if !p.objects.is_empty() {
                    o["objects"] = serde_json::to_value(&p.objects).unwrap_or(Value::Null);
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
        "parts": parts,
        "selection": {"anchor": pos_json(&s.doc, &s.sel.anchor), "focus": pos_json(&s.doc, &s.sel.focus), "text": s.selected_text()},
        "pages": l.pages.len(),
        "words": s.doc.word_count(),
        "sections": s.doc.sections().iter().map(|(end, sp)| json!({"endBlock": end, "props": sp})).collect::<Vec<_>>(),
        "comments": s.doc.comments.len(),
        "trackChanges": s.doc.settings.track_changes,
        "properties": s.doc.properties,
        "canUndo": s.can_undo(),
        "canRedo": s.can_redo(),
    }))
}

fn paragraph(s: &mut Session, v: &Value) -> CmdResult {
    let path: Vec<u32> = serde_json::from_value(v.get("path").cloned().unwrap_or(json!([0]))).map_err(|e| CmdError::Params(e.to_string()))?;
    let story = super::story_param(s, v);
    let p = s.doc.para(story, &kition_doc_doc::Path(path)).ok_or_else(|| {
        CmdError::Params(
            "file.paragraph: `path` names no paragraph; give a paragraph's path counted from 0, such as [0], or [3, 0, 1, 0] in a table cell".into(),
        )
    })?;
    let resolved = s.doc.styles.resolve_para(&p.props);
    // Runs are counted in Unicode scalar values, as positions are.
    let mut paragraph = serde_json::to_value(p).unwrap_or(Value::Null);
    if let Some(runs) = paragraph.get_mut("runs").and_then(Value::as_array_mut) {
        for (run, (range, _)) in runs.iter_mut().zip(p.run_ranges()) {
            run["len"] = json!(p.scalar_of_byte(range.end).saturating_sub(p.scalar_of_byte(range.start)));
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
