//! Review tab: comments, track changes, word count, spelling (via the proofing hook).

use kdm_model::kition_kit::comments::{self as kition_comments, COMMENT, Caller, Role, THREAD, author_of, comment_id, thread_id};
use kdm_model::kition_kit::kdm::{Origin, OriginKind};
use kition_doc_doc::para::InlineObject;
use kition_doc_doc::{Block, Comment, Paragraph, PartKind, Pos, RevisionKind, StoryRef, para_block};
use serde_json::{Value, json};

use super::{fmt_revisions, now_iso, pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        // Comment threads (KitCommon 1.0 section 3, kept as KitModel M23's threads): one set of
        // commands, for the editor's comments panel, the Review tab and agents alike.
        CommandSpec::new("comment.add", "New Comment", "Review › Comments", add_thread).key("Mod+Alt+M").params(
            r#"{"body": string, "anchor"?: object (where: default the selection, or the word at the caret), "author"?: string (principal id), "name"?: string, "created"?: string (ISO 8601 UTC), "mentions"?: [{person, name, start, length}] (UTF-16 units of body), "suggest"?: {text} (the anchored text becomes text)} → {id (`thread:<id>`), comment (`comment:<id>`)}"#,
        ),
        CommandSpec::new("comment.reply", "Reply", "Review › Comments", reply_thread).params(
            r#"{"id": string (the thread: `thread:<id>`), "body": string, "author"?: string, "name"?: string, "created"?: string, "mentions"?: [{person, name, start, length}]} → {id (`thread:<id>`), comment (`comment:<id>`)}"#,
        ),
        CommandSpec::new("comment.edit", "Edit Comment", "Review › Comments", edit_comment)
            .params(r#"{"id": string (the thread: `thread:<id>`), "comment"?: string (one of its comments: `comment:<id>`; default its first), "body": string, "mentions"?: [{person, name, start, length}] (replaces the comment's; without it, none)}"#),
        CommandSpec::new("comment.accept", "Accept Suggestion", "Review › Comments", accept_suggestion)
            .params(r#"{"id"?: string (the thread; default the one the selection is in)}"#),
        CommandSpec::new("comment.reject", "Reject Suggestion", "Review › Comments", reject_suggestion)
            .params(r#"{"id"?: string (the thread; default the one the selection is in)}"#),
        CommandSpec::new("comment.resolve", "Resolve", "Review › Comments", resolve_thread)
            .params(r#"{"id"?: string (the thread; default the one the selection is in), "resolved"?: bool (default true; false reopens)}"#),
        CommandSpec::new("comment.delete", "Delete Comment", "Review › Comments", delete_from_thread).params(
            r#"{"id"?: string (the thread; default the one the selection is in), "comment"?: string (one reply: `comment:<id>`; absent: the whole thread), "all"?: bool (every thread)}"#,
        ),
        CommandSpec::new("comment.move", "Move Comment", "Comments", move_thread).params(r#"{"id": string, "anchor": object}"#),
        CommandSpec::new("comment.list", "Comment Threads", "Comments", threads)
            .params(r#"{"resolved"?: bool, "author"?: string} → [{id (`thread:<id>`), anchor: {ids, field, range, page, quote}, resolved, orphaned?, comments: [{id (`comment:<id>`), author, name, body, created, mentions?, suggest?: {text, quote, outcome?}}]}]"#)
            .pure(),
        CommandSpec::new("comment.goto", "Go to Comment", "Comments", goto_thread).params(r#"{"id": string}"#).pure(),
        CommandSpec::new("comment.next", "Next", "Review › Comments", |s, v| nav_comment(s, v, 1)).params(r#"{"id"?: string}"#).pure(),
        CommandSpec::new("comment.previous", "Previous", "Review › Comments", |s, v| nav_comment(s, v, -1)).params(r#"{"id"?: string}"#).pure(),
        CommandSpec::new("view.comments", "Show Comments", "Review › Comments", |s, v| {
            s.view.comments_pane = p::bool(v, "value").unwrap_or(!s.view.comments_pane);
            Ok(json!({"value": s.view.comments_pane}))
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("change.track", "Track Changes", "Review › Tracking", |s, v| {
            s.doc.settings.track_changes = p::bool(v, "value").unwrap_or(!s.doc.settings.track_changes);
            Ok(json!({"value": s.doc.settings.track_changes}))
        })
        .params(r#"{"value"?: bool (omit to toggle)}"#)
        .key("Mod+Shift+E"),
        CommandSpec::new("change.acceptAll", "Accept All Changes", "Review › Changes", |s, _| resolve_all(s, true)),
        CommandSpec::new("change.rejectAll", "Reject All Changes", "Review › Changes", |s, _| resolve_all(s, false)),
        CommandSpec::new("change.accept", "Accept", "Review › Changes", |s, _| resolve_sel(s, true)),
        CommandSpec::new("change.reject", "Reject", "Review › Changes", |s, _| resolve_sel(s, false)),
        CommandSpec::new("change.next", "Next Change", "Review › Changes", |s, _| nav_change(s, 1)).pure(),
        CommandSpec::new("change.previous", "Previous Change", "Review › Changes", |s, _| nav_change(s, -1)).pure(),
        CommandSpec::new("change.markup", "Display for Review", "Review › Tracking", |s, v| {
            s.view.show_markup = p::str(v, "value").map(|m| m != "noMarkup" && m != "original").unwrap_or(!s.view.show_markup);
            // Without markup, deletions leave the layout.
            s.relayout();
            Ok(json!({"showMarkup": s.view.show_markup}))
        })
        .pure(),
        CommandSpec::new("change.options", "Track Changes Options", "Review › Tracking", tracking_options)
            .params(
                r##"{"showComments"?: bool, "ink"?: bool, "insertionsDeletions"?: bool, "formatting"?: bool, "balloons"?: "revisions|inline|commentsAndFormatting", "insertMark"?: "underline|doubleUnderline|bold|italic|strikethrough|colorOnly|none", "insertColor"?: {"auto": true} (the author's) | {"rgb": "#RRGGBB"}, "deleteMark"?: "strikethrough|doubleStrikethrough|hidden|caret|hash|underline|colorOnly", "deleteColor"?: {"auto": true} (the author's) | {"rgb": "#RRGGBB"}, "changedLines"?: "outside|left|right|none", "changedLinesColor"?: {"auto": true} | {"rgb": "#RRGGBB"}, "trackFormatting"?: bool} → the options (omit all to read them)"##,
            )
            .pure(),
        CommandSpec::new("file.wordCount", "Word Count", "Review › Proofing", word_count).params(r#"{"includeTextBoxes"?: bool}"#).pure(),
        CommandSpec::new("change.list", "Reviewing Pane", "Review › Tracking", list_changes).pure(),
        CommandSpec::new("spelling.check", "Spelling & Grammar", "Review › Proofing", next_issue).key("F7").pure(),
        CommandSpec::new("spelling.issues", "Proofing Issues", "Review › Proofing", all_issues).pure(),
        CommandSpec::new("spelling.suggestions", "Spelling Suggestions", "Review › Proofing", suggestions).params(r#"{"pos"?: Pos}"#).pure(),
        CommandSpec::new("spelling.addToDictionary", "Add to Dictionary", "Review › Proofing", |s, v| {
            let w = match p::str(v, "word") {
                Some(w) => w.to_string(),
                None => issue_at(s, &s.sel.focus.clone())
                    .map(|(a, b, _)| s.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off).map(str::to_string)).unwrap_or_default())
                    .unwrap_or_default(),
            };
            if w.is_empty() {
                return Err(CmdError::Params("spelling.addToDictionary: no word to add: give `word`, such as \"Kition\", or put the caret on a word marked misspelled".into()));
            }
            kition_doc_proof::add_word(&w);
            s.relayout();
            Ok(json!({"added": w}))
        })
        .params(r#"{"word"?: string}"#)
        .pure(),
        CommandSpec::new("spelling.ignoreAll", "Ignore All", "Review › Proofing", |s, v| {
            let w = match p::str(v, "word") {
                Some(w) => w.to_string(),
                None => issue_at(s, &s.sel.focus.clone())
                    .map(|(a, b, _)| s.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off).map(str::to_string)).unwrap_or_default())
                    .unwrap_or_default(),
            };
            kition_doc_proof::add_word(&w);
            s.relayout();
            Ok(json!({"ignored": w}))
        })
        .pure(),
        CommandSpec::new("spelling.applySuggestion", "Change", "Review › Proofing", |s, v| {
            let text = p::req_str(v, "text")?.to_string();
            let at = s.sel.focus.clone();
            if let Some((a, b, _)) = issue_at(s, &at) {
                s.sel = Selection { anchor: a, focus: b };
            }
            super::type_text(s, &text)?;
            sel_result(s)
        })
        .params(r#"{"text": string}"#),
        CommandSpec::new("spelling.proofing", "Check Spelling as You Type", "File › Options › Proofing", |s, v| {
            s.view.proofing = p::bool(v, "value").unwrap_or(!s.view.proofing);
            Ok(json!({"value": s.view.proofing}))
        })
        .pure(),
        CommandSpec::new("spelling.thesaurus", "Thesaurus", "Review › Proofing", thesaurus).key("Shift+F7").pure(),
    ]
}

/// The range a new comment goes on: the selection, or the word at the caret.
fn selection_range(s: &Session) -> (Pos, Pos) {
    let (a, b) = s.sel.ordered();
    if a != b {
        return (a, b);
    }
    // Comment on the word at the caret.
    match s.doc.para_at(&a) {
        Some(para) if !para.is_empty() => {
            let (x, y) = para.word_at(a.off);
            let y = para.text.get(x..y).map(|w| x + w.trim_end().len()).unwrap_or(y);
            (Pos { off: x, ..a.clone() }, Pos { off: y, ..a })
        }
        _ => (a.clone(), a),
    }
}

/// A comment's text as its part's paragraphs: each line one paragraph.
fn comment_blocks(text: &str) -> Vec<std::sync::Arc<kition_doc_doc::Block>> {
    text.split('\n').take(10_000).map(|l| para_block(Paragraph::with_text(l.trim_end_matches('\r'), Default::default()))).collect()
}

/// What one character or inline object of a paragraph reads as in its plain text, with where it is.
struct Unit {
    at: usize,
    len: usize,
    text: String,
}

fn units(p: &Paragraph) -> Vec<Unit> {
    let mut out = Vec::new();
    let mut k = 0;
    for (at, c) in p.text.char_indices() {
        let text = if c == kition_doc_doc::para::OBJ {
            let t = p.objects.get(k).map(|o| o.plain_text().to_owned()).unwrap_or_default();
            k += 1;
            t
        } else {
            c.to_string()
        };
        out.push(Unit { at, len: c.len_utf8(), text });
    }
    out
}

/// `p` changed to read `line`: the characters and objects at its start and its end that `line`
/// still reads keep their formatting; only what lies between is replaced, the new text in the
/// formatting of the character before it (or after it, at the paragraph's start).
fn edit_paragraph(p: &Paragraph, line: &str) -> Paragraph {
    let units = units(p);
    let mut head = 0;
    let mut used = 0;
    while let Some(u) = units.get(head) {
        if !line[used..].starts_with(u.text.as_str()) {
            break;
        }
        used += u.text.len();
        head += 1;
    }
    let mut tail = units.len();
    let mut left = line.len();
    while tail > head {
        let Some(u) = units.get(tail - 1) else { break };
        if left < used + u.text.len() || !line[..left].ends_with(u.text.as_str()) {
            break;
        }
        left -= u.text.len();
        tail -= 1;
    }
    let from = units.get(head).map_or(p.text.len(), |u| u.at);
    let to = units.get(tail.saturating_sub(1)).filter(|_| tail > head).map_or(from, |u| u.at + u.len);
    let props = if from > 0 {
        p.props_of_char(p.text[..from].char_indices().next_back().map_or(0, |(i, _)| i)).clone()
    } else if !p.text.is_empty() {
        p.props_of_char(0).clone()
    } else {
        Default::default()
    };
    let mut out = p.clone();
    let middle = line.get(used..left).unwrap_or("");
    if to > from {
        let _ = out.delete(from, to);
    }
    if !middle.is_empty() {
        let _ = out.insert_text(from, middle, &props);
    }
    out
}

/// A comment's text `blocks` changed to read `text` (each line a paragraph): the paragraphs whose
/// text is unchanged stay as they are, formatting, links and pictures and all; a changed one keeps
/// what it still reads at its start and end; only new lines are new paragraphs. `None` when the
/// text reads `text` already.
fn edited_blocks(blocks: &[std::sync::Arc<kition_doc_doc::Block>], text: &str) -> Option<Vec<std::sync::Arc<kition_doc_doc::Block>>> {
    let lines: Vec<&str> = text.split('\n').take(10_000).map(|l| l.trim_end_matches('\r')).collect();
    let paras: Vec<Option<&Paragraph>> = blocks.iter().map(|b| b.as_para()).collect();
    let reads = |i: usize, line: &str| paras.get(i).copied().flatten().is_some_and(|p| p.plain_text() == line);
    if paras.len() == lines.len() && lines.iter().enumerate().all(|(i, l)| reads(i, l)) {
        return None;
    }
    // The lines that still read as the paragraphs at the start and at the end.
    let mut head = 0;
    while head < lines.len() && head < blocks.len() && reads(head, lines[head]) {
        head += 1;
    }
    let mut tail = 0;
    while tail < lines.len() - head && tail < blocks.len() - head && reads(blocks.len() - 1 - tail, lines[lines.len() - 1 - tail]) {
        tail += 1;
    }
    let mut out: Vec<std::sync::Arc<kition_doc_doc::Block>> = blocks[..head].to_vec();
    let (old, new) = (head..blocks.len() - tail, &lines[head..lines.len() - tail]);
    let mut last: Option<&Paragraph> = None;
    for (k, line) in new.iter().enumerate() {
        let i = old.start + k;
        match paras.get(i).copied().flatten().filter(|_| old.contains(&i)) {
            Some(p) => {
                out.push(para_block(edit_paragraph(p, line)));
                last = Some(p);
            }
            None => {
                // A new paragraph like the one before it.
                let props = last.and_then(|p| p.text.char_indices().next_back().map(|(i, _)| p.props_of_char(i).clone())).unwrap_or_default();
                let mut p = Paragraph::with_text(line, props);
                if let Some(before) = last {
                    p.props = before.props.clone();
                    p.props.para_id = None;
                }
                out.push(para_block(p));
            }
        }
    }
    out.extend(blocks[blocks.len() - tail..].iter().cloned());
    Some(out)
}

/// Refuses `at` as a comment's place when it is in the text of a comment.
fn outside_comments(s: &Session, at: &Pos) -> Result<(), CmdError> {
    match at.story {
        StoryRef::Part(part) if s.doc.parts.get(&part).is_some_and(|part| part.kind == PartKind::Comment) => {
            Err(CmdError::Params("a comment is on the document's text, not on a comment's: answer a comment with comment.reply".into()))
        }
        _ => Ok(()),
    }
}

/// A new comment by `who` (shown name, principal id, time), the first of a thread on `a`..`b`
/// (`range`), or a reply to `parent`.
fn insert_comment(
    s: &mut Session,
    text: &str,
    who: (String, String, String),
    range: Option<(Pos, Pos)>,
    parent: Option<u32>,
) -> Result<u32, CmdError> {
    let part = s.doc.add_part(PartKind::Comment, comment_blocks(text));
    let id = s.doc.comments.keys().next_back().map(|k| k + 1).unwrap_or(0);
    let (name, author, created) = who;
    let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).collect();
    // `created` is a UTC time (`w16cex:dateUtc`); the comment's own date is the writer's local time.
    let date = super::local_time(&created);
    // Among the document's people as a person without an account, unless the file lists them
    // with one (a comment without a name names no one).
    let in_people = !name.is_empty()
        && s.doc.passthrough.get(kition_doc_docx::PEOPLE_PART).is_none_or(|b| kition_doc_docx::people_accounts(b).get(&name) != Some(&true));
    let comment = Comment {
        author: name,
        author_id: author,
        initials,
        date,
        date_utc: created,
        parent,
        resolved: false,
        part,
        in_people,
        ..Default::default()
    };
    s.doc.comments.insert(id, comment);
    if let Some((a, b)) = range {
        outside_comments(s, &a)?;
        let props = Default::default();
        s.doc.insert_object(&b, InlineObject::CommentEnd { id }, &props)?;
        s.doc.insert_object(&a, InlineObject::CommentStart { id }, &props)?;
    }
    Ok(id)
}

/// The comment the selection is in: the innermost one whose range overlaps the selection's part
/// in the focus paragraph (a caret at the range's end is in it, one before its first character is
/// not). None when the selection is in no comment (not the paragraph's first comment, wherever the
/// caret is): what Delete and Resolve act on without an `id`.
pub fn comment_at_caret(s: &Session) -> Option<u32> {
    let (a, b) = s.sel.ordered();
    // A range across paragraphs holds a caret in any of them, between its two ends.
    let across = comment_ends(s)
        .into_iter()
        .filter_map(|(id, ends)| match ends {
            (Some(start), Some(end)) if start.path != end.path && start.story == b.story && end.story == b.story => Some((id, start, end)),
            _ => None,
        })
        .filter(|(_, start, end)| *start < b && a <= *end)
        .max_by(|x, y| x.1.cmp(&y.1));
    let p = s.doc.para_at(&b)?;
    let from = if a.story == b.story && a.path == b.path { a.off } else { 0 };
    let to = b.off;
    // Each comment's range in this paragraph: from its start marker (or the start), to its end
    // marker (or the end).
    let mut ranges: Vec<(u32, usize, usize)> = Vec::new();
    for off in p.object_offsets() {
        match p.object_at(off) {
            Some(InlineObject::CommentStart { id }) => ranges.push((*id, off, p.len())),
            Some(InlineObject::CommentEnd { id }) => match ranges.iter_mut().rev().find(|(r, _, end)| r == id && *end == p.len()) {
                Some(range) => range.2 = off,
                None => ranges.push((*id, 0, off)),
            },
            _ => {}
        }
    }
    // The innermost: one with an end in this paragraph, else one running across it.
    ranges
        .into_iter()
        .filter(|(_, start, end)| *start < to && from <= *end)
        .max_by_key(|(_, start, _)| *start)
        .map(|(id, _, _)| id)
        .or(across.map(|(id, _, _)| id))
}

/// Takes the range markers of comments `ids` out of the content (body, notes, headers, text boxes).
fn remove_anchors(s: &mut Session, ids: &[u32]) -> Result<(), CmdError> {
    let mut stories = vec![StoryRef::Body];
    stories.extend(s.doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)));
    for story in stories {
        for path in s.doc.para_paths(story) {
            let offs: Vec<usize> = s
                .doc
                .para(story, &path)
                .map(|p| {
                    p.object_offsets()
                        .into_iter()
                        .filter(|o| matches!(p.object_at(*o), Some(InlineObject::CommentStart { id }) | Some(InlineObject::CommentEnd { id }) if ids.contains(id)))
                        .collect()
                })
                .unwrap_or_default();
            if offs.is_empty() {
                continue;
            }
            let para = s.doc.para_mut(story, &path)?;
            for o in offs.into_iter().rev() {
                para.delete(o, o + kition_doc_doc::para::OBJ.len_utf8())?;
            }
        }
    }
    Ok(())
}

/// Removes comments `ids` (their range markers and their text).
fn remove_comments(s: &mut Session, ids: &[u32]) -> Result<(), CmdError> {
    remove_anchors(s, ids)?;
    for id in ids {
        if let Some(c) = s.doc.comments.remove(id) {
            s.doc.parts.remove(&c.part);
        }
    }
    s.clamp_selection();
    Ok(())
}

/// What one edit's blocks hold of a comment's range: its start, its end, and both side by side
/// with nothing between (its text all gone).
#[derive(Default, Clone, Copy)]
struct Seen {
    start: bool,
    end: bool,
    empty: bool,
}

/// The comment markers of `blocks` (tables descended), by comment.
fn seen_in<'a>(blocks: impl Iterator<Item = &'a kition_doc_doc::Block>, out: &mut std::collections::HashMap<u32, Seen>) {
    fn para(p: &Paragraph, out: &mut std::collections::HashMap<u32, Seen>) {
        if !p.objects.iter().any(InlineObject::is_comment_marker) {
            return;
        }
        let mut here: std::collections::HashMap<u32, (Option<usize>, Option<usize>)> = std::collections::HashMap::new();
        for off in p.object_offsets() {
            match p.object_at(off) {
                Some(InlineObject::CommentStart { id }) => here.entry(*id).or_default().0 = Some(off),
                Some(InlineObject::CommentEnd { id }) => here.entry(*id).or_default().1 = Some(off),
                _ => {}
            }
        }
        for (id, (a, b)) in here {
            let seen = out.entry(id).or_default();
            seen.start |= a.is_some();
            seen.end |= b.is_some();
            if let (Some(a), Some(b)) = (a, b) {
                seen.empty |= p.only_comment_markers(a.min(b), a.max(b));
            }
        }
    }
    fn block(b: &kition_doc_doc::Block, out: &mut std::collections::HashMap<u32, Seen>, depth: usize) {
        match b {
            kition_doc_doc::Block::Para(p) => para(p, out),
            kition_doc_doc::Block::Table(t) if depth < kition_doc_doc::MAX_TABLE_DEPTH => {
                for cell in t.rows.iter().flat_map(|r| r.cells.iter()) {
                    for b in &cell.blocks {
                        block(b, out, depth + 1);
                    }
                }
            }
            kition_doc_doc::Block::Table(_) => {}
        }
    }
    for b in blocks {
        block(b, out, 0);
    }
}

/// The blocks of the content (body, notes, headers, text boxes) of `doc`, as shared pointers.
fn content_blocks(doc: &kition_doc_doc::Document) -> impl Iterator<Item = &std::sync::Arc<kition_doc_doc::Block>> {
    doc.body.iter().chain(doc.parts.values().filter(|p| p.kind != PartKind::Comment).flat_map(|p| p.blocks.iter()))
}

/// Whether command `id` accepts or rejects tracked changes.
pub(crate) fn decides_a_change(id: &str) -> bool {
    matches!(id, "change.accept" | "change.acceptAll" | "change.reject" | "change.rejectAll")
}

/// After an edit that is no comment command, comments follow what happened to their text: a
/// thread whose text a person's edit deleted whole (its markers now side by side, or both gone) is
/// deleted with its replies, in the edit's own undo step, and one whose text an agent, a host or an
/// extension deleted, or that went with a tracked change accepted or rejected (`decided`), stays without
/// a range (`orphaned`, KitCommon CM-C4); a range that lost one end keeps the
/// rest, to the end (or from the start) of the paragraph its other end is in. A reply's own range
/// deleted leaves the reply in its thread. Only the blocks the edit changed are read.
pub(crate) fn follow_comment_ranges(s: &mut Session, before: &kition_doc_doc::Document, decided: bool) {
    if s.doc.comments.is_empty() {
        return;
    }
    let ptr = |b: &std::sync::Arc<kition_doc_doc::Block>| std::sync::Arc::as_ptr(b) as usize;
    let had: std::collections::HashSet<usize> = content_blocks(before).map(ptr).collect();
    let has: std::collections::HashSet<usize> = content_blocks(&s.doc).map(ptr).collect();
    let mut was = std::collections::HashMap::new();
    seen_in(content_blocks(before).filter(|b| !has.contains(&ptr(b))).map(|b| &**b), &mut was);
    if was.is_empty() {
        return;
    }
    let mut now = std::collections::HashMap::new();
    seen_in(content_blocks(&s.doc).filter(|b| !had.contains(&ptr(b))).map(|b| &**b), &mut now);
    let mut gone: Vec<u32> = Vec::new();
    let mut lost: Vec<u32> = Vec::new();
    for (id, w) in &was {
        if !s.doc.comments.contains_key(id) {
            continue;
        }
        let n = now.get(id).copied().unwrap_or_default();
        if n.empty && !w.empty {
            gone.push(*id);
        } else if (w.start && !n.start) || (w.end && !n.end) {
            lost.push(*id);
        }
    }
    if !lost.is_empty() {
        let ends = comment_ends(s);
        for id in lost {
            match ends.get(&id).cloned().unwrap_or_default() {
                (None, None) => gone.push(id),
                (Some(start), None) => {
                    let end = s.doc.para_at(&start).map_or(start.off, Paragraph::len);
                    let _ = s.doc.insert_object(&Pos { off: end, ..start }, InlineObject::CommentEnd { id }, &Default::default());
                }
                (None, Some(end)) => {
                    let _ = s.doc.insert_object(&Pos { off: 0, ..end }, InlineObject::CommentStart { id }, &Default::default());
                }
                (Some(_), Some(_)) => {}
            }
        }
    }
    if gone.is_empty() {
        return;
    }
    // Who decides on a change says nothing of what was said about its text: a passage moved while
    // tracking took its comments along, and they are not lost with the move.
    let _ = if decided { remove_anchors(s, &gone) } else { delete_threads(s, gone) };
}

/// Deletes comments `gone` whose text went: a thread with its replies; a reply's own range only
/// (the reply stays in its thread). What nobody but a person deletes is a person's words: when the
/// text went by another's edit (an agent's, a host's), every thread stays, without a range.
fn delete_threads(s: &mut Session, mut gone: Vec<u32>) -> Result<(), CmdError> {
    gone.sort_unstable();
    if !s.by_person() {
        return remove_anchors(s, &gone);
    }
    let (roots, replies): (Vec<u32>, Vec<u32>) = gone.into_iter().partition(|id| thread_root(s, *id) == *id);
    remove_anchors(s, &replies)?;
    let thread: Vec<u32> = s.doc.comments.keys().copied().filter(|id| roots.contains(&thread_root(s, *id))).collect();
    remove_comments(s, &thread)
}

/// Deletes the comments whose whole range is in `a`..`b` of one paragraph (as
/// [`follow_comment_ranges`] does when their text goes): replaced text keeps no comment.
pub(crate) fn delete_comments_within(s: &mut Session, a: &Pos, b: &Pos) -> Result<(), CmdError> {
    if a.story != b.story || a.path != b.path {
        return Ok(());
    }
    let Some(p) = s.doc.para_at(a) else { return Ok(()) };
    let mut ends: std::collections::HashMap<u32, (bool, bool)> = std::collections::HashMap::new();
    for off in p.object_offsets().into_iter().filter(|off| *off >= a.off && *off < b.off) {
        match p.object_at(off) {
            Some(InlineObject::CommentStart { id }) => ends.entry(*id).or_default().0 = true,
            Some(InlineObject::CommentEnd { id }) => ends.entry(*id).or_default().1 = true,
            _ => {}
        }
    }
    let within: Vec<u32> = ends.into_iter().filter(|(_, (start, end))| *start && *end).map(|(id, _)| id).collect();
    if within.is_empty() {
        return Ok(());
    }
    delete_threads(s, within)
}

/// Thread roots in document order with where their range starts (threads without a range last).
pub fn comment_list(s: &Session) -> Vec<(u32, Option<Pos>)> {
    comment_list_from(s, &comment_ends(s))
}

/// [`comment_list`] from every comment's range ends, as [`comment_ends`] finds them.
fn comment_list_from(s: &Session, ends: &std::collections::HashMap<u32, (Option<Pos>, Option<Pos>)>) -> Vec<(u32, Option<Pos>)> {
    let mut roots: Vec<(Option<Pos>, u32)> = s
        .doc
        .comments
        .keys()
        .filter(|id| thread_root(s, **id) == **id)
        .map(|id| (ends.get(id).and_then(|e| e.0.clone().or(e.1.clone())), *id))
        .collect();
    roots.sort_by(|a, b| match (&a.0, &b.0) {
        (Some(x), Some(y)) => x.cmp(y).then(a.1.cmp(&b.1)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });
    roots.into_iter().map(|(pos, id)| (id, pos)).collect()
}

/// Next and Previous: the thread after (or before) the one `id` names, else after the caret;
/// its range selected, and the thread answered.
fn nav_comment(s: &mut Session, v: &Value, dir: i32) -> CmdResult {
    let list: Vec<(u32, Pos)> = comment_list(s).into_iter().filter_map(|(id, p)| Some((id, p?))).collect();
    let from = match v.get("id").filter(|id| !id.is_null()) {
        Some(_) => {
            let root = thread_param(s, v, "id")?;
            list.iter().find(|(id, _)| *id == root).map(|(_, p)| p.clone())
        }
        None => None,
    };
    let caret = from.unwrap_or_else(|| s.sel.focus.clone());
    let t =
        if dir > 0 { list.iter().find(|(_, p)| *p > caret).or(list.first()) } else { list.iter().rev().find(|(_, p)| *p < caret).or(list.last()) };
    let Some((id, _)) = t.cloned() else { return sel_result(s) };
    select_thread(s, id);
    let mut r = sel_result(s)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("id".into(), thread_key(s, id));
    }
    Ok(r)
}

/// Accept or reject a revision range in one paragraph; `mark` includes its paragraph mark (and
/// the section break on it), `props` the paragraph's own formatting change.
#[allow(clippy::too_many_arguments)]
fn resolve_para(
    s: &mut Session,
    story: StoryRef,
    path: &kition_doc_doc::Path,
    from: usize,
    to: usize,
    mark: bool,
    props: bool,
    accept: bool,
) -> Result<(), CmdError> {
    let para = s.doc.para_mut(story, path)?;
    if props && (para.props.fmt_change.is_some() || para.props.num_change.is_some()) {
        fmt_revisions::resolve_para(&mut para.props, accept);
        para.touch();
    }
    let ranges: Vec<(usize, usize, bool, bool, bool)> = para
        .run_ranges()
        .filter(|(r, _)| r.end > from && r.start < to)
        .map(|(r, c)| (r.start.max(from), r.end.min(to), c.ins.is_some(), c.del.is_some(), c.fmt_change.is_some()))
        .collect();
    for (a, b, ins, del, fmt) in ranges.into_iter().rev() {
        if (del && accept) || (ins && !accept) {
            para.delete(a, b)?;
        } else if ins || del || fmt {
            para.format(a, b, &|c| {
                c.ins = None;
                c.del = None;
                fmt_revisions::resolve_char(c, accept);
            })?;
        }
    }
    if !mark {
        return Ok(());
    }
    if para.mark.fmt_change.is_some() || para.section.as_ref().is_some_and(|x| x.fmt_change.is_some()) {
        fmt_revisions::resolve_char(&mut para.mark, accept);
        if let Some(sec) = para.section.as_deref_mut() {
            fmt_revisions::resolve_section(sec, accept);
        }
        para.touch();
    }
    let (ins, del) = (para.mark.ins, para.mark.del);
    if ins.is_none() && del.is_none() {
        return Ok(());
    }
    // An inserted paragraph mark that is rejected, or a deleted one that is accepted, goes away:
    // the next paragraph joins this one (the split is undone). The mark at the end of a story
    // or cell can't go, so it just stops being a revision.
    // When nothing is left of a deleted paragraph, what stays is the next one as it was: a heading
    // that goes makes no heading of the text below it.
    // The end of a field that goes on around it is nothing of it.
    let empty = s
        .doc
        .para(story, path)
        .is_some_and(|p| p.text.chars().all(|c| c == kition_doc_doc::para::OBJ) && p.objects.iter().all(InlineObject::is_field_end));
    let next = path.with_last(path.last().saturating_add(1));
    // So it is with an inserted one that goes, when the next has text of the document: an empty
    // heading that Enter made two of stays the heading.
    let its_own = |p: &&Paragraph| (del.is_some() && accept) || p.run_ranges().any(|(r, c)| !r.is_empty() && c.ins.is_none());
    let own = s.doc.para(story, &next).filter(|_| empty).filter(its_own).map(|p| (p.props.clone(), p.wrap.clone()));
    let goes = (del.is_some() && accept) || (ins.is_some() && !accept);
    if goes && super::join_next_para(s, story, path)? {
        if let Some(own) = own {
            let p = s.doc.para_mut(story, path)?;
            (p.props, p.wrap) = own;
            p.touch();
        }
        return Ok(());
    }
    // Before a table there is none to join: with nothing left of it, the paragraph goes itself. Between
    // two tables it stays, and they stay two.
    let table = |at: Option<usize>| at.and_then(|at| s.doc.block(story, &path.with_last(at))).is_some_and(|b| b.as_table().is_some());
    let nothing = s.doc.para(story, path).is_some_and(|p| p.text.is_empty() && p.section.is_none() && p.wrap.is_empty());
    let more = s.doc.block(story, &path.with_last(path.last().saturating_add(2))).is_some();
    if goes && nothing && more && table(path.last().checked_add(1)) && !table(path.last().checked_sub(1)) {
        s.doc.remove_block(story, path)?;
        return Ok(());
    }
    let para = s.doc.para_mut(story, path)?;
    para.mark.ins = None;
    para.mark.del = None;
    para.touch();
    Ok(())
}

/// Accept or reject the changes of the table cell `path` is in: the table's, its row's and the
/// cell's own. Returns whether there were any.
fn resolve_cell(s: &mut Session, story: StoryRef, path: &kition_doc_doc::Path, accept: bool) -> Result<bool, CmdError> {
    let Some((tp, r, c)) = path.cell() else { return Ok(false) };
    let has = s.doc.table(story, &tp).is_some_and(|t| {
        let row = t.rows.get(r);
        t.props.fmt_change.is_some()
            || row.is_some_and(|x| x.props.fmt_change.is_some())
            || row.and_then(|x| x.cells.get(c)).is_some_and(|x| x.props.fmt_change.is_some())
    });
    if !has {
        return Ok(false);
    }
    let t = s.doc.table_mut(story, &tp)?;
    fmt_revisions::resolve_table(t, accept);
    if let Some(row) = t.rows.get_mut(r) {
        fmt_revisions::resolve_row(row, accept);
        if let Some(cell) = row.cells.get_mut(c) {
            fmt_revisions::resolve_cell(cell, accept);
        }
    }
    Ok(true)
}

/// A row (or one cell of it) that was inserted, deleted or merged, a tracked change.
struct TrackedRow {
    /// The table's place, the row in it and, when only a cell of the row is tracked, that cell.
    table: kition_doc_doc::Path,
    row: usize,
    cell: Option<usize>,
    kind: &'static str,
    /// Its first and last paragraph.
    first: kition_doc_doc::Path,
    last: kition_doc_doc::Path,
}

impl TrackedRow {
    /// The row, else the cell, of the table around `path` that is tracked; of the innermost table
    /// that has one.
    fn at(s: &Session, story: StoryRef, path: &kition_doc_doc::Path) -> Option<TrackedRow> {
        let mut at = path.clone();
        while let Some((table, row, cell)) = at.cell() {
            let found = s.doc.table(story, &table).and_then(|t| t.rows.get(row));
            let of_row = found.and_then(|r| r.tracked()).map(|w| (w, None));
            if let Some((wrapper, cell)) = of_row.or_else(|| Some((found?.cells.get(cell)?.tracked()?, Some(cell)))) {
                let kind = match wrapper.element() {
                    "w:ins" | "w:cellIns" => "insert",
                    "w:del" | "w:cellDel" => "delete",
                    _ => "format",
                };
                let mut around = table.0.clone();
                around.push(row as u32);
                around.extend(cell.map(|c| c as u32));
                let (first, last) = (edge(s, story, around.clone(), true)?, edge(s, story, around, false)?);
                return Some(TrackedRow { table, row, cell, kind, first, last });
            }
            at = table;
        }
        None
    }

    /// Whether accepting (or rejecting) removes it.
    fn goes(&self, accept: bool) -> bool {
        self.kind == if accept { "delete" } else { "insert" }
    }

    /// The range from its first to its last character.
    fn range(&self, s: &Session, story: StoryRef) -> (Pos, Pos) {
        let end = s.doc.para(story, &self.last).map_or(0, |p| p.len());
        (Pos { story, path: self.first.clone(), off: 0 }, Pos { story, path: self.last.clone(), off: end })
    }

    /// Its text inserted or deleted with it is plain text again.
    fn settle_text(&self, s: &mut Session, story: StoryRef) -> Result<(), CmdError> {
        let (a, b) = self.range(s, story);
        let inserted = self.kind == "insert";
        for path in s.doc.paths_between(&a, &b) {
            let para = s.doc.para_mut(story, &path)?;
            let mark = if inserted { &mut para.mark.ins } else { &mut para.mark.del };
            *mark = None;
            let len = para.len();
            para.format(0, len, &|c| *(if inserted { &mut c.ins } else { &mut c.del }) = None)?;
            para.touch();
        }
        Ok(())
    }

    /// Its revision: whose change it is, and when.
    fn revision(&self, s: &Session, story: StoryRef) -> Option<u32> {
        let row = s.doc.table(story, &self.table)?.rows.get(self.row)?;
        let wrapper = match self.cell {
            Some(c) => row.cells.get(c)?.tracked()?,
            None => row.tracked()?,
        };
        let kind = match self.kind {
            "insert" => RevisionKind::Insert,
            "delete" => RevisionKind::Delete,
            _ => RevisionKind::Format,
        };
        let (author, date) = (wrapper.attr("w:author").unwrap_or_default(), wrapper.attr("w:date").unwrap_or_default());
        s.doc.revisions.iter().position(|r| r.kind == kind && r.author == author && r.date == date).map(|i| i as u32)
    }

    /// Accepts or rejects it: it goes, or stays as any other. A table's last row takes the table
    /// with it.
    fn settle(&self, s: &mut Session, story: StoryRef, accept: bool) -> Result<(), CmdError> {
        let t = s.doc.table_mut(story, &self.table)?;
        let Some(row) = t.rows.get_mut(self.row) else { return Ok(()) };
        let stays = match self.cell {
            Some(c) => row.settle_cell(c, accept) || !row.cells.is_empty(),
            None => row.settle(accept),
        };
        if !stays {
            t.rows.remove(self.row);
            if t.rows.is_empty() {
                s.doc.remove_block(story, &self.table)?;
            }
        }
        Ok(())
    }
}

/// A tracked change, for navigation and the Reviewing Pane: its range, kind (`insert`,
/// `delete`, `format`), revision, and for a formatting change the properties it set.
struct Change {
    a: Pos,
    b: Pos,
    kind: &'static str,
    rev: Option<u32>,
    props: Vec<Value>,
}

impl Change {
    fn format(a: Pos, b: Pos, rev: u32, props: Vec<Value>) -> Change {
        Change { a, b, kind: "format", rev: Some(rev), props }
    }
}

/// The tracked paragraph mark at the end of the paragraph at `path`, as a change range: from
/// the paragraph's end to the start of the next paragraph (or the end itself when none follows).
fn mark_change(s: &Session, story: StoryRef, path: &kition_doc_doc::Path) -> Option<Change> {
    let p = s.doc.para(story, path)?;
    let kind = if p.mark.ins.is_some() {
        "insert"
    } else if p.mark.del.is_some() {
        "delete"
    } else {
        return None;
    };
    let a = Pos { story, path: path.clone(), off: p.len() };
    let b = if super::has_next_para(s, story, path) { Pos { story, path: path.with_last(path.last().saturating_add(1)), off: 0 } } else { a.clone() };
    Some(Change { a, b, kind, rev: p.mark.ins.or(p.mark.del), props: Vec::new() })
}

fn resolve_all(s: &mut Session, accept: bool) -> CmdResult {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for st in stories {
        for path in s.doc.para_paths(st).into_iter().rev() {
            let len = s.doc.para(st, &path).map(|p| p.len()).unwrap_or(0);
            resolve_para(s, st, &path, 0, len, true, true, accept)?;
        }
    }
    // Tables, rows, cells and sections.
    fmt_revisions::resolve_containers(&mut s.doc.body, accept, 0);
    for part in s.doc.parts.values_mut() {
        fmt_revisions::resolve_containers(&mut part.blocks, accept, 0);
    }
    fmt_revisions::resolve_section(&mut s.doc.last_section, accept);
    s.doc.revisions.clear();
    s.clamp_selection();
    sel_result(s)
}

/// Whether Accept/Reject at this caret falls through to body-wide change navigation.
pub fn resolve_navigates(s: &Session, a: &Pos, b: &Pos) -> bool {
    if a != b || TrackedRow::at(s, a.story, &a.path).is_some() {
        return false;
    }
    if let Some(p) = s.doc.para_at(a)
        && (p.run_ranges().any(|(r, c)| r.start <= a.off && a.off <= r.end && (c.ins.is_some() || c.del.is_some() || c.fmt_change.is_some()))
            || p.props.fmt_change.is_some()
            || p.props.num_change.is_some()
            || (a.off == p.len() && (p.mark.fmt_change.is_some() || mark_change(s, a.story, &a.path).is_some())))
    {
        return false;
    }
    !a.path.cell().and_then(|(tp, r, c)| s.doc.table(a.story, &tp).map(|t| (t, r, c))).is_some_and(|(t, r, c)| {
        t.props.fmt_change.is_some()
            || t.rows.get(r).is_some_and(|row| row.props.fmt_change.is_some() || row.cells.get(c).is_some_and(|cell| cell.props.fmt_change.is_some()))
    })
}

fn resolve_sel(s: &mut Session, accept: bool) -> CmdResult {
    let (a, b) = s.sel.ordered();
    if resolve_navigates(s, &a, &b) {
        return nav_change(s, 1);
    }
    // A caret in a row or cell inserted, deleted or merged: the row or cell, with its text.
    if a == b
        && let Some(row) = TrackedRow::at(s, a.story, &a.path)
    {
        if !row.goes(accept) {
            row.settle_text(s, a.story)?;
        }
        row.settle(s, a.story, accept)?;
        s.sel = Selection::caret(s.doc.clamp(&a));
        return sel_result(s);
    }
    // A caret right before a tracked paragraph mark (and no tracked text around it): that mark.
    let mut caret_mark = None;
    // A caret in a paragraph whose own formatting changed (and no tracked text around it).
    let mut caret_props = None;
    let ranged = a != b;
    let (a, b) = if a == b {
        // The change at the caret: the run around it, else the paragraph mark right after it,
        // else the paragraph's formatting, else the table cell's.
        let found = s.doc.para_at(&a).and_then(|p| {
            p.run_ranges()
                .find(|(r, c)| r.start <= a.off && a.off <= r.end && (c.ins.is_some() || c.del.is_some() || c.fmt_change.is_some()))
                .map(|(r, _)| r)
        });
        let para_fmt = s.doc.para_at(&a).is_some_and(|p| p.props.fmt_change.is_some() || p.props.num_change.is_some());
        let mark_fmt = s.doc.para_at(&a).is_some_and(|p| a.off == p.len() && p.mark.fmt_change.is_some());
        match found {
            Some(r) => (Pos { off: r.start, ..a.clone() }, Pos { off: r.end, ..a }),
            None if mark_fmt || mark_change(s, a.story, &a.path).is_some_and(|m| m.a == a) => {
                caret_mark = Some(a.path.clone());
                (a.clone(), a)
            }
            None if para_fmt => {
                caret_props = Some(a.path.clone());
                (a.clone(), a)
            }
            None => {
                if resolve_cell(s, a.story, &a.path, accept)? {
                    return sel_result(s);
                }
                return nav_change(s, 1);
            }
        }
    } else {
        (a, b)
    };
    let paths = s.doc.paths_between(&a, &b);
    let rows = if ranged { selected_rows(s, a.story, &paths, (&a, &b), accept) } else { Vec::new() };
    for path in paths.into_iter().rev() {
        let len = s.doc.para(a.story, &path).map(|p| p.len()).unwrap_or(0);
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { len };
        // A paragraph's mark is in the selection when the selection goes on past it.
        let mark = path != b.path || caret_mark.as_ref() == Some(&path);
        let props = (ranged && (path != b.path || to > from)) || caret_props.as_ref() == Some(&path);
        resolve_para(s, a.story, &path, from, to, mark, props, accept)?;
        if ranged {
            resolve_cell(s, a.story, &path, accept)?;
        }
        // What follows a row is settled by now: taking the row away moves nothing still to come.
        for (_, row) in rows.iter().filter(|(first, _)| *first == path) {
            row.settle(s, a.story, accept)?;
        }
    }
    s.sel = Selection::caret(a);
    s.clamp_selection();
    sel_result(s)
}

/// The first (or last) paragraph of the row or cell at `at`.
fn edge(s: &Session, story: StoryRef, mut at: Vec<u32>, first: bool) -> Option<kition_doc_doc::Path> {
    let end = |len: usize| if first { Some(0) } else { len.checked_sub(1) };
    loop {
        // A row's path names its table and itself, a cell's its cell too; then come the cell's blocks.
        let row = at.len() % 3 == 2;
        let table = kition_doc_doc::Path(at.get(..at.len().checked_sub(if row { 1 } else { 2 })?)?.to_vec());
        let cells = &s.doc.table(story, &table)?.rows.get(*at.get(table.0.len())? as usize)?.cells;
        if row {
            at.push(end(cells.len())? as u32);
        }
        let blocks = &cells.get(*at.last()? as usize)?.blocks;
        let i = end(blocks.len())?;
        at.push(i as u32);
        match &**blocks.get(i)? {
            Block::Para(_) => return Some(kition_doc_doc::Path(at)),
            Block::Table(t) => at.push(end(t.rows.len())? as u32),
        }
    }
}

/// Whether revision `rev` is the same kind of change by the same author as `of`.
fn same_change(s: &Session, rev: Option<u32>, of: u32) -> bool {
    let get = |i: u32| s.doc.revisions.get(i as usize);
    rev.and_then(get).zip(get(of)).is_some_and(|(a, b)| a.kind == b.kind && a.author == b.author)
}

/// The tracked rows and cells the selection's paragraphs `paths` are in, each with the first of
/// them, the inner ones first. One that goes must be selected whole, or its unselected text would go
/// too; one that stays does so when any of its text does.
fn selected_rows(
    s: &Session,
    story: StoryRef,
    paths: &[kition_doc_doc::Path],
    (a, b): (&Pos, &Pos),
    accept: bool,
) -> Vec<(kition_doc_doc::Path, TrackedRow)> {
    let mut out: Vec<(kition_doc_doc::Path, TrackedRow)> = Vec::new();
    for path in paths {
        let mut at = path.clone();
        while let Some(row) = TrackedRow::at(s, story, &at) {
            at = row.table.clone();
            if out.iter().any(|(_, r)| (&r.table, r.row, r.cell) == (&row.table, row.row, row.cell)) {
                continue;
            }
            let (first, last) = row.range(s, story);
            if !row.goes(accept) || (*a <= first && *b >= last) {
                out.push((path.clone(), row));
            }
        }
    }
    out
}

fn story_changes(s: &Session, story: StoryRef) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    let mk = |path: &kition_doc_doc::Path, off| Pos { story, path: path.clone(), off };
    for path in s.doc.para_paths(story) {
        let Some(p) = s.doc.para(story, &path) else { continue };
        // A row or cell inserted, deleted or merged is one change with its text.
        let row = path.cell().and_then(|_| TrackedRow::at(s, story, &path));
        let of_row = row.as_ref().and_then(|row| row.revision(s, story));
        if let Some(row) = row.as_ref().filter(|row| row.first == path) {
            let (a, b) = row.range(s, story);
            out.push(Change { a, b, kind: row.kind, rev: of_row, props: Vec::new() });
        }
        let with_row = |rev: Option<u32>| rev.is_some() && of_row.is_some_and(|r| same_change(s, rev, r));
        // A table's, row's and cell's changes sit at the start of the cell's first paragraph.
        if path.last() == 0
            && let Some((tp, r, c)) = path.cell()
            && let Some(t) = s.doc.table(story, &tp)
        {
            let row = t.rows.get(r);
            let cell = row.and_then(|x| x.cells.get(c));
            let found = [
                (r == 0 && c == 0).then(|| t.props.fmt_change.as_ref().map(|ch| (ch.rev, fmt_revisions::table_diff(&t.props)))).flatten(),
                (c == 0).then(|| row.and_then(|x| x.props.fmt_change.as_ref().map(|ch| (ch.rev, fmt_revisions::row_diff(&x.props))))).flatten(),
                cell.and_then(|x| x.props.fmt_change.as_ref().map(|ch| (ch.rev, fmt_revisions::cell_diff(&x.props)))),
            ];
            for (rev, props) in found.into_iter().flatten() {
                out.push(Change::format(mk(&path, 0), mk(&path, 0), rev, props));
            }
        }
        if let Some(ch) = &p.props.fmt_change {
            out.push(Change::format(mk(&path, 0), mk(&path, p.len()), ch.rev, fmt_revisions::para_diff(&p.props)));
        }
        for (r, c) in p.run_ranges() {
            let kind = if c.ins.is_some() {
                "insert"
            } else if c.del.is_some() {
                "delete"
            } else {
                ""
            };
            if !kind.is_empty() && !with_row(c.ins.or(c.del)) {
                out.push(Change { a: mk(&path, r.start), b: mk(&path, r.end), kind, rev: c.ins.or(c.del), props: Vec::new() });
            }
            let Some(ch) = &c.fmt_change else { continue };
            let props = fmt_revisions::char_diff(c);
            // Neighbouring runs changed the same way by the same revision are one change.
            if let Some(last) =
                out.last_mut().filter(|l| l.kind == "format" && l.rev == Some(ch.rev) && l.b == mk(&path, r.start) && l.props == props)
            {
                last.b = mk(&path, r.end);
            } else {
                out.push(Change::format(mk(&path, r.start), mk(&path, r.end), ch.rev, props));
            }
        }
        if let Some(ch) = &p.mark.fmt_change {
            let end = mk(&path, p.len());
            out.push(Change::format(end.clone(), end, ch.rev, fmt_revisions::char_diff(&p.mark)));
        }
        out.extend(mark_change(s, story, &path).filter(|m| !with_row(m.rev)));
        if let Some(ch) = p.section.as_ref().and_then(|x| x.fmt_change.as_ref().map(|ch| (ch.rev, x))) {
            let end = mk(&path, p.len());
            out.push(Change::format(end.clone(), end, ch.0, fmt_revisions::section_diff(ch.1)));
        }
    }
    if story == StoryRef::Body
        && let Some(ch) = &s.doc.last_section.fmt_change
    {
        let end = s.doc.end_of(StoryRef::Body);
        out.push(Change::format(end.clone(), end, ch.rev, fmt_revisions::section_diff(&s.doc.last_section)));
    }
    out
}

fn changes(s: &Session) -> Vec<Change> {
    story_changes(s, StoryRef::Body)
}

/// Positions of tracked revisions in all stories, including tables, paragraph marks and sections.
pub fn revision_ranges(s: &Session) -> Vec<(u32, Pos, Pos)> {
    std::iter::once(StoryRef::Body)
        .chain(s.doc.parts.keys().copied().map(StoryRef::Part))
        .flat_map(|story| story_changes(s, story))
        .filter_map(|change| Some((change.rev?, change.a, change.b)))
        .collect()
}

/// The formatting changes in the body, for balloons: (position, author, properties set).
pub fn format_changes(s: &Session) -> Vec<(Pos, String, Vec<Value>)> {
    changes(s)
        .into_iter()
        .filter(|c| c.kind == "format")
        .map(|c| {
            let author = c.rev.and_then(|r| s.doc.revisions.get(r as usize)).map(|r| r.author.clone()).unwrap_or_default();
            (c.a, author, c.props)
        })
        .collect()
}

/// Whether the document has any tracked formatting change (cheap: stops at the first).
pub fn has_format_changes(doc: &kition_doc_doc::Document) -> bool {
    if doc.last_section.fmt_change.is_some() {
        return true;
    }
    doc.para_paths(StoryRef::Body).iter().any(|path| {
        doc.para(StoryRef::Body, path).is_some_and(|p| {
            p.props.fmt_change.is_some()
                || p.mark.fmt_change.is_some()
                || p.runs.iter().any(|r| r.props.fmt_change.is_some())
                || p.section.as_ref().is_some_and(|x| x.fmt_change.is_some())
                || path.cell().and_then(|(tp, r, c)| doc.table(StoryRef::Body, &tp).map(|t| (t, r, c))).is_some_and(|(t, r, c)| {
                    t.props.fmt_change.is_some()
                        || t.rows.get(r).is_some_and(|x| x.props.fmt_change.is_some() || x.cells.get(c).is_some_and(|x| x.props.fmt_change.is_some()))
                })
        })
    })
}

fn nav_change(s: &mut Session, dir: i32) -> CmdResult {
    let list = changes(s);
    let caret = s.sel.ordered();
    let t = if dir > 0 {
        list.iter().find(|c| c.a >= caret.1 && (c.a > caret.0 || c.b > caret.1)).or(list.first())
    } else {
        list.iter().rev().find(|c| c.b <= caret.0 && (c.b < caret.1 || c.a < caret.0)).or(list.last())
    };
    if let Some(c) = t {
        s.sel = Selection { anchor: c.a.clone(), focus: c.b.clone() };
    }
    sel_result(s)
}

fn list_changes(s: &mut Session, _: &Value) -> CmdResult {
    let list = changes(s);
    Ok(Value::Array(
        list.iter()
            .map(|c| {
                let rev = c.rev.and_then(|r| s.doc.revisions.get(r as usize));
                let mut v = json!({
                    "kind": c.kind, "start": pos_json(&s.doc, &c.a), "end": pos_json(&s.doc, &c.b),
                    "text": s.doc.copy_range(&c.a, &c.b).plain_text(),
                    "author": rev.map(|r| r.author.clone()), "created": rev.map(|r| r.date.clone()).filter(|d| !d.is_empty()),
                });
                if c.kind == "format" {
                    v["description"] = json!(fmt_revisions::describe(&c.props));
                    v["props"] = json!(c.props);
                }
                v
            })
            .collect(),
    ))
}

/// The text of `stories` of `doc`, and its words.
fn counted(doc: &kition_doc_doc::Document, stories: &[StoryRef]) -> (String, usize) {
    (stories.iter().map(|story| doc.plain_text(*story)).collect::<Vec<_>>().join("\n"), doc.words_of(stories))
}

fn word_count(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(b) = p::bool(v, "includeTextBoxes") {
        s.prefs.count_notes = b;
    }
    let stories = s.counted_stories(&s.doc);
    // A selected picture, shape or text box isn't a text selection: count the document.
    let (text, words) = if s.sel.is_collapsed() || super::objects::object_selection(s).is_some() {
        counted(&s.doc, &stories)
    } else {
        let selected = s.selected_document(&s.selected_fragment());
        counted(&selected, &s.counted_stories(&selected))
    };
    let chars = text.chars().filter(|c| *c != '\n').count();
    let chars_no_spaces = text.chars().filter(|c| !c.is_whitespace()).count();
    let paragraphs = text.split('\n').filter(|l| !l.trim().is_empty()).count();
    let lines: usize = {
        let l = s.layout();
        l.pages
            .iter()
            .flat_map(|p| p.items.iter())
            .map(|it| {
                if let kition_doc_layout::Placed::Lines { l0, l1, story, .. } = it
                    && stories.contains(story)
                {
                    l1 - l0
                } else {
                    0
                }
            })
            .sum()
    };
    let pages = s.layout().pages.len();
    Ok(json!({
        "pages": pages, "words": words, "characters": chars_no_spaces, "charactersWithSpaces": chars, "paragraphs": paragraphs, "lines": lines,
        "includeTextBoxes": s.prefs.count_notes,
    }))
}

/// Issues (spelling + grammar) in one paragraph as positions.
fn para_issues(s: &Session, story: StoryRef, path: &kition_doc_doc::Path) -> Vec<(Pos, Pos, kition_doc_proof::Issue)> {
    let Some(p) = s.doc.para(story, path) else { return Vec::new() };
    let text = kition_doc_layout::para::proof_text(p);
    let mut v: Vec<kition_doc_proof::Issue> = kition_doc_proof::check_spelling(&text);
    v.extend(kition_doc_proof::check_grammar(&text));
    v.sort_by_key(|i| i.start);
    v.into_iter()
        .filter(|i| !p.run_ranges().any(|(r, c)| r.start < i.end && i.start < r.end && (c.no_proof == Some(true) || c.link.is_some())))
        .map(|i| (Pos { story, path: path.clone(), off: i.start }, Pos { story, path: path.clone(), off: i.end }, i))
        .collect()
}

/// The issue under a position.
fn issue_at(s: &Session, at: &Pos) -> Option<(Pos, Pos, kition_doc_proof::Issue)> {
    para_issues(s, at.story, &at.path).into_iter().find(|(a, b, _)| a.off <= at.off && at.off <= b.off)
}

fn issue_json(s: &Session, a: &Pos, b: &Pos, i: &kition_doc_proof::Issue) -> Value {
    let word = s.doc.para_at(a).and_then(|p| p.text.get(a.off..b.off)).unwrap_or("").to_string();
    let sugg = if i.kind == kition_doc_proof::IssueKind::Spelling { kition_doc_proof::suggest(&word, 6) } else { i.suggestions.clone() };
    json!({"start": pos_json(&s.doc, a), "end": pos_json(&s.doc, b), "text": word, "kind": if i.kind == kition_doc_proof::IssueKind::Spelling { "spelling" } else { "grammar" }, "message": i.message, "suggestions": sugg})
}

/// F7: select the next issue after the caret and return it with suggestions.
fn next_issue(s: &mut Session, _: &Value) -> CmdResult {
    let caret = s.sel.ordered().1;
    let story = caret.story;
    let paths = s.doc.para_paths(story);
    let start = paths.iter().position(|p| *p == caret.path).unwrap_or(0);
    for k in 0..paths.len() {
        let Some(path) = paths.get((start + k) % paths.len().max(1)) else { break };
        for (a, b, i) in para_issues(s, story, path) {
            if k == 0 && a.off < caret.off && start + k < paths.len() && paths.len() > 1 {
                continue;
            }
            let r = issue_json(s, &a, &b, &i);
            s.sel = Selection { anchor: a, focus: b };
            return Ok(r);
        }
    }
    s.status = "The spelling and grammar check is complete.".into();
    Ok(json!({"done": true}))
}

fn all_issues(s: &mut Session, _: &Value) -> CmdResult {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for (a, b, i) in para_issues(s, StoryRef::Body, &path) {
            out.push(issue_json(s, &a, &b, &i));
            if out.len() >= 500 {
                return Ok(Value::Array(out));
            }
        }
    }
    Ok(Value::Array(out))
}

fn suggestions(s: &mut Session, v: &Value) -> CmdResult {
    let at = v.get("pos").and_then(|pv| super::parse_pos(&s.doc, pv)).unwrap_or_else(|| s.sel.focus.clone());
    match issue_at(s, &at) {
        Some((a, b, i)) => Ok(issue_json(s, &a, &b, &i)),
        None => Ok(Value::Null),
    }
}

/// A tiny built-in thesaurus of common words (our own list).
fn thesaurus(s: &mut Session, v: &Value) -> CmdResult {
    const T: &[(&str, &[&str])] = &[
        ("good", &["fine", "excellent", "decent", "solid", "worthy"]),
        ("bad", &["poor", "inferior", "faulty", "unpleasant"]),
        ("big", &["large", "huge", "sizable", "vast", "major"]),
        ("small", &["little", "tiny", "compact", "minor", "modest"]),
        ("fast", &["quick", "rapid", "swift", "speedy"]),
        ("slow", &["unhurried", "gradual", "leisurely", "sluggish"]),
        ("happy", &["glad", "cheerful", "content", "joyful", "pleased"]),
        ("sad", &["unhappy", "sorrowful", "downcast", "gloomy"]),
        ("important", &["significant", "key", "vital", "essential", "major"]),
        ("show", &["display", "reveal", "present", "demonstrate"]),
        ("make", &["create", "build", "produce", "craft", "form"]),
        ("use", &["employ", "apply", "utilize", "operate"]),
        ("help", &["assist", "aid", "support", "serve"]),
        ("start", &["begin", "launch", "open", "initiate"]),
        ("end", &["finish", "close", "conclude", "stop"]),
        ("say", &["state", "tell", "remark", "mention"]),
        ("think", &["believe", "consider", "reckon", "suppose"]),
        ("new", &["fresh", "novel", "recent", "modern"]),
        ("old", &["aged", "former", "ancient", "vintage"]),
        ("beautiful", &["lovely", "attractive", "gorgeous", "stunning"]),
        ("easy", &["simple", "effortless", "straightforward"]),
        ("hard", &["difficult", "tough", "demanding", "firm"]),
        ("work", &["labor", "effort", "job", "task", "operate"]),
        ("idea", &["concept", "notion", "thought", "plan"]),
        ("change", &["alter", "modify", "adjust", "shift"]),
        ("great", &["excellent", "superb", "terrific", "considerable"]),
        ("very", &["extremely", "highly", "truly", "really"]),
        ("shared", &["common", "joint", "communal", "mutual"]),
        ("community", &["group", "society", "collective", "circle"]),
    ];
    let word = match p::str(v, "word") {
        Some(w) => w.to_lowercase(),
        None => {
            let f = s.sel.focus.clone();
            let p = s.doc.para_at(&f).ok_or_else(|| CmdError::Failed("no word".into()))?;
            let (a, b) = p.word_at(f.off);
            p.text.get(a..b).unwrap_or("").trim().to_lowercase()
        }
    };
    let syn = T.iter().find(|(w, _)| *w == word).map(|(_, l)| l.to_vec()).unwrap_or_default();
    Ok(json!({"word": word, "synonyms": syn}))
}

/// Track Changes Options: change the fields given, return them all. A per-user preference.
fn tracking_options(s: &mut Session, v: &Value) -> CmdResult {
    use kition_doc_doc::Rgb;
    use kition_doc_layout::display::{BalloonMode, ChangeBar, DeleteMark, InsertMark};
    let mut m = s.prefs.markup.clone();
    // A mark's colour: the shared colour, `{"auto": true}` for the automatic one (the author's
    // colour for insertions and deletions), else an opaque `{"rgb": "#RRGGBB"}`.
    let color = |k: &str, cur: Option<Rgb>| -> Result<Option<Rgb>, CmdError> {
        match p::color(v, k).map_err(|e| CmdError::Params(format!("change.options: {e}")))? {
            None => Ok(cur),
            Some(c) if c.is_auto() => Ok(None),
            Some(_) => p::rgb(v, k).map_err(|e| CmdError::Params(format!("change.options: {e}; or {{\"auto\": true}}"))),
        }
    };
    let pick = |k: &str| p::str(v, k);
    for (k, f) in [
        ("showComments", &mut m.comments),
        ("ink", &mut m.ink),
        ("insertionsDeletions", &mut m.insertions_deletions),
        ("formatting", &mut m.formatting),
        ("trackFormatting", &mut m.track_formatting),
    ] {
        if let Some(b) = p::bool(v, k) {
            *f = b;
        }
    }
    if let Some(x) = pick("balloons") {
        m.balloons = BalloonMode::parse(x).ok_or_else(|| CmdError::Params("`balloons`: revisions|inline|commentsAndFormatting".into()))?;
    }
    if let Some(x) = pick("insertMark") {
        m.insert_mark = InsertMark::parse(x).ok_or_else(|| {
            CmdError::Params(format!("`insertMark` is one of {}; got `{x}`", InsertMark::ALL.iter().map(|(_, n)| *n).collect::<Vec<_>>().join(", ")))
        })?;
    }
    if let Some(x) = pick("deleteMark") {
        m.delete_mark = DeleteMark::parse(x).ok_or_else(|| {
            CmdError::Params(format!("`deleteMark` is one of {}; got `{x}`", DeleteMark::ALL.iter().map(|(_, n)| *n).collect::<Vec<_>>().join(", ")))
        })?;
    }
    if let Some(x) = pick("changedLines") {
        m.changed_lines = ChangeBar::parse(x).ok_or_else(|| {
            CmdError::Params(format!("`changedLines` is one of {}; got `{x}`", ChangeBar::ALL.iter().map(|(_, n)| *n).collect::<Vec<_>>().join(", ")))
        })?;
    }
    m.insert_color = color("insertColor", m.insert_color)?;
    m.delete_color = color("deleteColor", m.delete_color)?;
    m.changed_lines_color = color("changedLinesColor", m.changed_lines_color)?;
    if m != s.prefs.markup {
        s.prefs.markup = m;
        // Hidden deletions leave the layout.
        s.relayout();
    }
    Ok(tracking_json(&s.prefs.markup))
}

/// The Track Changes Options as `change.options` takes them.
pub fn tracking_json(m: &kition_doc_layout::display::MarkupOptions) -> Value {
    // The shared colour, as `change.options` takes it: the automatic colour when none is set.
    let hex = |c: Option<kition_doc_doc::Rgb>| c.map_or_else(|| json!({ "auto": true }), |c| json!({ "rgb": format!("#{}", c.hex()) }));
    json!({
        "showComments": m.comments,
        "ink": m.ink,
        "insertionsDeletions": m.insertions_deletions,
        "formatting": m.formatting,
        "balloons": m.balloons.name(),
        "insertMark": m.insert_mark.name(),
        "insertColor": hex(m.insert_color),
        "deleteMark": m.delete_mark.name(),
        "deleteColor": hex(m.delete_color),
        "changedLines": m.changed_lines.name(),
        "changedLinesColor": hex(m.changed_lines_color),
        "trackFormatting": m.track_formatting,
    })
}

// --- comment threads (Kition platform rule M23) ------------------------------------------------

/// The id `comment.list` and the comment commands name thread `root` by: `thread:` and the id of
/// its `CommentThread` object in the document's KDM state (`null` for none, which a comment
/// command never meets: [`Session::run`] makes every comment an object first). A `.docx`'s own
/// comment ids (`w:id`, `w16cid:durableId`) stay in the file.
fn thread_key(s: &Session, root: u32) -> Value {
    s.thread_object(root).map_or(Value::Null, |object| json!(thread_id(object)))
}

/// The id `comment.list` and the comment commands name comment `id` by: `comment:` and the id of
/// its `Comment` object in the document's KDM state.
fn comment_key(s: &Session, id: u32) -> Value {
    s.comment_object(id).map_or(Value::Null, |object| json!(comment_id(object)))
}

/// A comment's tool id, the one the comment commands name it by (`comment:<object id>`); `None`
/// while the KDM state does not hold it.
pub fn comment_tool_id(s: &Session, id: u32) -> Option<String> {
    s.comment_object(id).map(comment_id)
}

/// A thread's tool id (`thread:<object id>`), the thread comment `root` opens.
pub fn thread_tool_id(s: &Session, root: u32) -> Option<String> {
    s.thread_object(root).map(thread_id)
}

/// The thread a parameter names, by the id `comment.list` gives it (`thread:<object id>`). A
/// comment's id, a bare object id or a file's own comment id names no thread.
pub fn thread_param(s: &Session, v: &Value, key: &str) -> Result<u32, CmdError> {
    let raw = v.get(key).ok_or_else(|| CmdError::Params(format!("`{key}` required")))?;
    let id = raw
        .as_str()
        .and_then(|text| text.strip_prefix(THREAD))
        .and_then(|object| s.thread_of_object(object))
        .filter(|id| s.doc.comments.contains_key(id) && thread_root(s, *id) == *id);
    id.ok_or_else(|| CmdError::Params(format!("`{key}` is {raw}: no such thread; name it by the id comment.list gives it (`thread:<id>`)")))
}

/// The comment a parameter names, by the id `comment.list` gives it (`comment:<object id>`). A
/// thread's id, a bare object id or a file's own comment id names no comment.
pub fn comment_param(s: &Session, v: &Value, key: &str) -> Result<u32, CmdError> {
    let raw = v.get(key).ok_or_else(|| CmdError::Params(format!("`{key}` required")))?;
    let id = raw
        .as_str()
        .and_then(|text| text.strip_prefix(COMMENT))
        .and_then(|object| s.comment_of_object(object))
        .filter(|id| s.doc.comments.contains_key(id));
    id.ok_or_else(|| CmdError::Params(format!("`{key}` is {raw}: no such comment; name it by the id comment.list gives it (`comment:<id>`)")))
}

/// The comment that opens `id`'s thread.
pub fn thread_root(s: &Session, id: u32) -> u32 {
    let mut at = id;
    for _ in 0..64 {
        match s.doc.comments.get(&at).and_then(|c| c.parent) {
            Some(parent) if parent != at && s.doc.comments.contains_key(&parent) => at = parent,
            _ => break,
        }
    }
    at
}

/// Every comment's range ends in the content (body, notes, headers, text boxes).
fn comment_ends(s: &Session) -> std::collections::HashMap<u32, (Option<Pos>, Option<Pos>)> {
    let mut out: std::collections::HashMap<u32, (Option<Pos>, Option<Pos>)> = std::collections::HashMap::new();
    let mut stories = vec![StoryRef::Body];
    stories.extend(s.doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(id, _)| StoryRef::Part(*id)));
    for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else { continue };
            for off in p.object_offsets() {
                let pos = || Some(Pos { story, path: path.clone(), off });
                match p.object_at(off) {
                    Some(InlineObject::CommentStart { id }) => {
                        out.entry(*id).or_default().0.get_or_insert_with(|| Pos { story, path: path.clone(), off });
                    }
                    Some(InlineObject::CommentEnd { id }) => {
                        let entry = out.entry(*id).or_default();
                        if entry.1.is_none() {
                            entry.1 = pos();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// Where a thread with these markers is ([`comment_ends`]): with one of them alone, the point it is at.
fn between(ends: &(Option<Pos>, Option<Pos>)) -> Option<(Pos, Pos)> {
    match ends.clone() {
        (Some(a), Some(b)) if a.story == b.story && a <= b => Some((a, b)),
        (Some(a), _) | (None, Some(a)) => Some((a.clone(), a)),
        (None, None) => None,
    }
}

/// Where each thread is that has a place in the text, as `comment.list` answers it.
pub(super) fn thread_places(s: &Session) -> Vec<(Pos, Pos)> {
    let ends = comment_ends(s);
    comment_list_from(s, &ends).iter().filter_map(|(root, _)| between(ends.get(root)?)).collect()
}

/// `comment.list`: each thread (in the order of its range in the document, then the ones without
/// a range) with its comments, as KitCommon's `comment.list` answers them. A thread's anchor is
/// one structure (`{ ids, field, range, page, quote }`, as `comment.anchor` makes one for the
/// selection); a thread whose range is gone from the content is `orphaned`, its anchor the `quote`
/// it was on where that is known. `resolved` and `author` (a principal id, or for a person a shown
/// name too) narrow the list.
fn threads(s: &mut Session, v: &Value) -> CmdResult {
    let ends = comment_ends(s);
    let only_resolved = p::bool(v, "resolved");
    let only_author = p::str(v, "author").filter(|a| !a.is_empty()).map(str::to_owned);
    // Whose a comment is is told by its principal: a name is a person's way to look.
    let by_name = s.by_person();
    // Each thread's anchor first (finding its page lays the document out, once; each story's text
    // is read once for them all).
    let layout = s.layout();
    let s = &*s;
    let mut flows = super::anchors::Flows::default();
    let mut anchors: Vec<(u32, Option<Value>)> = Vec::new();
    for (root, _) in comment_list_from(s, &ends) {
        let Some((a, b)) = ends.get(&root).and_then(between) else {
            anchors.push((root, None));
            continue;
        };
        let page = layout.caret_on(&a, s.page_hint).map_or(s.page_hint, |c| c.page);
        anchors.push((root, super::anchors::anchor_in(s, &mut flows, &a, &b, page)));
    }
    // Each thread's comments, in comment order, found once.
    let mut members: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for id in s.doc.comments.keys() {
        members.entry(thread_root(s, *id)).or_default().push(*id);
    }
    let comment_json = |id: u32| -> Option<Value> {
        let c = s.doc.comments.get(&id)?;
        let author = if c.author_id.is_empty() { c.author.clone() } else { c.author_id.clone() };
        let created = if c.date_utc.is_empty() { c.date.clone() } else { c.date_utc.clone() };
        let mut out = json!({ "id": comment_key(s, id), "author": author, "body": s.doc.plain_text(StoryRef::Part(c.part)), "created": created });
        // An agent or a host's step that has no name of its own is known by its id.
        if c.author_id.is_empty() || c.author_id != c.author {
            out["name"] = json!(c.author);
        }
        if !c.mentions.is_empty() {
            out["mentions"] = serde_json::to_value(&c.mentions).unwrap_or(Value::Null);
        }
        if let Some(suggest) = &c.suggest {
            out["suggest"] = serde_json::to_value(suggest).unwrap_or(Value::Null);
        }
        Some(out)
    };
    let mut out = Vec::new();
    for (root, anchor) in anchors {
        let Some(c) = s.doc.comments.get(&root) else { continue };
        if only_resolved.is_some_and(|resolved| resolved != c.resolved) {
            continue;
        }
        let mut thread: Vec<u32> = vec![root];
        thread.extend(members.get(&root).into_iter().flatten().filter(|id| **id != root));
        let comments: Vec<Value> = thread.into_iter().filter_map(comment_json).collect();
        if let Some(author) = &only_author
            && !comments.iter().any(|c| c["author"] == author.as_str() || (by_name && c["name"] == author.as_str()))
        {
            continue;
        }
        let mut thread = json!({
            "id": thread_key(s, root),
            "anchor": anchor.clone().unwrap_or_else(|| words_it_was_on(s, root)),
            "resolved": c.resolved,
            "comments": comments,
        });
        if anchor.is_none() {
            thread["orphaned"] = json!(true);
        }
        out.push(thread);
    }
    Ok(Value::Array(out))
}

/// The anchor of thread `root`, whose range is gone from the content: the words it was on, as the
/// KDM state keeps them (`{ quote }`), or nothing where they are not known.
fn words_it_was_on(s: &Session, root: u32) -> Value {
    let quote = s
        .thread_object(root)
        .and_then(|thread| s.kdm()?.kdm_state().get(thread, "anchor").ok())
        .and_then(|anchor| anchor.get("quote")?.as_str().map(str::to_owned))
        .filter(|quote| !quote.is_empty());
    quote.map_or_else(|| json!({}), |quote| json!({ "quote": quote }))
}

/// Every comment as `comment.list` names and shows it (`comment:<object id>`, `author`, `name`, `body`,
/// `mentions`), without anchors or layout: what a `mirror` comments part is matched with when the
/// document opens (`kition_kit::comments::reconcile_own`, which reads `{ threads: [{ comments }] }`).
pub fn comments_listed(s: &Session) -> Value {
    let comments: Vec<Value> = s
        .doc
        .comments
        .iter()
        .map(|(id, c)| {
            let author = if c.author_id.is_empty() { c.author.clone() } else { c.author_id.clone() };
            let mut out = json!({ "id": comment_key(s, *id), "author": author, "name": c.author, "body": s.doc.plain_text(StoryRef::Part(c.part)) });
            if !c.mentions.is_empty() {
                out["mentions"] = serde_json::to_value(&c.mentions).unwrap_or(Value::Null);
            }
            out
        })
        .collect();
    json!({ "threads": [{ "comments": comments }] })
}

/// The comment `comments_listed` and `comment.list` name `key` (`comment:<object id>`).
pub fn comment_by_key(s: &Session, key: &str) -> Option<u32> {
    s.comment_of_object(key.strip_prefix(COMMENT)?).filter(|id| s.doc.comments.contains_key(id))
}

/// Who the session writes comments as: the host's identity (principal id, shown name; CM-C5),
/// else the name the caller set with `file.setAuthor`.
fn identity(s: &Session) -> (&str, &str) {
    s.host_comment_identity.as_ref().map_or(("", s.author.as_str()), |(id, name)| (id.as_str(), name.as_str()))
}

/// The principal of the person of a page whose host signed nobody in ([`crate::kdm_bridge::local_person`]).
pub(super) const LOCAL_PERSON: &str = "person:local";

/// Whether the running command is the session's own person's: the one the host signed in, or the
/// person of the page. A person of another origin is somebody else, who writes as themselves and
/// never under this one's name.
fn is_local_person(s: &Session) -> bool {
    s.origin.as_ref().is_none_or(|origin| is_own_person(s, origin))
}

/// Whether `origin` is the session's own person ([`is_local_person`]).
pub fn is_own_person(s: &Session, origin: &Origin) -> bool {
    let signed_in = identity(s).0;
    origin.kind == OriginKind::Person && (origin.principal == LOCAL_PERSON || (!signed_in.is_empty() && origin.principal == signed_in))
}

/// Whether a comment command may name who writes (`author`, `name`): the session's own person's, in a
/// session the host gave no identity. A person in a session with the host's identity writes as that
/// identity, whatever the call says (D5), and anybody else as who its origin says ([`writer`]).
fn names_its_writer(s: &Session) -> bool {
    s.host_comment_identity.is_none() && is_local_person(s)
}

/// Whether the running command is an agent's.
fn by_agent(s: &Session) -> bool {
    s.origin.as_ref().is_some_and(|origin| origin.kind == OriginKind::Agent)
}

/// Whether comment `c` is the caller's own ([`kition_kit::comments::is_own`], KitCommon CM-C12): by
/// the principal the caller writes as ([`author_of`]; an agent is not the person it acts for), and
/// for the session's own person a comment that names no principal (read from a file, or written by
/// name only) by the name people see: the session's, or the editor's person's (`setCommentName`).
fn is_own(s: &Session, c: &Comment) -> bool {
    let name = Some(c.author.as_str()).filter(|name| !name.is_empty());
    if !is_local_person(s) {
        let who = s.origin.as_ref().map(author_of).unwrap_or_default();
        return !who.is_empty() && kition_comments::is_own(&c.author_id, name, &who, None);
    }
    let (principal, shown) = identity(s);
    let who = if principal.is_empty() { LOCAL_PERSON } else { principal };
    let names = [Some(shown).filter(|name| !name.is_empty()), s.comment_name.as_deref()];
    kition_comments::is_own(&c.author_id, name, who, None) || (c.author_id.is_empty() && names.into_iter().flatten().any(|own| name == Some(own)))
}

/// Refuses a change to comments `ids` that are not all the caller's own when the document is open
/// for commenting only: a commenter edits, deletes and moves only their own comments; an editor any
/// (D4).
fn may_change(s: &Session, ids: &[u32], what: &str) -> Result<(), CmdError> {
    if !s.comment_only {
        return Ok(());
    }
    let Some(theirs) = ids.iter().copied().find(|id| s.doc.comments.get(id).is_some_and(|c| !is_own(s, c))) else { return Ok(()) };
    if by_agent(s) {
        return Err(CmdError::Params(format!(
            "{what}: {} is somebody else's, and the document is open for commenting only: only its author deletes or moves it; comment.reply answers it",
            comment_tool_id(s, theirs).unwrap_or_else(|| "a comment of the thread".into())
        )));
    }
    Err(CmdError::Disabled(format!("{what}: the document is open for commenting only, and a commenter changes only their own comments")))
}

/// Refuses a change (`what`, the command) of comment `id`'s text by anyone but its author, an editor
/// too (D4, KitCommon CM-C12). The person whose document it is, in a session the host gave no identity,
/// edits every comment; a commenter without an identity only their own.
fn may_edit(s: &Session, id: u32, what: &str) -> Result<(), CmdError> {
    let theirs = s.doc.comments.get(&id).is_some_and(|c| !is_own(s, c));
    if by_agent(s) && theirs {
        return Err(CmdError::Params(format!(
            "{what}: {} is somebody else's: only its author changes its text; comment.reply answers it",
            comment_tool_id(s, id).unwrap_or_else(|| "the comment".into())
        )));
    }
    may_change(s, &[id], what)?;
    if !names_its_writer(s) && theirs {
        return Err(CmdError::Disabled(format!("{what}: a comment's text is edited only by its author")));
    }
    Ok(())
}

/// Refuses what command `what` did to the document, which was `before`, when it changed the words of a
/// comment its caller may not edit ([`may_edit`]): typing, deleting, replacing and pasting in a comment
/// change it as `comment.edit` does. Its formatting is no words.
pub(crate) fn may_have_edited(s: &Session, what: &str, before: &kition_doc_doc::Document) -> Result<(), CmdError> {
    // Not the commands on comments, which say it themselves; another document in place of this one; what
    // takes back its caller's own step; or an answer to a change that is there, whose author made it.
    let other = ["comment.", "file.", "change."].iter().any(|family| what.starts_with(family)) || matches!(what, "edit.undo" | "edit.redo");
    if other || names_its_writer(s) {
        return Ok(());
    }
    // The words of a story: what each paragraph says, and what of it is there with every deletion accepted.
    let words = |doc: &kition_doc_doc::Document, part: u32| -> Vec<_> {
        let said = |p: &Paragraph| {
            let mut left = p.text.clone();
            p.deleted_ranges().into_iter().rev().for_each(|range| left.replace_range(range, ""));
            // Keep the positions of objects as well as the words their fields and equations show.
            (p.text.clone(), left, p.plain_text(), p.final_text())
        };
        doc.para_paths(StoryRef::Part(part)).iter().filter_map(|path| doc.para(StoryRef::Part(part), path)).map(said).collect()
    };
    for (id, comment) in &s.doc.comments {
        let Some(was) = before.comments.get(id) else { continue };
        let same = match (before.parts.get(&was.part), s.doc.parts.get(&comment.part)) {
            (Some(old), Some(new)) => {
                old.blocks.len() == new.blocks.len() && old.blocks.iter().zip(&new.blocks).all(|(old, new)| std::sync::Arc::ptr_eq(old, new))
            }
            (old, new) => old.is_none() && new.is_none(),
        };
        if same {
            continue;
        }
        if words(before, was.part) != words(&s.doc, comment.part) {
            may_edit(s, *id, what)?;
        }
    }
    Ok(())
}

/// Who writes a comment: the name people see, the principal id (when it is not the name) and the time.
/// The session's own person is who the call names where it may ([`names_its_writer`]), else the
/// session's identity, or for one the host gave none the principal of the command's origin. Everybody
/// else, an agent, a person of another origin, the host itself, writes as their origin says
/// ([`kition_kit::comments::Caller::serving`]), whatever the call names: an agent as the agent, under its
/// own name, or the person's on a step the editor runs for them (an `ai/run` origin, which names no
/// agent).
fn writer(s: &Session, v: &Value) -> (String, String, String) {
    let (author, name) = match s.origin.as_ref().filter(|_| !is_local_person(s)) {
        Some(origin) => {
            let person = s.comment_name.as_deref().or_else(|| s.host_comment_identity.as_ref().map(|(_, name)| name.as_str()));
            let caller = Caller::serving(origin, Role::Edit, person.filter(|_| by_agent(s)));
            // An agent below the kit's own door ([`crate::Session::execute_as`]) may say what it is called,
            // but not by a name of the person it works for or of somebody else who wrote here.
            let persons = [Some(s.author.as_str()), s.comment_name.as_deref(), s.host_comment_identity.as_ref().map(|(_, name)| name.as_str())];
            let others = |name: &str| s.doc.comments.values().any(|c| c.author == name && c.author_id != caller.principal);
            let said = p::str(v, "name").map(str::trim).filter(|name| by_agent(s) && !persons.contains(&Some(*name)) && !others(name));
            let name = caller.name.or_else(|| said.map(str::to_owned)).unwrap_or_else(|| caller.principal.clone());
            (caller.principal, name)
        }
        None => {
            let given = |key: &str| p::str(v, key).filter(|_| names_its_writer(s));
            match (given("author"), given("name")) {
                (Some(principal), name) => (principal.to_owned(), name.unwrap_or("").to_owned()),
                (None, Some(name)) => (String::new(), name.to_owned()),
                (None, None) => {
                    let (author, name) = identity(s);
                    let author = match &s.origin {
                        Some(origin) if author.is_empty() => origin.principal.as_str(),
                        // A comment always has an author: the page's own person, when nobody is named.
                        None if author.is_empty() && name.is_empty() => LOCAL_PERSON,
                        _ => author,
                    };
                    (author.to_owned(), name.to_owned())
                }
            }
        }
    };
    // The time as well is the session's own person's to say.
    let created = p::str(v, "created").filter(|c| !c.is_empty() && is_local_person(s)).map(str::to_owned).unwrap_or_else(now_iso);
    // Only a person may be known by a name alone; an agent and a host's step keep their id.
    let person = s.origin.as_ref().is_none_or(|origin| origin.kind == OriginKind::Person);
    let author = if author == name && person { String::new() } else { author };
    (name, author, created)
}

/// The text a comment command writes: `body`, a string.
fn body(v: &Value) -> Result<String, CmdError> {
    Ok(p::req_str(v, "body")?.to_owned())
}

/// The place an `anchor` parameter names now (the one structure of `comment.anchor`), or why not.
fn anchored_range(s: &Session, v: &Value) -> Result<Option<(Pos, Pos)>, CmdError> {
    match v.get("anchor").filter(|a| !a.is_null()) {
        None => Ok(None),
        Some(anchor) => super::anchors::given(s, anchor).map(Some).map_err(CmdError::Params),
    }
}

/// `comment.add`: a thread on `anchor`, else on the selection (or the word at the caret).
fn add_thread(s: &mut Session, v: &Value) -> CmdResult {
    let text = body(v)?;
    let mentions = mentions_param(v, &text)?;
    let range = anchored_range(s, v)?.unwrap_or_else(|| selection_range(s));
    let suggest = suggest_param(s, v, &range)?;
    let who = writer(s, v);
    let (start, end) = range.clone();
    let id = insert_comment(s, &text, who, Some(range), None)?;
    if let Some(c) = s.doc.comments.get_mut(&id) {
        c.mentions = mentions.unwrap_or_default();
        c.suggest = suggest;
    }
    // The selection stays on the same text, the marks now around it.
    s.sel.anchor = past_marks(&s.sel.anchor, &start, &end);
    s.sel.focus = past_marks(&s.sel.focus, &start, &end);
    s.view.comments_pane = true;
    s.comment_made = Some((id, id));
    Ok(json!({ "id": Value::Null, "comment": Value::Null }))
}

/// `pos` after a comment's marks went in at `start` and `end` ([`insert_comment`]): the end mark
/// first, which a place at `end` stays before, then the start mark, which a place at `start`
/// goes after, so a place keeps the character it was at, inside the range when it was at an end.
fn past_marks(pos: &Pos, start: &Pos, end: &Pos) -> Pos {
    let mark = kition_doc_doc::para::OBJ.len_utf8();
    let mut out = pos.clone();
    if out.story == end.story && out.path == end.path && out.off > end.off {
        out.off += mark;
    }
    if out.story == start.story && out.path == start.path && out.off >= start.off {
        out.off += mark;
    }
    out
}

/// The most people one comment mentions (UI-V5).
const MAX_MENTIONS: usize = 256;

/// The text a comment's `body` is kept as (its lines its paragraphs, a line's `\r` dropped), whose
/// UTF-16 units `mentions` count.
fn kept_body(text: &str) -> String {
    text.split('\n').take(10_000).map(|l| l.trim_end_matches('\r')).collect::<Vec<_>>().join("\n")
}

/// A comment command's `mentions` for `text` (its `body`): each `{person, name, start, length}`
/// with `@` and the name (letter case aside) exactly at `start` to `start + length` in UTF-16
/// units of the text, in order, none overlapping. `None` when the call gives none.
fn mentions_param(v: &Value, text: &str) -> Result<Option<Vec<kition_doc_doc::Mention>>, CmdError> {
    let Some(given) = v.get("mentions").filter(|m| !m.is_null()) else { return Ok(None) };
    let wrong = |what: String| {
        CmdError::Params(format!(
            "`mentions`: {what}; write each as {{\"person\": \"user:ann\", \"name\": \"Ann\", \"start\": 6, \"length\": 4}}, `start` and `length` in UTF-16 units of `body`, where the body says \"@Ann\""
        ))
    };
    let list = given.as_array().ok_or_else(|| wrong("not a list".into()))?;
    if list.len() > MAX_MENTIONS {
        return Err(wrong(format!("{} mentions, more than {MAX_MENTIONS}", list.len())));
    }
    let body = kept_body(text);
    let units = body.encode_utf16().count();
    let mut out: Vec<kition_doc_doc::Mention> = Vec::new();
    for (i, m) in list.iter().enumerate() {
        let string = |key: &str| m.get(key).and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_owned);
        let number = |key: &str| m.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        let (Some(person), Some(name), Some(start), Some(length)) = (string("person"), string("name"), number("start"), number("length")) else {
            return Err(wrong(format!("mention {i} lacks `person`, `name`, `start` or `length`")));
        };
        let mention = kition_doc_doc::Mention { person, name, start, length };
        if start as usize + length as usize > units {
            return Err(wrong(format!("mention {i} runs past the end of the body ({units} UTF-16 units)")));
        }
        if !mention.fits(&body) {
            return Err(wrong(format!("mention {i}: the body does not say \"@{}\" at {start}, {length} units long", mention.name)));
        }
        out.push(mention);
    }
    out.sort_by_key(|m| m.start);
    if out.windows(2).any(|w| w.first().zip(w.get(1)).is_some_and(|(a, b)| a.start + a.length > b.start)) {
        return Err(wrong("two mentions overlap".into()));
    }
    Ok(Some(out))
}

/// `comment.add`'s `suggest` (`{text}`: what the anchored text becomes) on `range`, with the text
/// the range holds now.
fn suggest_param(s: &Session, v: &Value, range: &(Pos, Pos)) -> Result<Option<kition_doc_doc::Suggestion>, CmdError> {
    let Some(given) = v.get("suggest").filter(|g| !g.is_null()) else { return Ok(None) };
    let text = given
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::Params("`suggest` is {\"text\": string}: what the anchored text becomes (\"\" deletes it)".into()))?;
    let (a, b) = range;
    if a.story != b.story || b < a {
        return Err(CmdError::Params("`suggest`: the thread's range must run forward in one story".into()));
    }
    let quote = s.doc.copy_range(a, b).plain_text();
    if text == quote {
        return Err(CmdError::Params("`suggest`: the text is what the range already says".into()));
    }
    Ok(Some(kition_doc_doc::Suggestion { text: text.to_owned(), quote, outcome: String::new() }))
}

/// The text a thread's range holds between its two markers: the range inside them, and its plain
/// text. `None` when the thread has no range in one story.
pub fn inside_range(s: &Session, root: u32) -> Option<(Pos, Pos, String)> {
    let (Some(a), Some(b)) = comment_ends(s).get(&root).cloned()? else { return None };
    if a.story != b.story || b < a {
        return None;
    }
    let a = Pos { off: a.off + kition_doc_doc::para::OBJ.len_utf8(), ..a };
    if b < a {
        return None;
    }
    let text = s.doc.copy_range(&a, &b).plain_text();
    Some((a, b, text))
}

/// The range `a`..`b` of the text `text` without the pictures and other objects at its two ends: a
/// suggestion replaces the text it quotes, and a thread's range ends at the next character, past an
/// object beside the text. A range of objects only is as it was.
fn without_objects_around(s: &Session, mut a: Pos, mut b: Pos, text: &str) -> (Pos, Pos) {
    const OBJ: char = kition_doc_doc::para::OBJ;
    if text.trim().is_empty() {
        return (a, b);
    }
    let objects = |t: Option<&str>, from_end: bool| {
        let t = t.unwrap_or_default();
        t.len() - if from_end { t.trim_end_matches(OBJ).len() } else { t.trim_start_matches(OBJ).len() }
    };
    if let Some(p) = s.doc.para_at(&b) {
        let from = if a.path == b.path { a.off } else { 0 };
        b.off -= objects(p.text.get(from..b.off), true);
    }
    if let Some(p) = s.doc.para_at(&a) {
        let to = if a.path == b.path { b.off } else { p.len() };
        a.off += objects(p.text.get(a.off..to), false);
    }
    (a, b)
}

/// The thread the selection is in, by its id, when it suggests a change nobody accepted or rejected:
/// what Accept Suggestion and Reject Suggestion act on without an `id`.
pub fn suggestion_at_caret(s: &Session) -> Value {
    let open = |id: &u32| s.doc.comments.get(id).and_then(|c| c.suggest.as_ref()).is_some_and(|suggest| suggest.outcome.is_empty());
    // Most documents have none: their text is not read for one.
    if s.comment_only || !s.doc.comments.keys().any(open) {
        return Value::Null;
    }
    comment_at_caret(s).map(|id| thread_root(s, id)).filter(open).map_or(Value::Null, |root| thread_key(s, root))
}

/// The open suggestion of thread `root` for `command`, refused for a commenter (accepting and
/// rejecting is an editor's, D4) and when there is none.
fn open_suggestion(s: &Session, root: u32, command: &str) -> Result<kition_doc_doc::Suggestion, CmdError> {
    if s.comment_only {
        return Err(CmdError::Disabled(format!(
            "{command}: the document is open for commenting only; accepting or rejecting a suggestion is an editor's"
        )));
    }
    let suggest = s
        .doc
        .comments
        .get(&root)
        .and_then(|c| c.suggest.clone())
        .ok_or_else(|| CmdError::Params(format!("{command}: the thread suggests no change; comment.list shows a suggestion as `suggest`")))?;
    if !suggest.outcome.is_empty() {
        return Err(CmdError::Params(format!("{command}: the suggestion was {} already", suggest.outcome)));
    }
    Ok(suggest)
}

/// `comment.accept`: the thread's anchored text becomes its suggestion's text, as a tracked change
/// (a deletion and an insertion) by who suggested it, whether or not changes are being tracked;
/// the thread is resolved. One undo step. Refused when the anchored text is no longer what the
/// suggestion was made on.
fn accept_suggestion(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, true)?;
    let suggest = open_suggestion(s, root, "comment.accept")?;
    let Some((a, b, now)) = inside_range(s, root) else {
        return Err(CmdError::Params("comment.accept: the thread's text is no longer in the document; reject the suggestion".into()));
    };
    if now != suggest.quote {
        return Err(CmdError::Params(format!(
            "comment.accept: the text the suggestion was made on changed: it was {:?} and is {:?}; change it by hand, or reject the suggestion",
            suggest.quote, now
        )));
    }
    let (a, b) = without_objects_around(s, a, b, &now);
    let suggester = s.doc.comments.get(&root).map(|c| c.author.clone()).unwrap_or_default();
    let author = std::mem::replace(&mut s.author, suggester);
    let tracking = std::mem::replace(&mut s.doc.settings.track_changes, true);
    s.sel = Selection { anchor: a, focus: b };
    let made =
        if suggest.text.is_empty() { s.run("text.delete", &json!({})) } else { s.run("text.insert", &json!({ "text": suggest.text, "raw": true })) };
    s.author = author;
    s.doc.settings.track_changes = tracking;
    made?;
    if let Some(c) = s.doc.comments.get_mut(&root) {
        c.resolved = true;
        if let Some(suggest) = c.suggest.as_mut() {
            suggest.outcome = "accepted".into();
        }
    }
    Ok(json!({ "id": thread_key(s, root), "resolved": true, "outcome": "accepted" }))
}

/// `comment.reject`: the thread's suggestion is turned down and the thread resolved; the text
/// stays as it is.
fn reject_suggestion(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, true)?;
    open_suggestion(s, root, "comment.reject")?;
    if let Some(c) = s.doc.comments.get_mut(&root) {
        c.resolved = true;
        if let Some(suggest) = c.suggest.as_mut() {
            suggest.outcome = "rejected".into();
        }
    }
    Ok(json!({ "id": thread_key(s, root), "resolved": true, "outcome": "rejected" }))
}

/// The answer of `comment.add` or `comment.reply` (`answer`) once the KDM state holds the comment
/// `made` names (the thread's first comment, the comment made): `id` the thread's id, `comment`
/// the comment's, as `comment.list` names them. [`Session::run`] calls it after the command.
pub fn made_answer(s: &Session, mut answer: Value, (root, comment): (u32, u32)) -> Value {
    answer["id"] = thread_key(s, root);
    answer["comment"] = comment_key(s, comment);
    answer
}

/// The thread a command names by `id`, else (where the command allows) the one the selection is in.
fn named_thread(s: &Session, v: &Value, at_caret: bool) -> Result<u32, CmdError> {
    match v.get("id").filter(|id| !id.is_null()) {
        Some(_) => thread_param(s, v, "id"),
        None if at_caret => comment_at_caret(s)
            .filter(|id| s.doc.comments.contains_key(id))
            .map(|id| thread_root(s, id))
            .ok_or_else(|| CmdError::Params("no comment here: give `id`".into())),
        None => Err(CmdError::Params("`id` is required: the thread's id as comment.list answers it (`thread:<id>`)".into())),
    }
}

fn reply_thread(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, false)?;
    let text = body(v)?;
    let mentions = mentions_param(v, &text)?;
    let who = writer(s, v);
    let id = insert_comment(s, &text, who, None, Some(root))?;
    if let Some(c) = s.doc.comments.get_mut(&id) {
        c.mentions = mentions.unwrap_or_default();
    }
    s.comment_made = Some((root, id));
    Ok(json!({ "id": thread_key(s, root), "comment": Value::Null }))
}

/// `comment.edit`: a comment's text (the thread's first comment without `comment`); each line
/// becomes a paragraph. Its mentions become the call's `mentions`, none without them.
fn edit_comment(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, false)?;
    let id = if v.get("comment").is_some_and(|c| !c.is_null()) { comment_param(s, v, "comment")? } else { root };
    if thread_root(s, id) != root {
        return Err(CmdError::Params("`comment` is not in this thread".into()));
    }
    may_edit(s, id, "comment.edit")?;
    let text = body(v)?;
    let mentions = mentions_param(v, &text)?;
    let part = s
        .doc
        .comments
        .get(&id)
        .map(|c| c.part)
        .ok_or_else(|| CmdError::Params("`comment` names no comment of the document; comment.list lists them".into()))?;
    let old = s.doc.parts.get(&part).map(|p| p.blocks.clone()).unwrap_or_default();
    if let Some(blocks) = edited_blocks(&old, &text) {
        s.doc.set_story(StoryRef::Part(part), blocks)?;
    }
    // The people it mentions: the ones the call gives, none without (an edit replaces them,
    // KitCommon CM-C13).
    let mentions = mentions.unwrap_or_default();
    if let Some(c) = s.doc.comments.get_mut(&id)
        && c.mentions != mentions
    {
        c.mentions = mentions;
    }
    Ok(json!({ "id": thread_key(s, root), "comment": comment_key(s, id) }))
}

/// `comment.resolve`: resolves (or with `resolved: false` reopens) a thread; the flag is the
/// thread's first comment's.
fn resolve_thread(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, true)?;
    let c = s.doc.comments.get_mut(&root).ok_or_else(|| CmdError::Params("`id`: no such comment".into()))?;
    c.resolved = p::bool(v, "resolved").unwrap_or(true);
    let resolved = c.resolved;
    Ok(json!({ "id": thread_key(s, root), "resolved": resolved }))
}

/// The thread of `ids`, which `root` opens, is opened by its first reply from now on: that takes the
/// thread's range and whether it is resolved, and the other replies answer it.
fn open_with_the_first_reply(s: &mut Session, root: u32, ids: &[u32]) -> Result<(), CmdError> {
    let Some(first) = ids.iter().copied().find(|id| *id != root) else { return Ok(()) };
    // A reply read from a file has a range of its own; the thread's takes its place.
    if comment_ends(s).contains_key(&root) {
        remove_anchors(s, &[first])?;
        rename_anchors(s, root, first)?;
    }
    let resolved = s.doc.comments.get(&root).is_some_and(|c| c.resolved);
    for (id, c) in s.doc.comments.iter_mut() {
        if *id == first {
            c.parent = None;
            c.resolved = resolved;
        } else if c.parent == Some(root) {
            c.parent = Some(first);
        }
    }
    Ok(())
}

/// Makes the range markers of comment `from` those of comment `to`, where they are.
fn rename_anchors(s: &mut Session, from: u32, to: u32) -> Result<(), CmdError> {
    let ends = comment_ends(s).get(&from).cloned().unwrap_or_default();
    for (at, start) in [(ends.1, false), (ends.0, true)] {
        let Some(at) = at else { continue };
        let para = s.doc.para_mut(at.story, &at.path)?;
        let props = para.props_of_char(at.off).clone();
        para.delete(at.off, at.off + kition_doc_doc::para::OBJ.len_utf8())?;
        let marker = if start { InlineObject::CommentStart { id: to } } else { InlineObject::CommentEnd { id: to } };
        s.doc.insert_object(&at, marker, &props)?;
    }
    Ok(())
}

/// `comment.delete`: one comment (`comment`; the thread stays with the others, its range too), or
/// the whole thread with its range, or with `all` every thread.
fn delete_from_thread(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "all").unwrap_or(false) {
        if s.comment_only {
            return Err(CmdError::Disabled("comment.delete: deleting every comment is an editor's; the document is open for commenting only".into()));
        }
        let ids: Vec<u32> = s.doc.comments.keys().copied().collect();
        let deleted: Vec<Value> = ids.iter().map(|id| comment_key(s, *id)).collect();
        remove_comments(s, &ids)?;
        return Ok(json!({ "deleted": deleted }));
    }
    let root = named_thread(s, v, true)?;
    let named = if v.get("comment").is_some_and(|c| !c.is_null()) { Some(comment_param(s, v, "comment")?) } else { None };
    let mut ids: Vec<u32> = s.doc.comments.keys().copied().filter(|id| thread_root(s, *id) == root).collect();
    ids.sort_unstable();
    let answered = ids.iter().any(|id| *id != root);
    let comment = named.unwrap_or(root);
    if comment == root && (named.is_none() || !answered) {
        // A thread goes with its replies: a commenter deletes it only when every comment is theirs.
        may_change(s, &ids, "comment.delete")?;
        let deleted: Vec<Value> = ids.iter().map(|id| comment_key(s, *id)).collect();
        remove_comments(s, &ids)?;
        return Ok(json!({ "deleted": deleted }));
    }
    if thread_root(s, comment) != root {
        return Err(CmdError::Params("`comment` is not in this thread".into()));
    }
    may_change(s, &[comment], "comment.delete")?;
    if comment == root {
        // The words the thread began with go; the answers stay, the first of them opening it.
        let deleted = comment_key(s, root);
        open_with_the_first_reply(s, root, &ids)?;
        remove_comments(s, &[root])?;
        return Ok(json!({ "deleted": [deleted] }));
    }
    // Its own replies answer the thread from now on.
    let parent = s.doc.comments.get(&comment).and_then(|c| c.parent);
    for c in s.doc.comments.values_mut() {
        if c.parent == Some(comment) {
            c.parent = parent;
        }
    }
    let deleted = comment_key(s, comment);
    remove_comments(s, &[comment])?;
    Ok(json!({ "deleted": [deleted] }))
}

/// `comment.move`: the thread's range moved to `anchor`.
fn move_thread(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, false)?;
    let Some((a, b)) = anchored_range(s, v)? else {
        return Err(CmdError::Params("comment.move: `anchor` is required, the range to move the thread to: {\"ids\": [<paragraph id>], \"range\"?: {\"start\": n, \"end\": n}, \"quote\"?: string} as comment.anchor answers it".into()));
    };
    if a.story != b.story || b < a {
        return Err(CmdError::Params("`anchor`: the range must run forward in one story".into()));
    }
    outside_comments(s, &a)?;
    // Where the range goes, counted in the story's text without this thread's markers.
    let (from, to) = (super::anchors::index_of(s, &a), super::anchors::index_of(s, &b));
    // A commenter moves a thread only when every comment in it is theirs.
    let ids: Vec<u32> = s.doc.comments.keys().copied().filter(|id| thread_root(s, *id) == root).collect();
    may_change(s, &ids, "comment.move")?;
    remove_anchors(s, &[root])?;
    let (Some(a), Some(b)) = (super::anchors::pos_at(s, a.story, from), super::anchors::pos_at(s, a.story, to)) else {
        return Err(CmdError::Params("`anchor`: no such place in the document".into()));
    };
    let props = Default::default();
    s.doc.insert_object(&b, InlineObject::CommentEnd { id: root }, &props)?;
    s.doc.insert_object(&a, InlineObject::CommentStart { id: root }, &props)?;
    s.clamp_selection();
    Ok(json!({ "id": thread_key(s, root) }))
}

