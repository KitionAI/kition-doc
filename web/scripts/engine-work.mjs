// The editor's work on a document, for the list of what goes into which pack of the engine
// (engine-packs.json; kition-base tools/engine-packs.mjs record):
//
//   node ../kition-base/tools/engine-packs.mjs record --engine web/public/engine --module kition_doc_kit \
//     --list web/engine-packs.json --work web/scripts/engine-work.mjs <document>...
//
// `core` is what who only looks at a document does; `edit` what who writes in one does first: types, deletes,
// puts the caret somewhere, comments and saves (`early`). Everything else waits for the whole engine.
import { existsSync, readFileSync } from 'node:fs'

const resources = new URL('../public/', import.meta.url)
const samples = JSON.parse(readFileSync(new URL('engine-samples.json', import.meta.url)))
const lock = new Map(JSON.parse(readFileSync(new URL('resources.lock.json', resources))).files.map((file) => [file.path, file]))

/**
 * The modules that go into a pack whole: what reads a .docx or a page of the web, lays it out, draws it and
 * searches it, and the pictures in it, so a document with something no recorded one had does not wait for
 * another pack; and what writes one, types and comments, with what the compiler makes for each kind of value
 * (its copy, comparison, end, maps, sorting).
 */
export const whole = {
  core: ['kition_doc_docx::read::', 'kition_doc_docx::xml::', 'kition_doc_docx::marks::', 'kition_doc_docx::settings::', 'kition_doc_docx::theme_fonts::', 'kition_doc_docx::font_table::', 'kition_doc_docx::package::', 'kition_doc_docx::doc_field::', 'kition_doc_layout::', 'kition_doc_render::', 'kition_doc_fonts::', 'kition_doc_metafile::', 'kition_doc_formats::html::', 'kition_doc_formats::model::Builder', 'kition_doc_formats::import', 'kition_doc_formats::charset::', 'kition_doc_proof::', '<kition_doc_doc::Document>::', '<kition_doc_doc::para::Paragraph>::', 'kition_doc_doc::resolve::', 'kition_doc_doc::words::', 'kition_fontbook::', 'vello_cpu::', 'peniko::', 'kurbo::', 'harfrust::', 'read_fonts::ps::', 'unicode_bidi::', 'dec2flt', 'parse_exponent', 'kition_office_core::math::', 'kition_office_core::smartart::', 'zune_jpeg::', 'fdeflate::', 'png::', 'regex_automata::', 'regex_syntax::', 'aho_corasick::', 'memchr::'],
  edit: ['kition_doc_docx::', 'kition_doc_engine::cmd::cells', 'kition_doc_engine::cmd::format', 'kition_doc_engine::cmd::lists', 'kition_doc_engine::cmd::para', 'kition_doc_engine::cmd::review::', 'kition_doc_engine::cmd::text', 'kition_kdm::tx::', 'zip::', 'btree::map::entry', 'btree::map::IntoIter', 'hashbrown::map::HashMap', 'hashbrown::raw::RawTable', 'serde_json::value::ser', 'DocDocument>::make_header_footer', 'as core::clone::Clone>::clone', 'as core::cmp::PartialEq>::eq', 'core::ptr::drop_glue', 'btree::node', 'core::slice::sort::', '<str>::replace'],
}

/**
 * And everything the engine may come to by name when it opens a document, draws it, answers what the editor asks
 * of who looks, or follows others in it, so no document waits for another pack before it is seen: an encoding or
 * a cipher is asked for by what is in the file. The pictures' decoders are called through a table, so they are
 * among it once they ran (`kinds`). Writing a .docx is among it: what was stored beside a file is compared with it that
 * way (`made`). But not what the same functions call for work of another kind: drawing a PDF, the formats Doc does not
 * open by itself, taking in stored changes, and what no page is drawn with.
 */
const LOOKS = ['openWithPassword', 'openWithKdmState', 'createBlankDocument', 'addFonts', 'setFontFamilies', 'packageResources', 'packageResourcesToOpen', 'resourcesCame', 'interimText', 'commandFonts', 'render', 'renderArea', 'toolState', 'summary', 'headings', 'disabledCommands', 'invalidValues', 'agentInspect', 'editorState', 'restoreEditorState', 'pointerScopes', 'objectPlaces', 'reconcileComments', 'wantedAssets', 'lacking', 'addAsset', 'addBlobs', 'assetBytes', 'startLive', 'receiveLive', 'exportLive', 'exportLiveBatch']
export const all = {
  core: {
    from: new RegExp(`^(docdocument_)?(${LOOKS.join('|')})( |$)|ImageDecoder>::read_image`),
    but: /kition_doc_pdf::|::import_changes|kition_doc_docbin|latex|markdown|rtf::|odt::|serde_json::de::Deserializer|^krilla|varc|glyf::hint/,
  },
}

/**
 * And what those that ran may reach next, with all that brings, up to so many bytes: called by one of them
 * (a property no recorded document had is read, drawn or written by such a one), or handed to them (how one
 * more kind of value is copied or compared).
 */
export const near = { core: { called: 12000, handed: 1000 }, edit: { called: 20000, handed: 2000 } }

/** The members the editor calls, and the commands it queries, that only answer what there is: what comes after one does not wait for it, and it leaves the document saved. */
export const reads = [
  ...['agentCommandScopes', 'assetBytes', 'assets', 'bytesAs', 'commandScopes', 'flattened', 'headings', 'inputScopes', 'lacking', 'listChosenAgain', 'objectPlaces', 'pointerScopes', 'queries', 'tool', 'toolState', 'tools', 'unreadParts', 'wantedAssets'],
  ...['arrange.selectionPane', 'change.list', 'comment.anchor', 'comment.list', 'comment.locate', 'file.paragraph', 'file.selection', 'file.wordCount', 'font.list', 'format.state', 'theme.list'],
]

