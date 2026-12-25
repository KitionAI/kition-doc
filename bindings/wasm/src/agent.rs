//! What an agent sees of the kit: one way to do each thing (2026-12-09). The editor keeps every
//! command (the ribbon, the menus, the keys and the caret are a person's); an agent is offered one
//! command per effect and one written form per value, and is told the kept one when it uses
//! another:
//!
//! - [`editor_only`]: the commands a kept one replaces, each with what an agent uses instead: the
//!   manifest's `agent.editorOnly`, which Kition's tools read (they neither list these commands to
//!   an agent nor run them for one, and say what to use instead).
//! - [`check`]: the forms an agent call may not use: a paragraph by its index or path (only by its
//!   id, `{"para": "para:…", "off": n}`), an object by a JSON number (only by the string the reads
//!   answer), `id` and `ids` crossed, a comment by its session number, a style by its name, a line
//!   break inside `text.insert`, a drawing object resized or turned with the picture commands
//!   (`arrange.bounds`, `arrange.rotate`, `arrange.rotation`, `image.size` name pictures only: the
//!   declaration cannot say "for some objects"), and the selection the call did not set: a command
//!   that acts where the caret is runs only after the call names the place (`on`, or a
//!   `select.range` step earlier in the same call).
//! - [`answer`]: what the kit answers an agent names things the same way: a position as
//!   `{"para", "off"}`, a new paragraph, table or comment by its id, a comment by its tool id.
//!
//! The kit refuses here only what the declaration cannot say: a form of a kept command's
//! parameters, or a command that is an agent's for some objects and not others.

use kition_doc_engine::doc::drawing::DrawingKind;
use kition_doc_engine::doc::para::OBJ;
use kition_doc_engine::doc::{Block, Document, InlineObject, Paragraph, Pos};
use serde_json::{Map, Value, json};

/// The commands that are a person's, the editor's (the manifest's `agent.editorOnly`), each with
/// what an agent uses instead (the first word is the kept command's id). Kition's tools neither
/// list them to an agent nor run them for one; the kit reads the same table to name the kept
/// command in its own messages.
pub fn editor_only() -> &'static [(String, String)] {
    static TABLE: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap_or_default();
        manifest["agent"]["editorOnly"]
            .as_object()
            .into_iter()
            .flatten()
            // `<command>#<parameter>` keeps one parameter for a person (Kition's tools refuse it);
            // the command itself stays an agent's.
            .filter(|(command, _)| !command.contains('#'))
            .map(|(command, instead)| (command.clone(), instead.as_str().unwrap_or_default().to_owned()))
            .collect()
    })
}

/// What an agent uses instead of `command`, when `command` is the editor's ([`editor_only`]).
pub fn withheld(command: &str) -> Option<&'static str> {
    editor_only().iter().find(|(id, _)| id == command).map(|(_, instead)| instead.as_str())
}

/// The id of the command an agent uses instead of a withheld one: the first word of its text.
pub fn kept_command(instead: &str) -> &str {
    instead.split([' ', ',']).next().unwrap_or(instead)
}

/// The commands Kition's tools run for an agent themselves (the read, the preview, the export):
/// the SDK keeps them from an agent's steps by default (`kition_kit::schema::AGENT_CLOSED`), and
/// the kit lets the tools' own calls through.
pub const SHARED: &[&str] = &["file.inspect", "file.render", "file.export"];

