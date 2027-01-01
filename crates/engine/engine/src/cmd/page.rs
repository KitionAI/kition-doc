//! Layout tab: page setup (margins, orientation, size, columns), breaks, line numbers, hyphenation.

use kition_doc_doc::section::{Columns, LineNumbering, SectionProps, SectionStart};
use kition_doc_doc::{Block, Document, PartKind, Pos, StoryRef};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("page.margins", "Margins", "Layout › Page Setup", margins).params(
            r#"{"preset"?: "normal|narrow|moderate|wide|mirrored|office2003", "top"?: pt, "bottom"?: pt, "left"?: pt, "right"?: pt, "gutter"?: pt}"#,
        ),
        CommandSpec::new("page.orientation", "Orientation", "Layout › Page Setup", |s, v| {
            let land = match p::str(v, "value") {
                Some("landscape") => true,
                Some("portrait") => false,
                Some(other) => return Err(CmdError::Params(format!("page.orientation: `value` is portrait or landscape; got `{other}`"))),
                None => !sect(s).lies_landscape(),
            };
            with_sect(s, |x| x.set_landscape(land))
        })
        .params(r#"{"value": "portrait|landscape"}"#),
        CommandSpec::new("page.size", "Size", "Layout › Page Setup", size).params(
            r#"{"name"?: "letter|legal|executive|a3|a4|a5|b4Jis|b5Jis|tabloid|statement|envelope10|envelopeDl" (keeps the orientation), "width"?: pt, "height"?: pt (as given: wider than tall is landscape)}"#,
        ),
        CommandSpec::new("page.columns", "Columns", "Layout › Page Setup", columns)
            .params(
                r#"{"count": 1-12, "space"?: pt, "separator"?: bool, "preset"?: "left|right", "widths"?: [{"width": pt, "spaceAfter"?: pt}, …] (unequal columns; sets the count), "apply"?: "section|document|forward"}"#,
            ),
        CommandSpec::new("page.break", "Breaks", "Layout › Page Setup", breaks)
            .params(r#"{"kind": "page|column|textWrapping|nextPage|continuous|evenPage|oddPage"}"#),
        CommandSpec::new("page.lineNumbers", "Line Numbers", "Layout › Page Setup", |s, v| {
            let mode = p::str(v, "value").unwrap_or("continuous");
            if !["none", "continuous", "restartPage", "restartSection"].contains(&mode) {
                return Err(CmdError::Params(format!("page.lineNumbers: `value` is one of none, continuous, restartPage, restartSection; got `{mode}`")));
            }
            with_sect(s, |x| {
                x.line_numbers = match mode {
                    "none" => None,
                    "restartPage" => Some(LineNumbering { restart: kition_doc_doc::section::LineNumberRestart::Page, ..Default::default() }),
                    "restartSection" => Some(LineNumbering { restart: kition_doc_doc::section::LineNumberRestart::Section, ..Default::default() }),
                    _ => Some(LineNumbering { restart: kition_doc_doc::section::LineNumberRestart::Continuous, ..Default::default() }),
                }
            })
        })
        .params(r#"{"value": "none|continuous|restartPage|restartSection"}"#),
        CommandSpec::new("page.hyphenation", "Hyphenation", "Layout › Page Setup", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.doc.settings.auto_hyphenation);
            s.doc.settings.auto_hyphenation = on;
            Ok(json!({"value": on}))
        }),
        CommandSpec::new("page.pageSetup", "Page Setup", "Layout › Page Setup", |s, v| {
            if let Some(props) = v.get("section") {
                // Only the fields given change; the others keep the section's values. All of the
                // sections take them, or none does.
                for block in selected_sections(s)? {
                    // By its index: an empty last section ends with the block the one before it ends with.
                    let index = s.doc.section_index_of(block);
                    s.doc.sections().get(index).map_or(Ok(()), |(_, section)| with_section_fields(section, props).map(|_| ()))?;
                }
                return with_sect(s, |x| {
                    if let Ok(changed) = with_section_fields(x, props) {
                        *x = changed;
                    }
                });
            }
            section_block(s)?;
            s.ui_requests.push(json!({"open": "pageSetup"}));
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        })
        .params(r#"{"section"?: SectionProps (the fields to change, as page.section answers them; the others are kept. `orientation` turns the paper and its margins, and a `pageSize` given alone sets the orientation)}"#),
        CommandSpec::new("page.verticalAlign", "Vertical Alignment", "Layout › Page Setup › Layout", |s, v| {
            let va = match p::str(v, "value") {
                Some("top") => kition_doc_doc::props::VAlign::Top,
                Some("center") => kition_doc_doc::props::VAlign::Center,
                Some("bottom") => kition_doc_doc::props::VAlign::Bottom,
                other => return Err(CmdError::Params(format!("value must be top, center or bottom, not {}", other.unwrap_or("nothing")))),
            };
            with_sect(s, |x| x.vertical_align = va)
        })
        .params(r#"{"value": "top|center|bottom"}"#),
        CommandSpec::new("page.differentFirstPage", "Different First Page", "Header & Footer › Options", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!sect(s).title_page);
            with_sect(s, |x| x.title_page = on)
        }),
        CommandSpec::new("page.differentOddEven", "Different Odd & Even Pages", "Header & Footer › Options", |s, v| {
            s.doc.settings.even_odd_headers = p::bool(v, "value").unwrap_or(!s.doc.settings.even_odd_headers);
            sel_result(s)
        }),
        CommandSpec::new("page.pageNumberFormat", "Format Page Numbers", "Insert › Header & Footer › Page Number", |s, v| {
            let fmt = p::str(v, "format").map(kition_doc_doc::section::NumFormat::from_ooxml);
            let start = p::u64(v, "start").map(|x| x.min(100_000) as u32);
            with_sect(s, |x| {
                if let Some(f) = fmt {
                    x.page_number_format = f;
                }
                x.page_number_start = start;
            })
        })
        .params(r#"{"format"?: "decimal|lowerRoman|upperRoman|lowerLetter|upperLetter", "start"?: n}"#),
        CommandSpec::new("page.section", "Section Properties", "Layout › Page Setup", |s, _| {
            section_block(s)?;
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        })
        .pure(),
    ]
}

