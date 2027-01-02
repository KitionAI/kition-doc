//! Character formatting (Home › Font).

use kition_doc_doc::Pos;
use kition_doc_doc::color::color_json;
use kition_doc_doc::props::{Border, CharProps, Highlight, Underline, VertAlign};
use kition_doc_doc::resolve::ResolvedChar;
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The standard font size list.
pub const SIZES: [f32; 17] = [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0, 72.0];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", |s, v| {
            // For complex-script (Persian, Arabic) text too: an unset `bold_cs` follows `bold`.
            toggle(
                s,
                v,
                |r| r.bold,
                |c, on| {
                    c.bold = Some(on);
                    c.bold_cs = None;
                },
            )
        })
        .key("Mod+B")
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.italic", "Italic", "Home › Font", |s, v| {
            toggle(
                s,
                v,
                |r| r.italic,
                |c, on| {
                    c.italic = Some(on);
                    c.italic_cs = None;
                },
            )
        })
        .key("Mod+I")
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.underline", "Underline", "Home › Font", underline)
            .key("Mod+U")
            .params(r#"{"value"?: bool, "style"?: "single|words|double|thick|dotted|dottedThick|dashed|dashedThick|longDashed|longDashedThick|dotDash|dotDashThick|dotDotDash|dotDotDashThick|wavy|wavyThick|wavyDouble"}"#),
        CommandSpec::new("format.doubleUnderline", "Double Underline", "Home › Font › Underline", |s, _| {
            underline(s, &json!({"style": "double"}))
        })
        .key("Mod+Shift+D"),
        CommandSpec::new("format.wordUnderline", "Underline Words Only", "Home › Font › Underline", |s, _| {
            underline(s, &json!({"style": "words"}))
        })
        .key("Mod+Shift+W"),
        CommandSpec::new("format.strikethrough", "Strikethrough", "Home › Font", |s, v| {
            toggle(s, v, |r| r.strike, |c, on| c.strike.single = Some(on))
        })
        .params(r#"{"value"?: bool}"#),
        // Note: off clears the direct property only; a border inherited from a character style stays on.
        CommandSpec::new("format.border", "Character Border", "Home › Font", |s, v| {
            toggle(s, v, |r| r.border.is_some(), |c, on| c.border = on.then(|| Border::single(0.5)))
        })
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.doubleStrikethrough", "Double Strikethrough", "Home › Font › Font", |s, v| {
            toggle(s, v, |r| r.double_strike, |c, on| c.strike.double = Some(on))
        }),
        CommandSpec::new("format.subscript", "Subscript", "Home › Font", |s, v| {
            toggle(
                s,
                v,
                |r| r.vert_align == VertAlign::Subscript,
                |c, on| c.vert_align = Some(if on { VertAlign::Subscript } else { VertAlign::Baseline }),
            )
        })
        .key("Mod+="),
        CommandSpec::new("format.superscript", "Superscript", "Home › Font", |s, v| {
            toggle(
                s,
                v,
                |r| r.vert_align == VertAlign::Superscript,
                |c, on| c.vert_align = Some(if on { VertAlign::Superscript } else { VertAlign::Baseline }),
            )
        })
        .key("Mod+Shift+="),
        CommandSpec::new("format.allCaps", "All Caps", "Home › Font › Font", |s, v| toggle(s, v, |r| r.caps, |c, on| c.caps.all = Some(on)))
            .key("Mod+Shift+A"),
        CommandSpec::new("format.smallCaps", "Small Caps", "Home › Font › Font", |s, v| {
            toggle(s, v, |r| r.small_caps, |c, on| c.caps.small = Some(on))
        })
        .key("Mod+Shift+K"),
        CommandSpec::new("format.hidden", "Hidden", "Home › Font › Font", |s, v| toggle(s, v, |r| r.hidden, |c, on| c.hidden = Some(on)))
            .key("Mod+Shift+H"),
        CommandSpec::new("format.outline", "Outline", "Home › Font › Text Effects", |s, v| {
            toggle(s, v, |r| r.outline, |c, on| c.outline = Some(on))
        }),
        CommandSpec::new("format.shadow", "Shadow", "Home › Font › Text Effects", |s, v| toggle(s, v, |r| r.shadow, |c, on| c.shadow = Some(on))),
        CommandSpec::new("format.emboss", "Emboss", "Home › Font › Font", |s, v| toggle(s, v, |r| r.emboss, |c, on| c.emboss = Some(on))),
        CommandSpec::new("format.engrave", "Engrave", "Home › Font › Font", |s, v| toggle(s, v, |r| r.engrave, |c, on| c.engrave = Some(on))),
        CommandSpec::new("format.fontName", "Font", "Home › Font", font).key("Mod+Shift+F").params(r#"{"fontFamily": string}"#),
        CommandSpec::new("format.fontSize", "Font Size", "Home › Font", size).key("Mod+Shift+P").params(r#"{"fontSize": pt}"#),
        // ⌘] and ⌘[ go through the size list as ⌘⇧> and ⌘⇧< do; one point at a time
        // has no key.
        CommandSpec::new("format.increaseFontSize", "Increase Font Size", "Home › Font", |s, _| step_size(s, 1))
            .key("Mod+] / Mod+Shift+. / Mod+Shift+>"),
        CommandSpec::new("format.decreaseFontSize", "Decrease Font Size", "Home › Font", |s, _| step_size(s, -1))
            .key("Mod+[ / Mod+Shift+, / Mod+Shift+<"),
        CommandSpec::new("format.increaseFontSizeByOne", "Grow Font 1 Point", "Home › Font", |s, _| nudge_size(s, 1.0)),
        CommandSpec::new("format.decreaseFontSizeByOne", "Shrink Font 1 Point", "Home › Font", |s, _| nudge_size(s, -1.0)),
        CommandSpec::new("format.color", "Font Color", "Home › Font", color)
            .params(r##"{"color": {"rgb": "#RRGGBB"} | {"theme": "accent1", "mods": [{"kind": "luminanceMultiply", "amount": 0.75}]} | {"auto": true}}"##),
        CommandSpec::new("format.highlight", "Text Highlight Color", "Home › Font", highlight).params(
            r#"{"color": "yellow|brightGreen|turquoise|pink|blue|red|darkBlue|teal|green|violet|darkRed|darkYellow|gray50|gray25|black|none"}"#,
        ),
        CommandSpec::new("format.shading", "Character Shading", "Home › Font", |s, v| {
            let c = p::fill(v, "color")?;
            apply(s, &|x| {
                x.shading.clone_from(&c);
                x.shading_kept = None;
            })
        })
        .params(r##"{"color": {"rgb": "#RRGGBB"} | {"theme": "accent1"} | null}"##),
        CommandSpec::new("format.changeCase", "Change Case", "Home › Font", change_case)
            .key("Shift+F3")
            .params(r#"{"mode"?: "sentence|lower|upper|title|toggle"}"#),
        CommandSpec::new("format.clear", "Clear All Formatting", "Home › Font", clear),
        CommandSpec::new("format.resetChar", "Reset Character Formatting", "Home › Font", reset_char).key("Mod+Space"),
        CommandSpec::new("format.spacing", "Character Spacing", "Home › Font › Font › Advanced", |s, v| {
            let x = p::f32(v, "spacing")
                .ok_or_else(|| {
                    CmdError::Params(
                        "format.spacing: `spacing` (number) is required: the space added between the characters, in points (negative condenses them), -100 to 100".into(),
                    )
                })?
                .clamp(-100.0, 100.0);
            apply(s, &|c| c.spacing = Some(x))
        })
        .params(r#"{"spacing": pt (added between the characters; negative condenses)}"#),
        CommandSpec::new("format.scale", "Character Scale", "Home › Font › Font › Advanced", |s, v| {
            // A fraction (1 is unchanged), as `scale` is stored; the model keeps percent.
            let x = (p::req_f32(v, "scale")? * 100.0).clamp(1.0, 600.0);
            apply(s, &|c| c.scale = Some(x))
        })
        .params(r#"{"scale": number (a fraction: 1 is unchanged, 0.01 to 6)}"#),
        CommandSpec::new("format.position", "Character Position", "Home › Font › Font › Advanced", |s, v| {
            let x = p::f32(v, "position")
                .ok_or_else(|| {
                    CmdError::Params(
                        "format.position: `position` (number) is required: how far the characters are raised from the baseline, in points (negative lowers them), -1584 to 1584".into(),
                    )
                })?
                .clamp(-1584.0, 1584.0);
            apply(s, &|c| c.position = Some(x))
        })
        .params(r#"{"position": pt (raised from the baseline; negative lowers)}"#),
        CommandSpec::new("format.charStyle", "Apply Character Style", "Home › Styles", char_style).params(r#"{"style": string}"#),
        CommandSpec::new("format.set", "Set Character Formatting", "Home › Font › Font", set).params(r#"{"props": CharProps}"#),
        CommandSpec::new("format.fontDialog", "Font Dialog", "Home › Font", |s, _| {
            s.ui_requests.push(json!({"open": "font"}));
            sel_result(s)
        })
        .key("Mod+D")
        .pure(),
        CommandSpec::new("format.state", "Formatting at Selection", "Home › Font", |s, _| Ok(state(s))).pure(),
        CommandSpec::new("font.list", "Fonts", "Home › Font", |s, _| Ok(font_list(s))).pure(),
    ]
}

/// The selection to format: the selection, or the word around a collapsed caret (the
/// whole word is formatted when the caret is inside one). `None` = caret between words.
fn target(s: &Session) -> Option<(Pos, Pos)> {
    let (a, b) = s.sel.ordered();
    if a != b {
        return Some((a, b));
    }
    let p = s.doc.para_at(&a)?;
    let is_w = |c: char| c.is_alphanumeric() || c == '\'' || c == '_';
    let before = p.text.get(..a.off)?.chars().next_back();
    let after = p.text.get(a.off..)?.chars().next();
    if before.is_some_and(is_w) && after.is_some_and(is_w) {
        let (x, y) = p.word_at(a.off);
        // word_at includes trailing spaces; only the word is formatted.
        let word_end = p.text.get(x..y).map(|w| x + w.trim_end().len()).unwrap_or(y);
        return Some((Pos { off: x, ..a.clone() }, Pos { off: word_end, ..a }));
    }
    None
}

/// The non-empty rows of a column selection, if one is active; each cell's content of a block of
/// table cells.
fn column_rows(s: &Session) -> Option<Vec<(Pos, Pos)>> {
    let Some(segs) = s.column_segments() else {
        // Empty cells give nothing to format (the text between the block's ends is not its).
        return Some(super::cells::block(s)?.ranges(&s.doc).into_iter().filter(|(a, b)| a != b).collect());
    };
    let rows: Vec<(Pos, Pos)> = segs
        .iter()
        .map(|(a, b)| (s.doc.clamp(a), s.doc.clamp(b)))
        .filter(|(a, b)| a != b && a.path == b.path && a.story == b.story)
        .map(|(a, b)| if a <= b { (a, b) } else { (b, a) })
        .collect();
    // An empty block (column mode just started) formats like a caret.
    (!rows.is_empty()).then_some(rows)
}

/// Apply a change to the selection (or the pending caret formatting).
pub fn apply(s: &mut Session, f: &dyn Fn(&mut CharProps)) -> CmdResult {
    // A column selection formats each row's piece.
    if let Some(rows) = column_rows(s) {
        for (a, b) in rows {
            s.doc.format_range(&a, &b, f)?;
        }
        return sel_result(s);
    }
    match target(s) {
        Some((a, b)) => {
            s.doc.format_range(&a, &b, f)?;
        }
        None => {
            let mut pend = s.typing_props();
            f(&mut pend);
            s.pending = Some(pend);
            // An empty paragraph's mark takes the formatting too (so it shows the new size).
            let fpos = s.sel.focus.clone();
            if s.doc.para_at(&fpos).is_some_and(|p| p.is_empty())
                && let Ok(para) = s.doc.para_mut(fpos.story, &fpos.path)
            {
                f(&mut para.mark);
                para.touch();
            }
        }
    }
    sel_result(s)
}

/// The character properties every character in the target (or the caret) has as set on it, each
/// with its paragraph's style: what the formatting resolves from.
fn targeted(s: &Session) -> Vec<(Option<String>, CharProps)> {
    let mut out = Vec::new();
    if let Some(rows) = column_rows(s) {
        for (a, b) in rows {
            let Some(p) = s.doc.para_at(&a) else { continue };
            for (r, c) in p.run_ranges() {
                if r.end > a.off && r.start < b.off {
                    out.push((p.props.style.clone(), c.clone()));
                }
            }
            if out.len() > 10_000 {
                break;
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let Some((a, b)) = target(s) else {
        let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.clone());
        out.push((style, s.typing_props()));
        return out;
    };
    for path in s.doc.paths_between(&a, &b) {
        let Some(p) = s.doc.para(a.story, &path) else { continue };
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { p.len() };
        for (r, c) in p.run_ranges() {
            if r.end > from && r.start < to {
                out.push((p.props.style.clone(), c.clone()));
            }
        }
        if out.len() > 10_000 {
            break;
        }
    }
    if out.is_empty() {
        let style = s.doc.para_at(&a).and_then(|p| p.props.style.clone());
        out.push((style, s.typing_props()));
    }
    out
}

/// Resolved formatting of every character in the target (or the caret).
fn resolved(s: &Session) -> Vec<ResolvedChar> {
    targeted(s).iter().map(|(style, c)| s.doc.styles.resolve_char(style.as_deref(), c)).collect()
}

/// The character properties set directly on the target, under their stored names and in their
/// stored values: the members every targeted character sets to one value (`props`), and the names
/// of the members the characters set differently or only some of them set (`mixed`).
fn direct(s: &Session) -> (serde_json::Map<String, Value>, Vec<String>) {
    let maps: Vec<serde_json::Map<String, Value>> = targeted(s)
        .iter()
        .map(|(_, c)| match serde_json::to_value(c) {
            Ok(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        })
        .collect();
    let mut names: Vec<&String> = maps.iter().flat_map(|m| m.keys()).collect();
    names.sort();
    names.dedup();
    let (mut props, mut mixed) = (serde_json::Map::new(), Vec::new());
    for name in names {
        let first = maps.first().and_then(|m| m.get(name));
        match first {
            Some(v) if maps.iter().all(|m| m.get(name) == Some(v)) => {
                props.insert(name.clone(), v.clone());
            }
            _ => mixed.push(name.clone()),
        }
    }
    (props, mixed)
}

fn toggle(s: &mut Session, v: &Value, get: fn(&ResolvedChar) -> bool, set: fn(&mut CharProps, bool)) -> CmdResult {
    let on = match p::bool(v, "value") {
        Some(b) => b,
        None => !resolved(s).iter().all(get),
    };
    apply(s, &|c| set(c, on))
}

fn underline(s: &mut Session, v: &Value) -> CmdResult {
    let style = match p::str(v, "style") {
        None => None,
        Some(word) => Some(Underline::parse(word).filter(|u| *u != Underline::None).ok_or_else(|| {
            let words: Vec<&str> = Underline::ALL.iter().filter(|u| **u != Underline::None).map(|u| u.name()).collect();
            CmdError::Params(format!(
                "format.underline: `style` is one of {}; got `{word}` (turn the underline off with `\"value\": false`)",
                words.join(", ")
            ))
        })?),
    };
    let on = match (p::bool(v, "value"), style) {
        (Some(b), _) => b,
        (None, Some(_)) => true,
        (None, None) => !resolved(s).iter().all(|r| r.underline != Underline::None),
    };
    let u = if on { style.unwrap_or(Underline::Single) } else { Underline::None };
    apply(s, &|c| c.underline = Some(u))
}

fn font(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "fontFamily")?.trim().to_string();
    if name.is_empty() || name.len() > 128 {
        return Err(CmdError::Params(format!("format.fontName: `fontFamily` is a font family name of 1 to 128 bytes; got `{name}`")));
    }
    // The font applies to Persian/Arabic text in the selection too (its complex-script font), and
    // a Chinese, Japanese or Korean font to its East Asian text too.
    let east_asian = kition_doc_fonts::word::is_east_asian_family(&name);
    apply(s, &|c| {
        c.font = Some(name.clone());
        c.font_cs = Some(name.clone());
        if east_asian {
            c.font_ea = Some(name.clone());
        }
    })
}

fn size(s: &mut Session, v: &Value) -> CmdResult {
    let sz = p::req_f32(v, "fontSize")?;
    if !(1.0..=1638.0).contains(&sz) {
        return Err(CmdError::Params(format!("format.fontSize: `fontSize` is a size in points from 1 to 1638; got {sz}")));
    }
    // Sizes round to half points.
    let sz = (sz * 2.0).round() / 2.0;
    apply(s, &|c| {
        c.size = Some(sz);
        c.size_cs = None;
    })
}

fn current_size(s: &Session) -> f32 {
    resolved(s).first().map(|r| r.size).unwrap_or(12.0)
}

fn step_size(s: &mut Session, dir: i32) -> CmdResult {
    let cur = current_size(s);
    let next = if dir > 0 {
        SIZES.iter().copied().find(|x| *x > cur + 0.01).unwrap_or(((cur / 10.0).floor() + 1.0) * 10.0)
    } else {
        SIZES.iter().rev().copied().find(|x| *x < cur - 0.01).unwrap_or(1.0)
    };
    let next = next.clamp(1.0, 1638.0);
    // Each run steps from its own size when the selection mixes sizes.
    apply(s, &|c| {
        c.size = Some(next);
        c.size_cs = None;
    })
}

fn nudge_size(s: &mut Session, d: f32) -> CmdResult {
    let next = (current_size(s) + d).clamp(1.0, 1638.0);
    apply(s, &|c| {
        c.size = Some(next);
        c.size_cs = None;
    })
}

/// The shared colour (`kdm.Color`) `format.color` takes, as it is stored and as `format.state`
/// answers it.
fn color(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_color(v, "color").map_err(|e| CmdError::Params(format!("format.color: {e}")))?;
    apply(s, &|x| {
        x.color = Some(c.clone());
        x.color_kept = None;
        x.drop_text_fill();
    })
}

fn highlight(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::str(v, "color").unwrap_or("yellow");
    let h = Highlight::ALL
        .iter()
        .copied()
        .find(|h| {
            h.ooxml().eq_ignore_ascii_case(c)
                || h.name().replace(['-', ' ', '%'], "").eq_ignore_ascii_case(&c.replace(['-', ' ', '%'], ""))
                || format!("{h:?}").eq_ignore_ascii_case(c)
        })
        .ok_or_else(|| {
            CmdError::Params(format!(
                "format.highlight: `color` is one of {}; got `{c}`",
                Highlight::ALL.iter().map(|h| h.ooxml()).collect::<Vec<_>>().join(", ")
            ))
        })?;
    apply(s, &|x| x.highlight = Some(h))
}

fn change_case(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let (a, b) = if a == b { target(s).unwrap_or((a, b)) } else { (a, b) };
    if a == b {
        return sel_result(s);
    }
    let text = s.doc.copy_range(&a, &b).plain_text();
    let mode = p::str(v, "mode").map(str::to_string).unwrap_or_else(|| {
        // Shift+F3 cycles: lower → UPPER → Title → lower.
        if text.chars().any(char::is_lowercase) && text.chars().any(char::is_uppercase) && !is_title(&text) {
            "lower".into()
        } else if !text.chars().any(char::is_uppercase) {
            "upper".into()
        } else if text.chars().any(char::is_lowercase) {
            "lower".into()
        } else {
            "title".into()
        }
    });
    for path in s.doc.paths_between(&a, &b) {
        let (from, to, src) = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            (from, to, p.text.get(from..to).unwrap_or("").to_string())
        };
        let new = convert(&src, &mode, from == 0);
        if new.len() != src.len() {
            // Lengths differ (ß → SS): replace text keeping the first run's formatting.
            let para = s.doc.para_mut(a.story, &path)?;
            let props = para.props_of_char(from).clone();
            para.delete(from, to)?;
            para.insert_text(from, &new, &props)?;
        } else {
            let para = s.doc.para_mut(a.story, &path)?;
            if let Some(slice) = para.text.get(from..to)
                && slice.len() == new.len()
            {
                para.text.replace_range(from..to, &new);
                para.touch();
            }
        }
    }
    sel_result(s)
}

fn is_title(t: &str) -> bool {
    t.split_whitespace().all(|w| w.chars().next().is_some_and(char::is_uppercase))
}

fn convert(src: &str, mode: &str, para_start: bool) -> String {
    match mode {
        "upper" => src.to_uppercase(),
        "lower" => src.to_lowercase(),
        "toggle" => src.chars().map(|c| if c.is_uppercase() { c.to_lowercase().collect::<String>() } else { c.to_uppercase().collect() }).collect(),
        "title" => {
            let mut out = String::with_capacity(src.len());
            let mut up = true;
            for c in src.chars() {
                if up && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    up = false;
                } else {
                    out.extend(c.to_lowercase());
                }
                if c.is_whitespace() {
                    up = true;
                }
            }
            out
        }
        _ => {
            // Sentence case.
            let mut out = String::with_capacity(src.len());
            let mut up = para_start;
            for c in src.chars() {
                if up && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    up = false;
                } else {
                    out.extend(c.to_lowercase());
                }
                if matches!(c, '.' | '!' | '?') {
                    up = true;
                }
            }
            out
        }
    }
}

fn clear(s: &mut Session, _: &Value) -> CmdResult {
    match target(s) {
        Some((a, b)) => {
            s.doc.format_range(&a, &b, &|c| *c = c.cleared())?;
            // Clear Formatting also resets the paragraph to Normal.
            s.doc.format_paragraphs(&a, &b, &|p| {
                let num = p.numbering;
                *p = Default::default();
                p.numbering = num.filter(|_| false);
            })?;
        }
        None => {
            s.pending = Some(CharProps::default());
            let f = s.sel.focus.clone();
            s.doc.format_paragraphs(&f, &f, &|p| *p = Default::default())?;
        }
    }
    sel_result(s)
}

/// Reset Character Formatting (Ctrl+Space): the selection's (or the caret's) own
/// character formatting goes; the paragraph keeps its style and paragraph formatting.
fn reset_char(s: &mut Session, _: &Value) -> CmdResult {
    match target(s) {
        Some((a, b)) => s.doc.format_range(&a, &b, &|c| *c = c.cleared())?,
        None => {
            s.pending = Some(CharProps::default());
            let f = s.sel.focus.clone();
            if s.doc.para_at(&f).is_some_and(|p| p.is_empty())
                && let Ok(para) = s.doc.para_mut(f.story, &f.path)
            {
                para.mark = para.mark.cleared();
                para.touch();
            }
        }
    }
    sel_result(s)
}

fn char_style(s: &mut Session, v: &Value) -> CmdResult {
    let st = p::req_str(v, "style")?;
    let id = super::para::style_id(s, st)?;
    apply(s, &|c| c.style = Some(id.clone()))
}

/// What a character props object takes, for a refusal.
pub const CHAR_TAKES: &str = "the character members format.state answers in `props` (bold, italic, fontSize, fontFamily, color, underline, …)";

/// A theme font written without a family is the font the document's theme gives it: a stored
/// theme font stands beside its font and holds only while that is the text's, so written alone
/// it would leave text that has a font of its own as it was ([`overlay_fonts`] sets both).
pub(crate) fn name_theme_fonts(theme: &kition_office_core::stored::Theme, props: &mut CharProps) {
    use kition_doc_doc::props::ThemeFont;
    let CharProps { font_theme: Some(fonts), font, font_ea, font_cs, .. } = props else { return };
    let set = |word: ThemeFont| if word == ThemeFont::Major { &theme.fonts.major } else { &theme.fonts.minor };
    let named = |family: &String| (!family.is_empty()).then(|| family.clone());
    if let (Some(word), None) = (fonts.latin, &font) {
        *font = named(&set(word).latin);
        fonts.font.clone_from(font);
    }
    if let (Some(word), None) = (fonts.east_asian, &font_ea) {
        *font_ea = named(&set(word).east_asian);
        fonts.font_ea.clone_from(font_ea);
    }
    if let (Some(word), None) = (fonts.complex_script, &font_cs) {
        *font_cs = named(&set(word).complex_script);
        fonts.font_cs.clone_from(font_cs);
    }
}

/// `patch` over `c`, its theme fonts with the fonts they are ([`name_theme_fonts`]): a script whose
/// theme font the theme does not name (often the East Asian one) is left without a family, as a
/// file leaves it, and a script `patch` gives no theme font keeps its own.
pub(crate) fn overlay_fonts(c: &mut CharProps, patch: &CharProps) {
    let old = c.font_theme.take().unwrap_or_default();
    c.overlay(patch);
    let Some(mut fonts) = patch.font_theme.clone() else {
        c.font_theme = (!old.is_empty()).then_some(old);
        return;
    };
    if fonts.latin.is_some() {
        c.font.clone_from(&fonts.font);
    } else {
        (fonts.latin, fonts.font) = (old.latin, old.font);
    }
    if fonts.east_asian.is_some() {
        c.font_ea.clone_from(&fonts.font_ea);
    } else {
        (fonts.east_asian, fonts.font_ea) = (old.east_asian, old.font_ea);
    }
    if fonts.complex_script.is_some() {
        c.font_cs.clone_from(&fonts.font_cs);
    } else {
        (fonts.complex_script, fonts.font_cs) = (old.complex_script, old.font_cs);
    }
    c.font_theme = Some(fonts);
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(props) = v.get("props") {
        p::char_names(props, "props")?;
    }
    let mut props: CharProps = p::props(v, "props", CHAR_TAKES)?.ok_or_else(|| CmdError::Params(format!("`props` is required, {CHAR_TAKES}")))?;
    name_theme_fonts(&s.doc.theme, &mut props);
    if let Some(name) = props.style.take() {
        let (now, _) = direct(s);
        props.style = Some(super::para::given_style(s, &name, now.get("style").and_then(Value::as_str))?);
    }
    apply(s, &|c| overlay_fonts(c, &props))
}

/// `format.state`, the formatting at the selection, in two parts. `props` is what is set on the
/// text itself: the stored members every selected character sets to one value, under their stored
/// names and in their stored values, so `format.set` takes it back unchanged as its `props`;
/// `mixed` names the members the selected characters set differently. `effective` is what the
/// text looks like once its styles resolve, with what the ribbon shows (the font drawing it, the
/// colour drawn, the paragraph's style and alignment): read only, `null` where the selection
/// mixes values, and the on/off marks true only when every selected character has them.
pub fn state(s: &Session) -> Value {
    let (props, mixed) = direct(s);
    let all = resolved(s);
    let first = all.first().cloned();
    let pal = s.doc.palette();
    let same = |f: &dyn Fn(&ResolvedChar) -> Value| -> Value {
        let Some(r) = &first else { return Value::Null };
        let v0 = f(r);
        if all.iter().all(|r| f(r) == v0) { v0 } else { Value::Null }
    };
    let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.clone()).unwrap_or_else(|| "Normal".into());
    let style_name = s.doc.styles.get(&style).map(|st| st.name.clone()).unwrap_or(style.clone());
    let east_asian = east_asian_at(s);
    let font_ea = same(&|r| json!(r.font_ea));
    // The font the box shows: the East Asian one on Chinese text, and the family
    // drawing it here when it is not that family (no pretending it is there).
    let shown_name = if east_asian { font_ea.clone() } else { same(&|r| json!(r.font)) };
    let shown = shown_name.as_str().and_then(|name| kition_doc_fonts::word::shown_family(name, east_asian));
    let underlined = all.iter().all(|r| r.underline != Underline::None);
    json!({
        "props": props,
        "mixed": mixed,
        "effective": {
            "fontFamily": same(&|r| json!(r.font)),
            "fontFamilyEastAsian": font_ea,
            "eastAsian": east_asian,
            "fontFamilyShown": shown,
            "fontSize": same(&|r| json!(r.size)),
            "bold": all.iter().all(|r| r.bold),
            "italic": all.iter().all(|r| r.italic),
            "underline": underlined,
            "underlineStyle": if underlined { same(&|r| json!(r.underline.name())) } else { Value::Null },
            "strikethrough": same(&|r| json!(if r.double_strike { "double" } else if r.strike { "single" } else { "none" })),
            "border": all.iter().all(|r| r.border.is_some()),
            "subscript": all.iter().all(|r| r.vert_align == VertAlign::Subscript),
            "superscript": all.iter().all(|r| r.vert_align == VertAlign::Superscript),
            // The colour (the shared colour), and as drawn: `RRGGBB` through the theme, or `auto`.
            "color": same(&|r| color_json(&r.color)),
            "colorShown": same(&|r| json!(pal.resolve(&r.color).map_or_else(|| "auto".to_string(), |c| c.hex()))),
            "highlight": same(&|r| json!(r.highlight.map(|c| c.hex()))),
            // The language the text is checked in, and whether it is checked.
            "language": same(&|r| json!(r.lang)),
            "proofing": same(&|r| json!(!r.no_proof)),
            "paragraphStyle": style,
            "paragraphStyleName": style_name,
            // The caret's paragraph's alignment, as the ribbon's alignment buttons show it (G6).
            "align": s.doc.para_at(&s.sel.focus).map(|p| json!(s.doc.styles.resolve_para(&p.props).align)),
        },
    })
}

/// Whether the text at the selection is Chinese, Japanese or Korean: the first selected character
/// that is not a space, or with a caret the character before it (the one after at the start).
fn east_asian_at(s: &Session) -> bool {
    let cjk = |c: char| kition_doc_doc::words::needs_dictionary(c) || matches!(u32::from(c), 0x3000..=0x303F | 0xAC00..=0xD7AF | 0xFF01..=0xFF60);
    if !s.sel.is_collapsed() {
        return s.selected_text().chars().take(10_000).find(|c| !c.is_whitespace()).is_some_and(cjk);
    }
    let f = &s.sel.focus;
    let Some(para) = s.doc.para_at(f) else { return false };
    // Marks between the caret and the text (a bookmark's, a comment's) have no script of their own.
    let mark = |c: &char| *c == kition_doc_doc::para::OBJ;
    let before = para.text.get(..f.off).and_then(|t| t.chars().rev().find(|c| !mark(c)));
    let after = para.text.get(f.off..).and_then(|t| t.chars().find(|c| !mark(c)));
    before.or(after).is_some_and(cjk)
}

/// The common Chinese font names a person picks from (listed first).
const CHINESE_FONTS: &[&str] = &["宋体", "黑体", "楷体", "仿宋", "微软雅黑", "等线", "新宋体"];
/// The common Western font names.
const WESTERN_FONTS: &[&str] = &[
    "Calibri",
    "Arial",
    "Times New Roman",
    "Cambria",
    "Aptos",
    "Aptos Display",
    "Helvetica",
    "Georgia",
    "Garamond",
    "Verdana",
    "Courier New",
    "Consolas",
];

/// `font.list`: the fonts the Font box offers, each once in its first group: `document` (used by
/// the document's text, after its styles resolve), `chinese` and `western` (the common names),
/// `available` (the families this engine has faces for: kition-resources' and its own). Each says
/// whether it is for East Asian text and, when this engine has no face of that name, the family it
/// is drawn in (`shown`).
/// The font families the document's text uses (Latin and East Asian), resolved through the
/// styles, as they are named: what `font.list` puts first and what a host is asked to lend
/// (engine contract E9b). Theme references (`+mj-lt`) and hidden names (`.SF`) are left out.
pub fn used_fonts(s: &Session) -> std::collections::BTreeSet<String> {
    let (latin, east_asian) = used_font_slots(s);
    latin.into_iter().chain(east_asian).collect()
}

/// [`used_fonts`] by slot: the Latin fonts, and the East Asian ones (each slot's names once).
pub fn used_font_slots(s: &Session) -> (std::collections::BTreeSet<String>, std::collections::BTreeSet<String>) {
    let mut used = std::collections::BTreeSet::new();
    let mut used_ea = std::collections::BTreeSet::new();
    let stories = std::iter::once(kition_doc_doc::StoryRef::Body).chain(s.doc.parts.keys().map(|k| kition_doc_doc::StoryRef::Part(*k)));
    let mut runs = 0usize;
    'stories: for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else { continue };
            for props in p.runs.iter().map(|r| &r.props).chain(std::iter::once(&p.mark)) {
                let r = s.doc.styles.resolve_char(p.props.style.as_deref(), props);
                used.insert(r.font);
                used_ea.insert(r.font_ea);
                runs += 1;
                if runs > 50_000 || used.len() + used_ea.len() > 200 {
                    break 'stories;
                }
            }
        }
    }
    let named = |set: std::collections::BTreeSet<String>| -> std::collections::BTreeSet<String> {
        set.into_iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty() && !name.starts_with('.') && !name.starts_with('+'))
            .collect()
    };
    (named(used), named(used_ea))
}

fn font_list(s: &Session) -> Value {
    let used = used_fonts(s);
    let lendable = kition_doc_fonts::FontDb::global().lendable();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut push = |name: &str, group: &str| {
        let name = name.trim();
        if name.is_empty() || name.starts_with('.') || name.starts_with('+') || !seen.insert(name.to_lowercase()) {
            return;
        }
        let east_asian = kition_doc_fonts::word::is_east_asian_family(name);
        let shown = kition_doc_fonts::word::shown_family(name, east_asian);
        // A family the host lends, with its name in another language when the font has one (the first).
        match lendable.iter().find(|(family, _)| family.eq_ignore_ascii_case(name)).and_then(|(_, local)| local.first()) {
            Some(local) => out.push(json!({ "name": name, "group": group, "eastAsian": east_asian, "shown": shown, "localName": local })),
            None => out.push(json!({ "name": name, "group": group, "eastAsian": east_asian, "shown": shown })),
        }
    };
    for name in &used {
        push(name, "document");
    }
    for name in CHINESE_FONTS {
        push(name, "chinese");
    }
    for name in WESTERN_FONTS {
        push(name, "western");
    }
    // The families the host lends (the person's installed fonts) before the kit's own.
    for (name, _) in &lendable {
        push(name, "available");
    }
    for name in kition_doc_fonts::FontDb::global().families().iter().filter(|name| !name.starts_with('.')).take(500) {
        push(name, "available");
    }
    json!({ "fonts": out })
}

#[cfg(test)]
mod tests {
    use super::convert;

    #[test]
    fn case_conversions() {
        assert_eq!(convert("hello world. again", "sentence", true), "Hello world. Again");
        assert_eq!(convert("hello WORLD", "title", true), "Hello World");
        assert_eq!(convert("Hello", "toggle", true), "hELLO");
        assert_eq!(convert("straße", "upper", true), "STRASSE");
    }
}
