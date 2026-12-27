//! What a command does with the paragraphs a step's `on` names.
//!
//! `on` selects from the first named paragraph's start to the last one's end (`context`), and a
//! command acts on a selection. When other paragraphs are between the named ones, that selection
//! holds them too, and they were not named: a command that sets formatting ([`EACH`]) then acts on
//! each run of neighbouring named paragraphs in turn, as one step, and any other command that acts
//! on the selection is refused, naming the paragraphs between. `edit.replace` looks for its text in the
//! named paragraphs and in no other. A command that sets a section's page
//! ([`SECTIONS`]) acts on each section one of the named paragraphs is in, in turn.
//!
//! A command that puts something new in the document ([`INSERTS`]) replaces the selected text, as
//! typing does. The named paragraphs only say where: it acts at the end of the last one, and their
//! text stays. Typing and pasting (`text.insert`, `edit.paste`, `edit.pasteSpecial`) replace them,
//! and a range in `on` is the text to replace.
//!
//! A table's id in `on` names every paragraph of its cells, for the commands that act on the whole
//! table ([`WHOLE_TABLE`]) or on the formatting in it ([`IN_A_TABLE`], [`EACH`]). Any other command
//! is refused: it would write into the first cell, or empty the cells one by one.
//!
//! `paragraph.delete` takes paragraphs away whole, so a range of one is refused: `text.delete` does that.
use kition_doc_engine::Selection;
use kition_doc_engine::cmd::cells;
use kition_doc_engine::doc::{Document, Paragraph, Path, Pos, StoryRef, ids};
use serde_json::Value;

use crate::DocDocument;

/// The paragraphs a step's `on` names whole, those of the tables it names among them.
#[derive(Clone, Debug)]
pub(crate) struct NamedParagraphs {
    /// The selection they make: from the first one's start to the last one's end.
    pub(crate) selection: Selection,
    /// Their runs of neighbours, each as its first and its last paragraph.
    runs: Vec<(Pos, Pos)>,
    /// The ids of the paragraphs the selection holds besides them.
    between: Vec<String>,
    /// The paragraphs themselves, in document order.
    paragraphs: Vec<Pos>,
    /// The ids of the tables named.
    tables: Vec<String>,
}

/// The commands that do the same to every paragraph and character they act on, wherever each is:
/// they run on each run of the named paragraphs.
const EACH: &[&str] = &[
    "format.set",
    "format.clear",
    "format.resetChar",
    "format.changeCase",
    "paragraph.set",
    "paragraph.delete",
    "horizontalLine.insert",
    "toc.addText",
    "spelling.language",
    "style.inspectorClear",
];

/// The commands that set the page of the section the selection is in: they run on each section a
/// named paragraph is in, and leave those between.
const SECTIONS: &[&str] = &[
    "page.borders",
    "page.columns",
    "page.differentFirstPage",
    "page.lineNumbers",
    "page.linkToPrevious",
    "page.margins",
    "page.orientation",
    "page.pageNumberFormat",
    "page.pageSetup",
    "page.size",
    "page.verticalAlign",
];

/// The commands that act on the whole table the selection is in, whichever of its cells are named.
const WHOLE_TABLE: &[&str] =
    &["table.autofit", "table.deleteTable", "table.distributeColumns", "table.distributeRows", "table.look", "table.style", "table.toText"];

/// The commands that set the formatting of the cells they act on: of every cell of a table named.
const IN_A_TABLE: &[&str] =
    &["table.borders", "table.cellAlign", "table.properties", "table.shading", "table.textDirection", "format.state", "paragraph.dialog"];