/// Whether the section at `index` has the header or footer `part`, of its own or from a section
/// before; `now`: and its pages show it, with the first and even pages' as they are set.
fn shows(doc: &Document, sections: &[(usize, &SectionProps)], index: usize, part: u32, now: bool) -> bool {
    let so_far = sections.get(..=index).unwrap_or_default();
    let Some((end, section)) = so_far.last() else { return false };
    // A section without a block of its own has no page.
    if index.checked_sub(1).and_then(|before| so_far.get(before)).is_some_and(|(before, _)| before == end) {
        return false;
    }
    let is = |of: fn(&SectionProps) -> Option<u32>| so_far.iter().rev().find_map(|(_, section)| of(section)) == Some(part);
    is(|x| x.headers.default)
        || is(|x| x.footers.default)
        || ((!now || section.title_page) && (is(|x| x.headers.first) || is(|x| x.footers.first)))
        || ((!now || doc.settings.even_odd_headers) && (is(|x| x.headers.even) || is(|x| x.footers.even)))
}

/// The body block of the section the header or footer `part` is of: `came`, the place the caret came
/// from, when its section shows it, or the end of the first section that does.
fn showing(doc: &Document, part: u32, came: Option<usize>) -> Option<usize> {
    let sections = doc.sections();
    let own = came.map(|block| doc.section_index_of(block));
    let index = [true, false].into_iter().find_map(|now| {
        let shows = |index: &usize| shows(doc, &sections, *index, part, now);
        own.filter(shows).or_else(|| (0..sections.len()).find(shows))
    })?;
    if Some(index) == own { came } else { sections.get(index).map(|(end, _)| *end) }
}

/// The body block the selection's section is counted from: the selection's in the body; in a
/// header, footer or note, the body place the caret came from (`back`), or, in a header or footer that
/// place's section does not show, the first section that does. A path in another
/// story numbers that story's blocks, not the body's (else a caret in a header would change
/// the section of body block 0). `None`: no body place to go by.
pub fn body_block(doc: &Document, at: &Pos, back: Option<&Pos>) -> Option<usize> {
    let block = |pos: &Pos| pos.path.0.first().copied().unwrap_or(0) as usize;
    let StoryRef::Part(part) = at.story else { return Some(block(at)) };
    let came = block(back.filter(|pos| pos.story == StoryRef::Body)?);
    showing(doc, part, Some(came)).or(Some(came))
}

