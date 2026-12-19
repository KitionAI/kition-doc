//! Form fields: the document's content controls (`w:sdt`, [`ContentControl`]) as the fields of the
//! fields protocol, in the form words the PDF and layout kits use.
//!
//! - `form.listFields` reads every field: a control's name (`w:tag`) is the field's name, its
//!   value is its content. Controls that share a name are linked: one field, filled in every
//!   place. A control without a name, and a group, repeating section or other control, is no
//!   field.
//! - `form.fill { values }` writes each value into the field its key names exactly, all in one
//!   undo step, and answers the receipt ([`Receipt`]); nothing is written when no value is taken.
//! - `form.reset { fields? }` puts the fields back to no value: their placeholder shows (a check
//!   box is cleared).
//! - `form.addField`, `form.setProps`, `form.deleteField` and `form.removeField` make, change and
//!   take away the controls themselves.
//!
//! A read-only control (`w:lock` `contentLocked`) takes no value (`rejected` with `locked`); a
//! control that cannot be deleted (`sdtLocked`) is still filled, but `form.deleteField` and
//! `form.removeField` refuse it. A content control has no "required" flag: every field reads
//! `required: false`, so `requiredEmpty` is always empty.
//!
//! [`Rejection`] and [`Receipt`] are the shared shapes of the doc and PDF kits (kition-pdf
//! `crates/engine/automation/src/forms.rs`); they belong in the SDK once it defines them.

use std::sync::Arc;

use kition_doc_doc::para::{InlineObject, OBJ};
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Block, Blocks, ContentControl, ControlKind, ControlOption, Document, Paragraph, Path, Pos, StoryRef, Wrapper};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session};

/// Why `form.fill` did not take a field's value (the fields protocol's `rejected[].reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// The value is not of the field's value kind.
    WrongKind,
    /// The value is none of the field's options.
    NotAnOption,
    /// The field is read-only.
    Locked,
    /// The field takes no value (a push button, a signature field).
    NoValue,
    /// The text is longer than the field's maximum length.
    TooLong,
    /// The picture's attachment is not in the document's session.
    MissingAsset,
}

impl Rejection {
    pub fn word(self) -> &'static str {
        match self {
            Self::WrongKind => "wrongKind",
            Self::NotAnOption => "notAnOption",
            Self::Locked => "locked",
            Self::NoValue => "noValue",
            Self::TooLong => "tooLong",
            Self::MissingAsset => "missingAsset",
        }
    }
}

/// What `form.fill` did with its values (the fields protocol's receipt): the fields it wrote, the
/// keys that name no field, the fillable fields it was given no value for, the required fields
/// still without a value afterwards, and the values it refused, each with the reason. These are
/// the shared shapes of the doc and PDF kits; they belong in the SDK once it defines them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub entered: Vec<String>,
    pub unmatched: Vec<String>,
    pub omitted: Vec<String>,
    pub required_empty: Vec<String>,
    pub rejected: Vec<(String, Rejection)>,
}

impl Receipt {
    pub fn to_json(&self) -> Value {
        json!({
            "entered": self.entered,
            "unmatched": self.unmatched,
            "omitted": self.omitted,
            "requiredEmpty": self.required_empty,
            "rejected": self.rejected.iter().map(|(name, reason)| json!({ "name": name, "reason": reason.word() })).collect::<Vec<_>>(),
        })
    }
}

/// The field kind (the control, in the shared words) of a control kind; `None` for a control
/// that is no field. Plain and rich text are both `text`.
pub fn kind_word(kind: ControlKind) -> Option<&'static str> {
    Some(match kind {
        ControlKind::Text | ControlKind::RichText => "text",
        ControlKind::Checkbox => "checkbox",
        ControlKind::ComboBox => "comboBox",
        ControlKind::ListBox => "listBox",
        ControlKind::Date => "date",
        ControlKind::Image => "image",
        ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => return None,
    })
}

/// What `form.fill` takes for a control kind (the fields protocol's `valueKind`).
pub fn value_kind(kind: ControlKind) -> Option<&'static str> {
    Some(match kind {
        ControlKind::Text | ControlKind::RichText => "text",
        ControlKind::Checkbox => "boolean",
        ControlKind::ComboBox | ControlKind::ListBox => "choice",
        ControlKind::Date => "date",
        ControlKind::Image => "image",
        ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => return None,
    })
}

/// Where a control's content is.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// Runs of one paragraph: bytes `start..end` of its text.
    Runs { story: StoryRef, path: Path, start: usize, end: usize },
    /// `count` blocks side by side in one block list, from the block at `first`.
    Blocks { story: StoryRef, first: Path, count: usize },
}

impl Place {
    /// Whether `other` lies inside this place (or is the same place).
    fn contains(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Runs { story, path, start, end }, Place::Runs { story: s2, path: p2, start: a, end: b }) => {
                story == s2 && path == p2 && start <= a && b <= end
            }
            (Place::Blocks { story, first, count }, Place::Runs { story: s2, path: p2, .. })
            | (Place::Blocks { story, first, count }, Place::Blocks { story: s2, first: p2, .. }) => {
                let depth = first.0.len().saturating_sub(1);
                story == s2
                    && p2.0.len() > depth
                    && p2.0.get(..depth) == first.0.get(..depth)
                    && p2.0.get(depth).is_some_and(|i| (first.last()..first.last() + count).contains(&(*i as usize)))
            }
            (Place::Runs { .. }, Place::Blocks { .. }) => false,
        }
    }

    /// Where it starts, for putting places in document order.
    fn key(&self) -> ((u8, u32), Path, usize) {
        match self {
            Place::Runs { story, path, start, .. } => (story_key(*story), path.clone(), *start),
            Place::Blocks { story, first, .. } => (story_key(*story), first.clone(), 0),
        }
    }
}

/// A content control: its wrapper's id, its properties, its kept markup and where its content is.
#[derive(Clone, Debug)]
pub struct Control {
    pub id: u32,
    pub control: ContentControl,
    pub xml: String,
    pub place: Place,
}

impl Control {
    /// Its field's name: the control's name, when it is a field.
    pub fn field(&self) -> Option<&str> {
        self.control.name.as_deref().filter(|n| !n.is_empty() && self.control.kind.is_field())
    }
}

/// The stories controls are looked for in: the body, then every part but comments.
fn stories(doc: &Document) -> Vec<StoryRef> {
    std::iter::once(StoryRef::Body)
        .chain(doc.parts.iter().filter(|(_, p)| p.kind != kition_doc_doc::PartKind::Comment).map(|(k, _)| StoryRef::Part(*k)))
        .collect()
}

