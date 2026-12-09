//! What an agent sees of the kit: one way to do each thing (2026-12-09). The editor keeps every
//! command (the ribbon, the menus, the keys and the caret are a person's); an agent is offered one
//! command per effect and one written form per value, and is told the kept one when it uses
//! another:
//!
//! - [`WITHHELD`]: the commands a kept one replaces, each with what an agent uses instead. A
//!   process that serves a host's agents (`kition-doc`) does not list them, and lists each id as a
//!   keyword of the command that replaces it, so the host's "did you mean" names that one; the
//!   manifest's `agent.exclude` lists them for the hosts that read it; and a call made as an agent
//!   ([`kition_doc_engine::Origin`] of kind agent) is refused naming the kept command.
//! - [`check`]: the forms an agent call may not use: a paragraph by its index or path (only by its
//!   id, `{"para": "p…", "off": n}`), an object by a JSON number (only by the string the reads
//!   answer), `id` and `ids` crossed, a comment by its session number, a style by its name, a line
//!   break inside `text.insert`, a shape moved with the picture commands, and the selection the
//!   call did not set: a command that acts where the caret is runs only after the call names the
//!   place (`on`, or a `select.range` step earlier in the same call).
//! - [`answer`]: what the kit answers an agent names things the same way: a position as
//!   `{"para", "off"}`, a new paragraph, table or comment by its id, a comment by its tool id.
//!
//! The list is data, not code, so that it can move into the SDK's shared declaration of what a
//! kit offers agents.

use kition_doc_engine::doc::{Block, Document, InlineObject, Pos};
use serde_json::{Map, Value, json};