/// Whether the caret is in a header or footer no section has any more.
pub(super) fn in_a_header_given_up(s: &Session) -> bool {
    let StoryRef::Part(part) = s.sel.focus.story else { return false };
    let header = s.doc.parts.get(&part).is_some_and(|part| matches!(part.kind, PartKind::Header | PartKind::Footer));
    header && showing(&s.doc, part, None).is_none()
}

/// The body blocks the selection `sel` goes from and to, with `back` the body place the caret came
/// from when it is elsewhere. A selected paragraph's end is the start of the next
/// one, which is not selected with it. Only the document's last paragraph, when empty, is selected by
/// a selection of several that ends at its start: there is no place after it.
pub fn selected_blocks(doc: &Document, sel: &Selection, back: Option<&Pos>) -> Option<(usize, usize)> {
    let (a, b) = sel.ordered();
    let (first, last) = (body_block(doc, &a, back)?, body_block(doc, &b, back)?);
    let at_start = b.story == StoryRef::Body && b.off == 0 && b.path.0.iter().skip(1).all(|place| *place == 0);
    let empty_end = || last + 1 == doc.body.len() && matches!(doc.body.last().map(|block| &**block), Some(Block::Para(p)) if p.text.is_empty());
    Some((first, if last > first && at_start && (last == first + 1 || !empty_end()) { last - 1 } else { last }))
}

/// The end of the only section that shows the header or footer `part`; `None` when several do, which
/// says nothing of the one that is meant.
fn only_showing(doc: &Document, part: u32) -> Option<usize> {
    let sections = doc.sections();
    let all = |now: bool| -> Vec<usize> { (0..sections.len()).filter(|index| shows(doc, &sections, *index, part, now)).collect() };
    let shown = Some(all(true)).filter(|shown| !shown.is_empty()).unwrap_or_else(|| all(false));
    let [only] = shown.as_slice() else { return None };
    sections.get(*only).map(|(end, _)| *end)
}

/// The body block that tells the section a command of one section is about. In a header or footer with
/// no body place to go by, that of the section that shows it, when only one does.
pub fn block_of(doc: &Document, sel: &Selection, back: Option<&Pos>) -> Option<usize> {
    let focus_first = sel.ordered().0 == sel.focus;
    selected_blocks(doc, sel, back)
        .map(|(first, last)| if focus_first { first } else { last })
        .or_else(|| if let StoryRef::Part(part) = sel.focus.story { only_showing(doc, part) } else { None })
        .or_else(|| (doc.sections().len() == 1).then_some(0))
}

/// [`block_of`] the selection, for a command that writes to its section.
pub(super) fn section_block(s: &Session) -> Result<usize, CmdError> {
    block_of(&s.doc, &s.sel, s.body_return.as_ref()).ok_or_else(in_no_section)
}

/// The body place the caret goes back to when it leaves the body: where it is, but in the section
/// the selection is in, which a selection's end may be past.
pub(crate) fn place_left(s: &Session) -> Pos {
    let focus = &s.sel.focus;
    let section = |block: usize| s.doc.section_index_of(block);
    match (block_of(&s.doc, &s.sel, None), focus.path.0.first()) {
        (Some(block), Some(at)) if section(block) != section(*at as usize) => s.doc.clamp(&Pos::body(block, usize::MAX)),
        _ => focus.clone(),
    }
}

fn in_no_section() -> CmdError {
    CmdError::Params("the selection does not tell the section: put the caret in the body, or open the header or footer from it".into())
}

pub fn sect(s: &Session) -> SectionProps {
    let i = s.doc.section_index_of(block_of(&s.doc, &s.sel, s.body_return.as_ref()).unwrap_or(0));
    s.doc.sections().get(i).map(|(_, x)| (*x).clone()).unwrap_or_default()
}

/// The section(s) of the selection, each by the block it ends with. With no body place to go by, only
/// a document of one section tells which.
fn selected_sections(s: &Session) -> Result<Vec<usize>, CmdError> {
    let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
    let (i0, i1) =
        selected_blocks(&s.doc, &s.sel, s.body_return.as_ref()).or_else(|| (ends.len() == 1).then_some((0, 0))).ok_or_else(in_no_section)?;
    let first = ends.iter().position(|e| i0 <= *e).unwrap_or(0);
    let last = ends.iter().position(|e| i1 <= *e).unwrap_or(first);
    Ok((first..=last).map(|k| ends.get(k).copied().unwrap_or(0)).collect())
}