/// The commands an agent runs (agent-interface standard, section 4: the kit's own check is an
/// allow-list). Every engine command is here, in [`SHARED`], or in `agent.editorOnly`, exactly
/// once; a command new to the engine is a person's until it is listed here.
pub const OFFERED: &[&str] = &[
    "arrange.align",
    "arrange.rotate",
    "arrange.rotation",
    "arrange.wrap",
    "autocorrect.options",
    "bibliography.insert",
    "bookmark.insert",
    "caption.insert",
    "change.accept",
    "change.acceptAll",
    "change.list",
    "change.options",
    "change.reject",
    "change.rejectAll",
    "change.track",
    "citation.insert",
    "citation.sources",
    "citation.style",
    "comment.accept",
    "comment.add",
    "comment.anchor",
    "comment.delete",
    "comment.edit",
    "comment.list",
    "comment.locate",
    "comment.move",
    "comment.reject",
    "comment.reply",
    "comment.resolve",
    "crossReference.insert",
    "drawing.arrange",
    "drawing.chart",
    "drawing.connect",
    "drawing.delete",
    "drawing.describe",
    "drawing.erase",
    "drawing.format",
    "drawing.group",
    "drawing.ink",
    "drawing.insert",
    "drawing.reconnect",
    "drawing.text",
    "drawing.transform",
    "drawing.ungroup",
    "edit.advancedFind",
    "edit.copy",
    "edit.cut",
    "edit.find",
    "edit.paste",
    "edit.pasteSpecial",
    "edit.redo",
    "edit.repeat",
    "edit.replace",
    "edit.undo",
    "endnote.insert",
    "equation.convert",
    "equation.display",
    "equation.gallery",
    "equation.get",
    "equation.inputFormat",
    "equation.insert",
    "equation.justify",
    "equation.normalText",
    "equation.number",
    "equation.set",
    "equation.structure",
    "equation.structureActions",
    "field.insert",
    "field.insertDateTime",
    "field.insertDocProperty",
    "field.updateAll",
    "file.accessibility",
    "file.autosave",
    "file.close",
    "file.combine",
    "file.compare",
    "file.compatibility",
    "file.encrypt",
    "file.layout",
    "file.new",
    "file.open",
    "file.options",
    "file.print",
    "file.properties",
    "file.recover",
    "file.removeHiddenContent",
    "file.restrictEditing",
    "file.save",
    "file.saveAs",
    "file.saveCopy",
    "file.setAuthor",
    "file.share",
    "file.versions",
    "font.list",
    "footer.insert",
    "footer.remove",
    "footnote.insert",
    "footnote.options",
    "footnote.show",
    "form.addField",
    "form.deleteField",
    "form.fill",
    "form.listFields",
    "form.removeField",
    "form.reset",
    "form.setProps",
    "format.changeCase",
    "format.clear",
    "format.fontDialog",
    "format.resetChar",
    "format.set",
    "format.state",
    "header.insert",
    "header.remove",
    "headerFooter.position",
    "horizontalLine.insert",
    "image.altText",
    "image.border",
    "image.change",
    "image.color",
    "image.compress",
    "image.corrections",
    "image.crop",
    "image.effects",
    "image.removeBackground",
    "image.reset",
    "image.style",
    "image.transparency",
    "index.insert",
    "index.markEntry",
    "index.update",
    "ink.hide",
    "link.insert",
    "link.remove",
    "list.define",
    "list.get",
    "mailMerge.addressBlock",
    "mailMerge.checkErrors",
    "mailMerge.editRecipients",
    "mailMerge.envelopes",
    "mailMerge.findRecipient",
    "mailMerge.finish",
    "mailMerge.greetingLine",
    "mailMerge.highlightFields",
    "mailMerge.insertField",
    "mailMerge.labels",
    "mailMerge.matchFields",
    "mailMerge.next",
    "mailMerge.preview",
    "mailMerge.previous",
    "mailMerge.recipients",
    "mailMerge.rules",
    "mailMerge.start",
    "object.insert",
    "page.borders",
    "page.break",
    "page.color",
    "page.columns",
    "page.differentOddEven",
    "page.hyphenation",
    "page.insertBlank",
    "page.insertCover",
    "page.lineNumbers",
    "page.linkToPrevious",
    "page.pageSetup",
    "page.section",
    "page.watermark",
    "pageNumber.insert",
    "paragraph.bullets",
    "paragraph.defineBullet",
    "paragraph.defineNumber",
    "paragraph.dialog",
    "paragraph.insert",
    "paragraph.listLevel",
    "paragraph.multilevel",
    "paragraph.numbering",
    "paragraph.restartNumbering",
    "paragraph.set",
    "paragraph.setNumberingValue",
    "paragraph.sort",
    "presence.caret",
    "presence.locate",
    "quickPart.insert",
    "readAloud.next",
    "readAloud.previous",
    "readAloud.skipCitations",
    "readAloud.speed",
    "readAloud.status",
    "readAloud.stop",
    "research.open",
    "select.column",
    "select.range",
    "select.text",
    "shape.effects",
    "signatureLine.insert",
    "spelling.addToDictionary",
    "spelling.applySuggestion",
    "spelling.check",
    "spelling.editor",
    "spelling.ignoreAll",
    "spelling.issues",
    "spelling.language",
    "spelling.proofing",
    "spelling.suggestions",
    "spelling.thesaurus",
    "style.add",
    "style.addToGallery",
    "style.delete",
    "style.inspect",
    "style.inspector",
    "style.inspectorClear",
    "style.manage",
    "style.set",
    "style.setVisibility",
    "style.updateToMatch",
    "symbol.insert",
    "table.autofit",
    "table.borders",
    "table.cellAlign",
    "table.deleteCells",
    "table.deleteColumn",
    "table.deleteRow",
    "table.deleteStyle",
    "table.deleteTable",
    "table.distributeColumns",
    "table.distributeRows",
    "table.formula",
    "table.fromText",
    "table.insert",
    "table.insertColumnLeft",
    "table.insertColumnRight",
    "table.insertRowAbove",
    "table.insertRowBelow",
    "table.look",
    "table.merge",
    "table.newStyle",
    "table.properties",
    "table.repeatHeader",
    "table.setStyle",
    "table.shading",
    "table.sort",
    "table.split",
    "table.splitTable",
    "table.style",
    "table.textDirection",
    "table.toText",
    "table.viewGridlines",
    "tableOfAuthorities.insert",
    "tableOfAuthorities.markCitation",
    "tableOfFigures.insert",
    "tableOfFigures.update",
    "text.backTab",
    "text.delete",
    "text.insert",
    "text.insertFromFile",
    "text.move",
    "text.nbHyphen",
    "text.nbsp",
    "text.newParagraph",
    "text.optionalHyphen",
    "text.tab",
    "theme.colors",
    "theme.effects",
    "theme.fonts",
    "theme.list",
    "theme.paragraphSpacing",
    "theme.set",
    "theme.setDefault",
    "theme.styleSet",
    "toc.addText",
    "toc.insert",
    "toc.remove",
    "toc.update",
    "view.comments",
    "view.darkMode",
    "view.draft",
    "view.focus",
    "view.gridlines",
    "view.immersive",
    "view.marks",
    "view.navigationPane",
    "view.newWindow",
    "view.outline",
    "view.printLayout",
    "view.readMode",
    "view.ruler",
    "view.sideToSide",
    "view.split",
    "view.state",
    "view.stylesPane",
    "view.vertical",
    "view.webLayout",
    "view.zoom",
];