/**
 * What runs before the whole engine is there: writing, comments, saving, and what the editor asks meanwhile.
 * No more than that, for all of it can be tried on any document. What another command needs of the engine is
 * in what it is given (a table on a page of the web), in what is there already (merged cells) or in what was
 * done before (what an undo takes back), and no recorded document tells that of the next one.
 */
export const early = [
  ...['typeKeys', 'toolText', 'toolKey', 'toolPreedit', 'setPreedit', 'selectTool', 'pointer', 'text.newParagraph', 'text.lineBreak', 'text.tab', 'text.backTab', 'text.backspace', 'text.delete', 'text.deleteWordBack', 'text.deleteWordForward'],
  ...['comment.add', 'comment.reply', 'comment.edit', 'comment.resolve', 'comment.delete'],
  ...['save', 'saveDropped', 'markSaved', 'snapshot', 'blobs', 'blobsSince', 'exportChanges', 'acceptLive'],
  ...['agentCommandScopes', 'arrange.selectionPane', 'file.paragraph', 'font.list', 'listChosenAgain', 'spelling.suggestions'],
]

/** What each work must have done on some document, or the list would leave out a whole part of it unseen. */
export const must = {
  core: ['addAsset', 'agentInspect', 'assetBytes', 'caret.set', 'comment.goto', 'comment.list', 'comment.locate', 'commandScopes', 'edit.advancedFind', 'edit.copy', 'edit.find', 'exportLive', 'exportLiveBatch', 'file.properties', 'format.state', 'free', 'lacking', 'objectPlaces', 'pointerScopes', 'queries', 'receiveLive', 'reconcileComments', 'renderArea', 'restoreEditorState', 'startLive', 'table.selectCell', 'table.selectRow', 'table.selectTable', 'toolState', 'view.zoom'],
  edit: early,
}

/** The file of the kit's resources the engine asks for; empty where it is not there. */
function resource(path) {
  const file = lock.get(path)
  const at = file && new URL(`resources/${path.split('/')[0]}/${file.sha256}.${path.split('.').at(-1)}`, resources)
  return at && existsSync(at) ? new Uint8Array(readFileSync(at)) : new Uint8Array()
}

/** `document` as the list knows its work: a command by its id, any other member by its name, once it did what it was asked, or with why it did not. */
function told(document, ran) {
  return new Proxy(document, {
    get(target, key) {
      const member = Reflect.get(target, key, target)
      if (typeof member !== 'function') return member
      return (...args) => {
        const name = key === 'execute' ? args[0] : String(key)
        try {
          const answer = member.apply(target, args)
          ran(name)
          return answer
        } catch (error) {
          ran(name, error)
          throw error
        }
      }
    },
  })
}

/** Runs one thing the document may refuse; a trap is a fault and ends the recording. */
function may(work) {
  try {
    return work()
  } catch (error) {
    if (error instanceof WebAssembly.RuntimeError) throw error
    return null
  }
}

const VIEW = { zoom: 1.5, width: 1400, height: 900 }
const run = (doc, command, params = {}) => may(() => doc.execute(command, JSON.stringify(params)))
const pointer = (doc, action, x, y, clicks) => may(() => doc.pointer(JSON.stringify({ action, x, y, zoom: VIEW.zoom, pressure: 0.5, mods: { shift: false, alt: false, command: false, control: false, space: false }, ...(clicks ? { clicks } : {}) })))

/** Has the engine the fonts it asks for, as the editor gives them. */
function feed(Document, doc) {
  for (let round = 0; round < 4; round++) {
    const wanted = JSON.parse(doc.packageResources())
    if (!wanted.length) return
    for (const path of wanted) Document.addPackageResource(path, resource(path))
    doc.resourcesCame()
  }
}

/** Draws the page before its fonts came, with what the browser drew of them (here a box for every character). */
function meanwhile(Document, doc) {
  const wanted = JSON.parse(doc.packageResources())
  look(doc, 0)
  const drawn = JSON.parse(doc.interimText())
  for (const { path, weight, characters } of drawn) Document.addInterimGlyphs(path, weight, Int32Array.from([...characters].flatMap((character) => [character.codePointAt(0), 1100, 1, 4, 100, 0, 100, 1400, 1000, 1400, 1000, 0])))
  if (drawn.length) doc.resourcesCame()
  look(doc, 0)
  // One came, one cannot be read.
  for (const [index, path] of wanted.slice(0, 2).entries()) {
    Document.addPackageResource(path, index ? new Uint8Array() : resource(path))
    doc.resourcesCame()
    look(doc, 0)
  }
}

function look(doc, y, zoom = VIEW.zoom) {
  doc.render(0, y, zoom, VIEW.width, VIEW.height)
  for (const member of ['summary', 'editorState', 'disabledCommands', 'headings', 'tools', 'tool', 'undoStep', 'backgroundResources', 'interimText', 'fontFamilies']) if (typeof doc[member] === 'function') may(() => doc[member]())
  for (const member of TOLD) void doc[member]
}

/** What the editor reads of a document each time it tells the page of it. */
const TOLD = ['width', 'height', 'revision', 'dirty', 'encrypted', 'hasKdmState', 'docId', 'pinnedLeft', 'pinnedTop']

/** The documents opened, to let go of in the end, as the editor does when another takes their place. */
const opens = []