/// Apply to the section(s) of the selection.
fn with_sect(s: &mut Session, f: impl Fn(&mut SectionProps)) -> CmdResult {
    for block in selected_sections(s)? {
        f(s.doc.section_mut(block));
    }
    Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
}

fn margins(s: &mut Session, v: &Value) -> CmdResult {
    let preset = p::str(v, "preset");
    let (t, b, l, r) = match preset {
        Some("normal") => (72.0, 72.0, 72.0, 72.0),
        Some("narrow") => (36.0, 36.0, 36.0, 36.0),
        Some("moderate") => (72.0, 72.0, 54.0, 54.0),
        Some("wide") => (72.0, 72.0, 144.0, 144.0),
        Some("mirrored") => (72.0, 72.0, 90.0, 72.0),
        Some("office2003") => (72.0, 72.0, 90.0, 90.0),
        Some(x) => {
            return Err(CmdError::Params(format!(
                "page.margins: `preset` is one of normal, narrow, moderate, wide, mirrored, office2003; got `{x}`"
            )));
        }
        None => {
            let c = sect(s);
            (
                p::f32(v, "top").unwrap_or(c.margin_top),
                p::f32(v, "bottom").unwrap_or(c.margin_bottom),
                p::f32(v, "left").unwrap_or(c.margin_left),
                p::f32(v, "right").unwrap_or(c.margin_right),
            )
        }
    };
    let gutter = p::f32(v, "gutter");
    let cur = sect(s);
    if l + r + gutter.unwrap_or(cur.gutter) > cur.page_width - 36.0 || t + b > cur.page_height - 36.0 {
        return Err(CmdError::Params("margins leave no room for text".into()));
    }
    // A preset picks mirrored or not; plain numbers (a ruler drag, an agent) keep the setting.
    if preset.is_some() {
        s.doc.settings.mirror_margins = preset == Some("mirrored");
    }
    with_sect(s, |x| {
        x.margin_top = t.max(0.0);
        x.margin_bottom = b.max(0.0);
        x.margin_left = l.max(0.0);
        x.margin_right = r.max(0.0);
        if let Some(g) = gutter {
            x.gutter = g.max(0.0);
        }
    })
}

/// How long a side of a page may be, in points: 1 to 22 inches.
const PAGE_SIDE: std::ops::RangeInclusive<f32> = 72.0..=1584.0;

/// The page of a new document made `width` × `height` points: the default one (Letter, its margins an
/// inch, headers and footers half an inch from the edge) on that paper. A margin is at most a quarter
/// of the side it is taken from, so a small page keeps room for text, and half of it is the distance
/// of a header or footer.
pub fn new_page(width: f32, height: f32) -> Result<SectionProps, String> {
    if !PAGE_SIDE.contains(&width) || !PAGE_SIDE.contains(&height) {
        return Err(format!(
            "a new document's `size` is its page in points, each side {} to {} (1 to 22 inches); got {width} x {height}",
            PAGE_SIDE.start(),
            PAGE_SIDE.end()
        ));
    }
    let page = SectionProps::default();
    let across = page.margin_left.min(width / 4.0);
    let down = page.margin_top.min(height / 4.0);
    Ok(SectionProps {
        page_width: width,
        page_height: height,
        landscape: width > height,
        margin_top: down,
        margin_bottom: down,
        margin_left: across,
        margin_right: across,
        header: down / 2.0,
        footer: down / 2.0,
        ..page
    })
}

fn size(s: &mut Session, v: &Value) -> CmdResult {
    let (w, h) = if let Some(n) = p::str(v, "name") {
        let (_, w, h) = kition_doc_geom::PAPER_SIZES.iter().find(|(name, _, _)| *name == n).ok_or_else(|| {
            let names: Vec<&str> = kition_doc_geom::PAPER_SIZES.iter().map(|(name, _, _)| *name).collect();
            CmdError::Params(format!("page.size: `name` is one of {}; got `{n}`", names.join(", ")))
        })?;
        (*w, *h)
    } else {
        (p::req_f32(v, "width")?, p::req_f32(v, "height")?)
    };
    if !PAGE_SIDE.contains(&w) || !PAGE_SIDE.contains(&h) {
        return Err(CmdError::Params("page size must be 1\"–22\"".into()));
    }
    // A named paper keeps the section's orientation; a width and height are the page as given.
    let named = p::str(v, "name").is_some();
    with_sect(s, |x| {
        let landscape = if named { x.lies_landscape() } else { w > h };
        let (pw, ph) = if landscape { (w.max(h), w.min(h)) } else { (w.min(h), w.max(h)) };
        x.page_width = pw;
        x.page_height = ph;
        x.landscape = landscape;
    })
}