/// Whether an agent's call of `command` reaches the engine: an offered command or a shared one.
pub fn allowed(command: &str) -> bool {
    OFFERED.contains(&command) || SHARED.contains(&command)
}

/// Refuses an agent's call of a command that is neither offered to agents nor shared, naming what
/// an agent uses instead when `agent.editorOnly` says it. Runs before the command.
pub fn refuse_unoffered(command: &str) -> Result<(), String> {
    if allowed(command) {
        return Ok(());
    }
    match withheld(command) {
        Some(instead) => Err(format!("`{command}` is the editor's, not an agent's command: use {instead}")),
        None => Err(format!("`{command}` is not offered to agents: doc_commands lists the commands an agent runs")),
    }
}

/// Where an agent reads a paragraph's id.
const WHERE_PARAGRAPH_IDS: &str =
    "doc_inspect lists every paragraph's id in details.blocks[].id (a table's cells in details.blocks[].cells), and receipts name paragraphs by it";

/// How a position is written.
const POSITION: &str = r#"{"para": "para:1A2B3C4D", "off": 5}"#;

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
        "form.addField",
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
/// list defined without applying it (`list.define {"apply": false}`) acts on no paragraph, and a
/// comment given an `anchor` goes there.
pub fn needs_place(command: &str, params: &Value) -> bool {
    acts_at_the_caret(command)
        && !(command == "list.define" && params.get("apply") == Some(&Value::Bool(false)))
        && !comments_on_an_anchor(command, params)
}

