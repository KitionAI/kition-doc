//! References: citations and bibliography (APA, MLA, Chicago, IEEE), source manager, index,
//! table of figures, cross-references, table of authorities, footnote options.

use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::CharProps;
use kition_doc_doc::section::NumFormat;
use kition_doc_doc::{Block, Document, ListField, Paragraph, PartKind, Path, Pos, Source, StoryRef};
use serde_json::{Value, json};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

mod lists;

/// The citation styles, by the word the commands take and answer (shown in capitals by the editor).
pub const STYLES: [&str; 4] = ["apa", "mla", "chicago", "ieee"];

/// The style of the document's citations and bibliography, `apa` when it names none.
pub fn style(s: &Session) -> &str {
    s.doc.settings.citation_style.as_deref().unwrap_or(STYLES[0])
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("citation.sources", "Manage Sources", "References › Citations & Bibliography", sources)
            // Asked for the list, it is no edit: no undo step, the document unchanged. So the two below. Nor
            // is a source given as the list has it.
            .moves_only_when(|s, v| v.get("add").is_none_or(|add| given(add).is_ok_and(|src| same(&s.doc.sources, &src).is_some())) && p::str(v, "remove").is_none())
            .params(r#"{"add"?: Source, "remove"?: tag} → list"#),
        CommandSpec::new("citation.insert", "Insert Citation", "References › Citations & Bibliography", citation).params(r#"{"tag"?: string, "source"?: Source (added if new), "pages"?: string}"#),
        CommandSpec::new("citation.style", "Style", "References › Citations & Bibliography", |s, v| {
            let st = p::str(v, "style").unwrap_or("apa");
            let st = STYLES
                .iter()
                .find(|x| **x == st)
                .ok_or_else(|| CmdError::Params(format!("citation.style: `style` is one of {}; got `{st}`", STYLES.join(", "))))?;
            s.doc.settings.citation_style = Some((*st).to_string());
            let left = cite_anew(s)?;
            s.touch();
            Ok(told(json!({"style": st}), &left))
        })
        .params(r#"{"style": "apa|mla|chicago|ieee"}"#),
        CommandSpec::new("bibliography.insert", "Bibliography", "References › Citations & Bibliography", |s, v| {
            if kition_doc_docx::unknown_citation_style(&s.doc) {
                return Err(CmdError::Failed("Choose a citation style before inserting a bibliography.".into()));
            }
            let title = p::str(v, "title").unwrap_or(if style(s) == "mla" { "Works Cited" } else { "References" }).to_string();
            generated_list(s, "BIBLIOGRAPHY", &title)
        })
        .params(r#"{"title"?: string}"#),
        CommandSpec::new("tableOfFigures.insert", "Insert Table of Figures", "References › Captions", |s, v| {
            let label = p::str(v, "label").unwrap_or("Figure").to_string();
            generated_list(s, &format!("TOC \\c \"{label}\""), "")
        })
        .params(r#"{"label"?: string (the captions' label: Figure, Table, Equation…; default Figure)}"#),
        CommandSpec::new("tableOfFigures.update", "Update Table", "References › Captions", |s, _| {
            let left = update_generated(s)?;
            Ok(told(sel_result(s)?, &left))
        }),
        CommandSpec::new("index.markEntry", "Mark Entry", "References › Index", |s, v| {
            let entry = match p::str(v, "entry") {
                Some(e) => e.to_string(),
                None => s.selected_text().trim().to_string(),
            };
            if entry.is_empty() {
                return Err(CmdError::Params("select a word or give `entry`".into()));
            }
            let (_, b) = s.sel.ordered();
            s.doc.insert_object(&b, InlineObject::Field { instr: format!("XE \"{}\"", entry.replace('"', "")), result: String::new(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() }, &CharProps { hidden: Some(true), ..Default::default() })?;
            Ok(json!({"entry": entry}))
        })
        .params(r#"{"entry"?: string}"#),
        CommandSpec::new("index.insert", "Insert Index", "References › Index", |s, _| {
            generated_list(s, "INDEX", "Index")
        }),
        CommandSpec::new("index.update", "Update Index", "References › Index", |s, _| {
            let left = update_generated(s)?;
            Ok(told(sel_result(s)?, &left))
        }),
        CommandSpec::new("tableOfAuthorities.markCitation", "Mark Citation", "References › Table of Authorities", |s, v| {
            let entry = p::str(v, "entry").map(str::to_string).unwrap_or_else(|| s.selected_text().trim().to_string());
            if entry.is_empty() {
                return Err(CmdError::Params("select a citation or give `entry`".into()));
            }
            let (_, b) = s.sel.ordered();
            s.doc.insert_object(&b, InlineObject::Field { instr: format!("TA \\l \"{}\"", entry.replace('"', "")), result: String::new(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() }, &CharProps { hidden: Some(true), ..Default::default() })?;
            Ok(json!({"entry": entry}))
        })
        .params(r#"{"entry"?: string}"#),
        CommandSpec::new("tableOfAuthorities.insert", "Insert Table of Authorities", "References › Table of Authorities", |s, _| {
            generated_list(s, "TOA", "Table of Authorities")
        }),
        CommandSpec::new("crossReference.insert", "Cross-reference", "Insert › Links", cross_ref)
            .moves_only_when(|_, v| p::str(v, "target").is_none() && p::u64(v, "index").is_none())
            .params(r#"{"to": "heading|bookmark|figure|table", "target": string (a heading's text, a bookmark's name or a caption's number; not an object), "index"?: n (its place in the list of targets from 0: which of two with the same text), "show"?: "text|page|number|aboveBelow"} or {} to list targets"#),
        CommandSpec::new("footnote.options", "Footnote and Endnote", "References › Footnotes", |s, v| {
            let format = |name: &str| p::str(v, name).map(super::lists::number_format).transpose();
            let (footnotes, endnotes) = (format("footnoteFormat")?, format("endnoteFormat")?);
            if let Some(f) = footnotes {
                s.doc.settings.footnote_format = f;
            }
            if let Some(f) = endnotes {
                s.doc.settings.endnote_format = f;
            }
            Ok(json!({"footnoteFormat": s.doc.settings.footnote_format, "endnoteFormat": s.doc.settings.endnote_format}))
        })
        .moves_only_when(|_, v| p::str(v, "footnoteFormat").is_none() && p::str(v, "endnoteFormat").is_none())
        .params(r#"{"footnoteFormat"?: "decimal|lowerRoman|upperRoman|lowerLetter|upperLetter", "endnoteFormat"?: …}"#),
        CommandSpec::new("research.open", "Researcher", "References › Research", |s, _| {
            s.status = "Researcher needs an online service; Kition Doc keeps your documents offline.".into();
            Ok(json!({"available": false}))
        })
        .pure(),
    ]
}

fn authors(a: &str) -> Vec<(String, String)> {
    a.split(';')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| match x.split_once(',') {
            Some((last, first)) => (last.trim().to_string(), first.trim().to_string()),
            None => match x.rsplit_once(' ') {
                Some((first, last)) => (last.trim().to_string(), first.trim().to_string()),
                None => (x.to_string(), String::new()),
            },
        })
        .collect()
}

fn initials(first: &str) -> String {
    first.split_whitespace().filter_map(|w| w.chars().next()).map(|c| format!("{c}.")).collect::<Vec<_>>().join(" ")
}

/// In-text citation for a style.
pub fn cite(src: &Source, style: &str, n: usize, pages: &str) -> String {
    let au = authors(&src.author);
    let lasts: Vec<&str> = au.iter().map(|a| a.0.as_str()).collect();
    let who = match lasts.len() {
        0 => src.title.clone(),
        1 => lasts.first().copied().unwrap_or("").to_string(),
        2 => format!("{} {} {}", lasts.first().copied().unwrap_or(""), if style == "apa" { "&" } else { "and" }, lasts.get(1).copied().unwrap_or("")),
        _ => format!("{} et al.", lasts.first().copied().unwrap_or("")),
    };
    match style {
        "mla" => {
            if pages.is_empty() {
                format!("({who})")
            } else {
                format!("({who} {pages})")
            }
        }
        "chicago" => {
            if pages.is_empty() {
                format!("({who} {})", src.year)
            } else {
                format!("({who} {}, {pages})", src.year)
            }
        }
        "ieee" => format!("[{n}]"),
        _ => {
            if pages.is_empty() {
                format!("({who}, {})", src.year)
            } else {
                format!("({who}, {}, p. {pages})", src.year)
            }
        }
    }
}

/// Bibliography entry for a style.
pub fn entry(src: &Source, style: &str, n: usize) -> String {
    let au = authors(&src.author);
    let year = if src.year.is_empty() { "n.d.".to_string() } else { src.year.clone() };
    let pubinfo = [src.city.as_str(), src.publisher.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(": ");
    let journal = if src.journal.is_empty() {
        String::new()
    } else {
        format!(
            "{}{}{}",
            src.journal,
            if src.volume.is_empty() { String::new() } else { format!(", {}", src.volume) },
            if src.pages.is_empty() { String::new() } else { format!(", {}", src.pages) }
        )
    };
    let url = if src.url.is_empty() { String::new() } else { format!(" {}", src.url) };
    match style {
        "mla" => {
            let names = match au.len() {
                0 => String::new(),
                1 => au.first().map(|(l, f)| format!("{l}, {f}. ")).unwrap_or_default(),
                _ => au.first().map(|(l, f)| format!("{l}, {f}, et al. ")).unwrap_or_default(),
            };
            let container = if journal.is_empty() { src.publisher.clone() } else { journal };
            format!("{names}\u{201C}{}.\u{201D} {container}, {year}.{url}", src.title)
        }
        "chicago" => {
            let names = au
                .iter()
                .enumerate()
                .map(|(i, (l, f))| if i == 0 { format!("{l}, {f}") } else { format!("{f} {l}") })
                .collect::<Vec<_>>()
                .join(", and ");
            let rest = if journal.is_empty() { pubinfo } else { journal };
            format!("{names}. {year}. {}. {rest}.{url}", src.title)
        }
        "ieee" => {
            let names = au.iter().map(|(l, f)| format!("{} {l}", initials(f))).collect::<Vec<_>>().join(", ");
            let rest = if journal.is_empty() { pubinfo } else { journal };
            format!("[{n}] {names}, \u{201C}{},\u{201D} {rest}, {year}.{url}", src.title)
        }
        _ => {
            let names = au.iter().map(|(l, f)| format!("{l}, {}", initials(f))).collect::<Vec<_>>();
            let names = match names.len() {
                0 => String::new(),
                1 => names.first().cloned().unwrap_or_default(),
                _ => format!(
                    "{}, & {}",
                    names.get(..names.len() - 1).map(|x| x.join(", ")).unwrap_or_default(),
                    names.last().cloned().unwrap_or_default()
                ),
            };
            let rest = if journal.is_empty() { src.publisher.clone() } else { journal };
            format!("{names} ({year}). {}. {rest}.{url}", src.title)
        }
    }
}

/// The source `value` says, with a kind.
fn given(value: &Value) -> Result<Source, CmdError> {
    let mut src: Source = serde_json::from_value(value.clone()).map_err(|e| CmdError::Params(e.to_string()))?;
    if src.kind.is_empty() {
        src.kind = src.likely_kind().into();
    } else if !Source::KINDS.contains(&src.kind.as_str()) {
        return Err(CmdError::Params(format!("a source's `kind` is one of {}; got `{}`", Source::KINDS.join(", "), src.kind)));
    }
    Ok(src)
}

/// The source of the list that is just as `src` says; its tag may be left out.
fn same<'a>(sources: &'a [Source], src: &Source) -> Option<&'a Source> {
    sources.iter().find(|x| *x == src || (src.tag.is_empty() && Source { tag: String::new(), ..(*x).clone() } == *src))
}

/// Puts the source `value` says in the document's list and answers its tag, and what in the text does
/// not follow. With a tag the list has, it takes that one's place, and what cites it follows; without one
/// it is another source, under a tag no other has, unless the list has this very source.
fn add_source(s: &mut Session, value: &Value) -> Result<(String, Left), CmdError> {
    let mut src = given(value)?;
    if let Some(there) = same(&s.doc.sources, &src) {
        return Ok((there.tag.clone(), Left::new()));
    }
    if src.tag.is_empty() {
        src.tag = free_tag(&s.doc.sources, &src);
    }
    let tag = src.tag.clone();
    let mut left = Left::new();
    let was = lists::bibliography(s, Numbers::Shown);
    match s.doc.sources.iter_mut().find(|x| x.tag == tag) {
        Some(there) => {
            *there = src;
            left = follow(s, Some(Changed { tag: &tag, was: &was }), Numbers::Shown)?;
        }
        None => s.doc.sources.push(src),
    }
    s.touch();
    Ok((tag, left))
}

/// A tag for a new source: its first author's last name and its year, and a letter after them when
/// another source has that tag (`Chen2020`, `Chen2020a`, `Chen2020b`).
fn free_tag(sources: &[Source], src: &Source) -> String {
    let name = authors(&src.author).into_iter().next().map_or_else(|| "Source".into(), |(last, _)| last);
    let base: String = name.chars().chain(src.year.chars()).filter(|c| c.is_alphanumeric()).collect();
    let after = |n: u32| if n <= 26 { NumFormat::LowerLetter.format(n) } else { format!("z{n}") };
    let mut tags = std::iter::once(base.clone()).chain((1..).map(|n| format!("{base}{}", after(n))));
    tags.find(|tag| sources.iter().all(|x| x.tag != *tag)).unwrap_or(base)
}

fn sources(s: &mut Session, v: &Value) -> CmdResult {
    let added = v.get("add").map(|source| add_source(s, source)).transpose()?;
    if let Some(t) = p::str(v, "remove") {
        s.doc.sources.retain(|x| x.tag != t);
    }
    let list = s.doc.sources.iter().map(|source| {
        let answer = json!(source);
        // What does not follow a change is said of the source that changed.
        match &added {
            Some((tag, left)) if *tag == source.tag => told(answer, left),
            _ => answer,
        }
    });
    Ok(list.collect())
}

fn citation(s: &mut Session, v: &Value) -> CmdResult {
    let (added, left) = v.get("source").map(|source| add_source(s, source)).transpose()?.unzip();
    let tag = match p::str(v, "tag").map(str::to_string).or(added) {
        Some(tag) => tag,
        None => return Err(CmdError::Params("citation.insert: give `tag`, a source's tag as citation.sources lists it, or `source`, a new source such as {\"author\": \"Chen, Mei\", \"title\": \"Shared Spaces\", \"year\": \"2021\"}".into())),
    };
    let src = s.doc.sources.iter().find(|x| x.tag == tag).cloned().ok_or_else(|| CmdError::Params(format!("no source `{tag}`")))?;
    let pages = p::str(v, "pages").unwrap_or("").to_string();
    let n = s.doc.sources.iter().position(|x| x.tag == tag).unwrap_or(0) + 1;
    let props = s.typing_props();
    // A citation says where the selected text is from: the text stays, the citation after it.
    let at = super::after_selection(s);
    let instr = match pages.as_str() {
        "" => format!("CITATION {tag}"),
        words if words.contains(' ') => format!("CITATION {tag} \\p \"{}\"", words.replace('"', "")),
        word => format!("CITATION {tag} \\p {word}"),
    };
    let end = s.doc.insert_object(
        &at,
        InlineObject::Field { instr, result: cite(&src, style(s), n, &pages), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
        &props,
    )?;
    s.sel = Selection::caret(end);
    Ok(told(json!({"tag": tag}), &left.unwrap_or_default()))
}

/// The source's tag and the pages a citation's code names. `None` for a code that says what
/// Kition does not write (several sources in one citation, a part left out): its result stays.
fn cited(instr: &str) -> Option<(String, String)> {
    let mut words = instr.split_whitespace().peekable();
    if words.next()? != "CITATION" {
        return None;
    }
    let tag = words.next()?.to_string();
    let mut pages = String::new();
    while let Some(switch) = words.next() {
        let mut value = Vec::new();
        while let Some(word) = words.next_if(|word| !word.starts_with('\\')) {
            value.push(word);
        }
        match switch {
            // The language of the citation.
            "\\l" => {}
            "\\p" => pages = value.join(" ").trim_matches('"').to_string(),
            _ => return None,
        }
    }
    Some((tag, pages))
}

/// The paragraphs a citation may be in: those of the text and of the notes, headers, footers and text
/// boxes it has. A comment is its author's.
fn citing(doc: &Document) -> Vec<(StoryRef, Path)> {
    let comment = |story: &StoryRef| matches!(story, StoryRef::Part(id) if doc.parts.get(id).is_some_and(|part| part.kind == PartKind::Comment));
    let stories = doc.shown_stories().into_iter().filter(|story| !comment(story));
    stories.flat_map(|story| doc.para_paths(story).into_iter().map(move |path| (story, path))).collect()
}

/// What a run leaves as it was, in the words of its answer. As another program made it: `citationStyle` (the
/// citations, in a style Kition does not have), `citations` (those that name several sources) and the
/// lists it wrote ([`lists::others`]), of a table of figures maybe only the entries and not their page
/// numbers (`tableOfFiguresEntries`). As a person made it: `editedBibliography`, Kition's own.
pub type Left = Vec<&'static str>;

const STYLE: &str = "citationStyle";
const CITATIONS: &str = "citations";
const EDITED: &str = "editedBibliography";
const ENTRIES: &str = "tableOfFiguresEntries";

/// `answer` with what the run left as it was (`left`), and in words what to do about it (`note`).
pub fn told(mut answer: Value, left: &Left) -> Value {
    let mut note = Vec::new();
    if left.contains(&STYLE) {
        note.push("The citations show what they did: the document names a citation style that Kition does not have. Choose one with citation.style, and they follow the sources.".to_string());
    }
    if left.contains(&EDITED) {
        note.push("The bibliography does not follow the source: it was changed by hand, or was out of date before. field.updateAll writes it anew, without what was changed by hand.".to_string());
    }
    let made: Vec<&str> = left.iter().copied().filter(|word| ![STYLE, EDITED].contains(word)).collect();
    if !made.is_empty() {
        note.push(format!(
            "Left as another program made it: {}. For one that Kition updates, delete it and insert a new one (bibliography.insert, index.insert, tableOfFigures.insert, tableOfAuthorities.insert; citation.insert for a citation).",
            made.join(", ")
        ));
    }
    if left.contains(&ENTRIES) {
        note.push("Only the page numbers of the table of figures were updated.".to_string());
    }
    if !note.is_empty() {
        answer["left"] = json!(left);
        answer["note"] = json!(note.join(" "));
    }
    answer
}

/// How a numbered citation style counts the sources.
#[derive(Clone, Copy, PartialEq)]
enum Numbers {
    /// By their places in the document's list.
    Listed,
    /// As the citations in the text show them, whatever gave them their numbers.
    Shown,
}

/// The number of each source of the list. One whose citations show none gets the first that is free.
fn numbered(s: &Session, numbers: Numbers) -> Vec<usize> {
    let mut own = vec![None; s.doc.sources.len()];
    if numbers == Numbers::Shown {
        let paragraphs = citing(&s.doc).into_iter().filter_map(|(story, path)| s.doc.para(story, &path));
        for object in paragraphs.flat_map(|p| &p.objects) {
            let InlineObject::Field { instr, result, .. } = object else { continue };
            let digits = result.trim().strip_prefix('[').and_then(|n| n.split(|c: char| !c.is_ascii_digit()).next());
            let number = digits.and_then(|n| n.parse().ok());
            let source = cited(instr).and_then(|(tag, _)| s.doc.sources.iter().position(|x| x.tag == tag));
            if let (Some(number), Some(source)) = (number, source)
                && !own.contains(&Some(number))
                && let Some(own @ None) = own.get_mut(source)
            {
                *own = Some(number);
            }
        }
    }
    let taken: Vec<usize> = own.iter().copied().flatten().collect();
    let mut free = (1..).filter(|n| !taken.contains(n));
    own.into_iter().filter_map(|n| n.or_else(|| free.next())).collect()
}

/// Writes the citations again, those of one source (`of`) or all, and answers whether one stays as it is
/// that names more than Kition writes. A locked field keeps the result it has.
fn rewrite(s: &mut Session, of: Option<&str>, numbers: Numbers) -> Result<bool, CmdError> {
    let style = style(s).to_string();
    let counted = numbered(s, numbers);
    let mut stays = false;
    for (story, path) in citing(&s.doc) {
        let Some(p) = s.doc.para(story, &path) else { continue };
        let mut updates: Vec<(usize, String)> = Vec::new();
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Field { instr, result, locked: false, .. } = o else { continue };
            let Some((tag, pages)) = cited(instr) else {
                let mut words = instr.split_whitespace();
                stays |= words.next() == Some("CITATION") && of.is_none_or(|tag| words.any(|word| word == tag));
                continue;
            };
            if of.is_some_and(|of| of != tag) {
                continue;
            }
            let Some(at) = s.doc.sources.iter().position(|x| x.tag == tag) else { continue };
            let shown = s.doc.sources.get(at).zip(counted.get(at)).map(|(src, n)| cite(src, &style, *n, &pages));
            updates.extend(shown.filter(|shown| shown != result).map(|shown| (k, shown)));
        }
        if updates.is_empty() {
            continue;
        }
        let para = s.doc.para_mut(story, &path)?;
        for (k, r) in updates {
            if let Some(InlineObject::Field { result, .. }) = para.objects.get_mut(k) {
                *result = r;
            }
        }
        para.touch();
    }
    Ok(stays)
}

/// A source that was changed.
struct Changed<'a> {
    tag: &'a str,
    /// The entries the sources gave before.
    was: &'a [Paragraph],
}

/// The citations, those of the source that `changed` or all, and the bibliography follow the sources and their
/// style. After a changed source, which does not ask for the bibliography, one that a person changed by hand
/// stays. Answers what stays as it was.
fn follow(s: &mut Session, changed: Option<Changed<'_>>, numbers: Numbers) -> Result<Left, CmdError> {
    let bibliography = |list| list == ListField::Bibliography;
    let of = changed.as_ref().map(|changed| changed.tag);
    let mut left = Left::new();
    if kition_doc_docx::unknown_citation_style(&s.doc) {
        if shows_sources(s, of) {
            left.push(STYLE);
        }
    } else {
        // What changed in one source is nothing a citation of a numbered style shows.
        if !(of.is_some() && style(s) == "ieee") && rewrite(s, of, numbers)? {
            left.push(CITATIONS);
        }
        match &changed {
            Some(changed) if lists::follow(s, changed.was, numbers) => left.push(EDITED),
            Some(_) => {}
            None => lists::rebuild(s, bibliography, numbers),
        }
    }
    left.extend(lists::others(&s.doc, bibliography));
    Ok(left)
}

/// Writes the citations and the bibliography anew, and answers what stays as another program made it. Beside
/// a bibliography that stays the citations keep their numbers, which lead to its entries.
pub fn cite_anew(s: &mut Session) -> Result<Left, CmdError> {
    let stays = !lists::others(&s.doc, |list| list == ListField::Bibliography).is_empty();
    follow(s, None, if stays { Numbers::Shown } else { Numbers::Listed })
}

/// Writes the citations and every list made from a field anew, as asked, once the page numbers that are fields
/// have been, and answers what stays as another program made it.
pub fn update_citations(s: &mut Session) -> Result<Left, CmdError> {
    let mut left = cite_anew(s)?;
    lists::rebuild(s, |list| list != ListField::Bibliography, Numbers::Listed);
    left.extend(lists::others_updated(&s.doc));
    s.touch();
    Ok(left)
}

/// Whether the text has a citation (of the source `of`, if one is named) or a bibliography to keep up to
/// date.
fn shows_sources(s: &Session, of: Option<&str>) -> bool {
    let cites = |instr: &str| {
        let mut words = instr.split_whitespace();
        words.next() == Some("CITATION") && of.is_none_or(|tag| words.any(|word| word == tag))
    };
    let paragraphs = citing(&s.doc).into_iter().filter_map(|(story, path)| s.doc.para(story, &path));
    lists::any(&s.doc, ListField::Bibliography)
        || paragraphs.flat_map(|p| &p.objects).any(|o| matches!(o, InlineObject::Field { instr, locked: false, .. } if cites(instr)))
}

/// Generated lists (BIBLIOGRAPHY, INDEX, table of figures, TOA): a heading paragraph holding
/// the field, then entry paragraphs marked with the "GeneratedEntry" style family.
fn generated_list(s: &mut Session, instr: &str, title: &str) -> CmdResult {
    let at = delete_selection(s)?;
    if at.story != StoryRef::Body || at.path.depth() > 0 {
        return Err(CmdError::Failed("lists go in the main text".into()));
    }
    let mut head = if title.is_empty() { Paragraph::new() } else { Paragraph::with_text(title, CharProps::default()).styled("Heading1") };
    let end = head.len();
    let mut props = CharProps::default();
    mark_own(s, &mut props);
    head.insert_object(
        end,
        InlineObject::Field { instr: instr.to_string(), result: String::new(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
        &props,
    )?;
    let i = if s.doc.para_at(&at).is_some_and(|p| p.is_empty()) { at.path.last() } else { s.doc.split_paragraph(&at)?.path.last() };
    s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(head))?;
    let left = ListField::of(instr).map(|list| fill(s, list, &Pos::body(i, end))).transpose()?;
    s.touch();
    Ok(told(sel_result(s)?, &left.unwrap_or_default()))
}

/// Marks the field of a list that is put in the document, whose formatting is `props`, as Kition's own.
pub fn mark_own(s: &mut Session, props: &mut CharProps) {
    lists::mark(&mut s.doc, props);
}

/// Writes the entries of the `list` whose field was just put in at `at`; no other list is written. Answers
/// its kind if another program wrote one of them, which stays.
pub fn fill(s: &mut Session, list: ListField, at: &Pos) -> Result<Left, CmdError> {
    if list == ListField::Bibliography && kition_doc_docx::unknown_citation_style(&s.doc) {
        return Ok(vec![STYLE]);
    }
    lists::fill(s, at);
    Ok(lists::others(&s.doc, |kind| kind == list))
}

/// Writes every list made from a field anew, as asked, and answers those that stay as another program made
/// them. The bibliography of a citation style Kition does not have stays too: nobody asked for it. The citations
/// stay as they are, so the numbers of a bibliography are theirs.
pub fn update_generated(s: &mut Session) -> Result<Left, CmdError> {
    let bibliography = !kition_doc_docx::unknown_citation_style(&s.doc);
    lists::rebuild(s, |list| bibliography || list != ListField::Bibliography, Numbers::Shown);
    s.touch();
    Ok(lists::others(&s.doc, |_| true))
}

fn page_of(s: &mut Session, pos: &Pos) -> u32 {
    let l = s.layout();
    l.caret(pos).and_then(|c| l.pages.get(c.page)).map(|p| p.number).unwrap_or(1)
}

/// Whether `p` is a caption; a file may have its style by another id.
fn is_caption(doc: &Document, p: &Paragraph) -> bool {
    p.props.style.as_deref().is_some_and(|id| id == "Caption" || doc.styles.get(id).is_some_and(|style| style.name.eq_ignore_ascii_case("caption")))
}

/// Entry lines (text, hanging indent) for the list `kind` with the field code `code`.
fn entries_for(s: &mut Session, kind: ListField, code: &str, numbers: Numbers) -> Vec<(String, bool)> {
    if kind == ListField::Bibliography {
        let style = style(s).to_string();
        let cited: Vec<String> = citing(&s.doc)
            .iter()
            .filter_map(|(story, path)| s.doc.para(*story, path))
            .flat_map(|p| p.objects.iter())
            .filter_map(|o| match o {
                InlineObject::Field { instr, .. } if instr.trim_start().starts_with("CITATION") => {
                    instr.split_whitespace().nth(1).map(str::to_string)
                }
                _ => None,
            })
            .collect();
        let listed = s.doc.sources.iter().cloned().zip(numbered(s, numbers));
        let mut srcs: Vec<(Source, usize)> = listed.filter(|(x, _)| cited.is_empty() || cited.contains(&x.tag)).collect();
        if style == "ieee" {
            srcs.sort_by_key(|(_, n)| *n);
        } else {
            srcs.sort_by_key(|(x, _)| authors(&x.author).first().map(|a| a.0.to_lowercase()).unwrap_or_else(|| x.title.to_lowercase()));
        }
        return srcs.into_iter().map(|(x, n)| (entry(&x, &style, n), style != "ieee")).collect();
    }
    // Collect marks with positions.
    let mut marks: Vec<(String, Pos)> = Vec::new();
    let caption_label = code.split('"').nth(1).unwrap_or("Figure").to_string();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        if kind == ListField::Figures {
            if is_caption(&s.doc, p) && p.plain_text().starts_with(&caption_label) {
                marks.push((p.plain_text(), Pos { story: StoryRef::Body, path: path.clone(), off: 0 }));
            }
            continue;
        }
        for off in p.object_offsets() {
            if let Some(InlineObject::Field { instr, .. }) = p.object_at(off) {
                let t = instr.trim_start();
                let want = if kind == ListField::Index { "XE" } else { "TA" };
                if t.starts_with(want) {
                    let e = t.split('"').nth(1).unwrap_or("").to_string();
                    marks.push((e, Pos { story: StoryRef::Body, path: path.clone(), off }));
                }
            }
        }
    }
    let mut with_pages: Vec<(String, u32)> = marks.into_iter().map(|(e, _)| (e, 0)).collect();
    // Pages (layout once).
    let positions: Vec<Pos> = {
        let mut v = Vec::new();
        for path in s.doc.para_paths(StoryRef::Body) {
            let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
            if kind == ListField::Figures {
                if is_caption(&s.doc, p) && p.plain_text().starts_with(&caption_label) {
                    v.push(Pos { story: StoryRef::Body, path: path.clone(), off: 0 });
                }
                continue;
            }
            for off in p.object_offsets() {
                if let Some(InlineObject::Field { instr, .. }) = p.object_at(off) {
                    let want = if kind == ListField::Index { "XE" } else { "TA" };
                    if instr.trim_start().starts_with(want) {
                        v.push(Pos { story: StoryRef::Body, path: path.clone(), off });
                    }
                }
            }
        }
        v
    };
    for (i, pos) in positions.iter().enumerate() {
        let pg = page_of(s, pos);
        if let Some(x) = with_pages.get_mut(i) {
            x.1 = pg;
        }
    }
    if kind == ListField::Figures {
        return with_pages.into_iter().map(|(t, p)| (format!("{t}\t{p}"), false)).collect();
    }
    // Index / TOA: group by entry, sort, list pages.
    let mut grouped: std::collections::BTreeMap<String, Vec<u32>> = Default::default();
    for (e, p) in with_pages {
        let pages = grouped.entry(e).or_default();
        if !pages.contains(&p) {
            pages.push(p);
        }
    }
    let mut out = Vec::new();
    let mut letter = None;
    for (e, pages) in grouped {
        let first = e.chars().next().map(|c| c.to_ascii_uppercase());
        if kind == ListField::Index && first != letter {
            letter = first;
            if let Some(l) = first {
                out.push((l.to_string(), false));
            }
        }
        let list = pages.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
        out.push(if kind == ListField::Index { (format!("{e}, {list}"), true) } else { (format!("{e}\t{list}"), false) });
    }
    out
}

fn cross_ref(s: &mut Session, v: &Value) -> CmdResult {
    let to = p::str(v, "to").unwrap_or("heading");
    let targets = ref_targets(s, to);
    let index = p::u64(v, "index").and_then(|n| usize::try_from(n).ok());
    let target = match (p::str(v, "target"), index) {
        (Some(target), _) => target.to_string(),
        (None, Some(n)) => match targets.get(n) {
            Some((text, _)) => text.clone(),
            None => {
                return Err(CmdError::Params(format!(
                    "crossReference.insert: the document has {} of this kind, `index` counts from 0; got {n}",
                    targets.len()
                )));
            }
        },
        (None, None) => return Ok(Value::Array(targets.iter().map(|(t, _)| json!(t)).collect())),
    };
    // The one at the place asked for; else the first with this very text, or the first that begins with it.
    let find = |ts: Vec<(String, Pos)>| {
        let at = |test: &dyn Fn(&str) -> bool| ts.iter().position(|(text, _)| test(text));
        let placed = index.filter(|n| ts.get(*n).is_some_and(|(text, _)| *text == target));
        let chosen = placed.or_else(|| at(&|text| text == target)).or_else(|| at(&|text| text.starts_with(&target)));
        chosen.and_then(|n| ts.into_iter().nth(n))
    };
    let (text, pos) = find(targets).ok_or_else(|| CmdError::Params(format!("no {to} `{target}`")))?;
    let show = p::str(v, "show").unwrap_or("text");
    if !["text", "page", "number", "aboveBelow"].contains(&show) {
        return Err(CmdError::Params(format!("crossReference.insert: `show` is one of text, page, number, aboveBelow; got `{show}`")));
    }
    let props = s.typing_props();
    let result = match show {
        "page" => page_of(s, &pos).to_string(),
        "number" => text.split(':').next().unwrap_or(&text).trim().to_string(),
        "aboveBelow" => super::above_below::word(&s.doc, &s.sel.focus, &props, &pos).to_string(),
        _ if to == "bookmark" => super::references::bookmark_text(&s.doc, &text).unwrap_or_default(),
        _ => text.clone(),
    };
    let at = delete_selection(s)?;
    // The field points at a bookmark: the named one, or a hidden `_Ref` bookmark on the target
    // paragraph, so Update Field and other readers of the file can resolve it.
    let (name, at) = if to == "bookmark" {
        (text, at)
    } else {
        // Deleting the selection can move paragraphs: look the target up again.
        let (_, pos) = find(ref_targets(s, to)).ok_or_else(|| CmdError::Params(format!("no {to} `{target}`")))?;
        ref_bookmark(s, &pos, show == "number", at)?
    };
    let instr = match show {
        "page" => format!("PAGEREF {name} \\h"),
        "aboveBelow" => format!("REF {name} \\p \\h"),
        _ => format!("REF {name} \\h"),
    };
    let end = s.doc.insert_object(
        &at,
        InlineObject::Field { instr, result: result.clone(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
        &props,
    )?;
    s.sel = Selection::caret(end);
    Ok(json!({"inserted": result}))
}

/// Cross-reference targets of a kind: (shown text or bookmark name, position).
fn ref_targets(s: &Session, to: &str) -> Vec<(String, Pos)> {
    let mut targets: Vec<(String, Pos)> = Vec::new();
    match to {
        "bookmark" => targets = s.doc.bookmarks(),
        "figure" | "table" | "equation" => {
            let label = match to {
                "table" => "Table",
                "equation" => "Equation",
                _ => "Figure",
            };
            for path in s.doc.para_paths(StoryRef::Body) {
                if let Some(p) = s.doc.para(StoryRef::Body, &path)
                    && p.props.style.as_deref() == Some("Caption")
                    && p.plain_text().starts_with(label)
                {
                    targets.push((p.plain_text(), Pos { story: StoryRef::Body, path: path.clone(), off: 0 }));
                }
            }
        }
        _ => {
            for path in s.doc.para_paths(StoryRef::Body) {
                if let Some(p) = s.doc.para(StoryRef::Body, &path)
                    && s.doc.styles.resolve_para(&p.props).outline_level.is_some()
                    && !p.plain_text().trim().is_empty()
                {
                    targets.push((p.plain_text().trim().to_string(), Pos { story: StoryRef::Body, path: path.clone(), off: 0 }));
                }
            }
        }
    }
    targets
}

/// The hidden `_Ref` bookmark around the target paragraph at `pos` (its label and number only
/// when `number_only`), reusing one already there. Returns its name and `at` moved past the
/// bookmark marks inserted before it.
fn ref_bookmark(s: &mut Session, pos: &Pos, number_only: bool, mut at: Pos) -> Result<(String, Pos), CmdError> {
    const MARK: usize = kition_doc_doc::para::OBJ.len_utf8();
    let para = s.doc.para(pos.story, &pos.path).ok_or_else(|| CmdError::Params("cross-reference target is gone".into()))?;
    let end = if number_only { para.text.find(':').unwrap_or(para.len()) } else { para.len() };
    if let Some(InlineObject::BookmarkStart { name }) = para.object_at(0)
        && name.starts_with("_Ref")
    {
        // Reuse it when it covers the same extent: up to the colon, or the whole paragraph.
        let same = para.object_offsets().into_iter().any(|o| {
            matches!(para.object_at(o), Some(InlineObject::BookmarkEnd { name: n }) if n == name)
                && para.text.get(o.saturating_add(MARK)..).is_some_and(|rest| if number_only { rest.starts_with(':') } else { rest.is_empty() })
        });
        if same {
            return Ok((name.clone(), at));
        }
    }
    let next =
        s.doc.bookmarks().iter().filter_map(|(n, _)| n.strip_prefix("_Ref").and_then(|d| d.parse::<u64>().ok())).max().unwrap_or(0).saturating_add(1);
    let name = format!("_Ref{next:09}");
    let props = CharProps::default();
    s.doc.insert_object(&Pos { off: end, ..pos.clone() }, InlineObject::BookmarkEnd { name: name.clone() }, &props)?;
    s.doc.insert_object(&Pos { off: 0, ..pos.clone() }, InlineObject::BookmarkStart { name: name.clone() }, &props)?;
    if at.story == pos.story && at.path == pos.path {
        if at.off >= end {
            at.off = at.off.saturating_add(2 * MARK);
        } else if at.off > 0 {
            at.off = at.off.saturating_add(MARK);
        }
    }
    Ok((name, at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    #[test]
    fn citations_and_bibliography() {
        let mut s = Session::new(kition_doc_doc::Document::new());
        s.run("text.insert", &json!({"text": "Studios matter "})).unwrap();
        s.run("citation.insert", &json!({"source": {"author": "Rivera, Alex; Chen, Mei", "title": "Shared Spaces", "year": "2021", "publisher": "Harbor Books", "city": "Portland"}})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("(Rivera & Chen, 2021)"), "{}", s.doc.plain_text(StoryRef::Body));
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("bibliography.insert", &json!({})).unwrap();
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("Rivera, A., & Chen, M. (2021). Shared Spaces. Harbor Books."), "{t}");
        s.run("citation.style", &json!({"style": "mla"})).unwrap();
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("(Rivera and Chen)"), "{t}");
        let out = s.run("citation.style", &json!({"style": "ieee"})).unwrap();
        assert_eq!(out, json!({"style": "ieee"}));
        assert!(s.doc.plain_text(StoryRef::Body).contains("[1]"));
    }

    /// A source has a kind, given or by what it has, and the words for it are listed.
    #[test]
    fn a_source_has_a_kind() {
        let mut s = Session::new(kition_doc_doc::Document::new());
        for (tag, more, kind) in [
            ("A", json!({"journal": "Cities"}), "article"),
            ("B", json!({"url": "https://example.com"}), "website"),
            ("C", json!({"url": "https://example.com", "publisher": "Harbor Books"}), "book"),
            ("D", json!({}), "book"),
            ("E", json!({"kind": "film"}), "film"),
        ] {
            let mut source = more;
            source["tag"] = json!(tag);
            let list = s.run("citation.sources", &json!({ "add": source })).unwrap();
            assert_eq!(list.as_array().unwrap().last().unwrap()["kind"], kind, "{tag}");
        }
        let err = s.run("citation.sources", &json!({"add": {"tag": "F", "kind": "Book"}})).unwrap_err().to_string();
        assert!(err.contains("book, article, website, report, film, other") && err.contains("`Book`"), "{err}");
        assert_eq!(s.doc.sources.len(), 5);
    }

    /// A citation another office program made takes the new style with its pages, and one that says
    /// more than a source and its pages stays as it is.
    #[test]
    fn citations_of_other_programs_take_the_style() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Text "));
        s.run("citation.sources", &json!({"add": {"tag": "Riv21", "author": "Rivera, Alex", "title": "T", "year": "2021"}})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        for code in ["CITATION Riv21 \\l 1033", "CITATION Riv21 \\p \"4, 9\" \\l 1033", "CITATION Riv21 \\l 1033 \\m Che20"] {
            let (_, at) = s.sel.ordered();
            let field = InlineObject::Field {
                instr: code.into(),
                result: "(as it was)".into(),
                locked: false,
                code_runs: Vec::new(),
                code_fields: Vec::new(),
            };
            let end = s.doc.insert_object(&at, field, &CharProps::default()).unwrap();
            s.sel = Selection::caret(end);
        }
        s.run("citation.style", &json!({"style": "chicago"})).unwrap();
        let shown: Vec<String> = fields(&s).into_iter().map(|(_, result)| result).collect();
        assert_eq!(shown, ["(Rivera 2021)", "(Rivera 2021, 4, 9)", "(as it was)"]);
        // Kition's own code with pages in several words is one an office program reads.
        s.run("citation.insert", &json!({"tag": "Riv21", "pages": "4, 9"})).unwrap();
        assert_eq!(fields(&s).pop().unwrap(), ("CITATION Riv21 \\p \"4, 9\"".to_string(), "(Rivera 2021, 4, 9)".to_string()));
    }

    #[test]
    fn citation_style_takes_only_the_words() {
        let mut s = Session::new(kition_doc_doc::Document::new());
        for old in ["APA", "MLA", "Chicago", "IEEE", "Harvard"] {
            let err = s.run("citation.style", &json!({"style": old})).unwrap_err().to_string();
            assert!(err.contains("apa, mla, chicago, ieee") && err.contains(&format!("`{old}`")), "{err}");
        }
        assert_eq!(style(&s), "apa");
        // The style is the document's: undoing the choice takes it back with the words.
        s.run("citation.style", &json!({"style": "ieee"})).unwrap();
        assert_eq!(style(&s), "ieee");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(style(&s), "apa");
    }

    #[test]
    fn index_and_figures() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Kilns are hot.\nPresses are heavy.\nMore kilns."));
        s.run("select.text", &json!({"text": "Kilns"})).unwrap();
        s.run("index.markEntry", &json!({})).unwrap();
        s.run("select.text", &json!({"text": "Presses"})).unwrap();
        s.run("index.markEntry", &json!({})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("index.insert", &json!({})).unwrap();
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("Kilns, 1") && t.contains("Presses, 1"), "{t}");
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("caption.insert", &json!({"label": "Figure", "text": "The kiln"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("tableOfFigures.insert", &json!({})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Figure 1: The kiln\t1"));
        let list = s.run("crossReference.insert", &json!({"to": "figure"})).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        s.run("crossReference.insert", &json!({"to": "figure", "target": "Figure 1", "show": "number"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Figure 1"));
        // The number-only reference marks just "Figure 1" of the caption.
        let (name, _) = s.doc.bookmarks().into_iter().find(|(n, _)| n.starts_with("_Ref")).unwrap();
        assert_eq!(crate::cmd::references::bookmark_text(&s.doc, &name).as_deref(), Some("Figure 1"));
        assert!(fields(&s).contains(&(format!("REF {name} \\h"), "Figure 1".to_string())), "{:?}", fields(&s));
    }

    /// A source given without a tag is a new one: it takes none's place, whatever the other's author and
    /// year, and the very same source is not there twice.
    #[test]
    fn a_new_source_takes_no_others_place() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Text "));
        s.run("caret.docEnd", &json!({})).unwrap();
        let (kilns, presses) =
            (json!({"author": "Chen, Mei", "title": "Kilns", "year": "2020"}), json!({"author": "Chen, Mei", "title": "Presses", "year": "2020"}));
        assert_eq!(s.run("citation.insert", &json!({ "source": kilns })).unwrap()["tag"], "Chen2020");
        assert_eq!(s.run("citation.insert", &json!({ "source": presses })).unwrap()["tag"], "Chen2020a");
        assert_eq!(s.run("citation.insert", &json!({ "source": kilns })).unwrap()["tag"], "Chen2020");
        for title in ["Looms", "Wheels", "Ovens"] {
            s.run("citation.sources", &json!({ "add": { "title": title } })).unwrap();
        }
        let listed = |s: &Session| s.doc.sources.iter().map(|x| (x.tag.clone(), x.title.clone())).collect::<Vec<_>>();
        let all = [("Chen2020", "Kilns"), ("Chen2020a", "Presses"), ("Source", "Looms"), ("Sourcea", "Wheels"), ("Sourceb", "Ovens")];
        assert_eq!(listed(&s), all.map(|(tag, title)| (tag.to_string(), title.to_string())));
        for n in 0..30 {
            s.run("citation.sources", &json!({ "add": { "title": format!("Volume {n}") } })).unwrap();
        }
        let tags: std::collections::HashSet<String> = s.doc.sources.iter().map(|x| x.tag.clone()).collect();
        assert_eq!((s.doc.sources.len(), tags.len()), (35, 35), "each has a tag of its own");
    }

    /// A source that is given again under its tag keeps its place in the list, and what cites it in the
    /// text and the bibliography follow.
    #[test]
    fn a_changed_source_keeps_its_place_and_its_citations_follow() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Text "));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("citation.style", &json!({"style": "ieee"})).unwrap();
        for (author, title) in [("Chen, Mei", "Kilns"), ("Rivera, Alex", "Harbors"), ("Okoro, Ada", "Tides")] {
            s.run("citation.insert", &json!({"source": {"author": author, "title": title, "year": "2020"}})).unwrap();
        }
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("bibliography.insert", &json!({})).unwrap();
        let shown =
            |s: &Session| fields(s).into_iter().filter(|(code, _)| code.starts_with("CITATION")).map(|(_, result)| result).collect::<Vec<_>>();
        assert_eq!(shown(&s), ["[1]", "[2]", "[3]"]);
        s.run("citation.sources", &json!({"add": {"tag": "Chen2020", "author": "Chen, Mei", "title": "Kilns and Ovens", "year": "2022"}})).unwrap();
        assert_eq!(s.doc.sources.iter().map(|x| x.tag.as_str()).collect::<Vec<_>>(), ["Chen2020", "Rivera2020", "Okoro2020"]);
        assert_eq!(shown(&s), ["[1]", "[2]", "[3]"]);
        let text = s.doc.plain_text(StoryRef::Body);
        assert!(text.contains("Kilns and Ovens") && text.contains("2022"), "the bibliography follows: {text}");
        s.run("citation.style", &json!({"style": "apa"})).unwrap();
        s.run("citation.sources", &json!({"add": {"tag": "Rivera2020", "author": "Rivera, Ana", "title": "Harbors", "year": "2021"}})).unwrap();
        assert_eq!(shown(&s), ["(Chen, 2022)", "(Rivera, 2021)", "(Okoro, 2020)"]);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(shown(&s), ["(Chen, 2022)", "(Rivera, 2020)", "(Okoro, 2020)"], "one step");
    }

    /// A document with these headings, and a last paragraph where the caret is.
    fn headings(titles: &[&str], last: &str) -> Session {
        let mut s = Session::new(kition_doc_doc::Document::from_text(&format!("{}\n{last}", titles.join("\n"))));
        for n in 0..titles.len() {
            let pos = json!({"story": "body", "path": [n], "off": 0});
            s.run("caret.set", &json!({ "pos": pos })).unwrap();
            s.run("paragraph.style", &json!({"style": "Heading 1"})).unwrap();
        }
        s.run("caret.docEnd", &json!({})).unwrap();
        s
    }

    /// The paragraph each cross-reference in the text points at, and what it shows.
    fn referred(s: &Session) -> Vec<(usize, String)> {
        let marks = s.doc.bookmarks();
        let codes = fields(s).into_iter().filter(|(code, _)| code.contains("_Ref"));
        codes
            .map(|(code, result)| {
                let name = code.split_whitespace().nth(1).unwrap().to_string();
                (marks.iter().find(|(mark, _)| *mark == name).unwrap().1.path.last(), result)
            })
            .collect()
    }

    /// A reference goes to the heading that has the very text, before one that only begins with it, and
    /// to the one meant of two with the same text.
    #[test]
    fn a_cross_reference_goes_to_the_heading_that_was_chosen() {
        let mut s = headings(&["Results and discussion", "Results", "Methods", "Results"], "See ");
        let list = s.run("crossReference.insert", &json!({"to": "heading"})).unwrap();
        assert_eq!(list, json!(["Results and discussion", "Results", "Methods", "Results"]));
        for params in [
            json!({"target": "Results"}),
            json!({"target": "Results", "index": 3}),
            json!({"index": 3}),
            json!({"target": "Results and"}),
            // The list changed since it was asked for: the text says which.
            json!({"target": "Methods", "index": 1}),
        ] {
            s.run("crossReference.insert", &params).unwrap();
        }
        let told: Vec<(usize, String)> =
            [(1, "Results"), (3, "Results"), (3, "Results"), (0, "Results and discussion"), (2, "Methods")].map(|(n, t)| (n, t.to_string())).to_vec();
        assert_eq!(referred(&s), told);
        let none = s.run("crossReference.insert", &json!({"index": 9})).unwrap_err().to_string();
        assert!(none.contains("has 4"), "{none}");
    }

    /// Above and below are in the language of the text, and an update of the fields looks again where the
    /// place is.
    #[test]
    fn above_and_below_are_in_the_texts_language_and_stay() {
        let mut s = headings(&["Results"], "See ");
        let insert = json!({"target": "Results", "show": "aboveBelow"});
        s.run("crossReference.insert", &insert).unwrap();
        for (language, word) in [("es-ES", "más arriba"), ("uk-UA", "вище"), ("sr-Latn-RS", "iznad"), ("sr-Cyrl-RS", "изнад"), ("fi-FI", "above")]
        {
            s.run("text.newParagraph", &json!({})).unwrap();
            s.run("spelling.language", &json!({ "lang": language })).unwrap();
            assert_eq!(s.run("crossReference.insert", &insert).unwrap(), json!({ "inserted": word }), "{language}");
        }
        let before = referred(&s);
        assert!(fields(&s).iter().all(|(code, _)| code.ends_with("\\p \\h")), "{:?}", fields(&s));
        s.run("field.updateAll", &json!({})).unwrap();
        assert_eq!(referred(&s), before, "an update keeps what they show");
        // The heading moves behind them.
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        let heading = s.doc.remove_block(StoryRef::Body, &Path::top(0)).unwrap();
        let end = s.doc.body.len();
        s.doc.insert_block(StoryRef::Body, &Path::top(end), heading).unwrap();
        s.run("field.updateAll", &json!({})).unwrap();
        let shown: Vec<String> = referred(&s).into_iter().map(|(_, shown)| shown).collect();
        assert_eq!(shown, ["below", "más abajo", "нижче", "ispod", "испод", "below"]);
    }

    /// A text in East Asian letters says above and below in its own language, whatever its runs name for
    /// their Latin letters.
    #[test]
    fn above_and_below_follow_the_letters_of_the_text() {
        for (text, word) in [
            ("\u{8BF7}\u{770B}\u{7ED3}\u{679C}", "\u{4E0A}\u{65B9}"),
            ("\u{3053}\u{3061}\u{3089}", "\u{4E0A}"),
            ("\u{BCF4}\u{C138}\u{C694}", "\u{C704}"),
        ] {
            let mut s = headings(&["Results"], text);
            let shown = s.run("crossReference.insert", &json!({"target": "Results", "show": "aboveBelow"})).unwrap();
            assert_eq!(shown, json!({ "inserted": word }), "{text}");
        }
    }

    /// What a dialog asks before anything is chosen (the sources, the places a reference can point at, the notes'
    /// numbering) leaves no undo step and the document as it was.
    #[test]
    fn a_list_asked_for_is_no_edit() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Kilns\nSee here."));
        s.run("citation.sources", &json!({"add": {"tag": "A", "title": "Kilns"}})).unwrap();
        let (rev, steps) = (s.rev(), s.undo_step());
        assert_eq!(s.run("citation.sources", &json!({})).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(s.run("crossReference.insert", &json!({"to": "heading"})).unwrap(), json!([]));
        assert_eq!(s.run("footnote.options", &json!({})).unwrap()["footnoteFormat"], "decimal");
        assert_eq!((s.rev(), s.undo_step()), (rev, steps));
        // With a value they edit, one step each.
        s.run("footnote.options", &json!({"footnoteFormat": "lowerRoman"})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.run("footnote.options", &json!({})).unwrap()["footnoteFormat"], "decimal");
        assert_eq!(s.doc.sources.len(), 1);
    }

    /// Field instructions and results in the body, in order.
    fn fields(s: &Session) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for path in s.doc.para_paths(StoryRef::Body) {
            for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
                if let InlineObject::Field { instr, result, .. } = o {
                    out.push((instr.clone(), result.clone()));
                }
            }
        }
        out
    }

    #[test]
    fn cross_references_point_at_real_bookmarks() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Kilns\nSee here."));
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("style.apply", &json!({"style": "Heading 1"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("crossReference.insert", &json!({"to": "heading", "target": "Kilns"})).unwrap();
        // The heading gets a hidden bookmark, and the REF field names it (not a literal `_Ref`).
        let marks = s.doc.bookmarks();
        assert_eq!(marks.len(), 1, "{marks:?}");
        let name = marks[0].0.clone();
        assert!(name.starts_with("_Ref") && name.len() > 4, "{name}");
        assert_eq!(marks[0].1.path, s.doc.para_paths(StoryRef::Body)[0]);
        assert_eq!(fields(&s), vec![(format!("REF {name} \\h"), "Kilns".to_string())]);
        // A second reference to the same heading reuses the bookmark.
        s.run("crossReference.insert", &json!({"to": "heading", "target": "Kilns", "show": "page"})).unwrap();
        assert_eq!(s.doc.bookmarks().len(), 1);
        assert_eq!(fields(&s)[1], (format!("PAGEREF {name} \\h"), "1".to_string()));
        // Update Field follows the heading's new text.
        s.run("select.text", &json!({"text": "ilns"})).unwrap();
        s.run("text.insert", &json!({"text": "ILNS"})).unwrap();
        s.run("field.updateAll", &json!({})).unwrap();
        assert_eq!(fields(&s)[0].1, "KILNS");
        assert!(s.doc.plain_text(StoryRef::Body).ends_with("See here.KILNS1"), "{}", s.doc.plain_text(StoryRef::Body));
    }

    #[test]
    fn cross_reference_to_a_bookmark_shows_its_text() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Kilns are hot.\nSee "));
        s.run("select.text", &json!({"text": "Kilns"})).unwrap();
        s.run("bookmark.insert", &json!({"name": "Spot"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("crossReference.insert", &json!({"to": "bookmark", "target": "Spot"})).unwrap();
        assert_eq!(s.doc.bookmarks().len(), 1, "no extra bookmark for a named one");
        assert_eq!(fields(&s), vec![("REF Spot \\h".to_string(), "Kilns".to_string())]);
    }

    #[test]
    fn cross_reference_inside_its_own_target_paragraph() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("Kilns"));
        s.run("style.apply", &json!({"style": "Heading 1"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("crossReference.insert", &json!({"to": "heading", "target": "Kilns"})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "KilnsKilns");
        // The field sits after the bookmark, so it doesn't mark itself.
        let name = s.doc.bookmarks()[0].0.clone();
        assert_eq!(crate::cmd::references::bookmark_text(&s.doc, &name).as_deref(), Some("Kilns"));
    }
}