/// The section members stored under another name or form, and the one they are now.
const RENAMED: [(&str, &str); 13] = [
    ("section.pageWidth", "`pageSize.width`"),
    ("section.pageHeight", "`pageSize.height`"),
    ("section.landscape", "`orientation`: \"portrait\" or \"landscape\""),
    ("section.marginTop", "`margins.top`"),
    ("section.marginBottom", "`margins.bottom`"),
    ("section.marginLeft", "`margins.left`"),
    ("section.marginRight", "`margins.right`"),
    ("section.header", "`headerDistance`"),
    ("section.footer", "`footerDistance`"),
    ("section.titlePage", "`differentFirstPage`"),
    ("section.rtl", "`rightToLeft`"),
    ("section.grid.linePitch", "`lineHeight`"),
    ("section.grid.charSpace", "`characterSpacing`"),
];

/// `current` with the fields of `fields` (as [`merged_fields`] takes them) changed. The paper and the
/// orientation go together: a size alone sets the orientation as `page.size` does; an orientation
/// first turns the page, margins too, as `page.orientation` does, so that a side or a margin named
/// with it is the turned page's, and says which of two sides given is the long one. The whole section
/// as `page.section` read it changes nothing.
fn with_section_fields(current: &SectionProps, fields: &Value) -> Result<SectionProps, CmdError> {
    let mut changed = merged_fields(current, fields)?;
    let side = |name: &str| fields.pointer(&format!("/pageSize/{name}")).is_some();
    let orientation = fields.get("orientation");
    if orientation.is_some_and(Value::is_null) {
        return Err(CmdError::Params("section.orientation is \"portrait\" or \"landscape\"".into()));
    }
    if orientation.is_none() {
        if side("width") || side("height") {
            changed.landscape = changed.page_width > changed.page_height;
        }
        return Ok(changed);
    }
    /// Whether `given` names every member of `read`, those of its objects too.
    fn whole(read: &Value, given: &Value) -> bool {
        read.as_object().is_none_or(|members| members.iter().all(|(name, member)| given.get(name).is_some_and(|given| whole(member, given))))
    }
    let read = serde_json::to_value(current).map_err(|e| CmdError::Failed(e.to_string()))?;
    if changed == *current && whole(&read, fields) {
        return Ok(changed);
    }
    let landscape = changed.landscape;
    let mut turned = current.clone();
    turned.set_landscape(landscape);
    let mut turned = merged_fields(&turned, fields)?;
    if turned.lies_landscape() != landscape {
        if !(side("width") && side("height")) {
            let (called, width, height) = (if landscape { "landscape" } else { "portrait" }, turned.page_width, turned.page_height);
            return Err(CmdError::Params(format!(
                "section: a page {width} pt wide and {height} pt tall is not {called}: give `pageSize` both its sides, or leave out `orientation`"
            )));
        }
        std::mem::swap(&mut turned.page_width, &mut turned.page_height);
    }
    Ok(turned)
}