/// The commands that put something new where the caret is.
const INSERTS: &[&str] = &[
    "bibliography.insert",
    "caption.insert",
    "citation.insert",
    "crossReference.insert",
    "endnote.insert",
    "field.insert",
    "field.insertDateTime",
    "field.insertDocProperty",
    "footnote.insert",
    "index.insert",
    "mailMerge.addressBlock",
    "mailMerge.greetingLine",
    "mailMerge.insertField",
    "mailMerge.rules",
    "object.insert",
    "page.break",
    "page.insertBlank",
    "pageNumber.insert",
    "signatureLine.insert",
    "symbol.insert",
    "table.insert",
    "tableOfAuthorities.insert",
    "tableOfFigures.insert",
    "text.insertFromFile",
    "text.nbHyphen",
    "text.nbsp",
    "text.newParagraph",
    "text.optionalHyphen",
    "toc.insert",
];

/// How many of the paragraphs between the named ones a refusal names.
const SHOWN: usize = 3;

impl NamedParagraphs {
    /// The paragraphs `named` (of one story, in document order, each once), those of `tables` among
    /// them, and the selection of them. None when there are none.
    pub(crate) fn new(doc: &Document, named: &[Pos], tables: Vec<String>) -> Option<Self> {
        let (first, last) = (named.first()?, named.last()?);
        let selection = Selection { anchor: first.clone(), focus: Pos { off: doc.para_at(last).map_or(0, Paragraph::len), ..last.clone() } };
        let block = cells::of(doc, &selection);
        // The paragraphs a command on that selection acts on: those of the block of cells it is,
        // or all from the first to the last.
        let covered: Vec<Path> = match &block {
            Some(block) => block.ranges(doc).iter().flat_map(|(a, b)| doc.paths_between(a, b)).collect(),
            None => doc.paths_between(&selection.anchor, &selection.focus),
        };
        let between: Vec<String> = covered
            .iter()
            .filter(|path| named.binary_search_by(|at| at.path.cmp(path)).is_err())
            .map(|path| doc.para(first.story, path).and_then(|p| p.props.para_id).map(ids::paragraph).unwrap_or_default())
            .collect();
        if between.is_empty() {
            return Some(Self { runs: vec![(first.clone(), last.clone())], selection, between, paragraphs: named.to_vec(), tables });
        }
        let mut runs: Vec<(Pos, Pos)> = Vec::new();
        for at in named {
            match runs.last_mut().filter(|(_, last)| neighbours(doc, last, at)) {
                Some((_, last)) => *last = at.clone(),
                None => runs.push((at.clone(), at.clone())),
            }
        }
        Some(Self { selection, runs, between, paragraphs: named.to_vec(), tables })
    }

    /// The named paragraphs of the body by the section they are in: the first and the last of each.
    /// None in a header, footer or note, which is no part of one section.
    fn by_section(&self, doc: &Document) -> Vec<(Pos, Pos)> {
        if self.selection.anchor.story != StoryRef::Body {
            return Vec::new();
        }
        let ends: Vec<usize> = doc.sections().iter().map(|(end, _)| *end).collect();
        let mut sections: Vec<(usize, (Pos, Pos))> = Vec::new();
        for at in &self.paragraphs {
            let block = at.path.0.first().copied().unwrap_or(0) as usize;
            let section = ends.iter().position(|end| block <= *end).unwrap_or(0);
            match sections.last_mut().filter(|(of, _)| *of == section) {
                Some((_, (_, last))) => *last = at.clone(),
                None => sections.push((section, (at.clone(), at.clone()))),
            }
        }
        sections.into_iter().map(|(_, stretch)| stretch).collect()
    }
}

/// Whether paragraph `b` follows `a` with none between them, in the same cell if they are in one
/// table: a selection of both holds nothing else.
fn neighbours(doc: &Document, a: &Pos, b: &Pos) -> bool {
    cells::of(doc, &Selection { anchor: a.clone(), focus: b.clone() }).is_none() && doc.paths_between(a, b).len() == 2
}