/// The commands an agent is not offered, and what it uses instead (the first word is the kept
/// command's id).
pub const WITHHELD: &[(&str, &str)] = &[
    // Drawing objects: `drawing.*` (shared with Slide and Sheet).
    ("shape.insert", "drawing.insert {\"kind\": \"shape\", \"geometry\": {\"preset\": \"rect\"}, \"frame\", \"placement\"}"),
    ("textBox.insert", "drawing.insert {\"kind\": \"textBox\", \"text\": {\"paragraphs\": [...]}}"),
    ("chart.insert", "drawing.insert {\"kind\": \"chart\", \"chart\": {\"kind\", \"categories\", \"series\"}}"),
    ("artText.insert", "drawing.insert {\"kind\": \"textBox\", \"warp\"}"),
    ("shape.fill", "drawing.format {\"ids\", \"fill\"}"),
    ("shape.outline", "drawing.format {\"ids\", \"stroke\"}"),
    ("shape.change", "drawing.format {\"ids\", \"geometry\": {\"preset\"}}"),
    ("arrange.group", "drawing.group {\"ids\"}"),
    ("arrange.ungroup", "drawing.ungroup {\"ids\"}"),
    ("select.addObject", "drawing.group {\"ids\"} (name the objects by id)"),
    ("select.objects", "drawing.group {\"ids\"} (name the objects by id)"),
    ("ink.pen", "drawing.ink {\"placement\": {\"page\"}, \"strokes\"}"),
    ("ink.pencil", "drawing.ink {\"placement\": {\"page\"}, \"strokes\"}"),
    ("ink.highlighter", "drawing.ink {\"placement\": {\"page\"}, \"strokes\"}"),
    ("ink.select", "drawing.describe {} (every drawing object with its id)"),
    ("ink.state", "drawing.describe {} (every drawing object with its id)"),
    ("ink.shape", "drawing.insert {\"kind\": \"shape\"}"),
    ("ink.stroke", "drawing.ink {\"placement\": {\"page\"}, \"strokes\"}"),
    ("ink.erase", "drawing.erase {\"placement\": {\"page\"}, \"path\"}"),
    ("ink.eraser", "drawing.erase {\"placement\": {\"page\"}, \"path\"}"),
    // Writing text: `text.insert` where `select.range` put the caret, `paragraph.insert` for a new paragraph.
    ("paragraph.text", "text.insert {\"text\"} after a select.range step over the paragraph's text"),
    ("file.setText", "text.insert {\"text\"} after a select.range step, or paragraph.insert {\"after\": \"p…\", \"text\"}"),
    ("edit.pasteText", "text.insert {\"text\"} (text with paragraph breaks: edit.pasteSpecial {\"as\": \"text\", \"text\"})"),
    ("edit.pasteMerge", "text.insert {\"text\"} (text with paragraph breaks: edit.pasteSpecial {\"as\": \"text\", \"text\"})"),
    // Character formatting: `format.set {props}`, as format.state reads `props`.
    ("format.bold", "format.set {\"props\": {\"bold\": true}}"),
    ("format.italic", "format.set {\"props\": {\"italic\": true}}"),
    ("format.underline", "format.set {\"props\": {\"underline\": true, \"underlineStyle\": \"single\"}}"),
    ("format.doubleUnderline", "format.set {\"props\": {\"underline\": true, \"underlineStyle\": \"double\"}}"),
    ("format.wordUnderline", "format.set {\"props\": {\"underline\": true, \"underlineStyle\": \"words\"}}"),
    ("format.strikethrough", "format.set {\"props\": {\"strikethrough\": \"single\"}}"),
    ("format.doubleStrikethrough", "format.set {\"props\": {\"strikethrough\": \"double\"}}"),
    ("format.border", "format.set {\"props\": {\"border\"}} (format.state reads it)"),
    ("format.subscript", "format.set {\"props\": {\"baseline\"}} (format.state reads it)"),
    ("format.superscript", "format.set {\"props\": {\"baseline\"}} (format.state reads it)"),
    ("format.allCaps", "format.set {\"props\": {\"caps\": \"all\"}}"),
    ("format.smallCaps", "format.set {\"props\": {\"caps\": \"small\"}}"),
    ("format.hidden", "format.set {\"props\": {\"hidden\": true}}"),
    ("format.outline", "format.set {\"props\": {\"hollow\": true}}"),
    ("format.shadow", "format.set {\"props\": {\"shadow\": true}}"),
    ("format.emboss", "format.set {\"props\": {\"emboss\": true}}"),
    ("format.engrave", "format.set {\"props\": {\"engrave\": true}}"),
    ("format.fontName", "format.set {\"props\": {\"fontFamily\": \"Georgia\"}}"),
    ("format.fontSize", "format.set {\"props\": {\"fontSize\": 14}}"),
    ("format.color", "format.set {\"props\": {\"color\": {\"rgb\": \"#C00000\"}}}"),
    ("format.highlight", "format.set {\"props\": {\"highlight\": {\"rgb\": \"#FFFF00\"}}}"),
    ("format.shading", "format.set {\"props\": {\"shading\"}} (format.state reads it)"),
    ("format.spacing", "format.set {\"props\": {\"spacing\"}} (format.state reads it)"),
    ("format.scale", "format.set {\"props\": {\"scale\"}} (format.state reads it)"),
    ("format.position", "format.set {\"props\": {\"position\"}} (format.state reads it)"),
    ("format.charStyle", "format.set {\"props\": {\"style\": \"<character style id>\"}}"),
    ("format.increaseFontSize", "format.set {\"props\": {\"fontSize\"}}"),
    ("format.decreaseFontSize", "format.set {\"props\": {\"fontSize\"}}"),
    ("format.increaseFontSizeByOne", "format.set {\"props\": {\"fontSize\"}}"),
    ("format.decreaseFontSizeByOne", "format.set {\"props\": {\"fontSize\"}}"),
    ("edit.formatPainter", "format.state, then format.set with the props it read"),
    ("edit.copyFormat", "format.state, then format.set with the props it read"),
    ("edit.pasteFormat", "format.set with the props format.state read"),
    // Paragraph properties: `paragraph.set {props}`, as paragraph.dialog reads `props`.
    ("format.alignLeft", "paragraph.set {\"props\": {\"align\": \"left\"}}"),
    ("format.alignCenter", "paragraph.set {\"props\": {\"align\": \"center\"}}"),
    ("format.alignRight", "paragraph.set {\"props\": {\"align\": \"right\"}}"),
    ("format.justify", "paragraph.set {\"props\": {\"align\": \"justify\"}}"),
    ("paragraph.distribute", "paragraph.set {\"props\": {\"align\": \"justify\", \"justifyBy\"}} (paragraph.dialog reads both)"),
    ("paragraph.align", "paragraph.set {\"props\": {\"align\"}}"),
    ("paragraph.rtl", "paragraph.set {\"props\": {\"bidi\": true}}"),
    ("paragraph.ltr", "paragraph.set {\"props\": {\"bidi\": false}}"),
    ("paragraph.indents", "paragraph.set {\"props\": {\"indentLeft\", \"indentRight\", \"indentFirst\"}}"),
    ("paragraph.indent", "paragraph.set {\"props\": {\"indentLeft\"}}"),
    ("paragraph.outdent", "paragraph.set {\"props\": {\"indentLeft\"}}"),
    ("paragraph.hangingIndent", "paragraph.set {\"props\": {\"indentFirst\"}} (negative: hanging)"),
    ("paragraph.removeHanging", "paragraph.set {\"props\": {\"indentFirst\": 0}}"),
    ("paragraph.lineSpacing", "paragraph.set {\"props\": {\"lineSpacing\"}}"),
    ("paragraph.single", "paragraph.set {\"props\": {\"lineSpacing\": 1}}"),
    ("paragraph.oneAndHalf", "paragraph.set {\"props\": {\"lineSpacing\": 1.5}}"),
    ("paragraph.double", "paragraph.set {\"props\": {\"lineSpacing\": 2}}"),
    ("paragraph.spacing", "paragraph.set {\"props\": {\"spaceBefore\", \"spaceAfter\"}}"),
    ("paragraph.addSpaceBefore", "paragraph.set {\"props\": {\"spaceBefore\"}}"),
    ("paragraph.removeSpaceAfter", "paragraph.set {\"props\": {\"spaceAfter\": 0}}"),
    ("paragraph.keepNext", "paragraph.set {\"props\": {\"keepNext\": true}}"),
    ("paragraph.keepLines", "paragraph.set {\"props\": {\"keepLines\": true}}"),
    ("paragraph.pageBreakBefore", "paragraph.set {\"props\": {\"pageBreakBefore\": true}}"),
    ("paragraph.widowControl", "paragraph.set {\"props\": {\"widowControl\": true}}"),
    ("paragraph.asianTypography", "paragraph.set {\"props\": {\"kinsoku\", \"overflowPunct\", \"topLinePunct\", \"autoSpaceDe\", \"autoSpaceDn\"}}"),
    ("paragraph.tabs", "paragraph.set {\"props\": {\"tabs\"}} (the whole list, as paragraph.dialog reads it)"),
    ("paragraph.outlineLevel", "paragraph.set {\"props\": {\"outlineLevel\"}}"),
    ("paragraph.shading", "paragraph.set {\"props\": {\"shading\"}}"),
    ("paragraph.borders", "paragraph.set {\"props\": {\"borders\"}}"),
    ("dropCap.set", "paragraph.set {\"props\": {\"dropCap\"}}"),
    ("paragraph.style", "paragraph.set {\"props\": {\"style\": \"Heading1\"}} (the style's id)"),
    ("paragraph.normal", "paragraph.set {\"props\": {\"style\": \"Normal\"}}"),
    ("paragraph.heading1", "paragraph.set {\"props\": {\"style\": \"Heading1\"}}"),
    ("paragraph.heading2", "paragraph.set {\"props\": {\"style\": \"Heading2\"}}"),
    ("paragraph.heading3", "paragraph.set {\"props\": {\"style\": \"Heading3\"}}"),
    ("style.apply", "paragraph.set {\"props\": {\"style\": \"<style id>\"}}"),
    // Breaks.
    ("text.pageBreak", "page.break {\"kind\": \"page\"}"),
    ("page.insertBreak", "page.break {\"kind\": \"page\"}"),
    ("text.columnBreak", "page.break {\"kind\": \"column\"}"),
    ("text.lineBreak", "page.break {\"kind\": \"textWrapping\"}"),
    // The caret and the selection: a step names its place (`select.range`, `on`).
    ("caret.left", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.right", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.up", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.down", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.wordLeft", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.wordRight", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.home", "select.range {\"anchor\": {\"para\", \"off\": 0}, \"focus\": {\"para\", \"off\": 0}}"),
    ("caret.end", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.paraUp", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.paraDown", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.pageUp", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.pageDown", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.docStart", "select.range {\"anchor\": {\"para\", \"off\": 0}, \"focus\": {\"para\", \"off\": 0}}"),
    ("caret.docEnd", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.pastCitation", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("caret.set", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("edit.goto", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("select.word", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("select.sentence", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("select.paragraph", "select.range over the paragraph's text, or a step's \"on\": [\"p…\"] (the paragraph's id)"),
    ("select.line", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("select.collapse", "select.range with \"anchor\" equal to \"focus\""),
    ("select.extend", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    ("select.similar", "select.range {\"anchor\": {\"para\", \"off\"}, \"focus\": {\"para\", \"off\"}}"),
    (
        "edit.selectAll",
        "select.range from the first paragraph's start to the last one's end, or a step's \"on\" with the paragraph ids doc_inspect lists",
    ),
    ("table.selectTable", "select.range into one of the table's cells (doc_inspect lists their ids in details.blocks[].cells)"),
    ("table.selectRow", "select.range into the row's cell (doc_inspect lists the cells' ids in details.blocks[].cells)"),
    ("table.selectCell", "select.range into the cell (doc_inspect lists the cells' ids in details.blocks[].cells)"),
    ("text.backspace", "text.delete after a select.range step over the characters"),
    ("text.deleteWordBack", "text.delete after a select.range step over the characters"),
    ("text.deleteWordForward", "text.delete after a select.range step over the characters"),
    // Headers and footers: whole by text, or their paragraphs by id.
    ("header.edit", "header.insert {\"text\"}, or select.range on a header paragraph's id"),
    ("footer.edit", "footer.insert {\"text\"}, or select.range on a footer paragraph's id"),
    ("header.close", "select.range on a body paragraph's id"),
    ("headerFooter.next", "select.range on the header or footer paragraph's id"),
    ("headerFooter.previous", "select.range on the header or footer paragraph's id"),
    // Page setup: `page.pageSetup {section}`, as page.section reads it.
    ("page.margins", "page.pageSetup {\"section\": {\"marginTop\", \"marginBottom\", \"marginLeft\", \"marginRight\"}}"),
    ("page.orientation", "page.pageSetup {\"section\": {\"landscape\": true}}"),
    ("page.size", "page.pageSetup {\"section\": {\"pageWidth\", \"pageHeight\"}}"),
    ("page.verticalAlign", "page.pageSetup {\"section\": {\"verticalAlign\"}}"),
    ("page.differentFirstPage", "page.pageSetup {\"section\": {\"titlePage\": true}}"),
    ("page.pageNumberFormat", "page.pageSetup {\"section\": {\"pageNumberFormat\"}}"),
    // Tables: `table.insert`, `table.properties`, `table.borders`.
    ("spreadsheet.insert", "table.insert {\"cells\": [[\"Region\", \"Sales\"], [\"North\", \"1.2M\"]]}"),
    ("table.quick", "table.insert {\"rows\", \"columns\", \"style\"}"),
    ("table.draw", "table.insert {\"rows\", \"columns\"}"),
    ("table.eraser", "table.merge"),
    ("table.columnWidth", "table.properties {\"columnWidth\"}"),
    ("table.rowHeight", "table.properties {\"row\": {\"height\", \"heightRule\"}}"),
    ("table.cellInsets", "table.properties {\"cellInsets\"}"),
    ("table.borderPainter", "table.borders"),
    // Reads: `doc_inspect`, `doc_query`, `format.state`, `paragraph.dialog`, `style.manage`.
    ("file.text", "doc_inspect (each paragraph's text, with its id)"),
    ("file.paragraph", "paragraph.dialog with the paragraph in a step's \"on\""),
    ("file.selection", "format.state after a select.range step"),
    ("file.wordCount", "doc_inspect (details.words)"),
    ("style.list", "style.manage"),
    // Equations: `equation.insert`, `equation.set` on the selected equation.
    ("equation.edit", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.exit", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.type", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.insertStructure", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.insertSymbol", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.move", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.backspace", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.delete", "equation.set {\"linear\"} after a select.range onto the equation"),
    ("equation.enter", "equation.set {\"linear\"} after a select.range onto the equation"),
    // Stepping through comments, revisions and notes: name them by id.
    ("comment.next", "comment.list (every thread with its id)"),
    ("comment.previous", "comment.list (every thread with its id)"),
    ("comment.goto", "comment.list (every thread with its id)"),
    ("change.next", "change.list (every revision)"),
    ("change.previous", "change.list (every revision)"),
    ("footnote.next", "doc_query (the notes are the document's parts)"),
    // Editor states and duplicates.
    ("view.zoomToActual", "view.zoom {\"zoom\": 1}"),
    ("view.zoomIn", "view.zoom {\"zoom\"}"),
    ("view.zoomOut", "view.zoom {\"zoom\"}"),
    ("view.zoomToFit", "view.zoom {\"fit\"}"),
    ("view.multiplePages", "view.zoom {\"fit\"}"),
    ("view.pageWidth", "view.zoom {\"fit\"}"),
    ("style.pane", "view.stylesPane"),
    ("change.markup", "change.options"),
    ("change.showMarkup", "change.options"),
    ("file.protect", "file.restrictEditing {\"mode\"}"),
    ("autoText.insert", "quickPart.insert"),
];

/// What an agent uses instead of `command`, when `command` is withheld from agents.
pub fn withheld(command: &str) -> Option<&'static str> {
    WITHHELD.iter().find(|(id, _)| *id == command).map(|(_, instead)| *instead)
}

/// The id of the command an agent uses instead of a withheld one: the first word of its text.
pub fn kept_command(instead: &str) -> &str {
    instead.split([' ', ',']).next().unwrap_or(instead)
}

/// The refusal of a withheld command, naming the kept one.
pub fn refuse_withheld(command: &str) -> Result<(), String> {
    match withheld(command) {
        Some(instead) => Err(format!("invalid_params: `{command}` is the editor's command and is not offered to agents; use {instead}")),
        None => Ok(()),
    }
}

/// Where an agent reads a paragraph's id.
const WHERE_PARAGRAPH_IDS: &str =
    "doc_inspect lists every paragraph's id in details.blocks[].id (a table's cells in details.blocks[].cells), and receipts name paragraphs by it";

/// How a position is written.
const POSITION: &str = r#"{"para": "p1A2B3C4D", "off": 5}"#;

/// The place parameters of the commands an agent names text by.
fn positions(command: &str) -> &'static [&'static str] {
    match command {
        "select.range" | "select.column" => &["anchor", "focus"],
        "spelling.suggestions" | "equation.edit" => &["pos"],
        _ => &[],
    }
}

/// Commands that act where the caret or the selection is, unless the step names the place.
pub fn acts_at_the_caret(command: &str) -> bool {
    const FAMILIES: &[&str] = &["text.", "format.", "paragraph.", "list.", "equation.", "table.", "image.", "arrange."];
    const COMMANDS: &[&str] = &[
        "comment.add",
        "link.insert",
        "link.remove",
        "bookmark.insert",
        "footnote.insert",
        "endnote.insert",
        "caption.insert",
        "field.insert",
        "field.insertDateTime",
        "field.insertDocProperty",
        "symbol.insert",
        "toc.insert",
        "page.break",
        "page.insertBlank",
        "citation.insert",
        "crossReference.insert",
        "quickPart.insert",
        "horizontalLine.insert",
        "signatureLine.insert",
        "spreadsheet.insert",
        "change.accept",
        "change.reject",
        "edit.cut",
        "edit.copy",
        "edit.paste",
        "edit.pasteSpecial",
        "index.markEntry",
        "tableOfAuthorities.markCitation",
        "bibliography.insert",
        "tableOfFigures.insert",
        "index.insert",
        "tableOfAuthorities.insert",
        "mailMerge.insertField",
        "mailMerge.addressBlock",
        "mailMerge.greetingLine",
        "spelling.applySuggestion",
        "style.updateToMatch",
    ];
    // What names its own place or reads the whole document.
    const NOT: &[&str] = &[
        "paragraph.insert",
        "table.viewGridlines",
        "format.fontDialog",
        "equation.gallery",
        "equation.inputFormat",
        "list.get",
        "table.newStyle",
        "table.setStyle",
        "table.deleteStyle",
    ];
    (FAMILIES.iter().any(|family| command.starts_with(family)) || COMMANDS.contains(&command)) && !NOT.contains(&command)
}

/// Whether a step of `command` with `params` acts where the caret is ([`acts_at_the_caret`]): a
/// list defined without applying it (`list.define {"apply": false}`) acts on no paragraph.
pub fn needs_place(command: &str, params: &Value) -> bool {
    acts_at_the_caret(command) && !(command == "list.define" && params.get("apply") == Some(&Value::Bool(false)))
}

/// Commands whose step sets the place the next steps of the call act on.
pub fn selects(command: &str) -> bool {
    matches!(command, "select.range" | "select.column" | "select.text" | "edit.find" | "edit.advancedFind")
}

/// What the call has named so far, for [`check`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Named {
    /// The step's `on` names paragraphs or objects.
    pub on: bool,
    /// An earlier step of the call set the place (`select.range`, a find).
    pub selected: bool,
}

/// Refuses the forms an agent may not use in a call of `command` with `params` (see the module
/// docs), each naming the form to write and where the id is read.
pub fn check(doc: &Document, command: &str, params: &Value, named: Named) -> Result<(), String> {
    refuse_withheld(command)?;
    let refuse = |what: String| Err(format!("invalid_params: {command}: {what}"));
    for name in positions(command) {
        let Some(value) = params.get(*name).filter(|value| !value.is_null()) else { continue };
        let by_id = value.get("para").is_some_and(Value::is_string);
        if !by_id || ["block", "path", "story"].iter().any(|key| value.get(*key).is_some()) {
            return refuse(format!(
                "`{name}` is {value}: a position names its paragraph by id, as {POSITION} (`off` counts characters from 0); {WHERE_PARAGRAPH_IDS}"
            ));
        }
        // A text box's text is the drawing object's (`drawing.describe` reads it), written whole.
        let in_text_box = value.get("para").and_then(Value::as_str).and_then(|id| crate::context::paragraph(doc, id)).is_some_and(|pos| {
            matches!(pos.story, kition_doc_engine::doc::StoryRef::Part(part) if doc.parts.get(&part).is_some_and(|part| part.kind == kition_doc_engine::doc::PartKind::TextBox))
        });
        if in_text_box {
            return refuse(format!(
                "`{name}` names a paragraph of a text box: a text box's text is written whole with drawing.text {{\"id\", \"text\": {{\"paragraphs\": [...]}}}}, as drawing.describe reads it"
            ));
        }
    }
    objects(command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    if command == "paragraph.insert" {
        for name in ["after", "before"] {
            if let Some(value) = params.get(name).filter(|value| !value.is_null() && !value.is_string()) {
                return refuse(format!("`{name}` is {value}: name the paragraph by its id, as {{\"{name}\": \"p1A2B3C4D\"}}; {WHERE_PARAGRAPH_IDS}"));
            }
        }
    }
    if command.starts_with("comment.")
        && let Some(id) = params.get("id").and_then(Value::as_str).or_else(|| params.get("id").filter(|id| id.is_number()).map(|_| ""))
        && !id.starts_with("comment:")
        && !id.starts_with("thread:")
    {
        return refuse(format!(
            "`id` is {}: name a thread or a comment by the id comment.list answers (`thread:…`, `comment:…`)",
            params.get("id").unwrap_or(&Value::Null)
        ));
    }
    if command == "text.insert" && params.get("text").and_then(Value::as_str).is_some_and(|text| text.contains(['\n', '\r', '\u{2029}', '\u{b}'])) {
        return refuse(
            "`text` holds a line break: a new paragraph is paragraph.insert {\"after\": \"p…\", \"text\"} (or text.newParagraph where select.range put the caret), a line break inside a paragraph page.break {\"kind\": \"textWrapping\"}".to_owned(),
        );
    }
    if command == "format.set" {
        stored_words(params.get("props").unwrap_or(&Value::Null)).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    }
    style_by_id(doc, command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    pictures_only(doc, command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    let names_objects = ["ids", "id"].iter().any(|key| params.get(*key).is_some_and(|value| !value.is_null()));
    if needs_place(command, params) && !named.on && !named.selected && !names_objects {
        return refuse(format!(
            "this call has not named where it acts: put a select.range step before it in the same call ({{\"anchor\": {POSITION}, \"focus\": {POSITION}}}; a caret is a range whose anchor and focus are equal), or give the step \"on\": [\"<paragraph id>\"] for whole paragraphs; {WHERE_PARAGRAPH_IDS}"
        ));
    }
    Ok(())
}

/// The commands that act on several objects (`ids`) and on one (`id`).
fn objects(command: &str, params: &Value) -> Result<(), String> {
    const ONE: &[&str] = &["drawing.text", "drawing.chart", "drawing.reconnect"];
    const MANY: &[&str] =
        &["drawing.describe", "drawing.delete", "drawing.transform", "drawing.format", "drawing.group", "drawing.ungroup", "drawing.arrange"];
    let takes_ids = MANY.contains(&command) || kition_doc_engine::cmd::objects::TAKES_IDS.contains(&command);
    if ONE.contains(&command) && params.get("ids").is_some() {
        return Err("names one object: give it as `id` (a string), not `ids`".into());
    }
    if takes_ids && params.get("id").is_some() {
        return Err("names its objects as `ids`, a list of strings such as [\"5\"], not `id`".into());
    }
    let number = |value: &Value| value.is_number();
    let named = |key: &str| params.get(key).map(|value| if let Value::Array(items) = value { items.iter().any(number) } else { number(value) });
    let object_keys: &[&str] = if command.starts_with("drawing.") || takes_ids { &["ids", "id", "from", "to"] } else { &[] };
    for key in object_keys {
        if named(key) == Some(true) {
            return Err(format!(
                "`{key}` holds a number: an object's id is the string drawing.describe and drawing.insert answer (\"5\"), so write [\"5\"]"
            ));
        }
    }
    Ok(())
}

/// The character properties `format.state` reads as words, not as switches.
fn stored_words(props: &Value) -> Result<(), String> {
    for (name, words) in [("strikethrough", "\"none\", \"single\" or \"double\""), ("caps", "\"none\", \"small\" or \"all\"")] {
        if let Some(value) = props.get(name).filter(|value| value.is_boolean()) {
            return Err(format!("`props.{name}` is {value}: it is a word, {words}, as format.state reads it"));
        }
    }
    Ok(())
}

/// A style is named by its id (`Heading1`), as `paragraph.dialog`, `format.state` and `doc_query`
/// read it, not by its name (`Heading 1`).
fn style_by_id(doc: &Document, command: &str, params: &Value) -> Result<(), String> {
    let named = match command {
        "paragraph.set" | "format.set" => params.get("props").and_then(|props| props.get("style")),
        "table.style" | "style.set" | "style.delete" | "style.updateToMatch" | "style.setVisibility" | "style.addToGallery" => params.get("style"),
        _ => None,
    };
    let Some(name) = named.and_then(Value::as_str) else { return Ok(()) };
    if doc.styles.get(name).is_some() {
        return Ok(());
    }
    match doc.styles.find(name) {
        Some(style) => Err(format!("`style` is the name \"{name}\": write the style's id \"{}\", as style.manage and doc_query list it", style.id)),
        None => Ok(()),
    }
}

/// The picture commands that move, turn or stack an object (`arrange.*`, `image.size`) act on
/// pictures only: a shape, text box, chart or group is moved with `drawing.transform` and stacked
/// with `drawing.arrange`.
fn pictures_only(doc: &Document, command: &str, params: &Value) -> Result<(), String> {
    let instead = match command {
        "arrange.bounds" | "arrange.nudge" | "arrange.rotation" | "arrange.rotate" | "arrange.position" | "image.size" => {
            "drawing.transform {\"ids\", \"frame\" | \"dx\", \"dy\" | \"rotateBy\"}"
        }
        "arrange.bringForward" | "arrange.sendBackward" => "drawing.arrange {\"ids\", \"order\"}",
        _ => return Ok(()),
    };
    let Some(ids) = params.get("ids").and_then(Value::as_array) else { return Ok(()) };
    let numbered = doc.numbered();
    for id in ids {
        let Some(uid) = id.as_str().and_then(|text| text.parse::<u32>().ok()) else { continue };
        let shape = numbered
            .iter()
            .find(|(_, object)| object.tool_uid() == Some(uid))
            .is_some_and(|(_, object)| !matches!(object, InlineObject::Image { .. }));
        if shape {
            return Err(format!("object \"{uid}\" is a drawing object, not a picture: use {instead}"));
        }
    }
    Ok(())
}

/// `answer` (what `command` answered) as an agent reads it: every position as `{"para", "off"}`,
/// a new paragraph's or table's id, a comment by its tool id.
pub fn answer(doc: &Document, command: &str, mut answer: Value) -> Value {
    positions_by_id(doc, &mut answer);
    match command {
        "paragraph.insert" => {
            let id = answer.get("focus").and_then(|focus| focus.get("para")).cloned().unwrap_or(Value::Null);
            json!({ "id": id })
        }
        "table.insert" => {
            let id = answer.get("id").cloned().unwrap_or(Value::Null);
            let cells = id.as_str().and_then(|id| table_cells(doc, id)).unwrap_or(Value::Null);
            json!({ "id": id, "cells": cells })
        }
        "comment.add" => json!({ "id": answer.get("threadId").cloned().unwrap_or(Value::Null) }),
        "comment.reply" => {
            json!({ "id": answer.get("commentId").cloned().unwrap_or(Value::Null), "thread": answer.get("threadId").cloned().unwrap_or(Value::Null) })
        }
        "comment.list" => {
            for thread in answer.as_array_mut().into_iter().flatten() {
                tool_id(thread);
                for comment in thread.get_mut("comments").and_then(Value::as_array_mut).into_iter().flatten() {
                    tool_id(comment);
                }
            }
            answer
        }
        _ => answer,
    }
}

/// A thread or comment of `comment.list` named by its tool id alone.
fn tool_id(entry: &mut Value) {
    if let Some(members) = entry.as_object_mut()
        && let Some(tool) = members.remove("toolId")
    {
        members.insert("id".into(), tool);
    }
}

/// Every `{story, path, off}` in `value` written as `{para, off}`.
fn positions_by_id(doc: &Document, value: &mut Value) {
    match value {
        Value::Object(members) => {
            if let Some(at) = position(doc, members) {
                *value = at;
                return;
            }
            for member in members.values_mut() {
                positions_by_id(doc, member);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| positions_by_id(doc, item)),
        _ => {}
    }
}

/// `{story, path, off}` (offsets in characters) as `{para, off}`, when it names a paragraph with an id.
fn position(doc: &Document, members: &Map<String, Value>) -> Option<Value> {
    if members.len() != 3 || !members.contains_key("story") {
        return None;
    }
    let pos: Pos = serde_json::from_value(Value::Object(members.clone())).ok()?;
    let id = doc.para_at(&pos)?.props.para_id?;
    Some(json!({ "para": format!("p{id:08X}"), "off": members.get("off")? }))
}

/// The ids of table `id`'s cells' first paragraphs, by row: where `select.range` puts the caret
/// in a cell.
pub fn table_cells(doc: &Document, id: &str) -> Option<Value> {
    let table = doc.body.iter().find_map(|block| match &**block {
        Block::Table(table) if table.rows.first().and_then(|row| row.props.para_id).map(|v| format!("t{v:08X}")).as_deref() == Some(id) => {
            Some(table)
        }
        _ => None,
    })?;
    Some(cells_of(table))
}

/// A table's cells by row: each cell's first paragraph's id and text.
pub fn cells_of(table: &kition_doc_engine::doc::Table) -> Value {
    let rows: Vec<Value> = table
        .rows
        .iter()
        .map(|row| {
            let cells: Vec<Value> = row
                .cells
                .iter()
                .map(|cell| {
                    let first = cell.blocks.iter().find_map(|block| match &**block {
                        Block::Para(p) => Some(p),
                        Block::Table(_) => None,
                    });
                    let text: String = cell
                        .blocks
                        .iter()
                        .filter_map(|block| match &**block {
                            Block::Para(p) => Some(p.text.chars().filter(|c| *c != kition_doc_engine::doc::para::OBJ).collect::<String>()),
                            Block::Table(_) => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        .chars()
                        .take(60)
                        .collect();
                    json!({ "id": first.and_then(|p| p.props.para_id).map(|v| format!("p{v:08X}")), "text": text })
                })
                .collect();
            Value::Array(cells)
        })
        .collect();
    Value::Array(rows)
}

/// `params` as the engine reads them: `paragraph.insert`'s `after` or `before`, a body
/// paragraph's id, as its index in the body.
pub fn resolve(doc: &Document, command: &str, mut params: Value) -> Result<Value, String> {
    if command != "paragraph.insert" {
        return Ok(params);
    }
    for name in ["after", "before"] {
        let Some(id) = params.get(name).and_then(Value::as_str).map(str::to_owned) else { continue };
        let index = body_index(doc, &id).ok_or_else(|| {
            format!("invalid_params: paragraph.insert: `{name}` is \"{id}\", which names no paragraph of the body (a new paragraph in a table cell, header or note: select.range to its end, then text.newParagraph); {WHERE_PARAGRAPH_IDS}")
        })?;
        params[name] = json!(index);
    }
    Ok(params)
}

/// The index in the body of the paragraph whose id is `id` (`p` and eight hex digits).
pub fn body_index(doc: &Document, id: &str) -> Option<usize> {
    let want = u32::from_str_radix(id.strip_prefix('p').filter(|hex| hex.len() == 8)?, 16).ok()?;
    doc.body.iter().position(|block| matches!(&**block, Block::Para(p) if p.props.para_id == Some(want)))
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;

    use super::*;

    /// Every withheld command is one of the kit's, and what replaces it is a command an agent is
    /// offered.
    #[test]
    fn every_withheld_command_names_a_kept_one() {
        let doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        let ids: Vec<String> = doc.commands().into_iter().map(|command| command.id).collect();
        for (command, instead) in WITHHELD {
            assert!(ids.iter().any(|id| id == command), "{command} is no command");
            let kept = kept_command(instead);
            assert!(kept.starts_with("doc_") || ids.iter().any(|id| id == kept), "{command}: {kept} is no command");
            assert!(withheld(kept).is_none(), "{command}: {kept} is withheld too");
            let refused = refuse_withheld(command).err().unwrap_or_default();
            assert!(refused.contains(kept), "{refused}");
        }
    }

    fn doc_with(texts: &[&str]) -> (crate::DocDocument, Vec<String>) {
        let mut doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        for (i, text) in texts.iter().enumerate() {
            if i > 0 {
                doc.execute("text.newParagraph", json!({})).unwrap_or_else(|error| panic!("{error}"));
            }
            doc.execute("text.insert", json!({ "text": text })).unwrap_or_else(|error| panic!("{error}"));
        }
        let ids: Vec<String> = doc
            .session
            .borrow()
            .doc
            .body
            .iter()
            .filter_map(|block| match &**block {
                Block::Para(p) => p.props.para_id.map(|id| format!("p{id:08X}")),
                Block::Table(_) => None,
            })
            .collect();
        (doc, ids)
    }

    /// An agent names a paragraph by its id, an object by the string the reads answer, and the
    /// place it acts at in the call; the other forms are refused naming the one to write.
    #[test]
    fn an_agent_writes_each_thing_one_way() {
        let (mut doc, ids) = doc_with(&["Title", "Body text"]);
        let agent = kition_doc_engine::Origin::agent("agent:test");
        let refused = |doc: &mut crate::DocDocument, command: &str, params: Value| doc.execute_as(command, params, &agent).err().unwrap_or_default();
        let by_index = refused(&mut doc, "select.range", json!({ "anchor": { "block": 1, "off": 0 }, "focus": { "block": 1, "off": 4 } }));
        assert!(by_index.contains(r#"{"para": "p1A2B3C4D", "off": 5}"#) && by_index.contains("doc_inspect"), "{by_index}");
        let by_path = refused(
            &mut doc,
            "select.range",
            json!({ "anchor": { "story": "body", "path": [1], "off": 0 }, "focus": { "story": "body", "path": [1], "off": 0 } }),
        );
        assert!(by_path.contains("by id"), "{by_path}");
        let caret = refused(&mut doc, "text.insert", json!({ "text": "x" }));
        assert!(caret.contains("select.range") && caret.contains("\"on\""), "{caret}");
        let withheld = refused(&mut doc, "format.bold", json!({}));
        assert!(withheld.contains("format.set"), "{withheld}");
        let number = refused(&mut doc, "drawing.transform", json!({ "ids": [1], "dx": 5 }));
        assert!(number.contains("[\"5\"]"), "{number}");
        let one = refused(&mut doc, "drawing.transform", json!({ "id": "1", "dx": 5 }));
        assert!(one.contains("`ids`"), "{one}");
        // A new paragraph names its place itself.
        let first =
            doc.execute_as("paragraph.insert", json!({ "before": ids[0], "text": "First" }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(first["id"].as_str().is_some_and(|id| id.starts_with('p')), "{first}");
        let after = refused(&mut doc, "paragraph.insert", json!({ "after": 0, "text": "x" }));
        assert!(after.contains("\"p1A2B3C4D\""), "{after}");
        let newline = refused(&mut doc, "text.insert", json!({ "text": "a\nb" }));
        assert!(newline.contains("paragraph.insert") && newline.contains("textWrapping"), "{newline}");
        let style = refused(&mut doc, "paragraph.set", json!({ "props": { "style": "Heading 1" } }));
        assert!(style.contains("\"Heading1\""), "{style}");

        // The kept forms run, and answer ids.
        let range = json!({ "anchor": { "para": ids[1], "off": 0 }, "focus": { "para": ids[1], "off": 4 } });
        let selected = doc.execute_as("select.range", range, &agent).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(selected["anchor"], json!({ "para": ids[1], "off": 0 }));
        doc.execute_as("format.set", json!({ "props": { "bold": true } }), &agent).unwrap_or_else(|error| panic!("{error}"));
        let added = doc.execute_as("paragraph.insert", json!({ "after": ids[1], "text": "Added" }), &agent).unwrap_or_else(|error| panic!("{error}"));
        let new_id = added["id"].as_str().unwrap_or_default().to_owned();
        assert!(new_id.starts_with('p') && !ids.contains(&new_id), "{added}");
        let table = doc.execute_as("table.insert", json!({ "rows": 2, "columns": 2 }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(table["id"].as_str().is_some_and(|id| id.starts_with('t')), "{table}");
        assert_eq!(table["cells"].as_array().map(Vec::len), Some(2), "{table}");
        let title = json!({ "anchor": { "para": ids[0], "off": 0 }, "focus": { "para": ids[0], "off": 5 } });
        doc.execute_as("select.range", title, &agent).unwrap_or_else(|error| panic!("{error}"));
        let comment = doc.execute_as("comment.add", json!({ "body": "Check" }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(comment["id"].as_str().is_some_and(|id| id.starts_with("thread:")), "{comment}");
    }
}
