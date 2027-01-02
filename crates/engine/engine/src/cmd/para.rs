//! Paragraph formatting, lists and styles (Home › Paragraph, Home › Styles).

use kition_doc_doc::numbering::ListKind;
use kition_doc_doc::props::{
    ALIGN_LAST_WORDS, Align, AlignLast, Border, BorderStyle, Borders, CharProps, JUSTIFY_BY_WORDS, JustifyBy, LineSpacing, NumRef, ParaProps,
    TabAlign, TabLeader, TabStop,
};
use kition_doc_doc::resolve::overlay_with_tabs;
use kition_doc_doc::styles::{Style, StyleKind, StyleSheet};
use kition_doc_doc::{Block, Pos};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// What a paragraph props object takes, for a refusal.
pub const PARA_TAKES: &str = "the paragraph members paragraph.dialog answers in `props` (align, indentLeft, indentRight, indentFirstLine, spaceBefore, spaceAfter, lineSpacing, keepWithNext, …)";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.alignLeft", "Align Left", "Home › Paragraph", |s, _| align(s, (Align::Left, None, None))).key("Mod+L"),
        CommandSpec::new("format.alignCenter", "Center", "Home › Paragraph", |s, _| align(s, (Align::Center, None, None))).key("Mod+E"),
        CommandSpec::new("format.alignRight", "Align Right", "Home › Paragraph", |s, _| align(s, (Align::Right, None, None))).key("Mod+R"),
        CommandSpec::new("format.justify", "Justify", "Home › Paragraph", |s, _| align(s, (Align::Justify, None, None))).key("Mod+J"),
        CommandSpec::new("paragraph.distribute", "Distributed", "Home › Paragraph", |s, _| align(s, DISTRIBUTED)).key("Mod+Shift+J"),
        CommandSpec::new("paragraph.align", "Alignment", "Home › Paragraph", |s, v| {
            let value = p::req_str(v, "value")?;
            let last = match p::str(v, "alignLast") {
                Some(w) => Some(AlignLast::parse(w).ok_or_else(|| CmdError::Params(format!("paragraph.align: {ALIGN_LAST_WORDS}; got `{w}`")))?),
                None => None,
            };
            let by = match p::str(v, "justifyBy") {
                Some(w) => Some(JustifyBy::parse(w).ok_or_else(|| CmdError::Params(format!("paragraph.align: {JUSTIFY_BY_WORDS}; got `{w}`")))?),
                None => None,
            };
            if (last.is_some() || by.is_some()) && value != "justify" {
                return Err(CmdError::Params(format!(
                    "paragraph.align: `alignLast` and `justifyBy` go only with `\"value\": \"justify\"`; got `\"value\": \"{value}\"`"
                )));
            }
            let a = match value {
                "left" => Align::Left,
                "center" => Align::Center,
                "right" => Align::Right,
                "justify" => Align::Justify,
                // Logical edges, whatever the paragraph's direction.
                "start" => return fmt(s, &|p| p.set_align(Align::Left)),
                "end" => return fmt(s, &|p| p.set_align(Align::Right)),
                x => {
                    return Err(CmdError::Params(format!(
                        "paragraph.align: `value` is one of left, center, right, justify, start, end (every line spread by character, the last one too: \
                         {{\"value\": \"justify\", \"alignLast\": \"justify\", \"justifyBy\": \"character\"}}); got `{x}`"
                    )));
                }
            };
            // An explicit value sets it (no toggling back to the start edge like the buttons).
            set_align(s, (a, last, by))
        })
        .params(
            r#"{"value": "left|center|right|justify (as seen on the page) | start|end (reading direction)", "alignLast"?: "left|center|right|justify (a justified paragraph's last line)", "justifyBy"?: "space|character|kashida"}"#,
        ),
        CommandSpec::new("paragraph.rtl", "Right-to-Left Text Direction", "Home › Paragraph", |s, v| direction(s, v, true))
            .params(r#"{"value"?: bool (false = left to right)}"#),
        CommandSpec::new("paragraph.ltr", "Left-to-Right Text Direction", "Home › Paragraph", |s, v| direction(s, v, false))
            .params(r#"{"value"?: bool (false = right to left)}"#),
        CommandSpec::new("paragraph.indent", "Increase Indent", "Home › Paragraph", indent).key("Mod+M"),
        CommandSpec::new("paragraph.outdent", "Decrease Indent", "Home › Paragraph", outdent).key("Mod+Shift+M"),
        CommandSpec::new("paragraph.hangingIndent", "Hanging Indent", "Home › Paragraph › Paragraph", |s, _| {
            fmt(s, &|p| {
                let l = p.indent_left.unwrap_or(0.0) + 36.0;
                p.indent_left = Some(l);
                p.indent_first = Some(-36.0);
            })
        })
        .key("Mod+T"),
        CommandSpec::new("paragraph.removeHanging", "Reduce Hanging Indent", "Home › Paragraph › Paragraph", |s, _| {
            fmt(s, &|p| {
                p.indent_left = Some((p.indent_left.unwrap_or(0.0) - 36.0).max(0.0));
                p.indent_first = Some(0.0);
            })
        })
        .key("Mod+Shift+T"),
        CommandSpec::new("paragraph.indents", "Indents", "Layout › Paragraph", |s, v| {
            let (l, r, f) = (p::f32(v, "left"), p::f32(v, "right"), p::f32(v, "firstLine"));
            fmt(s, &|p| {
                if let Some(x) = l {
                    p.indent_left = Some(x.clamp(-1584.0, 1584.0));
                }
                if let Some(x) = r {
                    p.indent_right = Some(x.clamp(-1584.0, 1584.0));
                }
                if let Some(x) = f {
                    p.indent_first = Some(x.clamp(-1584.0, 1584.0));
                }
            })
        })
        .params(r#"{"left"?: pt, "right"?: pt, "firstLine"?: pt (negative = hanging)}"#),
        CommandSpec::new("paragraph.lineSpacing", "Line and Paragraph Spacing", "Home › Paragraph", line_spacing)
            .params(r#"{"value": number (lines; 1 is single) | {"points": pt} (exactly) | {"atLeast": pt}}"#),
        CommandSpec::new("paragraph.single", "Single Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(1.0))).key("Mod+1"),
        CommandSpec::new("paragraph.double", "Double Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(2.0))).key("Mod+2"),
        CommandSpec::new("paragraph.oneAndHalf", "1.5 Line Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(1.5))).key("Mod+5"),
        CommandSpec::new("paragraph.spacing", "Paragraph Spacing", "Layout › Paragraph", |s, v| {
            let (b, a) = (p::f32(v, "before"), p::f32(v, "after"));
            point_spacing(s, b, a)
        })
        .params(r#"{"before"?: pt, "after"?: pt}"#),
        CommandSpec::new("paragraph.addSpaceBefore", "Add Space Before Paragraph", "Home › Paragraph › Line Spacing", |s, _| {
            let paragraph = cur(s);
            let has = paragraph.space_before > 0.0 || paragraph.space_before_lines.is_some_and(|lines| lines > 0) || paragraph.space_before_auto;
            point_spacing(s, Some(if has { 0.0 } else { 12.0 }), None)
        })
        .key("Mod+0"),
        CommandSpec::new("paragraph.removeSpaceAfter", "Remove Space After Paragraph", "Home › Paragraph › Line Spacing", |s, _| {
            let paragraph = cur(s);
            let has = paragraph.space_after > 0.0 || paragraph.space_after_lines.is_some_and(|lines| lines > 0) || paragraph.space_after_auto;
            point_spacing(s, None, Some(if has { 0.0 } else { 8.0 }))
        }),
        CommandSpec::new("paragraph.style", "Apply Style", "Home › Styles", apply_style).params(r#"{"style": string (name or id)}"#),
        CommandSpec::new("paragraph.normal", "Normal Style", "Home › Styles", |s, _| apply_style(s, &json!({"style": "Normal"}))).key("Mod+Shift+N"),
        CommandSpec::new("paragraph.heading1", "Heading 1", "Home › Styles", |s, _| apply_style(s, &json!({"style": "Heading1"}))).key("Mod+Alt+1"),
        CommandSpec::new("paragraph.heading2", "Heading 2", "Home › Styles", |s, _| apply_style(s, &json!({"style": "Heading2"}))).key("Mod+Alt+2"),
        CommandSpec::new("paragraph.heading3", "Heading 3", "Home › Styles", |s, _| apply_style(s, &json!({"style": "Heading3"}))).key("Mod+Alt+3"),
        CommandSpec::new("paragraph.bullets", "Bullets", "Home › Paragraph", |s, v| list(s, v, ListKind::Bullet)).params(r#"{"kind"?: "bullet" | single char, "off"?: bool}"#).key("Mod+Shift+L"),
        CommandSpec::new("paragraph.numbering", "Numbering", "Home › Paragraph", |s, v| list(s, v, ListKind::Numbered))
            .params(r#"{"kind"?: "numbered|numberedParen|upperLetter|lowerLetter|lowerRoman|outline", "off"?: bool}"#),
        CommandSpec::new("paragraph.multilevel", "Multilevel List", "Home › Paragraph", |s, v| list(s, v, ListKind::Legal)).params(r#"{"kind"?: "legal|outline", "off"?: bool}"#),
        CommandSpec::new("paragraph.listLevel", "Change List Level", "Home › Paragraph › Bullets", |s, v| {
            let lvl = p::u64(v, "level").unwrap_or(0).min(8) as u8;
            fmt(s, &|p| {
                if let Some(n) = p.numbering.as_mut() {
                    n.level = lvl;
                }
            })
        })
        .params(r#"{"level": 0-8}"#),
        CommandSpec::new("paragraph.restartNumbering", "Restart at 1", "Home › Paragraph › Numbering", restart_numbering),
        CommandSpec::new("paragraph.shading", "Shading", "Home › Paragraph", |s, v| {
            let c = p::fill(v, "color")?;
            fmt(s, &|p| {
                p.shading.clone_from(&c);
                p.shading_kept = None;
            })
        })
        .params(r##"{"color": {"rgb": "#RRGGBB"} | {"theme": "accent1"} | null}"##),
        CommandSpec::new("paragraph.borders", "Borders", "Home › Paragraph", borders).params(
            r##"{"kind": "bottom|top|left|right|none|all|outside|inside|horizontalLine", "width"?: pt, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}, "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wavy|wavyDouble|thinThick|thickThin|thinThickThin|thinThickMediumGap|thickThinMediumGap|thinThickThinMediumGap|thinThickLargeGap|thickThinLargeGap|thinThickThinLargeGap|emboss|engrave", "sides"?: Sides} where Sides = {"top"|"left"|"bottom"|"right"|"between": {"style"?, "width"?: pt, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}} | null}: exactly these sides (others off), instead of `kind`"##,
        ),
        CommandSpec::new("paragraph.sort", "Sort", "Home › Paragraph", sort).params(r#"{"descending"?: bool}"#),
        CommandSpec::new("paragraph.keepNext", "Keep with Next", "Home › Paragraph › Line and Page Breaks", |s, v| tog(s, v, |p| p.keep_next, |p, b| p.keep_next = Some(b))),
        CommandSpec::new("paragraph.keepLines", "Keep Lines Together", "Home › Paragraph › Line and Page Breaks", |s, v| tog(s, v, |p| p.keep_lines, |p, b| p.keep_lines = Some(b))),
        CommandSpec::new("paragraph.pageBreakBefore", "Page Break Before", "Home › Paragraph › Line and Page Breaks", |s, v| {
            tog(s, v, |p| p.page_break_before, |p, b| p.page_break_before = Some(b))
        }),
        CommandSpec::new("paragraph.widowControl", "Widow/Orphan Control", "Home › Paragraph › Line and Page Breaks", |s, v| {
            tog(s, v, |p| p.widow_control, |p, b| p.widow_control = Some(b))
        }),
        CommandSpec::new("paragraph.asianTypography", "Asian Typography", "Home › Paragraph › Asian Typography", asian_typography).params(
            r#"{"eastAsianLineBreak"?: bool (East Asian line-breaking rules), "latinLineBreak"?: bool (true: Latin words may break at any character), "hangingPunctuation"?: bool, "compressLineStartPunctuation"?: bool, "spaceEastAsianLatin"?: bool (space between Asian and Latin text), "spaceEastAsianDigits"?: bool (space between Asian text and numbers)}, the paragraph's stored names — flags left out stay as they are; returns the flags at the caret"#,
        ),
        CommandSpec::new("paragraph.tabs", "Tabs", "Home › Paragraph › Paragraph", tabs).params(
            r#"{"tabs"?: [TabStop] (replace the direct stops), "set"?: [TabStop], "clear"?: [pt], "clearAll"?: bool, "default"?: pt} where TabStop = {"position": pt, "align"?: "left|center|right|decimal|bar", "leader"?: "none|dot|hyphen|underscore|middleDot"}"#,
        ),
        CommandSpec::new("paragraph.outlineLevel", "Outline Level", "Home › Paragraph › Paragraph", |s, v| {
            if v.get("level").is_some() {
                return Err(CmdError::Params("paragraph.outlineLevel: `level` is `outlineLevel`, as the paragraph stores it: 1 to 9, 0 for body text".into()));
            }
            // As stored: 1 to 9, 0 for body text; the model counts levels from 0 and body text as 9.
            let l = p::u64(v, "outlineLevel").map(|x| if x == 0 || x > 9 { 9 } else { x as u8 - 1 });
            fmt(s, &|p| p.outline_level = l)
        })
        .params(r#"{"outlineLevel": n (1 to 9; 0: body text)}"#),
        CommandSpec::new("paragraph.set", "Set Paragraph Formatting", "Home › Paragraph › Paragraph", |s, v| {
            if let Some(props) = v.get("props") {
                p::para_names(props, "props")?;
            }
            let mut props: ParaProps = p::props(v, "props", PARA_TAKES)?.ok_or_else(|| CmdError::Params(format!("`props` is required, {PARA_TAKES}")))?;
            if let Some(name) = props.style.take() {
                let current = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.as_deref());
                props.style = Some(given_style(s, &name, current)?);
            }
            let styles = s.doc.styles.clone();
            fmt(s, &|p| overlay_own(p, &props, &styles))
        })
        .params(r#"{"props": ParaProps}"#),
        CommandSpec::new("paragraph.dialog", "Paragraph Settings", "Home › Paragraph", dialog)
            .key("Mod+Alt+P")
            .params(r#"{"path"?: [n] (default: the caret's paragraph), "story"?: Story} → {"props": the paragraph's own settings as paragraph.set takes them, "effective": its formatting over its style (read only), "anchor", "focus"}"#)
            .pure(),
        CommandSpec::new("style.add", "Create a Style", "Home › Styles", create_style).params(r#"{"name": string, "basedOn"?: string, "fromSelection"?: bool}"#),
        CommandSpec::new("style.set", "Modify Style", "Home › Styles", modify_style).params(r#"{"style": string, "marks"?: CharProps, "paragraph"?: ParaProps, "name"?: string, "next"?: string}"#),
        CommandSpec::new("style.updateToMatch", "Update Style to Match Selection", "Home › Styles", update_to_match).params(r#"{"style"?: string}"#),
        CommandSpec::new("style.delete", "Delete Style", "Home › Styles", delete_style).params(r#"{"style": string (name or id; custom styles only)}"#),
        CommandSpec::new("style.manage", "Manage Styles", "Home › Styles", |s, v| {
            let sort = p::str(v, "sort").unwrap_or("recommended");
            if !matches!(sort, "recommended" | "alphabetical") {
                return Err(CmdError::Params(format!("unknown sort `{sort}` (recommended|alphabetical)")));
            }
            let list = manage_list(s, sort == "alphabetical");
            s.ui_requests.push(json!({"open": "manageStyles"}));
            Ok(list)
        })
        .params(r#"{"sort"?: "recommended|alphabetical"} → [{id, name, kind: "paragraph|character|linked|table", builtIn, inGallery, hidden, basedOn, priority, format}]"#)
        .pure(),
        CommandSpec::new("style.setVisibility", "Show or Hide Style", "Home › Styles", set_visibility)
            .params(r#"{"style": string, "gallery"?: bool (Styles gallery, w:qFormat), "hidden"?: bool (hidden from style lists, w:semiHidden)}"#),
        CommandSpec::new("style.list", "Styles", "Home › Styles", |s, _| {
            Ok(Value::Array(
                s.doc.styles.styles.iter().map(|st| json!({"id": st.id, "name": st.name, "kind": st.kind, "gallery": st.quick, "basedOn": st.based_on})).collect(),
            ))
        })
        .pure(),
        CommandSpec::new("style.pane", "Styles Pane", "Home › Styles", |s, _| {
            s.view.styles_pane = !s.view.styles_pane;
            sel_result(s)
        })
        .key("Mod+Alt+Shift+S")
        .pure(),
        CommandSpec::new("style.apply", "Apply Styles", "Home › Styles", apply_styles)
            .params(r#"{"style"?: string (name or id)}"#)
            .key("Mod+Shift+S")
            .pure(),
        CommandSpec::new("style.addToGallery", "Add to Style Gallery", "Home › Styles", |s, v| {
            let id = style_id(s, p::req_str(v, "style")?)?;
            let on = p::bool(v, "value").unwrap_or(true);
            if let Some(st) = s.doc.styles.get_mut(&id) {
                st.quick = on;
            }
            sel_result(s)
        }),
    ]
}

/// Resolved paragraph props at the caret.
fn cur(s: &Session) -> kition_doc_doc::resolve::ResolvedPara {
    let props = s.doc.para_at(&s.sel.focus).map(|p| p.props.clone()).unwrap_or_default();
    s.doc.styles.resolve_para(&props)
}

pub fn fmt(s: &mut Session, f: &dyn Fn(&mut ParaProps)) -> CmdResult {
    let (a, b) = s.sel.ordered();
    s.doc.format_paragraphs(&a, &b, f)?;
    sel_result(s)
}

fn point_spacing(s: &mut Session, before: Option<f32>, after: Option<f32>) -> CmdResult {
    let in_range = |v: Option<f32>| v.map(|v| v.clamp(0.0, 1584.0));
    let patch = ParaProps { space_before: in_range(before), space_after: in_range(after), ..Default::default() };
    let styles = s.doc.styles.clone();
    fmt(s, &|p| overlay_own(p, &patch, &styles))
}

/// Overlays `patch` on a paragraph's own properties.
fn overlay_own(p: &mut ParaProps, patch: &ParaProps, styles: &StyleSheet) {
    if patch.drop_cap.is_some_and(|lines| p.drop_cap != Some(lines)) {
        p.plain_drop_cap();
    }
    p.overlay(patch);
    let base = p.style.clone();
    space_as_given(p, patch, base, styles);
}

/// Overlays `patch` on the paragraph properties of a style based on `base`.
pub(crate) fn overlay_style(p: &mut ParaProps, patch: &ParaProps, base: Option<String>, styles: &StyleSheet) {
    p.overlay(patch);
    space_as_given(p, patch, base, styles);
}

/// A space before or after that `patch` gives in points or in lines is the one that counts: the
/// automatic one goes, and with points the one in lines, which the page would show instead. Where
/// the style `base` has them they are put out of force.
fn space_as_given(p: &mut ParaProps, patch: &ParaProps, base: Option<String>, styles: &StyleSheet) {
    let inherited = styles.resolve_para(&ParaProps { style: base, ..Default::default() });
    let settle = |points: bool, given: (Option<u32>, Option<bool>), own: (&mut Option<u32>, &mut Option<bool>), inherited: (Option<u32>, bool)| {
        if points && given.0.is_none() {
            *own.0 = inherited.0.filter(|lines| *lines > 0).map(|_| 0);
        }
        if (points || given.0.is_some()) && given.1.is_none() {
            *own.1 = inherited.1.then_some(false);
        }
    };
    settle(
        patch.space_before.is_some(),
        (patch.space_before_lines, patch.space_before_auto),
        (&mut p.space_before_lines, &mut p.space_before_auto),
        (inherited.space_before_lines, inherited.space_before_auto),
    );
    settle(
        patch.space_after.is_some(),
        (patch.space_after_lines, patch.space_after_auto),
        (&mut p.space_after_lines, &mut p.space_after_auto),
        (inherited.space_after_lines, inherited.space_after_auto),
    );
}

/// `a` is the alignment as seen on the page (the buttons): in a right-to-left paragraph
/// Align Left is its end edge.
fn align(s: &mut Session, a: Alignment) -> CmdResult {
    let r = cur(s);
    // Clicking the active alignment again returns to the start edge.
    let logical = (a.0.visual(r.bidi), a.1, a.2);
    let now = (r.align, r.align_last, Some(r.justify_by).filter(|by| *by != JustifyBy::Space));
    let target = if now == logical && logical != (Align::Left, None, None) { (Align::Left, None, None) } else { a };
    let focus_rtl = r.bidi;
    fmt(s, &|p| {
        let rtl = p.bidi.unwrap_or(focus_rtl);
        put_align(p, target, rtl)
    })
}

/// An alignment as a paragraph stores it: `align`, `alignLast` and `justifyBy`.
type Alignment = (Align, Option<AlignLast>, Option<JustifyBy>);

/// Distributed: every line spread by character, the last one too.
const DISTRIBUTED: Alignment = (Align::Justify, Some(AlignLast::Justify), Some(JustifyBy::Character));

/// Writes the alignment `a`, as seen on the page, in a paragraph of the direction `rtl`.
fn put_align(p: &mut ParaProps, a: Alignment, rtl: bool) {
    p.set_align(a.0.visual(rtl));
    p.align_last = a.1;
    p.justify_by = a.2;
}

/// Set the alignment as seen on the page in every selected paragraph, in its own direction.
fn set_align(s: &mut Session, a: Alignment) -> CmdResult {
    let focus_rtl = cur(s).bidi;
    fmt(s, &|p| {
        let rtl = p.bidi.unwrap_or(focus_rtl);
        put_align(p, a, rtl)
    })
}

/// Paragraph reading order (the Right-to-Left / Left-to-Right Text Direction buttons). Only
/// the direction changes: alignment and indents are logical, so a start-aligned paragraph moves
/// to the other side. `rtl` is what the command turns on; `value: false` turns it off.
fn direction(s: &mut Session, v: &Value, rtl: bool) -> CmdResult {
    let on = p::bool(v, "value").unwrap_or(true);
    let want = if on { rtl } else { !rtl };
    fmt(s, &|p| p.bidi = Some(want))
}

fn tog(s: &mut Session, v: &Value, get: fn(&ParaProps) -> Option<bool>, set: fn(&mut ParaProps, bool)) -> CmdResult {
    let on = p::bool(v, "value").unwrap_or_else(|| {
        let r = cur(s);
        let props = s.doc.para_at(&s.sel.focus).map(|p| p.props.clone()).unwrap_or_default();
        let _ = r;
        !get(&props).unwrap_or(false)
    });
    fmt(s, &|p| set(p, on))
}

/// Asian Typography (the Paragraph dialog's tab): sets the given flags on every selected
/// paragraph and returns the resolved flags at the caret.
fn asian_typography(s: &mut Session, v: &Value) -> CmdResult {
    const OLD: [(&str, &str); 6] = [
        ("kinsoku", "eastAsianLineBreak"),
        ("wordWrap", "latinLineBreak (the opposite)"),
        ("overflowPunct", "hangingPunctuation"),
        ("topLinePunct", "compressLineStartPunctuation"),
        ("autoSpaceDE", "spaceEastAsianLatin"),
        ("autoSpaceDN", "spaceEastAsianDigits"),
    ];
    if let Some((old, new)) = OLD.iter().find(|(old, _)| v.get(*old).is_some()) {
        return Err(CmdError::Params(format!("paragraph.asianTypography: `{old}` is `{new}`, the paragraph's stored name")));
    }
    let flag = |k: &str| p::bool(v, k);
    let (kinsoku, word_wrap, overflow, top_line, de, dn) = (
        flag("eastAsianLineBreak"),
        flag("latinLineBreak").map(|breaks| !breaks),
        flag("hangingPunctuation"),
        flag("compressLineStartPunctuation"),
        flag("spaceEastAsianLatin"),
        flag("spaceEastAsianDigits"),
    );
    let mut out = if [kinsoku, word_wrap, overflow, top_line, de, dn].iter().any(Option::is_some) {
        fmt(s, &|p| {
            let set = |field: &mut Option<bool>, val: Option<bool>| {
                if val.is_some() {
                    *field = val;
                }
            };
            set(&mut p.kinsoku, kinsoku);
            set(&mut p.word_wrap, word_wrap);
            set(&mut p.overflow_punct, overflow);
            set(&mut p.top_line_punct, top_line);
            set(&mut p.auto_space_de, de);
            set(&mut p.auto_space_dn, dn);
        })?
    } else {
        sel_result(s)?
    };
    let r = cur(s);
    if let Some(o) = out.as_object_mut() {
        o.insert(
            "asianTypography".into(),
            json!({
                "eastAsianLineBreak": r.kinsoku, "latinLineBreak": !r.word_wrap, "hangingPunctuation": r.overflow_punct,
                "compressLineStartPunctuation": r.top_line_punct, "spaceEastAsianLatin": r.auto_space_de, "spaceEastAsianDigits": r.auto_space_dn,
            }),
        );
    }
    Ok(out)
}

pub fn indent(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let paths = s.doc.paths_between(&a, &b);
    let tab = s.doc.settings.default_tab.max(1.0);
    for path in paths {
        let (num, left) = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            (p.props.numbering.filter(|n| n.num != 0), s.doc.styles.resolve_para(&p.props).indent_left)
        };
        let para = s.doc.para_mut(a.story, &path)?;
        match num {
            Some(n) => para.props.numbering = Some(NumRef { num: n.num, level: (n.level + 1).min(8) }),
            None => para.props.indent_left = Some(((left / tab).floor() + 1.0) * tab),
        }
        para.touch();
    }
    sel_result(s)
}

pub fn outdent(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let paths = s.doc.paths_between(&a, &b);
    let tab = s.doc.settings.default_tab.max(1.0);
    for path in paths {
        let (num, left) = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            (p.props.numbering.filter(|n| n.num != 0), s.doc.styles.resolve_para(&p.props).indent_left)
        };
        let para = s.doc.para_mut(a.story, &path)?;
        match num {
            Some(n) => para.props.numbering = Some(NumRef { num: n.num, level: n.level.saturating_sub(1) }),
            None => para.props.indent_left = Some((((left / tab).ceil() - 1.0) * tab).max(0.0)),
        }
        para.touch();
    }
    sel_result(s)
}

fn ls(s: &mut Session, l: LineSpacing) -> CmdResult {
    fmt(s, &|p| p.line_spacing = Some(l))
}

fn line_spacing(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(old) = ["atLeast", "exactly"].into_iter().find(|k| v.get(*k).is_some()) {
        return Err(CmdError::Params(format!(
            "paragraph.lineSpacing: `{old}` is written inside `value` ({{\"value\": {{\"{}\": n}}}}); {}",
            if old == "exactly" { "points" } else { "atLeast" },
            LineSpacing::FORMS
        )));
    }
    let given = v.get("value").ok_or_else(|| CmdError::Params(format!("paragraph.lineSpacing: `value` is required; {}", LineSpacing::FORMS)))?;
    let l = match LineSpacing::from_value(given).map_err(|e| CmdError::Params(format!("paragraph.lineSpacing: `value`: {e}")))? {
        LineSpacing::AtLeast(x) => LineSpacing::AtLeast(x.clamp(0.0, 1584.0)),
        LineSpacing::Exactly(x) => LineSpacing::Exactly(x.clamp(0.7, 1584.0)),
        LineSpacing::Multiple(x) => LineSpacing::Multiple(x.clamp(0.06, 132.0)),
    };
    ls(s, l)
}

/// The refusal of a style the document has not: what it has is read with `style.manage`.
pub(crate) fn no_style(name: &str) -> CmdError {
    CmdError::Params(format!("no style `{name}`; style.manage lists the document's styles by id and name"))
}

/// The id of the document's style `name`, by id or by name.
pub(crate) fn style_id(s: &Session, name: &str) -> Result<String, CmdError> {
    s.doc.styles.find(name).map(|x| x.id.clone()).ok_or_else(|| no_style(name))
}

/// The style a call gives beside other properties, as its id. `current` is the one there already
/// and stays as it is: a file may name a style it does not define, and what is read is written back.
pub(crate) fn given_style(s: &Session, name: &str, current: Option<&str>) -> Result<String, CmdError> {
    if current == Some(name) { Ok(name.to_owned()) } else { style_id(s, name) }
}

/// Apply Styles. Pure itself: with a `style` it runs `paragraph.style` as its own command (so undo,
/// protection, macro recording and Repeat see a real edit); without one it only shows the
/// styles pane, which is view state and never an edit.
fn apply_styles(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("style") {
        None => {
            s.view.styles_pane = true;
            Ok(json!({"pane": true}))
        }
        Some(Value::String(name)) if !name.trim().is_empty() => s.run("paragraph.style", &json!({"style": name})),
        Some(Value::String(_)) => Err(CmdError::Params("`style` is a style's name or id, such as \"Heading 1\"; got an empty one".into())),
        Some(_) => Err(CmdError::Params("`style` must be a string (name or id)".into())),
    }
}

fn apply_style(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "style")?;
    let id = style_id(s, name)?;
    let kind = s.doc.styles.get(&id).map(|x| x.kind).unwrap_or_default();
    if kind == StyleKind::Character {
        return super::format::apply(s, &|c| c.style = Some(id.clone()));
    }
    let (a, b) = s.sel.ordered();
    s.doc.format_paragraphs(&a, &b, &|p| {
        p.style = Some(id.clone());
        // Applying a heading or Normal removes direct list numbering (except list styles).
        if (id.starts_with("Heading") || id == "Title" || id == "Normal") && p.numbering.is_some_and(|n| n.num != 0) {
            p.numbering = None;
        }
    })?;
    // A paragraph style resets direct character formatting that matches nothing (a word processor may keep
    // direct formatting unless it covers most of the paragraph; we clear font/size/colour).
    if a.path == b.path || a == b {
        let paths = s.doc.paths_between(&a, &b);
        for path in paths {
            let para = s.doc.para_mut(a.story, &path)?;
            let len = para.len();
            para.format(0, len, &|c| {
                c.font = None;
                c.font_cs = None;
                c.size = None;
                c.size_cs = None;
                c.color = None;
                c.drop_text_fill();
            })?;
            para.mark.font = None;
            para.mark.font_cs = None;
            para.mark.size = None;
            para.mark.size_cs = None;
            para.mark.color = None;
            para.mark.drop_text_fill();
        }
    }
    s.pending = None;
    sel_result(s)
}

/// The `kind` a call of Bullets, Numbering or Multilevel List names, `None` when it names none (the
/// command makes its own, `default`). One the command does not make is refused.
fn named_kind(v: &Value, default: ListKind) -> Result<Option<ListKind>, CmdError> {
    let Some(given) = v.get("kind").filter(|kind| !kind.is_null()) else { return Ok(None) };
    let (command, kinds): (&str, &[&str]) = match default {
        ListKind::Bullet => ("paragraph.bullets", &["bullet"]),
        ListKind::Legal => ("paragraph.multilevel", &["legal", "outline"]),
        _ => ("paragraph.numbering", &["numbered", "numberedParen", "upperLetter", "lowerLetter", "lowerRoman", "outline"]),
    };
    let bullets = default.is_bullet();
    let kind = given.as_str().filter(|kind| kinds.contains(kind) || (bullets && kind.chars().count() == 1)).and_then(ListKind::parse);
    kind.map(Some).ok_or_else(|| {
        let or = if bullets { ", or a single bullet character such as \"\u{25aa}\"" } else { "" };
        CmdError::Params(format!("{command}: `kind` is one of {}{or}; got {given}", kinds.join(", ")))
    })
}

/// Whether `n` is the list a call asks for. A call that names no kind asks for bullets or for
/// numbers, whichever they are; one that does asks for the first level's bullet, or number format
/// and text. A legal list (1., 1.1., 1.1.1.) starts as a plain numbered one does: its second level
/// tells them apart.
fn asked_for(s: &Session, named: Option<ListKind>, default: ListKind, n: &NumRef) -> bool {
    let kind = named.unwrap_or(default);
    let want = kition_doc_doc::numbering::levels_for(kind);
    let (Some(want), Some(have)) = (want.first(), s.doc.numbering.level(n.num, 0)) else { return false };
    let bullets = want.format == kition_doc_doc::section::NumFormat::Bullet;
    if named.is_none() && default != ListKind::Legal {
        return bullets == (have.format == kition_doc_doc::section::NumFormat::Bullet);
    }
    let legal = s.doc.numbering.level(n.num, 1).is_some_and(|below| below.text.contains("%1"));
    want.format == have.format && want.text == have.text && (bullets || legal == (kind == ListKind::Legal))
}

/// Whether every selected paragraph is in the list the call asks for already.
fn in_list(s: &Session, named: Option<ListKind>, default: ListKind) -> bool {
    let (a, b) = s.sel.ordered();
    let paths = s.doc.paths_between(&a, &b);
    !paths.is_empty()
        && paths.iter().all(|path| {
            s.doc.para(a.story, path).and_then(|para| para.props.numbering).is_some_and(|n| n.num != 0 && asked_for(s, named, default, &n))
        })
}

/// Whether choosing Bullets, Numbering or Multilevel List (`command` with `params`) in the editor
/// takes the list off: its buttons, menus and keys are switches, off when every selected paragraph
/// is in that list. The commands are not: they make the list, and only `off` takes it off.
pub fn list_chosen_again(s: &Session, command: &str, params: &Value) -> bool {
    let default = match command {
        "paragraph.bullets" => ListKind::Bullet,
        "paragraph.numbering" => ListKind::Numbered,
        "paragraph.multilevel" => ListKind::Legal,
        _ => return false,
    };
    params.get("off").is_none() && named_kind(params, default).is_ok_and(|named| in_list(s, named, default))
}

fn list(s: &mut Session, v: &Value, default: ListKind) -> CmdResult {
    let named = named_kind(v, default)?;
    if p::bool(v, "off").unwrap_or(false) {
        return fmt(s, &|p| {
            p.numbering = Some(NumRef { num: 0, level: 0 });
            p.indent_left = None;
            p.indent_first = None;
            if p.style.as_deref() == Some("ListParagraph") {
                p.style = None;
            }
        });
    }
    // In the list already: they stay as they are.
    if in_list(s, named, default) {
        return sel_result(s);
    }
    let kind = named.unwrap_or(default);
    let (a, _) = s.sel.ordered();
    // Continue the list of the previous paragraph if it has the same kind; else a new list.
    let prev_num = s
        .doc
        .prev_para(a.story, &a.path)
        .and_then(|q| s.doc.para(a.story, &q).and_then(|x| x.props.numbering))
        .filter(|n| n.num != 0 && asked_for(s, named, default, n));
    let num = match prev_num {
        Some(n) => n.num,
        None => match kind {
            ListKind::Bullet | ListKind::BulletChar(_) => s.doc.numbering.find_kind(kind).unwrap_or_else(|| s.doc.numbering.add_list(kind)),
            _ => s.doc.numbering.add_list(kind),
        },
    };
    fmt(s, &|p| {
        let level = p.numbering.filter(|n| n.num != 0).map(|n| n.level).unwrap_or(0);
        p.numbering = Some(NumRef { num, level });
        p.indent_left = None;
        p.indent_first = None;
        if p.style.is_none() || p.style.as_deref() == Some("Normal") {
            p.style = Some("ListParagraph".into());
        }
    })
}

fn restart_numbering(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.focus.clone();
    let Some(n) = s.doc.para_at(&f).and_then(|p| p.props.numbering).filter(|n| n.num != 0) else {
        return Err(CmdError::Failed("not in a numbered list".into()));
    };
    let new = s.doc.numbering.restart(n.num).ok_or_else(|| CmdError::Failed("bad list".into()))?;
    // This paragraph and the following ones of the same list use the new instance.
    let paths: Vec<_> = s.doc.para_paths(f.story).into_iter().filter(|p| *p >= f.path).collect();
    for path in paths {
        let para = s.doc.para_mut(f.story, &path)?;
        match para.props.numbering {
            Some(x) if x.num == n.num => {
                para.props.numbering = Some(NumRef { num: new, level: x.level });
                para.touch();
            }
            _ => {
                if para.props.numbering.is_none() && !para.is_empty() {
                    break;
                }
            }
        }
    }
    sel_result(s)
}

/// Most tab stops a paragraph keeps.
const MAX_TABS: usize = 64;

/// Tab stops: replace the direct list, set and clear stops, and change the default interval, in
/// one step. Clearing a stop the paragraph style defines records a clear stop over it.
fn tabs(s: &mut Session, v: &Value) -> CmdResult {
    let stops = |k: &str| -> Result<Option<Vec<TabStop>>, CmdError> {
        let Some(x) = v.get(k).filter(|x| !x.is_null()) else { return Ok(None) };
        let list: Vec<TabStop> = serde_json::from_value(x.clone()).map_err(|e| CmdError::Params(format!("`{k}`: {e}")))?;
        if list.len() > MAX_TABS {
            return Err(CmdError::Params(format!("at most {MAX_TABS} tab stops")));
        }
        if list.iter().any(|t| !t.pos.is_finite() || t.pos.abs() > 1584.0) {
            return Err(CmdError::Params("tab positions are points within ±1584".into()));
        }
        Ok(Some(list))
    };
    let replace = stops("tabs")?;
    let set = stops("set")?.unwrap_or_default();
    let clear: Vec<f32> = match v.get("clear").filter(|x| !x.is_null()) {
        None => Vec::new(),
        Some(x) => {
            let list: Vec<f32> = serde_json::from_value(x.clone()).map_err(|e| CmdError::Params(format!("`clear`: {e}")))?;
            if list.len() > MAX_TABS || list.iter().any(|p| !p.is_finite()) {
                return Err(CmdError::Params(format!("`clear` is at most {MAX_TABS} positions in points")));
            }
            list
        }
    };
    let clear_all = p::bool(v, "clearAll").unwrap_or(false);
    if let Some(d) = p::f32(v, "default") {
        s.doc.settings.default_tab = d.clamp(1.0, 1584.0);
    }
    if replace.is_none() && set.is_empty() && clear.is_empty() && !clear_all {
        return sel_result(s);
    }
    let styles = s.doc.styles.clone();
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    fmt(s, &|p| {
        // The stops the paragraph inherits from its style.
        let inherited = styles.resolve_para(&ParaProps { tabs: None, ..p.clone() }).tabs;
        let mut list = replace.clone().unwrap_or_else(|| p.tabs.clone().unwrap_or_default());
        let clear_at = |list: &mut Vec<TabStop>, pos: f32| {
            list.retain(|t| !near(t.pos, pos));
            if inherited.iter().any(|t| near(t.pos, pos)) {
                list.push(TabStop { pos, align: TabAlign::Clear, leader: TabLeader::None });
            }
        };
        if clear_all {
            list.clear();
            for t in &inherited {
                clear_at(&mut list, t.pos);
            }
        }
        for pos in &clear {
            clear_at(&mut list, *pos);
        }
        for t in &set {
            list.retain(|x| !near(x.pos, t.pos));
            list.push(*t);
        }
        list.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        list.truncate(MAX_TABS);
        p.tabs = Some(list);
    })
}

/// A border's `style` parameter: a border style's name as stored (`single`, `dotDash`, `wavy`…),
/// single when left out; any other word is refused, listing the names.
pub fn border_style(v: &Value) -> Result<BorderStyle, CmdError> {
    match v.get("style") {
        None | Some(Value::Null) => Ok(BorderStyle::Single),
        Some(x) => x.as_str().and_then(BorderStyle::parse).filter(|b| *b != BorderStyle::None).ok_or_else(|| {
            let names: Vec<&str> = BorderStyle::ALL.iter().filter(|b| **b != BorderStyle::None).map(|b| b.name()).collect();
            CmdError::Params(format!("a border's `style` is one of {}; got {x}", names.join(", ")))
        }),
    }
}

/// A `sides` object: exactly the sides it names, each `{"style", "width", "color"}`.
pub fn border_sides(v: &Value, space_tb: f32, space_lr: f32) -> Result<Borders, CmdError> {
    let obj = v.as_object().ok_or_else(|| {
        CmdError::Params(format!(
            "`sides` is an object of the sides to set, such as {{\"top\": {{\"style\": \"single\", \"width\": 0.5}}, \"bottom\": null}}; got {v}"
        ))
    })?;
    let side = |k: &str, space: f32| -> Result<Option<Border>, CmdError> {
        let Some(x) = obj.get(k).filter(|x| x.is_object()) else { return Ok(None) };
        let style = border_style(x)?;
        let width = p::f32(x, "width").unwrap_or(0.5).clamp(0.25, 6.0);
        Ok(Some(Border { style, width, color: p::fill(x, "color")?, space, color_kept: None }))
    };
    Ok(Borders {
        top: side("top", space_tb)?,
        left: side("left", space_lr)?,
        bottom: side("bottom", space_tb)?,
        right: side("right", space_lr)?,
        between: side("between", space_tb)?,
        inside_v: None,
    })
}

fn borders(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(sides) = v.get("sides") {
        let b = border_sides(sides, 1.0, 4.0)?;
        // An explicit empty set keeps a style's borders off.
        return fmt(s, &|p| p.borders = Some(b.clone()));
    }
    let kind = p::str(v, "kind").unwrap_or("bottom");
    let width = p::f32(v, "width").unwrap_or(0.5).clamp(0.25, 6.0);
    let color = p::fill(v, "color")?;
    let style = border_style(v)?;
    let b = Border { style, width, color, space: if kind == "left" || kind == "right" { 4.0 } else { 1.0 }, color_kept: None };
    if kind == "horizontalLine" {
        // A paragraph with a bottom border: a horizontal line.
        return fmt(s, &|p| p.borders = Some(Borders { bottom: Some(Border { width: 1.5, ..b.clone() }), ..Default::default() }));
    }
    fmt(s, &|p| {
        let mut cur = p.borders.clone().unwrap_or_default();
        let b = b.clone();
        let shown = |x: &Option<Border>| x.as_ref().is_some_and(Border::is_visible);
        match kind {
            "none" => cur = Borders::default(),
            "all" => cur = Borders::all(b),
            "outside" => {
                cur.top = Some(b.clone());
                cur.bottom = Some(b.clone());
                cur.left = Some(b.clone());
                cur.right = Some(b);
            }
            "inside" => cur.between = Some(b),
            "top" => cur.top = if shown(&cur.top) { None } else { Some(b) },
            "bottom" => cur.bottom = if shown(&cur.bottom) { None } else { Some(b) },
            "left" => cur.left = if shown(&cur.left) { None } else { Some(b) },
            "right" => cur.right = if shown(&cur.right) { None } else { Some(b) },
            _ => {}
        }
        p.borders = if cur.any_visible() { Some(cur) } else { Some(Borders::default()) };
    })
}

/// Sort the selected paragraphs (same container) alphabetically.
fn sort(s: &mut Session, v: &Value) -> CmdResult {
    let desc = p::bool(v, "descending").unwrap_or(false);
    let (a, b) = s.sel.ordered();
    if a.path.parent() != b.path.parent() {
        return Err(CmdError::Failed("select paragraphs in one place to sort".into()));
    }
    let (i0, i1) = (a.path.last(), b.path.last());
    let bl = s.doc.container_mut(a.story, &a.path)?;
    let Some(slice) = bl.get_mut(i0..=i1) else { return Err(CmdError::Failed("bad range".into())) };
    if slice.iter().any(|b| !matches!(**b, Block::Para(_))) {
        return Err(CmdError::Failed("sorting tables isn't supported here; use Table › Sort".into()));
    }
    let key = |b: &std::sync::Arc<Block>| b.as_para().map(|p| p.plain_text().to_lowercase()).unwrap_or_default();
    slice.sort_by(|x, y| {
        let o = natural_cmp(&key(x), &key(y));
        if desc { o.reverse() } else { o }
    });
    // Keep a section break on the last paragraph of the range where it was.
    s.sel = crate::Selection { anchor: Pos { off: 0, ..a }, focus: b };
    sel_result(s)
}

/// Compare strings with embedded numbers numerically ("item 2" < "item 10").
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let num = |s: &str| s.trim().split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<f64>().ok());
    match (num(a), num(b)) {
        (Some(x), Some(y)) if x != y => x.total_cmp(&y),
        _ => a.cmp(b),
    }
}

fn create_style(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_string();
    if name.is_empty() {
        return Err(CmdError::Params("style.add: `name` is the new style's name, such as \"Quote Box\"; got an empty one".into()));
    }
    if s.doc.styles.find(&name).is_some() {
        return Err(CmdError::Failed(format!("a style named `{name}` already exists")));
    }
    // The paragraph whose formatting the style takes, and the paragraph style that gives it the
    // formatting it does not have directly.
    let source = if p::bool(v, "fromSelection").unwrap_or(true) { s.doc.para_at(&s.sel.focus).cloned() } else { None };
    let own = source.as_ref().and_then(|para| s.doc.styles.get(para.props.style.as_deref()?)).filter(|style| style.kind == StyleKind::Paragraph);
    let based = match p::str(v, "basedOn") {
        Some(base) => style_id(s, base)?,
        None => own.map_or_else(|| "Normal".to_owned(), |style| style.id.clone()),
    };
    let id = s.doc.styles.new_id(&name);
    let mut st = Style {
        id: id.clone(),
        name,
        kind: StyleKind::Paragraph,
        based_on: Some(based.clone()),
        next: Some(id.clone()),
        quick: true,
        priority: Some(50),
        ..Default::default()
    };
    if let Some(para) = source {
        // A list the paragraph was put in stays the paragraph's own. One its style puts it in is the
        // new style's too, and so is that the paragraph was taken out of it.
        let direct = ParaProps { numbering: para.props.numbering.filter(|list| list.num == 0), ..para.props.clone() };
        let (pp, chr) = s.doc.styles.formatting_over(&based, &direct, para.props_at(s.sel.focus.off));
        st.para = ParaProps { style: None, ..pp.formatting() };
        st.chr = kition_doc_doc::CharProps { style: None, ..chr.formatting() };
    }
    s.doc.styles.upsert(st);
    apply_style(s, &json!({"style": id}))?;
    Ok(json!({"id": id}))
}

fn modify_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    for (old, new) in [("chr", "marks"), ("para", "paragraph")] {
        if v.get(old).is_some() {
            return Err(CmdError::Params(format!("style.set: `{old}` is `{new}`, as the style stores it")));
        }
    }
    if let Some(chr) = v.get("marks") {
        p::char_names(chr, "marks")?;
    }
    if let Some(para) = v.get("paragraph") {
        p::para_names(para, "paragraph")?;
    }
    let mut chr: Option<kition_doc_doc::CharProps> = p::props(v, "marks", crate::cmd::format::CHAR_TAKES)?;
    if let Some(chr) = &mut chr {
        crate::cmd::format::name_theme_fonts(&s.doc.theme, chr);
    }
    let mut para: Option<ParaProps> = p::props(v, "paragraph", PARA_TAKES)?;
    // The styles the call names besides its own.
    let now = s.doc.styles.get(&id).ok_or_else(|| no_style(&id))?;
    let named = |given: Option<String>, current: &Option<String>| given.map(|name| given_style(s, &name, current.as_deref())).transpose();
    let next = named(p::str(v, "next").map(str::to_string), &now.next)?;
    if let Some(chr) = &mut chr {
        chr.style = named(chr.style.take(), &now.chr.style)?;
    }
    if let Some(para) = &mut para {
        para.style = named(para.style.take(), &now.para.style)?;
    }
    let name = p::str(v, "name").map(str::to_string);
    let (base, styles) = (now.based_on.clone(), s.doc.styles.clone());
    let st = s.doc.styles.get_mut(&id).ok_or_else(|| no_style(&id))?;
    if let Some(c) = chr {
        crate::cmd::format::overlay_fonts(&mut st.chr, &c);
    }
    if let Some(pp) = para {
        overlay_style(&mut st.para, &pp, base, &styles);
    }
    if let Some(n) = next {
        st.next = Some(n);
    }
    if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
        st.name = n;
    }
    // Every paragraph's layout depends on styles: bump all revisions.
    touch_all(s);
    sel_result(s)
}

/// Update Style to Match Selection: the style shows text as the paragraph at the selection's focus
/// shows the letters there, and that paragraph takes the style; the letters look as they did. Another
/// style than the paragraph's own stays what it is for: it keeps its outline level and its list.
fn update_to_match(s: &mut Session, v: &Value) -> CmdResult {
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f).cloned() else { return sel_result(s) };
    // A style the document does not define shows text as its defaults do, and Normal takes its place.
    let own = para.props.style.clone().unwrap_or_else(|| "Normal".into());
    let id = match p::str(v, "style") {
        Some(n) => style_id(s, n)?,
        None if s.doc.styles.get(&own).is_some() => own.clone(),
        None => "Normal".into(),
    };
    let mut st = s.doc.styles.get(&id).cloned().ok_or_else(|| no_style(&id))?;
    // A character style and letters set together are of their text alone.
    let plain = |c: &CharProps| CharProps { style: None, fit_text: None, east_asian_layout: None, ..c.formatting() };
    let chr = plain(para.props_at(f.off));
    match st.kind {
        StyleKind::Paragraph => {}
        StyleKind::Character => {
            st.chr.overlay(&chr);
            s.doc.styles.upsert(st);
            touch_all(s);
            return sel_result(s);
        }
        StyleKind::Table => {
            return Err(CmdError::Params(format!("style.updateToMatch: `{}` is a table style, which table.setStyle changes", st.name)));
        }
        StyleKind::Numbering => {
            return Err(CmdError::Params(format!("style.updateToMatch: `{}` is a list style, whose levels list.define changes", st.name)));
        }
    }
    let (before, was_styles) = (s.doc.styles.resolve_para(&para.props), s.doc.styles.clone());
    if id == own {
        st.chr.overlay(&chr);
        let direct = ParaProps {
            style: None,
            numbering: None,
            drop_cap: None,
            drop_cap_space: None,
            drop_cap_height: None,
            drop_cap_space_before: None,
            drop_cap_indent: None,
            drop_cap_in_margin: None,
            ..para.props.formatting()
        };
        overlay_with_tabs(&mut st.para, &direct);
    } else {
        let (pp, cp) = s.doc.styles.look_over(st.based_on.as_deref(), &para.props, &chr);
        st.para = ParaProps { style: st.para.style, outline_level: st.para.outline_level, numbering: st.para.numbering, ..pp };
        st.chr = CharProps { style: st.chr.style, ..cp };
    }
    s.doc.styles.upsert(st);
    let styles = s.doc.styles.clone();
    let (given, _) = styles.para_style_props(&id);

    // The formatting the style has now goes from the paragraph, and from the text that had the same,
    // unless a character style there would win over it.
    let taken = |c: &mut CharProps| {
        let rest = CharProps { style: c.style.clone(), fit_text: c.fit_text, east_asian_layout: c.east_asian_layout, ..c.cleared() };
        if plain(c) == chr && (c.style.is_none() || styles.resolve_char(Some(&id), &rest) == was_styles.resolve_char(Some(&own), c)) {
            *c = rest;
        }
    };
    let p = s.doc.para_mut(f.story, &f.path)?;
    let len = p.len();
    p.format(0, len, &taken)?;
    taken(&mut p.mark);
    let was = std::mem::take(&mut p.props);
    p.props = ParaProps {
        style: if id == own { was.style } else { Some(id.clone()) },
        // A heading stays in the outline, and a numbered paragraph in its list, where the style sets none.
        outline_level: before.outline_level.filter(|_| id != own && given.outline_level.is_none()),
        numbering: was.numbering.or(before.numbering.filter(|_| given.numbering.is_none())),
        drop_cap: was.drop_cap,
        drop_cap_space: was.drop_cap_space,
        drop_cap_height: was.drop_cap_height,
        drop_cap_space_before: was.drop_cap_space_before,
        drop_cap_indent: was.drop_cap_indent,
        drop_cap_in_margin: was.drop_cap_in_margin,
        para_id: was.para_id,
        num_change: was.num_change,
        fmt_change: was.fmt_change,
        control: was.control,
        ..Default::default()
    };
    // In a list the level's indents win over those of the style.
    if styles.resolve_para(&p.props).numbering.is_some() {
        (p.props.indent_left, p.props.indent_first) = (was.indent_left, was.indent_first);
    }
    touch_all(s);
    sel_result(s)
}

/// Delete a custom style. Text that uses it falls back to the style it was based on (or the
/// default style), styles based on it are rebased, and a custom character style linked to it
/// goes with it. Built-in styles are refused.
fn delete_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    let Some(st) = s.doc.styles.get(&id).cloned() else { return Err(no_style(&id)) };
    // Table styles: their tables take Table Grid and styles based on them keep their look.
    if st.kind == StyleKind::Table {
        let mut out = super::table_style::delete(s, &id)?;
        if let Some(o) = out.as_object_mut() {
            let tables = o.get("tables").cloned().unwrap_or(json!(0));
            o.insert("deleted".into(), json!([id]));
            o.insert("restyled".into(), tables);
        }
        return Ok(out);
    }
    if st.builtin {
        return Err(CmdError::Failed(format!("`{}` is a built-in style and can't be deleted", st.name)));
    }
    let mut gone = vec![st.clone()];
    if let Some(partner) = st.linked.as_deref().and_then(|l| s.doc.styles.get(l))
        && !partner.builtin
        && partner.linked.as_deref() == Some(id.as_str())
    {
        gone.push(partner.clone());
    }
    let mut changed = 0;
    for g in &gone {
        s.doc.styles.remove(&g.id);
        // Fall back to the base only while it is a style of the same kind that still exists.
        let base = g.based_on.clone().filter(|b| s.doc.styles.get(b).is_some_and(|x| x.kind == g.kind));
        changed += s.doc.restyle(&g.id, base);
    }
    touch_all(s);
    Ok(json!({"deleted": gone.iter().map(|g| g.id.clone()).collect::<Vec<_>>(), "restyled": changed}))
}

/// Styles gallery and style list visibility (`w:qFormat` / `w:semiHidden`).
fn set_visibility(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    let (gallery, hidden) = (p::bool(v, "gallery"), p::bool(v, "hidden"));
    if gallery.is_none() && hidden.is_none() {
        return Err(CmdError::Params("give `gallery` and/or `hidden`".into()));
    }
    let st = s.doc.styles.get_mut(&id).ok_or_else(|| no_style(&id))?;
    if let Some(h) = hidden {
        st.hidden = h;
    }
    if let Some(g) = gallery {
        st.quick = g;
        // Showing a style in the gallery unhides it.
        if g {
            st.hidden = false;
        }
    }
    let out = json!({"style": st.id, "inGallery": st.quick && !st.hidden && st.kind != StyleKind::Table, "hidden": st.hidden});
    touch_all(s);
    Ok(out)
}

/// Manage Styles' list: paragraph, character, linked and table styles (a linked pair once, as
/// its paragraph half), sorted as recommended (priority, then name) or alphabetically.
pub fn manage_list(s: &Session, alphabetical: bool) -> Value {
    let sheet = &s.doc.styles;
    let links_back = |a: &Style, b: &str| sheet.get(b).is_some_and(|x| x.linked.as_deref() == Some(a.id.as_str()));
    let mut list: Vec<&Style> = sheet
        .styles
        .iter()
        .filter(|st| match st.kind {
            StyleKind::Numbering => false,
            // The character half of a linked pair is listed as the linked style.
            StyleKind::Character => {
                !st.linked.as_deref().is_some_and(|l| sheet.get(l).is_some_and(|x| x.kind == StyleKind::Paragraph) && links_back(st, l))
            }
            _ => true,
        })
        .collect();
    if alphabetical {
        list.sort_by_cached_key(|st| st.name.to_lowercase());
    } else {
        list.sort_by_cached_key(|st| (st.priority.unwrap_or(99), st.name.to_lowercase()));
    }
    Value::Array(
        list.into_iter()
            .map(|st| {
                let ty = match st.kind {
                    // Linked: its character half links back (or isn't in the document yet).
                    StyleKind::Paragraph
                        if st.linked.as_deref().is_some_and(|l| sheet.get(l).is_none_or(|x| x.kind == StyleKind::Character && links_back(st, l))) =>
                    {
                        "linked"
                    }
                    StyleKind::Paragraph => "paragraph",
                    StyleKind::Character => "character",
                    _ => "table",
                };
                json!({
                    "id": st.id,
                    "name": st.name,
                    "kind": ty,
                    "builtIn": st.builtin || (st.kind == StyleKind::Table && super::table_style::is_builtin_table_style(st)),
                    "inGallery": st.quick && !st.hidden && st.kind != StyleKind::Table,
                    "hidden": st.hidden,
                    "basedOn": st.based_on.as_deref().and_then(|b| sheet.get(b)).map(|b| b.name.clone()),
                    "priority": st.priority,
                    "format": own_format(st),
                })
            })
            .collect(),
    )
}

/// The formatting a style sets itself (not what it inherits), for its description: the stored
/// members of its character and paragraph properties, under their stored names and in their
/// stored values (what `style.set` takes back as `chr` and `para`).
fn own_format(st: &Style) -> Value {
    let c = &st.chr;
    let chr = kition_doc_doc::CharProps {
        font: c.font.clone(),
        size: c.size,
        bold: c.bold,
        italic: c.italic,
        caps: c.caps,
        color: c.color.clone().filter(|c| !c.is_auto()),
        ..kition_doc_doc::CharProps::default()
    };
    let pp = &st.para;
    let para = ParaProps {
        align: pp.align,
        space_before: pp.space_before,
        space_after: pp.space_after,
        indent_left: pp.indent_left,
        line_spacing: pp.line_spacing.filter(|l| matches!(l, LineSpacing::Multiple(_))),
        ..ParaProps::default()
    };
    let mut f = match serde_json::to_value(&chr) {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    if let Ok(Value::Object(m)) = serde_json::to_value(&para) {
        f.extend(m);
    }
    Value::Object(f)
}

/// Style edits re-lay out every paragraph: the layout cache is keyed on the style sheet, so
/// nothing needs touching here (kept as the one place to hook style-change side effects).
pub fn touch_all(s: &mut Session) {
    s.dirty = true;
}

/// Home › Paragraph › Paragraph Settings: the paragraph's formatting as the dialog shows it (the
/// caret's paragraph, or the one at `path` in `story`), in the form `paragraph.set` takes, with the
/// selection. The editor opens its dialog on it.
fn dialog(s: &mut Session, v: &Value) -> CmdResult {
    let path = match v.get("path") {
        Some(p) => kition_doc_doc::Path(serde_json::from_value(p.clone()).map_err(|e| CmdError::Params(format!("path: {e}")))?),
        None => s.sel.focus.path.clone(),
    };
    let story = if v.get("path").is_some() { super::story_param(s, v)? } else { s.sel.focus.story };
    let p = s.doc.para(story, &path).ok_or_else(|| {
        CmdError::Params(format!(
            "paragraph.dialog: `path` {path} names no paragraph; give a paragraph's path counted from 0, such as [0], or [3, 0, 1, 0] in a table cell"
        ))
    })?;
    // `props`: what the paragraph sets itself, which `paragraph.set` takes back unchanged;
    // `effective`: that over its style, as it is laid out (read only).
    let props = serde_json::to_value(&p.props).unwrap_or(Value::Null);
    let effective = serde_json::to_value(s.doc.styles.resolve_para(&p.props)).unwrap_or(Value::Null);
    s.ui_requests.push(json!({"open": "paragraph"}));
    let mut out = sel_result(s)?;
    out["props"] = props;
    out["effective"] = effective;
    Ok(out)
}