/// Every content control of the document, in document order (a control around blocks before
/// the controls inside it).
pub fn controls(doc: &Document) -> Vec<Control> {
    let mut out = Vec::new();
    for story in stories(doc) {
        if let Some(blocks) = doc.story(story) {
            walk(blocks, story, &mut Vec::new(), &mut out, 0);
        }
    }
    out
}

fn walk(blocks: &Blocks, story: StoryRef, prefix: &mut Vec<u32>, out: &mut Vec<Control>, depth: usize) {
    if depth > 16 {
        return;
    }
    // The block controls the previous block was in: a control goes on while blocks side by side
    // carry its wrapper.
    let mut open: Vec<(u32, usize)> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let wraps = match &**block {
            Block::Para(p) => &p.wrap,
            Block::Table(t) => &t.wrap,
        };
        let mut now = Vec::new();
        for w in wraps {
            let Some(cc) = &w.content_control else { continue };
            match open.iter().find(|(id, _)| *id == w.id) {
                Some(&(id, k)) => {
                    if let Some(Control { place: Place::Blocks { count, .. }, .. }) = out.get_mut(k) {
                        *count += 1;
                    }
                    now.push((id, k));
                }
                None => {
                    let mut path = prefix.clone();
                    path.push(i as u32);
                    out.push(Control {
                        id: w.id,
                        control: (**cc).clone(),
                        xml: w.xml.clone(),
                        place: Place::Blocks { story, first: Path(path), count: 1 },
                    });
                    now.push((w.id, out.len() - 1));
                }
            }
        }
        open = now;
        match &**block {
            Block::Para(p) => {
                let mut path = prefix.clone();
                path.push(i as u32);
                let mut seen: Vec<(u32, usize)> = Vec::new();
                for (range, props) in p.run_ranges() {
                    for w in &props.sdt {
                        let Some(cc) = &w.content_control else { continue };
                        match seen.iter().find(|(id, _)| *id == w.id) {
                            Some(&(_, k)) => {
                                if let Some(Control { place: Place::Runs { end, .. }, .. }) = out.get_mut(k) {
                                    *end = range.end;
                                }
                            }
                            None => {
                                out.push(Control {
                                    id: w.id,
                                    control: (**cc).clone(),
                                    xml: w.xml.clone(),
                                    place: Place::Runs { story, path: Path(path.clone()), start: range.start, end: range.end },
                                });
                                seen.push((w.id, out.len() - 1));
                            }
                        }
                    }
                }
            }
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        prefix.extend([i as u32, r as u32, c as u32]);
                        walk(&cell.blocks, story, prefix, out, depth + 1);
                        prefix.truncate(prefix.len() - 3);
                    }
                }
            }
        }
    }
}

/// The control with wrapper `id`.
fn find(doc: &Document, id: u32) -> Option<Control> {
    controls(doc).into_iter().find(|c| c.id == id)
}

/// The text a control shows: its runs' text, or its paragraphs' (one line each), without
/// objects and deleted text.
pub fn content_text(doc: &Document, place: &Place) -> String {
    let runs = |p: &Paragraph, a: usize, b: usize| -> String {
        p.run_ranges()
            .filter(|(r, props)| props.del.is_none() && r.start < b && r.end > a)
            .filter_map(|(r, _)| p.text.get(r.start.max(a)..r.end.min(b)))
            .flat_map(str::chars)
            .filter(|c| *c != OBJ)
            .collect()
    };
    match place {
        Place::Runs { story, path, start, end } => doc.para(*story, path).map(|p| runs(p, *start, *end)).unwrap_or_default(),
        Place::Blocks { story, first, count } => {
            let mut lines = Vec::new();
            let mut tail = Vec::new();
            for k in 0..*count {
                let path = first.with_last(first.last() + k);
                match doc.block(*story, &path) {
                    Some(Block::Para(p)) => lines.push(runs(p, 0, p.len())),
                    Some(Block::Table(_)) => {
                        tail.clear();
                        for q in doc.para_paths(*story).into_iter().filter(|q| q.0.starts_with(&path.0) && q.0.len() > path.0.len()) {
                            if let Some(p) = doc.para(*story, &q) {
                                tail.push(runs(p, 0, p.len()));
                            }
                        }
                        lines.append(&mut tail);
                    }
                    None => {}
                }
            }
            lines.join("\n")
        }
    }
}

/// An ISO 8601 date (`2026-12-18`) as year, month and day, when it is one.
fn iso_date(text: &str) -> Option<(i32, u32, u32)> {
    let b = text.as_bytes();
    if b.len() != 10 || b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let digits = |r: std::ops::Range<usize>| text.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
    let (y, m, d) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    ((1..=12).contains(&m) && d >= 1 && d <= days_in(y as i32, m)).then_some((y as i32, m, d))
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The day of the week, 0 for Sunday.
fn weekday(y: i32, m: u32, d: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let t = T.get(m as usize - 1).copied().unwrap_or(0);
    (y + y / 4 - y / 100 + y / 400 + t + d as i32).rem_euclid(7) as usize
}

/// A date shown in a date control's picture (`w:dateFormat`): `yyyy`, `yy`, `MMMM`, `MMM`, `MM`,
/// `M`, `dddd`, `ddd`, `dd`, `d`, text in single quotes, every other character as it is. Without
/// a picture, the ISO date.
pub fn format_date((y, m, d): (i32, u32, u32), picture: Option<&str>) -> String {
    let Some(picture) = picture.filter(|p| !p.is_empty()) else { return format!("{y:04}-{m:02}-{d:02}") };
    let chars: Vec<char> = picture.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '\'' {
            i += 1;
            while let Some(&q) = chars.get(i) {
                i += 1;
                if q == '\'' {
                    break;
                }
                out.push(q);
            }
            continue;
        }
        let run = chars.get(i..).map_or(0, |rest| rest.iter().take_while(|x| **x == c).count());
        let month = MONTHS.get(m as usize - 1).copied().unwrap_or_default();
        let day = DAYS.get(weekday(y, m, d)).copied().unwrap_or_default();
        match (c, run) {
            ('y', n) if n >= 3 => out.push_str(&format!("{y:04}")),
            ('y', _) => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            ('M', n) if n >= 4 => out.push_str(month),
            ('M', 3) => out.extend(month.chars().take(3)),
            ('M', 2) => out.push_str(&format!("{m:02}")),
            ('M', _) => out.push_str(&m.to_string()),
            ('d', n) if n >= 4 => out.push_str(day),
            ('d', 3) => out.extend(day.chars().take(3)),
            ('d', 2) => out.push_str(&format!("{d:02}")),
            ('d', _) => out.push_str(&d.to_string()),
            _ => {
                out.extend(std::iter::repeat_n(c, run));
            }
        }
        i += run.max(1);
    }
    out
}