/// Whether `command` with `params` puts something new after the paragraphs `named`: one of
/// [`INSERTS`], or a command that does so with these parameters.
fn inserts(command: &str, params: &Value, named: &NamedParagraphs) -> bool {
    let given = |pointer: &str| params.pointer(pointer).filter(|value| !value.is_null());
    match command {
        // A floating object (at a point of a page, or wrapped) replaces no text: the engine
        // anchors it in the first paragraph.
        "drawing.insert" => {
            given("/frame/x").is_none() && given("/frame/y").is_none() && given("/placement/wrap").is_none_or(|wrap| wrap.as_str() == Some("inline"))
        }
        // Without an equation given, the selected text becomes one.
        "equation.insert" => ["/linear", "/latex", "/builtin", "/id"].iter().any(|form| given(form).is_some()),
        // `save` keeps the selected text as a building block.
        "quickPart.insert" => given("/insert").is_some() && given("/save").is_none(),
        // Over several paragraphs a tab indents them.
        "text.tab" => named.selection.anchor.path == named.selection.focus.path,
        _ => INSERTS.contains(&command),
    }
}

impl DocDocument {
    /// Has `command` act on the paragraphs the step's `on` names and on no other, or says why it
    /// cannot. Nothing when `on` names none, or the selection is no longer the one it made.
    pub(crate) fn aim(&mut self, command: &str, params: &Value) -> Result<(), String> {
        let mut session = self.session.borrow_mut();
        session.act_on_each(Vec::new());
        let named = self.context_selection.as_ref() == Some(&session.sel);
        session.act_on_named(named);
        if command == "paragraph.delete"
            && let Some(range) = &self.context_range
        {
            return Err(format!(
                "invalid_params: paragraph.delete deletes paragraphs whole, and `on` gives a range of `{0}`: name the paragraph by its id (`\"on\": [\"{0}\"]`), or delete the range with text.delete",
                range.id
            ));
        }
        let Some(named) = self.context_paragraphs.as_ref().filter(|named| named.selection == session.sel) else { return Ok(()) };
        if let Some(table) = named.tables.first()
            && crate::agent::needs_place(command, params)
            && (command == "paragraph.delete" || ![WHOLE_TABLE, IN_A_TABLE, EACH].iter().any(|commands| commands.contains(&command)))
        {
            return Err(format!(
                "invalid_params: {command}: `on` names a table (`{table}`), and this command acts on paragraphs: give those of the cells it is for, as doc_inspect with `target: {{\"id\": \"{table}\"}}` lists them (table.deleteTable deletes a table)"
            ));
        }
        if command == "edit.replace" {
            session.act_on_paragraphs(named.paragraphs.clone());
            return Ok(());
        }
        if inserts(command, params, named) {
            let end = session.sel.focus.clone();
            session.sel = Selection::caret(end);
            return Ok(());
        }
        let whole = ["apply", "applyTo"].iter().any(|name| params.get(*name).and_then(Value::as_str).is_some_and(|to| to != "section"));
        if SECTIONS.contains(&command) && !whole {
            let sections = named.by_section(&session.doc);
            if sections.len() > 1 {
                session.act_on_each(sections);
            }
            return Ok(());
        }
        if named.between.is_empty() {
            return Ok(());
        }
        if EACH.contains(&command) {
            session.act_on_each(named.runs.clone());
            return Ok(());
        }
        let on_objects = ["ids", "id"].iter().any(|name| params.get(*name).is_some_and(|value| !value.is_null()));
        let on_the_table = WHOLE_TABLE.contains(&command) && cells::block(&session).is_some();
        if on_objects || on_the_table || !crate::agent::needs_place(command, params) {
            return Ok(());
        }
        let mut between = named.between.iter().take(SHOWN).map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
        if let Some(more) = named.between.len().checked_sub(SHOWN).filter(|more| *more > 0) {
            between.push_str(&format!(" and {more} more"));
        }
        Err(format!(
            "invalid_params: {command}: `on` names paragraphs with others between them ({between}), and this command acts on one stretch of the document: give each run of neighbouring paragraphs a step of its own, or name those between too"
        ))
    }
}