/// Selects thread `root`'s range (its start, without an end).
fn select_thread(s: &mut Session, root: u32) {
    let ends = comment_ends(s);
    let Some((start, end)) = ends.get(&root).cloned() else { return };
    match (start, end) {
        (Some(a), Some(b)) if a.story == b.story && a <= b => s.sel = Selection { anchor: a, focus: b },
        (Some(a), _) | (None, Some(a)) => s.sel = Selection::caret(a),
        (None, None) => {}
    }
}

/// `comment.goto`: selects the thread's range.
fn goto_thread(s: &mut Session, v: &Value) -> CmdResult {
    let root = named_thread(s, v, false)?;
    select_thread(s, root);
    sel_result(s)
}

#[cfg(test)]
mod tests {
    use kition_doc_doc::Document;
    use kition_doc_layout::display::{DisplayOptions, Draw, page_display};
    use serde_json::{Value, json};

    use super::{comment_tool_id, comments_listed, thread_tool_id};
    use crate::Session;

    /// What the first page draws with the session's Track Changes Options.
    fn draws(s: &mut Session) -> (Vec<Draw>, f32) {
        let l = s.layout();
        let page = &l.pages[0];
        let opts = DisplayOptions { revisions: s.prefs.markup.clone(), ..Default::default() };
        (page_display(&s.doc, page, &opts), page.body.x)
    }