/// Whether the step starts a comment thread at the `anchor` it gives, wherever the selection is.
pub(crate) fn comments_on_an_anchor(command: &str, params: &Value) -> bool {
    command == "comment.add" && params.get("anchor").is_some_and(|anchor| !anchor.is_null())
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
                "`{name}` names a paragraph of a text box: a text box's text is written whole with drawing.text {{\"ids\": [\"shape:5\"], \"text\": {{\"paragraphs\": [...]}}}}, as drawing.describe reads it"
            ));
        }
    }
    objects(command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    drawing_members(command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    pictures_only(doc, command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    if command == "paragraph.insert" {
        for name in ["after", "before"] {
            if let Some(value) = params.get(name).filter(|value| !value.is_null() && !value.is_string()) {
                return refuse(format!(
                    "`{name}` is {value}: name the paragraph by its id, as {{\"{name}\": \"para:1A2B3C4D\"}}; {WHERE_PARAGRAPH_IDS}"
                ));
            }
        }
    }
    if command.starts_with("comment.") {
        // `id` names a thread, `comment` one of its comments, each by the id comment.list answers.
        for (name, prefix, what) in [("id", "thread:", "a thread"), ("comment", "comment:", "a comment")] {
            if let Some(value) = params.get(name).filter(|value| !value.is_null())
                && !value.as_str().is_some_and(|id| id.starts_with(prefix))
            {
                return refuse(format!("`{name}` is {value}: name {what} by the id comment.list answers (`{prefix}…`)"));
            }
        }
        // An anchor is given back whole, its range with the paragraphs' ids. Without the range it is
        // one written by hand, and which occurrence of its quote was meant is not said.
        let anchor = params.get("anchor");
        let whole = anchor.and_then(|anchor| anchor.get("range")).and_then(|range| range.get("start")).is_some_and(Value::is_u64);
        let ids = anchor.filter(|_| !whole).and_then(|anchor| anchor.get("ids")).and_then(Value::as_array);
        if let Some(id) = ids.into_iter().flatten().find(|id| id.as_str().is_some_and(|id| id.starts_with("para:"))) {
            return refuse(format!(
                "`anchor.ids` holds {id} and `anchor` has no `range`: give `anchor` whole, as comment.anchor or comment.list answers it; a paragraph's id goes in `on`, or in a select.range step before comment.add or comment.anchor"
            ));
        }
    }
    if command == "text.insert" && params.get("text").and_then(Value::as_str).is_some_and(|text| text.contains(['\n', '\r', '\u{2029}', '\u{b}'])) {
        return refuse(
            "`text` holds a line break: a new paragraph is paragraph.insert {\"after\": \"para:…\", \"text\"} (or text.newParagraph where select.range put the caret), a line break inside a paragraph page.break {\"kind\": \"textWrapping\"}".to_owned(),
        );
    }
    kept_members(command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    if command == "format.set" {
        stored_words(params.get("props").unwrap_or(&Value::Null)).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    }
    automatic_colours(params, 0).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    style_by_id(doc, command, params).map_err(|what| format!("invalid_params: {command}: {what}"))?;
    let names_objects = ["ids", "id"].iter().any(|key| params.get(*key).is_some_and(|value| !value.is_null()));
    if needs_place(command, params) && !named.on && !named.selected && !names_objects {
        let anchor = if command == "comment.add" { ", or give `anchor` as comment.anchor or comment.list answers it" } else { "" };
        return refuse(format!(
            "this call has not named where it acts: put a select.range step before it in the same call ({{\"anchor\": {POSITION}, \"focus\": {POSITION}}}; a caret is a range whose anchor and focus are equal), or give the step \"on\": [\"<paragraph id>\"] for whole paragraphs{anchor}; {WHERE_PARAGRAPH_IDS}"
        ));
    }
    Ok(())
}

/// The commands that name drawing objects: in `ids`, a list, even for one object.
fn objects(command: &str, params: &Value) -> Result<(), String> {
    const DRAWING: &[&str] = &[
        "drawing.describe",
        "drawing.delete",
        "drawing.transform",
        "drawing.format",
        "drawing.group",
        "drawing.ungroup",
        "drawing.arrange",
        "drawing.text",
        "drawing.chart",
        "drawing.reconnect",
    ];
    let takes_ids = DRAWING.contains(&command) || kition_doc_engine::cmd::objects::TAKES_IDS.contains(&command);
    if takes_ids && params.get("id").is_some() {
        return Err("names its objects as `ids`, a list of strings such as [\"shape:5\"] (one object too), not `id`".into());
    }
    let number = |value: &Value| value.is_number();
    let named = |key: &str| params.get(key).map(|value| if let Value::Array(items) = value { items.iter().any(number) } else { number(value) });
    let object_keys: &[&str] = if command.starts_with("drawing.") || takes_ids { &["ids", "id", "from", "to"] } else { &[] };
    for key in object_keys {
        if named(key) == Some(true) {
            return Err(format!(
                "`{key}` holds a number: an object's id is the string drawing.describe and drawing.insert answer (\"shape:5\"), so write [\"shape:5\"], not [5] or [\"5\"]"
            ));
        }
    }
    Ok(())
}

/// A drawing's outline and geometry take the members their description lists and no other: one the
/// shape would drop is refused by name, not taken and lost.
fn drawing_members(command: &str, params: &Value) -> Result<(), String> {
    if !matches!(command, "drawing.insert" | "drawing.format") {
        return Ok(());
    }
    let taken: [(&str, &[&str], &str); 2] = [
        ("stroke", &["none", "color", "width", "dash"], "{\"color\", \"width\", \"dash\"} or {\"none\": true}"),
        // `paths`, custom geometry, is refused with its own reason where the geometry is applied.
        ("geometry", &["preset", "adjust", "paths"], "{\"preset\", \"adjust\"}"),
    ];
    for (name, members, form) in taken {
        let Some(value) = params.get(name).and_then(Value::as_object) else { continue };
        if let Some(unknown) = value.keys().find(|key| !members.contains(&key.as_str())) {
            return Err(format!("`{name}.{unknown}` is not a member of a drawing's {name}: write {form}"));
        }
    }
    Ok(())
}

/// The members that hold a colour (`kdm.Color`), wherever they are in a command's parameters.
fn is_colour_member(name: &str) -> bool {
    name.ends_with("olor") || matches!(name, "shading" | "highlight" | "fill")
}

/// An agent writes a colour as `{"rgb"}` or `{"theme"}` (the manifest's `agent.values`). The
/// automatic colour, `{"auto": true}`, stays stored where a file sets it (text in the automatic
/// colour over a style's colour), but an agent does not write it: `agent.values` names the kinds
/// of colour an agent reads about, and a kit's command takes the stored form, so the kit refuses
/// it here.
fn automatic_colours(value: &Value, depth: usize) -> Result<(), String> {
    if depth > 32 {
        return Ok(());
    }
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                if is_colour_member(name) && member.get("auto").is_some() {
                    return Err(format!(
                        "`{name}` is {member}: an agent writes a colour as {{\"rgb\": \"#RRGGBB\"}} or {{\"theme\": \"accent1\"}}; the automatic colour is not written (leave the member out to take the style's)"
                    ));
                }
                automatic_colours(member, depth + 1)?;
            }
            Ok(())
        }
        Value::Array(items) => items.iter().try_for_each(|item| automatic_colours(item, depth + 1)),
        _ => Ok(()),
    }
}