/** Opens a document as the editor does, for who may `edit` it, `comment` on it or only `view` it; `stored` is what was kept beside the file, which was `changed` since or not. */
function open(sdk, name, bytes, ran, role, stored, password) {
  const { DocDocument } = sdk
  may(() => DocDocument.contractVersion())
  for (const path of may(() => JSON.parse(DocDocument.packageResourcesToOpen(name, bytes))) ?? []) DocDocument.addPackageResource(path, resource(path))
  may(() => DocDocument.fileEncrypted(name, bytes))
  const doc = told(stored ? DocDocument.openWithKdmState(name, bytes, stored.snapshot, stored.blobs, !stored.changed) : DocDocument.openWithPassword(name, bytes, password), ran)
  if (stored) may(() => doc.reconcileComments(stored.comments))
  may(() => doc.setEditing(role === 'edit'))
  may(() => doc.setCommentIdentity('me', 'Me'))
  may(() => doc.setMac(false))
  may(() => doc.setBackdrop('#f6f5f4'))
  may(() => doc.setCommentRole(role))
  may(() => doc.setCommentName(''))
  if (role === 'comment') may(() => doc.setCommentOnly(true))
  if (role !== 'edit') may(() => doc.holdComments())
  for (const member of ['schemaVersion', 'authorSchemaVersion', 'editorState', 'invalidValues', 'canUndo', 'canRedo']) if (doc.hasKdmState || !/chema|invalid/.test(member)) if (typeof doc[member] === 'function') may(() => doc[member]())
  doc.commands()
  doc.inspect()
  for (const member of TOLD) void doc[member]
  if (role === 'view') may(() => meanwhile(DocDocument, doc))
  feed(DocDocument, doc)
  may(() => doc.version())
  for (const member of ['unreadParts', 'flattened', 'wantedAssets', 'assets']) if (typeof doc[member] === 'function') may(() => doc[member]())
  may(() => doc.commandFonts('comment.list', '{}'))
  run(doc, 'comment.list')
  run(doc, 'change.list')
  state(doc)
  opens.push(doc)
  return doc
}

/** Keeps the document's pictures in the host's store and gives the engine those it lacks, as the editor does when a document opens (assets.ts); `had` are the host's. */
function pictures(doc, had) {
  const wanted = may(() => JSON.parse(doc.wantedAssets())) ?? []
  // Those the host has not got either are said, to who only looks too.
  for (const of of [undefined, JSON.stringify(wanted)]) may(() => doc.lacking('[]', false, of))
  for (const ref of wanted) if (had.has(ref)) may(() => doc.addAsset(ref, had.get(ref)))
  if (wanted.length) look(doc, 0)
  for (const { ref } of may(() => JSON.parse(doc.assets())) ?? []) may(() => doc.assetBytes(ref))
}

/** Shows where the open comments are and goes to one, as the editor marks them and a click on one does; answers their ids. */
function comments(doc) {
  const threads = JSON.parse(run(doc, 'comment.list') ?? '[]')
  const open = threads.filter(({ resolved, anchor }) => !resolved && anchor)
  if (!open.length) return []
  run(doc, 'comment.locate', { anchors: open.map(({ anchor }) => anchor) })
  for (const { id } of open.slice(0, 2)) run(doc, 'comment.goto', { id })
  run(doc, 'comment.next')
  run(doc, 'comment.anchor')
  state(doc)
  look(doc, 0)
  return open.map(({ id }) => id)
}

/** What is stored beside the document's file. */
function beside(doc) {
  const answer = JSON.parse(doc.execute('comment.list', '{}'))
  const threads = Array.isArray(answer) ? answer : answer.threads
  return { snapshot: doc.snapshot(), blobs: doc.blobs(), comments: JSON.stringify({ format: 'kition-comments/1', role: 'mirror', file: { sha256: '0'.repeat(64) }, threads }) }
}

/** What is kept beside the document's file, the document in Kition's own format, which only names its pictures, and what another person then did, made by an engine that is not recorded. */
async function kept(another, name, bytes) {
  const { DocDocument } = await another()
  const doc = DocDocument.openWithPassword(name, bytes)
  doc.version()
  const stored = beside(doc)
  const named = may(() => doc.bytesAs('a.kdoc'))
  // The same with a comment in its text; a protected one takes none.
  const remarked = DocDocument.openWithPassword(name, bytes)
  remarked.version()
  may(() => remarked.setCommentIdentity('you', 'You'))
  run(remarked, 'select.word')
  const noted = run(remarked, 'comment.add', { body: 'note' }) && may(() => remarked.bytesAs(name))
  const had = new Map(JSON.parse(doc.assets()).map(({ ref }) => [ref, doc.assetBytes(ref)]).filter(([, bytes]) => bytes.length))
  doc.startLive(0n)
  let from = doc.version()
  run(doc, 'caret.docStart')
  // A protected document takes no typing: then there is only what is stored.
  may(() => doc.typeKeys('ab'))
  run(doc, 'text.newParagraph')
  // Where their caret stands, as the others are told of it.
  const [carets] = may(() => JSON.parse(doc.queries(JSON.stringify([['presence.caret', {}]])))) ?? []
  // What they typed, and what they did next, each sent on its own with the pictures in it.
  const typed = []
  for (const work of [() => undefined, everyday, contents]) {
    work(doc)
    const changes = doc.exportLive()
    // A protected document took none.
    if (!changes.length) continue
    typed.push({ changes, blobs: doc.blobsSince(from) })
    doc.acceptLive(BigInt(typed.length), changes)
    from = doc.version()
  }
  return { ...stored, named, noted, had, typed, carets }
}

/** Takes in what another person did, as the worker does, and shows where they are; the first is `number` one, and the next one's number is answered. */
function receive(doc, { typed, carets }, number) {
  for (const { changes, blobs } of typed) {
    may(() => doc.addBlobs(blobs))
    const state = may(() => doc.editorState())
    may(() => doc.receiveLive(number, changes))
    number += 1n
    if (state) may(() => doc.restoreEditorState(state))
    may(() => doc.version())
    doc.inspect()
    look(doc, 0)
  }
  const at = carets?.caret ?? carets
  if (at) may(() => doc.queries(JSON.stringify([['presence.locate', { places: [{ caret: at }, { caret: at, anchor: at }] }]])))
  may(() => doc.objectPlaces('[]'))
  return number
}