    fn glyph_colors(d: &[Draw]) -> Vec<(kition_doc_doc::Rgb, bool)> {
        d.iter().filter_map(|x| if let Draw::Glyphs { color, synth_bold, .. } = x { Some((*color, *synth_bold)) } else { None }).collect()
    }

    fn lines(d: &[Draw]) -> Vec<(f32, f32, f32, f32)> {
        d.iter().filter_map(|x| if let Draw::Line { x0, y0, x1, y1, .. } = x { Some((*x0, *y0, *x1, *y1)) } else { None }).collect()
    }

    /// A comment's number in the session (`w:id`), past its 32 bits or not, names no comment:
    /// neither bare, nor as `t<n>`/`c<n>`, nor as a thread id holding a number. Only the ids
    /// comment.list gives (`thread:<object id>`, `comment:<object id>`) do.
    #[test]
    fn a_comment_number_names_no_comment() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
        s.run("comment.add", &json!({"body": "first"})).unwrap();
        let first = *s.doc.comments.keys().next().unwrap();
        let past = u64::from(first) + (1u64 << 32);
        for id in [
            json!(first),
            json!(past),
            json!(format!("t{first}")),
            json!(format!("c{first}")),
            json!(format!("t{past}")),
            json!(format!("thread:{first}")),
        ] {
            assert!(s.run("comment.delete", &json!({"id": id})).is_err(), "{id}");
            assert!(s.run("comment.reply", &json!({"id": id, "body": "x"})).is_err(), "{id}");
            assert!(s.run("comment.resolve", &json!({"id": id})).is_err(), "{id}");
        }
        assert_eq!(s.doc.comments.len(), 1);
        assert!(!s.doc.comments[&first].resolved);
    }

    /// comment.list, every answer and the comments part name a thread `thread:<id>` and a
    /// comment `comment:<id>`, the ids of their `CommentThread` and `Comment` objects in the KDM
    /// state, never the `.docx`'s own ids; the commands take those ids and no other form (a bare
    /// object id, a session number, one kind's id for the other's).
    #[test]
    fn ids_are_thread_and_comment_kdm_object_ids_and_only_those_forms_are_taken() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
        let added = s.run("comment.add", &json!({"body": "first"})).unwrap();
        let (thread, first) = (added["id"].as_str().unwrap().to_owned(), added["comment"].as_str().unwrap().to_owned());
        let root = *s.doc.comments.keys().next().unwrap();
        assert_eq!(Some(thread.clone()), thread_tool_id(&s, root), "{added}");
        assert_eq!(Some(first.clone()), comment_tool_id(&s, root), "{added}");
        assert!(thread.starts_with("thread:") && first.starts_with("comment:"), "{added}");
        let objects: Vec<String> = s.kdm().unwrap().kdm_state().objects_of_type("CommentThread").into_iter().map(|o| format!("thread:{o}")).collect();
        assert_eq!(objects, std::slice::from_ref(&thread), "the thread's id is its object's");
        let reply = s.run("comment.reply", &json!({"id": thread, "body": "second"})).unwrap();
        assert_eq!(reply["id"], json!(thread));
        let second = reply["comment"].as_str().unwrap().to_owned();
        assert!(second.starts_with("comment:") && second != first, "{reply}");
        let listed = s.run("comment.list", &json!({})).unwrap();
        assert_eq!(listed[0]["id"], json!(thread));
        let ids: Vec<&Value> = listed[0]["comments"].as_array().unwrap().iter().map(|c| &c["id"]).collect();
        assert_eq!(ids, [&json!(first), &json!(second)]);
        assert!(listed[0].get("toolId").is_none() && listed[0]["comments"][0].get("toolId").is_none(), "one id each: {listed}");
        let part = comments_listed(&s);
        let parted: Vec<&Value> = part["threads"][0]["comments"].as_array().unwrap().iter().map(|c| &c["id"]).collect();
        assert_eq!(parted, [&json!(first), &json!(second)], "the comments part carries the same ids");
        // Refused: a bare object id, a comment's id for a thread's and the other way round, the
        // file's durable id.
        let bare = thread.trim_start_matches("thread:").to_owned();
        let durable = format!("thread:{}", s.doc.comments[&root].durable_id);
        for id in [json!(bare), json!(first), json!(durable)] {
            assert!(s.run("comment.reply", &json!({"id": id, "body": "x"})).is_err(), "{id} names no thread");
        }
        let bare_comment = second.trim_start_matches("comment:").to_owned();
        for comment in [json!(bare_comment), json!(thread)] {
            assert!(s.run("comment.edit", &json!({"id": thread, "comment": comment, "body": "x"})).is_err(), "{comment} names no comment");
        }
        // An edit by the ids comment.list gives.
        let edited = s.run("comment.edit", &json!({"id": thread, "comment": second, "body": "changed"})).unwrap();
        assert_eq!(edited, json!({"id": thread, "comment": second}));
        assert_eq!(s.run("comment.list", &json!({})).unwrap()[0]["comments"][1]["body"], "changed");
        let deleted = s.run("comment.delete", &json!({"id": thread, "comment": second})).unwrap();
        assert_eq!(deleted, json!({"deleted": [second]}));
    }

    /// Delete and Resolve without an id act on the comment the selection is in; with the
    /// caret outside every comment's range they name no comment (they took the paragraph's first
    /// comment, wherever the caret was).
    #[test]
    fn a_comment_by_the_caret_is_the_one_the_caret_is_in() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
        s.run("comment.add", &json!({"body": "first"})).unwrap();
        // The caret in "about", outside the comment on "words".
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 18}, "focus": {"block": 0, "off": 18}})).unwrap();
        assert!(s.run("comment.delete", &json!({})).is_err());
        assert!(s.run("comment.resolve", &json!({})).is_err());
        assert_eq!(s.doc.comments.len(), 1);
        assert!(!s.doc.comments.values().any(|c| c.resolved));
        // The commented word selected whole (the focus at its end), and the caret inside it.
        // `off` counts characters: the comment's start mark before "words" is one.
        let focus = s.doc.para_at(&s.sel.focus).map(|p| p.text.find("words").map_or(0, |i| p.text[..i].chars().count() + 5)).unwrap_or(0);
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": focus}})).unwrap();
        s.run("comment.resolve", &json!({})).unwrap();
        assert!(s.doc.comments.values().all(|c| c.resolved));
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 3}})).unwrap();
        s.run("comment.delete", &json!({})).unwrap();
        assert!(s.doc.comments.is_empty());
    }

    /// A new comment's marks go in around the selected text, and the selection stays on that
    /// text: it ran one character short of it (the start mark counts one), so Right put the
    /// caret inside the word and the next key typed there.
    #[test]
    fn the_commented_text_stays_selected_after_a_new_comment() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 9}, "focus": {"block": 0, "off": 13}})).unwrap();
        s.run("comment.add", &json!({"body": "first"})).unwrap();
        assert_eq!(s.run("file.selection", &json!({})).unwrap()["text"], "talk");
        s.run("caret.right", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "X"})).unwrap();
        let text: String = body_para(&s).text.chars().filter(|&c| c != kition_doc_doc::para::OBJ).collect();
        assert_eq!(text, "words to talkX about");
    }

    /// Resolve without an id, with the selection in a reply's own range (a file may give a reply
    /// one elsewhere), resolves the reply's thread: the flag is the thread's.
    #[test]
    fn resolving_a_reply_resolves_its_thread() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        // Offsets count a comment's marks: two of them stand before "talk" once "words" has one.
        for (from, to) in [(0, 5), (11, 15)] {
            s.run("select.range", &json!({"anchor": {"block": 0, "off": from}, "focus": {"block": 0, "off": to}})).unwrap();
            s.run("comment.add", &json!({"body": "note"})).unwrap();
        }
        let ids: Vec<u32> = s.doc.comments.keys().copied().collect();
        let (first, reply) = (ids[0], ids[1]);
        s.doc.comments.get_mut(&reply).unwrap().parent = Some(first);
        assert_eq!(super::comment_at_caret(&s), Some(reply), "the selection is in the reply's own range");
        s.run("comment.resolve", &json!({})).unwrap();
        assert!(s.doc.comments[&first].resolved);
        assert!(!s.doc.comments[&reply].resolved);
    }

    /// Resolving a thread sets the flag on its first comment (Word keeps it there), not on a
    /// reply; a reply's id names no thread.
    #[test]
    fn resolving_a_thread_flags_its_first_comment() {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": "words to talk about"})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
        let thread = s.run("comment.add", &json!({"body": "first"})).unwrap()["id"].clone();
        let first = *s.doc.comments.keys().next().unwrap();
        let answer = s.run("comment.reply", &json!({"id": thread, "body": "reply"})).unwrap();
        let reply = *s.doc.comments.iter().find(|(_, c)| c.parent == Some(first)).unwrap().0;
        assert!(s.run("comment.resolve", &json!({"id": answer["comment"]})).is_err(), "a reply's id names no thread");
        s.run("comment.resolve", &json!({"id": thread})).unwrap();
        assert!(s.doc.comments[&first].resolved);
        assert!(!s.doc.comments[&reply].resolved);
    }

    /// Track Changes Options change how an insertion and a deletion are drawn, the bar
    /// beside changed lines, and whether deletions take room.
    #[test]
    fn tracking_options_change_how_revisions_are_drawn() {
        let mut s = Session::new(Document::new());
        // No proofing squiggles among the lines.
        s.view.proofing = false;
        s.run("file.setText", &json!({"text": "keep gone"})).unwrap();
        s.run("change.track", &json!({"value": true})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "new "})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 9}, "focus": {"block": 0, "off": 13}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();

        // Defaults: underlined insertion and struck deletion in the author's colour, a bar left of
        // the text.
        let (d, body_x) = draws(&mut s);
        let bars: Vec<_> = lines(&d).into_iter().filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x).collect();
        assert_eq!(bars.len(), 1, "one changed line, one bar in the left margin");
        let horizontal = lines(&d).into_iter().filter(|(_, y0, _, y1)| y0 == y1).count();
        assert_eq!(horizontal, 2, "an underline and a strikethrough: {:?}", lines(&d));
        let author = glyph_colors(&d).iter().filter(|(c, _)| *c != kition_doc_doc::Rgb::BLACK).count();
        assert!(author >= 2, "insertion and deletion in the author's colour");

        // Bold, fixed-colour insertions; hidden deletions; no bars.
        let r = s
            .run(
                "change.options",
                &json!({"insertMark": "bold", "insertColor": {"rgb": "#00AA00"}, "deleteMark": "hidden", "changedLines": "none", "balloons": "inline"}),
            )
            .unwrap();
        assert_eq!((r["insertMark"].as_str(), &r["deleteColor"], r["balloons"].as_str()), (Some("bold"), &json!({"auto": true}), Some("inline")));
        let (d, _) = draws(&mut s);
        assert!(lines(&d).is_empty(), "no underline, no strikethrough, no bar: {:?}", lines(&d));
        assert!(glyph_colors(&d).contains(&(kition_doc_doc::Rgb(0, 0xAA, 0), true)), "a bold green insertion");
        let text: String = d.iter().filter_map(|x| if let Draw::Glyphs { text, .. } = x { Some(text.as_str()) } else { None }).collect();
        assert!(!text.contains("gone"), "the deletion takes no room: {text:?}");

        // Unknown choices are refused; reading changes nothing.
        assert!(s.run("change.options", &json!({"deleteMark": "sparkles"})).is_err());
        assert_eq!(s.run("change.options", &json!({})).unwrap()["insertColor"], json!({"rgb": "#00AA00"}));
    }

    fn body_para(s: &Session) -> &kition_doc_doc::Paragraph {
        s.doc.para(kition_doc_doc::StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap()
    }

    /// "plain words here" with "words" made bold, then 14 pt, and the paragraph centred, under
    /// Track Changes by Ana.
    fn formatted_while_tracking() -> Session {
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.author = "Ana".into();
        s.run("file.setText", &json!({"text": "plain words here"})).unwrap();
        // Untracked formatting is no revision.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 12}, "focus": {"block": 0, "off": 16}})).unwrap();
        s.run("format.italic", &json!({})).unwrap();
        assert!(body_para(&s).runs.iter().all(|r| r.props.fmt_change.is_none()));
        s.run("change.track", &json!({"value": true})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        s.run("format.fontSize", &json!({"fontSize": 14})).unwrap();
        s.run("format.alignCenter", &json!({})).unwrap();
        s
    }

    /// Formatting with Track Changes on records the formatting before the author's first
    /// change; it's listed in the Reviewing Pane and marked by a bar beside the line.
    #[test]
    fn formatting_is_tracked_while_tracking_changes() {
        let mut s = formatted_while_tracking();
        let p = body_para(&s);
        let ch = p.props_of_char(6).fmt_change.as_deref().expect("a formatting change on \"words\"");
        assert_eq!((ch.old.bold, ch.old.size), (None, None), "the formatting before the first change is kept");
        let rev = &s.doc.revisions[ch.rev as usize];
        assert_eq!((rev.kind, rev.author.as_str()), (kition_doc_doc::RevisionKind::Format, "Ana"));
        assert!(p.props_of_char(0).fmt_change.is_none() && p.props_of_char(13).fmt_change.is_none());
        assert_eq!(p.props.fmt_change.as_deref().map(|c| c.old.align), Some(None));

        let list = s.run("change.list", &json!({})).unwrap();
        let desc: Vec<&str> = list.as_array().unwrap().iter().filter(|c| c["kind"] == "format").filter_map(|c| c["description"].as_str()).collect();
        assert_eq!(desc, ["Formatted: Align: center", "Formatted: Bold, Font size: 14"], "{list:#}");

        let (d, body_x) = draws(&mut s);
        let bars = lines(&d).into_iter().filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x).count();
        assert_eq!(bars, 1, "one changed line, one bar");

        // Formatting changed back is no change any more.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
        s.run("format.set", &json!({"props": {"bold": false}})).unwrap();
        s.run("format.fontSize", &json!({"fontSize": 11})).unwrap();
        assert!(body_para(&s).props_of_char(6).fmt_change.is_some(), "explicit Not Bold and 11 pt differ from inherited");
    }

    /// Rejecting restores the formatting before the change; accepting keeps the new
    /// formatting and drops the record. Both find formatting changes at the caret too.
    #[test]
    fn formatting_changes_are_accepted_and_rejected() {
        let mut s = formatted_while_tracking();
        s.run("change.rejectAll", &json!({})).unwrap();
        let p = body_para(&s);
        let c = p.props_of_char(6);
        assert_eq!((c.bold, c.size, c.fmt_change.is_none()), (None, None, true));
        assert_eq!((p.props.align, p.props.fmt_change.is_none()), (None, true));
        assert_eq!(p.props_of_char(13).italic, Some(true), "untracked formatting stays");

        s.run("edit.undo", &json!({})).unwrap();
        // Accept at the caret: just the run's change.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 8}})).unwrap();
        s.run("change.accept", &json!({})).unwrap();
        let p = body_para(&s);
        assert_eq!((p.props_of_char(6).bold, p.props_of_char(6).fmt_change.is_none()), (Some(true), true));
        assert!(p.props.fmt_change.is_some(), "the paragraph's change is still there");
        s.run("change.acceptAll", &json!({})).unwrap();
        let p = body_para(&s);
        assert_eq!((p.props.align, p.props.fmt_change.is_none()), (Some(kition_doc_doc::props::Align::Center), true));
        assert!(s.run("change.list", &json!({})).unwrap().as_array().unwrap().is_empty());
    }
}
