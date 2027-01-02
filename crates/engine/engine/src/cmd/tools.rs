//! Tools and the long tail: Repeat, AutoCorrect, Compare, accessibility checker,
//! document inspector, restrict editing, versions, Quick Parts, and more.

use std::collections::BTreeMap;
use std::sync::Arc;

use kition_doc_doc::para::{COLUMN_BREAK, InlineObject, PAGE_BREAK};
use kition_doc_doc::props::{CharProps, NumRef};
use kition_doc_doc::table::MAX_COLS;
use kition_doc_doc::{Block, Blocks, Document, Paragraph, Pos, RevisionKind, StoryRef, para_block};
use kition_doc_docx::glossary::{self, Gallery, Saved};
use serde_json::{Value, json};

use super::insert::MAX_INSERT_ROWS;
use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Built-in AutoCorrect replacements (our own list of common typos and symbols).
pub const AUTOCORRECT: &[(&str, &str)] = &[
    ("teh", "the"),
    ("adn", "and"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("seperate", "separate"),
    ("definately", "definitely"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("wich", "which"),
    ("becuase", "because"),
    ("thier", "their"),
    ("alot", "a lot"),
    ("accomodate", "accommodate"),
    ("acheive", "achieve"),
    ("beleive", "believe"),
    ("calender", "calendar"),
    ("goverment", "government"),
    ("tommorow", "tomorrow"),
    ("wierd", "weird"),
    ("i", "I"),
    ("dont", "don't"),
    ("cant", "can't"),
    ("wont", "won't"),
    ("didnt", "didn't"),
    ("doesnt", "doesn't"),
    ("isnt", "isn't"),
    ("(c)", "©"),
    ("(r)", "®"),
    ("(tm)", "™"),
    ("...", "…"),
    ("->", "→"),
    ("<-", "←"),
    ("=>", "⇒"),
    (":)", "☺"),
    ("1/2", "½"),
    ("1/4", "¼"),
    ("3/4", "¾"),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.repeat", "Repeat", "Quick Access Toolbar", |s, _| {
            let Some((id, params)) = s.last_command.clone() else { return Err(CmdError::Failed("nothing to repeat".into())) };
            s.run(&id, &params)
        })
        .key("F4")
        .pure(),
        CommandSpec::new("autocorrect.options", "AutoCorrect Options", "File › Options › Proofing", |s, v| {
            if let Some(b) = p::bool(v, "enabled") {
                s.autocorrect_on = b;
            }
            if let (Some(f), Some(t)) =
                (v.get("add").and_then(|a| a.get("from")).and_then(Value::as_str), v.get("add").and_then(|a| a.get("to")).and_then(Value::as_str))
            {
                s.autocorrect_user.retain(|(a, _)| a != f);
                s.autocorrect_user.push((f.to_string(), t.to_string()));
            }
            Ok(json!({"enabled": s.autocorrect_on, "entries": AUTOCORRECT.len() + s.autocorrect_user.len(), "user": s.autocorrect_user}))
        })
        .params(r#"{"enabled"?: bool, "add"?: {"from": string, "to": string}}"#)
        .pure(),
        CommandSpec::new("file.compare", "Compare", "Review › Compare", compare).params(r#"{"path"?: string, "text"?: string (revised version)}"#),
        CommandSpec::new("file.combine", "Combine", "Review › Compare", compare).params(r#"{"path"?: string}"#),
        CommandSpec::new("file.accessibility", "Check Accessibility", "Review › Accessibility", accessibility).pure(),
        CommandSpec::new("file.removeHiddenContent", "Inspect Document", "File › Info", inspect_doc)
            .params(r#"{"remove"?: ["comments", "revisions", "properties", "hidden", "headers"]}"#),
        CommandSpec::new("file.restrictEditing", "Restrict Editing", "Review › Protect", |s, v| {
            let mode = p::str(v, "mode").unwrap_or("readOnly").to_string();
            s.doc.settings.protection = if mode == "none" { None } else { Some(mode.clone()) };
            if mode == "trackedChanges" {
                s.doc.settings.track_changes = true;
            }
            Ok(json!({"protection": s.doc.settings.protection}))
        })
        .params(r#"{"mode": "none|readOnly|comments|trackedChanges|forms"}"#),
        CommandSpec::new("file.protect", "Protect Document", "File › Info", |s, v| {
            let mode = p::str(v, "mode").unwrap_or("readOnly");
            s.run("file.restrictEditing", &json!({"mode": mode}))
        })
        .params(r#"{"mode": "none|readOnly|comments|trackedChanges"}"#),
        CommandSpec::new("file.versions", "Version History", "File › Info", |s, v| {
            if let Some(label) = p::str(v, "save") {
                s.versions.push((label.to_string(), super::now_iso(), s.doc.clone()));
                if s.versions.len() > 50 {
                    s.versions.remove(0);
                }
            }
            if let Some(i) = p::u64(v, "restore") {
                let (_, _, d) = s.versions.get(i as usize).cloned().ok_or_else(|| {
                    CmdError::Params(format!(
                        "no version {i}; `restore` is an index from 0 into the {} saved versions the command lists",
                        s.versions.len()
                    ))
                })?;
                s.checkpoint("Restore Version");
                s.doc = d;
                s.touch();
                s.clamp_selection();
            }
            Ok(Value::Array(s.versions.iter().enumerate().map(|(i, (l, d, _))| json!({"index": i, "label": l, "date": d})).collect()))
        })
        .params(r#"{"save"?: label, "restore"?: index}"#),
        CommandSpec::new("file.recover", "Recover Unsaved Documents", "File › Info", |s, _| {
            Ok(Value::Array(s.versions.iter().enumerate().map(|(i, (l, d, _))| json!({"index": i, "label": l, "date": d})).collect()))
        })
        .pure(),
        CommandSpec::new("file.autosave", "AutoSave", "Quick Access Toolbar", |s, v| {
            s.autosave = p::bool(v, "value").unwrap_or(!s.autosave);
            Ok(json!({"value": s.autosave}))
        })
        .pure(),
        CommandSpec::new("file.compatibility", "Check Compatibility", "File › Info", |s, _| {
            let mut issues = Vec::new();
            if s.doc.para_paths(StoryRef::Body).iter().any(|p| {
                s.doc
                    .para(StoryRef::Body, p)
                    .is_some_and(|x| x.objects.iter().any(|o| matches!(o, InlineObject::Opaque { xml, .. } if !xml.is_empty())))
            }) {
                issues.push("Some embedded objects from the original file are shown as text only.");
            }
            Ok(json!({"issues": issues}))
        })
        .pure(),
        CommandSpec::new("file.share", "Share", "File", |s, _| {
            s.ui_requests.push(json!({"open": "saveAs"}));
            Ok(json!({"hint": "Save or export a copy (PDF, Word document) to share it."}))
        })
        .pure(),
        CommandSpec::new("quickPart.insert", "Quick Parts", "Insert › Text", quick_part)
            .moves_only_when(lists_parts)
            .params(r#"{"save"?: name (from the selection), "insert"?: name, "delete"?: name, "gallery"?: "quickParts|autoText|customQuickParts|customAutoText" (the one the part to insert or delete is in, where several have its name), "category"?: string (the one it is in, where several in a gallery have its name)} → list"#),
        CommandSpec::new("autoText.insert", "AutoText", "Insert › Text › Quick Parts", auto_text)
            .moves_only_when(lists_parts)
            .params(r#"{"save"?: name, "insert"?: name, "delete"?: name, "gallery"?: "quickParts|autoText|customQuickParts|customAutoText", "category"?: string} → list"#),
        CommandSpec::new("field.insertDocProperty", "Document Property", "Insert › Text › Quick Parts", |s, v| {
            let name = match v.get("name") {
                None | Some(Value::Null) => "title".to_string(),
                Some(Value::String(name)) => name.clone(),
                Some(other) => {
                    return Err(CmdError::Params(format!(
                        "field.insertDocProperty: `name` is one of title, author, subject, keywords, comments, category; got {other}"
                    )));
                }
            };
            let c = &s.doc.properties;
            let val = match name.as_str() {
                "title" => c.title.clone(),
                "author" | "creator" => c.author.clone(),
                "subject" => c.subject.clone(),
                "keywords" => c.keywords.clone(),
                "comments" | "description" => c.description.clone(),
                "category" => c.category.clone(),
                _ => {
                    return Err(CmdError::Params(format!(
                        "field.insertDocProperty: `name` is one of title, author, subject, keywords, comments, category; got `{name}`"
                    )));
                }
            };
            let instr = match name.as_str() {
                "author" | "creator" => "AUTHOR".to_string(),
                "title" => "TITLE".to_string(),
                other => format!("DOCPROPERTY {other}"),
            };
            let props = s.typing_props();
            let at = delete_selection(s)?;
            let end = s.doc.insert_object(
                &at,
                InlineObject::Field { instr, result: val, locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
                &props,
            )?;
            s.sel = Selection::caret(end);
            sel_result(s)
        })
        .params(r#"{"name": "title|author|subject|keywords|comments|category"}"#),
        CommandSpec::new("signatureLine.insert", "Signature Line", "Insert › Text", |s, v| {
            let signer = p::str(v, "signer").unwrap_or("").to_string();
            let title = p::str(v, "title").unwrap_or("").to_string();
            let at = delete_selection(s)?;
            let mut lines = vec!["X ______________________________".to_string()];
            if !signer.is_empty() {
                lines.push(signer);
            }
            if !title.is_empty() {
                lines.push(title);
            }
            let frag = kition_doc_doc::edit::Fragment {
                blocks: lines.iter().map(|l| Block::Para(Paragraph::with_text(l, CharProps::default()).styled("NoSpacing"))).collect(),
                ..Default::default()
            };
            let end = s.doc.insert_fragment(&at, &frag)?;
            s.sel = Selection::caret(end);
            sel_result(s)
        })
        .params(r#"{"signer"?: string, "title"?: string}"#),
        CommandSpec::new("object.insert", "Object", "Insert › Text", |s, v| {
            let path = p::req_str(v, "path")?;
            s.run("text.insertFromFile", &json!({"path": path}))
        })
        .params(r#"{"path": string}"#),
        CommandSpec::new("spreadsheet.insert", "Spreadsheet Table", "Insert › Tables", |s, v| {
            let csv = p::str(v, "csv").unwrap_or("A,B,C\n1,2,3\n4,5,6");
            let rows = super::mailings::parse_csv(csv);
            let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
            if rows.len() > MAX_INSERT_ROWS || cols > MAX_COLS {
                return Err(CmdError::Params(format!(
                    "spreadsheet.insert takes up to {MAX_INSERT_ROWS} rows and {MAX_COLS} columns. Split the CSV into smaller tables."
                )));
            }
            s.run("table.insert", &json!({"rows": rows.len().max(1), "columns": cols, "style": "GridTable1Light"}))?;
            let Some((tp, _, _)) = s.sel.focus.path.cell() else { return sel_result(s) };
            let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
            for (r, row) in rows.iter().enumerate() {
                for (c, val) in row.iter().enumerate() {
                    if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                        cell.blocks = vec![para_block(Paragraph::with_text(val, CharProps::default()))];
                    }
                }
            }
            sel_result(s)
        })
        .params(r#"{"csv"?: string}"#),
        CommandSpec::new("page.linkToPrevious", "Link to Previous", "Header & Footer › Navigation", |s, v| {
            let header = p::bool(v, "footer").map(|f| !f).unwrap_or(true);
            // The one it was in is linked already: there is another section's behind it.
            if super::page::in_a_header_given_up(s) {
                return Err(CmdError::Disabled(
                    "no section has this header or footer any more: open the section's own, or put the caret in its text".into(),
                ));
            }
            let block = super::page::section_block(s)?;
            let sect = s.doc.section_mut(block);
            if header {
                sect.headers = Default::default();
            } else {
                sect.footers = Default::default();
            }
            Ok(json!({"linked": true}))
        })
        .params(r#"{"footer"?: bool}"#),
        CommandSpec::new("headerFooter.next", "Next Section", "Header & Footer › Navigation", |s, _| hf_nav(s, 1)).pure(),
        CommandSpec::new("headerFooter.previous", "Previous Section", "Header & Footer › Navigation", |s, _| hf_nav(s, -1)).pure(),
        CommandSpec::new("headerFooter.position", "Header/Footer Position", "Header & Footer › Position", |s, v| {
            let (h, f) = (p::f32(v, "header"), p::f32(v, "footer"));
            let block = super::page::section_block(s)?;
            let sect = s.doc.section_mut(block);
            if let Some(h) = h {
                sect.header = h.clamp(0.0, 300.0);
            }
            if let Some(f) = f {
                sect.footer = f.clamp(0.0, 300.0);
            }
            Ok(json!({"header": sect.header, "footer": sect.footer}))
        })
        .params(r#"{"header"?: pt, "footer"?: pt}"#),
        CommandSpec::new("table.cellInsets", "Cell Margins", "Table Layout › Alignment", |s, v| {
            let Some((tp, _, _)) = s.sel.focus.path.cell() else { return Err(CmdError::Disabled("not in a table".into())) };
            let m = [
                p::f32(v, "top").unwrap_or(0.0),
                p::f32(v, "left").unwrap_or(5.4),
                p::f32(v, "bottom").unwrap_or(0.0),
                p::f32(v, "right").unwrap_or(5.4),
            ]
            .map(|x| x.clamp(0.0, 144.0));
            let story = s.sel.focus.story;
            s.doc.table_mut(story, &tp)?.props.cell_insets = Some(m);
            for path in s.doc.para_paths(story).into_iter().filter(|p| p.0.starts_with(&tp.0) && p.0.len() > tp.0.len()) {
                s.doc.para_mut(story, &path)?.touch();
            }
            sel_result(s)
        })
        .params(r#"{"top"?, "left"?, "bottom"?, "right"? (pt)}"#),
        CommandSpec::new("table.borderPainter", "Border Painter", "Table Design › Borders", |s, v| {
            s.run(
                "table.borders",
                &json!({"kind": p::str(v, "kind").unwrap_or("all"), "width": p::f32(v, "width").unwrap_or(0.5), "color": v.get("color").cloned().unwrap_or(Value::Null)}),
            )
        }),
        CommandSpec::new("paragraph.setNumberingValue", "Set Numbering Value", "Home › Paragraph › Numbering", |s, v| {
            let value = p::u64(v, "value").unwrap_or(1).clamp(0, 100_000) as u32;
            let f = s.sel.focus.clone();
            let n = s
                .doc
                .para_at(&f)
                .and_then(|x| x.props.numbering)
                .filter(|n| n.num != 0)
                .ok_or_else(|| CmdError::Failed("not in a numbered list".into()))?;
            let new = s.doc.numbering.restart(n.num).ok_or_else(|| CmdError::Failed("bad list".into()))?;
            if let Some(num) = s.doc.numbering.nums.iter_mut().find(|x| x.id == new) {
                num.start_overrides = vec![(n.level, value)];
            }
            let paths: Vec<_> = s.doc.para_paths(f.story).into_iter().filter(|q| *q >= f.path).collect();
            for path in paths {
                let para = s.doc.para_mut(f.story, &path)?;
                match para.props.numbering {
                    Some(x) if x.num == n.num => para.props.numbering = Some(NumRef { num: new, level: x.level }),
                    _ => break,
                }
                para.touch();
            }
            sel_result(s)
        })
        .params(r#"{"value": n}"#),
        CommandSpec::new("paragraph.defineBullet", "Define New Bullet", "Home › Paragraph › Bullets", |s, v| {
            let char = match v.get("char") {
                None | Some(Value::Null) => "★",
                Some(given) => given.as_str().filter(|c| c.chars().count() == 1).ok_or_else(|| {
                    CmdError::Params(format!("paragraph.defineBullet: `char` is the bullet, one character such as \"★\"; got {given}"))
                })?,
            };
            s.run("paragraph.bullets", &json!({"kind": char}))
        })
        .params(r#"{"char": string}"#),
        CommandSpec::new("paragraph.defineNumber", "Define New Number Format", "Home › Paragraph › Numbering", |s, v| {
            let fmt = super::lists::number_format(p::str(v, "format").unwrap_or("decimal"))?;
            let text = p::str(v, "text").unwrap_or("%1.").to_string();
            let start = p::u64(v, "start").unwrap_or(1).min(100_000) as u32;
            let id = s.doc.numbering.add_list(kition_doc_doc::ListKind::Numbered);
            if let Some(a) = s.doc.numbering.abstract_of(id).map(|a| a.id)
                && let Some(abs) = s.doc.numbering.abstracts.iter_mut().find(|x| x.id == a)
                && let Some(l) = abs.levels.first_mut()
            {
                l.format = fmt;
                l.text = text;
                l.start = start;
            }
            super::para::fmt(s, &|pp| {
                pp.numbering = Some(NumRef { num: id, level: 0 });
                pp.style = Some("ListParagraph".into());
            })
        })
        .params(r#"{"format": "decimal|upperRoman|lowerLetter…", "text"?: "%1.", "start"?: n}"#),
        CommandSpec::new("spelling.language", "Language", "Review › Language", |s, v| {
            let lang = p::str(v, "lang").unwrap_or("en-US").to_string();
            let no_proof = p::bool(v, "noProof");
            super::format::apply(s, &|c| {
                c.lang = Some(lang.clone());
                if let Some(np) = no_proof {
                    c.no_proof = Some(np);
                }
            })
        })
        .params(r#"{"lang": "en-US|en-GB|fr-FR|…", "noProof"?: bool}"#),
        CommandSpec::new("change.showMarkup", "Show Markup", "Review › Tracking", |s, v| {
            s.view.show_markup = p::bool(v, "value").unwrap_or(!s.view.show_markup);
            s.relayout();
            Ok(json!({"value": s.view.show_markup}))
        })
        .pure(),
        CommandSpec::new("spelling.editor", "Editor", "Home › Editor", |s, v| s.run("spelling.check", v)).pure(),
        CommandSpec::new("select.similar", "Select Text with Similar Formatting", "Home › Editing › Select", select_similar).pure(),
        CommandSpec::new("select.extend", "Extend Selection", "Editing › Selection", |s, _| {
            // F8 grows the selection: word → sentence → paragraph → document.
            let (a, b) = s.sel.ordered();
            let para_len = s.doc.para_at(&a).map(|x| x.len()).unwrap_or(0);
            let id = if a == b {
                "select.word"
            } else if a.path == b.path && (a.off > 0 || b.off < para_len) {
                if s.doc.para_at(&a).map(|x| x.sentence_at(a.off)) == Some((a.off, b.off)) { "select.paragraph" } else { "select.sentence" }
            } else {
                "edit.selectAll"
            };
            s.run(id, &json!({}))
        })
        .key("F8")
        .pure(),
        CommandSpec::new("theme.effects", "Effects", "Design › Document Formatting", |s, v| {
            s.doc.theme.name = format!("{} ({})", s.doc.theme.name.split(" (").next().unwrap_or("Classic"), p::str(v, "name").unwrap_or("Subtle"));
            sel_result(s)
        }),
        CommandSpec::new("view.immersive", "Focused Reading", "View › Immersive", |s, _| {
            s.view.read_mode = !s.view.read_mode;
            s.view.focus_mode = s.view.read_mode;
            Ok(json!({"value": s.view.read_mode}))
        })
        .pure(),
        CommandSpec::new("view.vertical", "Vertical", "View › Page Movement", |s, _| {
            s.view.multi_page = false;
            s.view.fit.clear();
            Ok(json!({"pageMovement": "vertical"}))
        })
        .pure(),
        CommandSpec::new("view.sideToSide", "Side to Side", "View › Page Movement", |s, _| {
            s.view.multi_page = true;
            s.view.fit = "multiplePages".into();
            Ok(json!({"pageMovement": "sideToSide"}))
        })
        .pure(),
    ]
}

/// Apply AutoCorrect to the word just before the caret (called after typing a space/punctuation):
/// replacements, then ordinal superscripts, web addresses as links and sentence capitals. An address
/// has punctuation inside it, so only a space finishes one; typed in it, a full stop or a colon
/// changes nothing.
pub fn autocorrect(s: &mut Session) -> Result<(), CmdError> {
    autocorrect_word(s, false)
}

/// AutoCorrect the word ending at the caret; `on_enter` means Enter finished it (no trigger
/// character was typed).
pub fn autocorrect_word(s: &mut Session, on_enter: bool) -> Result<(), CmdError> {
    if !s.autocorrect_on {
        return Ok(());
    }
    let f = s.sel.focus.clone();
    let Some(text) = s.doc.para_at(&f).map(|p| p.text.clone()) else { return Ok(()) };
    let Some(before) = text.get(..f.off) else { return Ok(()) };
    let Some(last) = before.chars().next_back() else { return Ok(()) };
    if !(on_enter || last == ' ' || ",.;:!?".contains(last)) {
        return Ok(());
    }
    // Enter finishes the word before the breaks it is typed after.
    let trigger = if on_enter { before.len() - before.trim_end_matches([PAGE_BREAK, COLUMN_BREAK]).len() } else { last.len_utf8() };
    let Some(body) = before.get(..before.len() - trigger) else { return Ok(()) };
    let start = body.trim_end_matches(|c: char| !between_words(c)).len();
    let Some(word) = body.get(start..).map(str::to_string) else { return Ok(()) };
    if word.is_empty() {
        return Ok(());
    }
    let user = s.autocorrect_user.iter().find(|(a, _)| *a == word).map(|(_, b)| b.clone());
    let builtin = AUTOCORRECT
        .iter()
        .find(|(a, _)| {
            *a == word || (a.chars().all(|c| c.is_lowercase()) && word.to_lowercase() == *a && word.chars().next().is_some_and(char::is_uppercase))
        })
        .map(|(a, b)| {
            if *a != word && b.chars().next().is_some_and(char::is_lowercase) {
                let mut c = b.chars();
                c.next().map(|x| x.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
            } else {
                b.to_string()
            }
        });
    // A whole-word replacement, else "wait..." → "wait…".
    let (from, rep) = match user.or(builtin) {
        Some(r) => (start, Some(r)),
        None if word.len() > 3 && word.ends_with("...") => (start + word.len() - 3, Some("…".to_string())),
        None => (start, None),
    };
    let mut caret = f.off;
    if let Some(rep) = rep {
        let end = start + word.len();
        let para = s.doc.para_mut(f.story, &f.path)?;
        let props = para.props_of_char(from).clone();
        para.delete(from, end)?;
        para.insert_text(from, &rep, &props)?;
        caret = (f.off + rep.len()).saturating_sub(end - from);
        s.sel = Selection::caret(Pos { off: caret, ..f.clone() });
    }
    let end = caret.saturating_sub(trigger);
    let Some(word) = s.doc.para_at(&f).and_then(|p| p.text.get(start..end)).map(str::to_string) else { return Ok(()) };
    let at = |off: usize| Pos { off, ..f.clone() };
    // 1st, 22nd, 103rd → superscript suffix.
    if let Some(n) = ordinal_suffix(&word) {
        s.doc.format_range(&at(end - n), &at(end), &|c| c.vert_align = Some(kition_doc_doc::props::VertAlign::Superscript))?;
        return Ok(());
    }
    if is_address(&word) {
        if on_enter || last == ' ' {
            link_address(s, &f, start, caret, &word)?;
        }
        return Ok(());
    }
    if starts_sentence(text.get(..start).unwrap_or("")) && should_capitalize(&word, if on_enter { '\n' } else { last }) {
        let para = s.doc.para_mut(f.story, &f.path)?;
        if let Some(c) = word.chars().next() {
            let up: String = c.to_uppercase().collect();
            let props = para.props_of_char(start).clone();
            para.delete(start, start + c.len_utf8())?;
            para.insert_text(start, &up, &props)?;
            let off = (caret + up.len()).saturating_sub(c.len_utf8());
            s.sel = Selection::caret(Pos { off, ..f });
        }
    }
    Ok(())
}

/// Is `word` a web address?
fn is_address(word: &str) -> bool {
    let lower = address_link(word).0.to_ascii_lowercase();
    ["http://", "https://", "www."].iter().any(|start| lower.len() > start.len() && lower.starts_with(start)) && word.len() > 8
}

/// What of the web address `word` is the link, and where it leads. The punctuation after it is not its
/// own, Chinese punctuation with all that follows (a Chinese sentence goes on with no space); a closing
/// bracket is, when the address opened it.
fn address_link(word: &str) -> (&str, String) {
    let cjk = |c: char| matches!(c, '\u{3000}'..='\u{303F}' | '\u{FF01}'..='\u{FF0F}' | '\u{FF1A}'..='\u{FF20}' | '\u{FF3B}'..='\u{FF40}' | '\u{FF5B}'..='\u{FF65}');
    let mut url = word.split(cjk).next().unwrap_or(word);
    while let Some(last) = url.chars().next_back() {
        let after = match last {
            ')' => url.matches(')').count() > url.matches('(').count(),
            ']' => url.matches(']').count() > url.matches('[').count(),
            c => ".,;:!?\"'”’".contains(c),
        };
        if !after {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    let href = if word.to_ascii_lowercase().starts_with("www.") { format!("http://{url}") } else { url.to_string() };
    (url, href)
}

/// Makes the web address `word`, which begins at byte `start` of the paragraph of `f`, a link
/// (trailing punctuation stays outside); the caret is at `caret`.
fn link_address(s: &mut Session, f: &Pos, start: usize, caret: usize, word: &str) -> Result<(), CmdError> {
    // A link that goes on after the caret is divided here, not finished: its address stays.
    let linked = |off: usize| s.doc.para_at(f).filter(|p| off < p.len()).and_then(|p| p.props_of_char(off).link.as_ref());
    if linked(caret).is_some() && linked(caret) == linked(start) {
        return Ok(());
    }
    let (url, href) = address_link(word);
    let at = |off: usize| Pos { off, ..f.clone() };
    s.doc.format_range(&at(start), &at(start + url.len()), &|c| {
        c.link = Some(href.clone());
        c.style = Some("Hyperlink".into());
    })?;
    // Typing after the link isn't part of it (but keeps the text's other formatting).
    let mut after = s.doc.para_at(f).map(|p| p.props_of_char(start).clone()).unwrap_or_default();
    after.link = None;
    after.style = None;
    s.pending = Some(after);
    Ok(())
}

/// The web address a person's caret stands right after: where it begins, and its text. None when it
/// is a link to another address somebody gave it, or where the document's protection keeps the text as
/// it is (Tab only goes to the next cell there).
fn address_before(s: &Session) -> Option<(usize, String)> {
    let kept = matches!(s.doc.settings.protection.as_deref(), Some("readOnly" | "comments" | "forms"));
    if !s.autocorrect_on || !s.by_person() || !s.sel.is_collapsed() || kept {
        return None;
    }
    let f = &s.sel.focus;
    let para = s.doc.para_at(f)?;
    let before = para.text.get(..f.off)?;
    let start = before.trim_end_matches(|c: char| !between_words(c)).len();
    let word = before.get(start..)?;
    let typed = |to: &String| word.starts_with(to) || format!("http://{word}").starts_with(to);
    (is_address(word) && para.props_of_char(start).link.as_ref().is_none_or(typed)).then(|| (start, word.to_string()))
}

/// Whether the caret stands right after a web address that is not a link, all of it, yet
/// ([`end_address`] changes something).
pub(super) fn address_waits(s: &Session) -> bool {
    let Some((start, word)) = address_before(s) else { return false };
    let Some(para) = s.doc.para_at(&s.sel.focus) else { return false };
    let (url, href) = address_link(&word);
    para.run_ranges().any(|(range, c)| range.start < start + url.len() && range.end > start && c.link.as_deref() != Some(href.as_str()))
}

/// A tab or a break a person puts in after a web address ends it: all of it is the link. The other
/// corrections of a word wait for a space or Enter.
pub(super) fn end_address(s: &mut Session) -> Result<(), CmdError> {
    let Some((start, word)) = address_before(s) else { return Ok(()) };
    let f = s.sel.focus.clone();
    link_address(s, &f, start, f.off, &word)
}

/// Does `c` stand between two words? A page break is white space to Unicode, a column break is not.
pub(super) fn between_words(c: char) -> bool {
    c.is_whitespace() || c == COLUMN_BREAK
}

/// Byte length of an ordinal suffix to superscript ("1st" → 2), if `word` is a correct ordinal.
fn ordinal_suffix(word: &str) -> Option<usize> {
    let digits = word.find(|c: char| !c.is_ascii_digit())?;
    let (num, suffix) = word.split_at(digits);
    if num.is_empty() || num.len() > 9 {
        return None;
    }
    let n: u64 = num.parse().ok()?;
    let want = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    (suffix == want).then_some(2)
}

/// Abbreviations whose full stop doesn't end a sentence.
const NOT_SENTENCE_END: &[&str] = &[
    "e.g.", "i.e.", "etc.", "vs.", "cf.", "mr.", "mrs.", "ms.", "dr.", "st.", "no.", "approx.", "fig.", "p.", "pp.", "jr.", "sr.", "ca.", "inc.",
    "ltd.", "co.", "vol.", "a.m.", "p.m.",
];

/// Does a word typed after `before` (the paragraph text up to the word) begin a sentence?
fn starts_sentence(before: &str) -> bool {
    let t = before.trim_end_matches(between_words);
    if t.is_empty() {
        return true;
    }
    if t.len() == before.len() {
        return false; // no space between the previous text and the word
    }
    let t = t.trim_end_matches(|c: char| "\"'”’)]".contains(c));
    if !t.ends_with(['.', '!', '?']) || t.ends_with("..") || t.ends_with('…') {
        return false;
    }
    let prev = t.rsplit(between_words).next().unwrap_or(t).trim_start_matches(|c: char| "\"'“‘([".contains(c));
    let lower = prev.to_lowercase();
    // "J." (an initial) or a known abbreviation.
    let initial = prev.chars().count() == 2 && prev.chars().next().is_some_and(char::is_uppercase);
    !initial && !NOT_SENTENCE_END.contains(&lower.as_str())
}

/// Only plain lowercase words are capitalised (not "iPhone", "x2", file names or addresses).
fn should_capitalize(word: &str, next: char) -> bool {
    // A single letter before a full stop is a list label or an initial ("a.", "j.").
    if (next == '.' || word.ends_with('.')) && word.trim_end_matches('.').chars().count() < 2 {
        return false;
    }
    // The start of a web address, which has no capital.
    if matches!((word, next), ("http" | "https", ':') | ("www", '.')) {
        return false;
    }
    if word == "e.g." || word == "i.e." {
        return true;
    }
    word.chars().next().is_some_and(char::is_lowercase)
        && word.chars().all(|c| c.is_alphabetic() || "'’-.".contains(c))
        && !word.chars().any(char::is_uppercase)
        && !word.trim_end_matches('.').contains('.')
}

/// Compare the current document (original) with a revised one: the result shows the
/// differences as tracked insertions and deletions. Text is compared, and that of the document alone is
/// marked: a table stays as it is, and so do the objects of a changed paragraph and the look of its
/// words. The answer says how many tables are others in the revised one.
fn compare(s: &mut Session, v: &Value) -> CmdResult {
    // Plain text can only say what a field or equation showed. A revised document
    // can also say that its last field was replaced with literal text.
    let (file, objects) = if let Some(t) = p::str(v, "text") {
        super::check_text(t, false)?;
        (crate::io::Opening { doc: Document::from_text(t), ..Default::default() }, false)
    } else if let Some(path) = p::str(v, "path") {
        let path = std::path::Path::new(path);
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
        (crate::io::open_path_file(path, None).map_err(CmdError::Failed)?, !matches!(ext.as_str(), "txt" | "text" | ""))
    } else {
        return Err(CmdError::Params("`path` or `text` of the revised document is required".into()));
    };
    let crate::io::Opening { doc: mut revised, unread, flattened, .. } = file;
    let author = "Compare".to_string();
    let date = super::now_iso();
    s.doc.revisions.push(kition_doc_doc::Revision { kind: RevisionKind::Insert, author: author.clone(), date: date.clone() });
    let ins = (s.doc.revisions.len() - 1) as u32;
    s.doc.revisions.push(kition_doc_doc::Revision { kind: RevisionKind::Delete, author, date });
    let del = (s.doc.revisions.len() - 1) as u32;
    let old = std::mem::take(&mut s.doc.body);
    let ops = lcs_ops(&paragraph_keys(&old, objects), &paragraph_keys(&revised.body, objects));
    let (mut old, mut new) = (old.into_iter(), std::mem::take(&mut revised.body).into_iter());
    let mut stretch = Stretch { ins, del, objects, ..Default::default() };
    for op in ops {
        match op {
            Op::Same => {
                stretch.end();
                if let (Some(a), Some(b)) = (old.next(), new.next()) {
                    stretch.tables += usize::from(a.as_para().is_none() && !same_content((&s.doc, &*a), (&revised, &*b)));
                    stretch.out.push(a);
                }
            }
            Op::Del => stretch.old.extend(old.next()),
            Op::Ins => stretch.new.extend(new.next()),
        }
    }
    stretch.end();
    let Stretch { mut out, changes, tables, added, .. } = stretch;
    let mut resources = ComparedResources::default();
    for at in added {
        if let Some(block) = out.get_mut(at) {
            resources.block(&mut s.doc, &revised, Arc::make_mut(block))?;
        }
    }
    // A note can contain pictures, lists and a reference to its own number.
    while let Some((id, mut part)) = resources.pending.pop() {
        for block in &mut part.blocks {
            resources.block(&mut s.doc, &revised, Arc::make_mut(block))?;
        }
        s.doc.parts.insert(id, part);
    }
    // The last paragraph's end always stays: with paragraphs that came or went at the end of the
    // document, it is the break before each of them that did.
    let marks = |b: &Block| b.as_para().map(|p| (p.mark.ins, p.mark.del)).filter(|m| m.0 == Some(ins) || m.1 == Some(del));
    let whole = out.iter().rev().map_while(|b| marks(b)).count();
    for at in out.len() - whole..out.len() {
        let Some(own) = out.get(at).and_then(|b| marks(b)) else { continue };
        let mut set = |at: usize, f: &dyn Fn(&mut CharProps)| {
            if let Some(Block::Para(p)) = out.get_mut(at).map(Arc::make_mut) {
                f(&mut p.mark);
                p.touch();
            }
        };
        set(at, &|mark| (mark.ins, mark.del) = (None, None));
        if let Some(before) = at.checked_sub(1) {
            set(before, &|mark| (mark.ins, mark.del) = (own.0.or(mark.ins), own.1.or(mark.del)));
        }
    }
    s.doc.body = out;
    s.doc.ensure_nonempty();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    if tables > 0 {
        s.status = format!("{tables} tables are not the same and were not compared.");
    }
    let mut answer = json!({"changes": changes, "tablesNotCompared": tables});
    super::file::tell_not_read(&mut answer, &unread, flattened);
    Ok(answer)
}

/// What came of two documents compared, and the stretch between two blocks that are the same which
/// is being read: what the one has there, and the other.
#[derive(Default)]
struct Stretch {
    objects: bool,
    ins: u32,
    del: u32,
    old: Vec<Arc<Block>>,
    new: Vec<Arc<Block>>,
    out: Blocks,
    added: Vec<usize>,
    changes: usize,
    /// The tables that are others.
    tables: usize,
}

impl Stretch {
    /// The stretch goes to what came of it: the paragraphs of the two that stand for each other are
    /// compared word for word, and the others came or went whole.
    fn end(&mut self) {
        let (old, new) = (std::mem::take(&mut self.old), std::mem::take(&mut self.new));
        // The tables of the document stay; those of the other are counted.
        let came: Vec<Arc<Block>> = new.iter().filter(|b| b.as_para().is_some()).cloned().collect();
        self.tables += new.len() - came.len();
        let texts = |blocks: &[Arc<Block>]| blocks.iter().filter_map(|b| b.as_para()).map(Paragraph::plain_text).collect::<Vec<_>>();
        let mut pairs = alike_in_order(&texts(&old), &texts(&came)).into_iter().peekable();
        let mut came = came.into_iter().enumerate().peekable();
        let mut at = 0;
        for mut block in old {
            if block.as_para().is_none() {
                self.tables += 1;
                self.out.push(block);
                continue;
            }
            let pair = pairs.next_if(|(i, _)| *i == at).map(|(_, j)| j);
            at += 1;
            let Some(j) = pair else {
                self.mark(&mut block, false);
                self.out.push(block);
                continue;
            };
            while let Some((_, b)) = came.next_if(|(i, _)| *i < j) {
                self.came(b);
            }
            if let (Some((_, b)), Block::Para(a)) = (came.next(), Arc::make_mut(&mut block))
                && let Some(b) = b.as_para()
            {
                self.changes += usize::from(word_diff(a, b, self.ins, self.del, self.objects));
            }
            self.out.push(block);
        }
        for (_, b) in came {
            self.came(b);
        }
    }

    /// A paragraph of the other document that this one has not.
    fn came(&mut self, mut block: Arc<Block>) {
        self.mark(&mut block, true);
        self.added.push(self.out.len());
        self.out.push(block);
    }

    /// A whole paragraph came, or went.
    fn mark(&mut self, block: &mut Arc<Block>, came: bool) {
        let revision = if came { (Some(self.ins), None) } else { (None, Some(self.del)) };
        if let Block::Para(p) = Arc::make_mut(block) {
            let len = p.len();
            let _ = p.format(0, len, &|c| (c.ins, c.del) = revision);
            (p.mark.ins, p.mark.del) = revision;
            p.touch();
        }
        self.changes += 1;
    }
}

/// Resources used by whole paragraphs from the revised file. Each source id gets one
/// destination across the comparison, including inside notes and text boxes.
#[derive(Default)]
struct ComparedResources {
    media: BTreeMap<String, String>,
    lists: BTreeMap<u32, u32>,
    parts: BTreeMap<u32, u32>,
    pending: Vec<(u32, kition_doc_doc::Part)>,
}

impl ComparedResources {
    fn block(&mut self, doc: &mut Document, src: &Document, block: &mut Block) -> Result<(), CmdError> {
        match block {
            Block::Table(t) => {
                for child in t.rows.iter_mut().flat_map(|row| &mut row.cells).flat_map(|cell| &mut cell.blocks) {
                    self.block(doc, src, Arc::make_mut(child))?;
                }
            }
            Block::Para(p) => {
                p.props.para_id = None;
                if let Some(mut n) = src.styles.resolve_para(&p.props).numbering.filter(|n| n.num != 0) {
                    if let Some(id) = self.lists.get(&n.num) {
                        n.num = *id;
                    } else {
                        let missing = || CmdError::Failed(format!("Cannot copy list {} from the revised file.", n.num));
                        let mut list = src.numbering.num(n.num).cloned().ok_or_else(missing)?;
                        let mut def = src.numbering.abstract_of(n.num).cloned().ok_or_else(missing)?;
                        def.id = doc.numbering.abstracts.iter().map(|a| a.id).max().unwrap_or(0).checked_add(1).ok_or_else(missing)?;
                        list.abstract_id = def.id;
                        list.id = doc.numbering.nums.iter().map(|a| a.id).max().unwrap_or(0).checked_add(1).ok_or_else(missing)?;
                        self.lists.insert(n.num, list.id);
                        n.num = list.id;
                        doc.numbering.abstracts.push(def);
                        doc.numbering.nums.push(list);
                    }
                    p.props.numbering = Some(n);
                }
                for object in &mut p.objects {
                    self.object(doc, src, object)?;
                }
                p.touch();
            }
        }
        Ok(())
    }

    fn object(&mut self, doc: &mut Document, src: &Document, object: &mut InlineObject) -> Result<(), CmdError> {
        object.set_tool_uid(0);
        match object {
            InlineObject::Image { media, .. } => self.picture(doc, src, media)?,
            InlineObject::Graphic { graphic, .. } => {
                for item in &mut Arc::make_mut(graphic).items {
                    if let kition_doc_doc::graphic::GraphicItem::Image { media, .. } = item {
                        self.picture(doc, src, media)?;
                    }
                }
            }
            InlineObject::Group { children, .. } => {
                for child in children {
                    self.object(doc, src, &mut child.obj)?;
                }
            }
            InlineObject::NoteRef { id, .. } | InlineObject::Shape { story: Some(id), .. } => {
                if let Some(new) = self.parts.get(id) {
                    *id = *new;
                } else {
                    let part = src.parts.get(id).ok_or_else(|| CmdError::Failed(format!("The revised file is missing part {id}.")))?;
                    if doc.parts.last_key_value().is_some_and(|(&last, _)| last == u32::MAX) {
                        return Err(CmdError::Failed("There is no room for another document part.".into()));
                    }
                    let new = doc.add_part(part.kind, Vec::new());
                    self.parts.insert(*id, new);
                    self.pending.push((new, part.clone()));
                    *id = new;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn picture(&mut self, doc: &mut Document, src: &Document, key: &mut String) -> Result<(), CmdError> {
        if let Some(new) = self.media.get(key) {
            *key = new.clone();
        } else {
            let bytes = src
                .media
                .get(key)
                .filter(|b| !b.is_empty())
                .ok_or_else(|| CmdError::Failed(format!("The revised file is missing picture {key}.")))?;
            let ext = key.rsplit_once('.').map_or("png", |(_, ext)| ext);
            let new = doc.add_media(bytes.to_vec(), ext);
            self.media.insert(key.clone(), new.clone());
            *key = new;
        }
        Ok(())
    }
}

/// The most pairs of paragraphs of one stretch looked at for which are most alike.
const PAIRS: usize = 40_000;

/// Which of `a` stands for which of `b`, in the order of both: every one of the fewer stands for one of
/// the more, those that have the most in common for each other.
fn alike_in_order(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    if a.len() == b.len() || a.len().saturating_mul(b.len()) > PAIRS {
        return (0..a.len().min(b.len())).map(|i| (i, i)).collect();
    }
    // Two letters at a time, so that a text without blanks has words too.
    let parts = |text: &String| text.chars().zip(text.chars().skip(1)).collect::<std::collections::HashSet<_>>();
    let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let (few, many): (Vec<_>, Vec<_>) = (few.iter().map(parts).collect(), many.iter().map(parts).collect());
    let alike = |i: usize, j: usize| match (few.get(i), many.get(j)) {
        (Some(x), Some(y)) if !x.is_empty() || !y.is_empty() => 2000 * x.intersection(y).count() / (x.len() + y.len()),
        _ => 0,
    };
    // `best[i][j]`: how much the few from `i` on have in common with those of the many from `j` on.
    let spare = many.len() - few.len();
    let mut best = vec![vec![0usize; many.len() + 1]; few.len() + 1];
    let of = |best: &[Vec<usize>], i: usize, j: usize| best.get(i).and_then(|row| row.get(j)).copied().unwrap_or(0);
    for i in (0..few.len()).rev() {
        for j in (i..=i + spare).rev() {
            let both = alike(i, j) + of(&best, i + 1, j + 1);
            let value = if j < i + spare { both.max(of(&best, i, j + 1)) } else { both };
            if let Some(cell) = best.get_mut(i).and_then(|row| row.get_mut(j)) {
                *cell = value;
            }
        }
    }
    let (mut pairs, mut j) = (Vec::with_capacity(few.len()), 0);
    for i in 0..few.len() {
        // With as much in common, the last of what went and the first of what came.
        while j < i + spare {
            let (this, later) = (alike(i, j) + of(&best, i + 1, j + 1), of(&best, i, j + 1));
            if this > later || (this == later && a.len() < b.len()) {
                break;
            }
            j += 1;
        }
        pairs.push(if a.len() < b.len() { (i, j) } else { (j, i) });
        j += 1;
    }
    pairs
}

/// Whether two blocks, each of its document, have the same in them: their text and the pictures, notes
/// and other objects in it, tables cell for cell.
fn same_content(a: (&Document, &Block), b: (&Document, &Block)) -> bool {
    let every = |x: &Blocks, y: &Blocks| x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_content((a.0, &**x), (b.0, &**y)));
    match (a.1, b.1) {
        (Block::Para(x), Block::Para(y)) => {
            // The ends of a comment or a bookmark are not in the text.
            let objects = |p: &Paragraph| p.objects.iter().filter(|o| !o.is_range_end()).cloned().collect::<Vec<_>>();
            let (of_x, of_y) = (objects(x), objects(y));
            x.plain_text() == y.plain_text() && of_x.len() == of_y.len() && of_x.iter().zip(&of_y).all(|(x, y)| same_object((a.0, x), (b.0, y)))
        }
        (Block::Table(x), Block::Table(y)) => {
            x.rows.len() == y.rows.len()
                && x.rows
                    .iter()
                    .zip(&y.rows)
                    .all(|(x, y)| x.cells.len() == y.cells.len() && x.cells.iter().zip(&y.cells).all(|(x, y)| every(&x.blocks, &y.blocks)))
        }
        _ => false,
    }
}

/// Whether two objects, each of its document, are the same but for the numbers the documents gave them:
/// their pictures byte for byte, the words of their text boxes or their note, and the rest of them.
fn same_object(a: (&Document, &InlineObject), b: (&Document, &InlineObject)) -> bool {
    let pictures = |(of, object): (&Document, &InlineObject)| {
        let mut all = Vec::new();
        object.pictures(&mut |key| all.push(of.media.get(key).cloned().ok_or_else(|| key.to_string())));
        all
    };
    let words = |(of, object): (&Document, &InlineObject)| {
        let note = if let InlineObject::NoteRef { id, .. } = object { Some(*id) } else { None };
        object.text_boxes().into_iter().chain(note).map(|id| of.plain_text(StoryRef::Part(id))).collect::<Vec<_>>()
    };
    let rest = |object: &InlineObject| serde_json::to_value(object).unwrap_or_default();
    pictures(a) == pictures(b) && words(a) == words(b) && same_but_for_numbers(&rest(a.1), &rest(b.1))
}

/// Whether two stored values are the same but for the numbers a document gives (KitModel M12) and what
/// a number loses when it is saved.
fn same_but_for_numbers(a: &Value, b: &Value) -> bool {
    const GIVEN: [&str; 5] = ["id", "uid", "media", "story", "connection"];
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            let all = |of: &serde_json::Map<String, Value>| of.keys().filter(|key| !GIVEN.contains(&key.as_str())).count();
            all(a) == all(b)
                && a.iter().filter(|(key, _)| !GIVEN.contains(&key.as_str())).all(|(key, a)| b.get(key).is_some_and(|b| same_but_for_numbers(a, b)))
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_but_for_numbers(a, b)),
        (Value::Number(a), Value::Number(b)) => a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 0.01),
        _ => a == b,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Same,
    Del,
    Ins,
}

/// The longest stretches compared at once ([`lcs_ops`]).
const COMPARED: usize = 4000;

/// An edit script between two sequences: that of their longest common subsequence, found for
/// [`COMPARED`] of each at a time, after what is the same at the beginning and before what is at the end.
fn lcs_ops<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Op> {
    fn alike<'a, T: PartialEq + 'a>(a: impl Iterator<Item = &'a T>, b: impl Iterator<Item = &'a T>) -> usize {
        a.zip(b).take_while(|(a, b)| a == b).count()
    }
    let (mut a, mut b, mut ops) = (a, b, Vec::with_capacity(a.len().max(b.len())));
    while !a.is_empty() && !b.is_empty() {
        let start = alike(a.iter(), b.iter());
        ops.extend(std::iter::repeat_n(Op::Same, start));
        (a, b) = (a.get(start..).unwrap_or_default(), b.get(start..).unwrap_or_default());
        let end = alike(a.iter().rev(), b.iter().rev());
        let (rest_a, rest_b) = (a.len() - end, b.len() - end);
        let (i, j) = lcs(a.get(..rest_a.min(COMPARED)).unwrap_or_default(), b.get(..rest_b.min(COMPARED)).unwrap_or_default(), &mut ops);
        if i == rest_a || j == rest_b {
            ops.extend(std::iter::repeat_n(Op::Del, rest_a - i));
            ops.extend(std::iter::repeat_n(Op::Ins, rest_b - j));
            ops.extend(std::iter::repeat_n(Op::Same, end));
            return ops;
        }
        (a, b) = (a.get(i..).unwrap_or_default(), b.get(j..).unwrap_or_default());
    }
    ops.extend(std::iter::repeat_n(Op::Del, a.len()));
    ops.extend(std::iter::repeat_n(Op::Ins, b.len()));
    ops
}

/// The script between `a` and `b` as far as the end of the first of them; how much of each that is.
fn lcs<T: PartialEq>(a: &[T], b: &[T], ops: &mut Vec<Op>) -> (usize, usize) {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 {
        return (0, 0);
    }
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let v = if a.get(i) == b.get(j) {
                t.get(i + 1).and_then(|r| r.get(j + 1)).copied().unwrap_or(0) + 1
            } else {
                t.get(i + 1).and_then(|r| r.get(j)).copied().unwrap_or(0).max(t.get(i).and_then(|r| r.get(j + 1)).copied().unwrap_or(0))
            };
            if let Some(c) = t.get_mut(i).and_then(|r| r.get_mut(j)) {
                *c = v;
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a.get(i) == b.get(j) {
            ops.push(Op::Same);
            i += 1;
            j += 1;
        } else if t.get(i + 1).and_then(|r| r.get(j)) >= t.get(i).and_then(|r| r.get(j + 1)) {
            ops.push(Op::Del);
            i += 1;
        } else {
            ops.push(Op::Ins);
            j += 1;
        }
    }
    (i, j)
}

fn compared_object(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Field { .. } | InlineObject::Equation { .. })
}

/// A field matches by its instruction even when the cached result changed. An
/// equation's number belongs to its document and does not identify it in another.
#[derive(PartialEq)]
enum Word<'a> {
    Text(String),
    Field(&'a str),
    Equation(&'a str, bool),
}

fn paragraph_keys(blocks: &Blocks, objects: bool) -> Vec<Option<Vec<Word<'_>>>> {
    blocks.iter().map(|b| b.as_para().map(|p| words(p, objects, false).0)).collect()
}

/// The text and objects used to match whole paragraphs and, with `split`, the
/// words inside a changed one. Positions are always in the original paragraph.
fn words(p: &Paragraph, objects: bool, split: bool) -> (Vec<Word<'_>>, Vec<std::ops::Range<usize>>) {
    let (mut keys, mut ranges) = (Vec::new(), Vec::new());
    let (mut word, mut from) = (String::new(), 0);
    let mut inline = p.objects.iter();
    for (at, c) in p.text.char_indices() {
        let end = at + c.len_utf8();
        if c == kition_doc_doc::para::OBJ {
            let Some(o) = inline.next() else { continue };
            let key = match o {
                InlineObject::Field { instr, .. } if objects => Some(Word::Field(instr.trim())),
                InlineObject::Equation { linear, display, .. } if objects => Some(Word::Equation(linear, *display)),
                _ => None,
            };
            if let Some(key) = key {
                if !word.is_empty() {
                    keys.push(Word::Text(std::mem::take(&mut word)));
                    ranges.push(from..at);
                }
                keys.push(key);
                ranges.push(at..end);
                from = end;
                continue;
            }
            word.push_str(o.plain_text());
        } else {
            word.push(c);
        }
        if split && word.ends_with(' ') {
            keys.push(Word::Text(std::mem::take(&mut word)));
            ranges.push(from..end);
            from = end;
        }
    }
    if !word.is_empty() {
        keys.push(Word::Text(word));
        ranges.push(from..p.text.len());
    }
    (keys, ranges)
}

/// Marks in `a` what is another in `b`: its words that went, and those that came, which look as the
/// words they stand for. Whether there was anything to mark.
fn word_diff(a: &mut Paragraph, b: &Paragraph, ins: u32, del: u32, objects: bool) -> bool {
    let (old, is) = words(a, objects, true);
    let (new, others) = words(b, objects, true);
    let (mut i, mut j) = (0, 0);
    // What went, and where in the other are the words that came after it.
    let mut edits: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> = Vec::new();
    let mut open = false;
    for op in lcs_ops(&old, &new) {
        if op == Op::Same {
            (i, j, open) = (i + 1, j + 1, false);
            continue;
        }
        if !std::mem::replace(&mut open, true) {
            let start = |ranges: &[std::ops::Range<usize>], at: usize, len: usize| ranges.get(at).map_or(len, |range| range.start);
            let (from, of_other) = (start(&is, i, a.text.len()), start(&others, j, b.text.len()));
            edits.push((from..from, of_other..of_other));
        }
        let Some((went, came)) = edits.last_mut() else { continue };
        if op == Op::Del {
            went.end = is.get(i).map_or(went.end, |range| range.end);
            i += 1;
        } else {
            came.end = others.get(j).map_or(came.end, |range| range.end);
            j += 1;
        }
    }
    let edits: Vec<_> = edits.into_iter().flat_map(|(went, came)| around_objects(a, went, b, came, objects)).collect();
    // From the last to the first, so that the places before stay.
    let any = !edits.is_empty();
    for (range, came) in edits.into_iter().rev() {
        let look = a.props_of_replaced(range.clone()).unwrap_or_else(|| a.continuing_props(range.end));
        let look = CharProps { ins: Some(ins), del: None, fmt_change: None, ..look };
        for came in came.into_iter().rev() {
            let _ = match came {
                Came::Text(text) => a.insert_text(range.end, &text, &look).map(|_| ()),
                Came::Object(object) => a.insert_object(range.end, *object, &look),
            };
        }
        // Pictures, notes and other unexamined objects stay.
        let stays: Vec<usize> = a
            .object_offsets()
            .into_iter()
            .zip(&a.objects)
            .filter(|(_, o)| o.plain_text().is_empty() && !(objects && compared_object(o)))
            .map(|(at, _)| at)
            .collect();
        let mut from = range.start;
        for at in stays.into_iter().filter(|at| range.contains(at)).chain([range.end]) {
            let _ = a.format(from, at, &|c| c.del = Some(del));
            from = (at + kition_doc_doc::para::OBJ.len_utf8()).min(range.end);
        }
    }
    any
}

/// An object that says something (a field, an equation).
struct Said<'a> {
    /// Where what it says is in what the words around it say too, and where it is in the paragraph.
    at: std::ops::Range<usize>,
    place: usize,
    object: &'a InlineObject,
}

/// What `p` says in `range`, and the objects that say some of it.
fn said(p: &Paragraph, range: std::ops::Range<usize>) -> (String, Vec<Said<'_>>) {
    let (mut all, mut objects) = (String::new(), Vec::new());
    for (at, c) in p.text.get(range.clone()).unwrap_or_default().char_indices() {
        if c != kition_doc_doc::para::OBJ {
            all.push(c);
        } else if let Some(object) = p.object_at(range.start + at).filter(|o| compared_object(o) || !o.plain_text().is_empty()) {
            let from = all.len();
            all.push_str(object.plain_text());
            objects.push(Said { at: from..all.len(), place: range.start + at, object });
        }
    }
    (all, objects)
}

/// What comes into a paragraph.
enum Came {
    Text(String),
    /// A field or an equation of the other document, as it is there.
    Object(Box<InlineObject>),
}

/// What comes of `other`, including its fields and equations.
fn coming(other: &str, of: &[Said<'_>]) -> Vec<Came> {
    let text = |range: std::ops::Range<usize>| Came::Text(other.get(range).unwrap_or_default().to_owned());
    let (mut all, mut read) = (Vec::new(), 0);
    for Said { at, object, .. } in of {
        let object = match object {
            field @ InlineObject::Field { .. } => (*field).clone(),
            InlineObject::Equation { linear, display, math, .. } => {
                InlineObject::Equation { linear: linear.clone(), display: *display, math: math.clone(), uid: 0 }
            }
            _ => continue,
        };
        all.extend([text(read..at.start), Came::Object(Box::new(object))]);
        read = at.end;
    }
    all.push(text(read..other.len()));
    all
}

/// Each edit is what goes and what comes after it. In a plain text comparison,
/// keep a field or equation wherever its displayed text still reads the same.
fn around_objects(
    a: &Paragraph,
    went: std::ops::Range<usize>,
    b: &Paragraph,
    came: std::ops::Range<usize>,
    objects: bool,
) -> Vec<(std::ops::Range<usize>, Vec<Came>)> {
    let (other, of_other) = said(b, came);
    if objects {
        // Matching objects already have their own Same steps. Every remaining
        // object came or went, even if a literal reads the same.
        return vec![(went, coming(&other, &of_other))];
    }
    let (is, of_is) = said(a, went.clone());
    // Neither in the middle of a number nor of a word.
    let apart = |x: Option<char>, y: Option<char>| {
        let word = |c: char| c.is_alphabetic() && u32::from(c) < 0x2E80;
        !x.zip(y).is_some_and(|(x, y)| (x.is_ascii_digit() && y.is_ascii_digit()) || (word(x) && word(y)))
    };
    let both = |x: &mut dyn Iterator<Item = char>, y: &mut dyn Iterator<Item = char>| x.zip(y).take_while(|(x, y)| x == y).count();
    let mut edits = Vec::new();
    let mut edit = |went: std::ops::Range<usize>, was: Option<&str>, came: std::ops::Range<usize>| {
        let text = other.get(came).unwrap_or_default();
        if was != Some(text) {
            edits.push((went, vec![Came::Text(text.to_owned())]));
        }
    };
    // How far the two are read: in the paragraph, in what it says and in what the other says.
    let (mut from, mut read, mut at) = (went.start, 0, 0);
    for Said { at: range, place, object } in of_is {
        let text = object.plain_text();
        if text.is_empty() {
            continue;
        }
        let there = {
            let Some(rest) = other.get(at..) else { break };
            let found = rest.match_indices(text).map(|(i, _)| at + i..at + i + text.len()).filter(|found| {
                let (before, after) = (other.get(..found.start).unwrap_or_default(), other.get(found.end..).unwrap_or_default());
                apart(before.chars().next_back(), text.chars().next()) && apart(text.chars().next_back(), after.chars().next())
            });
            // Where the words around it are most alike; the first of those.
            found.min_by_key(|found| {
                let (before, after) = (is.get(read..range.start).unwrap_or_default(), is.get(range.end..).unwrap_or_default());
                let alike = both(&mut before.chars().rev(), &mut other.get(at..found.start).unwrap_or_default().chars().rev())
                    + both(&mut after.chars(), &mut other.get(found.end..).unwrap_or_default().chars());
                std::cmp::Reverse(alike)
            })
        };
        let Some(there) = there else { continue };
        edit(from..place, is.get(read..range.start), at..there.start);
        (from, read, at) = (place + kition_doc_doc::para::OBJ.len_utf8(), range.end, there.end);
    }
    edit(from..went.end, is.get(read..), at..other.len());
    edits
}

fn accessibility(s: &mut Session, _: &Value) -> CmdResult {
    let mut issues = Vec::new();
    let mut last_level: Option<u8> = None;
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for o in &p.objects {
            if let InlineObject::Image { alt, .. } = o
                && alt.trim().is_empty()
            {
                issues.push(
                    json!({"kind": "error", "issue": "Missing alternative text", "where": path.0, "fix": "Select the picture and run image.altText"}),
                );
            }
            // Charts and diagrams can't be given alt text yet (see objects.rs), so only report them.
            if let InlineObject::Graphic { alt, .. } = o
                && alt.trim().is_empty()
            {
                issues.push(json!({"kind": "error", "issue": "Chart or diagram has no alternative text", "where": path.0}));
            }
        }
        if let Some(l) = s.doc.styles.resolve_para(&p.props).outline_level {
            if let Some(prev) = last_level
                && l > prev + 1
            {
                issues.push(json!({"kind": "warning", "issue": format!("Heading level skipped (Heading {} after Heading {})", l + 1, prev + 1), "where": path.0}));
            }
            last_level = Some(l);
        }
        if p.runs.iter().any(|r| r.props.link.is_some()) {
            let txt = p.plain_text().to_lowercase();
            if txt.contains("click here") {
                issues.push(json!({"kind": "tip", "issue": "Link text \"click here\" isn't descriptive", "where": path.0}));
            }
        }
    }
    for (i, b) in s.doc.body.iter().enumerate() {
        if let Block::Table(t) = &**b
            && !t.rows.first().is_some_and(|r| r.props.header)
        {
            issues.push(json!({"kind": "warning", "issue": "Table has no header row", "where": [i], "fix": "table.repeatHeader on the first row"}));
        }
    }
    if s.doc.properties.title.is_empty() {
        issues.push(json!({"kind": "tip", "issue": "Document has no title", "fix": "file.properties {set: {title}}"}));
    }
    Ok(json!({"issues": issues, "ok": issues.is_empty()}))
}

fn inspect_doc(s: &mut Session, v: &Value) -> CmdResult {
    let remove: Vec<String> =
        v.get("remove").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let has_hidden = s
        .doc
        .para_paths(StoryRef::Body)
        .iter()
        .any(|p| s.doc.para(StoryRef::Body, p).is_some_and(|x| x.runs.iter().any(|r| r.props.hidden == Some(true))));
    let report = json!({
        "commentCount": s.doc.comments.len(),
        "revisions": s.doc.para_paths(StoryRef::Body).iter().filter(|p| s.doc.para(StoryRef::Body, p).is_some_and(|x| x.runs.iter().any(|r| r.props.ins.is_some() || r.props.del.is_some()))).count(),
        "properties": !s.doc.properties.author.is_empty() || !s.doc.properties.last_modified_by.is_empty(),
        "hiddenText": has_hidden,
        "headers": s.doc.parts.values().filter(|p| matches!(p.kind, kition_doc_doc::PartKind::Header | kition_doc_doc::PartKind::Footer)).count(),
    });
    for r in &remove {
        match r.as_str() {
            "comments" => {
                s.run("comment.delete", &json!({"all": true}))?;
            }
            "revisions" => {
                s.run("change.acceptAll", &json!({}))?;
            }
            "properties" => {
                let was = std::mem::take(&mut s.doc.properties);
                s.doc.properties.title.clone_from(&was.title);
                s.opened.take_properties_out(&was, &s.doc.properties);
            }
            "hidden" => {
                for path in s.doc.para_paths(StoryRef::Body) {
                    let ranges: Vec<(usize, usize)> = s
                        .doc
                        .para(StoryRef::Body, &path)
                        .map(|p| p.run_ranges().filter(|(_, c)| c.hidden == Some(true)).map(|(r, _)| (r.start, r.end)).collect())
                        .unwrap_or_default();
                    let para = s.doc.para_mut(StoryRef::Body, &path)?;
                    for (a, b) in ranges.into_iter().rev() {
                        para.delete(a, b)?;
                    }
                }
            }
            "headers" => {
                s.run("header.remove", &json!({}))?;
                s.run("footer.remove", &json!({}))?;
            }
            _ => {}
        }
    }
    s.clamp_selection();
    Ok(json!({"found": report, "removed": remove}))
}

fn quick_part(s: &mut Session, v: &Value) -> CmdResult {
    saved_part(s, v, "quickPart.insert", Gallery::QuickParts)
}

fn auto_text(s: &mut Session, v: &Value) -> CmdResult {
    saved_part(s, v, "autoText.insert", Gallery::AutoText)
}

/// Whether a run of either only answers which parts there are.
fn lists_parts(_: &Session, v: &Value) -> bool {
    ["save", "insert", "delete"].iter().all(|k| p::str(v, k).is_none())
}

/// What a call says of the part to put in or to delete beside its name.
struct Among<'a> {
    gallery: Option<Gallery>,
    category: Option<&'a str>,
}

impl<'a> Among<'a> {
    fn of(v: &'a Value, command: &str) -> Result<Self, CmdError> {
        let gallery = p::str(v, "gallery")
            .map(|name| {
                Gallery::named(name).ok_or_else(|| {
                    CmdError::Params(format!(
                        "{command}: `gallery` is `quickParts`, `autoText`, `customQuickParts` or `customAutoText`; got `{name}`"
                    ))
                })
            })
            .transpose()?;
        let among = Among { gallery, category: p::str(v, "category") };
        if (among.gallery.is_some() || among.category.is_some()) && ["insert", "delete"].iter().all(|k| p::str(v, k).is_none()) {
            return Err(CmdError::Params(format!(
                "{command}: `gallery` and `category` say which part to `insert` or to `delete` where several have one name; a part is saved as a \
                 Quick Part by quickPart.insert and as AutoText by autoText.insert"
            )));
        }
        Ok(among)
    }

    fn holds(&self, part: &Saved) -> bool {
        self.gallery.is_none_or(|gallery| gallery == part.gallery) && self.category.is_none_or(|category| category == part.category)
    }
}

/// The parts saved with the document, by name. None where what it keeps has not come from who stores
/// it, when what the document says of the parts it keeps has no glossary among them.
fn saved_parts(s: &Session, command: &str) -> Result<Vec<Saved>, CmdError> {
    if !glossary::is_known(&s.doc) && !s.may_keep_a_glossary() {
        return Ok(Vec::new());
    }
    glossary::list(&s.doc).map_err(|why| CmdError::Failed(format!("{command}: {why}")))
}

/// The one saved part called `name`, in the gallery and the category the call gives. Refused, with
/// those there are, when there is none or more than one.
fn saved_part_called(s: &Session, command: &str, name: &str, among: &Among<'_>) -> Result<Saved, CmdError> {
    let parts = saved_parts(s, command)?;
    let (called, others): (Vec<&Saved>, Vec<&Saved>) = parts.iter().partition(|part| part.name == name);
    let places = |parts: &[&Saved]| parts.iter().map(|part| place_of(part).to_string()).collect::<Vec<_>>().join(", ");
    let found: Vec<&Saved> = called.iter().copied().filter(|part| among.holds(part)).collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] if called.is_empty() => {
            let mut names: Vec<String> = others.iter().map(|part| format!("`{}`", part.name)).collect();
            names.dedup();
            let has = if names.is_empty() { "has none".to_owned() } else { format!("has {}", names.join(", ")) };
            Err(CmdError::Params(format!("{command}: no saved part is called `{name}`; the document {has}")))
        }
        [] => Err(CmdError::Params(format!("{command}: no saved part called `{name}` is there; the document has {}", places(&called)))),
        several => Err(CmdError::Params(format!(
            "{command}: {} saved parts are called `{name}`: {}; add the `gallery`, the `category` or both of the one you mean",
            several.len(),
            places(several)
        ))),
    }
}

fn place_of(part: &Saved) -> Value {
    json!({ "gallery": part.gallery.name(), "category": part.category })
}

/// The parts are entries of the document's own glossary, which its file holds ([`glossary`]).
fn saved_part(s: &mut Session, v: &Value, command: &str, gallery: Gallery) -> CmdResult {
    let failed = |why: String| CmdError::Failed(format!("{command}: {why}"));
    let among = Among::of(v, command)?;
    let mut replaced = false;
    if let Some(name) = p::str(v, "save") {
        let (a, b) = s.sel.ordered();
        if a == b {
            return Err(CmdError::Params(format!(
                "{command}: `save` keeps the selection as the entry `{name}`, and nothing is selected; select the text first (select.text or select.range), then save"
            )));
        }
        let frag = s.doc.copy_range(&a, &b);
        replaced = glossary::save(&mut s.doc, name, gallery, &frag).map_err(failed)?;
    }
    if let Some(name) = p::str(v, "delete") {
        let part = saved_part_called(s, command, name, &among)?;
        glossary::remove(&mut s.doc, &part).map_err(failed)?;
    }
    if let Some(name) = p::str(v, "insert") {
        let part = saved_part_called(s, command, name, &among)?;
        let saved = glossary::entry(&s.doc, &part).map_err(failed)?.ok_or_else(|| failed(format!("the saved part `{name}` cannot be read")))?;
        let frag = super::paste::adopt(s, saved)?;
        let at = delete_selection(s)?;
        let end = s.doc.insert_fragment(&at, &frag)?;
        s.sel = Selection::caret(end);
    }
    let parts = saved_parts(s, command)?;
    let of_one_name = || parts.chunk_by(|a, b| a.name == b.name);
    let mut answer = json!({ "parts": of_one_name().filter_map(|same| Some(&same.first()?.name)).collect::<Vec<_>>() });
    let shared: Vec<Value> = of_one_name()
        .filter(|same| same.len() > 1)
        .flatten()
        .map(|part| json!({ "name": part.name, "gallery": part.gallery.name(), "category": part.category }))
        .collect();
    if !shared.is_empty() {
        answer["sharedNames"] = Value::Array(shared);
    }
    if replaced {
        answer["replaced"] = json!(1);
    }
    Ok(answer)
}

fn hf_nav(s: &mut Session, dir: i32) -> CmdResult {
    let StoryRef::Part(cur) = s.sel.focus.story else { return Err(CmdError::Disabled("edit a header or footer first".into())) };
    let mut ids: Vec<u32> = Vec::new();
    for (_, sect) in s.doc.sections() {
        for id in [sect.headers.default, sect.headers.first, sect.headers.even, sect.footers.default, sect.footers.first, sect.footers.even]
            .into_iter()
            .flatten()
        {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let i = ids.iter().position(|x| *x == cur).unwrap_or(0) as i32;
    let n = ids.len().max(1) as i32;
    let next = ids.get(((i + dir).rem_euclid(n)) as usize).copied().unwrap_or(cur);
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Part(next)));
    sel_result(s)
}

fn select_similar(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.ordered().0;
    let target = s.doc.para_at(&f).map(|p| p.props_of_text(f.off)).unwrap_or_default();
    let mut first: Option<Pos> = None;
    let mut last: Option<Pos> = None;
    let mut count = 0;
    for path in s.doc.para_paths(f.story) {
        let Some(p) = s.doc.para(f.story, &path) else { continue };
        for (r, c) in p.run_ranges() {
            if *c == target {
                count += 1;
                if first.is_none() {
                    first = Some(Pos { story: f.story, path: path.clone(), off: r.start });
                }
                last = Some(Pos { story: f.story, path: path.clone(), off: r.end });
            }
        }
    }
    if let (Some(a), Some(b)) = (first, last) {
        s.sel = Selection { anchor: a, focus: b };
    }
    Ok(json!({"runs": count}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_marks_changes() {
        let mut s = Session::new(Document::from_text("The cat sat.\nKeep this.\nOld line."));
        let r = s.run("file.compare", &json!({"text": "The dog sat.\nKeep this.\nNew line here."})).unwrap();
        assert!(r["changes"].as_u64().unwrap() >= 2);
        s.run("change.acceptAll", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "The dog sat.\nKeep this.\nNew line here.");
    }

    #[test]
    fn autocorrect_on_space() {
        let mut s = Session::new(Document::new());
        for t in ["teh", " ", "Teh", " ", "(c)", " "] {
            s.run("text.insert", &json!({"text": t})).unwrap();
        }
        // The first word of a sentence is capitalised too.
        assert_eq!(s.doc.plain_text(StoryRef::Body), "The The © ");
    }

    #[test]
    fn a_column_break_ends_a_word_for_autocorrect() {
        let type_keys = |s: &mut Session, keys: &str| {
            for c in keys.chars() {
                match c {
                    '\n' => s.run("text.newParagraph", &json!({})),
                    PAGE_BREAK => s.run("text.pageBreak", &json!({})),
                    COLUMN_BREAK => s.run("text.columnBreak", &json!({})),
                    c => s.run("text.insert", &json!({"text": c.to_string()})),
                }
                .unwrap();
            }
        };
        let typed = |keys: &str| {
            let mut s = Session::new(Document::new());
            type_keys(&mut s, keys);
            s
        };
        let links = |doc: &Document| -> Vec<String> {
            let p = doc.para_at(&Pos::body(0, 0)).unwrap();
            p.run_ranges().filter_map(|(_, c)| c.link.clone()).collect()
        };
        // The break after an address that is not a link yet, and inside one that is.
        for gap in ["\u{e}", "\u{c}"] {
            for (keys, inside, text) in [
                (format!("http://www.example.com{gap}\n"), None, format!("http://www.example.com{gap}\n")),
                (format!("www.example.com{gap}{gap}\n"), None, format!("www.example.com{gap}{gap}\n")),
                ("http://www.example.com ".into(), Some(11), format!("http://www.{gap}\nexample.com ")),
            ] {
                let mut s = typed(&keys);
                if let Some(off) = inside {
                    s.run("caret.set", &json!({"pos": {"block": 0, "off": off}})).unwrap();
                    type_keys(&mut s, &format!("{gap}\n"));
                }
                let saved = kition_doc_docx::write_as(&s.doc, kition_doc_docx::Flavor::Document).unwrap_or_else(|e| panic!("{text:?} is saved: {e}"));
                assert_eq!(s.doc.plain_text(StoryRef::Body), text);
                let opened = kition_doc_docx::read(&saved).unwrap();
                assert_eq!(opened.plain_text(StoryRef::Body), text);
                for doc in [&s.doc, &opened] {
                    let links = links(doc);
                    assert!(!links.is_empty() && links.iter().all(|to| to == "http://www.example.com"), "{text:?}: {links:?}");
                }
            }
        }
        // The words after a break are corrected as those after a space are.
        let shown = |keys: &str| typed(keys).doc.plain_text(StoryRef::Body);
        for gap in ["\u{c}", "\u{e}"] {
            assert_eq!(shown(&format!("one{gap}teh ")), format!("one{gap}the "));
            assert_eq!(shown(&format!("One.{gap}two {gap}\"three\" ")), format!("One.{gap}Two {gap}“three” "));
        }
        let s = typed("one\u{e}www.example.com ");
        assert_eq!(links(&s.doc), ["http://www.example.com"]);
        let s = typed("one\u{e}1st ");
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert_eq!(p.props_of_char(5).vert_align, Some(kition_doc_doc::props::VertAlign::Superscript));
    }

    /// What is typed after the break, with no Enter in between, leaves the link the whole address.
    #[test]
    fn a_break_after_an_address_finishes_its_link() {
        for (command, gap) in [("text.pageBreak", '\u{c}'), ("text.columnBreak", '\u{e}')] {
            let mut s = Session::new(Document::new());
            let keys = |s: &mut Session, keys: &str| keys.chars().for_each(|c| drop(s.run("text.insert", &json!({"text": c.to_string()})).unwrap()));
            keys(&mut s, "See www.example.com");
            s.run(command, &json!({})).unwrap();
            keys(&mut s, " next ");
            let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
            assert_eq!(p.plain_text(), format!("See www.example.com{gap} next "));
            let links: Vec<(&str, Option<&str>)> =
                p.run_ranges().map(|(range, c)| (&p.text[range], c.link.as_deref())).filter(|(_, link)| link.is_some()).collect();
            assert_eq!(links.iter().map(|(text, _)| *text).collect::<String>(), "www.example.com", "{links:?}");
            assert!(links.iter().all(|(_, link)| *link == Some("http://www.example.com")), "{links:?}");
            // A link somebody gave another address keeps it, and after another word it is only a break.
            let mut doc = Document::from_text("www.example.com");
            doc.format_range(&Pos::body(0, 0), &Pos::body(0, 15), &|c| c.link = Some("https://example.org/start".into())).unwrap();
            let mut s = Session::new(doc);
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run(command, &json!({})).unwrap();
            assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).link.as_deref(), Some("https://example.org/start"));
            let mut s = Session::new(Document::from_text("teh"));
            s.run("caret.docEnd", &json!({})).unwrap();
            s.run(command, &json!({})).unwrap();
            assert_eq!(s.doc.plain_text(StoryRef::Body), format!("teh{gap}"));
        }
    }

    #[test]
    fn protection_blocks_edits() {
        let mut s = Session::new(Document::from_text("locked"));
        s.run("file.restrictEditing", &json!({"mode": "readOnly"})).unwrap();
        assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
        s.run("file.restrictEditing", &json!({"mode": "none"})).unwrap();
        assert!(s.run("text.insert", &json!({"text": "x"})).is_ok());
    }

    #[test]
    fn accessibility_and_quick_parts() {
        let mut s = Session::new(crate::sample::sample_document());
        let r = s.run("file.accessibility", &json!({})).unwrap();
        assert!(r["issues"].is_array());
        s.run("select.text", &json!({"text": "Membership"})).unwrap();
        s.run("quickPart.insert", &json!({"save": "m"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("quickPart.insert", &json!({"insert": "m"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).ends_with("Membership"));
    }
}
