# Doc kit

The Doc kit opens, edits and checks Word documents (`.docx`). An agent writes text and headings,
sets character and paragraph formatting, makes lists and tables, draws shapes, text boxes and
charts, edits headers and footers, references, comments and tracked changes, checks the document
for broken links and references, and exports it to PDF or PNG. (An agent cannot insert a picture
yet: the commands that take one read a file by path, which the kit keeps from agents.)

<!-- agent-start -->
## Start here

Doc makes and edits Word documents (`.docx`; `.kdoc` only when asked by name). The one rule: name
each paragraph, table and object by the `id` an answer gave (`doc_inspect` lists them in
`details.blocks`, a table's cells in its `cells`; a command that creates something answers its id),
write each value as it is read back, set text properties with `format.set`, paragraph properties
and styles with `paragraph.set`, and draw with `drawing.*`. Unsure of a member or a word? Ask:
`doc_commands {"path": …, "query": "format.set"}` lists a command's members,
`doc_query {"path": …, "describe": "kdm.Color"}` a value's full form.

### The loop

1. `doc_create`, then `doc_inspect` for the first paragraph's id.
2. `doc_run` with the last `revision` as `basis`. A step acts where the call says: a `select.range`
   step before it (`{"para": id, "off": n}` at both ends; equal ends are a caret), or `"on": [ids]`
   for whole paragraphs. `"as": "x"` names a step's answer; later steps write `"$x"`.
3. Look: `doc_inspect {"path": …, "preview": true}`.
4. `doc_check`, then fix what it names.

### One document

```json
doc_run {"path": "Report.docx", "steps": [
  {"command": "select.range", "params": {"anchor": {"para": "p1F3542F4", "off": 0}, "focus": {"para": "p1F3542F4", "off": 0}}},
  {"command": "text.insert", "params": {"text": "Quarterly report"}},
  {"command": "paragraph.set", "on": ["p1F3542F4"], "params": {"props": {"style": "Heading1"}}},
  {"command": "paragraph.insert", "as": "intro", "params": {"after": "p1F3542F4", "text": "Sales rose in every region, led by the north."}},
  {"command": "paragraph.insert", "as": "note", "params": {"after": "$intro", "text": "The table gives the totals."}},
  {"command": "select.range", "params": {"anchor": {"para": "$intro", "off": 0}, "focus": {"para": "$intro", "off": 10}}},
  {"command": "format.set", "params": {"props": {"bold": true, "color": {"rgb": "#1F6F54"}}}},
  {"command": "select.range", "params": {"anchor": {"para": "$note", "off": 27}, "focus": {"para": "$note", "off": 27}}},
  {"command": "table.insert", "params": {"style": "TableGrid", "cells": [["Region", "Sales"], ["North", "1.2M"]]}},
  {"command": "select.range", "params": {"anchor": {"para": "$note", "off": 27}, "focus": {"para": "$note", "off": 27}}},
  {"command": "drawing.insert", "params": {"kind": "shape", "geometry": {"preset": "roundRect"},
    "frame": {"x": 72, "y": 400, "width": 200, "height": 60}, "placement": {"page": 0, "wrap": "topAndBottom"},
    "fill": {"color": {"rgb": "#E8F1EC"}}, "text": {"paragraphs": [{"runs": [{"text": "North leads", "bold": true}]}]}}}
]}
```

`p1F3542F4` is the id `doc_inspect` gave the new document's paragraph; use yours.

### When something is wrong

| You see | Do |
|---|---|
| `no command X; did you mean Y?` | use Y (`format.bold` is `format.set`, `caret.set` is `select.range`) |
| `has not named where it acts` | a `select.range` step before it, or `"on": [ids]` |
| `names its paragraph by id` | `{"para": "p…", "off": n}`, not `block` or `path` |
| `holds a number`, `expected a string` | ids as answers give them: `["1"]`, `"p…"` |
| `` `text` holds a line break `` | a new paragraph is `paragraph.insert`; a line break `page.break {"kind": "textWrapping"}` |
| `a colour is an object` | `{"rgb": "#C00000"}` or `{"theme": "accent1"}` |
| `` `style` is the name `` | the style's id: `Heading1`, not `Heading 1` |
| `` `props.strikethrough` is true `` | the word `format.state` reads: `"single"` |
| `doc.font-substituted` | nothing to do; the file keeps the font |
| `conflict` | others changed it: read `others`, then send again with the new `revision` |

### What the checks ask

- Headings use heading styles (`Heading1`…) and have text; no empty heading paragraphs.
- Links, cross-references and fields point at bookmarks and notes the document has.
- Every table row fills its grid; pictures and charts have alternative text.
<!-- /agent-start -->

## Tools

The kit's prefix is `doc`. Its tools are:

| Tool | Does |
|---|---|
| `doc_inspect` | The document as JSON (`details.blocks`: each paragraph and table with its id, style and text, a table's cells; the pages and the word count), with a preview |
| `doc_query` | Reads objects of the document's object model by id, or by following fields from the root |
| `doc_commands` | Finds commands by keywords, each with its parameter schema |
| `doc_run` | Runs a list of command steps |
| `doc_batch` | Runs one batch of object-model operations |
| `doc_check` | What is wrong with the document, as diagnostics |
| `doc_create` | Makes a new `.docx` document (a `.kdoc`, Kition Doc's own format, only when the person asks for it) |
| `doc_export` | Writes the document to a new PDF or PNG file |
| `doc_draft_ready`, `doc_draft_reopen` | Asks the person to review your draft, or takes it back to edit |

Every tool takes `path`, the document's path in the workspace. With `draft: true` your edits go to
your draft of the document and leave the file as it is; only the person merges or discards a draft.

## Export a DOCX to PDF or PNG in DeepSeek Harness

When someone asks for a PDF of a saved Word document, call the Doc kit through the unified
`kit_export` tool. Give it the source DOCX and the workspace path for the new PDF.

```text
mcp__kition__kit_export {"path":"Report.docx","to":"Report.pdf","format":"pdf","draft":false}
```

After the export succeeds, use the path in the result’s `files` list to hand over the PDF.

```text
present {"files":[{"path":"Report.pdf","description":"Report as PDF"}]}
```

For a page image, use `"format":"png"` and a `.png` destination, then present the exported PNG.

## Names and coordinates

- The **body** is a list of **blocks**: paragraphs and tables. `doc_inspect` lists them in
  `details.blocks`, each with its `id`, `index` (its place, for reading only), `kind`, `style` and
  `text`; a table also lists its `cells` by row, each cell's first paragraph's `id` and `text`.
- Every paragraph has a stable **id**, `p` and eight hex digits (its `w14:paraId`, kept in the
  file), in the body, a table cell, a header, footer or note alike. A table's id is `t` and its
  first row's; a drawing object's (shape, text box, group, chart) or picture's is its number as a
  string (`"1"`), as `drawing.describe` lists it; a comment thread's `thread:…` and a comment's
  `comment:…`, as `comment.list` answers them. Every receipt, answer and diagnostic names them so.
- A **position** is `{"para": "p1A2B3C4D", "off": 5}`. `off` counts **characters** (Unicode scalar
  values, not UTF-8 bytes) from 0: `日本語😀` is 4 long; a paragraph's end is its text's length.
- A step acts where the call says: a `select.range` step earlier in the same call (equal ends are
  a caret), or `"on": [ids]`, which selects whole paragraphs (or drawing objects). A command that
  acts at the caret without either is refused: the editor's caret is not yours.
- A paragraph's text is split into **runs** with the same formatting; you never address runs.
- A text box's text belongs to its drawing object: write it whole with `drawing.text`.
- Page size and margins are in **points** (`page.section` answers them, `page.pageSetup` sets them).

## Workflow

1. `doc_inspect` the document: blocks with their ids and texts, the pages, the word count, and a
   preview.
2. Find the command: `doc_commands {"query": "insert table"}` (two or three specific words). Use
   the exact id it returns and follow its parameter schema; never guess a command id.
3. Run small batches with `doc_run {"steps": [...]}`. A run saves when it succeeds; a failing step
   undoes the steps before it.
4. `doc_check`, then fix what it reports.
5. `doc_inspect` again to confirm the text, and look at the preview.

## One way for each thing

| To | Use |
|---|---|
| Write or replace text | `select.range`, then `text.insert {"text"}`; delete with `text.delete` |
| Add a paragraph | `paragraph.insert {"after": "p…", "text"}` (answers the new id); split one at the caret with `text.newParagraph` |
| Character formatting | `format.set {"props"}` with the members `format.state` reads in `props` (`bold`, `italic`, `underline` + `underlineStyle`, `strikethrough` and `caps` as words, `fontFamily`, `fontSize`, `color`, `highlight`, …) |
| Paragraph formatting and style | `paragraph.set {"props"}` with the members `paragraph.dialog` reads in `props` (`style`, `align`, `indentLeft`, `spaceBefore`, `lineSpacing`, `keepNext`, …) |
| Lists | `paragraph.bullets`, `paragraph.numbering`, or `list.define` with `paragraph.set {"props": {"numbering"}}` |
| Breaks | `page.break {"kind": "page" \| "column" \| "textWrapping" \| "nextPage" \| …}` |
| A table | `table.insert {"cells": [[…], …], "style"}`; its rows, cells and look with `table.*` after a `select.range` into a cell |
| Shapes, text boxes, charts | `drawing.insert`, `drawing.transform`, `drawing.format`, `drawing.text`, `drawing.chart`, `drawing.arrange`, `drawing.group`, `drawing.delete` |
| Pictures already in the document | `image.*` and `arrange.*` with `ids` (the `drawing.*` commands take no pictures yet) |
| Page setup | `page.pageSetup {"section"}` with the members `page.section` reads |
| Headers and footers | `header.insert {"text"}`, `footer.insert {"text"}`, `pageNumber.insert` |
| Reads | `doc_inspect`, `doc_query`, `format.state`, `paragraph.dialog`, `page.section`, `style.manage`, `drawing.describe`, `comment.list` |

Values are written as they are read: a colour is `{"rgb": "#C00000"}`, `{"theme": "accent1",
"mods": [["lumMod", 0.75]]}` or, for text, `{"auto": true}`; a style is its id (`Heading1`);
ratios are from 0 to 1 (`view.zoom` takes `zoom`, 1 is 100%). A drawing object's values are those
`drawing.describe` gives (`fill`, `stroke`, `effects`, `geometry`, `text`, and `frame` as
`{x, y, width, height, rotation?, flipH?, flipV?}` in points and degrees); `placement.page` counts
pages from 0.

## Pitfalls

- **Offsets after an edit:** inserting text moves every later offset in that paragraph. Use the
  position the step answered, or `doc_inspect` again, rather than recomputing by hand.
- **Styles or direct formatting:** for a heading, set its style (`paragraph.set {"props":
  {"style": "Heading1"}}`) rather than bold and a larger size; tables of contents read the style.
- **Files:** the kit works only on the files of its workspace, through the host, and starts no
  program. Commands that name a file by its path (inside `doc_run`, a macro or a batch too) and
  Read Aloud are refused; the host opens, saves and exports (`doc_export`). Links a document holds
  (linked pictures, an attached template, a mail merge data source, `INCLUDETEXT` and the other
  fields) are never followed.

## When others change the document

Pass `basis` (the `revision` of your last answer) with every write. The write is refused with a
`conflict` when someone changed what it rests on since, and applies when they changed something
else (`others` says what). What a write rests on:

- **A position** (`select.range`): the paragraph it names by id, wherever it moved, and its text
  **before and inside** the range, not after it. An edit before the range refuses (`relocated`:
  the offsets name other characters), one inside it refuses (`changed`), one after it applies. A
  range across paragraphs holds the whole text of every paragraph but the last.
- **A step after a `select.range`** acts on the place that step selected, and holds it.
- **A step with `on`**: a character command (`format.*`, `font.*`) holds the formats the named
  paragraphs' characters carry (typing in them applies; a word of them bolded refuses); a
  paragraph command (`paragraph.*`, the alignments) holds their paragraph properties.
- **`paragraph.insert`** (`after`/`before`): the paragraph's properties, and what Enter reads at
  its end: whether it is empty, what AutoCorrect does to its last word, its last character's
  formatting, its style's `next`.
- **A style** (`style`, `basedOn`, `next`): that style (a change of another style applies).
- **`drawing.*` by id**, **`doc_batch`**: what they name, every field of it (a batch `set`: the
  field it replaces). `drawing.erase` holds the ink strokes its path takes; `drawing.ink` and
  `drawing.erase` need `placement.page`, and `drawing.ink` every stroke's `tool`, `color` and
  `width` (the caret's page and the editor's pen are not yours).
- **Every write**: whether changes are tracked (`settings.trackChanges`); while they are, the
  document's revisions (what you type, delete or format becomes a revision numbered there).
- **The clipboard** is not yours: `edit.paste`, the clipboard history and `edit.pasteSpecial`
  given no content are refused unless your call copied first (`edit.copy`, `edit.cut`); give the
  content instead (`text.insert {text}`, `edit.pasteSpecial {html}`).
- **Document properties**: a Title or Author field, a cover page and a title header hold the
  property they read, never the save stamp another program's save changes.
- **Tables a selection touches**: a cut across a table, Accept/Reject, Tab, Shift+Tab and Backspace
  into a table hold the table whole.
- **Pictures, equations, comments, parts**: a picture command holds the picture by its
  number (and the media it shows); an equation command the equation it edits (at the caret or
  being edited); a comment command the comment and thread it names (their comments, a resolved
  flag), and another program's change of a thread through the paragraph its range starts in;
  Replace in a header, footer or note that story's paragraphs and paragraph list only; a header
  or footer a command replaces whole that it is there; a command reading every story each
  part's paragraph list.
- **The editing mode** (an equation being edited, a column selection) is editor state: it is put
  back after each call, so another agent's or the person's mode is never yours; change an
  equation with `equation.set {id}`. A step with `on` is in no mode.
- **Paragraph and drawing reads**: splits hold the paragraph properties they copy
  and the next style they resolve; joins and sorts hold the complete text they consume. List
  continuation holds neighboring paragraphs and their containing lists. Drawing moves hold
  their source and destination anchors; grouping includes every picked member. Page-point
  operations hold private layout facts; ink holds page counts or stroke geometry even when
  the current eraser hit set is empty. Mail merge consumes the `mergeSource` external input.

A write by commands stamps the document as a save does (`properties.modified`,
`properties.lastModifiedBy`, `properties.revision`), and its receipt names that change of `document`; a
`doc_batch` is not stamped.

What each family of commands rests on besides what its step names (a family is the commands
whose handlers read the same things; it is not always one namespace):

| Family | Rests on besides the step's own objects |
|---|---|
| `format.set` | the selected paragraphs' styles and their runs' character styles, the styles they are based on, the document defaults, each paragraph's style |
| `paragraph` (`paragraph.set`, the lists) | as `format.set`, and the paragraphs' whole properties; numbering commands: the list definitions, selected paragraphs and their neighbors |
| `table` | the table the selection is in (its columns, properties) and each row's and cell's properties; a table style without a name: the styles |
| the commands that insert at the caret (`page.break`, `table.insert`, `drawing.insert`, `link.insert`, `header.insert`, `field.insert`, …) | tracked changes; cross-references, captions, tables of contents, indexes, Quick Parts, fields: every paragraph's text and properties and the document |
| the reference commands (`toc`, `footnote`, `endnote`, `caption`, `citation`, `bibliography`, `tableOfFigures`, `index`, `tableOfAuthorities`, `field.updateAll`) and `mailMerge` | every paragraph's text and properties and the document |
| `change`, `spelling`, `file.compare`, `file.combine`, `file.restrictEditing` | the tracked-change commands: the document's revisions and comments; Track Changes and Restrict Editing: the settings |
| the other `comment` commands (`comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`, `comment.delete`, `comment.move`; without `id`, Resolve and Delete act on the thread the selection is in) | the comments |
| the section commands of `page` (`page.pageSetup`, `page.columns`, `page.break`, …), and the commands that find the selection's section (`page.borders`, `arrange.align`, `arrange.position`, `table.autofit`, `table.fromText`, `header.insert`, `footer.insert`, `header.remove`, `headerFooter.position`) | the last section's properties, the selected paragraphs' properties, and the section breaks from the selection to the end of its section |
| `arrange`, `shape.effects`, `image` on the objects their `ids` name | the object (`arrange`: where it is and how it wraps; `shape.effects`: its geometry, fill, stroke, effects and text); `image`: the media; and the drawing objects and pictures of the selected paragraphs as a whole, so another program's rotation, resize or crop of one refuses |
| `theme`, `page.color`, `page.watermark`, `page.borders` | the page colour and the watermark: the settings; the paragraph spacing: the styles; the others: the whole document's content |
| `style` | the style it names, else all styles |
| `edit` | replace: every paragraph's text and properties |
| `equation` | converting every equation: every paragraph |
| `text`, `drawing`, `file`, `list` | tracked changes; `list`: the list definitions and neighboring paragraphs; drawing: the consumed anchors, object/id indexes and layout facts |

Besides, a command holds the document-wide fields its code reads: the section's page
(tables, pictures, text boxes, headers and footers, tables of contents and indexes: their width
and place), the parts (notes, comments, text boxes, headers), the comments, the list definitions,
the media, the sources, the custom properties; the styles where nothing narrower holds them.

Every write command's handler and the engine edit behind it have an independent reading in
`bindings/wasm/tests/declarations_independent.rs`. The comparison checks each code path's
resolved objects, fields, places and editor inputs against its declaration, with decreasing
floors for conservative excess holds. The frozen catalogue has no held-less difference; this
measures the listed paths rather than proving every possible input.

Receipt objects retain their public structure while private names and values stay hidden.

File rereads use the SDK's complete object inventory, including inline objects referenced only
by text marks. Proven public changes appear in `others`; private fingerprints remain private.
Formatting by paragraph ID compares historical marks without depending on its body index.
Rereads import the saved-file difference into the live replica, preserving undo and following
the active selection. A missing active paragraph or drawing identity refuses replacement.

Where the guard is blind or too strict:

- Lists (`num`), styles and media have no tool ids: a list by `num` is held only through the
  list definitions; bitmap adjustments also hold the root's `media` because deduplication scans
  the collection. An equation's number is its place: an equation inserted before it renumbers it
  (a write naming the old number refuses).
- No held-less difference remains in the independent catalogue. This is a declaration
  measurement, not proof of every possible input. File-path commands remain refused for agents;
  the comparison excludes their unavailable file facts. Clipboard commands require a copy in
  the same call. Ordinary private facts are eager: layout is recomputed after each write or
  reread, and positioned drawing/ink insertion projects a temporary command to find its anchor.
- Conservative excess holds remain in editor inputs, paragraph text, document fields, indexed
  places and object fields. Some families hold complete collections or properties even when a
  specific branch consumes less. Comments by id, Track Changes, Restrict Editing, mail merge
  records and a paragraph inserted by id read no selection and hold none.
- Shape arrangement holds the selected object's consumed frame fields; other shapes in the
  same paragraph do not cause a conflict. Named objects do not hold their paragraph's index.
  Shape and picture property commands retain broader assigned-value protection.
- Eraser paths conservatively refuse changes whose historical geometry cannot be rebuilt.
- A paragraph cut and pasted by another agent on the same server refuses: a range by its id
  reads as `deleted`, a step with `on` as `unknown`.
- A step with `on` naming a paragraph joined into the one before refuses with `changed` (the
  intended reason is `deleted`).

## Checks

`doc_check` lists what is wrong with the document. Each diagnostic has a stable `code`, a
`severity` (`error`, `warning` or `info`), a `message`, a `target` (`objectId`: the paragraph's id,
or the picture's or chart's; `page`, from 1, in the body) and, for some, a `fix`: a command step
that names the same object. Act on the code, not on the message. A `fix` is a suggestion: run it
only when it is what the person asked for. Every code the kit reports is on the
[checks page](/kits/doc/checks/).

- `doc.font-substituted` (info): a font, often the theme's Aptos, isn't installed here. The file
  keeps the font; only the preview and line breaks use a substitute. Don't change fonts to silence
  it unless asked.
- `doc.tracked-changes` (info): if `settings.trackChanges` is on, your edits become tracked
  revisions, and this code reports them. Its `fix`
  [`change.acceptAll`](/kits/doc/commands/change.acceptAll/) accepts every revision, so run it only
  when the person asked for that.