/// What a file or a tracked change keeps beside a text's or a paragraph's formatting: a file's own
/// spelling of a value, the marks of a content control, the revisions, a paragraph's id. No
/// command of an agent writes them (`change.*`, `form.*` and the edits themselves do), and
/// its reads leave them out, so what it read it can write back.
const KEPT_BY_THE_FILE: &[&str] = &[
    "strikethroughKept",
    "highlightKept",
    "capsKept",
    "colorKept",
    "shadingKept",
    "insertedBy",
    "deletedBy",
    "formatChange",
    "numberingChange",
    "control",
    "sdt",
    "textEffects",
    "paragraphId",
];

/// The members of [`KEPT_BY_THE_FILE`] are refused in the properties an agent writes.
fn kept_members(command: &str, params: &Value) -> Result<(), String> {
    let written: &[&str] = match command {
        "format.set" | "paragraph.set" => &["props"],
        "style.set" => &["marks", "paragraph"],
        _ => return Ok(()),
    };
    for name in written {
        let given = params.get(*name).and_then(Value::as_object);
        if let Some(kept) = given.and_then(|props| KEPT_BY_THE_FILE.iter().find(|kept| props.contains_key(**kept))) {
            return Err(format!(
                "`{name}.{kept}` is not formatting: the document keeps it itself (a file's own spelling, a tracked change, a content control or a paragraph's id); leave it out"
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

/// The picture commands an agent keeps that resize or turn an object (`arrange.bounds`,
/// `arrange.rotate`, `arrange.rotation`, `image.size`) act on pictures only: a shape, text box,
/// chart or group is resized and turned with `drawing.transform`.
fn pictures_only(doc: &Document, command: &str, params: &Value) -> Result<(), String> {
    if command == "image.altText" {
        return charts_only(doc, params);
    }
    let instead = match command {
        "arrange.bounds" | "arrange.rotation" | "arrange.rotate" | "image.size" => {
            "drawing.transform {\"ids\", \"frame\" | \"dx\", \"dy\" | \"rotateBy\"}"
        }
        _ => return Ok(()),
    };
    let Some(ids) = params.get("ids").and_then(Value::as_array) else { return Ok(()) };
    let numbered = doc.numbered();
    for id in ids {
        let Some(uid) = id.as_str().and_then(kition_doc_doc::ids::parse_shape) else { continue };
        let shape = numbered
            .iter()
            .find(|(_, object)| object.tool_uid() == Some(uid))
            .is_some_and(|(_, object)| !matches!(object, InlineObject::Image { .. }));
        if shape {
            return Err(format!("object \"shape:{uid}\" is a drawing object, not a picture: use {instead}"));
        }
    }
    Ok(())
}

/// `image.altText` names charts only: a picture's alternative text is its description, written with
/// `drawing.format {"ids", "picture": {"description"}}` as `drawing.describe` reads it.
fn charts_only(doc: &Document, params: &Value) -> Result<(), String> {
    let Some(ids) = params.get("ids").and_then(Value::as_array) else { return Ok(()) };
    let numbered = doc.numbered();
    for id in ids {
        let Some(uid) = id.as_str().and_then(kition_doc_doc::ids::parse_shape) else { continue };
        if numbered.iter().any(|(_, object)| object.tool_uid() == Some(uid) && matches!(object, InlineObject::Image { .. })) {
            return Err(format!(
                "object \"shape:{uid}\" is a picture: its alternative text is its description, drawing.format {{\"ids\": [\"shape:{uid}\"], \"picture\": {{\"description\"}}}}"
            ));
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
        // A thread and a comment by the ids comment.list gives them (`thread:<id>`, `comment:<id>`).
        "comment.add" => json!({ "id": answer.get("id").cloned().unwrap_or(Value::Null) }),
        "comment.reply" => {
            json!({ "id": answer.get("comment").cloned().unwrap_or(Value::Null), "thread": answer.get("id").cloned().unwrap_or(Value::Null) })
        }
        // What the document keeps for itself is no property an agent writes back ([`kept_members`]).
        "format.state" | "paragraph.dialog" => {
            if let Some(props) = answer.get_mut("props").and_then(Value::as_object_mut) {
                props.retain(|name, _| !KEPT_BY_THE_FILE.contains(&name.as_str()));
            }
            if let Some(mixed) = answer.get_mut("mixed").and_then(Value::as_array_mut) {
                mixed.retain(|name| !name.as_str().is_some_and(|name| KEPT_BY_THE_FILE.contains(&name)));
            }
            answer
        }
        // Whether the person has the Clipboard pane open is theirs.
        "view.state" => {
            if let Some(state) = answer.as_object_mut() {
                state.remove("clipboardPane");
            }
            answer
        }
        _ => answer,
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
    Some(json!({ "para": kition_doc_doc::ids::paragraph(id), "off": members.get("off")? }))
}

/// The ids of table `id`'s cells' first paragraphs, by row: where `select.range` puts the caret
/// in a cell.
pub fn table_cells(doc: &Document, id: &str) -> Option<Value> {
    let table = doc.body.iter().find_map(|block| match &**block {
        Block::Table(table) if table.id.map(kition_doc_doc::ids::table).as_deref() == Some(id) => Some(table),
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
                            Block::Para(p) => Some(p.text.chars().filter(|c| *c != OBJ).collect::<String>()),
                            Block::Table(_) => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        .chars()
                        .take(60)
                        .collect();
                    let mut listed = json!({ "id": first.and_then(|p| p.props.para_id).map(kition_doc_doc::ids::paragraph), "text": text });
                    if let Some(p) = first {
                        list_objects(&mut listed, p);
                    }
                    listed
                })
                .collect();
            Value::Array(cells)
        })
        .collect();
    Value::Array(rows)
}

/// Adds to a listed paragraph, as `objects`, what its `text` leaves out and a position counts as one
/// character: each picture, drawing, field, equation, note reference and end of a bookmark, with its
/// kind as the paragraph stores it, its place, `off`, and the text it shows (a field's last result).
/// A comment takes no place.
pub fn list_objects(listed: &mut Value, p: &Paragraph) {
    let places = p.object_offsets().into_iter().map(|at| p.scalar_of_byte(at));
    let found: Vec<Value> = places
        .zip(&p.objects)
        .filter_map(|(off, object)| {
            let kind = match object {
                InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. } => return None,
                InlineObject::Image { .. } => "image",
                InlineObject::Graphic { .. } => "graphic",
                InlineObject::Group { .. } => "group",
                InlineObject::Field { .. } => "field",
                InlineObject::FieldStart { .. } => "fieldStart",
                InlineObject::FieldEnd => "fieldEnd",
                InlineObject::NoteRef { .. } => "noteRef",
                InlineObject::BookmarkStart { .. } => "bookmarkStart",
                InlineObject::BookmarkEnd { .. } => "bookmarkEnd",
                InlineObject::Equation { .. } => "equation",
                InlineObject::Opaque { .. } => "opaque",
                InlineObject::Shape { kind: DrawingKind::Shape, .. } => "shape",
                InlineObject::Shape { kind: DrawingKind::TextBox, .. } => "textBox",
                InlineObject::Shape { kind: DrawingKind::Ink, .. } => "ink",
            };
            let mut listed = json!({ "off": off, "kind": kind });
            let text: String = object.plain_text().chars().take(200).collect();
            if !text.is_empty() {
                listed["text"] = json!(text);
            }
            Some(listed)
        })
        .collect();
    if !found.is_empty() {
        listed["objects"] = Value::Array(found);
    }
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

/// The index in the body of the paragraph whose id is `id` (`para:` and eight hex digits).
pub fn body_index(doc: &Document, id: &str) -> Option<usize> {
    let want = kition_doc_engine::doc::ids::parse_paragraph(id)?;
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
        assert!(!editor_only().is_empty(), "the manifest declares the editor's commands");
        for (command, instead) in editor_only() {
            assert!(ids.iter().any(|id| id == command), "{command} is no command");
            // A person's command with no agent counterpart (Read Aloud) says so.
            if instead.starts_with("nothing") {
                assert!(crate::files::AGENT_EXCLUDED.contains(&command.as_str()), "{command}: {instead}");
                continue;
            }
            let kept = kept_command(instead);
            assert!(kept.starts_with("doc_") || ids.iter().any(|id| id == kept), "{command}: {kept} is no command");
            assert!(withheld(kept).is_none(), "{command}: {kept} is withheld too");
        }
    }

    /// The allow-list (agent-interface standard, section 4): every engine command is in exactly one
    /// of the agent's set ([`OFFERED`]), the tools' shared list ([`SHARED`]) or `agent.editorOnly`;
    /// every listed command is the engine's; a closed one is not allowed, and a command in no list
    /// is refused.
    #[test]
    fn every_engine_command_is_in_exactly_one_list() {
        let doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        let engine: std::collections::BTreeSet<String> = doc.session.borrow().registry.all().iter().map(|spec| spec.id.to_owned()).collect();
        let closed: std::collections::BTreeSet<&str> = editor_only().iter().map(|(id, _)| id.as_str()).collect();
        let mut wrong = Vec::new();
        for id in &engine {
            let lists = [OFFERED.contains(&id.as_str()), SHARED.contains(&id.as_str()), closed.contains(id.as_str())];
            if lists.iter().filter(|listed| **listed).count() != 1 {
                wrong.push(format!("{id}: {lists:?} (offered, shared, editorOnly)"));
            }
        }
        for id in OFFERED.iter().chain(SHARED).chain(closed.iter()) {
            if !engine.contains(*id) {
                wrong.push(format!("{id}: listed, but no engine command"));
            }
        }
        wrong.extend(closed.iter().filter(|id| allowed(id)).map(|id| format!("{id}: closed and allowed")));
        assert!(wrong.is_empty(), "{} commands:\n{}", wrong.len(), wrong.join("\n"));
        assert!(refuse_unoffered("doc.notInTheEngine").is_err_and(|error| error.contains("not offered to agents")));
        assert!(refuse_unoffered("format.bold").is_err_and(|error| error.contains("use format.set")));
        // Through the document: an agent's call of a closed command is refused before it runs, and
        // changes nothing; a person's runs.
        let (mut doc, ids) = doc_with(&["Title"]);
        let agent = kition_doc_engine::Origin::agent("agent:test");
        let range = json!({ "anchor": { "para": ids[0], "off": 0 }, "focus": { "para": ids[0], "off": 5 } });
        doc.execute_as("select.range", range, &agent).unwrap_or_else(|error| panic!("{error}"));
        let refused = doc.execute_as("format.bold", json!({}), &agent).err().unwrap_or_default();
        assert!(refused.contains("not an agent's command") && refused.contains("use format.set"), "{refused}");
        assert!(!doc.execute("file.paragraph", json!({ "path": [0] })).unwrap_or_default().to_string().contains("\"bold\":true"));
        doc.execute("format.bold", json!({})).unwrap_or_else(|error| panic!("{error}"));
        assert!(doc.execute("file.paragraph", json!({ "path": [0] })).unwrap_or_default().to_string().contains("\"bold\":true"));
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
                Block::Para(p) => p.props.para_id.map(kition_doc_doc::ids::paragraph),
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
        assert!(by_index.contains(r#"{"para": "para:1A2B3C4D", "off": 5}"#) && by_index.contains("doc_inspect"), "{by_index}");
        let by_path = refused(
            &mut doc,
            "select.range",
            json!({ "anchor": { "story": "body", "path": [1], "off": 0 }, "focus": { "story": "body", "path": [1], "off": 0 } }),
        );
        assert!(by_path.contains("by id"), "{by_path}");
        let caret = refused(&mut doc, "text.insert", json!({ "text": "x" }));
        assert!(caret.contains("select.range") && caret.contains("\"on\""), "{caret}");
        // The editor's commands are declared (Kition's tools refuse them, naming the kept one).
        assert_eq!(withheld("format.bold").map(kept_command), Some("format.set"));
        let number = refused(&mut doc, "drawing.transform", json!({ "ids": [1], "dx": 5 }));
        assert!(number.contains("[\"5\"]"), "{number}");
        let one = refused(&mut doc, "drawing.transform", json!({ "id": "1", "dx": 5 }));
        assert!(one.contains("`ids`"), "{one}");
        // A new paragraph names its place itself.
        let first =
            doc.execute_as("paragraph.insert", json!({ "before": ids[0], "text": "First" }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(first["id"].as_str().is_some_and(|id| id.starts_with("para:")), "{first}");
        let after = refused(&mut doc, "paragraph.insert", json!({ "after": 0, "text": "x" }));
        assert!(after.contains("\"para:1A2B3C4D\""), "{after}");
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
        assert!(new_id.starts_with("para:") && !ids.contains(&new_id), "{added}");
        let table = doc.execute_as("table.insert", json!({ "rows": 2, "columns": 2 }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(table["id"].as_str().is_some_and(|id| id.starts_with("table:")), "{table}");
        assert_eq!(table["cells"].as_array().map(Vec::len), Some(2), "{table}");
        // A table keeps its own id when a row is inserted above its first row.
        let first_cell = table["cells"][0][0]["id"].clone();
        let caret = json!({ "anchor": { "para": first_cell, "off": 0 }, "focus": { "para": first_cell, "off": 0 } });
        doc.execute_as("select.range", caret, &agent).unwrap_or_else(|error| panic!("{error}"));
        doc.execute_as("table.insertRowAbove", json!({}), &agent).unwrap_or_else(|error| panic!("{error}"));
        let tables: Vec<Value> = doc.inspect().unwrap_or_default()["blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["kind"] == "table")
            .map(|b| b["id"].clone())
            .collect();
        assert_eq!(tables, vec![table["id"].clone()], "the table's id after a row above");
        let title = json!({ "anchor": { "para": ids[0], "off": 0 }, "focus": { "para": ids[0], "off": 5 } });
        doc.execute_as("select.range", title, &agent).unwrap_or_else(|error| panic!("{error}"));
        let comment = doc.execute_as("comment.add", json!({ "body": "Check" }), &agent).unwrap_or_else(|error| panic!("{error}"));
        assert!(comment["id"].as_str().is_some_and(|id| id.starts_with("thread:")), "{comment}");
    }

    /// An agent writes a colour as rgb or theme: the automatic colour is refused, naming both;
    /// the editor (a person) still writes it.
    #[test]
    fn an_agent_writes_no_automatic_colour() {
        let (mut doc, ids) = doc_with(&["Title", "Body text"]);
        let agent = kition_doc_engine::Origin::agent("agent:test");
        let range = json!({ "anchor": { "para": ids[1], "off": 0 }, "focus": { "para": ids[1], "off": 4 } });
        doc.execute_as("select.range", range, &agent).unwrap_or_else(|error| panic!("{error}"));
        let auto = doc.execute_as("format.set", json!({ "props": { "color": { "auto": true } } }), &agent).err().unwrap_or_default();
        assert!(auto.contains("\"rgb\"") && auto.contains("\"theme\""), "{auto}");
        doc.execute_as("format.set", json!({ "props": { "color": { "theme": "accent1" } } }), &agent).unwrap_or_else(|error| panic!("{error}"));
        doc.execute("format.set", json!({ "props": { "color": { "auto": true } } })).unwrap_or_else(|error| panic!("{error}"));
    }
}