/// The symbol a check box shows checked or not: its `w14:checkedState` / `w14:uncheckedState`,
/// ☒ and ☐ without one.
fn check_symbol(xml: &str, checked: bool) -> char {
    let element = if checked { "<w14:checkedState" } else { "<w14:uncheckedState" };
    xml.find(element)
        .and_then(|at| xml.get(at..))
        .and_then(|rest| rest.get(..rest.find('>')?))
        .and_then(|tag| tag.split("w14:val=\"").nth(1))
        .and_then(|v| v.split('"').next())
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .and_then(char::from_u32)
        .unwrap_or(if checked { '\u{2612}' } else { '\u{2610}' })
}

/// The text a control shows while it has no value (its placeholder), by kind.
fn placeholder_text(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::ComboBox | ControlKind::ListBox => "Choose an option.",
        ControlKind::Date => "Enter a date.",
        ControlKind::Image => "Add a picture here.",
        _ => "Enter text here.",
    }
}

/// A field: the controls that share its name, in document order.
pub struct Field {
    pub name: String,
    pub controls: Vec<Control>,
}

impl Field {
    fn first(&self) -> Option<&Control> {
        self.controls.first()
    }
    pub fn kind(&self) -> ControlKind {
        self.first().map_or(ControlKind::RichText, |c| c.control.kind)
    }
    pub fn read_only(&self) -> bool {
        self.controls.iter().any(|c| c.control.read_only)
    }
    pub fn locked(&self) -> bool {
        self.controls.iter().any(|c| c.control.locked)
    }
}

/// The fields of the document: its controls that are fields, by name, in the order their first
/// control comes.
pub fn fields(doc: &Document) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    for c in controls(doc) {
        let Some(name) = c.field().map(str::to_owned) else { continue };
        match out.iter_mut().find(|f| f.name == name) {
            Some(f) => f.controls.push(c),
            None => out.push(Field { name, controls: vec![c] }),
        }
    }
    out
}

/// A control's value in its value kind, `null` while it shows its placeholder or is empty; `None`
/// for a picture (the file keeps it as content only).
fn value_json(doc: &Document, c: &Control) -> Option<Value> {
    let cc = &c.control;
    if cc.kind == ControlKind::Image {
        return None;
    }
    if cc.kind == ControlKind::Checkbox {
        return Some(json!(cc.checked));
    }
    if cc.showing_placeholder {
        return Some(Value::Null);
    }
    let text = content_text(doc, &c.place);
    Some(match cc.kind {
        ControlKind::Date => json!(cc.date.as_deref().and_then(|d| d.get(..10)).filter(|d| iso_date(d).is_some())),
        ControlKind::ComboBox | ControlKind::ListBox => {
            let chosen = cc.options.iter().find(|o| o.label == text).map(|o| o.value.clone());
            match (chosen, cc.kind) {
                (Some(v), _) => json!(v),
                (None, ControlKind::ComboBox) if !text.is_empty() => json!(text),
                _ => Value::Null,
            }
        }
        _ if text.is_empty() => Value::Null,
        _ => json!(text),
    })
}

/// A field as `form.listFields` reads it.
fn field_json(doc: &Document, f: &Field) -> Value {
    let Some(c) = f.first() else { return Value::Null };
    let cc = &c.control;
    let mut o = serde_json::Map::new();
    o.insert("name".into(), json!(f.name));
    if let Some(label) = &cc.label {
        o.insert("label".into(), json!(label));
    }
    o.insert("kind".into(), json!(kind_word(cc.kind)));
    if let Some(kind) = value_kind(cc.kind) {
        o.insert("valueKind".into(), json!(kind));
    }
    if let Some(value) = value_json(doc, c) {
        o.insert("value".into(), value);
    }
    o.insert("required".into(), json!(false));
    o.insert("readOnly".into(), json!(f.read_only()));
    o.insert("locked".into(), json!(f.locked()));
    match cc.kind {
        ControlKind::ComboBox | ControlKind::ListBox => {
            o.insert("options".into(), cc.options.iter().map(|x| json!({ "value": x.value, "label": x.label })).collect());
            o.insert("editable".into(), json!(cc.kind == ControlKind::ComboBox));
        }
        ControlKind::Text => {
            o.insert("multiline".into(), json!(cc.multiline));
        }
        ControlKind::Date => {
            if let Some(format) = &cc.date_format {
                o.insert("dateFormat".into(), json!(format));
            }
        }
        _ => {}
    }
    Value::Object(o)
}

/// What a control is given: the content it shows and the properties that go with it.
#[derive(Clone, Debug)]
pub struct Change {
    pub id: u32,
    pub content: Content,
    pub placeholder: bool,
    pub checked: Option<bool>,
    pub date: Option<Option<String>>,
}

#[derive(Clone, Debug)]
pub enum Content {
    Text(String),
    Picture { bytes: Arc<[u8]>, width: u32, height: u32 },
}

/// The bytes of the attachment `hash` names: a picture the document holds, or bytes its session
/// was given (the host's attachment store).
fn asset_bytes(s: &Session, hash: &str) -> Option<Arc<[u8]>> {
    if let Some(bytes) = s.kdm().and_then(|k| k.blobs().0.get(hash).cloned()) {
        return Some(bytes);
    }
    s.doc.media.values().find(|b| !b.is_empty() && kdm_model::kition_kit::session::sha256_hex(b) == hash).map(|b| Arc::from(b.as_slice()))
}

/// Takes control characters other than line breaks and tabs out of a text value.
fn clean(text: &str) -> String {
    text.chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).filter(|c| *c != OBJ).collect()
}

