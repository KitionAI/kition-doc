# Kition Doc architecture

How Kition Doc is built. Building, testing and the repository's layout are in
[development.md](development.md).

## Layers

Fifteen library crates, the headless kit executable (`kition-doc`) and `xtask`. Layering is enforced by `cargo xtask layers`: a crate may
only depend on crates in lower layers.

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | Units (points, twips, EMU, inches, cm), rectangles, measurement parsing |
| L1 | `doc` | Document model: stories, paragraphs, runs, tables, sections, styles, numbering, fields, notes, comments, revisions, equations (OMML-shaped math tree, linear/LaTeX input); edit primitives; bidi |
| L1 | `fonts` | Font database (the kit's OFL fonts, the ones the host lends, system fonts in tests; Fonts, below), metrics, outlines, shaping with HarfRust, Word font substitution (`word.rs`: Carlito ↔ Calibri, Caladea ↔ Cambria, Liberation ↔ Arial/Times/Courier), OpenType MATH |
| L1 | `metafile` | Windows Metafiles (WMF) and Enhanced Metafiles (EMF) read into a neutral vector model of paths, bitmaps and lines of text |
| L1 | `proof` | Spelling (public-domain English word list), suggestions, rule-based grammar |
| L2 | `layout` | Shaping runs, line breaking, tabs, lists, tables (row splitting, floating tables), pagination, headers/footers, notes, floating objects and wrap, math layout, fields, hit testing; produces a display list |
| L2 | `docx` | OOXML WordprocessingML reader and writer (Transitional and Strict namespaces, `.docx/.docm/.dotx/.dotm`), OMML, custom properties, VBA parts preserved |
| L2 | `docbin` | Word 97-2003 `.doc` reader ([MS-DOC]: FIB, piece table, FKPs, SPRMs, stylesheet, lists, tables, notes, pictures) over a CFB container |
| L2 | `formats` | TXT, Markdown, HTML, RTF, ODT and LaTeX import/export through a shared intermediate model |
| L3 | `render` | vello_cpu rasteriser: pages and thumbnails from the display list; PNG/JPEG |
| L3 | `pdf` | krilla PDF export: font subsets, selectable text, links, outline, tagging |
| L3 | `kdm-model` | Kition's `kit.doc` KDM bridge (Apache-2.0): the `Document` as a KDM state (`model/schema.json`), a whole write, a diff write of what a command changed, the read back, and the repair after a merge |
| L4 | `engine` | `Session` (document, selection, undo, layout cache, view state), **command registry** (`CommandSpec`s in `cmd/*.rs`), Word feature catalog (`catalog.rs`), samples, file I/O dispatch (`io.rs`), Read Aloud sentence model |
| L5 | `kition-doc-kit` | Kition's in-page editor engine (Apache-2.0): the document as a `KitDocument`, typing as `KitTools`, compiled to WebAssembly |
| app | `kition-doc` | Headless kit executable for Kition's agent, over the Kit Protocol |

## Data flow

1. **Open:** a `.kdoc` opens as its KDM state (Files, below); otherwise `engine::io` picks a reader
   by extension (`docx`, `docbin`, `formats`, JSON) and produces a `doc::Document`.
2. **Edit:** every user-visible action is a command id run through `Session::run`. `Session::run`
   snapshots for undo (blocks are `Arc`-shared, so snapshots are cheap) and catches an escaped
   panic, restoring the document (never-crash standard).
3. **Layout:** `layout` turns the document into pages of positioned glyphs, boxes and images
   (display list), incrementally: an edit relayouts only what changed.
4. **Draw:** `kition-doc-kit` paints pages through `render` (CPU raster, pixel-aligned) for
   Kition's in-page editor; PDF export walks the same display list through `pdf`. Two caches,
   both in `bindings/wasm`: at 1 : 1 (a 100 % zoom on a 1x screen) whole pages are kept per
   revision (`lib.rs`, up to 24 pages); at any other zoom (every
   zoom on a 2x screen is one) pages are drawn and kept in bands 128 screen pixels
   high on the canvas's pixel grid until the document or the zoom changes (`bands.rs`), so a
   scroll draws only the bands it uncovers and typing only those its changed lines reach
   (`damage.rs`).
5. **Save:** a `.kdoc` is the KDM state's content; otherwise `engine::io` picks a writer by extension.

## Files

A document is a `.docx` (new documents are `.docx`, `kit.json`'s first `creates` entry; edited,
autosaved and saved as a `.docx`, which carries no Kition identity) or a `.kdoc` (Kition Doc's own format,
for an explicit choice and for Kition One). File › Save as Kition Document writes a `.kdoc` beside
an open `.docx`, File › Export › Word Document a `.docx` beside an open `.kdoc`
(`web/src/App.tsx`, through the host's `exportFile`; the `.docx` is `file.export`'s, as the export
dialog and an agent run it, which says what a `.docx` does not hold). Opening a `.docx` asks nothing about
converting it.

### `.kdoc`

A ZIP (kition-base's `kition-container`, the format `KDOC` in `crates/kdm/kdm-model/src/kdoc.rs`, MIME `application/vnd.kition.doc+zip`): a stored `mimetype` entry
first, then `meta.json` (`format`, `formatVersion`, `kit`, `kdm`, `schemaVersion`, `docId`) and
`content.json`, the KDM state's KDM content (state only, no history; the same state is the same
bytes). Pictures and kept package parts are `kition-asset:` references in it, and comments
are the KDM state's threads with their authors' identities. Their bytes are entries `assets/<sha256>`
beside the content where whoever opens the file would not find them otherwise (see "Which bytes a
`.kdoc` carries"). Entries this build does not
know are written back as they were. The reader refuses what is no `.kdoc` (`not-a-doc`), a damaged one
(`damaged`: missing entries, unsafe or repeated names, encryption, ZIP64, the entry and size
limits, a `meta.json` naming another document) and a newer one (`too-new`). Opened, the document
is its KDM state, with its docId and object ids (`crates/kdm/kdm-model/src/kdoc.rs`); saved, the
KDM state's content is written. The headless kit answers `file.identity` and `file.fork` from it.

The values inside the content (the `json` registers, map entries and run marks) follow the KDM
value rules: member names in lower camel case, words as lower camel case strings, a value of
several shapes as an object whose `kind` names the shape (`{"kind": "image", …}`; a line
spacing is the shared spacing's forms instead: a number of lines, `{"points": 14}` or
`{"atLeast": 14}`), no `null` (an unset member is left out), pairs of different
meanings as objects (`{"level", "start"}`, a connector end `{"id", "site"}`, a column
`{"width", "spaceAfter"}`). A number the model keeps in single precision is stored at that
precision (`1.15`). The theme is kition-office-core's shared `stored::Theme` in the root register
`theme` (with the colour map in `colorMap`). A run property that means what one of the shared
run marks means (`stored::RUN_MARKS` flagged shared, `KitDrawing` 10.8.1) has its name and value,
in run marks and wherever character properties are stored (styles, list levels, the paragraph
mark): `underline` (`none`, `single`, `double`, `thick`, `dotted`, `dashed`, `dotDash`,
`dotDotDash`, `wavy`, `wavyDouble`, `words`, …), `strikethrough` (`none`, `single`, `double`),
`caps` (`none`, `small`, `all`; `w:caps` and `w:smallCaps`, all capitals when both are on, as Word
draws them), `baseline` (0.3 superscript, -0.25 subscript, 0), `highlight` (one of the 16 highlighter colours
as a colour) and `link` (`{"kind": "url", "url"}`, a web address or `#bookmark`). What the file
says beyond the shared value is kept beside it (`strikethroughKept`: both strikethrough toggles when they say
more than the word; `capsKept`: both capitals toggles, likewise; `highlightKept: "none"` for a highlight turned off), written only then and
read only while the shared value is the one it was written beside. Doc's own run properties
(`position` in points, `hollow` for `w:outline`'s hollow letters, `shading`, `border`, …) keep their own
names. Every colour a person can set (a run's `color`,
`underlineColor` and `shading`, a border's `color`, paragraph, table, cell and table-style
shading, the page colour, the watermark) is the shared colour `kdm.Color` (kition-kdm's `Color`): `{"rgb": "#C00000"}`,
`{"theme": "accent1", "mods": [{"kind": "luminanceMultiply", "amount": 0.74902}]}`, `{"auto": true}` where the document says
automatic; an unset colour is left out. The model keeps no resolved value beside it: layout, the
renderer and PDF export resolve a colour through `theme` and `colorMap` where they need pixels
(`Document::palette`, `crates/engine/doc/src/color.rs`), so changing the theme rewrites nothing.
A `.docx` theme tint or shade (a byte `b`) scales the HSL luminance (ECMA-376 §17.3.2.6), which is
`luminanceMultiply` b/255 for a shade and `luminanceMultiply` b/255 then `luminanceOffset`
1 - b/255 for a tint; every byte comes back. What the `.docx` cached beside a theme colour that the colour does not give back
(`w:val="2F5496"` beside accent 1 shaded, or `auto`) is a `colorKept` / `shadingKept` member (a
border's `colorKept`, a table style's `fillsKept`): `{"value", "resolved"}`, written only when it
differs, used by the `.docx` writer only while the colour still resolves to `resolved`, never read
by an editor or agent. A highlight stays the word processor's palette word.

A drawing object stores kition-office-core's shared drawing types, named as `drawing.describe`
names them (`KitDrawing` section 10), so what `drawing.describe` answers is a subset of what is
stored, member for member (`crates/engine/doc/src/drawing.rs`). A shape's `kind` is `shape`,
`textBox` or `ink`; its outline is its `geometry` (`stored::Geom`: a DrawingML preset with its
`adjust` values by guide name, or custom paths, `{width, height, d, filled, stroked}`, with the file's
`a:custGeom` kept in `source` while the paths are what it evaluates to); `fill` is
`stored::Fill` (none, a colour, a gradient, a pattern), `stroke` `stored::Line` (width in points,
dash, caps, joins, ends) and `effects` `stored::Effects` (a translucent shadow or glow has its
opacity in its colour's `alpha`). An ink object's `ink` is `KitDrawing`'s stroke
(`ink::InkStroke`: tool, colour, width, points), its points in the frame's own points from its
top-left corner (scaled when the frame is resized). A picture stores `crop` (`[l, t, r, b]`
fractions), `adjust` (`stored::PictureAdjust`), the `geometry` it is cut to, and its `stroke`
and `effects`; a chart's or diagram's items have the shared fill and line. A text box's frame
is `text`, the frame members of the shared text body (`stored::TextBody`: `verticalAlign`, `insets`,
`wrap`, `autofit`; its `paragraphs` empty, the story being the document's own paragraphs). A
chart is the shared stored chart (`stored::Chart`, `KitDrawing` 10.9) with its values inline: the
`.docx` reader fills it from the chart part (the members the description names as the shared
codec reads them, then series paints, pens, markers, labels and points, every axis, the formats
of the title, legend and areas, every set of error bars, whether stacked line and area plots are
stacked to 100% (`percentStacked`), gaps and the rest), `drawing.describe` and `drawing.chart` go
through its conversion to the description, and the writer writes the read part back unchanged
unless what the chart describes differs from it (then the part is patched with the shared
codec); a chart made in Kition Doc keeps its part as made in `kept.xml`. A chart is drawn from
its part with the stored chart's `percentStacked`, and with every set of error bars that reaches
both ways along the values. In the KDM state a chart's
members are the entries of its `Chart` object's `parts` map and its drawing is drawn again on
every read. In the KDM state a
shape's, text box's or ink stroke's `value` register holds only its `kind`, its `frame` register
its size and turn in the shared frame's members (`width`, `height`, `rotation`, `flipH`, `flipV`)
beside the kit's own placement `float` (wrap, anchors, offsets, distances), and each other member
(`geometry`, `fill`, `stroke`, `effects`, `warp`, `text`, `story`, `ink`, `connection`, `vml`) is
a field of its own. Shared numbers lie on the grid an Office file holds (`stored::quant`:
whole EMU, 1/60,000 degree, 1/100,000); the `.docx` reader and writer convert DrawingML's units
at that boundary, and custom geometry is read with the shared `custgeom` reader (guides and arcs
evaluated). A theme colour in a fill or line is kept as the theme colour and resolved where it is
drawn. A picture and a kept package part are asset
references (`{"asset": "kition-asset:<sha256>", "mime"}`, kept relationships
`{"id", "relationshipType", "target"}`). Lengths are points,
angles degrees clockwise, ratios fractions (a character `scale` of `0.9`, a table's or cell's
`width` of `{"share": 0.5}`). Two numbers keep the word processor's own unit: paragraph spacing given
in lines (`spaceBeforeLines`, `spaceAfterLines`: `1.5` is one and a half lines of the paragraph's
grid or 12 pt), and a line spacing given as a number (`1.15` times single spacing). The model keeps the
file formats' units internally (percent, hundredths of a line, twentieths of a point) and
converts where it reads and writes JSON (`crates/engine/doc/src/stored.rs`), so the same value is
the same JSON in the file, in `inspect` and in commands. A date Kition makes is ISO 8601 UTC; a
comment's or tracked change's date read from a `.docx` is kept as the file wrote it.

### `.docx`

A `.docx` is read into the model and written from the model on every save, over the file it was
read from (the next point): the writer makes the main document, styles, numbering, settings, theme, font table, notes, comments, headers,
footers and the package's properties. What it does not make is kept as the file had it:

- **Saved over its file**: a `.docx` opened is kept in memory (`crates/engine/engine/src/opened.rs`),
  and a save writes what nobody changed as that file has it (kition-base
  `kition_office_core::original`; `crates/formats/docx/src/over.rs`). The kit writes the package
  twice, for the document as the file was read and as it is. A part that is the same in both is the
  file's, byte for byte, with its relationships; in one that changed, only what differs between the
  two writings is the kit's, and every other paragraph, run and property, with what the reader does
  not know, is the file's (`kition_office_core::merge`, with what the elements are in `grammar.rs`).
  With nothing changed the saved file is the file. This holds because the kit calls the things of a
  document what the file calls them (`Names`: its parts, the numbers of its notes and comments, its
  default style), and gives new ones names and numbers that nothing in the file has. The ids Kition
  gives paragraphs are written into a file without them only where a reader would give another. The
  file is the one saved last once the host says it was written (`mark_saved`), and the one read last
  when it is read again. It is no part of the document or its KDM state. A document made from a
  template takes its text and styles the same way, and nothing the file says of itself.
- Every other part the package or the main document relates to (custom XML data and its properties
  part, a glossary of building blocks, web settings, a thumbnail, add-in parts...) is kept in
  `Document::passthrough` with the parts it reaches, its content type and its relationships
  (`kition-doc:package.kept` and the embedded-parts manifest, `crates/formats/docx/src/package.rs`)
  and written back byte for byte, related from where the file related it. Charts, smart graphics,
  OLE objects and a macro project keep their parts the same way.
- Quick Parts and AutoText are entries of that glossary (`crates/formats/docx/src/glossary.rs`),
  for a `.docx` and a `.kdoc` alike: the commands read them there, and write one into the part's
  text beside the others, which stay byte for byte. An entry is told from the others by its name,
  its gallery and its category (`Saved`): one is saved in the category "General" of the command's
  own gallery, in place of the entry with the same three, and where several have one name, putting
  one in or deleting it takes the gallery or the category too. Its styles are matched with the
  glossary's by name, and its lists, pictures and charts get parts and numbers of their own there. A
  `.kdoc` names the glossary like its other kept parts, and carries its bytes where no host stores them
  (an agent's run without the editor). Where a file only names it and its bytes are not at hand, its
  entries cannot be listed, and saving one is refused: it would take the place of those.
- A limit: in the KDM state the kept parts are one value (`passthrough`, `crates/kdm/kdm-model/model/schema.json`).
  Of two people who change them at the same moment, each saving a Quick Part say, the later change
  stays and the other is lost. Two entries are text of one glossary part, so a value for each part
  would not keep both. An agent's command that reads or writes them rests on `passthrough`: a change
  to them since it read the document refuses it.
- Content controls (`w:sdt`) and custom XML elements (`w:customXml`) around paragraphs, tables,
  table rows and runs are `Wrapper`s (the element with its properties, without its content): a
  block's `wrap` (the KDM `Block.wrap` field), a row's `wrap` (`Row.wrap`: a repeating section
  around rows and its items) and a run's `sdt` (the text field's `sdt` mark), written back around
  the same content. A content control is a model object, the wrapper's `ContentControl`: its name
  (`w:tag`), shown name (`w:alias`), kind, lock, placeholder, list items, date and date format and
  check box state (`crates/formats/docx/src/control.rs`). Its value is its content, which lays out
  as any other text. The wrapper's markup keeps what the model does not hold (the control's
  `w:id`, its run properties, data binding, extension elements) and, where the file had an element
  whose value the model holds, that element without its value, so each value is written back in
  its place. A control bound to the document's data (`w:dataBinding`: its properties, or a custom XML
  part) shows a value kept there, which other programs show instead of its content: a save writes a
  changed content into the data too where it is sure which element that is, that it holds nothing but
  text and what the control says, and else takes the binding off and leaves the data alone
  (`crates/formats/docx/src/bound.rs`). A table of contents' control is the writer's own.
- What else the file says of its content that the model does not hold is a `Wrapper` as well, on
  the text, block, table row or section it belongs to (`WrapperKind`; `crates/formats/docx/src/marks.rs`),
  so an edit elsewhere never loses it: a legacy form field's and an add-in's field data, a phonetic
  guide over its text, a hyperlink's tip and target frame, the address of a linked picture, the mark
  of a tracked row or cell, a section's note options. Emphasis marks (drawn from there) and other run properties the
  model has no member for stay with the run's `text_effects`. The ranges some people may edit, other
  files' content (`w:altChunk`) and drawings Kition Doc cannot show stand as opaque objects where
  they stood, with the parts they use. Embedded fonts and the settings' note options are kept with the
  package's parts.
- A part that cannot be read (its bytes damaged, or not XML) is never lost without a word. When it
  holds what the document shows (the main part and its relationships; the styles, numbering, notes,
  comments, headers and footers the content uses) the file does not open and the message names the
  part (`DocxError::Unreadable`). Styles, numbering, notes and comments nothing uses are written back
  as they were. Without any other (a picture, a font, the settings, the theme, the properties, custom
  XML, the parts beside the comments) the document opens, and `read_noting` names what is not in it:
  the editor says so once, as the file opens, and the document's summary says it to an agent.
- Fields more than 32 levels deep and tables more than 24 (a control or another wrapper around a
  table takes a quarter of a level) are not kept apart. `Names::flattened` counts those the reading finds: a table inside
  such a table too, not the fields inside one. The editor says how many as each file
  opens, and so does the summary where the body holds something (with an empty body it is `empty`).
- A `.docx` carries no Kition identity and no user ids (document-data A1): the KDM state's
  `DocId` stays the state's own, a `.docx` opens as a new document each time, and the headless
  kit's `file.identity` and `file.fork` see only a `.kdoc`'s (`FileIdentity::Embedded`,
  `bindings/headless/src/lib.rs`). What Kition keeps of comments beside Word's (where a comment
  mentions someone, by name only, and what a thread suggests) is a custom XML part of Kition's
  own, `customXml/item<N>.xml` (`<kition xmlns="urn:kition:doc:1"><comments>`, with its properties
  part and a `customXml` relationship from the document; `crates/formats/docx/src/doc_id.rs`). A
  `<docId>` or a mention's `person` an older file holds there is not read.

### Comments

Comments are the document's `CommentThread` and `Comment` objects (D2), the same on every host. A
`.kdoc` keeps them in its content with their authors' principal ids. A `.docx`'s Word comments open
as threads whose comments have the file's author name (`name`) and no principal (`author` empty);
saved as a `.docx`, every thread is written as Word comments under its authors' names. A mention
is written by its name; read back, its name stands for the person until the document's comments
part (`comments.json`, a mirror for both formats) gives back the authors' and mentioned people's
user ids by comment id (kition-base `reconcileComments`). The comments panel follows the one
permission rule of the shared comment commands (KitCommon CM-C12): Doc gives it no `canEdit` or
`canDelete` of its own.

By hand (`web/tests/comments-by-hand.mjs`), a person comments on exactly the text they select. New
Comment is in the floating toolbar over text selected with the mouse, the right-click menu, the
panel, Review and Insert, and on Cmd/Ctrl+Alt+M (New Comment's key in every kit); with nothing selected it selects the word at the
caret first. The thread's place is fixed when the field opens (`comment.anchor`), the field quotes
it and the text stays selected. Commented text is shaded on the page whatever the review display,
with a flag at its start (`CommentMarks.tsx`); the flag or a click on the text shows the thread
beside it, and the click also puts the caret there, so the text can be edited, and a drag from it
selects. A thread chosen in the panel selects its text and brings it into view. Suggest a Change
(the floating toolbar, the right-click menu; `SuggestBox.tsx`) writes `comment.add` with `suggest`.
A commenter (a read-only document that takes comments) has the same entries, with a floating
toolbar of Copy, New Comment and Suggest a Change; a reader has none.

### Pictures and kept parts are the host's assets

The KDM state never holds bytes. A picture is a `Media { key, asset, mime }` object and a package
part kept verbatim a `passthrough` entry `{ asset, contentType, rels }`, `asset` being
`kition-asset:<sha256>` (the kit asset standard, `crates/kdm/kdm-model/src/asset.rs`), so a change
carries references only and the SDK's blob bundles (`blobs`, `blobsSince`, `addBlobs`) are always
empty. The engine still needs the bytes to lay out, draw and write a `.docx`: the session keeps
them by hash for this session only. The editor (`web/src/assets.ts`) keeps every asset the
document names in the host's store once (`assets`, `assetBytes`, then `asset.put`; a picture
inserted from the ribbon is kept before it is inserted, and refused where the host keeps no
assets), and hands the engine the bytes of those it shows and lacks (`wantedAssets`, `asset.get`,
then `addAsset`). A file brings the bytes of its own pictures, and a `.docx` is saved with them in
`word/media/`. A picture or a part whose bytes are not here is empty in the engine's document, which
knows what it is named by (`Document::not_here`): it is written and copied as that, never as the reference
to no bytes, whoever recorded the document (a file read again, a stored state, a paste).

A save of the document's own file is never held back by a picture, for what a person wrote matters
more. It waits for the pictures still on their way (`PICTURES_WAIT_MS`, 20 seconds in all), then
writes: a picture still missing leaves its empty frame in a `.docx`, and a `.kdoc` names it. What the
file lacks is said and not hidden: the engine keeps what it wrote the file without
(`bindings/wasm/src/left_out.rs`, `lacking`), the editor tells the person once, with the pages, and the
document's summary tells an agent. A copy, an export and a print are refused instead: one that lacks
a picture looks done and is not.

A `.kdoc` the editor wrote, copied or mailed out of the workspace on its own, comes without its pictures: they
go along in the package the host makes (Send a Copy). Opened where the store has not got them, the
editor says so, with the pages (`DocAssets.notHere`).

### Which bytes a `.kdoc` carries

A `.kdoc` carries the bytes whoever opens it next would not find otherwise, and no others (the asset
standard, K3). Who writes the file decides, never how the document came to be open, nor which command
writes it: a save, a save under another name, a copy, a merged draft, a fork, a state or a shared
document written to a file.

- **The editor** puts every asset in the host's store, so its file names them; of one the store does not
  take the person is told (above). Those the file was opened with are the exception: it goes on carrying
  them.
- **The kit served over the Kit Process Protocol** (an agent without the editor, a server) has no store
  to put them in, whether or not its host keeps one. Its file carries all it has the bytes of.

Either way only for what the document shows, wherever that is (the text, headers and footers of every
kind, notes, comments, text boxes, tracked deletions: `Document::shown_media`), and for the package parts
something in it needs, as the `.docx` writer chooses them: those its charts, diagrams, embedded objects and
other drawings lead to, and all it keeps without showing it (saved Quick Parts, custom XML, macros,
signatures). A picture deleted or replaced, and the parts of a deleted object
(`kition_doc_docx::parts_of_deleted_objects`), stay in the KDM state and in the session, so Undo brings
them back and the next save carries them again; the file does not hold them for whoever it is given to. An
asset named and not here is only named, and the document says so.

The rule is in `DocDocument::kdoc_file` and `kdm_model::assets_in_use`; the entries are written and read
by `kdm_model::kdoc`. Opening takes the bytes from the file first, so the editor asks for none of them
(`wantedAssets`) and keeps them in the host's store too, as it does those of a `.docx`. An entry whose
bytes do not hash to its name is no asset and is left out. A file made from another (`file.fork`, a new
document from a template) carries what that one did of what it still uses.

## Where the hand's gestures live

What a person does with the mouse and the keys is handled in the engine's crate for the editor,
`bindings/wasm` (`kition-doc-kit`), not in `web/` and not in `engine`: its `KitTools`
implementation (`lib.rs`) takes the editor's pointer, key and text events and turns them into
commands. Clicks, multi-clicks, the selection bar, drags with edge scrolling and dragging text
(`text_tool.rs`), table cells, borders and handles (`table_tool.rs`), pictures and drawing
objects (`objects.rs`), headers, footers, text boxes and links (`stories.rs`), the input method's
composition (`composing.rs`), Chinese words (`words.rs`), the right-click menu's rows
(`context_menu.rs`) and the paste options (`pasted.rs`) are there, each ending in a command
(`caret.set`, `select.range`, `text.move`, `table.columnWidth`, ...) so a person and an agent go the
same way, with the caret, the selection and the previews coming back as overlays. Where a
person's key does something other than the command an agent runs (Tab at a paragraph's start,
Backspace after a table or a picture, Cmd+A in a table, Read Mode), the difference is in the
key path of `lib.rs` and the command keeps its declared behaviour. `web/` only forwards the
events, draws the overlays and holds what is the browser's: the system clipboard, the
right-click menu and dialogs, the input method's hidden field, following the caret with the
view; the find bar, the export dialog, the comments panel and the zoom are the editor frame's
(KitCommon 1.0), over the engine's common commands. How the hand should behave is [parity/hand-parity.md](parity/hand-parity.md).
`web/` is styled only with the host's theme tokens and kit-editor components, takes typed text
through kit-editor's `TextSink`, and reads and writes files only through the host.

## Typing: the commands, and a person's keys where they differ

Typing, Enter, Backspace, Tab, lists, AutoCorrect and AutoFormat follow the behaviour in
[parity/typing-parity.md](parity/typing-parity.md), pinned by
`crates/engine/engine/src/tests_typing.rs` (keys go through the same commands as the keyboard). A
person's keys differ from the commands in three places (Tab at a paragraph's start indents its
first line, Backspace at the start of the paragraph after a table does nothing, Backspace after an
inline picture selects it first): that is the key path of `bindings/wasm/src/lib.rs`, the commands
an agent runs keep their declared behaviour, and [parity/hand-parity.md](parity/hand-parity.md)
lists every such place. Behaviour, documentation and tests change together, and a typing fix
lands with a test in `tests_typing.rs`.

## Shared with the other Office kits

Doc, Sheet and Slide share their drawing objects (shapes and text boxes) through kition-base's
`kition-office-core` crate, which each of them depends on from kition-base's git repository, pinned
by revision in `Cargo.toml`: the preset shape outlines, the `KitDrawing 1.0` commands
(`drawing.*`) and the gestures, with kit-editor's drawing controls in the ribbon. A kit depends on
them and never copies them. Whatever else all three kits hold (equations, smart graphics, charts,
ink, and later the PDF and picture export) belongs in `kition-office-core` too: it moves there
rather than staying a copy in one kit.

## Fonts

A text gets the face its font table and Word's substitution rules give it (`word.rs`), out of three
sources: a font the host lends (engine contract E9b), the kit's own fonts and the metric-compatible
and Chinese, Japanese and Korean ones of kition-resources. A lent font comes before one of the same name
the kit has, and draws only text that names it or a script no font of the kit has: what a document
looks like does not depend on the ones opened before it.

The engine has one font compiled in, Source Sans 3 Regular, which everything falls back to: in a page
and in the `kition-doc` executable alike. The others are files the kit brings (`kit.json`
`resources`), which `resources.lock.json` lists with their SHA-256, license and package. No package of
the kit holds one; the host lends each when a text needs it (E9c):

- `to_come.rs` describes each file: the names, style, weight and characters of its faces, written by
  kition-base's `catalogue` example and held to the files by `tests_to_come.rs`. From that the
  database has a *face to come* for each one, and one for each family the host says it can lend. A
  lookup finds it as it would the font itself, so the rules in `word.rs` and the layout do not know
  the difference, and it asks for nothing.
- What needs the file (shaping, line metrics, an outline, axis settings) notes it as wanted
  (`FontFace::need_file`). `package_resources()` and `font_families()` of the kit answer what was noted.
- Until a file is here the page draws the characters it is needed for (`FontFace::need_text`) with a font
  of its system (`interim_text()`, `add_interim_glyphs()`): the face to come has those shapes at the file's own
  widths and line height, so a person reads the document at once and its lines stay when the file comes.
  When the file is here, the faces to come give way to its own and the pages are laid out again.
- A document that opens is not laid out twice for that: `layout::want_fonts` first goes through its
  text and looks each character's face up as the layout does, without shaping or breaking lines.
- Until then the text takes its room from Source Sans 3 and draws nothing in place of a character
  that font has not: no box flashes up.
- Of the host's families only the first stand-in it has is asked for, one face at a time. Between the
  asking and the answer text is drawn with the fonts that are here: a host may take its time, or
  lend nothing.
- Pages for a file or a printer (`for_output`) are laid out with the fonts that are here.

A process with no host to lend them (a test, a tool) has the font compiled in and the installed ones.
The crates' tests turn on the feature `testing` of `kition-doc-fonts`, in `[dev-dependencies]` only:
with it the database reads the kit's files out of this repository and its kition-resources checkout, all
but the metric-compatible families (their texts are in the default font, Aptos, and their measures are
those of the face it takes without Carlito). They are read, not compiled in, so no build of the
executable holds them. `bindings/wasm/tests/package_fonts.rs` and the tests of `bindings/headless` draw
with every font, as the page and the program do.

Tests that depend on a particular font being absent or on fixed text measurements hold a
`kition_doc_fonts::repository_fonts_only()` guard. While it is held, lookups on that test's
thread use the kit's fonts without the machine's installed faces. Other tests keep their own
view of the installed fonts.

A font whose licence forbids embedding (`OS/2` fsType) is not written into a PDF: its text is drawn as
outlines, with the text itself hidden behind them.

## Never crash

People trust Kition Doc with their writing, and a crash loses their work, so a crash is fixed
before anything is built on top of it, and no feature ships through a panic path.

- No `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!` or `unimplemented!` outside tests,
  and no `unsafe` (`unsafe_code = "forbid"`). Each production crate root carries
  `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]`,
  and a new crate starts with it; tests may unwrap (`.clippy.toml`).
- Errors are `Result<T, E>` through the crate's error type and `?`. An unfinished feature returns
  an error or is disabled; it never panics.
- Numbers that come from input (files, commands, an agent's parameters) are hostile: `get()`
  instead of `[i]`, strings sliced only at char boundaries, checked or saturating arithmetic,
  clamped sizes, capped allocations, bounded recursion.
- `Session::run` turns an escaped panic into an error and restores the document. It is a safety
  net, not a licence.
- Every crash fix lands with a regression test. `hostile_params_never_panic`
  (`crates/engine/engine/src/tests.rs`) runs every command with junk parameters.

## Testing and gates

- `#[test]` functions and property-test blocks: model, layout, DOCX round-trip and hostile input,
  `.doc`, formats, typing parity (`engine/src/tests_typing.rs`), bidi; `hostile_params_never_panic`
  runs every command with junk params.
- `cargo xtask ci`: fmt, clippy `-D warnings`, tests, asset attribution, layering, wasm build.
- `cargo xtask parity` regenerates [`parity-checklist.md`](parity/parity-checklist.md); a test keeps the
  catalog percentage above a floor that only rises.

## Live document editing

With a host that offers ordered editing, the editor announces `live-editing` in the UI protocol handshake. The document macro exposes start, export, receive, acknowledge and per-batch object attribution through Doc's KDM state. The SDK rebases pending transactions and owns personal undo in a live session. The host saves the file and the KDM state snapshot together; pictures are the host's assets (above). A late writer opens that checkpoint, starts at its server sequence and receives each subsequent batch in order.

The lease scope names a persistent model object. A command affecting several existing objects acquires its scopes before execution and releases them on completion. Moving or resizing an existing frame or dragging a table border holds the scope from press to release; before the release writes, the editor confirms the scope is still this session's (`reconfirm`). If it expired and another session holds it, or the host cannot be reached, the drag is dropped, nothing is written and the person is told (`web/src/leaseDispatch.ts`). A host refusal supplies the holder's name and colour.

| Content | Lease scope |
|---|---|
| Body or table-cell text, character marks and text-box text | Free positional editing |
| Table structure, rows, columns, cell properties and merges | `table:{objectId}` |
| Image, shape, chart and text box frames, their properties and chart data | `frame:{objectId}` of the inline |
| Header, footer, footnote or endnote | `part:{objectId}` |
| An existing comment thread and its replies | `thread:{objectId}`, with comment permission |
| Paragraph properties stored together | `paragraph:{objectId}` |
| Existing revision and media entries | `item:{objectId}` |
| Document registers, including settings, core properties, sources, style defaults, final section and numbering | `document:{field}` |
| Individual style and list definitions stored in maps | `document:{field}:{key}` |

Page breaks produced by layout and the screen rectangles used for presence are derived. The editor shares its selection endpoints in KDM state text coordinates. The SDK draws peer and author marks over the canvas using the local layout, scroll position and zoom.
