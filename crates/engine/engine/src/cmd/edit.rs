//! Undo, clipboard, find & replace, Go To, Format Painter.

use kdm_model::kition_kit::kdm::UndoScope;
use kition_doc_doc::edit::Fragment;
use kition_doc_doc::{Document, Pos, StoryRef};
use serde_json::{Value, json};

use super::{delete_selection, pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// `edit.undo` and `edit.redo` work in the undo scope their `scope` names, else in that of who
/// runs them (engine rule E14a, KitModel M12a).
const SCOPE_PARAMS: &str = r#"{"scope"?: "person"|"agent"}"#;

fn history_scope(s: &Session, v: &Value) -> Result<UndoScope, CmdError> {
    kdm_model::kition_kit::session::history_scope(v, &s.origin()).map_err(|e| CmdError::Params(e.to_string()))
}

fn has_sel(s: &Session) -> Option<&'static str> {
    if s.sel.is_collapsed() { Some("nothing is selected") } else { None }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access Toolbar", |s, v| {
            let scope = history_scope(s, v)?;
            s.undo_in(scope);
            sel_result(s)
        })
        .params(SCOPE_PARAMS)
        .key("Mod+Z")
        .pure(),
        CommandSpec::new("edit.redo", "Redo", "Quick Access Toolbar", |s, v| {
            let scope = history_scope(s, v)?;
            s.redo_in(scope);
            sel_result(s)
        })
        .params(SCOPE_PARAMS)
        .key("Mod+Y / Mod+Shift+Z")
        // A Mac's menus show Cmd+Shift+Z (both keys redo).
        .mac("Mod+Shift+Z / Mod+Y")
        .pure(),
        CommandSpec::new("edit.cut", "Cut", "Home › Clipboard", cut).key("Mod+X").when(has_sel),
        CommandSpec::new("edit.copy", "Copy", "Home › Clipboard", copy).key("Mod+C").pure(),
        CommandSpec::new("edit.paste", "Paste", "Home › Clipboard", paste).key("Mod+V").params(r#"{"text"?: string}"#),
        CommandSpec::new("edit.pasteText", "Paste: Keep Text Only", "Home › Clipboard › Paste", paste_text)
            .params(r#"{"text"?: string}"#)
            .key("Mod+Shift+Alt+V"),
        CommandSpec::new("edit.pasteMerge", "Paste: Merge Formatting", "Home › Clipboard › Paste", paste_text).params(r#"{"text"?: string}"#),
        CommandSpec::new("edit.clipboardPane", "Clipboard Pane", "Home › Clipboard", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.view.clipboard_pane);
            s.view.clipboard_pane = on;
            Ok(json!({"value": on, "count": s.clip_history.len()}))
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.clipboardItems", "Clipboard Items", "Home › Clipboard › Clipboard Pane", |s, _| Ok(s.clip_history.describe())).pure(),
        CommandSpec::new("edit.pasteClipboardItem", "Paste Clipboard Item", "Home › Clipboard › Clipboard Pane", paste_clip_item)
            .params(r#"{"index": n (0 = newest)}"#)
            .when(has_clips),
        CommandSpec::new("edit.pasteAllClipboard", "Paste All", "Home › Clipboard › Clipboard Pane", paste_all_clips).when(has_clips),
        CommandSpec::new("edit.deleteClipboardItem", "Delete Clipboard Item", "Home › Clipboard › Clipboard Pane", |s, v| {
            let i = clip_index(s, v)?;
            s.clip_history.items.remove(i);
            Ok(s.clip_history.describe())
        })
        .params(r#"{"index": n (0 = newest)}"#)
        .when(has_clips)
        .pure(),
        CommandSpec::new("edit.clearClipboard", "Clear All", "Home › Clipboard › Clipboard Pane", |s, _| {
            s.clip_history.items.clear();
            Ok(s.clip_history.describe())
        })
        .pure(),
        CommandSpec::new("edit.find", "Find", "Home › Editing", find)
            .key("Mod+F")
            .params(r#"{"text": string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool, "backward"?: bool (the match before)} → {count, current (from 1), matches}"#)
            .pure(),
        CommandSpec::new("edit.advancedFind", "Advanced Find", "Home › Editing › Find", advanced_find)
            .params(r#"{"text"?: string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool, "in"?: "main|selection", "highlight"?: bool}"#)
            .pure(),
        CommandSpec::new("edit.replace", "Replace", "Home › Editing", replace).key("Mod+H").params(
            r#"{"text": string, "replacement": string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool, "all"?: bool (every match)} → {count, current, replaced, remaining? (matches that stay as they are: in content that is locked, or more than are replaced at once)}"#,
        ),
        CommandSpec::new("edit.goto", "Go To", "Home › Editing › Find", goto)
            .key("Mod+Alt+G / F5")
            .params(r#"{"page"?: n (from 1), "bookmark"?: string, "paragraph"?: n (file.inspect block index from 0)}"#)
            .pure(),
        CommandSpec::new("edit.formatPainter", "Format Painter", "Home › Clipboard", painter).params(r#"{"sticky"?: bool}"#).pure(),
        CommandSpec::new("edit.copyFormat", "Copy Formatting", "Home › Clipboard", |s, _| {
            painter_pick(s);
            sel_result(s)
        })
        .key("Mod+Shift+C")
        .pure(),
        CommandSpec::new("edit.pasteFormat", "Paste Formatting", "Home › Clipboard", paste_format).key("Mod+Shift+V"),
    ]
}

fn copy(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    if a == b {
        return Ok(json!({"text": ""}));
    }
    let mut f = s.doc.copy_range(&a, &b);
    if s.hides_deletions() {
        // What the page does not show is not copied from it.
        f = f.without_deletions();
    }
    super::paste::remember(s, &mut f);
    s.clipboard_text = f.plain_text();
    s.clip_history.push(&f, &s.clipboard_text);
    // The copy as HTML too, for the system clipboard (other applications keep its formatting);
    // only for the one who copied: the answer goes to them alone.
    let html = copied_html(s, &f);
    s.clipboard = Some(std::sync::Arc::new(f));
    Ok(json!({"text": s.clipboard_text, "html": html}))
}

/// `frag` as an HTML document, with the session document's styles, lists and pictures (the
/// HTML export of `formats`), and the notes it refers to below it, numbered from the first; text
/// copied from a note is not that note. Empty for a copy with no text (a picture alone pastes as
/// the engine's own copy).
pub(crate) fn copied_html(s: &Session, frag: &Fragment) -> String {
    if s.clipboard_text.trim().is_empty() {
        return String::new();
    }
    let mut parts = frag.parts.clone();
    if let StoryRef::Part(copied_from) = s.sel.focus.story {
        parts.remove(&copied_from);
    }
    let doc = kition_doc_doc::Document {
        body: frag.blocks.iter().cloned().map(std::sync::Arc::new).collect(),
        parts,
        styles: s.doc.styles.clone(),
        numbering: s.doc.numbering.clone(),
        media: s.doc.media.clone(),
        settings: s.doc.settings.clone(),
        ..kition_doc_doc::Document::new()
    };
    kition_doc_formats::html::export(&doc)
}

fn cut(s: &mut Session, v: &Value) -> CmdResult {
    let r = copy(s, v)?;
    delete_selection(s)?;
    finish_cut(s);
    Ok(r)
}

/// The clipboard has the passage. Release the stories and range ends it took with it.
pub(super) fn finish_cut(s: &mut Session) {
    let Some(f) = &s.clipboard else { return };
    let caret = (!f.comments.is_empty() && s.sel.is_collapsed()).then(|| s.doc.pos_to_scalars(&s.sel.focus));
    s.doc.release_cut(f);
    if let Some(at) = caret {
        s.sel = Selection::caret(s.doc.pos_from_scalars(at));
    }
}

fn paste(s: &mut Session, v: &Value) -> CmdResult {
    // An explicit text param (from the system clipboard) wins unless it matches our own copy.
    let frag = match (p::str(v, "text"), &s.clipboard) {
        (Some(t), Some(f)) if f.plain_text() == t.replace("\r\n", "\n") => (**f).clone(),
        // A formatted copy such as a picture can have empty plain text. Check it first.
        (Some(""), _) | (None, None) => return Err(CmdError::Failed("the clipboard is empty".into())),
        (Some(t), _) => {
            super::check_text(t, false)?;
            Fragment::from_text(&t.replace("\r\n", "\n"))
        }
        (None, Some(f)) => (**f).clone(),
    };
    super::paste::insert(s, frag)?;
    sel_result(s)
}

/// Most items the Clipboard pane keeps.
pub const CLIP_MAX_ITEMS: usize = 24;
/// A copy bigger than this (estimated) is not collected (it still reaches the clipboard).
const CLIP_ITEM_BYTES: usize = 4 << 20;
/// All collected items together stay under this; the oldest go first.
const CLIP_TOTAL_BYTES: usize = 24 << 20;
/// Characters of preview per item.
const CLIP_PREVIEW_CHARS: usize = 120;

/// One item collected by Copy or Cut.
#[derive(Clone, Debug)]
pub struct ClipItem {
    pub fragment: Fragment,
    /// Its plain text.
    pub text: String,
    /// Rough memory use.
    bytes: usize,
}

impl ClipItem {
    /// One line of the item's text for a list: whitespace runs become one space, objects drop out.
    pub fn preview(&self) -> String {
        let words = self.text.split(|c: char| c.is_whitespace() || c == kition_doc_doc::para::OBJ).filter(|w| !w.is_empty());
        let mut out = String::new();
        let mut n = 0;
        for w in words {
            if !out.is_empty() {
                out.push(' ');
                n += 1;
            }
            for c in w.chars() {
                if n >= CLIP_PREVIEW_CHARS {
                    out.push('…');
                    return out;
                }
                out.push(c);
                n += 1;
            }
        }
        out
    }
}

/// Items collected by Copy and Cut during the session, newest first: the Clipboard pane
/// (Home › Clipboard). At most [`CLIP_MAX_ITEMS`]; oversized copies are skipped.
#[derive(Clone, Debug, Default)]
pub struct ClipHistory {
    items: Vec<ClipItem>,
}

impl ClipHistory {
    pub fn items(&self) -> &[ClipItem] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn push(&mut self, f: &Fragment, text: &str) {
        // Text plus per-paragraph overhead; pictures are references into the document.
        let paras = text.matches('\n').count().saturating_add(f.blocks.len()).saturating_add(f.parts.len()).saturating_add(1);
        let bytes = text.len().saturating_mul(2).saturating_add(paras.saturating_mul(256));
        if bytes > CLIP_ITEM_BYTES || f.blocks.is_empty() {
            return;
        }
        // Copying the same thing again doesn't add a second item.
        if self.items.first().is_some_and(|i| i.text == text && i.fragment == *f) {
            return;
        }
        self.items.insert(0, ClipItem { fragment: f.clone(), text: text.to_string(), bytes });
        self.items.truncate(CLIP_MAX_ITEMS);
        while self.items.len() > 1 && self.items.iter().map(|i| i.bytes).sum::<usize>() > CLIP_TOTAL_BYTES {
            self.items.pop();
        }
    }

    /// The items for agents and the pane, newest first.
    fn describe(&self) -> Value {
        Value::Array(
            self.items
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    json!({
                        "index": i,
                        "preview": it.preview(),
                        "chars": it.text.chars().count(),
                        "objects": it.text.matches(kition_doc_doc::para::OBJ).count(),
                    })
                })
                .collect(),
        )
    }
}

fn has_clips(s: &Session) -> Option<&'static str> {
    if s.clip_history.is_empty() { Some("the Clipboard pane is empty") } else { None }
}

fn clip_index(s: &Session, v: &Value) -> Result<usize, CmdError> {
    let i = p::u64(v, "index").ok_or_else(|| CmdError::Params("`index` (number, 0 = newest) is required".into()))?;
    usize::try_from(i)
        .ok()
        .filter(|i| *i < s.clip_history.len())
        .ok_or_else(|| CmdError::Params(format!("no clipboard item {i} (there are {})", s.clip_history.len())))
}

/// Paste a collected item through the normal paste path. The clipboard itself stays as it was.
fn paste_clip(s: &mut Session, f: Fragment) -> CmdResult {
    let saved = s.clipboard.replace(std::sync::Arc::new(f));
    let r = paste(s, &json!({}));
    s.clipboard = saved;
    r
}

/// The text of the clipboard: the given `text` (the system clipboard's), else the last copy's.
pub(super) fn clip_text(s: &Session, v: &Value) -> Option<String> {
    p::str(v, "text").map(str::to_string).or_else(|| s.clipboard.as_ref().map(|f| f.plain_text()))
}

/// The text of the collected item `index` names.
pub(super) fn clip_item_text(s: &Session, v: &Value) -> Result<String, CmdError> {
    let i = clip_index(s, v)?;
    Ok(s.clip_history.items.get(i).map(|item| item.text.clone()).unwrap_or_default())
}

fn paste_clip_item(s: &mut Session, v: &Value) -> CmdResult {
    let i = clip_index(s, v)?;
    let f = s
        .clip_history
        .items
        .get(i)
        .map(|x| x.fragment.clone())
        .ok_or_else(|| CmdError::Params(format!("no clipboard item {i}; edit.clipboardItems lists them, 0 the newest")))?;
    paste_clip(s, f)
}

/// Every collected item, in the order they were copied (one undo step).
fn paste_all_clips(s: &mut Session, _: &Value) -> CmdResult {
    let all: Vec<Fragment> = s.clip_history.items.iter().rev().map(|x| x.fragment.clone()).collect();
    let mut r = sel_result(s)?;
    for f in all {
        r = paste_clip(s, f)?;
    }
    Ok(r)
}

fn paste_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = clip_text(s, v).unwrap_or_default();
    if text.is_empty() {
        return Err(CmdError::Failed("the clipboard has no text to paste".into()));
    }
    super::type_text(s, &text.replace("\r\n", "\r").replace('\n', "\r"))?;
    sel_result(s)
}

/// All matches of the find state in the current story. Text marked deleted by
/// Track Changes is no longer part of the document, so the search reads each
/// paragraph without it: a match lies within one stretch of live text, and word
/// boundaries and anchors see the neighbouring live text, not the deleted text.
/// Otherwise Replace would find its own deleted text again.
pub(crate) fn search(s: &Session, story: StoryRef) -> Result<Vec<(Pos, Pos)>, CmdError> {
    matches(s, story, &mut |_, _| true).map(|(found, _)| found)
}

/// The most matches of one story that are found at once.
const MOST: usize = 100_000;

/// The matches of the find state in `story` ([`search`]) that `wanted` takes, and how many more of those
/// than [`MOST`] there are.
fn matches(s: &Session, story: StoryRef, wanted: &mut dyn FnMut(&Pos, &Pos) -> bool) -> Result<(Vec<(Pos, Pos)>, usize), CmdError> {
    use regex_automata::{Input, meta, util::syntax};
    let f = &s.find;
    let (mut out, mut more) = (Vec::new(), 0);
    if f.query.is_empty() {
        return Ok((out, more));
    }
    let pat = if f.regex { f.query.clone() } else { regex::escape(&f.query) };
    let build = |pat: &str| {
        meta::Regex::builder()
            .syntax(syntax::Config::new().case_insensitive(!f.match_case))
            .configure(meta::Config::new().nfa_size_limit(Some(1 << 20)))
            .build(pat)
            .map_err(|e| e.to_string())
    };
    // The expression is one by itself before the word boundaries go around it: `cat)|(dog` is none,
    // and between them it would be another.
    let mut re = build(&pat);
    if f.whole_word && re.is_ok() {
        // A comment at the end of an expression with `(?x)` goes on to the end of the line.
        re = build(&format!(r"\b(?:{pat})\b")).or_else(|_| build(&format!("\\b(?:{pat}\n)\\b")));
    }
    let re = re.map_err(|e| {
        CmdError::Params(format!(
            "`text` `{}` is not a regular expression ({e}); write one such as \"colou?r\" or \"[0-9]+\", or leave `regex` off to find the text as it is",
            f.query
        ))
    })?;
    // An object's anchor (U+FFFC: a picture, a shape, an equation) is matched only by a pattern
    // that names it (otherwise `.+` would replace a paragraph's equation with the text).
    let names_objects = f.query.contains('\u{FFFC}') || f.query.to_ascii_lowercase().contains("fffc");
    for path in s.doc.para_paths(story) {
        let Some(p) = s.doc.para(story, &path) else { continue };
        let live = p.searched(true);
        for stretch in live.stretches() {
            for m in re.find_iter(Input::new(&live.text).range(stretch)) {
                if m.is_empty() {
                    continue;
                }
                if !names_objects && live.text.get(m.start()..m.end()).is_some_and(|t| t.contains('\u{FFFC}')) {
                    continue;
                }
                let (a, b) = live.place(m.start(), m.end());
                let (a, b) = (Pos { story, path: path.clone(), off: a }, Pos { story, path: path.clone(), off: b });
                if !wanted(&a, &b) {
                    continue;
                }
                if out.len() == MOST {
                    more += 1;
                } else {
                    out.push((a, b));
                }
            }
        }
    }
    Ok((out, more))
}

fn read_opts(s: &mut Session, v: &Value) {
    // A new search changes what Reading Highlight marks.
    s.find.highlights = None;
    if let Some(t) = p::str(v, "text") {
        s.find.query = t.to_string();
    }
    if let Some(b) = p::bool(v, "matchCase") {
        s.find.match_case = b;
    }
    if let Some(b) = p::bool(v, "wholeWord") {
        s.find.whole_word = b;
    }
    if let Some(b) = p::bool(v, "regex") {
        s.find.regex = b;
    }
    if let Some(t) = p::str(v, "replacement") {
        s.find.replace = t.to_string();
    }
}

/// What `edit.find` and `edit.replace` answer (KitCommon section 3.1): how many matches, the one
/// selected from 1 (`current`; `index` counts it from 0), and where the first 200 are.
fn found(s: &Session, selected: bool) -> Value {
    let count = s.find.results.len();
    let current = if selected && count > 0 { s.find.current + 1 } else { 0 };
    json!({
        "count": count,
        "current": current,
        "index": current.saturating_sub(1),
        "matches": s.find.results.iter().take(200).map(|(a, b)| json!({"start": pos_json(&s.doc, a), "end": pos_json(&s.doc, b)})).collect::<Vec<_>>(),
    })
}

/// `edit.find`: selects a match of `text`. A new search goes to the first match from the
/// selection's start (so typing a longer query keeps the match being typed); the same search
/// again, with its match still selected, goes on to the next one; `backward` to the one before.
fn find(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "text").is_none() {
        read_opts(s, v);
        s.ui_requests.push(json!({"open": "find"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    let before = (s.find.query.clone(), s.find.match_case, s.find.whole_word, s.find.regex);
    let shown = s.find.results.get(s.find.current).cloned();
    read_opts(s, v);
    let (start, end) = s.sel.ordered();
    let again = before == (s.find.query.clone(), s.find.match_case, s.find.whole_word, s.find.regex)
        && shown.as_ref().is_some_and(|(a, b)| *a == start && *b == end);
    let story = s.sel.focus.story;
    s.find.results = search(s, story)?;
    let n = s.find.results.len();
    if n == 0 {
        s.find.current = 0;
        return Ok(found(s, false));
    }
    let idx = if p::bool(v, "backward").unwrap_or(false) {
        s.find.results.iter().rposition(|(_, b)| *b <= start).unwrap_or(n - 1)
    } else if again {
        s.find.results.iter().position(|(a, _)| *a >= end).unwrap_or(0)
    } else {
        s.find.results.iter().position(|(a, _)| *a >= start).unwrap_or(0)
    };
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection { anchor: a, focus: b };
    }
    Ok(found(s, true))
}

/// Find in the classic dialog: every match in the body or the selection, optionally highlighted while you read.
fn advanced_find(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "text").is_none() && v.get("highlight").is_none() {
        s.ui_requests.push(json!({"open": "find"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    read_opts(s, v);
    let within = match p::str(v, "in").unwrap_or("main") {
        "main" => None,
        "selection" if !s.sel.is_collapsed() => Some(s.sel.ordered()),
        "selection" => return Err(CmdError::Params("`in: selection` needs a selection".into())),
        other => return Err(CmdError::Params(format!("`in` is main or selection, not `{other}`"))),
    };
    let story = within.as_ref().map(|(a, _)| a.story).unwrap_or(StoryRef::Body);
    let mut found = search(s, story)?;
    if let Some((a, b)) = &within {
        found.retain(|(x, y)| x >= a && y <= b);
    }
    if let Some(h) = p::bool(v, "highlight") {
        s.find.highlight = h;
        s.find.highlights = None;
    }
    let n = found.len();
    let matches: Vec<Value> = found.iter().take(200).map(|(a, b)| json!({"start": pos_json(&s.doc, a), "end": pos_json(&s.doc, b)})).collect();
    s.find.current = 0;
    s.find.results = found;
    Ok(json!({"count": n, "matches": matches, "highlight": s.find.highlight}))
}

fn step(s: &mut Session, dir: i64) -> CmdResult {
    let story = s.sel.focus.story;
    s.find.results = search(s, story)?;
    let n = s.find.results.len();
    if n == 0 {
        return Err(CmdError::Failed("no matches".into()));
    }
    let caret = if dir > 0 { s.sel.ordered().1 } else { s.sel.ordered().0 };
    let idx = if dir > 0 {
        s.find.results.iter().position(|(a, _)| *a >= caret).unwrap_or(0)
    } else {
        s.find.results.iter().rposition(|(_, b)| *b <= caret).unwrap_or(n - 1)
    };
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection { anchor: a, focus: b };
    }
    Ok(json!({"index": idx, "count": n}))
}

/// `edit.replace`: replaces the selected match and goes on to the next (with `all`, every match).
/// An agent's replaces what it names ([`replace_named`]).
fn replace(s: &mut Session, v: &Value) -> CmdResult {
    if s.undo_scope() != UndoScope::Person {
        return replace_named(s, v);
    }
    read_opts(s, v);
    if p::bool(v, "all").unwrap_or(false) {
        return replace_every(s);
    }
    let story = s.sel.focus.story;
    let results = search(s, story)?;
    let (a, b) = s.sel.ordered();
    // Replace the current match if selected, then move to the next.
    let mut replaced = 0;
    if results.iter().any(|(x, y)| *x == a && *y == b) {
        let with = s.find.replace.clone();
        super::replace_text(s, &with)?;
        replaced = 1;
    }
    let moved = step(s, 1).is_ok();
    let mut answer = found(s, moved);
    answer["replaced"] = json!(replaced);
    answer["remaining"] = json!(s.find.results.len());
    Ok(answer)
}

/// `edit.replace` for an agent, which has no match selected to go on from: the one match there is, or
/// with `all` every one, in what the step's `on` names ([`Session::act_on_named`]) or, without it, in
/// the story (`all`: [`replace_every`]). Without a match, or with several and no `all`, nothing is
/// replaced and the error says where they are.
fn replace_named(s: &mut Session, v: &Value) -> CmdResult {
    read_opts(s, v);
    let all = p::bool(v, "all").unwrap_or(false);
    if all && !s.named {
        return replace_every(s);
    }
    let story = s.sel.focus.story;
    let paragraphs = if s.named { std::mem::take(&mut s.named_paragraphs) } else { Vec::new() };
    let (a, b) = s.sel.ordered();
    let named = |x: &Pos, y: &Pos| match paragraphs.as_slice() {
        _ if !s.named => true,
        [] => *x >= a && *y <= b,
        // A match is in one paragraph.
        all => all.binary_search_by(|at| (at.story, &at.path).cmp(&(x.story, &x.path))).is_ok(),
    };
    // With `all`, those in content that is locked stay, and are counted.
    let (closed, mut locked) = (if all { locked_in(&s.doc, &[story]) } else { Vec::new() }, 0);
    let (mut results, more) = matches(s, story, &mut |x, y| named(x, y) && !is_locked(&closed, x, y, &mut locked))?;
    let place = if s.named {
        "what `on` names"
    } else if story == StoryRef::Body {
        "the body"
    } else {
        "this header, footer or note"
    };
    let text = s.find.query.clone();
    if results.is_empty() && !all {
        return Err(CmdError::Failed(format!(
            "edit.replace: {text:?} is not in {place}; the text is as doc_inspect reads it, and a header's, footer's or note's is found with one of its paragraphs in `on`"
        )));
    }
    if results.len() > 1 && !all {
        const SHOWN: usize = 10;
        let places: Vec<String> = results
            .iter()
            .take(SHOWN)
            .filter_map(|(x, y)| {
                let para = s.doc.para_at(x)?;
                let id = kition_doc_doc::ids::paragraph(para.props.para_id?);
                Some(format!("{{\"para\": \"{id}\", \"start\": {}, \"end\": {}}}", para.scalar_of_byte(x.off), para.scalar_of_byte(y.off)))
            })
            .collect();
        let more = if results.len() > places.len() { ", …" } else { "" };
        return Err(CmdError::Failed(format!(
            "edit.replace: {text:?} is {} times in {place}: {}{more}. Give the one you mean as the step's `on`, or `all: true` for every one",
            results.len(),
            places.join(", ")
        )));
    }
    if !all && let Some((a, b)) = results.pop() {
        // As the match a person has selected is replaced: a line break makes a paragraph.
        s.sel = Selection { anchor: a, focus: b };
        let with = s.find.replace.clone();
        super::replace_text(s, &with)?;
        s.find.results = search(s, story)?;
        s.find.current = 0;
        let mut answer = found(s, false);
        answer["replaced"] = json!(1);
        return Ok(answer);
    }
    replace_matches(s, results, locked, more)
}

/// The content controls of `stories` whose content is locked.
fn locked_in(doc: &Document, stories: &[StoryRef]) -> Vec<super::forms::Place> {
    let controls = stories.iter().flat_map(|story| super::forms::controls_in(doc, *story));
    controls.filter(|c| c.control.read_only).map(|c| c.place).collect()
}

/// Whether some of `a`..`b` is in one of the `closed` controls, which is counted.
fn is_locked(closed: &[super::forms::Place], a: &Pos, b: &Pos, count: &mut usize) -> bool {
    let locked = closed.iter().any(|place| place.has_some_of(a, b));
    *count += usize::from(locked);
    locked
}

/// Replaces every match of the search in the whole document, wherever the caret is: in the text, its
/// notes, headers, footers and text boxes, but not in the comments, which are what people said of it,
/// nor in what no page shows. With the caret in a comment, in that comment alone.
fn replace_every(s: &mut Session) -> CmdResult {
    let story = s.sel.focus.story;
    let comment = |id: u32| s.doc.parts.get(&id).is_some_and(|part| part.kind == kition_doc_doc::PartKind::Comment);
    let is_comment = |story: &StoryRef| matches!(story, StoryRef::Part(id) if comment(*id));
    let mut stories = if is_comment(&story) { vec![story] } else { s.doc.stories_on_pages() };
    stories.retain(|other| *other == story || !is_comment(other));
    // They are replaced from the last to the first: the caret ends in its own story.
    stories.sort_by_key(|other| *other != story);
    let (closed, mut locked) = (locked_in(&s.doc, &stories), 0);
    let (mut results, mut more) = (Vec::new(), 0);
    for story in stories {
        let (found, others) = matches(s, story, &mut |x, y| !is_locked(&closed, x, y, &mut locked))?;
        results.extend(found);
        more += others;
    }
    replace_matches(s, results, locked, more)
}

/// Replaces `results`, matches of the search, those of each story in order. Others stay: `locked` of them
/// are in a control whose content is locked, and there are `more` than are replaced at once.
fn replace_matches(s: &mut Session, results: Vec<(Pos, Pos)>, locked: usize, more: usize) -> CmdResult {
    let story = s.sel.focus.story;
    let with = s.find.replace.clone();
    super::check_text(&with, true)?;
    let n = results.len();
    // Single Replace interprets paragraph and manual breaks as edits, not literal characters.
    let type_each = s.doc.settings.track_changes || with.contains(['\r', '\u{2029}', '\u{000B}']);
    // The formatting chosen for what is typed next is not that of the matches. It is there again
    // where the caret stays: a match typed over in its story takes that along.
    let moves = type_each && results.iter().any(|(a, _)| a.story == story);
    let (sel, pending) = (s.sel.clone(), s.pending.take());
    // Replace from the end so earlier positions stay valid.
    for (a, b) in results.into_iter().rev() {
        if type_each {
            s.sel = Selection { anchor: a, focus: b };
            super::replace_text(s, &with)?;
            continue;
        }
        let props = super::replacing_props(s, &a, &b);
        let letter = super::replaced_drop_cap(s, &a, &b);
        s.doc.delete_range(&a, &b)?;
        let end = s.doc.insert_text(&a, &with, &props)?;
        super::forms::has_words(&mut s.doc, &a, &end);
        super::dress_drop_cap(s, &a, letter)?;
    }
    if !moves {
        (s.sel, s.pending) = (sel, pending);
    }
    s.status = if s.named {
        format!("All done. We made {n} replacements there; the rest of the document was not searched.")
    } else {
        format!("All done. We made {n} replacements.")
    };
    if locked > 0 {
        s.status.push_str(&format!(" {locked} more are in content that is locked, and stay as they are."));
    }
    if more > 0 {
        s.status.push_str(&format!(" There are {more} more: replace all again."));
    }
    s.find.results = search(s, story)?;
    s.find.current = 0;
    let mut answer = found(s, false);
    answer["replaced"] = json!(n);
    if locked + more > 0 {
        answer["remaining"] = json!(locked + more);
    }
    Ok(answer)
}

fn goto(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(pg) = p::u64(v, "page") {
        let l = s.layout();
        let idx = (pg.max(1) as usize - 1).min(l.pages.len().saturating_sub(1));
        let target = l.pages.get(idx).and_then(|page| {
            page.items.iter().find_map(|it| match it {
                kition_doc_layout::Placed::Lines { story, path, para, l0, .. } if *story == StoryRef::Body => {
                    para.lines.get(*l0).map(|ln| Pos { story: *story, path: path.clone(), off: ln.start })
                }
                _ => None,
            })
        });
        if let Some(t) = target {
            s.sel = Selection::caret(t);
            s.page_hint = idx;
        }
        s.ui_requests.push(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    if let Some(name) = p::str(v, "bookmark") {
        let bm = s.doc.bookmarks().into_iter().find(|(n, _)| n == name).ok_or_else(|| CmdError::Failed(format!("no bookmark `{name}`")))?;
        s.sel = Selection::caret(bm.1);
        return sel_result(s);
    }
    // The index `file.inspect` gives a body block (from 0), so an agent goes where it looked.
    if let Some(n) = p::u64(v, "paragraph") {
        let blocks = s.doc.body.len();
        let path = u32::try_from(n)
            .ok()
            .filter(|&i| (i as usize) < blocks)
            .and_then(|i| s.doc.para_paths(StoryRef::Body).into_iter().find(|path| path.0.first() == Some(&i)))
            .ok_or_else(|| CmdError::Params(format!("no paragraph {n}: the body has blocks 0 to {}", blocks.saturating_sub(1))))?;
        s.sel = Selection::caret(Pos { story: StoryRef::Body, path, off: 0 });
        return sel_result(s);
    }
    s.ui_requests.push(json!({"open": "goto"}));
    sel_result(s)
}

fn painter_pick(s: &mut Session) {
    let f = s.sel.ordered().0;
    let chr = s.doc.para_at(&f).map(|p| p.props_of_text(f.off)).unwrap_or_default();
    let para = s.doc.para_at(&f).map(|p| p.props.clone()).unwrap_or_default();
    s.painter = Some((chr, para, false));
}

fn painter(s: &mut Session, v: &Value) -> CmdResult {
    if s.painter.is_some() {
        s.painter = None;
        return Ok(json!({"active": false}));
    }
    painter_pick(s);
    if let Some((_, _, sticky)) = s.painter.as_mut() {
        *sticky = p::bool(v, "sticky").unwrap_or(false);
    }
    Ok(json!({"active": true}))
}

/// Apply the format painter's formatting to the selection.
fn paste_format(s: &mut Session, _: &Value) -> CmdResult {
    let Some((chr, para, sticky)) = s.painter.clone() else { return Err(CmdError::Failed("no formatting copied".into())) };
    let (a, b) = s.sel.ordered();
    if a == b {
        // No selection: apply paragraph formatting (and word formatting).
        let f = s.sel.focus.clone();
        if let Some(pp) = s.doc.para_at(&f) {
            let (x, y) = pp.word_at(f.off);
            s.doc.format_range(&Pos { off: x, ..f.clone() }, &Pos { off: y, ..f.clone() }, &|c| *c = chr.cleared().overlaid(&chr))?;
        }
        s.doc.format_paragraphs(&a, &b, &|p| *p = para.clone())?;
    } else {
        s.doc.format_range(&a, &b, &|c| {
            let link = c.link.clone();
            *c = c.cleared().overlaid(&chr);
            c.link = link;
        })?;
        if a.path != b.path || a.off == 0 {
            s.doc.format_paragraphs(&a, &b, &|p| *p = para.clone())?;
        }
    }
    if !sticky {
        s.painter = None;
    }
    sel_result(s)
}
