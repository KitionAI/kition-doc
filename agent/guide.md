# Doc kit

The Doc kit opens, edits and checks Word documents (`.docx`). An agent writes text and headings,
sets character and paragraph formatting, makes lists and tables, draws shapes, text boxes and
charts, inserts pictures from image files of the workspace, edits headers and footers,
references, comments and tracked changes, checks the document for broken links and references,
and exports it to PDF or PNG, or a `.kdoc` to a `.docx`.

<!-- agent-start -->
## Start here

Doc edits Word documents (`.docx`; `.kdoc` only when asked). The one rule: name each paragraph,
table, page and object by the `id` an answer gave (`para:1F3542F4`, `table:…`, `page:2`, a drawing
object's `shape:1`), and write values as they are read back. Text formatting is `format.set`,
paragraphs and styles `paragraph.set`, shapes, charts and pictures `drawing.*`. Unsure? Ask
`doc_commands {"query": "format.set"}` or `doc_query {"describe": "types"}`.

### The loop

1. `doc_create`, then one `doc_inspect`: its `content` has every paragraph's `id`, `text` and format
   (`formats[format]`), the tables' cells, headers, footers, `page` and named `fields`.
2. `doc_run` with the last `revision` as `basis`. A step acts on its `on`: paragraph ids (whole
   paragraphs) or one range `{"para", "start", "end"}` (equal ends are a caret). An object goes in
   `ids`. `"as": "x"` names an answer; later steps write `"$x"`.
3. Look: `doc_inspect {"preview": true}`; one page: `"target": {"id": "page:2"}`;
   one object: `"target": {"objectId": "shape:3"}`.
4. `doc_check`, then fix what it names.

### One document

```json
doc_run {"path": "Report.docx", "steps": [
  {"command": "text.insert", "on": [{"para": "para:1F3542F4", "start": 0, "end": 0}], "params": {"text": "Quarterly report"}},
  {"command": "paragraph.set", "on": ["para:1F3542F4"], "params": {"props": {"style": "Heading1"}}},
  {"command": "paragraph.insert", "as": "intro", "params": {"after": "para:1F3542F4", "text": "Sales rose in every region, led by the north."}},
  {"command": "format.set", "on": [{"para": "$intro", "start": 0, "end": 10}], "params": {"props": {"bold": true, "color": {"rgb": "#1F6F54"}}}},
  {"command": "paragraph.insert", "as": "note", "params": {"after": "$intro", "text": "The table gives the totals."}},
  {"command": "table.insert", "on": [{"para": "$note", "start": 27, "end": 27}], "params": {"style": "TableGrid", "cells": [["Region", "Sales"], ["North", "1.2M"]]}},
  {"command": "drawing.insert", "on": [{"para": "$note", "start": 0, "end": 0}], "params": {"kind": "shape",
    "geometry": {"preset": "roundRect"}, "frame": {"width": 200, "height": 60}, "fill": {"color": {"rgb": "#E8F1EC"}},
    "text": {"paragraphs": [{"runs": [{"text": "North leads", "bold": true}]}]}}}
]}
```

`para:1F3542F4` stands for the id `doc_inspect` gave you.

### A template

`doc_create {"path", "from"}`, one `doc_inspect`, then the whole document in one `doc_run`: what
`content.fields` lists with `form.fill {"values"}` (`""` where one does not apply), the rest with
`text.insert` on its paragraph's id, what is not needed with `paragraph.delete`. Look for sample text left.

### When something is wrong

| You see | Do |
|---|---|
| `the editor's, not an agent's command: use Y` | Y |
| `has not named where it acts` | `"on"` on the step |
| `names its paragraph by id` | `{"para": "para:…", "off": n}`, not `block` or `path` |
| `holds a number`, `expected a string`, `is no id` | ids as answers give them: `["shape:1"]`, `"para:…"` |
| `` `on` names `` a drawing object | the command's `ids` |
| `names a part by its id alone` | `{"id": "page:2"}` |
| `` `text` holds a line break `` | `paragraph.insert`, or `page.break {"kind": "textWrapping"}` |
| `a colour is an object` | `{"rgb": "#C00000"}`, `{"theme": "accent1"}` |
| `` `style` is the name `` | the id: `Heading1` |
| `alsoWrong` | correct those steps too |
| `conflict` | read `others`; retry with the new `revision` |
<!-- /agent-start -->

## What the checks ask

- Headings use heading styles and have text.
- Links, references and fields point at bookmarks and notes that exist.
- Table rows fill their grid; pictures and charts have alternative text.

## Tools

The kit's prefix is `doc`. Its tools are:

| Tool | Does |
|---|---|
| `doc_inspect` | The document as JSON (`content`: each paragraph with its id, text and format, each table's cells, the headers and footers, the page, the named fields; `summary`: how many pages and words), with a preview |
| `doc_query` | Reads objects of the document's object model by id, or by following fields from the root |
| `doc_commands` | Finds commands by keywords, each with its parameter schema |
| `doc_run` | Runs a list of command steps |
| `doc_check` | What is wrong with the document, as diagnostics |
| `doc_create` | Makes a new `.docx` document (a `.kdoc`, Kition Doc's own format, only when the person asks for it), its page Letter or the `size` you give, in points, each side 72 to 1584 |
| `doc_export` | Writes the document to a new PDF or PNG file, or a `.kdoc` to a `.docx` |
| `doc_draft_ready`, `doc_draft_reopen` | Asks the person to review your draft, or takes it back to edit |

A `.kdoc` for someone with another word processor: `doc_export {"path": "Plan.kdoc", "to": "Plan.docx"}`.
The answer's `note` says what the `.docx` does not hold; tell the person who asked.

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
  `content.paragraphs`, each with its `id`, `index` (its place, for reading only), `text` and
  `format`, the name in `content.formats` of the formatting in effect, its style's included, in the
  members `paragraph.set` and `format.set` take; `runs` gives the stretches with another one. A
  paragraph without a `style` has the document's own, `Normal`. A table has `"kind": "table"` and
  lists `rows[].cells[].paragraphs` in the same form; `content.headers` and
  `content.footers` too. A field (a citation, a page number), an equation, a picture, a drawing and an
  end of a bookmark are not characters of the text: `text` leaves them out and `objects` lists them,
  `[{"off", "kind", "text"?}]` with what each shows.
- Every paragraph has a stable **id**, `para:` and eight hex digits (kept in the file), in the
  body, a table cell, a header, footer or note alike. A table has its own, `table:` and eight hex
  digits, which stays when rows are added above. A page is `page:` and its number from 1. A
  drawing object's (shape, text box, group, chart, ink) or picture's id is `shape:` and its number
  (`shape:1`), as `drawing.describe` lists it, an equation's `equation:` and its number; a comment
  thread's `thread:…` and a comment's
  `comment:…`, as `comment.list` answers them. Every receipt, answer and diagnostic names them so.
- A **part** (`doc_inspect`'s and `doc_run`'s `target`) is named by its id alone:
  `{"id": "page:2"}`, or a paragraph's or table's id for the page it starts on. `doc_inspect` with a
  page as its target lists that page's paragraphs alone; `content.pages` has the first and the last
  of `paragraphs` on each page.
- A **position** is `{"para": "para:1A2B3C4D", "off": 5}`. `off` counts **characters** (Unicode
  scalar values, not UTF-8 bytes) from 0: `日本語😀` is 4 long; a paragraph's end is its text's length.
  What `objects` lists takes one place each, its `off` there. A comment takes none.
- A step acts on its `on`: paragraph ids select those paragraphs whole; one range
  `{"para": "para:…", "start": 0, "end": 5}` selects that text of one paragraph (equal ends are a
  caret). A range across paragraphs is a `select.range` step earlier in the same call. A drawing
  object or picture is named in the command's `ids`, never in `on`. A command that acts at the
  caret without either is refused: the editor's caret is not yours. A comment
  thread's place is its `anchor` instead (below).
- Paragraphs between two that `on` names are not named, and stay as they are. A command that sets
  formatting (`format.set`, `paragraph.set`) acts on the named ones alone, wherever each is, table
  cells too; one that sets the page (`page.pageSetup`, `page.columns`, `page.borders`) on the
  sections they are in. One that acts on one stretch of text (typing, deleting, copying, a list, a link, a
  comment) is refused when others are between them: give each run of neighbours its own step.
- A command that puts something new in the document (`table.insert`, `drawing.insert`, `toc.insert`,
  `field.insert`, `page.break`, …) puts it after the paragraphs `on` names, whose text stays; a
  caret in `on` puts it inside one, and a longer range is the text it replaces. `text.insert` and
  `edit.pasteSpecial` write over the paragraphs `on` names, `table.formula` over the cell's text.
- A paragraph's text is split into **runs** with the same formatting; you never address runs.
- A text box's text belongs to its drawing object: write it whole with `drawing.text`. Its
  paragraphs take `align`, their indents, their spacing and lists: `bullet`, a character
  (`{"kind": "character", "character": "•"}`) or a number (`{"kind": "numbered", "scheme":
  "arabicPeriod"}`), with `level`, `bulletColor` and `bulletSize`. Write back the `bullet` you read
  in each paragraph that stays in its list. A list whose numbers have no `scheme` (`1.1`, `一、`) is
  read without a `bullet` and written as plain paragraphs.
- A line's arrowheads are its stroke's `head` and `tail`: `{"kind": "triangle"}`. The file keeps
  them; Doc and its previews do not draw them yet.
- Page size and margins are in **points** (`page.section` answers them, `page.pageSetup` sets them).

## Comments

- **Where**: `comment.add` and `comment.move` take the place as `anchor`: whole paragraphs,
  `{"ids": ["para:1A2B3C4D"]}`; characters of one, `{"ids": ["para:1A2B3C4D"], "range": {"start":
  0, "end": 5}}`, both ends given and within the paragraphs named; or the anchor `comment.list`
  answers, whole. Any other place is refused. The selection and `on` are not used.
- **What**: `id` names it, as `comment.list` answers it: a thread (`thread:…`) in `comment.reply`,
  `comment.resolve` and `comment.move`, a comment (`comment:…`) in `comment.edit`, either in
  `comment.delete`. You edit only your own comments; answer the others with `comment.reply`.
- Who writes and when are not yours to give: a comment of yours carries your name.
- A thread whose text you delete stays, `orphaned`, with the `quote` it was on.
- **Mention** someone in a comment: write `@` and their name in the text, and give `mentions`, one
  `{"person": "<principal id>", "name": "<name>", "start": n, "length": n}` for each, `start` and
  `length` in UTF-16 units of the text (JavaScript's string indexes), where the text says `@` and
  the name: `comment.add {"anchor": {"ids": ["para:1A2B3C4D"]}, "body": "@Ann Lee, please check",
  "mentions": [{"person": "user:ann", "name": "Ann Lee", "start": 0, "length": 8}]}`. A range that
  does not say `@Name` (letter case aside) is refused. `comment.reply` and `comment.edit` take them
  too; an edit replaces the comment's mentions, so give `mentions` with every `comment.edit`
  (without it, the comment mentions no one). `comment.list` answers each comment's `mentions`.
- **Suggest** a change of the commented text: `comment.add {"anchor": …, "body": "Shorter?",
  "suggest": {"text": "new words"}}` (`""` suggests deleting it). It is a comment like any other; the
  suggestion (`suggest: {text, quote, outcome?}` in `comment.list`) is applied only when an editor
  runs `comment.accept {"id": "thread:…"}`: the commented text becomes the suggested text as a
  tracked change by who suggested it, and the thread is resolved. `comment.reject` resolves the
  thread and leaves the text. Accepting is refused when the commented text changed since the
  suggestion (`quote`); a commenter can suggest but not accept or reject. An agent's suggestion
  is the agent's own (its name on the comment and on the tracked change).

## Fields: fill in a template

```json
doc_create {"path": "Notice.docx", "from": "Template.docx"}
doc_inspect {"path": "Notice.docx"}
doc_run {"path": "Notice.docx", "preview": true, "steps": [
  {"command": "form.fill", "params": {"values": {"title": "Notice of a drill", "body": "First paragraph.\nSecond paragraph.", "urgency": ""}}},
  {"command": "text.insert", "on": ["para:438EC925"], "params": {"text": "Office of Records, 25 December 2026"}},
  {"command": "paragraph.delete", "on": ["para:488EBA44"]}
]}
```

- What `content.fields` lists is filled by its name; `""` empties one that does not apply (a
  template's sample secrecy or urgency mark is no text of yours). A content control emptied shows its
  placeholder: when nothing goes there, take its paragraph away.
- Any other place takes `text.insert` on its paragraph's id; the text has the format of the text it
  replaces, so nothing need be formatted again.
- Words you were given are found without their place: `edit.replace {"text", "replacement"}` writes
  over the one match there is, or says where the several are. With `all: true` every match is
  replaced. In both forms, `\r` and `\u2029` start a new paragraph and `\u000b` starts a new line
  in the same paragraph. In a long document this needs no read of the rest.
- A list that grows takes `table.insertRowBelow {"cells": [["Oak desk", "2"], ["Lamp", "5"]]}` on a cell
  of the row it goes on from: a row for each, looking as that row, with those words in it.
- What the document does not need goes with `paragraph.delete`, a table with `table.deleteTable` on its id.
- When the run fails, nothing was written: correct the step it names and those in `alsoWrong`, and
  send the same call again. Then look at the preview for sample text left over.

A document's fields are its content controls that have a name (the control's tag).
`form.listFields` lists them: `name`, `label`, `kind` (`text`, `checkbox`, `comboBox`, `listBox`,
`date`, `image`), `valueKind` and the `value` in it, `readOnly`, `locked`, and a list's `options`
(`{value, label}`). Fill them by name in one step: `form.fill {"values": {"client": "Ada
Lovelace", "agree": true, "city": "b", "signed": "2026-12-18"}}`, each value in its value kind's
one form (text a string, boolean `true`/`false`, choice an item's `value`, date an ISO 8601 date,
image `{"asset": "kition-asset:<sha256>", "mime": "image/png"}`). The answer says what happened to
each key: `entered`, `unmatched` (no field of that name), `omitted`, `requiredEmpty` (always
empty: a content control is never required) and `rejected` with the reason. Controls that share a
name are one field and all take the value. Of a field and one inside it, give a value for one: the
outer one's takes the place of all in it. A read-only field is refused (`locked`), and so is one
around it; a locked one (cannot be deleted) is still filled. `form.reset` puts the placeholders
back; of a field around others, name the inner ones. Make and change fields with `form.addField`
(around the selection), `form.setProps`, `form.deleteField` (the control and its content) and
`form.removeField` (the control only). `file.restrictEditing {"mode": "forms"}` lets a person change
only the fields' content (the file's document protection).

`file.encrypt {"password": "…"}` saves a `.docx` so that it opens only with the password (`null`
takes it away). The document stays under it over edits and saves, and is saved in no format that has
no place for one. The editor asks a person for the password; no call of yours takes one, so once the
document is closed you may be answered `password-required`. Say so before you set one.

Two kinds of field only documents have. A repeating section (`kind` `repeatingSection`, `valueKind`
`rows`) repeats table rows or paragraphs, such as a contract's goods list: its `value` is a list of
objects, one per item, and its `fields` are the fields inside an item. `form.fill {"values":
{"goods": [{"item": "Chair", "price": "40.00"}, {"item": "Desk", "price": "120.00"}]}}` makes one
item per object (copies of the first item) and fills each; `[]` leaves one empty item. A field
inside an item answers in the receipt as `goods[1].price`. A section is refused (`locked`) when an
item after the first has a read-only field with a value of its own, which would go: `rejected` names
it too. A building block control (`kind` `documentPart`, `valueKind` `document`) takes another
`.docx`, such as a letterhead: give it `{"asset":
"kition-asset:<sha256>", "mime": "application/vnd.openxmlformats-officedocument.wordprocessingml.document"}`
and that document's body takes the control's place with its styles, lists and pictures (not its
sections, headers or footers). `form.addField {"kind": "documentPart"}` makes one around the
selected paragraphs.

## Workflow

1. `doc_inspect` the document: blocks with their ids, texts and formats, how many pages and words,
   and a preview.
2. Find the command: `doc_commands {"query": "insert table"}` (two or three specific words). Use
   the exact id it returns and follow its parameter schema; never guess a command id.
3. Run small batches with `doc_run {"steps": [...]}`. A run saves when it succeeds; a failing step
   undoes the steps before it.
4. `doc_check`, then fix what it reports.
5. `doc_inspect` again to confirm the text, and look at the preview.

## One way for each thing

| To | Use |
|---|---|
| Write or replace text | `text.insert {"text"}` on a range (on a paragraph's id: all its text); empty with `text.delete`; take whole paragraphs away with `paragraph.delete` |
| Add a paragraph | `paragraph.insert {"after": "para:…", "text"}` (answers the new id); split one at the caret with `text.newParagraph` |
| Character formatting | `format.set {"props"}` with the members `format.state` reads in `props` (`bold`, `italic`, `underline`, `strikethrough` and `caps` as words, `fontFamily`, `fontSize`, `color`, `highlight`, …) |
| Paragraph formatting and style | `paragraph.set {"props"}` with the members `paragraph.dialog` reads in `props` (`style`, `align`, `indentLeft`, `spaceBefore`, `lineSpacing`, `keepWithNext`, …) |
| Lists | `paragraph.bullets`, `paragraph.numbering`, or `list.define` with `paragraph.set {"props": {"numbering"}}` |
| Breaks | `page.break {"kind": "page" \| "column" \| "textWrapping" \| "nextPage" \| …}` |
| A table | `table.insert {"cells": [[…], …], "style"}` on the paragraph it goes after; its rows, cells and options with `table.*` on a cell's paragraph |
| Shapes, text boxes, charts, pictures | `drawing.insert`, `drawing.transform`, `drawing.format`, `drawing.text`, `drawing.chart`, `drawing.arrange`, `drawing.group`, `drawing.delete`; a picture is `drawing.insert {"kind": "picture", "picture": {"path", "description"}, "frame"}` from an image file of the workspace |
| A picture's look | `image.crop`, `image.border`, `image.effects`, `image.corrections`, … with `ids`; its alternative text `drawing.format {"ids", "picture": {"description"}}` (a chart's: `image.altText {"ids", "text"}`), its size `drawing.transform {"ids", "frame": {"width", "height"}}` |
| Page setup | `page.pageSetup {"section"}` with the members `page.section` reads |
| Headers and footers | `header.insert {"text"}`, `footer.insert {"text"}`, `pageNumber.insert` |
| Reads | `doc_inspect`, `doc_query`, `format.state`, `paragraph.dialog`, `page.section`, `style.manage`, `drawing.describe`, `comment.list` |

Values are written as they are read: a colour is `{"rgb": "#C00000"}` or `{"theme": "accent1",
"mods": [{"kind": "luminanceMultiply", "amount": 0.75}]}`; an agent writes no automatic colour
(`{"auto": true}` is refused: leave the member out, or `null` to take it out, to take the style's); a style is its id (`Heading1`), one
the document has (`style.manage` lists them; another is refused);
ratios are from 0 to 1 (`view.zoom` takes `zoom`, 1 is 100%). A drawing object's values are those
`drawing.describe` gives (`fill`, `stroke`, `effects`, `geometry`, `text`, and `frame` as
`{x, y, width, height, rotation?, flipH?, flipV?}` in points and degrees; a turn is
`drawing.transform {"ids", "rotateBy"}` or `{"ids", "frame": {"rotation"}}`); `placement.page` is the
page's id (`page:2`), as every page an answer names is, and one the document has: a new object goes
to that page, without `x` and `y` in line at the caret when it is there, else at the top left of the
page's text, and one in the document goes to another page with the character that anchors it
(`edit.cut` `on` it, then `edit.paste`). Four sides are named: `{"left", "top", "right",
"bottom"}` (a table's `cellInsets`, a section's `margins`). A width is points or `{"share": 0.5}` (a
table's of the text column), a row's height `{"points"}` or `{"atLeast"}`; a section's page is
`pageSize {"width", "height"}` and `orientation`.

## Pitfalls

- **Offsets after an edit:** inserting text moves every later offset in that paragraph. Use the
  position the step answered, or `doc_inspect` again, rather than recomputing by hand.
- **Styles or direct formatting:** for a heading, set its style (`paragraph.set {"props":
  {"style": "Heading1"}}`) rather than bold and a larger size; tables of contents read the style.
- **Files:** the kit works only on the files of its workspace, through the host, and starts no
  program. Commands that name a file by its path (inside `doc_run` or a batch too) and
  Read Aloud are refused; the host opens, saves and exports (`doc_export`). Links a document holds
  (linked pictures, an attached template, a mail merge data source, `INCLUDETEXT` and the other
  fields) are never followed.

## When others change the document

Pass `basis` (the `revision` of your last answer) with every write. The write is refused with a
`conflict` when someone changed what it rests on since, and applies when they changed something
else (`others` says what). What a write rests on:

- **A range** (`on`, or `select.range`): the paragraph it names by id, wherever it moved, and its text
  **before and inside** the range, not after it. An edit before the range refuses (`relocated`:
  the offsets name other characters), one inside it refuses (`changed`), one after it applies. A
  range across paragraphs holds the whole text of every paragraph but the last.
- **A step after a `select.range`** (a range across paragraphs) acts on the place that step selected, and holds it.
- **A step with `on`** naming paragraphs: a character command (`format.*`, `font.*`) holds the formats the named
  paragraphs' characters carry (typing in them applies; a word of them bolded refuses); a
  paragraph command (`paragraph.*`, the alignments) holds their paragraph properties.
- **`paragraph.insert`** (`after`/`before`): the paragraph's properties, and what Enter reads at
  its end: whether it is empty, what AutoCorrect would do to its last word, its last character's
  formatting, its style's `next`.
- **A style** (`style`, `basedOn`, `next`): that style (a change of another style applies).
- **`drawing.*` by id**: what they name, every field of it. `drawing.erase` holds the ink strokes its path takes; `drawing.ink` and
  `drawing.erase` need `placement.page`, and `drawing.ink` every stroke's `tool`, `color` and
  `width` (the caret's page and the editor's pen are not yours).
- **Every write**: whether changes are tracked (`settings.trackChanges`); while they are, the
  document's revisions (what you type, delete or format becomes a revision numbered there).
- **The clipboard** is the person's: its history and pane are closed to you, and `edit.paste` and
  `edit.pasteSpecial` given no content are refused unless your call copied first (`edit.copy`,
  `edit.cut`); or give the content (`text.insert {text}`, `edit.pasteSpecial {html}`).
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
  equation with `equation.set {linear}` on a range onto it. A step with `on` is in no mode.
- **Paragraph and drawing reads**: splits hold the paragraph properties they copy
  and the next style they resolve; joins and sorts hold the complete text they consume. List
  continuation holds neighboring paragraphs and their containing lists. Drawing moves hold
  their source and destination anchors; grouping includes every picked member. Page-point
  operations hold private layout facts; ink holds page counts or stroke geometry even when
  the current eraser hit set is empty. Mail merge consumes the `mergeSource` external input.

A write by commands stamps the document as a save does (`properties.modified`,
`properties.lastModifiedBy`, `properties.revision`), and its receipt names that change of `document`.

What each family of commands rests on besides what its step names (a family is the commands
whose handlers read the same things; it is not always one namespace):

| Family | Rests on besides the step's own objects |
|---|---|
| `format.set` | the selected paragraphs' styles and their runs' character styles, the styles they are based on, the document defaults, each paragraph's style |
| `paragraph` (`paragraph.set`, the lists) | as `format.set`, and the paragraphs' whole properties; numbering commands: the list definitions, selected paragraphs and their neighbors |
| `table` | the table the selection is in (its columns, properties) and each row's and cell's properties; a table style without a name: the styles |
| the commands that insert at the caret (`page.break`, `table.insert`, `drawing.insert`, `link.insert`, `header.insert`, `field.insert`, …) | tracked changes; cross-references, captions, tables of contents, indexes, fields: every paragraph's text and properties and the document; Quick Parts: the parts saved with the document |
| the reference commands (`toc`, `footnote`, `endnote`, `caption`, `citation`, `bibliography`, `tableOfFigures`, `index`, `tableOfAuthorities`, `field.updateAll`) and `mailMerge` | every paragraph's text and properties and the document |
| `form` (`form.fill`, `form.reset`, `form.addField`, `form.setProps`, `form.deleteField`, `form.removeField`) | every paragraph's text and properties and the parts: a field is found by its name in every story |
| `change`, `spelling`, `file.restrictEditing` | the tracked-change commands: the document's revisions and comments; Track Changes and Restrict Editing: the settings |
| the other `comment` commands (`comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`, `comment.delete`, `comment.move`, `comment.accept`, `comment.reject`; without `id`, Accept and Reject act on the thread the selection is in) | the comments; Accept: also the thread's text and the document's tracked changes |
| the section commands of `page` (`page.pageSetup`, `page.columns`, `page.break`, …), and the commands that find the selection's section (`page.borders`, `arrange.align`, `table.autofit`, `table.fromText`, `header.insert`, `footer.insert`, `header.remove`, `headerFooter.position`) | the last section's properties, the selected paragraphs' properties, and the section breaks from the selection to the end of its section |
| `arrange.align`, `arrange.wrap`, `image` on the objects their `ids` name | the object (`arrange`: where it is and how it wraps); `image`: the media; and the drawing objects and pictures of the selected paragraphs as a whole, so another program's rotation, resize or crop of one refuses |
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
Rereads import the saved-file difference into the live KDM state, preserving undo and following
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
or the picture's or chart's; `part`: the page's id, `page:2`, in the body) and, for some, a `fix`: a command step
that names the same object. Act on the code, not on the message. A `fix` is a suggestion: run it
only when it is what the person asked for. Every code the kit reports is on the
[checks page](/kits/doc/checks/).

- `doc.font-substituted` (info): a font, often the theme's Aptos, isn't installed here. The file
  keeps the font; only the preview and line breaks use a substitute. Don't change fonts to silence
  it unless asked.
- `doc.missing-glyph` (warning): the text or the watermark has characters no font here has, and shows an
  empty box for each; the message says how many of the text and which. Write a watermark without them with
  `page.watermark`.
- `doc.text-overflow` (warning): text past the bottom of its text box, or of a table row of exact
  height. Make the box or the row taller, or the text shorter.
- `doc.off-page` (warning): a drawing object, or a table's column, lies wholly outside its page.
- `doc.split-row` (info): a page break cuts a table row in two. `table.properties` with
  `{"row": {"allowSplit": false}}` keeps it whole.
- `doc.blank-page` (warning): the document ends in a page with nothing on it but empty paragraphs,
  often a template's. The message names them: take them away with `paragraph.delete`, or make them
  small with `paragraph.set` where it says that something would go with them.
- `doc.tracked-changes` (info): if `settings.trackChanges` is on, your edits become tracked
  revisions, and this code reports them. Its `fix`
  [`change.acceptAll`](/kits/doc/commands/change.acceptAll/) accepts every revision, so run it only
  when the person asked for that.