/// What a value of `form.fill` writes into control `c`, or why the control does not take it.
fn entry(s: &Session, c: &Control, v: &Value) -> Result<Change, Rejection> {
    let cc = &c.control;
    if value_kind(cc.kind).is_none() {
        return Err(Rejection::NoValue);
    }
    if cc.read_only {
        return Err(Rejection::Locked);
    }
    let text = |t: String| Change { id: c.id, content: Content::Text(t), placeholder: false, checked: None, date: None };
    match (cc.kind, v) {
        (ControlKind::Text | ControlKind::RichText, Value::String(t)) => {
            if cc.kind == ControlKind::Text && !cc.multiline && t.contains('\n') {
                return Err(Rejection::WrongKind);
            }
            let t = clean(t);
            if t.is_empty() {
                return Ok(Change { placeholder: true, ..text(placeholder_text(cc.kind).into()) });
            }
            Ok(text(t))
        }
        (ControlKind::Checkbox, Value::Bool(on)) => Ok(Change { checked: Some(*on), ..text(check_symbol(&c.xml, *on).to_string()) }),
        (ControlKind::ComboBox | ControlKind::ListBox, Value::String(choice)) => {
            match cc.options.iter().find(|o| &o.value == choice) {
                Some(o) => Ok(text(o.label.clone())),
                // A combo box takes typed text; a list box only its items (any text when it has none).
                None if (cc.kind == ControlKind::ComboBox || cc.options.is_empty()) && !choice.contains('\n') && !clean(choice).is_empty() => {
                    Ok(text(clean(choice)))
                }
                None => Err(Rejection::NotAnOption),
            }
        }
        (ControlKind::Date, Value::String(t)) => {
            let date = iso_date(t).ok_or(Rejection::WrongKind)?;
            Ok(Change { date: Some(Some(format!("{t}T00:00:00Z"))), ..text(format_date(date, cc.date_format.as_deref())) })
        }
        (ControlKind::Image, Value::Object(reference)) => {
            let hash = reference
                .get("asset")
                .and_then(Value::as_str)
                .and_then(kdm_model::kition_kit::kdm::asset::asset_hash_of)
                .filter(|_| reference.get("mime").and_then(Value::as_str).is_some_and(|mime| mime.starts_with("image/")))
                .ok_or(Rejection::WrongKind)?;
            let bytes = asset_bytes(s, hash).ok_or(Rejection::MissingAsset)?;
            let (width, height) = kition_doc_render::image_size(&bytes).ok_or(Rejection::WrongKind)?;
            Ok(Change { id: c.id, content: Content::Picture { bytes, width, height }, placeholder: false, checked: None, date: None })
        }
        _ => Err(Rejection::WrongKind),
    }
}

/// What `form.fill` does with `values`: the changes to make and the receipt (without
/// `requiredEmpty`, always empty: no control is required).
fn plan(s: &Session, values: &serde_json::Map<String, Value>) -> (Vec<Change>, Receipt) {
    let fields = fields(&s.doc);
    let mut receipt = Receipt::default();
    let mut changes = Vec::new();
    for (name, v) in values {
        let Some(f) = fields.iter().find(|f| &f.name == name) else {
            receipt.unmatched.push(name.clone());
            continue;
        };
        // Linked controls take the value together, or not at all.
        match f.controls.iter().map(|c| entry(s, c, v)).collect::<Result<Vec<_>, _>>() {
            Ok(mut each) => {
                changes.append(&mut each);
                receipt.entered.push(name.clone());
            }
            Err(reason) => receipt.rejected.push((name.clone(), reason)),
        }
    }
    receipt.omitted = fields.iter().filter(|f| !values.contains_key(&f.name)).map(|f| f.name.clone()).collect();
    (changes, receipt)
}

fn values_param(v: &Value) -> Result<&serde_json::Map<String, Value>, CmdError> {
    v.get("values")
        .and_then(Value::as_object)
        .ok_or_else(|| CmdError::Params("form.fill: `values` is required, an object of field name -> value (form.listFields gives the names)".into()))
}

/// Whether `form.fill` with `v` takes no value: then it writes nothing and makes no undo step.
fn takes_nothing(s: &Session, v: &Value) -> bool {
    values_param(v).map_or(true, |values| plan(s, values).0.is_empty())
}

/// The character formatting new text in control `id` takes: what its first character has, in
/// the controls around it up to `id` (none inside it; none at all in a control around
/// paragraphs, whose paragraphs carry it), with the placeholder's style while it shows its
/// placeholder and without it otherwise.
fn text_props(p: &Paragraph, off: usize, id: u32, placeholder: bool, doc_has_placeholder_style: bool) -> CharProps {
    let mut props = if off < p.len() { p.props_of_char(off).clone() } else { p.props_at(off).clone() };
    match props.sdt.iter().position(|w| w.id == id) {
        Some(at) => props.sdt.truncate(at + 1),
        None => {
            props.sdt.clear();
            props.control = None;
        }
    }
    if placeholder {
        if doc_has_placeholder_style {
            props.style = Some("PlaceholderText".into());
        }
    } else if props.style.as_deref() == Some("PlaceholderText") {
        props.style = None;
    }
    props
}

/// A picture of `width` × `height` pixels fitted into a `w` × `h` frame, or at its own size
/// (96 pixels to the inch) at most `max_w` wide.
fn fitted(width: u32, height: u32, frame: Option<(f32, f32)>, max_w: f32) -> (f32, f32) {
    let (pw, ph) = (width.max(1) as f32, height.max(1) as f32);
    match frame {
        Some((w, h)) if w > 0.0 && h > 0.0 => {
            let k = (w / pw).min(h / ph);
            (pw * k, ph * k)
        }
        _ => {
            let (w, h) = (pw * 0.75, ph * 0.75);
            if w > max_w { (max_w, h * max_w / w) } else { (w, h) }
        }
    }
}

fn picture_ext(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some([0xFF, 0xD8, ..]) => "jpeg",
        Some([b'G', b'I', b'F', _]) => "gif",
        Some([b'R', b'I', b'F', b'F']) => "webp",
        Some([b'B', b'M', ..]) => "bmp",
        _ => "png",
    }
}

fn new_picture(media: String, w: f32, h: f32) -> InlineObject {
    InlineObject::Image {
        stroke: Default::default(),
        effects: Default::default(),
        geometry: kition_doc_doc::drawing::rect(),
        media,
        w,
        h,
        alt: String::new(),
        float: Default::default(),
        crop: kition_doc_doc::drawing::NO_CROP,
        ole: None,
        adjust: Default::default(),
        uid: 0,
    }
}

/// The first picture in `p`'s bytes `a..b`, by its offset.
fn picture_in(p: &Paragraph, a: usize, b: usize) -> Option<usize> {
    p.object_offsets().into_iter().find(|off| *off >= a && *off < b && matches!(p.object_at(*off), Some(InlineObject::Image { .. })))
}

/// Replaces bytes `a..b` of the paragraph at `path` with `content`, keeping its mark.
fn replace_runs(
    doc: &mut Document,
    story: StoryRef,
    path: &Path,
    (a, b): (usize, usize),
    id: u32,
    content: &Content,
    placeholder: bool,
) -> Result<(), CmdError> {
    let styled = doc.styles.get("PlaceholderText").is_some();
    let max_w = doc.sections().first().map(|(_, sp)| sp.text_width()).unwrap_or(468.0);
    let media = match content {
        Content::Picture { bytes, .. } => Some(doc.add_media(bytes.to_vec(), picture_ext(bytes))),
        Content::Text(_) => None,
    };
    let p = doc.para_mut(story, path)?;
    let props = text_props(p, a, id, placeholder, styled);
    let mark = p.mark.clone();
    match (content, media) {
        (Content::Picture { width, height, .. }, Some(key)) => {
            if let Some(off) = picture_in(p, a, b)
                && let Some(InlineObject::Image { media, w, h, crop, .. }) = p.object_at_mut(off)
            {
                let (nw, nh) = fitted(*width, *height, Some((*w, *h)), max_w);
                *media = key;
                *w = nw;
                *h = nh;
                *crop = kition_doc_doc::drawing::NO_CROP;
            } else {
                let (w, h) = fitted(*width, *height, None, max_w);
                p.delete(a, b)?;
                p.insert_object(a, new_picture(key, w, h), &props)?;
            }
        }
        (Content::Text(t), _) => {
            p.delete(a, b)?;
            p.insert_text(a, t, &props)?;
        }
        (Content::Picture { .. }, None) => {}
    }
    p.mark = mark;
    p.touch();
    Ok(())
}