/// `current` with the fields of `fields` (a JSON object of [`SectionProps`] fields, nested
/// objects merged field by field) changed; a field the section doesn't have is refused.
fn merged_fields(current: &SectionProps, fields: &Value) -> Result<SectionProps, CmdError> {
    fn merge(into: &mut Value, from: &Value, path: &str) -> Result<(), CmdError> {
        let (Some(into), Some(from)) = (into.as_object_mut(), from.as_object()) else {
            return Err(CmdError::Params(format!("{path} must be an object")));
        };
        for (key, value) in from {
            match into.get_mut(key) {
                Some(slot) if slot.is_object() && value.is_object() => merge(slot, value, &format!("{path}.{key}"))?,
                Some(slot) => *slot = value.clone(),
                // Optional fields that are left out while unset (a stored value holds no `null`).
                None if optional(path, key) => {
                    into.insert(key.clone(), value.clone());
                }
                None => {
                    if let Some((_, kept)) = RENAMED.iter().find(|(old, _)| format!("{path}.{key}") == *old) {
                        return Err(CmdError::Params(format!("{path} has no field `{key}`: it is {kept}")));
                    }
                    return Err(CmdError::Params(format!("{path} has no field `{key}`")));
                }
            }
        }
        Ok(())
    }
    /// The section's members that are left out of its JSON while unset, by the path of the object
    /// holding them.
    fn optional(path: &str, key: &str) -> bool {
        match path {
            "section" => {
                matches!(
                    key,
                    "grid"
                        | "pageNumberStart"
                        | "lineNumbers"
                        | "footnoteNumbering"
                        | "endnoteNumbering"
                        | "pageBorders"
                        | "pageBordersRelativeTo"
                        | "differentFirstPage"
                        | "rightToLeft"
                        | "textDirection"
                )
            }
            "section.headers" | "section.footers" => matches!(key, "default" | "first" | "even"),
            "section.footnoteNumbering" | "section.endnoteNumbering" => matches!(key, "start" | "restart"),
            "section.grid" => matches!(key, "kind" | "lineHeight" | "characterSpacing"),
            "section.pageBorders" => matches!(key, "top" | "left" | "bottom" | "right" | "between" | "insideV"),
            _ => path.starts_with("section.pageBorders.") && key == "color",
        }
    }
    let mut merged = serde_json::to_value(current).map_err(|e| CmdError::Failed(e.to_string()))?;
    merge(&mut merged, fields, "section")?;
    serde_json::from_value(crate::p::colors_as_stored(merged)?).map_err(|e| CmdError::Params(e.to_string()))
}

fn columns(s: &mut Session, v: &Value) -> CmdResult {
    let preset = p::str(v, "preset");
    let space = p::f32(v, "space").unwrap_or(36.0).clamp(0.0, 300.0);
    let sep = p::bool(v, "separator").unwrap_or(false);
    let tw = sect(s).text_width();
    // Unequal columns: (width, space after) each, as the Columns dialog sends them.
    let custom = match v.get("widths").filter(|w| !w.is_null()) {
        Some(w) => Some(column_widths(w, tw)?),
        None => None,
    };
    let count = match &custom {
        Some(c) => c.len() as u64,
        None => p::u64(v, "count").unwrap_or(match preset {
            Some("left") | Some("right") => 2,
            _ => 1,
        }),
    };
    if !(1..=12).contains(&count) {
        return Err(CmdError::Params("columns must be 1–12".into()));
    }
    let widths = match (custom, preset) {
        (Some(c), _) if c.len() > 1 => c,
        (Some(_), _) => Vec::new(),
        (None, Some("left")) => vec![((tw - space) / 3.0, space), ((tw - space) * 2.0 / 3.0, 0.0)],
        (None, Some("right")) => vec![((tw - space) * 2.0 / 3.0, space), ((tw - space) / 3.0, 0.0)],
        _ => Vec::new(),
    };
    // Equal columns keep one spacing; unequal ones remember the first gap for a later switch back.
    let space = widths.first().map(|w| w.1).unwrap_or(space);
    let cols = Columns { count: count as u32, space, separator: sep, widths };
    match p::str(v, "apply").unwrap_or("section") {
        "section" => with_sect(s, |x| x.columns = cols.clone()),
        "document" => {
            let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
            for e in ends {
                s.doc.section_mut(e).columns = cols.clone();
            }
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        }
        // From the caret on: a continuous section break first, then the new section's columns.
        "forward" => {
            let start = s.sel.ordered().0;
            s.sel = Selection::caret(start);
            breaks(s, &json!({"kind": "continuous"}))?;
            with_sect(s, |x| x.columns = cols.clone())
        }
        x => Err(CmdError::Params(format!("unknown apply `{x}` (section, document or forward)"))),
    }
}

/// `[{"width", "spaceAfter"}, …]` in points (the form a section stores): 1–12 columns, each at
/// least 0.25", that fit the text width (`tw`).
fn column_widths(v: &Value, tw: f32) -> Result<Vec<(f32, f32)>, CmdError> {
    let bad = || CmdError::Params("widths: [{\"width\", \"spaceAfter\"}, …] in points, 1–12 columns".into());
    let a = v.as_array().filter(|a| (1..=12).contains(&a.len())).ok_or_else(bad)?;
    let mut out = Vec::with_capacity(a.len());
    for (i, c) in a.iter().enumerate() {
        let num = |k: &str| c.get(k).and_then(Value::as_f64).map(|x| x as f32).filter(|x| x.is_finite());
        let w = num("width").ok_or_else(bad)?;
        // The last column has no space after it.
        let sp = if i + 1 == a.len() { 0.0 } else { num("spaceAfter").unwrap_or(0.0) };
        if w < 18.0 || !(0.0..=300.0).contains(&sp) {
            return Err(CmdError::Params("each column must be at least 0.25\" wide, with 0–300 pt after it".into()));
        }
        out.push((w, sp));
    }
    let total: f32 = out.iter().map(|(w, sp)| w + sp).sum();
    if total > tw + 1.0 {
        return Err(CmdError::Params(format!("the columns ({total:.0} pt) are wider than the text ({tw:.0} pt)")));
    }
    Ok(out)
}

