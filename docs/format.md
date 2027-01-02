# The doc file format

What a Kition Doc file holds. The sections outside the generated part are written by hand; see
kition-base's `docs/platform/kit-format-page.md` for what each holds, and
`docs/platform/data-architecture.md` for the layers they build on.

## The file and its entries

Kition Doc edits two kinds of file:

- **`.docx`**, the Office Open XML word processing document, is the file new documents are made
  as and the one most documents are. It carries the document's id in Kition's own custom XML part,
  so a `.docx` opens as the same document every time. A `.docx` is rewritten from the model on
  each save; what the model does not hold is kept and written back (see "Round trip").
- **`.kdoc`**, Kition's own document file, media type `application/vnd.kition.doc+zip`. It is the
  Kition document file of `KitModel` M25 to M27, read and written by kition-base's
  `kition-container` (`crates/kdm/kdm-model/src/kdoc.rs` holds this format's parameters). A ZIP
  whose entries are, in this order:

  | Entry | Compression | Content |
  | --- | --- | --- |
  | `mimetype` | stored, first, no extra field | `application/vnd.kition.doc+zip` |
  | `meta.json` | DEFLATE | `format` (`kition.doc`), `formatVersion` (1), `kit` (`kit.doc`), `kdm` (1), `schemaVersion` (the document's minimum schema version), `docId` |
  | `content.json` | DEFLATE, level 6 | the document's content in the KDM content encoding: the objects below, their state and nothing else |
  | `assets/<sha256>`, any number, sorted by name | stored or DEFLATE | the bytes of one asset the content names, `<sha256>` being their SHA-256 in 64 small hexadecimal digits |

  The file holds no history and no view of the document (the page shown, the zoom). A picture is a
  `Media` object holding an asset reference (`asset`, which is `kition-asset:<sha256>`, and `mime`,
  `KitModel` M30), and so is a package part kept from a `.docx`, in `passthrough`. The bytes are in the
  `assets/` entries where whoever opens the file would not find them otherwise, as in every file an
  agent or a server writes; a file the editor writes names them, and its host keeps them
  (`docs/architecture.md`, "Which bytes a `.kdoc` carries"). So a reader takes an asset from the file
  first, then from its host, and shows a placeholder for one that is in neither: an asset without an
  entry is no damage. An entry whose bytes do not have the hash it is named by is not that asset; it is
  passed over and not written back. The content may name pictures the document no longer shows, and parts
  of objects it no longer has, kept for Undo; the file holds no bytes of those.

  Any other entry with a safe name is kept byte for byte and written back after these, and the same
  content with the same assets is the same bytes.

  A reader refuses a file, opening nothing, with one of three codes: `not-a-doc` (no stored
  `mimetype` first entry naming the document's media type, or a `meta.json` or content that names
  another format or kit), `too-new` (a newer `formatVersion`, or a minimum schema version newer
  than the kit's) and `damaged` (a missing entry, an unsafe or repeated entry name, encryption,
  ZIP64, a size or count over the limits, a `meta.json` whose `docId` is not the content's, a
  `content.json` with a `version`, which is a host's snapshot).

The editor also reads `.html` and `.htm` for viewing, and imports other formats (`.doc`, `.odt`,
`.rtf`, Markdown, plain text) into a new document; none of them is a Kition file.

## The kit's own value types

The values that are not shared types, with an example of each. Every member is lower camel case
and every word value lower camel case (`KitModel` M28); a member that is not set is left out.

**A paragraph** is a `Block` object: `paragraph` holds its properties (`props`), its paragraph mark's
run properties (`mark`) and, for the last paragraph of a section, that section's page setup
(`section`); `text` holds its runs, each run property a mark of its own.

```json
{ "$type": "Block", "kind": "paragraph", "id": "para:1A2B3C4D",
  "paragraph": { "props": { "style": "Heading1", "spaceAfter": 6, "lineSpacing": 1.15 },
            "mark": { "fontFamily": "Aptos" } },
  "text": [{ "insert": "Quarterly ", "attributes": { "bold": true } }, { "insert": "report" }] }
```

**Run properties** are marks of a paragraph's `text` (`CharProps` under "Definitions"). The ones
that mean what a run mark of the shared office text means take its name and value (`fontFamily`,
`fontFamilyEastAsian`, `fontFamilyComplexScript`, `fontSize`, `bold`, `italic`, `underline`,
`underlineColor`, `strikethrough`, `baseline`, `caps`, `spacing`, `kerningFrom`, `color`,
`highlight`, `link`, `language`, `proofing`, `themeFont`, `themeFontEastAsian`,
`themeFontComplexScript`; a theme font is stored beside the font it stands for, only while the font
is still that one);
the rest are the kit's own (`hollow` is a toggle: hollow letters, `.docx` `w:outline`; the shared
`outline` is a stroke, which this kit's text does not have). Three marks hold
references: `insertedBy` and `deletedBy` name the `Revision` of a tracked insertion or deletion,
`formatChange` the revision of a tracked formatting change (`revision`) and the properties before it
(`before`). On each U+FFFC, the mark
`object` names the `Inline` object the character stands for. Run properties this version has no
mark for are kept together in the mark `extra`.

```json
{ "insert": "Sales", "attributes": { "bold": true, "color": { "theme": "accent1" }, "insertedBy": "<Revision object id>" } }
```

**A drawing object** is an `Inline` object. A shape, a text box and an ink drawing keep their kind
in `value`, their size, turn and placement in `frame` and every other member in an entry of
`look`, so two people changing different members of one shape both keep their change:

```json
{ "$type": "Inline", "uid": "shape:21", "value": { "kind": "shape" },
  "frame": { "width": 120, "height": 60, "rotation": 30,
             "float": { "wrap": "square", "horizontalFrom": "column", "verticalFrom": "paragraph", "x": 0, "y": 0,
                        "wrapDistance": { "left": 9, "top": 0, "right": 9, "bottom": 0 },
                        "effectExtent": { "left": 0, "top": 0, "right": 0, "bottom": 0 } } },
  "look": { "geometry": { "preset": "ellipse", "adjust": {} }, "fill": { "color": { "rgb": "#FFFF00" } },
            "stroke": { "color": { "rgb": "#000000" }, "width": 1 }, "uid": "shape:21" } }
```

A picture, a group, a field, a note reference, a bookmark and an equation keep the whole object in
`value` (`ImageObject`, `GroupObject`, `FieldObject`, ...). A chart keeps its frame in `frame`, the
rest of the object in `value` and its stored chart in a `Chart` object, one `parts` entry per
member of the shared chart. A diagram's drawing is kept as `items`, pieces in the frame's points
whose text colour is `#RRGGBB`.

**A table** is a `Table` object (`props`, its columns' `Col` objects and its `Row`s); a row and a
cell have `props` of their own, and a cell's content is a list of `Block`s.

**Styles and lists** are entries of maps, so styles and lists two people add at once are both
kept. A style is the `styles` entry of its style id, `{ "order": <its place>, "style": {...} }`; a
list is the `lists` entry of its object id, `{ "order": <its place>, "list": {...}, "definition": {...} }`,
and a paragraph names its list by that id (`props.numbering.list`). List definitions no list uses
are in `numbering`.

**Comments** are the shared `CommentThread` and `Comment` objects. A thread's `anchor` is the
shared `kdm.CommentAnchor`: `ids` are the `Block`s the range covers (the first holds its start),
`field` is `text`, `range` counts characters from the start of the first one's text, running on
past its end with a paragraph break counting one, and `quote` is the text it held, paragraphs
joined by a line break. A comment with no range is anchored on the document (`{"ids":
["document"]}`). Where a `.docx` needs more, the thread's `props` (`AnchorProps`) keeps it: `end`
for where a range across paragraphs ends in the last one, `only` for a range with one end, `ranks`
for the order of comment anchors at one place and `startMarks`/`endMarks` for the run properties of
its ends. A comment's `props` keeps the file's ids and dates, a reply's own range (`anchor`, with
`anchorProps`) and, when the plain text does not say it all, the formatted text (`blocks`).

A reference inside a value to a revision, a part, a list or a `Block` is the object id it names;
one that named no object when it was written (a file's dangling reference) is kept as the number
it was (`ObjectRef`).


## Units

The `KitModel` M29 units: a length, a position, a size, an indent, a space and a font size are in
points (a letter page is 612 x 792 points), an angle in degrees clockwise, and a ratio (a width
share, a character scale, a crop, a baseline shift, an opacity) a fraction with 1 for 100%. The
kit's own other units:

- `spaceBeforeLines`, `spaceAfterLines` and a `multiple` line spacing's `value` are lines (1 is
  single spacing);
- a `runs` or `codeRuns` item's `len` and a code field's `start` and `len` are bytes of the text's
  UTF-8; a comment anchor's `range` and its `props.end` are characters (Unicode scalar values);
- a drawing object's id (`Inline.uid` and the `uid` of its value) is `shape:` and the number the
  `.docx` names it by (`wp:docPr/@id`), an equation's `equation:` and its number; `paragraphId` and a
  wrapper's `id` are the numbers the kit's tools and the `.docx` name objects by, kept so a saved
  file numbers them the same;
- a paragraph's `outlineLevel` is the level, 1 to 9, and 0 for body text (which overrides a style's
  level);
- a preset shape's `adjust` values are the geometry's guide values, as the shared `office.Geom` says.

## Kept members

Members the kit keeps from a `.docx` and writes back unchanged; an editor or an agent never reads
or writes them:

| Where | What |
| --- | --- |
| `colorKept`, `shadingKept` (run marks, paragraph, table and cell properties, borders) and a table style's `fillsKept` | the file's own value of a theme colour, written back while the colour still resolves to the colour it resolved to when read |
| `strikethroughKept`, `capsKept`, `highlightKept` (run marks) | the strike toggles, the capitals toggles (both on is `caps: "all"`) and a highlight turned off, where the shared `strikethrough`, `caps` and `highlight` do not give them back |
| `textEffects` (run mark) | the run's `w14:` text effects, as their XML |
| `sdt`, `control` (run marks), `Block.wrap`, `Row.wrap`, `wrap` of whole paragraphs and tables | content controls, custom XML elements and a template's named fields (`wpsCustomData:docfieldStart` to `docfieldEnd`) around runs, blocks and table rows, and the room their marks take; a content control's or named field's own properties are its `contentControl`, the rest of its markup is `xml` |
| `Document.passthrough` | package parts the kit does not read (embedded objects, custom XML, ...), each an asset reference with its relationships; read-only |
| `ole` (pictures), `vml` (shapes), `graphic.source` (charts and diagrams) | the embedded object, the VML and the chart or diagram parts the file gave, with their relationships |
| `opaque` inline objects | markup the kit does not edit, with the text it shows |
| `Row.props.exceptions` | a row's table property exceptions |
| `Document.customPropsKept`, `settings.compatFlags`, `settings.fontCharsets` | custom properties the shared document properties do not hold, compatibility options and the fonts' character sets |
| `paragraphId`, `numberingChange`, `textAlignment`, `Comment.props` (`date`, `paragraphId`, `durableId`) | ids, a numbering change and settings the file gave, written back as they were (a comment's `date` is the file's own spelling of its local time, beside `created`) |
| shared types' kept members | a chart's `kept` part |

What is regenerated on every save of a `.docx`: the document part, styles, numbering, settings,
headers, footers, notes, comments and the document properties, from the model; a chart's part is
patched for the members the stored chart describes; a diagram is drawn again from its source.

## What can be linked to

The kit declares no `view` members of its own yet: a link names the document. The objects its tools
name by tool id are paragraphs and table rows (`Block.id` and `Row.id`, the `.docx` paragraph id),
parts (`part:<id>`), comment threads and comments (`thread:<id>`, `comment:<id>`) and drawing objects
(`Inline.uid`, `shape:<n>`).

## Round trip

**`.docx`.** Read into the model: page setup and sections, headers and footers, paragraphs and
runs with their properties, styles and the document defaults, lists, tables, footnotes and
endnotes, text boxes, shapes, pictures with their crops and corrections, ink, groups, connectors,
charts, diagrams, equations, fields, bookmarks, hyperlinks, comments, tracked changes, the theme,
settings, document properties and bibliography sources. Kept and written back unchanged:
everything in "Kept members". Not kept: content controls around table cells (a wrapper is kept around
the paragraphs, tables, table rows and runs it held), and the parts headers and footers relate to
that no writer of the kit writes. A chart member the stored chart does not describe is read, shown
and kept in the file while the chart is not edited; an edit of such a member is not written to the
`.docx`.

**`.kdoc`.** Everything above, as the content the generated part describes; a `.kdoc` saved
unchanged is the same bytes.

<!-- kition-format:begin (generated by kition-base tools/format-page.mjs from the schema; edit the schema, not this text) -->

## Object types

Generated from the kit's `model/schema.json` (`kit.doc`, schema version 1). The root type is `Document`. A field left out of an object is empty (KitModel M5); a value's kinds are KitModel's field kinds, and a described value has the shape given here (KitModel M31).

### `Document`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `body` | list | `Block` |  |
| `colorMap` | json | [`office.ColorMap`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officecolormap) | optional |
| `customPropsKept` | json | array of object: `name`, `kind`, `value` | optional, Custom document properties a `.docx` gave that the shared properties do not hold, kept and written back. |
| `lastSection` | json | [`SectionProps`](#sectionprops) | optional, The last section's page setup (each other section's is on the paragraph that ends it). |
| `lists` | map | entries `*` | The lists, keyed by their object id. |
| `media` | list | `Media` |  |
| `numbering` | json | members `definitions`, `lists` | optional, The list definitions no `lists` entry holds, and the lists without an entry of their own. |
| `parts` | list | `Part` |  |
| `passthrough` | json | members `*` | optional, read-only, Package parts a `.docx` had that the kit does not read (embedded objects, custom XML, ...), by part name, written back as they were. |
| `properties` | json | [`office.DocProps`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officedocprops) | optional |
| `revisions` | list | `Revision` |  |
| `settings` | json | members `trackChanges`, `defaultTab`, `evenOddHeaders`, `mirrorMargins`, `autoHyphenation`, `pageColor`, `watermark`, `footnoteFormat` and 13 more | optional, Document-wide settings. |
| `sources` | json | array of object: `tag`, `kind`, `author`, `title`, `year`, `publisher`, `city`, `journal` and 3 more | optional, Bibliography sources. |
| `styleDefaults` | json | members `defaultMarks`, `defaultParagraph` | optional, The document's default run and paragraph properties. |
| `styles` | map | entries `*` | The styles, keyed by style id (`<id>#<n>` for a later style with the same id). |
| `theme` | json | [`office.Theme`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officetheme) | optional |

`Document.customPropsKept[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `kind` | string |  | required | Its `vt:` type (`lpwstr`, `i4`, `bool`, `filetime`, ...). |
| `value` | string |  | required |  |

`Document.lists` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | object: `order`, `list`, `definition` |  | required |  |

`Document.lists.*` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `order` | integer |  | required | Its place among the lists. |
| `list` | [`ListValue`](#listvalue) |  | required |  |
| `definition` | [`AbstractList`](#abstractlist) |  |  | Its definition. |

`Document.numbering` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `definitions` | array of [`AbstractList`](#abstractlist) |  | required |  |
| `lists` | array of [`ListValue`](#listvalue) |  | required |  |

`Document.passthrough` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`KeptPart`](#keptpart) |  | required |  |

`Document.settings` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `trackChanges` | boolean |  | required | Edits are tracked. |
| `defaultTab` | number | points | required | The distance between default tab stops. |
| `evenOddHeaders` | boolean |  | required | Even and odd pages have their own headers and footers. |
| `mirrorMargins` | boolean |  | required |  |
| `autoHyphenation` | boolean |  | required |  |
| `pageColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `watermark` | object: `text`, `fontFamily`, `color`, `diagonal`, `semitransparent` |  |  | A text watermark. |
| `footnoteFormat` | one of `decimal`, `upperRoman`, `lowerRoman`, `upperLetter`, `lowerLetter`, `ordinal`, `cardinalText`, `ordinalText`, `decimalZero`, `bullet`, `none`, `chineseCounting` and 5 more |  | required |  |
| `endnoteFormat` | one of `decimal`, `upperRoman`, `lowerRoman`, `upperLetter`, `lowerLetter`, `ordinal`, `cardinalText`, `ordinalText`, `decimalZero`, `bullet`, `none`, `chineseCounting` and 5 more |  | required |  |
| `footnoteNumbering` | [`NoteNumbering`](#notenumbering) |  |  | Where footnote numbers start, in the sections that do not say. |
| `endnoteNumbering` | [`NoteNumbering`](#notenumbering) |  |  | Where endnote numbers start, in the sections that do not say. |
| `citationStyle` | one of `apa`, `mla`, `chicago`, `ieee` |  |  | How citations and the bibliography are written; without it, as `apa`. |
| `protection` | string |  |  | The editing restriction a `.docx` gave (`readOnly`, `comments`, `trackedChanges`, `forms`). |
| `compatMode` | integer |  | required | The `.docx` compatibility mode (15 for the current one). |
| `gridHorizontal` | number | points | required | The drawing grid's horizontal spacing. |
| `gridVertical` | number | points | required | The drawing grid's vertical spacing. |
| `math` | object: `brkBin`, `brkBinSub`, `wrapIndent`, `wrapRight` |  |  | Document-wide equation options. |
| `compatFlags` | array of string |  |  | Compatibility options a `.docx` set, by element name, kept and written back. |
| `punctuationCompression` | string |  |  | How East Asian punctuation is compressed (`doNotCompress`, `compressPunctuation`, ...). |
| `themeFontLanguages` | object: `latin`, `eastAsian`, `complexScript` |  |  | The languages the theme fonts are chosen for. |
| `fontCharsets` | object of integer |  |  | The character set a `.docx` gave each font, by font name, kept and written back. |

`Document.settings.watermark` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  | required |  |
| `fontFamily` | string |  | required |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `diagonal` | boolean |  | required |  |
| `semitransparent` | boolean |  | required |  |

`Document.settings.math` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `brkBin` | one of `before`, `after`, `repeat` |  | required |  |
| `brkBinSub` | one of `minusMinus`, `minusPlus`, `plusMinus` |  | required |  |
| `wrapIndent` | number | points | required |  |
| `wrapRight` | boolean |  | required |  |

`Document.settings.themeFontLanguages` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `latin` | string |  |  |  |
| `eastAsian` | string |  |  |  |
| `complexScript` | string |  |  |  |

`Document.settings.fontCharsets` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | integer |  | required | The character set. |

`Document.sources[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `tag` | string |  | `""` |  |
| `kind` | string |  | `""` |  |
| `author` | string |  | `""` |  |
| `title` | string |  | `""` |  |
| `year` | string |  | `""` |  |
| `publisher` | string |  | `""` |  |
| `city` | string |  | `""` |  |
| `journal` | string |  | `""` |  |
| `volume` | string |  | `""` |  |
| `pages` | string |  | `""` |  |
| `url` | string |  | `""` |  |

`Document.styleDefaults` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `defaultMarks` | [`CharProps`](#charprops) |  | required |  |
| `defaultParagraph` | [`ParaProps`](#paraprops) |  | required |  |

`Document.styles` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | object: `order`, `style` |  | required |  |

`Document.styles.*` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `order` | number |  | required | Its place among the styles. |
| `style` | [`StyleValue`](#stylevalue) |  | required |  |

### `Block`

tool id `` + `id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `id` | string |  | optional, read-only |
| `kind` | enum | one of `paragraph`, `table` |  |
| `paragraph` | json | members `props`, `mark`, `section` | optional, A paragraph's properties, its paragraph mark and the section it ends; its text is `text`. |
| `table` | ref | `Table` | optional, owns |
| `text` | text | rich text (marks below) |  |
| `wrap` | json | array of [`Wrapper`](#wrapper) | optional, read-only, The content controls and custom XML elements around the block, outermost first. |

`Block.paragraph` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `props` | [`ParaProps`](#paraprops) |  |  |  |
| `mark` | [`CharProps`](#charprops) |  |  | The paragraph mark's run properties. |
| `section` | [`SectionProps`](#sectionprops) |  |  | The section the paragraph ends. |

`Block.text` marks:

| Mark | Grows | Value | Unit |
| --- | --- | --- | --- |
| `baseline` | after | number | fraction |
| `bold` | after | boolean |  |
| `boldComplexScript` | after | boolean |  |
| `border` | after | [`Border`](#border) |  |
| `caps` | after | one of `none`, `small`, `all` |  |
| `capsKept` | after | [`CapsKept`](#capskept) |  |
| `color` | after | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |
| `colorKept` | after | [`ColorKept`](#colorkept) |  |
| `complexScript` | after | boolean |  |
| `control` | none | [`ControlMarks`](#controlmarks) |  |
| `deletedBy` | none | [`ObjectRef`](#objectref) |  |
| `eastAsianLayout` | after | [`EastAsianLayout`](#eastasianlayout) |  |
| `emboss` | after | boolean |  |
| `engrave` | after | boolean |  |
| `extra` | after | object |  |
| `fitText` | after | [`FitText`](#fittext) |  |
| `fontFamily` | after | string |  |
| `fontFamilyComplexScript` | after | string |  |
| `fontFamilyEastAsian` | after | string |  |
| `fontHint` | after | one of `eastAsian`, `complexScript`, `default` |  |
| `fontSize` | after | number | points |
| `fontSizeComplexScript` | after | number | points |
| `formatChange` | none | [`CharChange`](#charchange) |  |
| `hidden` | after | boolean |  |
| `highlight` | after | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |
| `highlightKept` | after | `"none"` |  |
| `hollow` | after | boolean |  |
| `insertedBy` | none | [`ObjectRef`](#objectref) |  |
| `italic` | after | boolean |  |
| `italicComplexScript` | after | boolean |  |
| `kerningFrom` | after | number | points |
| `language` | after | string |  |
| `languageComplexScript` | after | string |  |
| `languageEastAsian` | after | string |  |
| `link` | none | [`office.Hyperlink`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officehyperlink) |  |
| `object` | none | string |  |
| `position` | after | number | points |
| `proofing` | after | boolean |  |
| `rightToLeft` | after | boolean |  |
| `scale` | after | number | fraction |
| `sdt` | none | array of [`Wrapper`](#wrapper) |  |
| `shading` | after | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |
| `shadingKept` | after | [`ColorKept`](#colorkept) |  |
| `shadow` | after | boolean |  |
| `spacing` | after | number | points |
| `strikethrough` | after | one of `none`, `single`, `double` |  |
| `strikethroughKept` | after | [`StrikeKept`](#strikekept) |  |
| `style` | after | string |  |
| `textEffects` | after | string |  |
| `themeFont` | after | one of `major`, `minor` |  |
| `themeFontComplexScript` | after | one of `major`, `minor` |  |
| `themeFontEastAsian` | after | one of `major`, `minor` |  |
| `underline` | after | one of `none`, `single`, `words`, `double`, `thick`, `dotted`, `dottedThick`, `dashed`, `dashedThick`, `longDashed`, `longDashedThick`, `dotDash` and 6 more |  |
| `underlineColor` | after | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |

### `Cell`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `blocks` | list | `Block` |  |
| `props` | json | [`CellProps`](#cellprops) | optional |

### `Chart`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `parts` | map | entries are the members of [`office.Chart`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officechart) | The chart, one entry per member of the shared chart. |

### `Column`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `width` | number |  |  |

### `Comment`

tool id `comment:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `author` | string |  |  |
| `body` | text | plain text |  |
| `created` | string |  | optional |
| `id` | string |  | optional, read-only |
| `initials` | string |  | optional |
| `mentions` | json | array of [`Mention`](#mention) | optional, The people its text mentions, in order: `@` and the name at `start` (UTF-16 units of `body`), `length` units long. |
| `name` | string |  | optional |
| `props` | json | members `date`, `paragraphId`, `durableId`, `resolved`, `thread`, `replyTo`, `anchor`, `anchorProps` and 2 more | optional, What the `.docx` kept of the comment beside the shared comment members. |
| `suggest` | json | [`Suggestion`](#suggestion) | optional, What the first comment of a thread suggests the thread's anchored text become. |

`Comment.props` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `date` | string |  |  | A `.docx`'s own spelling of the time in its local time, written back, where the file gave a UTC time (`created`) beside it. |
| `paragraphId` | string |  |  | The comment's paragraph id in the file. |
| `durableId` | string |  |  | The comment's durable id in the file. |
| `resolved` | `true` |  |  | A reply marked done. |
| `thread` | string |  |  | The `CommentThread` it was written in. |
| `replyTo` | string |  |  | The `Comment` it replies to, for a reply to a reply. |
| `anchor` | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor) |  |  | A reply's own range, when it has one. |
| `anchorProps` | [`AnchorProps`](#anchorprops) |  |  | What the `.docx` keeps of a reply's own range. |
| `blocks` | array of [`BlockValue`](#blockvalue) |  |  | The comment's formatted text, when its plain text does not say it all. |
| `inPeople` | `true` |  |  | Its author is among the document's people (`people.xml`) as a person without an account; a save lists the author when the file does not yet. |

### `CommentThread`

tool id `thread:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `anchor` | json | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor) |  |
| `comments` | list | `Comment` |  |
| `id` | string |  | optional, read-only |
| `props` | json | [`AnchorProps`](#anchorprops) | optional, What the `.docx` keeps of the range beside the shared anchor. |
| `resolved` | boolean |  | optional |

### `Inline`

tool id `` + `uid`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `chart` | ref | `Chart` | optional, owns |
| `connection` | json | [`Connection`](#connection) | optional |
| `effects` | json | [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects) | optional |
| `fill` | json | [`office.Fill`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officefill) | optional, A shape's, text box's or ink drawing's fill. |
| `frame` | json | members `width`, `height`, `rotation`, `flipH`, `flipV`, `float` | optional, A shape's, text box's, ink drawing's, chart's or diagram's frame: its size and turn, and where it sits. |
| `geometry` | json | [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry) | optional, A shape's, text box's or ink drawing's outline. |
| `ink` | json | array of [`office.InkStroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeinkstroke) | optional, An ink drawing's strokes, in the frame's points. |
| `story` | json | [`ObjectRef`](#objectref) | optional, A text box's text: the `Part` that holds it. |
| `stroke` | json | [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke) | optional, A shape's, text box's or ink drawing's outline pen. |
| `text` | json | [`office.TextBody`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officetextbody) | optional, A text box's frame: vertical alignment, insets, wrapping and autofit; its paragraphs are its story. |
| `uid` | string |  | optional, read-only, Its id, its tool id: `shape:<n>` for a drawing object or a picture, `equation:<n>` for an equation (`n` is the number a `.docx` keeps as `wp:docPr/@id`). |
| `value` | json | object tagged by `kind`: `image`, `graphic`, `group`, `field`, `fieldStart`, `fieldEnd`, `noteRef`, `bookmarkStart`, `bookmarkEnd`, `equation`, `opaque`, `shape` and 2 more | optional, The object, told apart by `kind`. A shape, a text box and an ink drawing hold only their kind (their frame is `frame`, each other member a field of its own: `geometry`, `fill`, `stroke`...); a chart or a diagram holds all but its frame (and a chart its stored chart, in its `Chart` object). |
| `vml` | json | [`KeptXml`](#keptxml) | optional, The VML a `.docx` gave beside the drawing. |
| `warp` | json | [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry) | optional, The preset a shape's text is warped by. |

`Inline.frame` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `height` | number | points | required |  |
| `rotation` | number | degrees |  | Clockwise, about the centre. |
| `flipH` | boolean |  |  | Mirrored left to right. |
| `flipV` | boolean |  |  | Mirrored top to bottom. |
| `float` | [`Float`](#float) |  | required |  |

`Inline.value` variants:

Told apart by `kind`:
- `image`: [`ImageObject`](#imageobject)
- `graphic`: `altText`: string (optional); `graphic`: [`Graphic`](#graphic)
- `group`: [`GroupObject`](#groupobject)
- `field`: [`FieldObject`](#fieldobject)
- `fieldStart`: `code`: string; `locked`: boolean (optional)
- `fieldEnd`: no further members
- `noteRef`: [`NoteRefObject`](#noterefobject)
- `bookmarkStart`: `name`: string
- `bookmarkEnd`: `name`: string
- `equation`: [`EquationObject`](#equationobject)
- `opaque`: [`OpaqueObject`](#opaqueobject)
- `shape`: no further members
- `textBox`: no further members
- `ink`: no further members

### `Media`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `asset` | string |  | optional |
| `key` | string |  |  |
| `mime` | string |  | optional |

### `Part`

tool id `part:` + `id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `blocks` | list | `Block` |  |
| `id` | string |  | optional, read-only |
| `kind` | enum | one of `header`, `footer`, `footnote`, `endnote`, `textBox` |  |
| `props` | json | object | optional, Not written by this version of the kit; a value another version wrote is kept. |

### `Revision`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `props` | json | members `kind`, `author`, `created` | optional, A tracked change's author and date. |

`Revision.props` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `insert`, `delete`, `format` |  | required |  |
| `author` | string |  | required |  |
| `created` | string |  |  | When it was made, ISO 8601; left out when the file gave no time. |

### `Row`

tool id `` + `id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `cells` | list | `Cell` |  |
| `id` | string |  | optional, read-only |
| `props` | json | [`RowProps`](#rowprops) | optional |
| `wrap` | json | array of [`Wrapper`](#wrapper) | optional, read-only, The content controls and custom XML elements around the row, outermost first: a repeating section and its item. |

### `Table`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `columns` | list | `Column` |  |
| `props` | json | [`TableProps`](#tableprops) | optional |
| `rows` | list | `Row` |  |

## Definitions

The value shapes the schema defines once and names by `type` (KitModel M31):

### `AbstractList`

A list definition.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | [`ObjectRef`](#objectref) |  |  | Its id: in the first entry that holds it, its own object id. |
| `name` | string |  |  |  |
| `levels` | array of [`Level`](#level) |  | required |  |

### `AnchorProps`

A comment range's `.docx` details beside its anchor (`ids`, `range` and `quote`, KitModel M23).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `end` | integer |  |  | Characters into the last paragraph the anchor names, where a range across paragraphs ends. |
| `only` | one of `start`, `end` |  |  | A `.docx` range with only one end. |
| `ranks` | object: `start`, `end` |  |  | The order of the start and of the end among comment anchors at the same place. |
| `startMarks` | [`CharProps`](#charprops) |  |  | The run properties of the range's start in the `.docx`. |
| `endMarks` | [`CharProps`](#charprops) |  |  | The run properties of its end. |

`AnchorProps.ranks` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | integer |  | required | The start's place among them. |
| `end` | integer |  | required | The end's place among them. |

### `BlockValue`

A paragraph or a table, whole.

Value: object tagged by `kind`: `paragraph`, `table`.

Told apart by `kind`:

- `paragraph`: [`ParagraphValue`](#paragraphvalue)
- `table`: [`TableValue`](#tablevalue)

### `Border`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | one of `none`, `single`, `double`, `dotted`, `dashed`, `thick`, `triple`, `dotDash`, `wavy`, `wavyDouble`, `thinThick`, `thickThin` and 9 more |  | required | Two or three lines are named from the bottom or the right of an edge: of `thinThick` the thick line is the upper or left one. The lines of `thinThick`, `thickThin` and `thinThickThin` stand close together. The thin line of a `MediumGap` style is half as wide as the thick one, and that far from it; the lines of a `LargeGap` style are fine, the border's width apart. `emboss` is a raised edge, `engrave` a sunk one. |
| `width` | number | points | required | The line width. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | Left out: automatic. |
| `space` | number | points | required | The distance from the text. |
| `colorKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `color`. |

### `Borders`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `top` | [`Border`](#border) |  |  |  |
| `left` | [`Border`](#border) |  |  |  |
| `bottom` | [`Border`](#border) |  |  |  |
| `right` | [`Border`](#border) |  |  |  |
| `between` | [`Border`](#border) |  |  | Between paragraphs with the same borders, or between rows. |
| `insideV` | [`Border`](#border) |  |  | Between columns or cells. |

### `CapsKept`

The `.docx` capitals toggles where `caps` does not give them back (both set, which `caps` says as `all`, or one turned off); read only while `caps` is the word they were written beside.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `caps` | boolean |  |  | `w:caps`. |
| `smallCaps` | boolean |  |  | `w:smallCaps`. |

### `CellChange`

A tracked change of a cell's properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`CellProps`](#cellprops) |  | required | The properties before the change. |

### `CellProps`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | [`Width`](#width) |  |  | The preferred width: points, or a share of the table's `{share}`; left out, automatic. |
| `columnSpan` | integer |  | required | The grid columns it spans. |
| `vmerge` | one of `none`, `restart`, `continue` |  | required | Merged with the cells above and below. |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `borders` | [`Borders`](#borders) |  |  |  |
| `verticalAlign` | one of `top`, `center`, `bottom` |  | required |  |
| `verticalAlignSet` | `true` |  |  | The `.docx` set `verticalAlign` top explicitly, which overrides a table style. |
| `insets` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  |  | The cell's insets, its text's distance from its edges. |
| `textDirection` | one of `horizontal`, `down`, `up` |  | required |  |
| `wrap` | `false` |  |  | Its text does not wrap; left out, it wraps. |
| `shadingKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `shading`. |
| `formatChange` | [`CellChange`](#cellchange) |  |  |  |

### `CharChange`

A tracked change of run properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`CharProps`](#charprops) |  | required | The properties before the change. |

### `CharProps`

Run properties, each inherited when left out.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | string |  |  | The character style, by its style id. |
| `fontFamily` | string |  |  |  |
| `fontSize` | number | points |  |  |
| `bold` | boolean |  |  |  |
| `italic` | boolean |  |  |  |
| `underline` | one of `none`, `single`, `words`, `double`, `thick`, `dotted`, `dottedThick`, `dashed`, `dashedThick`, `longDashed`, `longDashedThick`, `dotDash` and 6 more |  |  |  |
| `underlineColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `strikethrough` | one of `none`, `single`, `double` |  |  |  |
| `strikethroughKept` | [`StrikeKept`](#strikekept) |  |  |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `highlight` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `highlightKept` | `"none"` |  |  | A highlight turned off (`"none"`), which `highlight` cannot say. |
| `shading` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | The shading behind the characters. |
| `border` | [`Border`](#border) |  |  | A border around the characters. |
| `baseline` | number | fraction |  |  |
| `caps` | one of `none`, `small`, `all` |  |  | Capitals: `all` capitals, `small` capitals, or `none` (as typed). |
| `capsKept` | [`CapsKept`](#capskept) |  |  |  |
| `hidden` | boolean |  |  | Hidden text. |
| `spacing` | number | points |  |  |
| `scale` | number | fraction |  | The characters' width, 1 for their own width. |
| `fitText` | [`FitText`](#fittext) |  |  |  |
| `eastAsianLayout` | [`EastAsianLayout`](#eastasianlayout) |  |  |  |
| `position` | number | points |  | Raised (positive) or lowered (negative) from the baseline, at the same size. |
| `kerningFrom` | number | points |  |  |
| `hollow` | boolean |  |  | Hollow letters, drawn as their outlines (`.docx` `w:outline`). |
| `shadow` | boolean |  |  | Drawn with a shadow. |
| `emboss` | boolean |  |  | Embossed. |
| `engrave` | boolean |  |  | Engraved. |
| `language` | string |  |  |  |
| `proofing` | boolean |  |  |  |
| `rightToLeft` | boolean |  |  | Right-to-left text. |
| `complexScript` | boolean |  |  | Complex-script text: the complex-script font, size, bold and italic apply. |
| `fontFamilyComplexScript` | string |  |  |  |
| `fontFamilyEastAsian` | string |  |  |  |
| `fontHint` | one of `eastAsian`, `complexScript`, `default` |  |  | Which script's font the characters several scripts share take. |
| `fontSizeComplexScript` | number | points |  | The complex-script size. |
| `boldComplexScript` | boolean |  |  | Complex-script bold. |
| `italicComplexScript` | boolean |  |  | Complex-script italic. |
| `languageComplexScript` | string |  |  | The language of right-to-left text, a language tag. |
| `languageEastAsian` | string |  |  | The language of East Asian text, a language tag. |
| `textEffects` | string |  |  | Text effects a `.docx` gave (`w14:` glow, reflection, ligatures, ...), kept as their XML and written back. |
| `colorKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `color`. |
| `shadingKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `shading`. |
| `themeFont` | one of `major`, `minor` |  |  | The theme's heading (`major`) or body (`minor`) font, for Latin text; `fontFamily` is the font it is. |
| `themeFontEastAsian` | one of `major`, `minor` |  |  | The theme font for East Asian text; `fontFamilyEastAsian` is the font it is. |
| `themeFontComplexScript` | one of `major`, `minor` |  |  | The theme font for complex script text; `fontFamilyComplexScript` is the font it is. |
| `link` | [`office.Hyperlink`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officehyperlink) |  |  |  |
| `insertedBy` | [`ObjectRef`](#objectref) |  |  | Inserted with tracked changes: the `Revision` that inserted the characters. |
| `deletedBy` | [`ObjectRef`](#objectref) |  |  | Deleted with tracked changes: the `Revision` that deleted them. |
| `formatChange` | [`CharChange`](#charchange) |  |  |  |
| `control` | [`ControlMarks`](#controlmarks) |  |  | The characters are inside a content control with these marks. |
| `sdt` | array of [`Wrapper`](#wrapper) |  |  | The content controls and custom XML elements around the characters, outermost first. |

### `CodeRun`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `len` | integer |  | required | Its length in bytes of the code's UTF-8. |
| `props` | [`CharProps`](#charprops) |  |  |  |

### `ColorKept`

What a `.docx` wrote for a theme colour that the colour does not give back, kept beside the colour and written back while the colour still resolves to `resolved`; an editor or an agent never reads it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `value` | string |  | required | The file's value: `RRGGBB` or `auto`. |
| `resolved` | `#RRGGBB` |  | required | The colour the theme colour resolved to when read. |

### `Columns`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `count` | integer |  | required |  |
| `space` | number | points | required | The space between columns. |
| `separator` | boolean |  | required | A line between columns. |
| `widths` | array of object: `width`, `spaceAfter` |  | required | Unequal columns, each its width and the space after it; empty for equal columns. |

`Columns.widths[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `spaceAfter` | number | points |  | The space after the column; left out: none. |

### `Connection`

The objects a connector's ends are glued to.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | object: `id`, `site` |  |  |  |
| `end` | object: `id`, `site` |  |  |  |

`Connection.start` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required | The object's id, `shape:<n>`. |
| `site` | integer |  | required | Its connection site. |

`Connection.end` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required | The object's id, `shape:<n>`. |
| `site` | integer |  | required | Its connection site. |

### `ContentControl`

A content control: the field it is. Its value is its content; a check box's state and a date control's date are stored here as the file has them.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  |  | The field's name (`w:tag`). |
| `label` | string |  |  | The name shown (`w:alias`). |
| `kind` | one of `text`, `richText`, `checkbox`, `comboBox`, `listBox`, `date`, `image`, `group`, `repeatingSection`, `other` |  | required | What the control is; `other` is a type the model does not hold, kept in `xml`, and not a field. |
| `locked` | boolean |  |  | The control cannot be deleted. |
| `readOnly` | boolean |  |  | Its content cannot be edited. |
| `placeholder` | string |  |  | The building block shown while it has no value, by its name. |
| `showingPlaceholder` | boolean |  |  | It shows its placeholder: its content is not a value. |
| `multiline` | boolean |  |  | A plain text control takes line breaks. |
| `options` | array of [`ControlOption`](#controloption) |  |  | A list control's items, in order. |
| `date` | string |  |  | A date control's date and time (ISO 8601), as the file gives it. |
| `dateFormat` | string |  |  | How a date control shows its date, a date picture such as `yyyy-MM-dd`. |
| `checked` | boolean |  |  | A check box is checked. |

### `ControlMarks`

The start and end marks of a content control, which take room on the line.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | number | points |  | The start mark's size; 0 the paragraph style's. |
| `end` | number | points |  | The end mark's size; 0 the paragraph style's. |

### `ControlOption`

One item of a list control.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `value` | string |  | required | The value it stands for. |
| `label` | string |  | required | The text it shows. |

### `DocumentGrid`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `default`, `lines`, `linesAndCharacters`, `snapToCharacters` |  |  | The grid type; left out: no grid. |
| `lineHeight` | number | points |  | The height of a grid line. |
| `characterSpacing` | number | points |  | The character pitch adjustment. |

### `EastAsianLayout`

East Asian typography of the characters.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  |  | Joins the runs laid out together. |
| `combine` | boolean |  |  | Two lines in one. |
| `combineBrackets` | one of `none`, `round`, `square`, `angle`, `curly` |  |  | The brackets around two lines in one. |
| `vertical` | boolean |  |  | Horizontal in vertical text. |
| `verticalCompress` | boolean |  |  | Compressed to the line height. |

### `EquationObject`

An equation.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `linear` | string |  | required | Its linear form. |
| `display` | boolean |  | `false` | A display equation, on a line of its own. |
| `math` | [`office.Math`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officemath) |  |  |  |
| `uid` | string |  |  | Its id, `equation:<n>`. |

### `FieldObject`

A field: its code and its last result.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `code` | string |  | required | The field code (`PAGE`, `REF intro \h`), a standard code kept as the format writes it. |
| `result` | string |  | `""` |  |
| `locked` | boolean |  | `false` |  |
| `codeRuns` | array of [`CodeRun`](#coderun) |  |  | The field code's run properties, when they differ. |
| `codeFields` | array of object: `start`, `len`, `code` |  |  | Fields nested in the code, by their byte range in it. |

`FieldObject.codeFields[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | integer |  | required |  |
| `len` | integer |  | required |  |
| `code` | string |  | required |  |

### `FitText`

The characters are fitted into a width.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required | The width the run is fitted into. |
| `id` | integer |  |  | Joins the runs fitted together. |

### `Float`

Where a drawing object sits: inline with the text or floating, and how text wraps around it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `wrap` | one of `inline`, `square`, `tight`, `through`, `topAndBottom`, `behindText`, `inFrontOfText` |  | required |  |
| `horizontalFrom` | one of `column`, `margin`, `page`, `paragraph`, `leftMargin`, `rightMargin`, `topMargin`, `bottomMargin`, `insideMargin`, `outsideMargin`, `character`, `line` |  | required | What `x` is measured from. |
| `verticalFrom` | one of `column`, `margin`, `page`, `paragraph`, `leftMargin`, `rightMargin`, `topMargin`, `bottomMargin`, `insideMargin`, `outsideMargin`, `character`, `line` |  | required | What `y` is measured from. |
| `x` | number | points | required |  |
| `y` | number | points | required |  |
| `horizontalAlign` | one of `start`, `center`, `end`, `inside`, `outside` |  |  | Aligned horizontally instead of `x`. |
| `verticalAlign` | one of `start`, `center`, `end`, `inside`, `outside` |  |  | Aligned vertically instead of `y`. |
| `wrapDistance` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  | required | The distance from the text around it. |
| `effectExtent` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  | required | Room for effects such as shadows. |
| `rotation` | number | degrees |  | Clockwise about its centre. |
| `flipH` | boolean |  |  | Mirrored left to right. |
| `flipV` | boolean |  |  | Mirrored top to bottom. |
| `zOrder` | integer |  |  | Its place among floating objects, higher on top. |
| `wrapPolygon` | array of [number, number] |  |  | The outline text wraps tightly around, `[x, y]` points as shares of the frame. |
| `keepApart` | boolean |  |  | It may not overlap other floating objects. |
| `relativeWidth` | object: `from`, `share` |  |  | Its width as a share of an area of the page. |

`Float.relativeWidth` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `from` | one of `column`, `margin`, `page`, `paragraph`, `leftMargin`, `rightMargin`, `topMargin`, `bottomMargin`, `insideMargin`, `outsideMargin`, `character`, `line` |  | required |  |
| `share` | number | fraction | required |  |

### `Graphic`

A chart or a diagram: its drawing, made from its source, and the source a `.docx` gave.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | one of `chart`, `diagram` |  | required |  |
| `items` | array of [`GraphicItem`](#graphicitem) |  |  | The drawing, in the frame's points; left out for a chart, which is drawn again from its stored chart. |
| `width` | number | points | `0` |  |
| `height` | number | points | `0` |  |
| `uid` | string |  |  | Its id, `shape:<n>`. |
| `chart` | [`office.Chart`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officechart) |  |  | A chart in a group: its stored chart (a chart on its own keeps it in its `Chart` object). |
| `source` | [`KeptXml`](#keptxml) |  |  | The parts a `.docx` gave, written back unchanged. |

### `GraphicItem`

One piece of a chart's or a diagram's drawing.

Value: object tagged by `kind`: `shape`, `path`, `text`, `image`.

Told apart by `kind`:

- `shape`: `frame`: object: `x`, `y`, `width`, `height`; `geometry`: [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry); `fill`: [`office.Fill`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officefill) (optional); `stroke`: [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke) (optional); `effects`: [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects) (optional)
- `path`: `segments`: array of [`PathSeg`](#pathseg); `fill`: [`office.Fill`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officefill) (optional); `stroke`: [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke) (optional); `effects`: [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects) (optional)
- `text`: `frame`: object: `x`, `y`, `width`, `height`; `text`: string; `fontSize`: number; `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `bold`: boolean (optional); `align`: one of `left`, `center`, `right` (optional); `fontFamily`: string (optional); `prompt`: boolean (optional); `runs`: array of [`office.Run`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officerun) (optional)
- `image`: `frame`: object: `x`, `y`, `width`, `height`; `media`: string

`GraphicItem.frame` members (variant `shape`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | points | required |  |
| `y` | number | points | required |  |
| `width` | number | points | required |  |
| `height` | number | points | required |  |

`GraphicItem.frame` members (variant `text`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | points | required |  |
| `y` | number | points | required |  |
| `width` | number | points | required |  |
| `height` | number | points | required |  |

`GraphicItem.frame` members (variant `image`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | points | required |  |
| `y` | number | points | required |  |
| `width` | number | points | required |  |
| `height` | number | points | required |  |

### `GraphicObject`

A chart or a diagram, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `height` | number | points | required |  |
| `altText` | string |  | `""` |  |
| `float` | [`Float`](#float) |  | required |  |
| `graphic` | [`Graphic`](#graphic) |  | required |  |

### `GroupObject`

A group of drawing objects.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `height` | number | points | required |  |
| `float` | [`Float`](#float) |  | required |  |
| `childWidth` | number | points | required | The width of the children's space. |
| `childHeight` | number | points | required | The height of the children's space. |
| `children` | array of object: `x`, `y`, `object` |  | required |  |
| `uid` | string |  |  | Its id, `shape:<n>`; left out until it has one. |

`GroupObject.children[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | points | required | In the children's space. |
| `y` | number | points | required | In the children's space. |
| `object` | [`InlineObject`](#inlineobject) |  | required |  |

### `HeaderSet`

A section's headers or footers, each the `Part` that holds it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `default` | [`ObjectRef`](#objectref) |  |  |  |
| `first` | [`ObjectRef`](#objectref) |  |  | The first page's. |
| `even` | [`ObjectRef`](#objectref) |  |  | Even pages'. |

### `ImageObject`

A picture.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `media` | string |  |  | The `Media` object that holds its bytes, by its object id. |
| `missingKey` | string |  |  | For a picture whose bytes were missing (no `media`): the key it had. |
| `width` | number | points | required |  |
| `height` | number | points | required |  |
| `altText` | string |  | `""` | Its alternative text. |
| `float` | [`Float`](#float) |  | required |  |
| `crop` | [`office.Crop`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officecrop) |  |  |  |
| `adjust` | [`office.Picture.Adjust`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officepictureadjust) |  |  |  |
| `geometry` | [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry) |  |  | Left out: a rectangle. |
| `stroke` | [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke) |  |  | Its outline. |
| `effects` | [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects) |  |  |  |
| `ole` | [`KeptXml`](#keptxml) |  |  | The embedded object the picture shows, kept from a `.docx`. |
| `uid` | string |  |  | Its id, `shape:<n>`. |

### `InlineObject`

An object in a paragraph's text, whole, told apart by `kind`.

Value: object tagged by `kind`: `image`, `graphic`, `group`, `field`, `fieldStart`, `fieldEnd`, `noteRef`, `bookmarkStart`, `bookmarkEnd`, `equation`, `opaque`, `shape` and 2 more.

Told apart by `kind`:

- `image`: [`ImageObject`](#imageobject)
- `graphic`: [`GraphicObject`](#graphicobject)
- `group`: [`GroupObject`](#groupobject)
- `field`: [`FieldObject`](#fieldobject)
- `fieldStart`: `code`: string; `locked`: boolean (optional)
- `fieldEnd`: no further members
- `noteRef`: [`NoteRefObject`](#noterefobject)
- `bookmarkStart`: `name`: string
- `bookmarkEnd`: `name`: string
- `equation`: [`EquationObject`](#equationobject)
- `opaque`: [`OpaqueObject`](#opaqueobject)
- `shape`: [`ShapeObject`](#shapeobject)
- `textBox`: [`ShapeObject`](#shapeobject)
- `ink`: [`ShapeObject`](#shapeobject)

### `KeptPart`

A package part kept as it was read: its asset reference, its content type as `mime`, and the relationships it has.

Also has every member of [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `rels` | array of [`KeptRel`](#keptrel) |  |  |  |

### `KeptRel`

A package relationship that kept XML names.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required | The relationship id (`rId3`). |
| `relationshipType` | string |  | required | Its type, the last part of the type's URI (`oleObject`, `image`). |
| `target` | string |  | required | The part it names, or an address outside the package. |
| `external` | `true` |  |  | The target is outside the package. |

### `KeptXml`

Markup a `.docx` had that the kit does not edit (an embedded object, a VML shape, a diagram's parts), kept and written back.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `xml` | string |  | required |  |
| `refs` | array of [`KeptRel`](#keptrel) |  | required | The relationships it names. |

### `Level`

A list level.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | integer |  | required |  |
| `format` | one of `decimal`, `upperRoman`, `lowerRoman`, `upperLetter`, `lowerLetter`, `ordinal`, `cardinalText`, `ordinalText`, `decimalZero`, `bullet`, `none`, `chineseCounting` and 5 more |  | required |  |
| `text` | string |  | required | The number's text, `%1` for this level's number (`%1.`), or the bullet: the standard numbering template, kept as the format writes it. |
| `align` | one of `left`, `center`, `right`, `justify` |  | required |  |
| `indent` | number | points | required |  |
| `hanging` | number | points | required |  |
| `suffix` | one of `tab`, `space`, `nothing` |  | required | What follows the number. |
| `marks` | [`CharProps`](#charprops) |  | required | The number's run properties. |
| `restart` | boolean |  | required | Restarts after a higher level. |
| `restartAfter` | integer |  |  | Restarts only after this level. |
| `tab` | number | points |  | The tab after the number. |
| `legalNumbering` | boolean |  | required | Legal numbering: higher levels shown as numbers. |
| `style` | string |  |  | The paragraph style linked to the level. |

### `LineNumbering`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `countBy` | integer |  | required | Every n-th line is numbered. |
| `start` | integer |  | required |  |
| `distance` | number | points | required | From the text. |
| `restart` | one of `page`, `section`, `continuous` |  | required |  |

### `LineSpacing`

A multiple of the line, the number itself (1.15; 1 is single), exactly so many points `{points}`, or at least so many `{atLeast}`.

Value: number, or object that is one of `points`, `atLeast`.

### `ListValue`

A list: its definition and what it overrides.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  |  | Its number in the `.docx`, for a list that has no entry of its own in `lists`. |
| `definition` | [`ObjectRef`](#objectref) |  | required | Its definition. |
| `startOverrides` | array of object: `level`, `start` |  | required | Levels that start at another number. |
| `levelOverrides` | array of object: `level`, `definition` |  |  | Levels defined again. |

`ListValue.startOverrides[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `level` | integer |  | required |  |
| `start` | integer |  | required |  |

`ListValue.levelOverrides[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `level` | integer |  | required |  |
| `definition` | [`Level`](#level) |  | required |  |

### `Mention`

A person a comment's text mentions.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `person` | string |  | required | Who: a principal id. |
| `name` | string |  | required | The name the text shows after `@`. |
| `start` | integer |  | required | Where `@` is in the comment's `body`, in UTF-16 units. |
| `length` | integer |  | required | How long the mention is in the `body`, in UTF-16 units: `@` and the name. |

### `NoteNumbering`

Where the numbers of footnotes or endnotes start.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | integer |  |  | The first note's number, and the one each restart begins with; left out: 1. A section whose number is another than the section's before starts with it. |
| `restart` | one of `page`, `section`, `continuous` |  |  | Where the numbers start over; left out: nowhere. Endnotes do not start over on each page. |

### `NoteRefObject`

A footnote or endnote reference.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `note` | one of `footnote`, `endnote` |  | required |  |
| `id` | [`ObjectRef`](#objectref) |  | required | The `Part` that holds the note. |
| `custom` | string |  | `""` | A custom mark instead of the number. |

### `NumChange`

A tracked change of a paragraph's list numbering, kept for the `.docx`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made it. |
| `original` | string |  | required | The number as it was shown before the change. |

### `NumRef`

A paragraph's list and level.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `list` | [`ObjectRef`](#objectref) |  | required | The list, by the key of its `lists` entry; 0 for no list. |
| `level` | integer |  | required | The level, 0 to 8. |

### `ObjectRef`

An object's id; an id that named no object when it was written (a file's dangling reference) is kept as the number it was.

Value: string, or integer.

### `OpaqueObject`

Markup the kit keeps but does not edit, written back as it was.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `format` | string |  | required | The format it came from (`docx`). |
| `xml` | string |  | required |  |
| `text` | string |  | `""` | The text it shows. |

### `ParaChange`

A tracked change of paragraph properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`ParaProps`](#paraprops) |  | required | The properties before the change. |

### `ParaProps`

Paragraph properties, each inherited when left out.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | string |  |  | The paragraph style, by its style id. |
| `align` | one of `left`, `center`, `right`, `justify` |  |  | The alignment; `alignLast` and `justifyBy` go with it: a paragraph that sets `align` inherits neither of them. |
| `alignLast` | one of `left`, `center`, `right`, `justify` |  |  | A justified paragraph's last line, and a line before a break; left out: the start edge. |
| `justifyBy` | one of `space`, `character`, `kashida` |  |  | How a justified paragraph's lines are spread: between words (the default), between characters, or with kashida. |
| `indentLeft` | number | points |  |  |
| `indentRight` | number | points |  |  |
| `indentFirstLine` | number | points |  | The first line's indent; negative for a hanging indent. |
| `spaceBefore` | number | points |  |  |
| `spaceAfter` | number | points |  |  |
| `spaceBeforeLines` | number |  |  | Space before in lines; it takes the place of `spaceBefore`. |
| `spaceAfterLines` | number |  |  | Space after in lines; it takes the place of `spaceAfter`. |
| `spaceBeforeAuto` | boolean |  |  | Automatic space before. |
| `spaceAfterAuto` | boolean |  |  | Automatic space after. |
| `lineSpacing` | [`LineSpacing`](#linespacing) |  |  |  |
| `contextualSpacing` | boolean |  |  | No space between paragraphs of the same style. |
| `keepWithNext` | boolean |  |  |  |
| `keepLinesTogether` | boolean |  |  |  |
| `pageBreakBefore` | boolean |  |  |  |
| `widowControl` | boolean |  |  |  |
| `outlineLevel` | integer |  |  | The outline level, 1 to 9; 0 for body text (overriding a style's level). |
| `numbering` | [`NumRef`](#numref) |  |  |  |
| `tabs` | array of [`TabStop`](#tabstop) |  |  |  |
| `shading` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `borders` | [`Borders`](#borders) |  |  |  |
| `hyphenate` | boolean |  |  | `false`: the paragraph is not hyphenated. |
| `lineNumbers` | boolean |  |  | `false`: the paragraph is left out of line numbering. |
| `rightToLeft` | boolean |  |  | A right-to-left paragraph. |
| `dropCap` | integer |  |  | The lines a drop cap drops; 0 for none. |
| `dropCapSpace` | number | points |  | The drop cap's distance from the text beside it. |
| `dropCapHeight` | number | points |  | The exact height of the drop cap's line: the text whose lines start above its bottom stands beside the letter. Left out, it is as high as its lines. |
| `dropCapSpaceBefore` | number | points |  | The space above the line of a drop cap with a height of its own. |
| `dropCapIndent` | number | points |  | How far from the text's edge a drop cap stands, or one in the margin that has no room there from the paper's edge. Left out, it stands where its paragraph's first line starts, or at the paper's edge. |
| `dropCapInMargin` | boolean |  |  | The drop cap stands in the margin, and the text beside it keeps its own edge. |
| `eastAsianLineBreak` | boolean |  |  | East Asian line breaking rules. |
| `latinLineBreak` | boolean |  |  | Latin words may break at any character. |
| `hangingPunctuation` | boolean |  |  | Punctuation may hang past the line end. |
| `compressLineStartPunctuation` | boolean |  |  | Compressed punctuation at the line start. |
| `spaceEastAsianLatin` | boolean |  |  | Space between East Asian and Latin text. |
| `spaceEastAsianDigits` | boolean |  |  | Space between East Asian text and numbers. |
| `rightIndentToGrid` | boolean |  |  | The right indent follows the document grid. |
| `snapToGrid` | boolean |  |  | Lines follow the document grid. |
| `textAlignment` | string |  |  | How characters of different heights line up on a line (`top`, `center`, `baseline`, `bottom`, `auto`), kept for the `.docx`. |
| `shadingKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `shading`. |
| `paragraphId` | integer |  |  | The paragraph's id in the `.docx` (`w14:paraId`). |
| `numberingChange` | [`NumChange`](#numchange) |  |  |  |
| `formatChange` | [`ParaChange`](#parachange) |  |  |  |
| `control` | [`ControlMarks`](#controlmarks) |  |  | The paragraph opens or closes a content control with these marks. |

### `ParagraphValue`

A paragraph, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  | required | Its text; U+FFFC for each object. |
| `runs` | array of object: `len`, `props` |  | required |  |
| `props` | [`ParaProps`](#paraprops) |  |  |  |
| `mark` | [`CharProps`](#charprops) |  |  | The paragraph mark's run properties. |
| `objects` | array of [`InlineObject`](#inlineobject) |  |  | Its objects, in the order of their U+FFFC. |
| `section` | [`SectionProps`](#sectionprops) |  |  | The section the paragraph ends. |
| `wrap` | array of [`Wrapper`](#wrapper) |  |  |  |

`ParagraphValue.runs[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `len` | integer |  | required | Its length in bytes of the text's UTF-8. |
| `props` | [`CharProps`](#charprops) |  |  |  |

### `PathSeg`

Value: object tagged by `kind`: `move`, `line`, `cubic`, `close`.

Told apart by `kind`:

- `move`: `x`: number; `y`: number
- `line`: `x`: number; `y`: number
- `cubic`: `x1`: number; `y1`: number; `x2`: number; `y2`: number; `x`: number; `y`: number
- `close`: no further members

### `RowChange`

A tracked change of a row's properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`RowProps`](#rowprops) |  | required | The properties before the change. |

### `RowHeight`

A row's height: exactly so many points `{points}`, or at least so many `{atLeast}`.

Value: object that is one of `points`, `atLeast`.

Told apart by the one member it holds:

- `points`: `points`: number
- `atLeast`: `atLeast`: number

### `RowProps`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `height` | [`RowHeight`](#rowheight) |  |  | Left out: as tall as its contents. |
| `repeatHeader` | `true` |  |  | Repeated at the top of each page. |
| `allowSplit` | `false` |  |  | Kept on one page; left out, it may break across pages. |
| `columnsBefore` | integer |  |  | The grid columns left empty before its first cell; left out, none. |
| `columnsAfter` | integer |  |  | The grid columns left empty after its last cell; left out, none. |
| `paragraphId` | integer |  |  | The row's id in the `.docx` (`w14:paraId`). |
| `exceptions` | string |  |  | Table properties that differ for this row (`w:tblPrEx`), kept as their XML for the `.docx`. |
| `formatChange` | [`RowChange`](#rowchange) |  |  |  |

### `SectionChange`

A tracked change of a section's properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`SectionProps`](#sectionprops) |  | required | The properties before the change. |

### `SectionProps`

A section's page setup.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | one of `nextPage`, `continuous`, `evenPage`, `oddPage`, `nextColumn` |  | required | Where the section starts. |
| `pageSize` | object: `width`, `height` |  | required | The page's size as it lies (wider than tall in landscape). |
| `orientation` | one of `portrait`, `landscape` |  | required |  |
| `margins` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  | required | The page's margins. |
| `headerDistance` | number | points | required | The header's distance from the page's top. |
| `footerDistance` | number | points | required | The footer's distance from the page's bottom. |
| `gutter` | number | points | required |  |
| `columns` | [`Columns`](#columns) |  | required |  |
| `headers` | [`HeaderSet`](#headerset) |  | required |  |
| `footers` | [`HeaderSet`](#headerset) |  | required |  |
| `differentFirstPage` | `true` |  |  | The first page has its own header and footer. |
| `pageNumberStart` | integer |  |  | The first page's number. |
| `pageNumberFormat` | one of `decimal`, `upperRoman`, `lowerRoman`, `upperLetter`, `lowerLetter`, `ordinal`, `cardinalText`, `ordinalText`, `decimalZero`, `bullet`, `none`, `chineseCounting` and 5 more |  | required |  |
| `lineNumbers` | [`LineNumbering`](#linenumbering) |  |  |  |
| `footnoteNumbering` | [`NoteNumbering`](#notenumbering) |  |  | Where the section's footnote numbers start; what it leaves out is as the document's settings say. |
| `endnoteNumbering` | [`NoteNumbering`](#notenumbering) |  |  | Where the section's endnote numbers start; what it leaves out is as the document's settings say. |
| `verticalAlign` | one of `top`, `center`, `bottom` |  | required | Where the text sits on the page, top to bottom. |
| `pageBorders` | [`Borders`](#borders) |  |  |  |
| `pageBordersRelativeTo` | one of `page`, `text` |  |  | What the page borders' spaces are measured from. Left out: the page's edges. |
| `rightToLeft` | `true` |  |  | Right-to-left: the columns run from the right. |
| `textDirection` | one of `horizontal`, `down`, `up` |  |  | Left out: horizontal. |
| `grid` | [`DocumentGrid`](#documentgrid) |  |  |  |
| `formatChange` | [`SectionChange`](#sectionchange) |  |  |  |

`SectionProps.pageSize` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `height` | number | points | required |  |

### `ShapeObject`

A shape, a text box or an ink drawing, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | points | required |  |
| `height` | number | points | required |  |
| `float` | [`Float`](#float) |  | required |  |
| `story` | [`ObjectRef`](#objectref) |  |  | A text box's text: the `Part` that holds it. |
| `geometry` | [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry) |  | required |  |
| `fill` | [`office.Fill`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officefill) |  | required |  |
| `stroke` | [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke) |  | required |  |
| `effects` | [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects) |  |  |  |
| `ink` | array of [`office.InkStroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeinkstroke) |  |  | An ink drawing's strokes, in the frame's points. |
| `uid` | string |  |  | Its id, `shape:<n>`. |
| `vml` | [`KeptXml`](#keptxml) |  |  | The VML a `.docx` gave beside the drawing. |
| `connection` | [`Connection`](#connection) |  |  |  |
| `warp` | [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry) |  |  | The preset its text is warped by. |
| `text` | [`office.TextBody`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officetextbody) |  |  | A text box's frame: anchor, insets, wrapping and autofit; its paragraphs are its story. |

### `StrikeKept`

The `.docx` strikethrough toggles where `strikethrough` does not give them back (both set, or one turned off); read only while `strikethrough` is the word they were written beside.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `single` | boolean |  |  | `w:strike`. |
| `double` | boolean |  |  | `w:dstrike`. |

### `StyleValue`

A style.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | string |  | required |  |
| `name` | string |  | required |  |
| `kind` | one of `paragraph`, `character`, `table`, `numbering` |  | required |  |
| `basedOn` | string |  |  | The style it inherits from, by its style id. |
| `next` | string |  |  | The style of the paragraph after one in this style. |
| `linked` | string |  |  | The paragraph or character style linked to it. |
| `paragraph` | [`ParaProps`](#paraprops) |  | required |  |
| `marks` | [`CharProps`](#charprops) |  | required |  |
| `priority` | integer |  |  | Where it sorts in the styles list. |
| `gallery` | boolean |  | required | Shown in the style gallery. |
| `hidden` | boolean |  | required |  |
| `builtIn` | boolean |  | required | A built-in style. |
| `table` | [`TableStyleParts`](#tablestyleparts) |  |  |  |

### `Suggestion`

A suggested change of a comment thread's anchored text.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `text` | string |  | required | What the anchored text becomes. |
| `quote` | string |  | required | The anchored text when the suggestion was made. |
| `outcome` | one of `accepted`, `rejected` |  |  | Whether it was accepted or rejected; left out while it is open. |

### `TabStop`

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number | points | required | From the paragraph's indent. |
| `align` | one of `left`, `center`, `right`, `decimal`, `bar`, `clear` |  | required |  |
| `leader` | one of `none`, `dot`, `hyphen`, `underscore`, `middleDot` |  | required |  |

### `TableChange`

A tracked change of a table's properties: the properties before it and the revision that made it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `revision` | [`ObjectRef`](#objectref) |  | required | The `Revision` that made the change. |
| `before` | [`TableProps`](#tableprops) |  | required | The properties before the change. |

### `TableFloat`

A floating table's place.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `horizontalFrom` | one of `column`, `margin`, `page`, `paragraph`, `leftMargin`, `rightMargin`, `topMargin`, `bottomMargin`, `insideMargin`, `outsideMargin`, `character`, `line` |  | required | What `x` is measured from. |
| `verticalFrom` | one of `column`, `margin`, `page`, `paragraph`, `leftMargin`, `rightMargin`, `topMargin`, `bottomMargin`, `insideMargin`, `outsideMargin`, `character`, `line` |  | required | What `y` is measured from. |
| `x` | number | points | required |  |
| `y` | number | points | required |  |
| `horizontalAlign` | one of `start`, `center`, `end`, `inside`, `outside` |  |  | Aligned horizontally instead of `x`. |
| `verticalAlign` | one of `start`, `center`, `end`, `inside`, `outside` |  |  | Aligned vertically instead of `y`. |
| `wrapDistance` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  | required | The distance from the text around it. |
| `overlap` | boolean |  | required | It may overlap other floating tables. |

### `TableProps`

A table's properties.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | string |  |  | The table style, by its style id. |
| `width` | [`Width`](#width) |  |  | The preferred width: points, or a share of the text area's `{share}`; left out, automatic. |
| `align` | one of `left`, `center`, `right`, `justify` |  |  |  |
| `indent` | number | points |  |  |
| `borders` | [`Borders`](#borders) |  |  |  |
| `cellInsets` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  |  | The cells' insets, their text's distance from their edges. |
| `cellSpacing` | number | points |  | Half the gap between cells, each with all of its borders: at 0 they touch. Left out, they share their borders. |
| `fixed` | boolean |  | required | Fixed column widths. |
| `headerRow` | boolean |  | required | The table style's header row applies. |
| `totalRow` | boolean |  | required | The table style's total row applies. |
| `bandedRows` | boolean |  | required | The table style's banded rows apply. |
| `firstColumn` | boolean |  | required | The table style's first column applies. |
| `lastColumn` | boolean |  | required | The table style's last column applies. |
| `bandedColumns` | boolean |  | required | The table style's banded columns apply. |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `caption` | string |  |  | The alternative text's title. |
| `shadingKept` | [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of `shading`. |
| `float` | [`TableFloat`](#tablefloat) |  |  |  |
| `formatChange` | [`TableChange`](#tablechange) |  |  |  |

### `TableStyleParts`

A table style's look of the table and of its header, banded, first and last column and total parts.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `borders` | [`Borders`](#borders) |  |  |  |
| `fill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `cellInsets` | [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides) |  |  |  |
| `headerFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `headerMarks` | [`CharProps`](#charprops) |  | required |  |
| `headerBorders` | [`Borders`](#borders) |  |  |  |
| `bandFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `bandMarks` | [`CharProps`](#charprops) |  | required |  |
| `bandBorders` | [`Borders`](#borders) |  |  |  |
| `bandSize` | integer |  |  | The rows or columns in a band. |
| `firstColumnMarks` | [`CharProps`](#charprops) |  | required |  |
| `totalMarks` | [`CharProps`](#charprops) |  | required |  |
| `totalBorderTop` | [`Border`](#border) |  |  |  |
| `firstColumnFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `firstColumnBorders` | [`Borders`](#borders) |  |  |  |
| `lastColumnFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `lastColumnMarks` | [`CharProps`](#charprops) |  | required |  |
| `lastColumnBorders` | [`Borders`](#borders) |  |  |  |
| `totalFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `totalBorders` | [`Borders`](#borders) |  |  |  |
| `columnBandFill` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `columnBandMarks` | [`CharProps`](#charprops) |  | required |  |
| `columnBandBorders` | [`Borders`](#borders) |  |  |  |
| `fillsKept` | object of [`ColorKept`](#colorkept) |  |  | The `.docx` spelling of the fills, by member name. |

`TableStyleParts.fillsKept` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`ColorKept`](#colorkept) |  | required |  |

### `TableValue`

A table, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `props` | [`TableProps`](#tableprops) |  | required |  |
| `grid` | array of number |  | required | The grid columns' widths. |
| `rows` | array of object: `props`, `cells`, `wrap` |  | required |  |
| `wrap` | array of [`Wrapper`](#wrapper) |  |  |  |

`TableValue.rows[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `props` | [`RowProps`](#rowprops) |  | required |  |
| `cells` | array of object: `props`, `blocks` |  | required |  |
| `wrap` | array of [`Wrapper`](#wrapper) |  |  |  |

### `Width`

A preferred width: a number of points, or a share of what it is a share of `{share}` (1 is all of it).

Value: number, or object that is one of `share`.

### `Wrapper`

A content control (`w:sdt`) or custom XML element a `.docx` had around the content, written back around the same content.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  | required | Tells one wrapper from the next. |
| `xml` | string |  | required | The element with the properties `contentControl` does not hold, without its content; an element whose value `contentControl` holds stays, empty, in its place. |
| `contentControl` | [`ContentControl`](#contentcontrol) |  |  | A content control's properties. |

## Shared types

The shared types this format stores, defined in kition-base:

- [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor)
- [`office.Chart`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officechart)
- [`office.ColorMap`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officecolormap)
- [`office.Crop`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officecrop)
- [`office.DocProps`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officedocprops)
- [`office.Effects`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeeffects)
- [`office.Fill`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officefill)
- [`office.Geometry`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officegeometry)
- [`office.Hyperlink`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officehyperlink)
- [`office.InkStroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officeinkstroke)
- [`office.Math`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officemath)
- [`office.Picture.Adjust`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officepictureadjust)
- [`office.Run`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officerun)
- [`office.Sides`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officesides)
- [`office.Stroke`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officestroke)
- [`office.TextBody`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officetextbody)
- [`office.Theme`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#officetheme)

## Not yet described

The schema describes every value.

<!-- kition-format:end -->

## A minimal file

A `content.json` with one heading and one paragraph, trimmed: a real file's document also holds its
settings, its theme, its styles and the document defaults.

```json
{
  "kdm": 1,
  "kit": "kit.doc",
  "docId": "01a24abd-2fcc-715f-936f-f638ec31d595",
  "schemaVersion": 1,
  "objects": {
    "document": {
      "$type": "Document",
      "lastSection": {
        "pageSize": { "width": 612, "height": 792 }, "orientation": "portrait",
        "margins": { "left": 72, "top": 72, "right": 72, "bottom": 72 },
        "headerDistance": 36, "footerDistance": 36, "start": "nextPage", "gutter": 0,
        "columns": { "count": 1, "space": 36, "separator": false, "widths": [] },
        "headers": {}, "footers": {}, "pageNumberFormat": "decimal", "verticalAlign": "top"
      },
      "body": ["b1", "b2"]
    },
    "b1": {
      "$type": "Block", "kind": "para",
      "para": { "props": { "style": "Heading1" } },
      "text": "Quarterly report"
    },
    "b2": {
      "$type": "Block", "kind": "para",
      "text": [{ "insert": "Sales rose in " }, { "insert": "every", "attributes": { "bold": true } }, { "insert": " region." }]
    }
  }
}
```

- `kdm`, `kit`, `docId`, `schemaVersion`: the KDM version, the kit, the document's id (the one
  `meta.json` names) and its minimum schema version.
- `objects`: every object by its id; `document` is the root.
- The document's `lastSection`: the page size and margins in points, one column, no headers or
  footers; `body` lists its blocks in order.
- `b1`: a paragraph in the style `Heading1`, its text a string because no run carries a mark.
- `b2`: a paragraph without properties of its own, its text three runs, the middle one bold.
