//! Equations: insert (empty, from the gallery, linear format or LaTeX), edit in place (type,
//! structures, symbols, caret movement, delete, build-up), convert between built-up and linear
//! form, inline/display, justification and equation numbers.

use kition_doc_doc::para::OBJ;
use kition_doc_doc::{InlineObject, Pos, RevisionKind};
use kition_office_core::math::edit::{self as me, MathPos, TypeStyle};
use kition_office_core::math::latex::{parse_latex, to_latex};
use kition_office_core::math::{Arg, MNode, Math, MathJc, parse_linear, to_linear};
use serde_json::{Value, json};

use super::equation_typing::{Typed, Typing};
use super::{delete_selection, new_revision, sel_result, split_para};
use crate::{CmdError, CmdResult, CommandSpec, MathEdit, Selection, Session, p};

fn editing(s: &Session) -> Option<&'static str> {
    if s.math.is_none() { Some("not editing an equation") } else { None }
}

fn near_equation(s: &Session) -> Option<&'static str> {
    if s.math.is_some() || equation_at_caret(s).is_some() { None } else { Some("no equation at the caret") }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("equation.insert", "Equation", "Insert › Symbols", insert)
            .key("Alt+=")
            .params(r#"{"linear"?: string, "latex"?: string, "builtin"?: "pythagoras|area|quadratic|binomial|expansion|euler|derivative|taylor|gaussian|fourier|trig1|trig2|normal|bayes", "display"?: bool, "edit"?: bool (default true)}"#),
        CommandSpec::new("equation.edit", "Edit Equation", "Equation", edit)
            .pure()
            .when(near_equation)
            .params(r#"{"pos"?: {"path": [[node, child]…], "off": n}}"#),
        CommandSpec::new("equation.exit", "Leave Equation", "Equation", exit).pure().when(editing).params(r#"{"before"?: bool}"#),
        CommandSpec::new("equation.type", "Type in Equation", "Equation", type_text)
            .when(editing)
            .moves_only_when(|s, v| p::str(v, "text") == Some("") && !waits(s))
            .params(r#"{"text": string (empty: only finish what was typed, as a space does)}"#),
        CommandSpec::new("equation.insertStructure", "Insert Structure", "Equation › Structures", insert_structure)
            .params(r#"{"id"?: string (see equation.gallery), "linear"?: string, "latex"?: string}"#),
        CommandSpec::new("equation.insertSymbol", "Insert Symbol", "Equation › Symbols", insert_symbol).params(r#"{"char": string}"#),
        CommandSpec::new("equation.move", "Move in Equation", "Equation", move_caret)
            .pure()
            .when(editing)
            .params(r#"{"direction": "left|right|up|down|home|end|next|previous"}"#),
        CommandSpec::new("equation.backspace", "Delete Back in Equation", "Equation", |s, _| delete(s, true))
            .when(editing)
            .moves_only_when(|s, _| deletes_nothing(s, true)),
        CommandSpec::new("equation.delete", "Delete in Equation", "Equation", |s, _| delete(s, false))
            .when(editing)
            .moves_only_when(|s, _| deletes_nothing(s, false)),
        CommandSpec::new("equation.enter", "Enter in Equation", "Equation", enter).when(editing),
        CommandSpec::new("equation.convert", "Convert", "Equation › Conversions", convert)
            .when(near_equation_or_all)
            .params(r#"{"to": "professional|linear", "all"?: bool}"#),
        CommandSpec::new("equation.inputFormat", "Input Format", "Equation › Conversions", |s, v| {
            if let Some(f) = p::str(v, "format") {
                s.math_latex = f.eq_ignore_ascii_case("latex");
            }
            Ok(json!({"format": if s.math_latex { "latex" } else { "unicode" }}))
        })
        .pure()
        .params(r#"{"format": "unicode|latex"}"#),
        CommandSpec::new("equation.normalText", "Normal Text", "Equation › Tools", |s, v| {
            s.math_normal_text = p::bool(v, "value").unwrap_or(!s.math_normal_text);
            Ok(json!({"normalText": s.math_normal_text}))
        })
        .pure()
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.display", "Change to Display", "Equation", set_display).when(near_equation).params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.justify", "Justification", "Equation", justify)
            .when(near_equation)
            .params(r#"{"align": "centerGroup|center|left|right"}"#),
        CommandSpec::new("equation.number", "Equation Number", "Equation", number).when(near_equation).params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.set", "Set Equation", "Equation", set).when(near_equation).params(r#"{"linear"?: string, "latex"?: string}"#),
        CommandSpec::new("equation.get", "Equation Info", "Equation", get).pure().when(near_equation),
        CommandSpec::new("equation.gallery", "Equation Gallery", "Equation › Structures", gallery).pure(),
        CommandSpec::new("equation.structureActions", "Structure Actions", "Equation", structure_actions).pure().when(editing),
        CommandSpec::new("equation.structure", "Change Structure", "Equation", structure)
            .when(editing)
            .params(r#"{"action": string (see equation.structureActions), "level"?: n}"#),
    ]
}

fn near_equation_or_all(_: &Session) -> Option<&'static str> {
    None
}

/// The equation the caret is at: on its U+FFFC or just after it (or the one being edited).
fn equation_at_caret(s: &Session) -> Option<Pos> {
    if let Some(m) = &s.math {
        return Some(m.at.clone());
    }
    let f = &s.sel.focus;
    let para = s.doc.para_at(f)?;
    let is_eq = |off: usize| matches!(para.object_at(off), Some(InlineObject::Equation { .. }));
    if is_eq(f.off) {
        return Some(f.clone());
    }
    let before = f.off.checked_sub(OBJ.len_utf8())?;
    if is_eq(before) {
        return Some(Pos { off: before, ..f.clone() });
    }
    // A selection holding exactly one equation.
    let (a, b) = s.sel.ordered();
    if a.path == b.path && b.off == a.off + OBJ.len_utf8() && is_eq(a.off) {
        return Some(a);
    }
    None
}

/// Run `f` on the equation at `at`. What it changed is written: its linear text goes with it, and the
/// source OMML goes, which it no longer matches. Where nothing changed, the equation stays as it is.
fn with_eq<R>(s: &mut Session, at: &Pos, f: impl FnOnce(&mut Math, &mut bool) -> R) -> Result<R, CmdError> {
    let (mut math, was_display) = match s.doc.para_at(at).and_then(|para| para.object_at(at.off)) {
        Some(InlineObject::Equation { math, display, .. }) => (Math { nodes: nodes_of(s, at).unwrap_or_default(), ..math.clone() }, *display),
        _ => return Err(CmdError::Failed("no equation there".into())),
    };
    let (before, mut now_display) = (math.clone(), was_display);
    let r = f(&mut math, &mut now_display);
    if (&math, now_display) == (&before, was_display) {
        return Ok(r);
    }
    if leaves_no_mark(s, at) {
        return Err(CmdError::Disabled(
            "only tracked changes are allowed in this document, and a change inside an equation cannot be tracked: insert the new equation beside it and delete this one".into(),
        ));
    }
    let para = s.doc.para_mut(at.story, &at.path)?;
    if let Some(InlineObject::Equation { linear, display, math: stored, .. }) = para.object_at_mut(at.off) {
        *linear = if math.linear { plain(&math.nodes) } else { to_linear(&math.nodes) };
        math.omml.clear();
        (*stored, *display) = (math, now_display);
    }
    para.touch();
    Ok(r)
}

/// Run `f` on the equation the caret is in, with the caret and what was typed since it went in.
fn typing<R>(s: &mut Session, f: impl FnOnce(&mut Typing) -> R) -> Result<R, CmdError> {
    let m = current(s)?;
    let latex = s.math_latex;
    let (r, (pos, typed)) = with_eq(s, &m.at, |math, _| {
        let mut typing = Typing::of(math, &m, latex);
        let r = f(&mut typing);
        (r, typing.end())
    })?;
    s.math = Some(MathEdit { pos, typed, ..m });
    Ok(r)
}

/// Whether `f` would change the equation the caret is in.
fn would_change(s: &Session, f: impl FnOnce(&mut Typing)) -> bool {
    let Some(m) = &s.math else { return false };
    let Some(InlineObject::Equation { math, .. }) = s.doc.para_at(&m.at).and_then(|para| para.object_at(m.at.off)) else { return false };
    let mut math = Math { nodes: nodes_of(s, &m.at).unwrap_or_default(), ..math.clone() };
    let before = math.nodes.clone();
    let mut typing = Typing::of(&mut math, m, s.math_latex);
    f(&mut typing);
    typing.end();
    math.nodes != before
}

/// Whether a change inside the equation at `at` breaks the document's Restrict Editing: only tracked
/// changes are allowed, and one inside an equation leaves no mark unless the equation is itself one.
fn leaves_no_mark(s: &Session, at: &Pos) -> bool {
    s.doc.settings.protection.as_deref() == Some("trackedChanges") && s.doc.para_at(at).is_some_and(|para| para.props_of_char(at.off).ins.is_none())
}

/// Whether the equation the caret is in takes no typing: the document is protected (read only, comments
/// or forms), or it takes tracked changes alone and this would be none.
pub fn closed(s: &Session) -> bool {
    match (s.doc.settings.protection.as_deref(), &s.math) {
        (Some("trackedChanges"), Some(m)) => leaves_no_mark(s, &m.at),
        (Some("trackedChanges") | None, _) => false,
        _ => true,
    }
}

/// All the text of an equation's runs (its linear form while shown linear).
fn plain(nodes: &[MNode]) -> String {
    let mut s = String::new();
    for n in nodes {
        if let MNode::Run(r) = n {
            s.push_str(&r.text);
        }
    }
    s
}

fn result(s: &Session) -> CmdResult {
    let Some(m) = &s.math else { return sel_result(s) };
    let info = s.doc.para_at(&m.at).and_then(|p| match p.object_at(m.at.off) {
        Some(InlineObject::Equation { linear, display, .. }) => Some((linear.clone(), *display)),
        _ => None,
    });
    let (linear, display) = info.unwrap_or_default();
    Ok(json!({"editing": true, "linear": linear, "display": display, "pos": serde_json::to_value(&m.pos).unwrap_or(Value::Null)}))
}

/// Nodes from `linear`, `latex` or a gallery `id` / `builtin` parameter.
fn nodes_from(v: &Value) -> Option<Arg> {
    if let Some(id) = p::str(v, "id") {
        return crate::math_gallery::entry(id).map(|t| t.nodes());
    }
    if let Some(b) = p::str(v, "builtin") {
        return crate::math_gallery::BUILT_INS.iter().find(|(id, _, _)| *id == b).map(|(_, _, lin)| parse_linear(lin));
    }
    if let Some(l) = p::str(v, "latex") {
        return Some(parse_latex(l));
    }
    p::str(v, "linear").map(parse_linear)
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let selected = if s.sel.is_collapsed() { String::new() } else { s.selected_text() };
    let nodes = match nodes_from(v) {
        Some(n) => n,
        None if p::str(v, "id").is_some() || p::str(v, "builtin").is_some() => {
            return Err(CmdError::Params(
                "equation.insert: no such equation; `builtin` is one of pythagoras, area, quadratic, binomial, expansion, euler, derivative, taylor, gaussian, fourier, trig1, trig2, normal, bayes, and `id` one equation.gallery lists".into(),
            ));
        }
        // Selected text becomes the equation (it is converted).
        None => parse_linear(selected.trim()),
    };
    insert_nodes_as_equation(s, nodes, v)
}

fn insert_nodes_as_equation(s: &mut Session, nodes: Arg, v: &Value) -> CmdResult {
    s.math = None;
    let mut props = s.typing_props();
    // New, as typed text is: a tracked insertion when changes are tracked.
    props.fmt_change = None;
    props.del = None;
    props.ins = s.doc.settings.track_changes.then(|| new_revision(s, RevisionKind::Insert));
    let at = delete_selection(s)?;
    // On an empty line it's a display equation, in text an inline one.
    let empty_line = s.doc.para_at(&at).is_none_or(|p| p.text.trim().is_empty());
    let display = p::bool(v, "display").unwrap_or(empty_line);
    let linear = to_linear(&nodes);
    let caret = match me::next_placeholder(&nodes, &MathPos::default(), false) {
        Some(p) if !nodes.is_empty() => p,
        _ => MathPos::new(Vec::new(), me::units(&nodes)),
    };
    let obj = InlineObject::Equation { linear, display, math: Math { nodes, ..Default::default() }, uid: 0 };
    let end = s.doc.insert_object(&at, obj, &props)?;
    if p::bool(v, "edit").unwrap_or(true) {
        s.sel = Selection::caret(at.clone());
        s.math = Some(MathEdit { at, pos: caret, typed: Typed::default() });
    } else {
        s.sel = Selection::caret(end);
    }
    result(s)
}

/// Editing state produced by Edit Equation at a call's predicted caret.
pub fn edit_state_at(s: &Session, focus: &Pos, v: &Value) -> Option<MathEdit> {
    let is_eq = |at: &Pos| matches!(s.doc.para_at(at).and_then(|p| p.object_at(at.off)), Some(InlineObject::Equation { .. }));
    let at = s.math.as_ref().map(|m| m.at.clone()).or_else(|| {
        if is_eq(focus) { Some(focus.clone()) } else { focus.off.checked_sub(OBJ.len_utf8()).map(|off| Pos { off, ..focus.clone() }).filter(is_eq) }
    })?;
    let nodes = match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::Equation { math, linear, .. }) => {
            if math.nodes.is_empty() && !math.linear {
                parse_linear(linear)
            } else {
                math.nodes.clone()
            }
        }
        _ => return None,
    };
    let pos =
        v.get("pos").and_then(|p| serde_json::from_value::<MathPos>(p.clone()).ok()).unwrap_or_else(|| MathPos::new(Vec::new(), me::units(&nodes)));
    let typed = s.math.as_ref().filter(|m| m.at == at).map(|m| m.typed.clone()).unwrap_or_default();
    Some(MathEdit { pos: me::clamp(&nodes, &pos), at, typed })
}

fn edit(s: &mut Session, v: &Value) -> CmdResult {
    let m = edit_state_at(s, &s.sel.focus, v).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    s.sel = Selection::caret(m.at.clone());
    s.math = Some(m);
    s.close_typing();
    result(s)
}

fn exit(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(m) = s.math.take() {
        let before = p::bool(v, "before").unwrap_or(false);
        let off = if before { m.at.off } else { m.at.off + OBJ.len_utf8() };
        s.sel = Selection::caret(Pos { off, ..m.at });
        s.close_typing();
    }
    sel_result(s)
}

fn current(s: &Session) -> Result<MathEdit, CmdError> {
    s.math.clone().ok_or_else(|| CmdError::Disabled("not editing an equation".into()))
}

/// The most characters one call types into an equation.
const MOST_TYPED: usize = 10_000;

fn type_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?;
    let count = text.chars().count();
    if count > MOST_TYPED {
        return Err(CmdError::Failed(format!(
            "an equation takes at most {MOST_TYPED} characters at a time, and this is {count}; nothing was put in"
        )));
    }
    let style = TypeStyle { nor: s.math_normal_text };
    typing(s, |typing| {
        if text.is_empty() {
            typing.finish();
        } else {
            typing.type_text(text, style);
        }
    })?;
    result(s)
}

fn insert_structure(s: &mut Session, v: &Value) -> CmdResult {
    let nodes = nodes_from(v).ok_or_else(|| {
        CmdError::Params(
            "equation.insertStructure: give `id` (one equation.gallery lists), `linear` (such as \"a/b\") or `latex` (such as \"\\frac{a}{b}\")"
                .into(),
        )
    })?;
    if s.math.is_none() {
        // Outside an equation: a new equation holding the structure.
        return insert_nodes_as_equation(s, nodes, &json!({}));
    }
    typing(s, |typing| typing.insert_nodes(nodes))?;
    result(s)
}

fn insert_symbol(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "char")?.to_string();
    if c.is_empty() {
        return Err(CmdError::Params("equation.insertSymbol: `char` is the symbol to insert, such as \"α\" or \"≤\"; got an empty string".into()));
    }
    if s.math.is_none() {
        return insert_nodes_as_equation(s, parse_linear(&c), &json!({}));
    }
    let style = TypeStyle { nor: s.math_normal_text };
    typing(s, |typing| typing.insert_text(&c, style))?;
    result(s)
}

/// What command `id` does while a person has the caret in an equation, for the commands whose
/// content goes where the caret is: what is pasted, or picked among the symbols, is typed into the
/// equation. `None`: the command runs as it does in text (an agent's always does).
pub(crate) fn in_equation(id: &str) -> Option<fn(&mut Session, &Value) -> CmdResult> {
    match id {
        "edit.paste" | "edit.pasteText" | "edit.pasteMerge" => Some(|s, v| paste(s, super::edit::clip_text(s, v))),
        "edit.pasteSpecial" => Some(|s, v| {
            if p::str(v, "as").is_none() {
                // It only asks for its dialog.
                return super::paste::paste_special(s, v);
            }
            // HTML or RTF given without its text is not the last copy's text.
            let given = ["html", "rtf"].iter().any(|k| p::str(v, k).is_some()) && p::str(v, "text").is_none();
            paste(s, if given { None } else { super::edit::clip_text(s, v) })
        }),
        "edit.pasteClipboardItem" => Some(|s, v| {
            let text = super::edit::clip_item_text(s, v)?;
            paste(s, Some(text))
        }),
        "edit.pasteAllClipboard" => Some(|s, _| {
            let all: Vec<String> = s.clip_history.items().iter().rev().map(|item| item.text.clone()).collect();
            paste(s, Some(all.join(" ")))
        }),
        "symbol.insert" => Some(insert_symbol),
        _ => None,
    }
}

/// Types what the clipboard holds as text into the equation: its lines follow each other, and an
/// equation in it comes in linear format. A clipboard without text (a picture) pastes nothing.
fn paste(s: &mut Session, text: Option<String>) -> CmdResult {
    let text: String = text.unwrap_or_default().trim().chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| *c != OBJ).collect();
    if text.is_empty() {
        return Err(CmdError::Failed("only text can be pasted into an equation, and the clipboard has none".into()));
    }
    type_text(s, &json!({ "text": text }))
}

fn nodes_of(s: &Session, at: &Pos) -> Option<Arg> {
    match s.doc.para_at(at)?.object_at(at.off)? {
        InlineObject::Equation { math, linear, .. } => {
            Some(if math.nodes.is_empty() && !math.linear { parse_linear(linear) } else { math.nodes.clone() })
        }
        _ => None,
    }
}

/// What was typed before the caret, finished before it goes elsewhere ([`Typing::finish`]). That is
/// an edit, a part of the typing before it (`equation.type` with nothing to type); nothing waiting,
/// nothing changes.
pub fn finish(s: &mut Session) -> Result<(), CmdError> {
    if waits(s) && !closed(s) && !s.read_mode_refuses("equation.type") && !s.comment_only() {
        s.run("equation.type", &json!({"text": ""}))?;
    }
    Ok(())
}

/// Whether something typed in the equation is still to be built up.
fn waits(s: &Session) -> bool {
    would_change(s, |typing| {
        typing.finish();
    })
}

fn move_caret(s: &mut Session, v: &Value) -> CmdResult {
    finish(s)?;
    // The typing after the move is a step of its own, as it is after the text's caret moves.
    s.close_typing();
    let m = current(s)?;
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    if v.get("dir").is_some() {
        return Err(CmdError::Params("equation.move: the parameter is `direction`, not `dir`".into()));
    }
    let dir = p::str(v, "direction").unwrap_or("right");
    let next = match dir {
        "left" => me::move_left(&nodes, &m.pos),
        "right" => me::move_right(&nodes, &m.pos),
        "up" => Some(me::move_vertical(&nodes, &m.pos, true).unwrap_or(m.pos.clone())),
        "down" => Some(me::move_vertical(&nodes, &m.pos, false).unwrap_or(m.pos.clone())),
        "home" => Some(me::home_end(&nodes, &m.pos, false)),
        "end" => Some(me::home_end(&nodes, &m.pos, true)),
        "next" | "previous" => Some(me::next_placeholder(&nodes, &m.pos, dir == "previous").unwrap_or(m.pos.clone())),
        other => {
            return Err(CmdError::Params(format!(
                "equation.move: `direction` is one of left, right, up, down, home, end, next, previous; got `{other}`"
            )));
        }
    };
    match next {
        Some(p) => {
            if let Some(m) = s.math.as_mut() {
                m.pos = p;
            }
            result(s)
        }
        // Past either end: the caret leaves the equation.
        None => exit(s, &json!({"before": dir == "left"})),
    }
}

fn delete(s: &mut Session, back: bool) -> CmdResult {
    let m = current(s)?;
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    // An empty equation goes away entirely.
    if nodes.is_empty() {
        s.math = None;
        s.sel = Selection { anchor: m.at.clone(), focus: Pos { off: m.at.off + OBJ.len_utf8(), ..m.at.clone() } };
        let at = delete_selection(s)?;
        s.sel = Selection::caret(at);
        return sel_result(s);
    }
    typing(s, |typing| typing.delete(back))?;
    result(s)
}

/// Whether Backspace (or Delete) only moves the caret: into the structure it comes to, or nowhere.
fn deletes_nothing(s: &Session, back: bool) -> bool {
    let empty = s.math.as_ref().and_then(|m| nodes_of(s, &m.at)).is_none_or(|nodes| nodes.is_empty());
    !empty && !would_change(s, |typing| typing.delete(back))
}

/// The paragraph position Enter splits if the current equation has nothing to build.
pub fn enter_split_position(s: &Session, predicted: Option<&MathEdit>) -> Option<Pos> {
    let m = predicted.or(s.math.as_ref())?;
    let mut math = match s.doc.para_at(&m.at)?.object_at(m.at.off)? {
        InlineObject::Equation { math, .. } => Math { nodes: nodes_of(s, &m.at)?, ..math.clone() },
        _ => return None,
    };
    let builds = Typing::of(&mut math, m, s.math_latex).enter();
    (!builds).then(|| Pos { off: m.at.off.saturating_add(OBJ.len_utf8()), ..m.at.clone() })
}

fn enter(s: &mut Session, _: &Value) -> CmdResult {
    let m = current(s)?;
    if typing(s, |typing| typing.enter())? {
        return result(s);
    }
    // Nothing to build: Enter ends the equation and starts a new paragraph.
    s.math = None;
    let after = Pos { off: m.at.off + OBJ.len_utf8(), ..m.at };
    let new = split_para(s, &after)?;
    s.sel = Selection::caret(new);
    sel_result(s)
}

/// Built-up ↔ linear form for one equation's nodes.
fn convert_math(math: &mut Math, professional: bool, latex: bool) {
    if professional {
        if math.linear {
            let text = plain(&math.nodes);
            math.nodes = if latex { parse_latex(&text) } else { parse_linear(&text) };
            math.linear = false;
        }
    } else if !math.linear {
        let text = if latex { to_latex(&math.nodes) } else { to_linear(&math.nodes) };
        math.nodes = vec![MNode::Run(kition_office_core::math::MRun { text, lit: true, ..Default::default() })];
        math.linear = true;
    }
}

fn convert(s: &mut Session, v: &Value) -> CmdResult {
    let professional = p::str(v, "to").map(|t| !t.eq_ignore_ascii_case("linear")).unwrap_or(true);
    let latex = s.math_latex;
    if p::bool(v, "all").unwrap_or(false) {
        let mut n = 0;
        let stories: Vec<kition_doc_doc::StoryRef> =
            std::iter::once(kition_doc_doc::StoryRef::Body).chain(s.doc.parts.keys().map(|k| kition_doc_doc::StoryRef::Part(*k))).collect();
        for story in stories {
            for path in s.doc.para_paths(story) {
                let offs: Vec<usize> = s
                    .doc
                    .para(story, &path)
                    .map(|p| p.object_offsets().into_iter().filter(|o| matches!(p.object_at(*o), Some(InlineObject::Equation { .. }))).collect())
                    .unwrap_or_default();
                for off in offs {
                    let at = Pos { story, path: path.clone(), off };
                    with_eq(s, &at, |math, _| convert_math(math, professional, latex))?;
                    n += 1;
                }
            }
        }
        if let Some(m) = s.math.as_mut() {
            m.pos = MathPos::default();
        }
        s.clamp_selection();
        return Ok(json!({"converted": n}));
    }
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let mut end = 0;
    with_eq(s, &at, |math, _| {
        convert_math(math, professional, latex);
        end = me::units(&math.nodes);
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = MathPos::new(Vec::new(), end);
    }
    result(s)
}

fn set_display(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    with_eq(s, &at, |_, display| *display = p::bool(v, "value").unwrap_or(!*display))?;
    result(s)
}

fn justify(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    if v.get("jc").is_some() {
        return Err(CmdError::Params("equation.justify: the parameter is `align`, not `jc`".into()));
    }
    let jc = match p::str(v, "align").unwrap_or("centerGroup") {
        "left" => MathJc::Left,
        "right" => MathJc::Right,
        "center" => MathJc::Center,
        "centerGroup" => MathJc::CenterGroup,
        x => return Err(CmdError::Params(format!("equation.justify: `align` is one of centerGroup, center, left, right; got `{x}`"))),
    };
    with_eq(s, &at, |math, display| {
        math.jc = jc;
        *display = true;
    })?;
    result(s)
}

/// Add (or remove) an automatic equation number: `#` with nothing after it.
fn number(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let mut pos_reset = false;
    with_eq(s, &at, |math, display| {
        let numbered = matches!(math.nodes.as_slice(), [MNode::EqArr { rows }] if rows.iter().any(|r| kition_office_core::math::has_number_mark(r)));
        let want = p::bool(v, "value").unwrap_or(!numbered);
        if want && !numbered {
            let mut row = std::mem::take(&mut math.nodes);
            row.push(MNode::Run(kition_office_core::math::MRun::new("#")));
            math.nodes = vec![MNode::EqArr { rows: vec![row] }];
            *display = true;
            pos_reset = true;
        } else if !want && numbered {
            if let [MNode::EqArr { rows }] = math.nodes.as_mut_slice()
                && let Some(row) = rows.first_mut()
            {
                // Drop everything from the `#` on.
                let mut out = Vec::new();
                for n in std::mem::take(row) {
                    if let MNode::Run(mut r) = n {
                        if let Some(k) = r.text.find('#') {
                            r.text.truncate(k);
                            if !r.text.is_empty() {
                                out.push(MNode::Run(r));
                            }
                            break;
                        }
                        out.push(MNode::Run(r));
                    } else {
                        out.push(n);
                    }
                }
                math.nodes = out;
            }
            pos_reset = true;
        }
    })?;
    if pos_reset && let Some(m) = s.math.as_mut() {
        m.pos = MathPos::default();
    }
    s.clamp_selection();
    result(s)
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let nodes =
        nodes_from(v).ok_or_else(|| CmdError::Params("equation.set: give `linear` (such as \"x^2+1\") or `latex` (such as \"x^{2}+1\")".into()))?;
    let end = me::units(&nodes);
    with_eq(s, &at, |math, _| {
        math.nodes = nodes;
        math.linear = false;
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = MathPos::new(Vec::new(), end);
    }
    result(s)
}

fn get(s: &mut Session, _: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let Some(InlineObject::Equation { linear, display, math, .. }) = s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    let nodes = if math.nodes.is_empty() && !math.linear { parse_linear(linear) } else { math.nodes.clone() };
    Ok(json!({
        "linear": linear,
        "latex": to_latex(&nodes),
        "display": display,
        "linearForm": math.linear,
        "editing": s.math.is_some(),
        "pos": s.math.as_ref().map(|m| serde_json::to_value(&m.pos).unwrap_or(Value::Null)),
        "at": super::pos_json(&s.doc, &at),
    }))
}

fn structure_actions(s: &mut Session, _: &Value) -> CmdResult {
    let m = current(s)?;
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let acts: Vec<Value> =
        me::structure_actions(&nodes, &m.pos).into_iter().map(|(l, a, label)| json!({"level": l, "action": a, "label": label})).collect();
    Ok(json!({"actions": acts}))
}

fn structure(s: &mut Session, v: &Value) -> CmdResult {
    let m = current(s)?;
    let action = p::req_str(v, "action")?.to_string();
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let level = match p::u64(v, "level") {
        Some(l) => l as usize,
        None => me::structure_actions(&nodes, &m.pos)
            .into_iter()
            .find(|(_, a, _)| *a == action)
            .map(|(l, _, _)| l)
            .ok_or_else(|| CmdError::Params(format!("{action} doesn't apply here")))?,
    };
    let mut pos = None;
    with_eq(s, &m.at, |math, _| pos = me::apply_structure(&mut math.nodes, &m.pos, level, &action))?;
    let pos = pos.ok_or_else(|| CmdError::Params(format!("{action} doesn't apply here")))?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

fn gallery(_: &mut Session, _: &Value) -> CmdResult {
    let structures: Vec<Value> = crate::math_gallery::STRUCTURES
        .iter()
        .map(|g| {
            json!({
                "id": g.id,
                "label": g.label.replace('\n', " "),
                "sections": g.sections.iter().map(|(name, ts)| json!({
                    "name": name,
                    "entries": ts.iter().map(|t| json!({"id": t.id, "label": t.label, "linear": t.linear})).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let symbols: Vec<Value> = crate::math_gallery::SYMBOL_SETS.iter().map(|(n, chars)| json!({"name": n, "chars": chars})).collect();
    let builtins: Vec<Value> = crate::math_gallery::BUILT_INS.iter().map(|(id, l, lin)| json!({"id": id, "label": l, "linear": lin})).collect();
    Ok(json!({"structures": structures, "symbols": symbols, "builtins": builtins}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use kition_doc_doc::Document;

    fn session() -> Session {
        let mut s = Session::new(Document::new());
        s.run("file.setText", &json!({"text": ""})).unwrap();
        s
    }

    fn linear(s: &Session) -> String {
        s.math.as_ref().and_then(|m| s.doc.para_at(&m.at).and_then(|p| p.object_at(m.at.off))).map(|o| o.plain_text().to_string()).unwrap_or_default()
    }

    #[test]
    fn type_an_equation_like_word() {
        let mut s = session();
        s.run("equation.insert", &json!({})).unwrap();
        assert!(s.math.is_some(), "editing the new equation");
        // An empty line gives a display equation.
        assert!(matches!(s.doc.para_at(&s.math.as_ref().unwrap().at).unwrap().object_at(0), Some(InlineObject::Equation { display: true, .. })));
        for t in ["x", "=", "(-b\\pm", " ", "\\sqrt", " ", "(b^2-4ac))/2a", " "] {
            s.run("equation.type", &json!({"text": t})).unwrap();
        }
        assert_eq!(linear(&s), "x=(-b±√(b^2-4ac))/2a");
        let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
        assert!(matches!(nodes.get(1), Some(MNode::Frac { .. })), "{nodes:#?}");
        // One undo step for the typing.
        s.run("equation.exit", &json!({})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert!(linear(&s).is_empty());
    }

    #[test]
    fn structures_symbols_and_navigation() {
        let mut s = session();
        s.run("equation.insertStructure", &json!({"id": "frac.stacked"})).unwrap();
        s.run("equation.type", &json!({"text": "1"})).unwrap();
        s.run("equation.move", &json!({"direction": "down"})).unwrap();
        s.run("equation.insertSymbol", &json!({"char": "π"})).unwrap();
        assert_eq!(linear(&s), "1/π");
        s.run("equation.move", &json!({"direction": "right"})).unwrap();
        s.run("equation.insertStructure", &json!({"id": "nary.sumLimits"})).unwrap();
        s.run("equation.type", &json!({"text": "k=1"})).unwrap();
        s.run("equation.move", &json!({"direction": "next"})).unwrap();
        s.run("equation.type", &json!({"text": "n"})).unwrap();
        s.run("equation.move", &json!({"direction": "next"})).unwrap();
        s.run("equation.type", &json!({"text": "k"})).unwrap();
        assert_eq!(linear(&s), "1/π∑_(k=1)^n▒k");
        let r = s.run("equation.get", &json!({})).unwrap();
        assert!(r["latex"].as_str().unwrap().contains("\\sum"));
        // Moving right past the end leaves the equation.
        for _ in 0..20 {
            if s.math.is_none() {
                break;
            }
            let _ = s.run("equation.move", &json!({"direction": "right"}));
        }
        assert!(s.math.is_none());
    }

    #[test]
    fn numbering_conversion_and_display() {
        let mut s = session();
        s.run("equation.insert", &json!({"linear": "E=mc^2"})).unwrap();
        s.run("equation.type", &json!({"text": "#(1)"})).unwrap();
        s.run("equation.enter", &json!({})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#(1)");
        s.run("equation.number", &json!({"value": false})).unwrap();
        assert_eq!(linear(&s), "E=mc^2");
        s.run("equation.number", &json!({})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#");
        s.run("equation.convert", &json!({"to": "linear"})).unwrap();
        s.run("equation.convert", &json!({"to": "professional"})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#");
        s.run("equation.display", &json!({"value": false})).unwrap();
        let r = s.run("equation.get", &json!({})).unwrap();
        assert_eq!(r["display"], false);
        // LaTeX input.
        s.run("equation.set", &json!({"latex": "\\frac{a}{b}"})).unwrap();
        assert_eq!(linear(&s), "a/b");
        // Backspacing an equation empty, then once more, removes it.
        let mut n = 0;
        while s.math.is_some() && n < 50 {
            s.run("equation.backspace", &json!({})).unwrap();
            n += 1;
        }
        assert!(s.math.is_none());
        assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().objects.len(), 0);
    }

    #[test]
    fn gallery_lists_everything() {
        let mut s = session();
        let g = s.run("equation.gallery", &json!({})).unwrap();
        assert_eq!(g["structures"].as_array().unwrap().len(), 11);
        assert!(g["symbols"].as_array().unwrap().len() >= 8);
        for b in crate::math_gallery::BUILT_INS {
            let mut s = session();
            s.run("equation.insert", &json!({"builtin": b.0, "edit": false})).unwrap();
        }
    }
}