/** What the editor asks before a step while others edit the same document: which objects it would touch. */
function scopes(doc) {
  for (const [command, params] of [['caret.right', {}], ['edit.copy', {}], ['select.word', {}]]) may(() => doc.commandScopes(command, JSON.stringify(params)))
  for (const [name, args] of [['toolKey', ['ArrowRight', '{}']], ['toolKey', ['Escape', '{}']]]) may(() => doc.inputScopes(name, JSON.stringify(args)))
  for (const [x, y] of [[300, 200], [320, 400]]) may(() => doc.pointerScopes(x, y, 1))
}

/** What the ribbon and the panes ask after everything that changed. */
function state(doc) {
  may(() => doc.queries(JSON.stringify([['format.state', {}], ['view.state', {}], ['style.list', {}]])))
}

/** The groups of commands a reader moves, selects, finds and chooses a view with. */
const READING = ['caret', 'select', 'view']
/** What else a reader's menus and panes run. */
const READS = ['edit.goto', 'comment.next', 'comment.previous', 'change.next', 'change.previous', 'change.markup', 'change.showMarkup', 'footnote.next', 'footnote.show', 'headerFooter.next', 'headerFooter.previous', 'file.properties', 'file.selection', 'style.list', 'format.state', 'presence.caret', 'comment.anchor', 'theme.list']

/** Reads the document by hand: drags over text, moves with every key, looks at it in every view. */
function read(doc) {
  for (const [x, y, right, down] of [[306, 140, 20, 8], [306, 140, 120, 0], [120, 200, 300, 60], [200, 420, -60, -90], [260, 300, 200, 260]]) {
    run(doc, 'caret.set', { page: 0, x, y, extend: false })
    for (const part of [0.3, 1]) {
      run(doc, 'caret.set', { page: 0, x: x + right * part, y: y + down * part, extend: true })
      state(doc)
      look(doc, 0, 1)
    }
    run(doc, 'edit.copy')
  }
  const reading = JSON.parse(doc.commands()).filter(({ id, mutates }) => !mutates && READING.includes(id.split('.')[0])).map(({ id }) => id)
  run(doc, 'caret.set', { page: 0, x: 285, y: 325, extend: false })
  for (const id of [...reading.filter((id) => !id.startsWith('view.')), ...READS]) {
    run(doc, id)
    if (id.startsWith('caret.')) run(doc, id, { extend: true })
  }
  run(doc, 'select.text', { text: 'the' })
  run(doc, 'select.range', { anchor: { block: 0, off: 0 }, focus: { block: 1, off: 1 } })
  run(doc, 'select.addObject', { index: 1 })
  state(doc)
  look(doc, 0)
  for (const params of [{ text: 'the' }, { text: 'the', matchCase: true, wholeWord: true }, { text: '[a-c]+', regex: true }, { text: 'the', backward: true }, { text: '\u7684' }]) run(doc, 'edit.find', params)
  // How a word is looked for is in how long it is.
  for (let letters = 1; letters <= 24; letters++) for (const more of [{}, { matchCase: true }, { wholeWord: true }]) run(doc, 'edit.find', { regex: false, matchCase: false, wholeWord: false, ...more, text: 'eta nois rhcldupm fgywbvkx'.slice(0, letters) })
  for (const params of [{ text: 'the' }, { text: 'the', matchCase: true, wholeWord: true, highlight: true }]) run(doc, 'edit.advancedFind', params)
  look(doc, 0)
  // Select All takes the table the caret is in.
  for (const command of ['table.selectCell', 'table.selectRow', 'table.selectTable']) {
    inTable(doc)
    run(doc, command)
    state(doc)
    look(doc, 0)
    run(doc, 'edit.copy')
  }
  for (const id of reading.filter((id) => id.startsWith('view.'))) {
    run(doc, id)
    look(doc, 0, 1)
  }
}

/** Puts the caret in the first table. */
function inTable(doc) {
  run(doc, 'caret.docStart')
  for (let line = 0; line < 200; line++) {
    if (JSON.parse(run(doc, 'file.selection') ?? 'null')?.focus?.path?.length > 1) return
    run(doc, 'caret.down')
  }
}

/** A page of the web, which Doc shows and does not write again. */
const WEB = '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Page</title><style>p { color: red } .b { font-weight: bold }</style></head><body><h1>Title</h1><p class="b" style="text-align: center; font-size: 14pt; background: #ff0">Text <b>bold</b> <i>slanted</i> <u>under</u> <s>out</s> <sub>1</sub><sup>2</sup> <span style="color: rgb(1, 2, 3); font-family: Arial">span</span> <a href="https://example.com">link</a> &amp; &eacute; \u4e2d\u6587<br>line</p><ul><li>one<ul><li>two</li></ul></li></ul><ol start="3"><li>three</li></ol><blockquote>said</blockquote><pre><code>a  b</code></pre><hr><table border="1"><caption>c</caption><thead><tr><th colspan="2">a</th></tr></thead><tbody><tr><td rowspan="2">b</td><td>c</td></tr><tr><td>d</td></tr></tbody></table><img alt="dot" width="20" height="20" src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="></body></html>'