/// Gives control `change.id` its content and properties: its runs or blocks replaced, the
/// properties of every copy of its wrapper updated.
pub fn apply(doc: &mut Document, change: &Change) -> Result<(), CmdError> {
    let c = find(doc, change.id).ok_or_else(|| CmdError::Failed(format!("the content control {} is not in the document any more", change.id)))?;
    match &c.place {
        Place::Runs { story, path, start, end } => replace_runs(doc, *story, path, (*start, *end), c.id, &change.content, change.placeholder)?,
        Place::Blocks { story, first, count } => replace_blocks(doc, *story, first, *count, c.id, &change.content, change.placeholder)?,
    }
    update_wrappers(doc, change.id, &|cc| {
        cc.showing_placeholder = change.placeholder;
        if let Some(on) = change.checked {
            cc.checked = on;
        }
        if let Some(date) = &change.date {
            cc.date.clone_from(date);
        }
    });
    Ok(())
}

/// Replaces the `count` blocks from `first` (a block control's content) with `content`: its
/// first paragraph keeps its properties and takes the first line, each other line a paragraph of
/// its own after it.
fn replace_blocks(
    doc: &mut Document,
    story: StoryRef,
    first: &Path,
    count: usize,
    id: u32,
    content: &Content,
    placeholder: bool,
) -> Result<(), CmdError> {
    // A control that starts with a table gets a paragraph before it to hold the text.
    if let Some(Block::Table(t)) = doc.block(story, first) {
        let mut p = Paragraph::new();
        p.wrap = t.wrap.iter().take(t.wrap.iter().position(|w| w.id == id).map_or(t.wrap.len(), |i| i + 1)).cloned().collect();
        doc.insert_block(story, first, Block::Para(p))?;
        return replace_blocks(doc, story, first, count + 1, id, content, placeholder);
    }
    // The other blocks go; a section break among them stays, on the last paragraph.
    let mut section = None;
    for k in (1..count).rev() {
        let path = first.with_last(first.last() + k);
        if let Block::Para(p) = doc.remove_block(story, &path)? {
            section = section.or(p.section);
        }
    }
    let len = doc.para(story, first).map_or(0, Paragraph::len);
    let lines: Vec<String> = match content {
        Content::Text(t) => t.split('\n').map(str::to_owned).collect(),
        Content::Picture { .. } => vec![String::new()],
    };
    let line0 = lines.first().cloned().unwrap_or_default();
    match content {
        Content::Picture { .. } => replace_runs(doc, story, first, (0, len), id, content, placeholder)?,
        Content::Text(_) => replace_runs(doc, story, first, (0, len), id, &Content::Text(line0), placeholder)?,
    }
    if section.is_some()
        && let Ok(p) = doc.para_mut(story, first)
    {
        p.section = section;
    }
    let mut at = Pos::new(story, first.clone(), doc.para(story, first).map_or(0, Paragraph::len));
    let props = doc.para(story, first).map(|p| text_props(p, 0, id, placeholder, false)).unwrap_or_default();
    for line in lines.iter().skip(1) {
        at = doc.split_paragraph(&at)?;
        at = doc.insert_text(&at, line, &props)?;
    }
    Ok(())
}

/// Whether `block` holds wrapper `id` anywhere (its own, its runs', its cells').
fn holds(block: &Block, id: u32) -> bool {
    match block {
        Block::Para(p) => p.wrap.iter().any(|w| w.id == id) || p.runs.iter().any(|r| r.props.sdt.iter().any(|w| w.id == id)),
        Block::Table(t) => t.wrap.iter().any(|w| w.id == id) || t.rows.iter().flat_map(|r| &r.cells).any(|c| c.blocks.iter().any(|b| holds(b, id))),
    }
}

/// Applies `f` to every block (paragraphs and tables, in cells too) holding wrapper `id`.
fn each_holder(doc: &mut Document, id: u32, f: &mut dyn FnMut(&mut Block)) {
    fn walk(blocks: &mut Blocks, id: u32, f: &mut dyn FnMut(&mut Block), depth: usize) {
        for b in blocks.iter_mut() {
            if depth > 16 || !holds(b, id) {
                continue;
            }
            let block = Arc::make_mut(b);
            f(block);
            if let Block::Table(t) = block {
                for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    walk(&mut cell.blocks, id, f, depth + 1);
                }
            }
        }
    }
    walk(&mut doc.body, id, f, 0);
    for part in doc.parts.values_mut() {
        walk(&mut part.blocks, id, f, 0);
    }
}

/// Applies `f` to the properties of every copy of wrapper `id`.
pub fn update_wrappers(doc: &mut Document, id: u32, f: &dyn Fn(&mut ContentControl)) {
    let mut each = |w: &mut Wrapper| {
        if w.id == id
            && let Some(cc) = w.content_control.as_mut()
        {
            f(cc);
        }
    };
    each_holder(doc, id, &mut |b| match b {
        Block::Para(p) => {
            p.wrap.iter_mut().for_each(&mut each);
            p.runs.iter_mut().flat_map(|r| r.props.sdt.iter_mut()).for_each(&mut each);
            p.touch();
        }
        Block::Table(t) => t.wrap.iter_mut().for_each(&mut each),
    });
}

/// Takes wrapper `id` away: its content stays, no longer in the control.
fn unwrap(doc: &mut Document, id: u32) {
    each_holder(doc, id, &mut |b| match b {
        Block::Para(p) => {
            p.wrap.retain(|w| w.id != id);
            for r in &mut p.runs {
                if r.props.sdt.iter().any(|w| w.id == id) {
                    r.props.sdt.retain(|w| w.id != id);
                    if !r.props.sdt.iter().any(|w| w.content_control.is_some()) {
                        r.props.control = None;
                    }
                }
            }
            p.normalize();
            p.touch();
        }
        Block::Table(t) => t.wrap.retain(|w| w.id != id),
    });
}

/// Deletes control `id` with its content.
fn delete_control(doc: &mut Document, id: u32) -> Result<(), CmdError> {
    let Some(c) = find(doc, id) else { return Ok(()) };
    match &c.place {
        Place::Runs { story, path, start, end } => {
            let p = doc.para_mut(*story, path)?;
            let mark = p.mark.clone();
            p.delete(*start, *end)?;
            p.mark = mark;
        }
        Place::Blocks { story, first, count } => {
            for k in (0..*count).rev() {
                doc.remove_block(*story, &first.with_last(first.last() + k))?;
            }
        }
    }
    Ok(())
}