fn breaks(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("page");
    let start = match kind {
        "page" => return super::text::specs().iter().find(|c| c.id == "text.pageBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s)),
        "column" => return super::text::specs().iter().find(|c| c.id == "text.columnBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s)),
        "textWrapping" => {
            return super::text::specs().iter().find(|c| c.id == "text.lineBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s));
        }
        "nextPage" => SectionStart::NextPage,
        "continuous" => SectionStart::Continuous,
        "evenPage" => SectionStart::EvenPage,
        "oddPage" => SectionStart::OddPage,
        x => {
            return Err(CmdError::Params(format!(
                "page.break: `kind` is one of page, column, textWrapping, nextPage, continuous, evenPage, oddPage; got `{x}`"
            )));
        }
    };
    if s.sel.focus.story != kition_doc_doc::StoryRef::Body || s.sel.focus.path.depth() > 0 {
        return Err(CmdError::Failed("section breaks go in the main text".into()));
    }
    // Section break: the paragraph before the caret ends a section with the current props; the
    // new section (after) takes them too and starts as requested.
    let at = super::delete_selection(s)?;
    let cur = sect(s);
    let new = s.doc.split_paragraph(&at)?;
    let ended = at.path.clone();
    let para = s.doc.para_mut(at.story, &ended)?;
    let mut props = cur;
    // The start type belongs to the section that begins after the break.
    let next_block = new.path.last();
    para.section = Some(Box::new(props.clone()));
    props.start = start;
    *s.doc.section_mut(next_block) = props;
    s.sel = Selection::caret(Pos { off: 0, ..new });
    let _ = Block::Para;
    sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Session {
        Session::new(kition_doc_doc::Document::from_text("one\ntwo\nthree"))
    }

    /// More Columns: unequal widths with a line between, as one undo step.
    #[test]
    fn unequal_columns_with_a_line_between() {
        let mut s = doc();
        let tw = sect(&s).text_width();
        s.run("page.columns", &json!({"widths": [{"width": 150.0, "spaceAfter": 24.0}, {"width": tw - 174.0}], "separator": true})).unwrap();
        let c = sect(&s).columns;
        assert_eq!((c.count, c.separator, c.widths.len()), (2, true, 2));
        assert_eq!(c.widths.first(), Some(&(150.0, 24.0)));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(sect(&s).columns, Columns::default());
        // Too wide, too narrow, too many, or nonsense: refused.
        let col = |w: f32, sp: f32| json!({"width": w, "spaceAfter": sp});
        for bad in [json!([col(tw, 36.0), col(100.0, 0.0)]), json!([col(5.0, 0.0), col(100.0, 0.0)]), json!(vec![col(40.0, 0.0); 13]), json!("x")] {
            assert!(s.run("page.columns", &json!({"widths": bad})).is_err(), "{bad}");
        }
    }

    /// Apply to: the whole document, or from the caret on (a continuous section break first).
    #[test]
    fn columns_apply_to_the_document_or_from_the_caret_on() {
        let mut s = doc();
        s.run("page.break", &json!({"kind": "nextPage"})).unwrap();
        s.run("page.columns", &json!({"count": 3, "apply": "document"})).unwrap();
        assert!(s.doc.sections().iter().all(|(_, x)| x.columns.count == 3));
        let mut s = doc();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("page.columns", &json!({"count": 2, "apply": "forward"})).unwrap();
        let counts: Vec<u32> = s.doc.sections().iter().map(|(_, x)| x.columns.count).collect();
        assert_eq!(counts, vec![1, 2]);
        assert_eq!(s.doc.last_section.start, SectionStart::Continuous);
        assert!(s.run("page.columns", &json!({"count": 2, "apply": "elsewhere"})).is_err());
    }
}
