//! Mailings tab: mail merge (recipients from CSV/JSON, merge fields, preview, finish), envelopes
//! and labels.

mod beside;
mod formats;

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::{Align, CharProps};
use kition_doc_doc::section::SectionProps;
use kition_doc_doc::{Block, Document, Paragraph, Pos, StoryRef, Table, para_block};
use serde_json::{Value, json};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// The mail-merge data source and preview state (lives in the session, not the document).
#[derive(Clone, Debug, Default)]
pub struct MergeState {
    pub kind: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub preview: bool,
    pub record: usize,
    pub highlight: bool,
}

fn has_recipients(s: &Session) -> Option<&'static str> {
    if s.merge.rows.is_empty() { Some("select recipients first") } else { None }
}

/// Edit Recipient List needs a list to edit (fields, even with no entries yet).
fn has_list(s: &Session) -> Option<&'static str> {
    if s.merge.headers.is_empty() && s.merge.rows.is_empty() { Some("select recipients first") } else { None }
}

/// The kinds of document Start Mail Merge makes. `normal` is an ordinary document again; only
/// `directory` changes how Finish & Merge joins the records (no page break between them).
pub const MERGE_KINDS: [&str; 6] = ["letters", "emails", "envelopes", "labels", "directory", "normal"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("mailMerge.start", "Start Mail Merge", "Mailings › Start Mail Merge", |s, v| {
            let kind = p::str(v, "kind").unwrap_or("letters").trim().to_ascii_lowercase();
            if !MERGE_KINDS.contains(&kind.as_str()) {
                return Err(CmdError::Params(format!("`kind` must be one of {}", MERGE_KINDS.join(", "))));
            }
            s.merge.kind = kind;
            Ok(json!({"kind": s.merge.kind}))
        })
        .params(r#"{"kind": "letters|emails|envelopes|labels|directory|normal"}"#)
        .pure(),
        CommandSpec::new("mailMerge.recipients", "Select Recipients", "Mailings › Start Mail Merge", recipients)
            .params(r#"{"csv"?: string, "path"?: string, "rows"?: [{field: value}] | [[value]], "fields"?: [string] (column order; required with array rows)}"#)
            .pure(),
        CommandSpec::new("mailMerge.editRecipients", "Edit Recipient List", "Mailings › Start Mail Merge", |s, v| {
            if v.get("rows").and_then(Value::as_array).is_some() {
                return recipients(s, v);
            }
            Ok(json!({"headers": s.merge.headers, "rows": s.merge.rows}))
        })
        .params(r#"{"rows"?: [{field: value}] | [[value]], "fields"?: [string]}"#)
        .when(has_list)
        .pure(),
        CommandSpec::new("mailMerge.insertField", "Insert Merge Field", "Mailings › Write & Insert Fields", |s, v| {
            let f = p::req_str(v, "field")?.to_string();
            insert_field(s, &format!("MERGEFIELD {}", quote(&f)), &format!("«{f}»"))
        })
        .params(r#"{"field": string}"#),
        CommandSpec::new("mailMerge.addressBlock", "Address Block", "Mailings › Write & Insert Fields", |s, _| {
            insert_field(s, "ADDRESSBLOCK", "«AddressBlock»")
        }),
        CommandSpec::new("mailMerge.greetingLine", "Greeting Line", "Mailings › Write & Insert Fields", |s, _| {
            insert_field(s, "GREETINGLINE", "«GreetingLine»")
        }),
        CommandSpec::new("mailMerge.rules", "Rules", "Mailings › Write & Insert Fields", |s, v| {
            let rule = p::str(v, "rule").unwrap_or("NEXT").trim().to_ascii_uppercase();
            let instr = match rule.as_str() {
                "IF" | "SKIPIF" => {
                    let field = quote(p::str(v, "field").unwrap_or("Field"));
                    let arg = |key| quoted(p::str(v, key).unwrap_or(""));
                    let mut code = format!("{rule} {{ MERGEFIELD {field} }} = {}", arg("value"));
                    if rule == "IF" {
                        code.push_str(&format!(" {} {}", arg("then"), arg("else")));
                    }
                    code
                }
                "NEXT" | "MERGEREC" => rule,
                _ => return Err(CmdError::Params(format!("mailMerge.rules: `rule` is IF, SKIPIF, NEXT or MERGEREC; got `{rule}`"))),
            };
            insert_field(s, &instr, "")
        })
        .params(r#"{"rule": "IF|SKIPIF|NEXT|MERGEREC", "field"?, "value"?, "then"?, "else"?}"#),
        CommandSpec::new("mailMerge.matchFields", "Match Fields", "Mailings › Write & Insert Fields", |s, _| {
            Ok(json!({"fields": s.merge.headers, "address": address_map(&s.merge.headers)}))
        })
        .pure(),
        CommandSpec::new("mailMerge.highlightFields", "Highlight Merge Fields", "Mailings › Write & Insert Fields", |s, v| {
            s.merge.highlight = p::bool(v, "value").unwrap_or(!s.merge.highlight);
            Ok(json!({"value": s.merge.highlight}))
        })
        .pure(),
        CommandSpec::new("mailMerge.preview", "Preview Results", "Mailings › Preview Results", |s, v| {
            s.merge.preview = p::bool(v, "value").unwrap_or(!s.merge.preview);
            refresh(s);
            Ok(json!({"preview": s.merge.preview, "record": s.merge.record + 1}))
        })
        .when(has_recipients),
        CommandSpec::new("mailMerge.next", "Next Record", "Mailings › Preview Results", |s, _| step(s, 1)).when(has_recipients),
        CommandSpec::new("mailMerge.previous", "Previous Record", "Mailings › Preview Results", |s, _| step(s, -1)).when(has_recipients),
        CommandSpec::new("mailMerge.findRecipient", "Find Recipient", "Mailings › Preview Results", |s, v| {
            let q = p::req_str(v, "text")?.to_lowercase();
            let idx = s
                .merge
                .rows
                .iter()
                .position(|r| r.iter().any(|c| c.to_lowercase().contains(&q)))
                .ok_or_else(|| CmdError::Failed("no matching recipient".into()))?;
            s.merge.record = idx;
            s.merge.preview = true;
            refresh(s);
            Ok(json!({"record": idx + 1}))
        })
        .when(has_recipients),
        CommandSpec::new("mailMerge.checkErrors", "Check for Errors", "Mailings › Finish", |s, _| {
            let mut missing = Vec::new();
            for f in merge_fields(&s.doc) {
                if !s.merge.headers.iter().any(|h| h.eq_ignore_ascii_case(&f)) {
                    missing.push(f);
                }
            }
            let mut answer = json!({"ok": missing.is_empty(), "unknownFields": missing, "records": s.merge.rows.len()});
            // Whom a SKIPIF rule leaves out is not worked out here: then the values are only compared by the merge.
            let known = rules(s).is_ok_and(|rules| !rules.values().any(|rule| rule.skip));
            let rows: Vec<usize> = (0..s.merge.rows.len()).filter(|_| known).collect();
            if !s.merge.rows.is_empty()
                && let Err(refused) = beside::check(s, &rows)
            {
                (answer["ok"], answer["reason"]) = (json!(false), json!(refused.to_string()));
            }
            Ok(answer)
        })
        .pure(),
        CommandSpec::new("mailMerge.finish", "Finish & Merge", "Mailings › Finish", finish)
            .params(r#"{"path"?: string (save the merged document), "from"?: n, "to"?: n}"#)
            .when(has_recipients),
        CommandSpec::new("mailMerge.envelopes", "Envelopes", "Mailings › Create", envelopes)
            .params(r#"{"delivery": string, "return"?: string, "size"?: "envelope10|envelopeDl" (as page.size names them; default envelope10)}"#),
        CommandSpec::new("mailMerge.labels", "Labels", "Mailings › Create", labels)
            .params(r#"{"text"?: string, "rows"?: n, "columns"?: n, "fromRecipients"?: bool}"#),
    ]
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn quote(f: &str) -> String {
    if f.is_empty() || f.contains(char::is_whitespace) || f.contains(['"', '\\', '{', '}']) { quoted(f) } else { f.to_string() }
}

fn insert_field(s: &mut Session, instr: &str, placeholder: &str) -> CmdResult {
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let end = s.doc.insert_object(
        &at,
        InlineObject::Field {
            instr: instr.to_string(),
            result: placeholder.to_string(),
            locked: false,
            code_runs: Vec::new(),
            code_fields: Vec::new(),
        },
        &props,
    )?;
    s.sel = Selection::caret(end);
    refresh(s);
    sel_result(s)
}

/// Parse CSV (RFC 4180-ish: quotes, doubled quotes, commas/semicolons/tabs).
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or("");
    let sep = [',', ';', '\t'].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut q = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    q = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == sep {
            row.push(std::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            if row.iter().any(|x| !x.is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            cell.push(c);
        }
        if rows.len() > 100_000 {
            break;
        }
    }
    row.push(cell);
    if row.iter().any(|x| !x.is_empty()) {
        rows.push(row);
    }
    rows
}

/// A recipient list in CSV, read up to a limit: what is past it is counted and not kept.
struct Csv {
    rows: Vec<Vec<String>>,
    /// How many rows the text has; an empty row is none.
    count: usize,
    /// How many columns its widest row has.
    columns: usize,
}

/// What separates the values of a CSV: the one of these its text up to the first line feed has the most of,
/// in quotes or not, the later one of two with as many. So a tab where it has none.
fn separator(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    [',', ';', '\t'].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap_or(',')
}

/// Reads `text` as [`parse_csv`] does, keeping the first `most_rows` rows and `most_columns` columns.
fn read_csv(text: &str, most_rows: usize, most_columns: usize) -> Csv {
    #[derive(Default)]
    struct Row {
        cells: Vec<String>,
        cell: String,
        width: usize,
        filled: bool,
    }
    let sep = separator(text);
    let mut csv = Csv { rows: Vec::new(), count: 0, columns: 0 };
    let mut row = Row::default();
    // A value past the limit says that its row has something, and takes no memory.
    let put = |csv: &Csv, row: &mut Row, c: char| {
        row.filled = true;
        if csv.count < most_rows && row.width < most_columns {
            row.cell.push(c);
        }
    };
    let end_cell = |csv: &Csv, row: &mut Row| {
        if csv.count < most_rows && row.width < most_columns {
            row.cells.push(std::mem::take(&mut row.cell));
        }
        row.width += 1;
    };
    let end_row = |csv: &mut Csv, row: &mut Row| {
        if row.filled {
            if csv.count < most_rows {
                csv.rows.push(std::mem::take(&mut row.cells));
            }
            csv.count += 1;
            csv.columns = csv.columns.max(row.width);
        }
        // A row that is not kept leaves its room to the next one.
        row.cells.clear();
        (row.width, row.filled) = (0, false);
    };
    let mut q = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    put(&csv, &mut row, '"');
                    chars.next();
                } else {
                    q = false;
                }
            } else {
                put(&csv, &mut row, c);
            }
        } else if c == '"' {
            q = true;
        } else if c == sep {
            end_cell(&csv, &mut row);
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            end_cell(&csv, &mut row);
            end_row(&mut csv, &mut row);
        } else {
            put(&csv, &mut row, c);
        }
    }
    end_cell(&csv, &mut row);
    end_row(&mut csv, &mut row);
    csv
}

/// Most records and fields a recipient list takes: a longer or a wider one is refused, as a letter
/// nobody gets is not told from one that was never asked for.
const MAX_RECORDS: usize = 100_000;
const MAX_FIELDS: usize = 1_000;

/// Refuses a list of `records` recipients with `fields` fields when it is past a limit.
fn list_fits(records: usize, fields: usize) -> Result<(), CmdError> {
    let (most, what, given) = match () {
        () if records > MAX_RECORDS => (MAX_RECORDS, "recipients", records),
        () if fields > MAX_FIELDS => (MAX_FIELDS, "fields", fields),
        () => return Ok(()),
    };
    Err(CmdError::Failed(format!("a recipient list takes at most {most} {what} and this one has {given}: nothing was taken from it")))
}

/// The refusal of a list that is too wide: `what` of it has or names too many fields.
fn too_wide(what: String) -> CmdError {
    CmdError::Failed(format!("a recipient list takes at most {MAX_FIELDS} fields and {what}: nothing was taken from it"))
}

/// Refuses a list whose `row` (the recipient's number, from 1) has a value past its `fields` fields.
fn row_fits(row: usize, values: usize, fields: usize) -> Result<(), CmdError> {
    if values <= fields {
        return Ok(());
    }
    Err(CmdError::Failed(format!(
        "recipient {row} has {values} values and the list names {fields} fields: name every field, or quote a value that holds the separator; nothing was taken from it"
    )))
}

fn cell(x: &Value) -> String {
    match x {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

/// Whether a value is empty as [`cell`] writes it, without writing it.
fn is_blank(x: &Value) -> bool {
    x.is_null() || x.as_str().is_some_and(str::is_empty)
}

/// A recipient table from `rows` (objects keyed by field, or arrays in `fields` order). Without
/// `fields`, the columns are the objects' keys.
fn table_from_rows(fields: Option<&Vec<Value>>, arr: &[Value]) -> Result<(Vec<String>, Vec<Vec<String>>), CmdError> {
    if fields.is_none() && arr.iter().any(Value::is_array) {
        return Err(CmdError::Params("`fields` is required when `rows` are arrays".into()));
    }
    // An array or an object is a recipient; anything else is passed over.
    let people = || arr.iter().filter(|row| row.is_array() || row.is_object());
    // Too many rows, too many names and a row too long are refused before anything is gathered from them.
    list_fits(people().count(), 0)?;
    if let Some(names) = fields.filter(|names| names.len() > MAX_FIELDS) {
        return Err(too_wide(format!("`fields` has {}", names.len())));
    }
    for (i, row) in people().enumerate() {
        let values = match row {
            Value::Array(cells) => cells.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        };
        if values > MAX_FIELDS {
            return Err(too_wide(format!("recipient {} has {values}", i + 1)));
        }
    }
    // The list is as wide as the fields it names with every other key its rows have, empty or not. The
    // names are borrowed until these fit, and gathered no further than the limit.
    let given: Vec<Cow<str>> = fields
        .into_iter()
        .flatten()
        .map(|h| match h {
            Value::String(name) => Cow::Borrowed(name.trim()),
            other => Cow::Owned(cell(other).trim().to_string()),
        })
        .collect();
    let mut known: HashSet<&str> = given.iter().map(|name| &**name).collect();
    let mut others: Vec<&str> = Vec::new();
    for key in arr.iter().filter_map(Value::as_object).flat_map(|o| o.keys()) {
        if known.insert(key) {
            others.push(key);
            if given.len() + others.len() > MAX_FIELDS {
                return Err(too_wide("this one names more".into()));
            }
        }
    }
    let headers: Vec<String> =
        if fields.is_some() { given.iter().map(|name| name.to_string()).collect() } else { others.iter().map(|key| key.to_string()).collect() };
    // A row may have more values than `fields` names: an array past them, an object by other keys. An
    // empty one says nothing, and is left out.
    let named: HashSet<&str> = headers.iter().map(String::as_str).collect();
    let widths: Vec<usize> = people()
        .map(|row| match row {
            Value::Array(cells) => cells.iter().rposition(|x| !is_blank(x)).map_or(0, |last| last + 1),
            Value::Object(o) => match o.iter().filter(|(key, x)| !named.contains(key.as_str()) && !is_blank(x)).count() {
                0 => 0,
                others => headers.len() + others,
            },
            _ => 0,
        })
        .collect();
    for (i, width) in widths.into_iter().enumerate() {
        row_fits(i + 1, width, headers.len())?;
    }
    let rows = arr
        .iter()
        .filter_map(|r| match r {
            Value::Array(cells) => Some((0..headers.len()).map(|i| cells.get(i).map(cell).unwrap_or_default()).collect()),
            Value::Object(o) => Some(headers.iter().map(|h| o.get(h).map(cell).unwrap_or_default()).collect()),
            _ => None,
        })
        .collect();
    Ok((headers, rows))
}

fn recipients(s: &mut Session, v: &Value) -> CmdResult {
    let (headers, rows) = if let Some(arr) = v.get("rows").and_then(Value::as_array) {
        table_from_rows(v.get("fields").and_then(Value::as_array), arr)?
    } else {
        let text = if let Some(c) = p::str(v, "csv") {
            Cow::Borrowed(c)
        } else if let Some(path) = p::str(v, "path") {
            // A data source resolves only through the host in a hosted session (KHP A29).
            let b = crate::disk::read_lent(path).map_err(CmdError::Failed)?;
            Cow::Owned(crate::io::decode_text(&b))
        } else {
            return Err(CmdError::Params("`csv`, `path` or `rows` required".into()));
        };
        // The first row names the fields.
        let Csv { rows: mut all, count, columns } = read_csv(&text, MAX_RECORDS + 1, MAX_FIELDS);
        if all.is_empty() {
            return Err(CmdError::Failed("the recipient list is empty".into()));
        }
        list_fits(count - 1, columns)?;
        let headers: Vec<String> = all.remove(0).into_iter().map(|h| h.trim().to_string()).collect();
        for (i, row) in all.iter_mut().enumerate() {
            row_fits(i + 1, row.iter().rposition(|x| !x.is_empty()).map_or(0, |last| last + 1), headers.len())?;
            row.truncate(headers.len());
        }
        (headers, all)
    };
    s.merge.headers = headers;
    s.merge.rows = rows;
    s.merge.record = 0;
    refresh(s);
    Ok(json!({"fields": s.merge.headers, "records": s.merge.rows.len()}))
}

fn step(s: &mut Session, d: i64) -> CmdResult {
    let n = s.merge.rows.len().max(1) as i64;
    s.merge.record = (s.merge.record as i64 + d).clamp(0, n - 1) as usize;
    s.merge.preview = true;
    refresh(s);
    Ok(json!({"record": s.merge.record + 1, "of": n}))
}

/// Field names used by MERGEFIELD fields in the document and its text boxes.
fn merge_fields(doc: &Document) -> Vec<String> {
    let mut v = Vec::new();
    let boxes = text_boxes_in(doc, &doc.body).into_iter().map(StoryRef::Part);
    for story in std::iter::once(StoryRef::Body).chain(boxes) {
        for path in doc.para_paths(story) {
            for o in doc.para(story, &path).into_iter().flat_map(|p| &p.objects) {
                if let InlineObject::Field { instr, .. } = o
                    && let Some(name) = mergefield_name(instr)
                    && !v.contains(&name)
                {
                    v.push(name);
                }
            }
        }
    }
    v
}

/// Whether the recipients have the column that field code `instr` names, when it names one.
fn has_column(s: &Session, instr: &str) -> bool {
    mergefield_name(instr).is_none_or(|name| s.merge.headers.iter().any(|h| h.eq_ignore_ascii_case(&name)))
}

fn mergefield_name(instr: &str) -> Option<String> {
    let (name, rest) = instr.trim().split_once(char::is_whitespace)?;
    if !name.eq_ignore_ascii_case("MERGEFIELD") {
        return None;
    }
    argument(rest.trim_start()).map(|(field, _)| field)
}

/// Read one field argument, leaving the next argument or switch untouched.
fn argument(input: &str) -> Option<(String, &str)> {
    let Some(text) = input.strip_prefix('"') else {
        let end = input.find(char::is_whitespace).unwrap_or(input.len());
        let token = &input[..end];
        return (!token.is_empty() && !token.contains(['"', '\\', '{', '}'])).then(|| (token.to_string(), input[end..].trim_start()));
    };
    let mut chars = text.chars();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' if chars.as_str().starts_with('"') => value.push(chars.next()?),
            '"' => return Some((value, chars.as_str().trim_start())),
            '\\' if chars.as_str().starts_with(['\\', '"']) => value.push(chars.next()?),
            _ => value.push(c),
        }
    }
    None
}

/// Which columns hold address parts.
fn address_map(headers: &[String]) -> Value {
    let find = |names: &[&str]| headers.iter().find(|h| names.iter().any(|n| h.replace([' ', '_'], "").eq_ignore_ascii_case(n))).cloned();
    json!({
        "firstName": find(&["FirstName", "First", "GivenName"]),
        "lastName": find(&["LastName", "Last", "Surname", "FamilyName"]),
        "company": find(&["Company", "Organization", "CompanyName"]),
        "address": find(&["Address", "AddressLine1", "Address1", "Street"]),
        "city": find(&["City", "Town"]),
        "state": find(&["State", "Province", "Region"]),
        "postal": find(&["PostalCode", "ZIP", "ZipCode", "Postcode"]),
        "country": find(&["Country"]),
        "title": find(&["Title", "CourtesyTitle"]),
    })
}

fn value(s: &Session, row: usize, field: &str) -> String {
    let Some(i) = s.merge.headers.iter().position(|h| h.eq_ignore_ascii_case(field)) else { return String::new() };
    s.merge.rows.get(row).and_then(|r| r.get(i)).cloned().unwrap_or_default()
}

fn address_block(s: &Session, row: usize) -> String {
    let m = address_map(&s.merge.headers);
    let g = |k: &str| m.get(k).and_then(Value::as_str).map(|f| value(s, row, f)).unwrap_or_default();
    let name = [g("title"), g("firstName"), g("lastName")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    let city_line = [g("city"), [g("state"), g("postal")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    [name, g("company"), g("address"), city_line, g("country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")
}

fn greeting(s: &Session, row: usize) -> String {
    let m = address_map(&s.merge.headers);
    let g = |k: &str| m.get(k).and_then(Value::as_str).map(|f| value(s, row, f)).unwrap_or_default();
    let name = [g("firstName"), g("lastName")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if name.is_empty() { "Dear Sir or Madam,".into() } else { format!("Dear {name},") }
}

/// Evaluate a merge-related field for a record (None = not a merge field).
fn eval(s: &Session, instr: &str, row: usize) -> Option<String> {
    let t = instr.trim();
    if let Some(n) = mergefield_name(t) {
        return Some(value(s, row, &n));
    }
    let name = t.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
    match name.as_str() {
        "ADDRESSBLOCK" => Some(address_block(s, row)),
        "GREETINGLINE" => Some(greeting(s, row)),
        "MERGEREC" => Some((row + 1).to_string()),
        "NEXT" => Some(String::new()),
        _ => None,
    }
}

// A zero byte cannot occur in XML. Keep the nested codes apart from literal
// text, including braces, and never parse a recipient's value as field code.
#[derive(Default, Eq, Hash, PartialEq)]
struct RuleText {
    text: String,
    fields: Vec<String>,
}

impl RuleText {
    fn read(instr: &str, inside: &[kition_doc_doc::para::CodeField]) -> Option<Self> {
        if instr.contains('\0') {
            return None;
        }
        let mut code = Self::default();
        let mut at = 0;
        for f in inside {
            code.text.push_str(instr.get(at..f.start)?);
            code.text.push('\0');
            code.fields.push(f.instr.trim().to_owned());
            at = f.start.checked_add(f.len)?;
        }
        code.text.push_str(instr.get(at..)?);
        Some(code)
    }

    fn argument(text: String, fields: &mut std::slice::Iter<'_, String>) -> Option<Self> {
        let count = text.matches('\0').count();
        let fields = fields.take(count).cloned().collect::<Vec<_>>();
        (fields.len() == count).then_some(Self { text, fields })
    }

    fn value<'a>(&'a self, s: &Session, row: usize) -> std::borrow::Cow<'a, str> {
        if self.fields.is_empty() {
            return self.text.as_str().into();
        }
        let mut pieces = self.text.split('\0');
        let mut out = pieces.next().unwrap_or_default().to_owned();
        for (field, tail) in self.fields.iter().zip(pieces) {
            // Every field was checked before selecting recipients.
            out.push_str(&eval(s, field, row).unwrap_or_default());
            out.push_str(tail);
        }
        out.into()
    }
}

fn column(headers: &[String], name: &str) -> Option<usize> {
    let mut columns = headers.iter().enumerate().filter(|(_, h)| h.eq_ignore_ascii_case(name));
    let (index, _) = columns.next()?;
    (columns.next().is_none() && !name.is_empty()).then_some(index)
}

fn can_evaluate(headers: &[String], field: &str) -> bool {
    let (kind, args) = field.split_once(char::is_whitespace).unwrap_or((field, ""));
    match kind.to_ascii_uppercase().as_str() {
        "MERGEFIELD" => argument(args.trim_start()).is_some_and(|(name, tail)| column(headers, &name).is_some() && format_switch(tail)),
        "MERGEREC" | "ADDRESSBLOCK" | "GREETINGLINE" => format_switch(args),
        _ => false,
    }
}

struct Operand {
    column: Option<usize>,
    literal: RuleText,
}

impl Operand {
    fn value<'a>(&'a self, s: &'a Session, row: usize) -> std::borrow::Cow<'a, str> {
        match self.column {
            Some(i) => s.merge.rows[row].get(i).map(String::as_str).unwrap_or_default().into(),
            None => self.literal.value(s, row),
        }
    }
}

struct Condition {
    left: Operand,
    compare: fn(Ordering) -> bool,
    right: Operand,
    skip: bool,
    yes: RuleText,
    no: RuleText,
}

fn format_switch(rest: &str) -> bool {
    rest.is_empty() || rest.trim().eq_ignore_ascii_case(r"\* MERGEFORMAT")
}

/// Only an unquoted brace starts a field written as code. Quoted text may
/// contain real nested fields, which have their own positions in the file.
fn operand<'a>(headers: &[String], input: &'a str, fields: &mut std::slice::Iter<'_, String>) -> Option<(Operand, &'a str)> {
    let Some(field) = input.strip_prefix('{') else {
        if input.starts_with(['<', '>', '=']) {
            return None;
        }
        let (text, rest) = argument(input)?;
        return Some((Operand { column: None, literal: RuleText::argument(text, fields)? }, rest));
    };
    let (kind, args) = field.trim_start().split_once(char::is_whitespace)?;
    if !kind.eq_ignore_ascii_case("MERGEFIELD") {
        return None;
    }
    let args = args.trim_start();
    let (name, tail) = if args.starts_with('"') {
        argument(args)?
    } else {
        let end = args.find(['}', '\\'])?;
        let name = args[..end].trim();
        if name.contains(['{', '"']) {
            return None;
        }
        (name.to_string(), args[end..].trim_start())
    };
    let (switch, tail) = tail.split_once('}')?;
    if name.is_empty() || !format_switch(switch) {
        return None;
    }
    let index = column(headers, &name)?;
    Some((Operand { column: Some(index), literal: RuleText::default() }, tail.trim_start()))
}

fn condition(headers: &[String], code: &RuleText, is_if: bool) -> Option<Condition> {
    let mut fields = code.fields.iter();
    let input = code.text.trim().split_once(char::is_whitespace)?.1.trim_start();
    let (left, rest) = operand(headers, input, &mut fields)?;
    let (op, tail) = rest.split_once(char::is_whitespace)?;
    let compare: fn(Ordering) -> bool = match op {
        "=" => |o| o.is_eq(),
        "<>" => |o| !o.is_eq(),
        "<" => |o| o.is_lt(),
        "<=" => |o| o.is_le(),
        ">" => |o| o.is_gt(),
        ">=" => |o| o.is_ge(),
        _ => return None,
    };
    let input = tail.trim_start();
    let (right, tail) = operand(headers, input, &mut fields)?;
    // The command writes the column in braces and quotes the literal value.
    let typed = left.column.is_some() && input.starts_with('"') && code.fields.is_empty();
    if !typed && right.column.is_none() && matches!(op, "=" | "<>") && right.literal.text.contains(['*', '?']) {
        return None;
    }
    let (yes, tail) = if is_if { argument(tail)? } else { (String::new(), tail) };
    let (no, tail) = if is_if && !format_switch(tail) { argument(tail)? } else { (String::new(), tail) };
    let yes = RuleText::argument(yes, &mut fields)?;
    let no = RuleText::argument(no, &mut fields)?;
    (fields.len() == 0 && format_switch(tail)).then_some(Condition { left, compare, right, skip: !is_if, yes, no })
}

// Keep the decimal point's position and the significant digits. For equal
// positions, comparing the digits in order also compares the magnitudes.
fn decimal(text: &str) -> Option<(i8, i128, String)> {
    let text = text.trim();
    let sign = if text.starts_with('-') { -1 } else { 1 };
    let text = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i128>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if (whole.is_empty() && fraction.is_empty()) || !whole.bytes().chain(fraction.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = [whole, fraction].concat();
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() {
        return Some((0, 0, String::new()));
    }
    let position = exponent.checked_add(significant.len() as i128 - fraction.len() as i128)?;
    Some((sign, position, significant.trim_end_matches('0').to_owned()))
}

fn compare_values(left: &str, right: &str) -> Ordering {
    match (decimal(left), decimal(right)) {
        (Some(a), Some(b)) if a.0 < 0 && b.0 < 0 => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        _ => left.cmp(right),
    }
}

impl Condition {
    fn holds(&self, s: &Session, row: usize) -> bool {
        (self.compare)(compare_values(&self.left.value(s, row), &self.right.value(s, row)))
    }
}

/// A field's code with the codes of the fields inside it, in braces, where it has their results.
fn whole_code(instr: &str, inside: &[kition_doc_doc::para::CodeField]) -> Option<String> {
    let (mut out, mut at) = (String::new(), 0);
    for f in inside {
        out.push_str(instr.get(at..f.start)?);
        out.push_str(&format!("{{ {} }}", f.instr.trim()));
        at = f.start.saturating_add(f.len);
    }
    Some(out + instr.get(at..)?)
}

/// Check every rule before filtering, even if an earlier rule skips the whole range.
fn rules(s: &Session) -> Result<HashMap<RuleText, Condition>, CmdError> {
    let mut rules = HashMap::new();
    // Visit the same cells as merge_block, including tables inside tables, and text boxes.
    let boxes = text_boxes_in(&s.doc, &s.doc.body);
    let boxes = boxes.iter().filter_map(|id| s.doc.parts.get(id)).flat_map(|part| &part.blocks);
    let mut blocks: Vec<_> = s.doc.body.iter().chain(boxes).collect();
    while let Some(block) = blocks.pop() {
        let p = match &**block {
            Block::Table(t) => {
                blocks.extend(t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks));
                continue;
            }
            Block::Para(p) => p,
        };
        for (off, o) in p.object_offsets().into_iter().zip(&p.objects) {
            let (InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. }) = o else { continue };
            let name = instr.split_whitespace().next().unwrap_or_default().to_ascii_uppercase();
            if !matches!(name.as_str(), "IF" | "SKIPIF" | "NEXTIF") {
                continue;
            }
            let error = || CmdError::Failed(format!("cannot read the {name} condition. Check the field name, comparison and quotes."));
            let InlineObject::Field { code_fields, .. } = o else { return Err(error()) };
            if let Some(inner) = kition_doc_docx::field_inside_nested_code(&p.props_of_char(off).sdt, instr) {
                return Err(CmdError::Failed(format!("mail merge cannot use the nested field {inner} in the {name} rule")));
            }
            let code = RuleText::read(instr, code_fields).ok_or_else(error)?;
            for field in &code.fields {
                if !can_evaluate(&s.merge.headers, field) {
                    return Err(CmdError::Failed(format!("mail merge cannot use the field {field} in the {name} rule")));
                }
            }
            let rule = condition(&s.merge.headers, &code, name == "IF").ok_or_else(error)?;
            if name == "NEXTIF" {
                return Err(CmdError::Failed("mail merge cannot apply a NEXTIF rule".into()));
            }
            rules.insert(code, rule);
        }
    }
    Ok(rules)
}

/// Update merge field results: record values when previewing, «Field» placeholders otherwise.
pub fn refresh(s: &mut Session) {
    let row = s.merge.record;
    let preview = s.merge.preview && !s.merge.rows.is_empty();
    for path in s.doc.para_paths(StoryRef::Body) {
        let updates: Vec<(usize, String)> = match s.doc.para(StoryRef::Body, &path) {
            Some(p) => p
                .objects
                .iter()
                .enumerate()
                .filter_map(|(k, o)| match o {
                    InlineObject::Field { instr, .. } => {
                        let placeholder = match mergefield_name(instr) {
                            Some(n) => Some(format!("«{n}»")),
                            None => match instr.split_whitespace().next().map(str::to_ascii_uppercase).as_deref() {
                                Some("ADDRESSBLOCK") => Some("«AddressBlock»".into()),
                                Some("GREETINGLINE") => Some("«GreetingLine»".into()),
                                _ => None,
                            },
                        }?;
                        Some((k, if preview { eval(s, instr, row).unwrap_or(placeholder) } else { placeholder }))
                    }
                    _ => None,
                })
                .collect(),
            None => continue,
        };
        if updates.is_empty() {
            continue;
        }
        if let Ok(p) = s.doc.para_mut(StoryRef::Body, &path) {
            for (k, r) in updates {
                if let Some(InlineObject::Field { result, .. }) = p.objects.get_mut(k) {
                    *result = r;
                }
            }
            p.touch();
        }
    }
    s.touch();
}

/// Build one merged copy per record: fields become plain text; records separated by page breaks
/// (letters) or new paragraphs (directory).
fn finish(s: &mut Session, v: &Value) -> CmdResult {
    let n = s.merge.rows.len();
    let from = p::u64(v, "from").unwrap_or(1).max(1) as usize - 1;
    let to = (p::u64(v, "to").unwrap_or(n as u64) as usize).min(n);
    // A range naming no recipient merges nothing: refused, the document left as it is (it
    // must not be replaced by an empty one).
    if from >= to {
        return Err(CmdError::Params(format!("`from`..`to` names no recipient: the list has {n} (counted from 1)")));
    }
    let directory = s.merge.kind == "directory";
    let rules = rules(s)?;
    let skips: Vec<_> = rules.values().filter(|rule| rule.skip).collect();
    let records: Vec<usize> = (from..to).filter(|&row| !skips.iter().any(|rule| rule.holds(s, row))).collect();
    if records.is_empty() {
        return Err(CmdError::Failed("the document's SKIPIF rule leaves out every recipient of the range: nothing was merged".into()));
    }
    beside::check(s, &records)?;
    const MAX_BLOCKS: usize = 200_000;
    if s.doc.body.len().saturating_mul(records.len()) > MAX_BLOCKS {
        return Err(CmdError::Failed(format!("the merged document would have more than {MAX_BLOCKS} blocks")));
    }
    kition_doc_docx::check_repeated_body(&s.doc, records.len()).map_err(|e| CmdError::Failed(e.to_string()))?;
    let mut out = s.doc.clone();
    beside::fill(s, &mut out, beside::margins(&s.doc), records[0]);
    let template = out.body.iter().map(|b| (**b).clone()).collect();
    let mut body = Vec::new();
    let mut letters = Vec::new();
    out.repeat_blocks(template, records.len(), &[], |i, blocks, _| {
        let start = body.len();
        for mut blk in blocks {
            merge_block(s, &mut blk, records[i], &rules, false);
            body.push(Arc::new(blk));
        }
        if i + 1 < records.len()
            && !directory
            && let Some(last) = body.last_mut().map(Arc::make_mut)
            && let Block::Para(p) = last
        {
            let end = p.len();
            let props = p.props_at(end).clone();
            let _ = p.insert_text(end, "\u{000C}", &props);
        }
        letters.push((records[i], start..body.len()));
        Ok(())
    })?;
    for (row, blocks) in letters {
        let notes = body.get(blocks.clone()).map(|letter| beside::shown_with(&out, letter).1).unwrap_or_default();
        beside::fill(s, &mut out, notes, row);
        for id in body.get(blocks).map(|letter| text_boxes_in(&out, letter)).unwrap_or_default() {
            for blk in out.parts.get_mut(&id).into_iter().flat_map(|part| &mut part.blocks) {
                merge_block(s, Arc::make_mut(blk), row, &rules, true);
            }
        }
    }
    out.body = body;
    out.assign_object_ids();
    out.ensure_nonempty();
    let count = records.len();
    let note = formats::note(s, &records);
    // Only the final field values and markup give the exact package and XML sizes.
    // Check in memory before replacing the letter or touching the destination.
    let path = p::str(v, "path");
    let package = path.filter(|name| crate::io::is_word_package(name.rsplit('.').next().unwrap_or_default()));
    let bytes = crate::io::save_bytes(package.unwrap_or("letters.docx"), &out).map_err(CmdError::Failed)?;
    kition_doc_docx::read(&bytes).map_err(|e| CmdError::Failed(e.to_string()))?;
    if let Some(path) = path {
        let file = std::path::Path::new(path);
        if package.is_some() {
            crate::io::write_path(file, &bytes).map_err(CmdError::Failed)?;
        } else {
            crate::io::save_path(file, &out).map_err(CmdError::Failed)?;
        }
        return Ok(noted(s, json!({"records": count, "path": path}), note));
    }
    s.make_over(out);
    s.dirty = true;
    s.merge.preview = false;
    Ok(noted(s, json!({"records": count}), note))
}

/// The `answer` of a merge with its `note`, which the status bar shows too.
fn noted(s: &mut Session, mut answer: Value, note: Option<String>) -> Value {
    if let Some(note) = note {
        answer["note"] = json!(note);
        s.status = note;
    }
    answer
}

/// The stories of the text boxes in `blocks`, those inside other boxes too.
fn text_boxes_in(doc: &Document, blocks: &[Arc<Block>]) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    let mut open: Vec<_> = blocks.iter().collect();
    while let Some(block) = open.pop() {
        match &**block {
            Block::Table(t) => open.extend(t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks)),
            Block::Para(p) => {
                for id in p.objects.iter().flat_map(InlineObject::text_boxes) {
                    if let Some(part) = doc.parts.get(&id)
                        && found.insert(id)
                    {
                        open.extend(&part.blocks);
                    }
                }
            }
        }
    }
    found
}

/// Put the values of recipient `row` in the place of the fields. In a text box (`boxed`) a field whose
/// column the recipients lack stays as it is.
fn merge_block(s: &Session, b: &mut Block, row: usize, rules: &HashMap<RuleText, Condition>, boxed: bool) {
    match b {
        Block::Para(p) => {
            let offs = p.object_offsets();
            for off in offs.into_iter().rev() {
                let Some(InlineObject::Field { instr, code_fields, .. }) = p.object_at(off).cloned() else { continue };
                let rule = RuleText::read(&instr, &code_fields).and_then(|code| rules.get(&code));
                let result = match rule {
                    Some(rule) => {
                        let branch = if rule.holds(s, row) { &rule.yes } else { &rule.no };
                        Some(branch.value(s, row).into_owned())
                    }
                    None => whole_code(&instr, &code_fields).filter(|code| !boxed || has_column(s, code)).and_then(|code| eval(s, &code, row)),
                };
                if let Some(val) = result {
                    let props = p.props_of_char(off).clone();
                    let _ = p.delete(off, off + kition_doc_doc::para::OBJ.len_utf8());
                    let _ = p.insert_text(off, &val, &props);
                }
            }
        }
        Block::Table(t) => {
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for blk in &mut c.blocks {
                        merge_block(s, Arc::make_mut(blk), row, rules, boxed);
                    }
                }
            }
        }
    }
}

fn envelopes(s: &mut Session, v: &Value) -> CmdResult {
    let delivery = p::str(v, "delivery").map(str::to_string).unwrap_or_else(|| {
        if s.merge.rows.is_empty() { "Recipient Name\nStreet Address\nCity, ST 00000".into() } else { address_block(s, s.merge.record) }
    });
    let ret = p::str(v, "return").unwrap_or("").to_string();
    let (w, h) = match p::str(v, "size").unwrap_or("envelope10") {
        "envelope10" => (684.0, 297.0),
        "envelopeDl" => (623.6, 311.8),
        other => return Err(CmdError::Params(format!("mailMerge.envelopes: `size` is envelope10 or envelopeDl; got `{other}`"))),
    };
    let mut d = Document::new();
    d.last_section = SectionProps {
        page_width: w,
        page_height: h,
        landscape: true,
        margin_top: 22.0,
        margin_left: 22.0,
        margin_right: 22.0,
        margin_bottom: 22.0,
        ..Default::default()
    };
    let mut blocks = Vec::new();
    for l in ret.split('\n') {
        blocks.push(para_block(Paragraph::with_text(l, CharProps { size: Some(10.0), ..Default::default() }).styled("NoSpacing")));
    }
    let spacer = (6 - ret.lines().count().min(6)).max(1);
    for _ in 0..spacer + 2 {
        blocks.push(para_block(Paragraph::new().styled("NoSpacing")));
    }
    for l in delivery.split('\n') {
        let mut p = Paragraph::with_text(l, CharProps::default()).styled("NoSpacing");
        // Whole points, which a .docx (twentieths of a point) holds as they are.
        p.props.indent_left = Some((w * 0.42).round());
        blocks.push(para_block(p));
    }
    d.body = blocks;
    s.make_over(d);
    Ok(json!({"width": w, "height": h}))
}

fn labels(s: &mut Session, v: &Value) -> CmdResult {
    // A 3 × 10 sheet of 2.625" × 1" labels on Letter (a common layout).
    if v.get("cols").is_some() {
        return Err(CmdError::Params("mailMerge.labels: the number of columns is `columns`, not `cols`: {\"rows\": 10, \"columns\": 3}".into()));
    }
    let cols = p::u64(v, "columns").unwrap_or(3).clamp(1, 10) as usize;
    let from_rec = p::bool(v, "fromRecipients").unwrap_or(!s.merge.rows.is_empty() && p::str(v, "text").is_none());
    let rows = p::u64(v, "rows").unwrap_or(10).clamp(1, 40) as usize;
    // Every recipient has a label: as many more rows, on the sheets after the first, as they need.
    let rows = if from_rec { rows.max(s.merge.rows.len().div_ceil(cols)) } else { rows };
    let text = p::str(v, "text").unwrap_or("Name\nAddress\nCity, ST 00000").to_string();
    let mut d = Document::new();
    d.last_section.margin_top = 36.0;
    d.last_section.margin_bottom = 0.0;
    d.last_section.margin_left = 13.5;
    d.last_section.margin_right = 13.5;
    let mut t = Table::new(rows, cols, 189.0 * cols as f32);
    t.props.style = None;
    t.props.borders = Some(kition_doc_doc::props::Borders::default());
    t.props.fixed = true;
    let mut k = 0usize;
    for r in &mut t.rows {
        r.props.height = Some(72.0);
        r.props.height_rule = kition_doc_doc::props::HeightRule::Exact;
        for c in &mut r.cells {
            let content = if from_rec {
                let rec = address_block(s, k);
                k += 1;
                if k > s.merge.rows.len() { String::new() } else { rec }
            } else {
                text.clone()
            };
            c.props.vertical_align = kition_doc_doc::props::VAlign::Center;
            c.blocks = content
                .split('\n')
                .map(|l| {
                    let mut p = Paragraph::with_text(l, CharProps::default()).styled("NoSpacing");
                    p.props.align = Some(Align::Left);
                    p.props.indent_left = Some(9.0);
                    para_block(p)
                })
                .collect();
        }
    }
    d.body = vec![Arc::new(Block::Table(t)), para_block(Paragraph::new())];
    // A long list's sheets, as its letters, must fit a file before they take the document's place.
    if from_rec {
        crate::io::save_bytes("labels.docx", &d).map_err(CmdError::Failed)?;
    }
    s.make_over(d);
    let _ = Pos::body(0, 0);
    Ok(json!({"labels": rows * cols}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_parsing() {
        let r = parse_csv("Name,City\n\"Smith, Ann\",Paris\r\nBo,\"Oslo \"\"N\"\"\"\n\n");
        assert_eq!(r, vec![vec!["Name", "City"], vec!["Smith, Ann", "Paris"], vec!["Bo", "Oslo \"N\""]]);
        assert_eq!(parse_csv("a;b\n1;2")[1], vec!["1", "2"]);
    }

    #[test]
    fn merge_end_to_end() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.recipients", &json!({"csv": "First Name,Last Name,City\nAda,Lovelace,London\nAlan,Turing,Wilmslow"})).unwrap();
        s.run("mailMerge.greetingLine", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "See you in "})).unwrap();
        s.run("mailMerge.insertField", &json!({"field": "City"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("«City»"));
        s.run("mailMerge.preview", &json!({"value": true})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Dear Ada Lovelace,"));
        s.run("mailMerge.next", &json!({})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Wilmslow"));
        let chk = s.run("mailMerge.checkErrors", &json!({})).unwrap();
        assert_eq!(chk["ok"], true);
        let r = s.run("mailMerge.finish", &json!({})).unwrap();
        assert_eq!(r["records"], 2);
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("See you in London") && t.contains("Dear Alan Turing,"), "{t}");
        assert_eq!(s.layout().pages.len(), 2);
    }

    /// A range naming no recipient (`from` past the last, or after `to`) merges nothing:
    /// it is refused and leaves the document as it was, rather than replacing it with an empty
    /// one.
    #[test]
    fn finish_with_a_range_naming_no_recipient_changes_nothing() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.recipients", &json!({"csv": "First Name\nAda\nAlan"})).unwrap();
        s.run("text.insert", &json!({"text": "Hello "})).unwrap();
        s.run("mailMerge.insertField", &json!({"field": "First Name"})).unwrap();
        let before = s.doc.plain_text(StoryRef::Body);
        for range in [json!({"from": 9}), json!({"from": 2, "to": 1}), json!({"from": 3, "path": "never.docx"})] {
            assert!(s.run("mailMerge.finish", &range).is_err(), "{range}");
            assert_eq!(s.doc.plain_text(StoryRef::Body), before, "{range}");
        }
        assert!(!std::path::Path::new("never.docx").exists());
        assert_eq!(s.run("mailMerge.finish", &json!({"from": 2})).unwrap()["records"], 1);
    }

    #[test]
    fn merged_letters_fit_the_reader() {
        use kition_doc_doc::drawing::{DrawingKind, rect};
        use kition_doc_doc::para::NoteKind;
        use kition_doc_doc::{Comment, PartKind};

        let mut s = Session::new(Document::from_text("Letter"));
        let at = Pos::body(0, 0);
        let note = s.doc.add_part(PartKind::Footnote, vec![]);
        s.doc.insert_object(&at, InlineObject::NoteRef { kind: NoteKind::Footnote, id: note, custom: String::new() }, &Default::default()).unwrap();
        s.merge.headers = vec!["Name".into()];
        s.merge.rows = vec![vec!["Ada".into()]; 50_001];
        let refused = |s: &mut Session, params: Value, reason: &str| {
            let before = s.doc.clone();
            let err = s.run("mailMerge.finish", &params).unwrap_err();
            assert!(err.to_string().contains(reason), "{err}");
            assert_eq!(s.doc, before);
        };
        refused(&mut s, json!({}), "50000");

        // Two boxes share one story in memory. Each is a separate part on reading.
        let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 80.0, 40.0);
        if let InlineObject::Shape { story, .. } = &mut shape {
            *story = Some(s.doc.add_part(PartKind::TextBox, vec![]));
        }
        for _ in 0..2 {
            s.doc.insert_object(&at, shape.clone(), &Default::default()).unwrap();
        }
        for (id, parent) in [(4, None), (5, Some(4))] {
            let part = s.doc.add_part(PartKind::Comment, vec![]);
            s.doc.comments.insert(id, Comment { part, parent, ..Default::default() });
        }
        s.doc.insert_object(&at, InlineObject::CommentEnd { id: 4 }, &Default::default()).unwrap();
        s.doc.insert_object(&at, InlineObject::CommentStart { id: 4 }, &Default::default()).unwrap();
        s.doc.last_section.headers.default = Some(s.doc.add_part(PartKind::Header, vec![]));
        // Five per recipient, plus one shared header.
        refused(&mut s, json!({"to":10000,"path":"never-merged.docx"}), "50000");
        assert_eq!(s.run("mailMerge.finish", &json!({"to":2})).unwrap()["records"], 2);
        assert_eq!(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap().parts.len(), 11);

        let mut s = Session::new(Document::from_text("Letter"));
        s.run("mailMerge.recipients", &json!({"csv":"Name\nAda\nBo"})).unwrap();
        let name = "b".repeat(257);
        s.doc.insert_object(&at, InlineObject::BookmarkEnd { name: name.clone() }, &Default::default()).unwrap();
        s.doc.insert_object(&at, InlineObject::BookmarkStart { name }, &Default::default()).unwrap();
        refused(&mut s, json!({}), "bookmark");
    }

    #[test]
    fn merge_nested_fields_use_each_recipient_or_stop_before_merging() {
        use kition_doc_doc::para::CodeField;

        let letter = |last: &str| {
            let mut doc = Document::new();
            let instr = r#"IF "saved" = "Y" "Hello old (#1)" "Guest old""#;
            let code_fields = vec![
                CodeField { start: instr.find("saved").unwrap(), len: 5, instr: "MERGEFIELD VIP".into() },
                CodeField { start: instr.find("old").unwrap(), len: 3, instr: r#"MERGEFIELD "Full Name" \* MERGEFORMAT"#.into() },
                CodeField { start: instr.find('1').unwrap(), len: 1, instr: "MERGEREC".into() },
                CodeField { start: instr.rfind("old").unwrap(), len: 3, instr: last.into() },
            ];
            let o = InlineObject::Field { instr: instr.into(), result: "saved".into(), locked: false, code_runs: vec![], code_fields };
            doc.insert_object(&Pos::body(0, 0), o, &Default::default()).unwrap();
            let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
            s.run("mailMerge.start", &json!({"kind":"directory"})).unwrap();
            s.run("mailMerge.recipients", &json!({"rows":[{"VIP":"Y","Full Name":"Ada"},{"VIP":"N","Full Name":"Bo \"B\""}]})).unwrap();
            s
        };
        let mut s = letter(r#"MERGEFIELD "Full Name""#);
        s.run("mailMerge.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello Ada (#1)\nGuest Bo \"B\"");
        for bad in ["PAGE", "MERGEFIELD Missing", r"MERGEFIELD VIP \b prefix"] {
            let mut s = letter(bad);
            let before = s.doc.clone();
            let err = s.run("mailMerge.finish", &json!({"to":1})).unwrap_err().to_string();
            assert!(err.contains("IF") && err.contains(bad), "{err}");
            assert_eq!(s.doc, before);
        }
    }

    /// The fields and rules in a letter's text box, also one inside another box, are each recipient's own.
    #[test]
    fn merge_nested_fields_in_text_boxes_use_each_recipient() {
        use kition_doc_doc::PartKind;
        use kition_doc_doc::drawing::{DrawingKind, rect};
        use kition_doc_doc::para::CodeField;

        let letter = |inner: &str| {
            let mut doc = Document::new();
            let instr = r#"IF "saved" = "Y" "Hello old" "Guest""#;
            let code_fields = vec![
                CodeField { start: instr.find("saved").unwrap(), len: 5, instr: "MERGEFIELD VIP".into() },
                CodeField { start: instr.find("old").unwrap(), len: 3, instr: inner.into() },
            ];
            let mut object = InlineObject::Field { instr: instr.into(), result: "saved".into(), locked: false, code_runs: vec![], code_fields };
            for _ in 0..2 {
                let mut p = Paragraph::new();
                p.insert_object(0, object, &Default::default()).unwrap();
                let id = doc.add_part(PartKind::TextBox, vec![para_block(p)]);
                object = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
                if let InlineObject::Shape { story, .. } = &mut object {
                    *story = Some(id);
                }
            }
            doc.insert_object(&Pos::body(0, 0), object, &Default::default()).unwrap();
            let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
            s.run("mailMerge.start", &json!({"kind":"directory"})).unwrap();
            s.run("mailMerge.recipients", &json!({"csv":"VIP,Name\nY,Ada\nN,Bo\nY,Cy"})).unwrap();
            s
        };
        for (to, names) in [(3, &["Hello Ada", "Guest", "Hello Cy"][..]), (1, &["Hello Ada"][..])] {
            let mut s = letter("MERGEFIELD Name");
            s.run("mailMerge.finish", &json!({ "to": to })).unwrap();
            let said: Vec<_> = s.doc.body.iter().flat_map(|block| text_boxes_in(&s.doc, std::slice::from_ref(block))).collect();
            let said: Vec<_> = said.iter().map(|id| s.doc.plain_text(StoryRef::Part(*id))).filter(|text| text.len() > 3).collect();
            assert_eq!(said, names);
        }
        let mut s = letter("MERGEFIELD Missing");
        let before = s.doc.clone();
        assert!(s.run("mailMerge.finish", &json!({})).unwrap_err().to_string().contains("MERGEFIELD Missing"));
        assert_eq!(s.doc, before);
    }

    /// A field in a text box whose column the recipients lack is named by the check, and the merge
    /// does not empty it.
    #[test]
    fn merge_nested_fields_in_text_boxes_keep_one_without_a_column() {
        use kition_doc_doc::PartKind;
        use kition_doc_doc::drawing::{DrawingKind, rect};

        let mut doc = Document::new();
        let mut p = Paragraph::new();
        for name in ["Customer", "Name"] {
            let instr = format!("MERGEFIELD {name}");
            let field = InlineObject::Field { instr, result: format!("«{name}»"), locked: false, code_runs: vec![], code_fields: vec![] };
            p.insert_object(0, field, &Default::default()).unwrap();
        }
        let id = doc.add_part(PartKind::TextBox, vec![para_block(p)]);
        let mut object = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
        if let InlineObject::Shape { story, .. } = &mut object {
            *story = Some(id);
        }
        doc.insert_object(&Pos::body(0, 0), object, &Default::default()).unwrap();
        let mut s = Session::new(doc);
        s.run("mailMerge.start", &json!({"kind":"directory"})).unwrap();
        s.run("mailMerge.recipients", &json!({"csv":"Name\nAda"})).unwrap();
        let checked = s.run("mailMerge.checkErrors", &json!({})).unwrap();
        assert_eq!((&checked["ok"], &checked["unknownFields"]), (&json!(false), &json!(["Customer"])));
        s.run("mailMerge.finish", &json!({})).unwrap();
        let id = *text_boxes_in(&s.doc, &s.doc.body).first().unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Part(id)), "Ada«Customer»");
    }

    #[test]
    fn merge_nested_fields_can_have_empty_results_in_the_file() {
        use kition_doc_doc::para::CodeField;

        let mut doc = Document::new();
        let instr = r#"IF "yes" = "" "member" "#;
        let code_fields = vec![
            CodeField { start: instr.find("\"\"").unwrap() + 1, len: 0, instr: "MERGEFIELD Member".into() },
            CodeField { start: instr.len(), len: 0, instr: "MERGEFIELD Name".into() },
        ];
        let o = InlineObject::Field { instr: instr.into(), result: "saved".into(), locked: false, code_runs: vec![], code_fields };
        doc.insert_object(&Pos::body(0, 0), o, &Default::default()).unwrap();
        let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
        s.run("mailMerge.start", &json!({"kind":"directory"})).unwrap();
        s.run("mailMerge.recipients", &json!({"csv":"Member,Name\nyes,Ada\nno,Bo"})).unwrap();
        s.run("mailMerge.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "member\nBo");
    }

    #[test]
    fn merge_nested_fields_do_not_take_a_column_name_from_a_cached_field() {
        let mut doc = Document::new();
        let instr = r#"IF "saved" = "Y" "yes" "no""#;
        let code_fields = vec![kition_doc_doc::para::CodeField { start: 4, len: 5, instr: "MERGEFIELD VIP".into() }];
        let o = InlineObject::Field { instr: instr.into(), result: "saved".into(), locked: false, code_runs: vec![], code_fields };
        let markup = r#"<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
            <w:fldChar w:fldCharType="begin"/><w:instrText>IF "</w:instrText>
            <w:fldChar w:fldCharType="begin"/><w:instrText>MERGEFIELD </w:instrText>
            <w:fldChar w:fldCharType="begin"/><w:instrText>REF Column</w:instrText>
            <w:fldChar w:fldCharType="separate"/><w:t>VIP</w:t><w:fldChar w:fldCharType="end"/>
            <w:fldChar w:fldCharType="separate"/><w:t>saved</w:t><w:fldChar w:fldCharType="end"/>
            <w:instrText>" = "Y" "yes" "no"</w:instrText></w:r>"#;
        let props = CharProps { sdt: vec![kition_doc_doc::Wrapper::kept(1, markup)], ..Default::default() };
        doc.insert_object(&Pos::body(0, 0), o, &props).unwrap();
        let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
        s.run("mailMerge.recipients", &json!({"csv":"VIP\nY"})).unwrap();
        let before = s.doc.clone();
        let err = s.run("mailMerge.finish", &json!({})).unwrap_err().to_string();
        assert!(err.contains("IF") && err.contains("REF Column"), "{err}");
        assert_eq!(s.doc, before);
    }

    #[test]
    fn merge_literal_values_do_not_select_another_column() {
        for literal in ["{ MERGEFIELD Other }", r#"{ MERGEFIELD "Other" }"#, "a{b}*?", "{ PAGE }"] {
            let mut s = Session::new(Document::new());
            let rows = json!([{"Key":"abc","Other":"abc","Name":"Ada"},{"Key":literal,"Other":"abc","Name":"Bo"}]);
            s.run("mailMerge.recipients", &json!({"rows":rows})).unwrap();
            s.run("mailMerge.rules", &json!({"rule":"SKIPIF","field":"Key","value":literal})).unwrap();
            s.run("mailMerge.insertField", &json!({"field":"Name"})).unwrap();
            s.run("mailMerge.rules", &json!({"rule":"IF","field":"Key","value":literal,"then":"wrong","else":literal})).unwrap();
            let mut opened = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
            opened.merge = s.merge.clone();
            for letter in [&mut s, &mut opened] {
                assert_eq!(letter.run("mailMerge.finish", &json!({})).unwrap()["records"], 1);
                assert_eq!(letter.doc.plain_text(StoryRef::Body), format!("Ada{literal}"));
            }
        }
    }

    #[test]
    fn merge_literal_values_and_fields_with_the_same_spelling_stay_distinct() {
        let mut doc = Document::new();
        let instr = r#"IF "{ MERGEFIELD Key }" = "abc" "yes" "no""#;
        let name = "{ MERGEFIELD Key }";
        let field = kition_doc_doc::para::CodeField { start: instr.find(name).unwrap(), len: name.len(), instr: "MERGEFIELD Key".into() };
        for code_fields in [vec![field], vec![]] {
            let o = InlineObject::Field { instr: instr.into(), result: "saved".into(), locked: false, code_runs: vec![], code_fields };
            doc.insert_object(&Pos::body(0, 0), o, &Default::default()).unwrap();
        }
        let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap());
        s.run("mailMerge.recipients", &json!({"csv":"Key\nabc"})).unwrap();
        s.run("mailMerge.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "noyes");
    }

    #[test]
    fn merge_decimal_order_keeps_all_significant_digits() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.start", &json!({"kind":"directory"})).unwrap();
        let scores = ["9007199254740993", "9007199254740992", "9007199254740992.01", "9.007199254740992e15", "9007199254740991.999"];
        let rows = scores.map(|score| json!({"Score":score}));
        s.run("mailMerge.recipients", &json!({"rows":rows})).unwrap();
        s.run("mailMerge.rules", &json!({"rule":"SKIPIF","field":"Score","value":"9007199254740992.0"})).unwrap();
        insert_field(&mut s, r#"IF { MERGEFIELD Score } > "9007199254740992.0" "above" "below""#, "").unwrap();
        assert_eq!(s.run("mailMerge.finish", &json!({})).unwrap()["records"], 3);
        assert_eq!(s.doc.plain_text(StoryRef::Body), "above\nabove\nbelow");
        for (a, b, order) in [
            ("-9007199254740993", "-9007199254740992.0", Ordering::Less),
            ("-000.000", "+0e9", Ordering::Equal),
            (".00200", "2.0e-3", Ordering::Equal),
            ("1e-500", "0", Ordering::Greater),
            ("12345678901234567890123456789012345678901", "12345678901234567890123456789012345678900", Ordering::Greater),
            ("10x", "2", Ordering::Less),
        ] {
            assert_eq!(compare_values(a, b), order, "{a} and {b}");
        }
    }

    #[test]
    fn merge_conditions_use_the_operator_and_both_operands() {
        for (op, names) in [(">", "A\nB"), (">=", "A"), ("<", "B\nC"), ("<=", "C"), ("=", "A\nC"), ("<>", "B")] {
            let mut s = Session::new(Document::new());
            s.run("mailMerge.start", &json!({"kind": "directory"})).unwrap();
            s.run("mailMerge.recipients", &json!({"csv":"Name,Score\nA,2\nB,10.0\nC,11"})).unwrap();
            insert_field(&mut s, &format!(r#"SKIPIF "{{ MERGEFIELD Score }}" {op} "10""#), "").unwrap();
            // The quoted comparison holds a field, even when its cached text looks like its code.
            let p = s.doc.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap();
            let InlineObject::Field { instr, code_fields, .. } = &mut p.objects[0] else { panic!() };
            let cached = "{ MERGEFIELD Score }";
            code_fields.push(kition_doc_doc::para::CodeField {
                start: instr.find(cached).unwrap(),
                len: cached.len(),
                instr: "MERGEFIELD Score".into(),
            });
            p.touch();
            s.run("mailMerge.insertField", &json!({"field":"Name"})).unwrap();
            s.run("mailMerge.finish", &json!({})).unwrap();
            assert_eq!(s.doc.plain_text(StoryRef::Body).trim(), names, "{op}");
        }
        let mut s = Session::new(Document::new());
        s.run("mailMerge.recipients", &json!({"rows":[{"A = B":"A\"B"},{"A = B":"A"}]})).unwrap();
        s.run("mailMerge.rules", &json!({"rule":"SKIPIF","field":"A = B","value":"A\"B"})).unwrap();
        s.run("mailMerge.rules", &json!({"rule":"IF","field":"A = B","value":"A","then":"\"yes\"\\","else":"no"})).unwrap();
        insert_field(&mut s, r#"IF "a = b" = "a = b" "!" "?""#, "").unwrap();
        insert_field(&mut s, r#"IF { MERGEFIELD "A = B" } <> "A" "no" "ok""#, "").unwrap();
        let mut opened = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
        opened.merge = s.merge;
        assert_eq!(opened.run("mailMerge.finish", &json!({})).unwrap()["records"], 1);
        assert_eq!(opened.doc.plain_text(StoryRef::Body).trim(), "\"yes\"\\!ok");
    }

    #[test]
    fn merge_conditions_refuse_unreadable_rules_before_selecting_records() {
        for instr in [
            r#"SKIPIF { MERGEFIELD Score } != "10""#,
            r#"SKIPIF { MERGEFIELD Missing } = """#,
            r#"SKIPIF { MERGEFIELD Score } = "10"#,
            r#"SKIPIF { MERGEFIELD Score } = "10" extra"#,
            "SKIPIF { MERGEFIELD Score } = { PAGE }",
            "NEXTIF { MERGEFIELD Score } > 10",
            "IF { MERGEFIELD Score } == 10 yes no",
        ] {
            let mut s = Session::new(Document::new());
            s.run("mailMerge.recipients", &json!({"csv":"Score\n10\n11"})).unwrap();
            insert_field(&mut s, instr, "").unwrap();
            let before = s.doc.clone();
            let err = s.run("mailMerge.finish", &json!({})).unwrap_err();
            assert!(err.to_string().contains(instr.split_whitespace().next().unwrap()), "{err}");
            assert_eq!(s.doc, before);
        }
    }

    #[test]
    fn a_skip_rule_leaves_its_recipients_out() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.recipients", &json!({"csv": "First Name,Has Left\nAda,no\nBen,yes\nCleo,no\nDan,yes"})).unwrap();
        s.run("text.insert", &json!({"text": "Hello "})).unwrap();
        s.run("mailMerge.insertField", &json!({"field": "First Name"})).unwrap();
        s.run("mailMerge.rules", &json!({"rule": "SKIPIF", "field": "Has Left", "value": "yes"})).unwrap();
        s.run("mailMerge.rules", &json!({"rule": "IF", "field": "Has Left", "value": "no", "then": "!", "else": "?"})).unwrap();
        let letter = s.doc.clone();
        assert!(s.run("mailMerge.finish", &json!({"from": 4})).unwrap_err().to_string().contains("every recipient"));
        assert_eq!(s.doc, letter, "nothing was merged");
        let merged = |s: &mut Session| {
            assert_eq!(s.run("mailMerge.finish", &json!({})).unwrap()["records"], 2);
            let text = s.doc.plain_text(StoryRef::Body);
            assert!(text.contains("Hello Ada!") && text.contains("Hello Cleo!"), "{text}");
            assert!(!text.contains("Ben") && !text.contains("Dan"), "{text}");
            assert_eq!(s.layout().pages.len(), 2);
        };
        let (headers, rows) = (s.merge.headers.clone(), s.merge.rows.clone());
        merged(&mut s);
        // The rules of a letter from another program hold the merge field as a field of their own.
        let mut other = letter;
        let p = other.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap();
        for o in &mut p.objects {
            let InlineObject::Field { instr, code_fields, .. } = o else { continue };
            let Some(start) = instr.find('{') else { continue };
            let end = instr.find('}').unwrap() + 1;
            instr.replace_range(start..end, "no");
            code_fields.push(kition_doc_doc::para::CodeField { start, len: 2, instr: r#"MERGEFIELD "Has Left" \* MERGEFORMAT"#.into() });
        }
        p.touch();
        let mut opened = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&other).unwrap()).unwrap());
        let read = opened.doc.para(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap();
        assert_eq!(read.objects.iter().filter(|o| matches!(o, InlineObject::Field { code_fields, .. } if code_fields.len() == 1)).count(), 2);
        (opened.merge.headers, opened.merge.rows) = (headers, rows);
        merged(&mut opened);
    }

    /// A list past a limit is refused with the limit and what it has, as a CSV or as rows, and so are
    /// the rows Edit Recipient List is given. The one chosen before stays; at the limit it is taken whole.
    #[test]
    fn a_recipient_list_past_a_limit_is_refused_whole() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.recipients", &json!({"csv": "Name\nAda"})).unwrap();
        s.run("mailMerge.insertField", &json!({"field": "Name"})).unwrap();
        s.run("mailMerge.preview", &json!({"value": true})).unwrap();
        let before = (s.merge.headers.clone(), s.merge.rows.clone(), s.doc.plain_text(StoryRef::Body));
        let people = |n: usize| format!("Name\n{}", "Ada\n".repeat(n));
        let wide = |n: usize| (0..n).map(|i| format!("F{i}")).collect::<Vec<_>>();
        let named: serde_json::Map<String, Value> = wide(1_001).into_iter().map(|field| (field, json!("x"))).collect();
        let too_long = [json!({"csv": people(100_001)}), json!({"fields": ["Name"], "rows": vec![["Ada"]; 100_001]})];
        let too_wide = [json!({"csv": wide(1_001).join(",")}), json!({"fields": wide(1_001), "rows": [["Ada"]]}), json!({"rows": [named]})];
        let lists =
            too_long.iter().map(|list| (list, "100000 recipients", "100001")).chain(too_wide.iter().map(|list| (list, "1000 fields", "1001")));
        for (list, limit, given) in lists {
            for command in ["mailMerge.recipients", "mailMerge.editRecipients"] {
                if command == "mailMerge.editRecipients" && list.get("rows").is_none() {
                    continue;
                }
                let refused = s.run(command, list).unwrap_err().to_string();
                assert!(refused.contains(limit) && refused.contains(given), "{command}: {refused}");
                assert_eq!((s.merge.headers.clone(), s.merge.rows.clone(), s.doc.plain_text(StoryRef::Body)), before, "{command}");
            }
        }
        // A row wider than the fields it was given for is no less wide, and no value of it is left out.
        let row = |n: usize| vec!["x"; n];
        let empty: serde_json::Map<String, Value> = wide(1_001).into_iter().map(|field| (field, Value::Null)).collect();
        for (list, says) in [
            (json!({"fields": ["Name"], "rows": [["Ada"], row(1_001)]}), ["1000 fields", "recipient 2 has 1001"]),
            (json!({"csv": format!("Name\nAda\n{}", row(1_001).join("\t"))}), ["1000 fields", "1001"]),
            (json!({"fields": ["Name"], "rows": [["Ada"], vec![Value::Null; 1_001]]}), ["1000 fields", "recipient 2 has 1001"]),
            (json!({"fields": ["Name"], "rows": [{"Name": "Ada"}, empty]}), ["1000 fields", "recipient 2 has 1001"]),
            (json!({"csv": "Title\nA\tB"}), ["recipient 1 has 2 values", "names 1 fields"]),
            (json!({"fields": ["Name"], "rows": [["Ada"], ["Bo", null, "Paris"]]}), ["recipient 2 has 3 values", "names 1 fields"]),
            (json!({"fields": ["Name"], "rows": [["Ada", 0]]}), ["recipient 1 has 2 values", "names 1 fields"]),
            (json!({"fields": ["Name"], "rows": [{"Name": "Ada", "City": []}]}), ["recipient 1 has 2 values", "names 1 fields"]),
            (json!({"csv": "Name,City\nAda,London\nSmith, Ann,Paris"}), ["recipient 2 has 3 values", "names 2 fields"]),
            (json!({"fields": ["Name"], "rows": [{"Name": "Ada"}, named]}), ["1000 fields", "recipient 2 has 1001"]),
            // Told by the length of `fields`, with no name of a row beside them.
            (json!({"fields": wide(1_001), "rows": [{"F0": "Ada", "City": "Paris"}]}), ["1000 fields", "`fields` has 1001"]),
            // None too wide by itself.
            (json!({"fields": wide(1_000), "rows": [{"F0": "Ada", "City": ""}]}), ["1000 fields", "this one names more"]),
            (
                json!({"rows": [{"Name": "Ada"}, wide(1_000).into_iter().map(|field| (field, json!("x"))).collect::<serde_json::Map<String, Value>>()]}),
                ["1000 fields", "this one names more"],
            ),
            (
                json!({"fields": ["Name"], "rows": [{"Name": "Ada", "City": ""}, {"Name": "Bo", "City": "Paris"}]}),
                ["recipient 2 has 2 values", "names 1 fields"],
            ),
        ] {
            let refused = s.run("mailMerge.recipients", &list).unwrap_err().to_string();
            assert!(says.iter().all(|says| refused.contains(says)), "{refused}");
            assert_eq!((s.merge.headers.clone(), s.merge.rows.clone(), s.doc.plain_text(StoryRef::Body)), before, "{refused}");
        }
        s.run("mailMerge.recipients", &json!({"csv": "Name,City\nAda,London,,\nBo"})).unwrap();
        assert_eq!(s.merge.rows, [vec!["Ada", "London"], vec!["Bo"]], "separators at the end of a row are no values");
        s.run("mailMerge.recipients", &json!({"csv": "Address\n1 Quay Street, Porto; Portugal"})).unwrap();
        assert_eq!(s.merge.rows, [["1 Quay Street, Porto; Portugal"]], "a comma under one name is part of the value");
        let commas = row(1_001).join(",");
        s.run("mailMerge.recipients", &json!({"csv": format!("Name\n{commas}")})).unwrap();
        assert_eq!(s.merge.rows, [[commas]], "so are many of them: all of the row is there");
        s.run("mailMerge.recipients", &json!({"fields": ["Name"], "rows": [{"Name": "Ada", "City": null}]})).unwrap();
        assert_eq!((s.merge.headers.len(), &s.merge.rows), (1, &vec![vec!["Ada".to_owned()]]), "an empty value nobody named is left out");
        assert_eq!(s.run("mailMerge.recipients", &json!({"csv": people(100_000)})).unwrap()["records"], 100_000);
        let mut rows = vec![json!(["Ada"]); 100_000];
        rows.push(json!(7));
        let taken = s.run("mailMerge.recipients", &json!({"fields": ["Name"], "rows": rows})).unwrap();
        assert_eq!((&taken["records"], s.merge.rows.len()), (&json!(100_000), 100_000), "a number is no recipient");
        // Nor does one before them take the place of the last.
        let mut rows = vec![json!(7)];
        rows.resize(100_000, json!(["Ada"]));
        rows.push(json!(["Zoe"]));
        let taken = s.run("mailMerge.recipients", &json!({"fields": ["Name"], "rows": rows})).unwrap();
        assert_eq!((&taken["records"], &s.merge.rows[99_999]), (&json!(100_000), &vec!["Zoe".to_owned()]), "all but the number");
        s.run("mailMerge.recipients", &json!({"fields": wide(1_000), "rows": [["Ada"]]})).unwrap();
        assert_eq!(s.merge.headers.len(), 1_000);
    }

    /// A list in CSV is read as any other CSV, and what is past a limit is counted and not kept.
    #[test]
    fn a_csv_list_past_a_limit_is_counted_and_not_kept() {
        let read = read_csv(&format!("{}{}", "a,b\n".repeat(5_000), "x,".repeat(5_000)), 1_000, 63);
        assert_eq!((read.rows.len(), read.count, read.columns), (1_000, 5_001, 5_001), "past the limit it is counted and not kept");
        assert!(read.rows.iter().all(|row| row.len() <= 63));
        let long = "x".repeat(100_000);
        let read = read_csv(&format!("a,b\nc,d,{long}\n\"{long}\",e\n,\n"), 2, 2);
        assert_eq!((read.rows, read.count, read.columns), (vec![vec!["a".to_owned(), "b".into()], vec!["c".into(), "d".into()]], 3, 3));
        // The rows below a single title are split at tabs, as those of a sheet that is copied are.
        assert_eq!(parse_csv("Title\nA\tB"), [vec!["Title"], vec!["A", "B"]]);
        for text in ["Title\nA\tB", "a;b\r\n1;2", "Name,City\n\"Smith, Ann\",Paris\r\nBo,\"Oslo \"\"N\"\"\"\n\n", "a,\n,,\n\n\"\"\nb", ""] {
            assert_eq!(read_csv(text, 10, 10).rows, parse_csv(text), "{text:?}");
        }
    }

    /// A typed list keeps its column order, and rows may be arrays in that order.
    #[test]
    fn recipients_from_fields_and_array_rows() {
        let mut s = Session::new(Document::new());
        let r = s
            .run("mailMerge.recipients", &json!({"fields": ["Last Name", " City ", "Age"], "rows": [["Lovelace", "London", 36], ["Turing"], 7]}))
            .unwrap();
        assert_eq!(r, json!({"fields": ["Last Name", "City", "Age"], "records": 2}));
        assert_eq!(
            s.merge.rows,
            vec![vec!["Lovelace".to_string(), "London".into(), "36".into()], vec!["Turing".into(), String::new(), String::new()]]
        );
        // Objects follow `fields` too; missing and null cells are blank.
        s.run("mailMerge.editRecipients", &json!({"fields": ["Name", "City"], "rows": [{"City": "Paris", "Name": null}]})).unwrap();
        assert_eq!(s.merge.headers, vec!["Name", "City"]);
        assert_eq!(s.merge.rows, vec![vec![String::new(), "Paris".to_string()]]);
        // Array rows need the field names.
        let err = s.run("mailMerge.recipients", &json!({"rows": [["Ada"]]})).unwrap_err();
        assert!(matches!(err, CmdError::Params(_)), "{err}");
        assert!(s.ui_requests.is_empty(), "programmatic calls never open dialogs");
    }

    /// Start Mail Merge takes only the kinds it knows; Edit Recipient List needs a list.
    #[test]
    fn merge_kinds_and_edit_list_needs_recipients() {
        let mut s = Session::new(Document::new());
        for k in MERGE_KINDS {
            assert_eq!(s.run("mailMerge.start", &json!({"kind": k})).unwrap(), json!({"kind": k}));
        }
        assert_eq!(s.run("mailMerge.start", &json!({"kind": " Directory "})).unwrap(), json!({"kind": "directory"}));
        assert!(matches!(s.run("mailMerge.start", &json!({"kind": "fax"})), Err(CmdError::Params(_))));
        assert_eq!(s.merge.kind, "directory", "a rejected kind leaves the current one");
        assert!(matches!(s.run("mailMerge.editRecipients", &json!({})), Err(CmdError::Disabled(_))));
        s.run("mailMerge.recipients", &json!({"csv": "Name\nAda"})).unwrap();
        assert_eq!(s.run("mailMerge.editRecipients", &json!({})).unwrap(), json!({"headers": ["Name"], "rows": [["Ada"]]}));
    }

    #[test]
    fn envelopes_and_labels() {
        let mut s = Session::new(Document::new());
        s.run("mailMerge.envelopes", &json!({"delivery": "Jo Doe\n1 Main St"})).unwrap();
        assert!(s.doc.last_section.page_width > s.doc.last_section.page_height);
        s.run("mailMerge.labels", &json!({"text": "Hello"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).matches("Hello").count() == 30);
    }

    /// Labels from the recipients give each of them one, on as many sheets as they need.
    #[test]
    fn every_recipient_has_a_label() {
        let mut s = Session::new(Document::new());
        let rows: Vec<Value> = (1..=35).map(|n| json!([format!("Reader{n:02}"), "Oslo"])).collect();
        s.run("mailMerge.recipients", &json!({"fields": ["First Name", "City"], "rows": rows})).unwrap();
        // 35 on sheets of 30: two more rows of three.
        assert_eq!(s.run("mailMerge.labels", &json!({"fromRecipients": true})).unwrap(), json!({"labels": 36}));
        let text = s.doc.plain_text(StoryRef::Body);
        for n in 1..=35 {
            assert_eq!(text.matches(&format!("Reader{n:02}")).count(), 1, "{n}");
        }
        assert_eq!(s.layout().pages.len(), 2, "the two rows are on the second sheet");
    }
}