/// The field `name` names, or why there is none.
fn named_field(doc: &Document, command: &str, v: &Value) -> Result<Field, CmdError> {
    let name = v
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::Params(format!("{command}: `field` is required, a field's name as form.listFields reads it")))?;
    fields(doc)
        .into_iter()
        .find(|f| f.name == name)
        .ok_or_else(|| CmdError::Failed(format!("{command}: there is no field named {name:?} (see form.listFields)")))
}

/// List items as `options` gives them: each `{value, label}`.
fn options_param(command: &str, v: &Value) -> Result<Option<Vec<ControlOption>>, CmdError> {
    let Some(list) = v.get("options").filter(|o| !o.is_null()) else { return Ok(None) };
    let bad = || CmdError::Params(format!("{command}: `options` is a list of {{\"value\", \"label\"}}"));
    let list = list.as_array().ok_or_else(bad)?;
    list.iter()
        .map(|item| {
            let o = item.as_object().ok_or_else(bad)?;
            if o.keys().any(|k| k != "value" && k != "label") {
                return Err(CmdError::Params(format!("{command}: an option has value and label only")));
            }
            match (o.get("value").and_then(Value::as_str), o.get("label").and_then(Value::as_str)) {
                (Some(value), Some(label)) => Ok(ControlOption { value: value.to_owned(), label: label.to_owned() }),
                _ => Err(CmdError::Params(format!("{command}: each option has a value and a label (strings)"))),
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn opt_str<'a>(command: &str, v: &'a Value, key: &str) -> Result<Option<&'a str>, CmdError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) => Ok(Some(t)),
        Some(other) => Err(CmdError::Params(format!("{command}: `{key}` is a string, got {other}"))),
    }
}

fn opt_bool(command: &str, v: &Value, key: &str) -> Result<Option<bool>, CmdError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(CmdError::Params(format!("{command}: `{key}` is true or false, got {other}"))),
    }
}

/// The kinds `form.addField` makes.
const ADD_KINDS: &str = "text, richText, checkbox, comboBox, listBox, date, image";

fn add_kind(word: &str) -> Option<ControlKind> {
    Some(match word {
        "text" => ControlKind::Text,
        "richText" => ControlKind::RichText,
        "checkbox" => ControlKind::Checkbox,
        "comboBox" => ControlKind::ComboBox,
        "listBox" => ControlKind::ListBox,
        "date" => ControlKind::Date,
        "image" => ControlKind::Image,
        _ => return None,
    })
}

/// The properties `form.addField` and `form.setProps` take, written into `cc`.
fn set_props(command: &str, v: &Value, cc: &mut ContentControl) -> Result<(), CmdError> {
    if let Some(name) = opt_str(command, v, "name")? {
        if name.is_empty() {
            return Err(CmdError::Params(format!("{command}: `name` is a field's name, not empty")));
        }
        cc.name = Some(name.to_owned());
    }
    if let Some(label) = opt_str(command, v, "label")? {
        cc.label = (!label.is_empty()).then(|| label.to_owned());
    }
    if let Some(b) = opt_bool(command, v, "locked")? {
        cc.locked = b;
    }
    if let Some(b) = opt_bool(command, v, "readOnly")? {
        cc.read_only = b;
    }
    if let Some(b) = opt_bool(command, v, "multiline")? {
        if cc.kind != ControlKind::Text {
            return Err(CmdError::Params(format!("{command}: `multiline` is for a text field")));
        }
        cc.multiline = b;
    }
    if let Some(options) = options_param(command, v)? {
        if !matches!(cc.kind, ControlKind::ComboBox | ControlKind::ListBox) {
            return Err(CmdError::Params(format!("{command}: `options` is for a comboBox or listBox field")));
        }
        cc.options = options;
    }
    if let Some(format) = opt_str(command, v, "dateFormat")? {
        if cc.kind != ControlKind::Date {
            return Err(CmdError::Params(format!("{command}: `dateFormat` is for a date field")));
        }
        cc.date_format = (!format.is_empty()).then(|| format.to_owned());
    }
    Ok(())
}

/// The largest wrapper id in the document.
fn last_wrapper_id(doc: &Document) -> u32 {
    fn walk(blocks: &Blocks, top: &mut u32, depth: usize) {
        for b in blocks {
            match &**b {
                Block::Para(p) => {
                    for w in p.wrap.iter().chain(p.runs.iter().flat_map(|r| &r.props.sdt)) {
                        *top = (*top).max(w.id);
                    }
                }
                Block::Table(t) => {
                    for w in &t.wrap {
                        *top = (*top).max(w.id);
                    }
                    if depth < 16 {
                        for cell in t.rows.iter().flat_map(|r| &r.cells) {
                            walk(&cell.blocks, top, depth + 1);
                        }
                    }
                }
            }
        }
    }
    let mut top = 0;
    walk(&doc.body, &mut top, 0);
    for part in doc.parts.values() {
        walk(&part.blocks, &mut top, 0);
    }
    top
}

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordml";