/** Opens what no other document tells of: pictures of every kind, text in a font the host lends, a password, and pages of the web in other encodings. */
async function kinds(sdk, ran, another) {
  const { DocDocument } = await another()
  const doc = DocDocument.create('a.docx', 0, 0)
  const lent = resource('fonts/cousine/Cousine-Regular.ttf')
  doc.execute('format.fontName', JSON.stringify({ fontFamily: 'Cousine' }))
  doc.typeKeys('lent ')
  for (const data of Object.values(samples.pictures)) {
    run(doc, 'image.insert', { data })
    run(doc, 'caret.docEnd')
  }
  const file = doc.save('a.docx')
  doc.execute('file.encrypt', JSON.stringify({ password: 'a' }))
  const locked = doc.save('a.docx')
  sdk.DocDocument.setFontFamilies(JSON.stringify([{ fontFamily: 'Cousine' }]))
  sdk.DocDocument.addFonts(lent, Uint32Array.of(lent.length), Int32Array.of(-1))
  const seen = (name, bytes, password) => {
    const shown = open(sdk, name, bytes, ran, 'view', undefined, password)
    for (let page = 0; page < 4; page++) look(shown, page * 1500)
  }
  seen('a.docx', file)
  seen('a.docx', locked, 'a')
  const page = Object.values(samples.pictures).map((data) => `<img alt="" src="data:image/*;base64,${data}">`)
  seen('a.html', new TextEncoder().encode(`<p>${page.join('</p><p>')}</p>`))
  for (const page of Object.values(samples.pages)) seen('a.html', new Uint8Array(Buffer.from(page, 'base64')))
}

/** A picture of one point. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

/** What the editor puts in that its file says otherwise than what is stored beside it, and every kind of object. */
const MADE = [['toc.insert'], ['caret.docEnd'], ['equation.insert', { latex: 'x^2' }], ['caret.docEnd'], ['image.insert', { data: PICTURE }], ['caret.docEnd'], ['table.insert', { rows: 2, columns: 2 }], ['change.track', { value: true }], ['table.insertRowBelow'], ['caret.docEnd'], ['chart.insert'], ['caret.docEnd'], ['shape.insert'], ['caret.docEnd'], ['textBox.insert'], ['caret.docEnd'], ['select.word'], ['comment.add', { body: 'note' }], ['caret.docEnd'], ['footnote.insert']]

/** A document made in Doc with all of that, as it was saved and as another program saved it later, each with what the first save stored beside it. */
async function made(another) {
  const { DocDocument } = await another()
  const doc = DocDocument.create('a.docx', 0, 0)
  doc.typeKeys('one two ')
  for (const [command, params = {}] of MADE) doc.execute(command, JSON.stringify(params))
  const file = doc.save('a.docx')
  const stored = beside(doc)
  const later = DocDocument.openWithPassword('a.docx', file)
  later.typeKeys('three ')
  return [[file, stored], [later.save('a.docx'), { ...stored, changed: true }]]
}

export async function core(sdk, name, bytes, ran, another) {
  const doc = open(sdk, name, bytes, ran, 'view')
  for (let page = 0; page < 40; page++) look(doc, page * 700)
  look(doc, 0, 1)
  look(doc, 0, 2.5)
  read(open(sdk, name, bytes, ran, 'view'))
  may(() => doc.renderArea(0, 0, 600, 800, 150, 200))
  may(() => doc.toolState(300, 200, '{}', 1))
  run(doc, 'caret.set', { page: 0, x: 285, y: 325, extend: false })
  state(doc)
  run(doc, 'caret.set', { page: 0, x: 420, y: 380, extend: true })
  run(doc, 'caret.left', { extend: true })
  look(doc, 0)
  run(doc, 'edit.copy')
  run(doc, 'edit.selectAll')
  state(doc)
  look(doc, 0)
  may(() => doc.contextMenu(305, 345, 1))
  for (const command of ['select.word', 'select.paragraph', 'caret.docEnd', 'caret.docStart', 'edit.find', 'file.wordCount']) run(doc, command, command === 'edit.find' ? { text: 'a' } : {})
  scopes(doc)
  // An agent reads it too.
  may(() => doc.agentInspect())
  look(doc, 0)
  // Who may comment sees the same document; the comment itself is written with the next pack.
  const commenter = open(sdk, name, bytes, ran, 'comment')
  look(commenter, 0)
  run(commenter, 'caret.set', { page: 0, x: 285, y: 325, extend: false })
  run(commenter, 'select.word')
  state(commenter)
  scopes(commenter)
  look(commenter, 0)
  const web = open(sdk, 'a.html', new TextEncoder().encode(WEB), ran, 'view')
  look(web, 0)
  read(web)
  // A new, empty one.
  look(told(sdk.createBlankDocument ? sdk.createBlankDocument('a.docx', 0, 0) : sdk.DocDocument.create('a.docx', 0, 0), ran), 0)
  // With what is kept beside the file, and following another person's typing.
  await kinds(sdk, ran, another)
  const stored = await kept(another, name, bytes)
  const again = open(sdk, name, bytes, ran, 'view', stored)
  look(again, 0)
  pictures(again, stored.had)
  may(() => again.startLive(0n))
  may(() => again.exportLive())
  may(() => again.exportLiveBatch())
  receive(again, stored, 1n)
  state(again)
  scopes(again)
  // With a comment in it, for who reads it and who may write one.
  if (stored.noted) for (const role of ['view', 'comment']) {
    const noted = open(sdk, name, stored.noted, ran, role)
    look(noted, 0)
    comments(noted)
  }
  // In Kition's own format, alone and with what is kept beside it.
  for (const beside of stored.named ? [undefined, stored] : []) {
    const own = open(sdk, 'a.kdoc', stored.named, ran, 'view', beside)
    look(own, 0)
    pictures(own, stored.had)
    look(own, 700)
    may(() => own.startLive(0n))
    receive(own, stored, 1n)
    run(own, 'edit.selectAll')
    state(own)
    run(own, 'edit.copy')
    look(own, 0)
  }
  // Made here, with what is stored beside it: as it was stored, and changed since by another program.
  for (const [file, stored] of await made(another)) look(open(sdk, 'a.docx', file, ran, 'view', stored), 0)
  for (const doc of opens) doc.free()
}

