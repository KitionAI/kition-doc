//! Equations: insert (empty, from the gallery, linear format or LaTeX), edit in place (type,
//! structures, symbols, caret movement, delete, build-up), convert between built-up and linear
//! form, inline/display, justification and equation numbers.

use kition_doc_doc::para::OBJ;
use kition_doc_doc::{InlineObject, Pos};
use kition_office_core::math::edit::{self as me, MathPos, TypeStyle};
use kition_office_core::math::latex::{parse_latex, to_latex};
use kition_office_core::math::{Arg, MNode, Math, MathJc, parse_linear, to_linear};
use serde_json::{Value, json};

use super::{delete_selection, sel_result, split_para};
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
            .params(r#"{"text": string (empty: only finish what was typed, as a space does)}"#),
        CommandSpec::new("equation.insertStructure", "Insert Structure", "Equation › Structures", insert_structure)
            .params(r#"{"id"?: string (see equation.gallery), "linear"?: string, "latex"?: string}"#),
        CommandSpec::new("equation.insertSymbol", "Insert Symbol", "Equation › Symbols", insert_symbol).params(r#"{"char": string}"#),
        CommandSpec::new("equation.move", "Move in Equation", "Equation", move_caret)
            .pure()
            .when(editing)
            .params(r#"{"direction": "left|right|up|down|home|end|next|previous"}"#),
        CommandSpec::new("equation.backspace", "Delete Back in Equation", "Equation", |s, _| delete(s, true)).when(editing),
        CommandSpec::new("equation.delete", "Delete in Equation", "Equation", |s, _| delete(s, false)).when(editing),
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

/// Run `f` on the equation at `at`; keeps its linear text in step and drops the source OMML
/// (it no longer matches).
fn with_eq<R>(s: &mut Session, at: &Pos, f: impl FnOnce(&mut Math, &mut bool) -> R) -> Result<R, CmdError> {
    let para = s.doc.para_mut(at.story, &at.path)?;
    let Some(InlineObject::Equation { linear, display, math, .. }) = para.object_at_mut(at.off) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    if math.nodes.is_empty() && !linear.is_empty() && !math.linear {
        math.nodes = parse_linear(linear);
    }
    let r = f(math, display);
    *linear = if math.linear { plain(&math.nodes) } else { to_linear(&math.nodes) };
    math.omml.clear();
    para.touch();
    Ok(r)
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
    let props = s.typing_props();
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
        s.math = Some(MathEdit { at, pos: caret });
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
    Some(MathEdit { pos: me::clamp(&nodes, &pos), at })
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

fn type_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?.to_string();
    let m = current(s)?;
    let latex = s.math_latex;
    let style = TypeStyle { nor: s.math_normal_text };
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        if text.is_empty() {
            pos = finish_typed(math, &pos, latex).unwrap_or(pos.clone());
            return;
        }
        if math.linear {
            // Linear form is plain text: no build-up.
            pos = me::insert_text(&mut math.nodes, &pos, &text, TypeStyle::default());
            set_literal(&mut math.nodes);
            return;
        }
        for c in text.chars().take(10_000) {
            let rel = matches!(kition_office_core::math::math_class(c), kition_office_core::math::MClass::Rel);
            if !style.nor
                && (c == ' ' || c == '\t' || rel)
                && let Some(p) = finish_typed(math, &pos, latex)
            {
                pos = p;
                if c == ' ' {
                    continue;
                }
            }
            pos = me::insert_text(&mut math.nodes, &pos, &c.to_string(), style);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

/// Runs of a linear-form equation are literal text.
fn set_literal(nodes: &mut Arg) {
    for n in nodes.iter_mut() {
        if let MNode::Run(r) = n {
            r.lit = true;
        }
    }
}

fn insert_structure(s: &mut Session, v: &Value) -> CmdResult {
    let nodes = nodes_from(v).ok_or_else(|| {
        CmdError::Params(
            "equation.insertStructure: give `id` (one equation.gallery lists), `linear` (such as \"a/b\") or `latex` (such as \"\\frac{a}{b}\")"
                .into(),
        )
    })?;
    let Some(m) = s.math.clone() else {
        // Outside an equation: a new equation holding the structure.
        return insert_nodes_as_equation(s, nodes, &json!({}));
    };
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        if math.linear {
            pos = me::insert_text(&mut math.nodes, &pos, &to_linear(&nodes), TypeStyle::default());
            set_literal(&mut math.nodes);
        } else {
            pos = me::insert_nodes(&mut math.nodes, &pos, nodes);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

fn insert_symbol(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "char")?.to_string();
    if c.is_empty() {
        return Err(CmdError::Params("equation.insertSymbol: `char` is the symbol to insert, such as \"α\" or \"≤\"; got an empty string".into()));
    }
    let Some(m) = s.math.clone() else {
        return insert_nodes_as_equation(s, parse_linear(&c), &json!({}));
    };
    let mut pos = m.pos.clone();
    let style = TypeStyle { nor: s.math_normal_text };
    with_eq(s, &m.at, |math, _| {
        pos = me::insert_text(&mut math.nodes, &pos, &c, style);
        if math.linear {
            set_literal(&mut math.nodes);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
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

/// Finishes what was typed before `at`: a name AutoCorrect knows (`\\alpha`), then what stands
/// linear there is built up (`x^2`, `a/b`). Answers the caret after it when there was something.
fn finish_typed(math: &mut Math, at: &MathPos, latex: bool) -> Option<MathPos> {
    if math.linear {
        return None;
    }
    let corrected = me::autocorrect(&mut math.nodes, at);
    let built = me::build_up(&mut math.nodes, corrected.as_ref().unwrap_or(at), latex);
    built.or(corrected)
}

/// What was typed before the caret, finished before it goes elsewhere ([`finish_typed`]). That is
/// an edit, a part of the typing before it (`equation.type` with nothing to type); nothing waiting,
/// nothing changes.
pub fn finish(s: &mut Session) -> Result<(), CmdError> {
    let Some(m) = s.math.clone().filter(|_| !s.math_normal_text) else { return Ok(()) };
    let linear = matches!(s.doc.para_at(&m.at).and_then(|p| p.object_at(m.at.off)), Some(InlineObject::Equation { math, .. }) if math.linear);
    let Some(nodes) = nodes_of(s, &m.at).filter(|_| !linear) else { return Ok(()) };
    let waits = finish_typed(&mut Math { nodes, ..Default::default() }, &m.pos, s.math_latex).is_some();
    if waits && !s.read_mode_refuses("equation.type") && !s.comment_only() {
        s.run("equation.type", &json!({"text": ""}))?;
    }
    Ok(())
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
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        pos = if back { me::delete_back(&mut math.nodes, &pos) } else { me::delete_forward(&mut math.nodes, &pos) };
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

fn build_on_enter(math: &mut Math, at: &MathPos, latex: bool) -> (MathPos, bool) {
    let finished = finish_typed(math, at, latex);
    if !math.linear && me::number_equation(&mut math.nodes) {
        return (MathPos::new(Vec::new(), me::units(&math.nodes)), true);
    }
    let changed = finished.is_some();
    (finished.unwrap_or_else(|| at.clone()), changed)
}

/// The paragraph position Enter splits if the current equation has nothing to build.
pub fn enter_split_position(s: &Session, predicted: Option<&MathEdit>) -> Option<Pos> {
    let m = predicted.or(s.math.as_ref())?;
    let (mut math, linear) = match s.doc.para_at(&m.at)?.object_at(m.at.off)? {
        InlineObject::Equation { math, linear, .. } => (math.clone(), linear),
        _ => return None,
    };
    if math.nodes.is_empty() && !linear.is_empty() && !math.linear {
        math.nodes = parse_linear(linear);
    }
    let (_, changed) = build_on_enter(&mut math, &m.pos, s.math_latex);
    (!changed).then(|| Pos { off: m.at.off.saturating_add(OBJ.len_utf8()), ..m.at.clone() })
}

fn enter(s: &mut Session, _: &Value) -> CmdResult {
    let m = current(s)?;
    let latex = s.math_latex;
    let (pos, changed) = with_eq(s, &m.at, |math, _| build_on_enter(math, &m.pos, latex))?;
    if changed {
        if let Some(m) = s.math.as_mut() {
            m.pos = pos;
        }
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