/// `form.addField`: a content control around the selection (in one paragraph), or around the
/// selected paragraphs (rich text only), or at the caret with its placeholder.
fn add_field(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "form.addField";
    let word = v.get("kind").and_then(Value::as_str).ok_or_else(|| CmdError::Params(format!("{CMD}: `kind` is required, one of {ADD_KINDS}")))?;
    let kind = add_kind(word).ok_or_else(|| CmdError::Params(format!("{CMD}: unknown field kind {word:?}; use one of {ADD_KINDS}")))?;
    let mut cc = ContentControl { kind, ..ContentControl::default() };
    set_props(CMD, v, &mut cc)?;
    if opt_str(CMD, v, "name")?.is_none() {
        // The first free name of its kind: Text1, Checkbox1, …
        let taken: Vec<String> = fields(&s.doc).into_iter().map(|f| f.name).collect();
        let stem = match kind {
            ControlKind::Text | ControlKind::RichText => "Text",
            ControlKind::Checkbox => "Checkbox",
            ControlKind::ComboBox => "ComboBox",
            ControlKind::ListBox => "ListBox",
            ControlKind::Date => "Date",
            _ => "Image",
        };
        cc.name = (1..).map(|n| format!("{stem}{n}")).find(|n| !taken.contains(n));
    }
    if let Some(on) = opt_bool(CMD, v, "checked")? {
        if kind != ControlKind::Checkbox {
            return Err(CmdError::Params(format!("{CMD}: `checked` is for a checkbox field")));
        }
        cc.checked = on;
    }
    let id = last_wrapper_id(&s.doc).saturating_add(1);
    let namespaces = if kind == ControlKind::Checkbox { format!(" xmlns:w14=\"{W14_NS}\"") } else { String::new() };
    let xml = format!("<w:sdt xmlns:w=\"{W_NS}\"{namespaces}><w:sdtPr><w:id w:val=\"{}\"/></w:sdtPr></w:sdt>", 0x4B00_0000u32.saturating_add(id));
    let (a, b) = s.sel.ordered();
    if a.story != b.story {
        return Err(CmdError::Params(format!("{CMD}: select within one story")));
    }
    let name = cc.name.clone();
    if a.path != b.path {
        // Around whole paragraphs side by side in one block list.
        if kind != ControlKind::RichText {
            return Err(CmdError::Params(format!(
                "{CMD}: a {word} field goes in one paragraph; select within one paragraph, or make it richText to take several"
            )));
        }
        let paths = s.doc.paths_between(&a, &b);
        let depth = a.path.0.len();
        let same_list = paths.iter().all(|p| p.0.len() == depth && p.0.get(..depth - 1) == a.path.0.get(..depth - 1));
        let side_by_side = paths.windows(2).all(|w| w.get(1).map(Path::last) == w.first().map(|p| p.last() + 1));
        if !same_list || !side_by_side {
            return Err(CmdError::Params(format!("{CMD}: select paragraphs side by side in one place (no table between them)")));
        }
        let wrapper = Wrapper { id, xml, content_control: Some(Box::new(cc)) };
        for path in &paths {
            s.doc.para_mut(a.story, path)?.wrap.push(wrapper.clone());
        }
        return Ok(json!({ "field": name }));
    }
    let wrapper = Wrapper { id, xml, content_control: Some(Box::new(cc.clone())) };
    let p = s.doc.para_mut(a.story, &a.path)?;
    let (start, mut end) = (a.off, b.off);
    if start == end {
        // At the caret: its placeholder (a check box its symbol).
        let mut props = p.props_at(start).clone();
        props.link = None;
        // Inside the controls on both sides of the caret only (not one it is just after).
        let after: Vec<u32> = if start < p.len() { p.props_of_char(start).sdt.iter().map(|w| w.id).collect() } else { Vec::new() };
        props.sdt.retain(|w| after.contains(&w.id));
        if props.sdt.is_empty() {
            props.control = None;
        }
        let (text, placeholder) = match kind {
            ControlKind::Checkbox => (check_symbol(&wrapper.xml, cc.checked).to_string(), false),
            _ => (placeholder_text(kind).to_owned(), true),
        };
        let n = p.insert_text(start, &text, &props)?;
        end = start + n;
        if placeholder {
            cc.showing_placeholder = true;
        }
    }
    let wrapper = Wrapper { content_control: Some(Box::new(cc)), ..wrapper };
    let w = wrapper.clone();
    p.format(start, end, &move |props: &mut CharProps| props.sdt.push(w.clone()))?;
    s.sel = Selection { anchor: Pos::new(a.story, a.path.clone(), start), focus: Pos::new(a.story, a.path.clone(), end) };
    Ok(json!({ "field": name }))
}

/// `form.setProps`: changes every control of a field.
fn set_field_props(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "form.setProps";
    let f = named_field(&s.doc, CMD, v)?;
    let mut probe = f.first().map(|c| c.control.clone()).unwrap_or_default();
    set_props(CMD, v, &mut probe)?;
    if let Some(name) = opt_str(CMD, v, "name")?
        && name != f.name
        && fields(&s.doc).iter().any(|g| g.name == name && g.kind() != f.kind())
    {
        return Err(CmdError::Failed(format!(
            "{CMD}: a {} field is named {name:?} already",
            kind_word(fields(&s.doc).iter().find(|g| g.name == name).map_or(ControlKind::Text, Field::kind)).unwrap_or("other")
        )));
    }
    let mut error = None;
    for c in &f.controls {
        let mut cc = c.control.clone();
        if let Err(e) = set_props(CMD, v, &mut cc) {
            error = Some(e);
            break;
        }
        update_wrappers(&mut s.doc, c.id, &|target| *target = cc.clone());
    }
    if let Some(e) = error {
        return Err(e);
    }
    Ok(json!({ "field": probe.name }))
}

/// Refuses a field one of whose controls cannot be deleted.
fn deletable(command: &str, f: &Field) -> Result<(), CmdError> {
    if f.locked() {
        return Err(CmdError::Failed(format!(
            "{command}: the field {:?} is locked: its control cannot be deleted (form.setProps locked: false first)",
            f.name
        )));
    }
    Ok(())
}

/// `form.deleteField`: the field's controls and their content go.
fn delete_field(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "form.deleteField";
    let f = named_field(&s.doc, CMD, v)?;
    deletable(CMD, &f)?;
    for c in f.controls.iter().rev() {
        delete_control(&mut s.doc, c.id)?;
    }
    Ok(json!({ "field": f.name }))
}

/// `form.removeField`: the field's controls go; their content stays as text.
fn remove_field(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "form.removeField";
    let f = named_field(&s.doc, CMD, v)?;
    deletable(CMD, &f)?;
    for c in &f.controls {
        unwrap(&mut s.doc, c.id);
    }
    Ok(json!({ "field": f.name }))
}

/// `form.fill { values }`: each value written into the field its key names exactly, in every
/// control of that name, all in one undo step, and the receipt.
fn fill(s: &mut Session, v: &Value) -> CmdResult {
    let values = values_param(v)?.clone();
    let (changes, receipt) = plan(s, &values);
    for change in &changes {
        apply(&mut s.doc, change)?;
    }
    Ok(receipt.to_json())
}

/// `form.reset { fields? }`: the fields (all, or those named) back to no value.
fn reset(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "form.reset";
    let all = fields(&s.doc);
    let names: Option<Vec<String>> = match v.get("fields").filter(|f| !f.is_null()) {
        None => None,
        Some(Value::Array(list)) => Some(
            list.iter()
                .map(|n| n.as_str().map(str::to_owned).ok_or_else(|| CmdError::Params(format!("{CMD}: `fields` is a list of field names"))))
                .collect::<Result<_, _>>()?,
        ),
        Some(_) => return Err(CmdError::Params(format!("{CMD}: `fields` is a list of field names"))),
    };
    if let Some(unknown) = names.iter().flatten().find(|n| !all.iter().any(|f| &f.name == *n)) {
        return Err(CmdError::Failed(format!("{CMD}: there is no field named {unknown:?} (see form.listFields)")));
    }
    let mut done = Vec::new();
    for f in all.iter().filter(|f| names.as_ref().is_none_or(|n| n.contains(&f.name))) {
        if f.read_only() {
            continue;
        }
        for c in &f.controls {
            let kind = c.control.kind;
            let change = if kind == ControlKind::Checkbox {
                Change {
                    id: c.id,
                    content: Content::Text(check_symbol(&c.xml, false).to_string()),
                    placeholder: false,
                    checked: Some(false),
                    date: None,
                }
            } else {
                Change {
                    id: c.id,
                    content: Content::Text(placeholder_text(kind).into()),
                    placeholder: true,
                    checked: None,
                    date: (kind == ControlKind::Date).then_some(None),
                }
            };
            apply(&mut s.doc, &change)?;
        }
        done.push(f.name.clone());
    }
    Ok(json!({ "fields": done }))
}