/** What the editor takes after an edit: the changes since `since` for the others and for what is kept. */
function follow(doc, since) {
  for (const member of ['exportLive', 'exportLiveBatch', 'version', 'snapshot', 'blobs']) if (typeof doc[member] === 'function') may(() => doc[member]())
  if (since) for (const member of ['exportChanges', 'blobsSince']) if (typeof doc[member] === 'function') may(() => doc[member](since))
  return may(() => doc.version())
}

/** Documents in the other formats Doc opens. */
const SMALL = { 'a.html': '<h1>Title</h1><p>Text <b>bold</b></p><ul><li>one</li></ul>', 'a.md': '# Title\n\nText **bold**\n\n- one\n', 'a.txt': 'one\ntwo\n', 'a.rtf': '{\\rtf1\\ansi Text \\b bold\\b0\\par}' }

/** What is copied from a page of the web. */
const PASTED = '<h2>Title</h2><p>Text <b>bold</b> <a href="https://example.com">link</a></p><ul><li>one</li></ul><table><tr><td>a</td><td>b</td></tr></table>'

/** Types what the editor makes something of: lists, signs, quotes, dashes, fractions, addresses. */
function typing(doc) {
  run(doc, 'caret.docEnd')
  key(doc, 'Enter')
  for (const line of ['1. one', 'two', '', '- one', '', '* one', '', 'a) one', '', '(c) (r) (tm) ... "two" \'one\' it\'s', 'one--two one -- two -> 1/2 1st teh i ', 'www.example.com and https://example.com/a me@example.com ', '---', '#1 \u4e00\u3001\u4e2d\u6587\uff0c\u201c\u6587\u201d', '\ud83d\ude00\u00e9 \u0627\u0644 \u05d0', '\tone\ttwo']) {
    for (const character of line) may(() => doc.typeKeys(character))
    state(doc)
    key(doc, 'Enter')
    look(doc, 0)
  }
  for (const name of ['Backspace', 'Backspace', 'Backspace', 'Delete']) key(doc, name)
  // A list with others in it, and out of it again; a paragraph indented and back.
  for (const sign of ['1. ', '- ', 'a) ', '']) {
    for (const character of `${sign}one`) may(() => doc.typeKeys(character))
    for (const [name, shift] of [['Enter'], ['Tab'], ['Tab'], ['Tab', true], ['Enter'], ['Home'], ['Tab'], ['Backspace'], ['Backspace'], ['End'], ['Enter'], ['Enter'], ['Enter']]) {
      key(doc, name, { shift: Boolean(shift) })
      may(() => doc.typeKeys('b'))
      if (name === 'Enter') key(doc, 'Backspace')
    }
    look(doc, 0)
  }
  run(doc, 'caret.set', { page: 0, x: 300, y: 400, extend: false })
  for (const command of ['text.newParagraph', 'text.tab', 'text.backTab', 'text.lineBreak', 'text.backspace', 'text.delete', 'text.deleteWordBack', 'text.deleteWordForward']) {
    run(doc, command)
    for (const character of 'a b') may(() => doc.typeKeys(character))
    state(doc)
  }
  look(doc, 0)
}

/** What another person does from the Home and Insert tabs: who has the document open too gets it from them. */
function everyday(doc) {
  const word = () => (run(doc, 'caret.docStart'), run(doc, 'select.word'))
  word()
  for (const [command, params] of [['format.alignRight', {}], ['format.subscript', {}], ['format.changeCase', { mode: 'upper' }], ['paragraph.style', { style: 'Normal' }], ['paragraph.spacing', { before: 6, after: 6 }], ['paragraph.listLevel', { level: 1 }]]) run(doc, command, params)
  run(doc, 'caret.docStart')
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  look(doc, 0)
}

/** What the menus and the panes ask of who edits. */
function asked(doc) {
  run(doc, 'caret.docStart')
  run(doc, 'select.word')
  for (const command of ['font.list', 'spelling.suggestions', 'arrange.selectionPane']) run(doc, command)
  for (const list of ['paragraph.bullets', 'paragraph.numbering', 'paragraph.multilevel']) may(() => doc.listChosenAgain(list, '{}'))
  const at = JSON.parse(run(doc, 'file.selection') ?? 'null')?.focus
  if (at?.path) run(doc, 'file.paragraph', { path: at.path, ...(at.story === undefined ? {} : { story: at.story }) })
}

/** A key as the text tool gets it. */
const key = (doc, name, mods) => may(() => doc.toolKey(name, JSON.stringify({ shift: false, alt: false, command: false, control: false, space: false, ...mods }), 1))

/** Fills a new table, with a row more at its end, and empties some of its cells, then a whole row. */
function cells(doc) {
  run(doc, 'caret.docEnd')
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  look(doc, 0)
  for (const character of 'abcdefghij') {
    may(() => doc.typeKeys(character))
    key(doc, 'Tab')
  }
  for (const [first, ...rest] of [['ArrowUp', 'ArrowDown', 'ArrowRight'], ['Home', 'ArrowDown']]) for (const work of [() => key(doc, 'Backspace'), () => may(() => doc.typeKeys('z')), () => key(doc, 'Enter'), () => key(doc, 'Tab')]) {
    key(doc, first)
    for (const name of rest) key(doc, name, { shift: true })
    state(doc)
    work()
    look(doc, 0)
  }
}