fn list_fields(s: &mut Session, _: &Value) -> CmdResult {
    let fields: Vec<Value> = fields(&s.doc).iter().map(|f| field_json(&s.doc, f)).collect();
    Ok(json!({ "count": fields.len(), "fields": fields }))
}

/// Whether a control is one whose content a person may change while the document is restricted
/// to filling in forms: a field that is not read-only.
fn editable(c: &Control) -> bool {
    c.control.kind.is_field() && !c.control.read_only
}

/// The document with the content of every control a person may fill in taken out (each control
/// left with one character), for telling an edit inside them from one elsewhere: the body and
/// the parts.
pub fn outside_fields(doc: &Document) -> (Blocks, std::collections::BTreeMap<u32, kition_doc_doc::Part>) {
    let mut d = Document { body: doc.body.clone(), parts: doc.parts.clone(), ..Document::new() };
    // The outermost ones (a control inside another is emptied with it), last first, so the
    // places before stay where they are.
    let mut order: Vec<Control> = Vec::new();
    for c in controls(&d).into_iter().filter(editable) {
        if !order.iter().any(|o| o.place.contains(&c.place)) {
            order.push(c);
        }
    }
    order.sort_by_key(|c| std::cmp::Reverse(c.place.key()));
    for c in &order {
        match &c.place {
            Place::Runs { story, path, start, end } => {
                if let Ok(p) = d.para_mut(*story, path) {
                    let props = CharProps { sdt: without_value(&p.props_of_char(*start).sdt, c.id), ..CharProps::default() };
                    let mark = p.mark.clone();
                    if p.delete(*start, *end).is_ok() {
                        let _ = p.insert_text(*start, "\u{FFFD}", &props);
                    }
                    p.mark = mark;
                }
            }
            Place::Blocks { story, first, count } => {
                let wrap = match d.block(*story, first) {
                    Some(Block::Para(p)) => p.wrap.clone(),
                    Some(Block::Table(t)) => t.wrap.clone(),
                    None => continue,
                };
                let wrap: Vec<Wrapper> = wrap.iter().take(wrap.iter().position(|w| w.id == c.id).map_or(wrap.len(), |i| i + 1)).cloned().collect();
                let wrap = without_value(&wrap, c.id);
                let Ok(list) = d.container_mut(*story, first) else { continue };
                let at = first.last();
                if at + count > list.len() {
                    continue;
                }
                let mut p = Paragraph::with_text("\u{FFFD}", CharProps::default());
                p.wrap = wrap;
                list.splice(at..at + count, [kition_doc_doc::para_block(p)]);
            }
        }
    }
    (d.body, d.parts)
}

/// `wrappers` with what control `id` holds of its value (the placeholder showing, a check box's
/// state, a date) cleared.
fn without_value(wrappers: &[Wrapper], id: u32) -> Vec<Wrapper> {
    let mut out = wrappers.to_vec();
    for w in out.iter_mut().filter(|w| w.id == id) {
        if let Some(cc) = w.content_control.as_mut() {
            cc.showing_placeholder = false;
            cc.checked = false;
            cc.date = None;
        }
    }
    out
}

fn story_key(story: StoryRef) -> (u8, u32) {
    match story {
        StoryRef::Body => (0, 0),
        StoryRef::Part(k) => (1, k),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("form.listFields", "Fields", "Developer › Controls", list_fields).pure(),
        CommandSpec::new("form.fill", "Fill In Fields", "Developer › Controls", fill)
            .params(r#"{"values": {name: value}}"#)
            .moves_only_when(takes_nothing),
        CommandSpec::new("form.reset", "Reset Fields", "Developer › Controls", reset).params(r#"{"fields"?: [string]}"#),
        CommandSpec::new("form.addField", "Add Field", "Developer › Controls", add_field).params(
            r#"{"kind": "text|richText|checkbox|comboBox|listBox|date|image", "name"?: string, "label"?: string, "options"?: [{"value": string, "label": string}], "multiline"?: bool, "dateFormat"?: string, "checked"?: bool, "locked"?: bool, "readOnly"?: bool}"#,
        ),
        CommandSpec::new("form.setProps", "Field Properties", "Developer › Controls", set_field_props).params(
            r#"{"field": string, "name"?: string, "label"?: string, "options"?: [{"value": string, "label": string}], "multiline"?: bool, "dateFormat"?: string, "locked"?: bool, "readOnly"?: bool}"#,
        ),
        CommandSpec::new("form.deleteField", "Delete Field", "Developer › Controls", delete_field).params(r#"{"field": string}"#),
        CommandSpec::new("form.removeField", "Remove Field", "Developer › Controls", remove_field).params(r#"{"field": string}"#),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn dates_show_in_their_picture() {
        let d = (2026, 12, 18);
        assert_eq!(format_date(d, Some("yyyy-MM-dd")), "2026-12-18");
        assert_eq!(format_date(d, Some("d MMMM yyyy")), "18 December 2026");
        assert_eq!(format_date(d, Some("dddd, MMM d, yy")), "Friday, Dec 18, 26");
        assert_eq!(format_date(d, Some("M/d/yyyy")), "12/18/2026");
        assert_eq!(format_date(d, Some("yyyy'年'M'月'd'日'")), "2026年12月18日");
        assert_eq!(format_date(d, None), "2026-12-18");
        assert_eq!(iso_date("2026-02-29"), None);
        assert_eq!(iso_date("2028-02-29"), Some((2028, 2, 29)));
        assert_eq!(iso_date("2026-12-1"), None);
    }

    #[test]
    fn a_check_box_shows_its_own_symbols() {
        let xml = r#"<w:sdt><w:sdtPr><w14:checkbox><w14:checked/><w14:checkedState w14:val="2611" w14:font="X"/><w14:uncheckedState w14:val="25A1" w14:font="X"/></w14:checkbox></w:sdtPr></w:sdt>"#;
        assert_eq!(check_symbol(xml, true), '\u{2611}');
        assert_eq!(check_symbol(xml, false), '\u{25A1}');
        assert_eq!(check_symbol("<w:sdt/>", true), '\u{2612}');
    }
}