/** Writes and deletes while the changes are tracked. */
function tracked(doc) {
  run(doc, 'change.track', { value: true })
  run(doc, 'caret.docStart')
  for (const character of 'one two') may(() => doc.typeKeys(character))
  key(doc, 'Enter')
  key(doc, 'ArrowDown', { shift: true })
  key(doc, 'Delete')
  cells(doc)
  keys(doc)
  comment(doc)
  run(doc, 'edit.selectAll')
  key(doc, 'Backspace')
  look(doc, 0)
  may(() => doc.typeKeys('z'))
  look(doc, 0)
}

/** Every key, with Shift and Alt held too, on both kinds of keyboard, and a long way of deleting. With Cmd or Ctrl a key runs a command, which waits (kition-base `enginePacks.ts`). */
function keys(doc) {
  run(doc, 'caret.docStart')
  for (const mac of [true, false]) {
    may(() => doc.setMac(mac))
    for (const name of ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp', 'Backspace', 'Delete', 'Home', 'End', 'PageDown', 'PageUp', 'Enter', 'Tab', 'Escape']) for (const mods of [{}, { shift: true }, { alt: true }, { shift: true, alt: true }]) key(doc, name, mods)
  }
  for (const [from, name] of [['caret.docStart', 'Delete'], ['caret.docEnd', 'Backspace']]) {
    run(doc, from)
    for (let time = 0; time < 60; time++) key(doc, name)
  }
  look(doc, 0)
}

/** What the keys and typing do with a picture, a shape or a chart that is selected; the last one is deleted. */
function objects(doc) {
  for (const index of [0, 1, 2]) for (const work of [() => ['ArrowRight', 'ArrowDown'].forEach((name) => [{}, { shift: true }, { alt: true }].forEach((mods) => key(doc, name, mods))), () => key(doc, 'Tab'), () => may(() => doc.typeKeys('a')), () => key(doc, 'Enter'), () => key(doc, 'Escape'), () => key(doc, 'Delete')]) {
    run(doc, 'caret.docStart')
    if (!run(doc, 'select.addObject', { index })) return
    state(doc)
    work()
    look(doc, 0)
  }
}

/** Writes a comment on a word and does with it all that can be done: by its id, as its pane does, and where the caret is, as the ribbon does. */
function comment(doc) {
  const written = () => {
    run(doc, 'select.word')
    return run(doc, 'comment.add', { body: 'note' })
  }
  if (!written()) return
  const id = comments(doc)[0]
  run(doc, 'comment.reply', { id, body: 'yes' })
  run(doc, 'comment.edit', { id, body: 'a note' })
  run(doc, 'comment.resolve', { id })
  run(doc, 'comment.resolve', { id, resolved: false })
  run(doc, 'comment.delete', { id })
  for (const command of ['comment.resolve', 'comment.delete']) {
    run(doc, 'caret.wordRight')
    written()
    run(doc, command)
  }
  // More of them than are put in order one by one.
  run(doc, 'caret.docStart')
  for (let more = 0; more < 24; more++) {
    run(doc, 'caret.wordRight')
    written()
  }
  comments(doc)
  look(doc, 0)
}

/** Presses on text, drags over it and presses on what that selected, all over the page: a press on anything else waits for the whole engine. */
function presses(doc) {
  const at = (action, x, y, clicks) => may(() => doc.pointer(JSON.stringify({ action, x, y, zoom: 1, pressure: 0.5, mods: {}, ...(clicks ? { clicks } : {}) })))
  for (let y = 60; y < 1100; y += 80) for (let x = 90; x < 760; x += 160) {
    if (JSON.parse(at('move', x, y) ?? '{}').cursor !== 'text') continue
    at('down', x, y, 1)
    at('up', x, y)
    state(doc)
    at('down', x, y, 1)
    at('drag', x + 70, y + 40)
    at('up', x + 70, y + 40)
    state(doc)
    at('down', x + 24, y, 1)
    at('up', x + 24, y)
    may(() => doc.typeKeys('p'))
  }
  look(doc, 0)
}

/** Everything there is in the document deleted or typed over, in documents opened anew by `another`: there is nothing to take that back with yet. */
function everything(another) {
  for (const work of [(doc) => run(doc, 'text.backspace'), (doc) => may(() => doc.typeKeys('a')), (doc) => key(doc, 'Enter'), (doc) => key(doc, 'Delete'), (doc) => run(doc, 'text.lineBreak'), (doc) => run(doc, 'text.tab')]) {
    const doc = another()
    const since = may(() => doc.version())
    run(doc, 'edit.selectAll')
    work(doc)
    look(doc, 0)
    may(() => doc.typeKeys('b'))
    look(doc, 700)
    follow(doc, since)
    doc.free()
  }
}

/** And what they paste, insert and replace. */
function contents(doc) {
  const word = () => (run(doc, 'caret.docStart'), run(doc, 'select.word'))
  for (const [command, params] of [['edit.pasteSpecial', { as: 'html', html: PASTED, text: 'Title' }], ['image.insert', { data: PICTURE }], ['image.size', { width: 40, height: 40 }], ['link.insert', { url: 'https://example.com', text: 'link' }], ['edit.pasteText', { text: 'plain\ntext' }]]) {
    run(doc, 'caret.docStart')
    run(doc, command, params)
  }
  word()
  run(doc, 'edit.cut')
  run(doc, 'caret.docEnd')
  run(doc, 'edit.paste')
  run(doc, 'edit.replace', { text: 'the', replacement: 'a' })
  run(doc, 'caret.docStart')
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  for (const command of ['table.insertRowAbove', 'table.insertColumnLeft', 'table.selectRow', 'table.merge', 'edit.undo', 'table.deleteColumn', 'table.deleteRow']) run(doc, command)
}

export async function edit(sdk, name, bytes, tell, another) {
  // What else a document is made ready with is no one's work before the engine is there.
  const ran = (what, error) => early.includes(what) && tell(what, error)
  const opened = (stored, role = 'edit') => open(sdk, name, bytes, ran, role, stored)
  const doc = opened()
  look(doc, 0)
  may(() => doc.selectTool('text', 1))
  may(() => doc.startLive(0n))
  let since = follow(doc)
  for (const [x, y] of [[300, 200], [320, 400], [500, 300]]) {
    pointer(doc, 'move', x, y)
    pointer(doc, 'down', x, y, 1)
    pointer(doc, 'drag', x + 60, y + 20)
    pointer(doc, 'up', x + 60, y + 20)
    may(() => doc.contextMenu(x, y, 1))
    may(() => doc.toolState(x, y, '{}', 1))
    look(doc, 0)
  }
  may(() => doc.toolText('H', 1))
  for (const text of 'ello \u4e2d\u6587 1.') may(() => doc.typeKeys(text))
  since = follow(doc, since)
  typing(doc)
  since = follow(doc, since)
  may(() => doc.toolPreedit('ni', 1, 1))
  may(() => doc.toolPreedit('', 0, 1))
  state(doc)
  may(() => doc.setPreedit('ni', 2))
  may(() => doc.setPreedit('', 0))
  look(doc, 0)
  asked(doc)
  comment(doc)
  since = follow(doc, since)
  presses(doc)
  objects(doc)
  cells(doc)
  keys(doc)
  since = follow(doc, since)
  // On what is there further down: a table, a title, coloured text.
  for (const [x, y] of [[250, 260], [320, 420], [400, 560], [500, 330]]) {
    run(doc, 'caret.set', { page: 0, x, y, extend: false })
    for (const select of ['select.word', 'select.paragraph', 'select.sentence', 'select.line']) {
      run(doc, select)
      state(doc)
      may(() => doc.typeKeys('w'))
      key(doc, 'Enter')
      run(doc, select)
      key(doc, 'Backspace')
    }
    look(doc, 0)
  }
  since = follow(doc, since)
  scopes(doc)
  for (const [command, params] of [['format.bold', {}], ['text.newParagraph', {}], ['edit.paste', {}], ['table.insert', { rows: 2, columns: 2 }], ['comment.add', { body: 'note' }]]) {
    may(() => doc.commandScopes(command, JSON.stringify(params)))
    may(() => doc.agentCommandScopes(command, JSON.stringify(params)))
  }
  for (const args of [['a'], ['Enter', '{}'], ['Backspace', '{}']]) may(() => doc.inputScopes(args.length > 1 ? 'toolKey' : 'toolText', JSON.stringify(args)))
  run(doc, 'edit.find', { text: 'a' })
  for (const member of ['version', 'snapshot', 'exportLive', 'save', 'lacking', 'markSaved', 'saveDropped']) if (typeof doc[member] === 'function') may(() => (member === 'save' ? doc.save(name) : member === 'lacking' ? doc.lacking('[]', true) : doc[member]()))
  follow(doc, since)
  for (const [file, text] of Object.entries(SMALL)) may(() => {
    const small = open(sdk, file, new TextEncoder().encode(text), () => undefined, 'edit')
    look(small, 0)
    typing(small)
    small.save(file)
  })
  everything(() => opened())
  const followed = opened()
  tracked(followed)
  follow(followed, may(() => followed.version()))
  may(() => followed.save(name))
  // With what is kept beside the file, and nobody else in the document.
  const stored = await kept(another, name, bytes)
  const again = opened(stored)
  look(again, 0)
  pictures(again, stored.had)
  pointer(again, 'down', 300, 200, 1)
  pointer(again, 'drag', 420, 260)
  state(again)
  look(again, 0)
  pointer(again, 'up', 420, 260)
  pointer(again, 'down', 300, 200, 1)
  pointer(again, 'up', 300, 200)
  since = follow(again)
  for (const text of 'abc') may(() => again.typeKeys(text))
  since = follow(again, since)
  run(again, 'caret.wordLeft')
  run(again, 'caret.right')
  run(again, 'edit.selectAll')
  key(again, 'Backspace')
  look(again, 0)
  follow(again, since)
  may(() => again.save(name))
  // Who may only comment writes one, and has it kept.
  const commenter = opened(stored, 'comment')
  run(commenter, 'caret.docStart')
  // The worker reads all that is there before a comment, to tell what the comment changed.
  may(() => commenter.exportChanges(new Uint8Array(0)))
  since = may(() => commenter.version())
  comment(commenter)
  follow(commenter, since)
  look(commenter, 0)
  // In Kition's own format, which a save writes again.
  if (stored.named) {
    const own = open(sdk, 'a.kdoc', stored.named, ran, 'edit', stored)
    pictures(own, stored.had)
    may(() => own.selectTool('text', 1))
    may(() => own.startLive(0n))
    since = follow(own)
    typing(own)
    comment(own)
    objects(own)
    tracked(own)
    follow(own, since)
    look(own, 0)
    may(() => own.save('a.kdoc'))
    may(() => own.markSaved())
    everything(() => open(sdk, 'a.kdoc', stored.named, ran, 'edit', stored))
  }
  // Another person types in the same document meanwhile.
  const shared = opened(stored)
  look(shared, 0)
  may(() => shared.startLive(0n))
  run(shared, 'caret.docEnd')
  may(() => shared.typeKeys('x'))
  // Theirs came first; what was typed here meanwhile goes after it.
  const number = receive(shared, stored, 1n)
  may(() => shared.typeKeys('y'))
  const sent = may(() => shared.exportLiveBatch?.()?.changes ?? shared.exportLive())
  if (sent) may(() => shared.acceptLive(number, sent))
  typing(shared)
  tracked(shared)
  look(shared, 0)
  follow(shared, since)
}
