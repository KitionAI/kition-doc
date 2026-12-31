// The editor's work on a document, for the list of what goes into which pack of the engine
// (engine-packs.json; kition-base tools/engine-packs.mjs record):
//
//   node ../kition-base/tools/engine-packs.mjs record --engine web/public/engine --module kition_doc_kit \
//     --list web/engine-packs.json --work web/scripts/engine-work.mjs <document>...
//
// `core` is what who only looks at a document does; `edit` what who writes one does every day.
import { existsSync, readFileSync } from 'node:fs'

const resources = new URL('../public/', import.meta.url)
const lock = new Map(JSON.parse(readFileSync(new URL('resources.lock.json', resources))).files.map((file) => [file.path, file]))

/**
 * The modules that go into a pack whole: what reads a .docx, lays it out and draws it, and the pictures in
 * it, so a document with something no recorded one had does not wait for another pack; and what writes one
 * and does the everyday commands, with what the compiler makes for each kind of value (its copy, comparison, end, maps, sorting).
 */
export const whole = {
  core: ['kition_doc_docx::read::', 'kition_doc_docx::xml::', 'kition_doc_docx::marks::', 'kition_doc_docx::settings::', 'kition_doc_docx::theme_fonts::', 'kition_doc_docx::font_table::', 'kition_doc_docx::package::', 'kition_doc_layout::', 'kition_doc_render::', 'kition_doc_fonts::', 'kition_doc_metafile::', 'kition_doc_proof::', '<kition_doc_doc::Document>::', '<kition_doc_doc::para::Paragraph>::', 'kition_doc_doc::resolve::', 'kition_doc_doc::words::', 'kition_fontbook::', 'vello_cpu::', 'peniko::', 'kurbo::', 'harfrust::', 'unicode_bidi::', 'dec2flt', 'parse_exponent', 'kition_office_core::math::', 'kition_office_core::smartart::', 'zune_jpeg::', 'fdeflate::', 'png::'],
  edit: ['kition_doc_docx::', 'kition_doc_engine::cmd::cells', 'kition_doc_engine::cmd::format', 'kition_doc_engine::cmd::para', 'kition_doc_engine::cmd::text', 'kition_kdm::tx::', 'btree::map::entry', 'btree::map::IntoIter', 'hashbrown::map::HashMap', 'hashbrown::raw::RawTable', 'serde_json::value::ser', 'DocDocument>::make_header_footer', 'as core::clone::Clone>::clone', 'as core::cmp::PartialEq>::eq', 'core::ptr::drop_glue', 'btree::node', 'smallsort', '<str>::replace'],
}

/**
 * And so do the functions of no more than this many bytes: how one more kind of value is copied, written or
 * compared. Everyday work on a document that has what no recorded one had nearly always lacks one of those.
 */
export const small = { edit: 1000 }

/** The members the editor calls, and the commands it queries, that only answer what there is: what comes after one does not wait for it, and it leaves the document saved. */
export const reads = [
  ...['agentCommandScopes', 'assetBytes', 'assets', 'bytesAs', 'commandScopes', 'flattened', 'headings', 'inputScopes', 'lacking', 'listChosenAgain', 'objectPlaces', 'pointerScopes', 'queries', 'tool', 'toolState', 'tools', 'unreadParts', 'wantedAssets'],
  ...['arrange.selectionPane', 'change.list', 'comment.anchor', 'comment.list', 'comment.locate', 'file.paragraph', 'file.selection', 'file.wordCount', 'font.list', 'format.state'],
]

/**
 * Not in the work, though they are done every day: what they need of the engine is in what they are given or
 * take out (a table on a page of the web, everything there is in the document) or in what is there already
 * (a table with merged cells, tracked changes), and no recorded document tells that of the next one. What is
 * in no work waits until the whole engine is there. So does a press that is not a single one on text
 * (kition-base `enginePacks.ts`).
 */
export const varies = ['bytesAs', 'change.accept', 'change.reject', 'changesSince', 'edit.cut', 'edit.formatPainter', 'edit.paste', 'edit.pasteMerge', 'edit.pasteSpecial', 'edit.pasteText', 'edit.replace', 'format.set', 'image.insert', 'link.insert', 'paragraph.set', 'repaste', 'table.deleteColumn', 'table.deleteRow', 'table.deleteTable', 'table.insertColumnLeft', 'table.insertColumnRight', 'table.insertRowAbove', 'table.insertRowBelow', 'table.merge', 'table.properties', 'table.selectRow']

/** What each work must have done on some document, or the list would leave out a whole part of it unseen. */
export const must = {
  core: ['addAsset', 'assetBytes', 'caret.set', 'comment.goto', 'comment.list', 'comment.locate', 'commandScopes', 'edit.copy', 'edit.find', 'exportLive', 'exportLiveBatch', 'file.properties', 'format.state', 'lacking', 'objectPlaces', 'pointerScopes', 'queries', 'receiveLive', 'reconcileComments', 'renderArea', 'restoreEditorState', 'startLive', 'toolState', 'view.zoom'],
  edit: ['acceptLive', 'addAsset', 'agentCommandScopes', 'assetBytes', 'blobsSince', 'comment.add', 'comment.locate', 'comment.reply', 'comment.resolve', 'edit.redo', 'edit.undo', 'exportChanges', 'font.list', 'format.bold', 'format.clear', 'listChosenAgain', 'markSaved', 'pointer', 'receiveLive', 'save', 'saveDropped', 'snapshot', 'table.insert', 'takeBackStep', 'toolKey', 'toolPreedit', 'toolText', 'typeKeys', 'undo'],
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

/** Opens a document as the editor does, for who may `edit` it, `comment` on it or only `view` it; `stored` is what was kept beside the file. */
function open(sdk, name, bytes, ran, role, stored) {
  const { DocDocument } = sdk
  may(() => DocDocument.contractVersion())
  for (const path of may(() => JSON.parse(DocDocument.packageResourcesToOpen(name, bytes))) ?? []) DocDocument.addPackageResource(path, resource(path))
  may(() => DocDocument.fileEncrypted(name, bytes))
  const doc = told(stored ? DocDocument.openWithKdmState(name, bytes, stored.snapshot, stored.blobs, true) : DocDocument.openWithPassword(name, bytes), ran)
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

/** What is kept beside the document's file, the document in Kition's own format, which only names its pictures, and what another person then did, made by an engine that is not recorded. */
async function kept(another, name, bytes) {
  const { DocDocument } = await another()
  const doc = DocDocument.openWithPassword(name, bytes)
  doc.version()
  const answer = JSON.parse(doc.execute('comment.list', '{}'))
  const threads = Array.isArray(answer) ? answer : answer.threads
  const stored = { snapshot: doc.snapshot(), blobs: doc.blobs(), comments: JSON.stringify({ format: 'kition-comments/1', role: 'mirror', file: { sha256: '0'.repeat(64) }, threads }) }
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
  for (const id of reading.filter((id) => id.startsWith('view.'))) {
    run(doc, id)
    look(doc, 0, 1)
  }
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
  look(doc, 0)
  // Who may comment sees the same document; the comment itself is written with the next pack.
  const commenter = open(sdk, name, bytes, ran, 'comment')
  look(commenter, 0)
  run(commenter, 'caret.set', { page: 0, x: 285, y: 325, extend: false })
  run(commenter, 'select.word')
  state(commenter)
  scopes(commenter)
  look(commenter, 0)
  // A new, empty one.
  look(told(sdk.createBlankDocument ? sdk.createBlankDocument('a.docx', 0, 0) : sdk.DocDocument.create('a.docx', 0, 0), ran), 0)
  // With what is kept beside the file, and following another person's typing.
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
  if (!stored.named) return
  for (const beside of [undefined, stored]) {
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
}

/** What the editor takes after an edit: the changes since `since` for the others and for what is kept. */
function follow(doc, since) {
  for (const member of ['exportLive', 'exportLiveBatch', 'version', 'snapshot', 'blobs']) if (typeof doc[member] === 'function') may(() => doc[member]())
  if (since) for (const member of ['exportChanges', 'blobsSince']) if (typeof doc[member] === 'function') may(() => doc[member](since))
  return may(() => doc.version())
}

const KEYS = ['text.newParagraph', 'text.tab', 'text.backspace', 'text.lineBreak', 'caret.left', 'caret.right', 'caret.up', 'caret.down', 'caret.home', 'caret.end', 'caret.wordLeft', 'select.word', 'format.bold', 'format.italic', 'format.underline', 'format.strikethrough', 'format.superscript', 'format.increaseFontSize', 'format.decreaseFontSize', 'select.paragraph', 'format.alignCenter', 'format.alignLeft', 'format.justify', 'paragraph.bullets', 'paragraph.numbering', 'paragraph.indent', 'paragraph.outdent', 'paragraph.heading1', 'paragraph.normal', 'format.clear', 'edit.copy', 'caret.docEnd', 'edit.undo', 'edit.redo', 'caret.docStart', 'edit.selectAll', 'select.collapse', 'page.insertBreak']
/** The list buttons, which first ask whether the list is there already. */
const LISTS = ['paragraph.bullets', 'paragraph.numbering', 'paragraph.multilevel']
/** Documents in the other formats Doc opens. */
const SMALL = { 'a.html': '<h1>Title</h1><p>Text <b>bold</b></p><ul><li>one</li></ul>', 'a.md': '# Title\n\nText **bold**\n\n- one\n', 'a.txt': 'one\ntwo\n', 'a.rtf': '{\\rtf1\\ansi Text \\b bold\\b0\\par}' }

/** What is copied from a page of the web. */
const PASTED = '<h2>Title</h2><p>Text <b>bold</b> <a href="https://example.com">link</a></p><ul><li>one</li></ul><table><tr><td>a</td><td>b</td></tr></table>'
/** A picture of one point. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

/** Types what the editor makes something of: lists, signs, quotes, dashes, fractions, addresses; and takes it back. */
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
  for (let step = 0; step < 4; step++) run(doc, 'edit.undo')
  for (let step = 0; step < 2; step++) run(doc, 'edit.redo')
  // In the middle of the text, with a format chosen for what comes next.
  run(doc, 'caret.set', { page: 0, x: 300, y: 400, extend: false })
  for (const command of ['format.bold', 'format.strikethrough', 'format.italic', 'text.newParagraph', 'format.underline']) {
    run(doc, command)
    for (const character of 'a b') may(() => doc.typeKeys(character))
    state(doc)
  }
  look(doc, 0)
}

/** What a person does from the Home and Insert tabs and the right-click menu every day, but for what `varies`. */
function everyday(doc) {
  const word = () => (run(doc, 'caret.docStart'), run(doc, 'select.word'))
  word()
  for (const [command, params] of [['format.alignRight', {}], ['format.subscript', {}], ['format.changeCase', { mode: 'upper' }], ['paragraph.style', { style: 'Normal' }], ['paragraph.spacing', { before: 6, after: 6 }], ['paragraph.listLevel', { level: 1 }], ['font.list', {}], ['spelling.suggestions', {}], ['arrange.selectionPane', {}]]) run(doc, command, params)
  const at = JSON.parse(run(doc, 'file.selection') ?? 'null')?.focus
  if (at?.path) run(doc, 'file.paragraph', { path: at.path, ...(at.story === undefined ? {} : { story: at.story }) })
  run(doc, 'caret.docStart')
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  look(doc, 0)
}

/** A key as the text tool gets it. */
const key = (doc, name, mods) => may(() => doc.toolKey(name, JSON.stringify({ shift: false, alt: false, command: false, control: false, space: false, ...mods }), 1))

/** Fills a new table, with a row more at its end, and gives formats to some of its cells, then to a whole row. */
function cells(doc) {
  run(doc, 'caret.docEnd')
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  for (const character of 'abcdefghij') {
    may(() => doc.typeKeys(character))
    key(doc, 'Tab')
  }
  for (const [first, ...rest] of [['ArrowUp', 'ArrowDown', 'ArrowRight'], ['Home', 'ArrowDown']]) {
    key(doc, first)
    for (const name of rest) key(doc, name, { shift: true })
    state(doc)
    for (const [command, params] of [...KEYS.filter((id) => /^(format|paragraph)\./.test(id)).map((id) => [id]), ['paragraph.multilevel'], ['edit.undo'], ['format.color', { color: { rgb: '#1F4E79' } }], ['format.highlight', { color: 'green' }], ['format.fontName', { fontFamily: 'Arial' }], ['format.fontSize', { fontSize: 14 }], ['paragraph.lineSpacing', { value: 1.2 }], ['paragraph.spacing', { before: 3, after: 3 }], ['edit.copy']]) run(doc, command, params)
    key(doc, 'Backspace')
    run(doc, 'edit.undo')
    may(() => doc.typeKeys('z'))
    run(doc, 'edit.undo')
    look(doc, 0)
  }
}

/** Writes, deletes and formats while the changes are tracked, and takes it back. */
function tracked(doc) {
  run(doc, 'change.track', { value: true })
  run(doc, 'caret.docStart')
  for (const character of 'one two') may(() => doc.typeKeys(character))
  key(doc, 'Enter')
  key(doc, 'ArrowDown', { shift: true })
  key(doc, 'Delete')
  run(doc, 'select.paragraph')
  for (const command of ['format.bold', 'format.alignRight', 'paragraph.bullets', 'paragraph.heading1']) run(doc, command)
  run(doc, 'table.insert', { rows: 2, columns: 2 })
  run(doc, 'edit.selectAll')
  key(doc, 'Backspace')
  look(doc, 0)
  for (let step = 0; step < 5; step++) run(doc, 'edit.undo')
  for (let step = 0; step < 2; step++) run(doc, 'edit.redo')
  run(doc, 'change.track', { value: false })
  look(doc, 0)
}

/** Every key with every other held, and a long way of deleting. */
function keys(doc) {
  run(doc, 'caret.docStart')
  for (const name of ['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp', 'Backspace', 'Delete', 'Home', 'End', 'PageDown', 'PageUp', 'Enter', 'Tab']) for (const mods of [{ alt: true }, { command: true }, { control: true }, { shift: true, alt: true }, { shift: true, command: true }]) key(doc, name, mods)
  for (const [from, name] of [['caret.docStart', 'Delete'], ['caret.docEnd', 'Backspace']]) {
    run(doc, from)
    for (let time = 0; time < 60; time++) key(doc, name)
  }
  look(doc, 0)
  for (let step = 0; step < 8; step++) may(() => doc.undo())
  for (let step = 0; step < 3; step++) may(() => doc.redo())
}

/** Presses on text and drags over it, all over the page: a press on anything else waits for the whole engine. */
function presses(doc) {
  const at = (action, x, y, clicks) => may(() => doc.pointer(JSON.stringify({ action, x, y, zoom: 1, pressure: 0.5, mods: {}, ...(clicks ? { clicks } : {}) })))
  for (let y = 60; y < 1100; y += 80) for (let x = 90; x < 760; x += 160) {
    if (JSON.parse(may(() => doc.toolState(x, y, '{}', 1)) ?? '{}').cursor !== 'text') continue
    at('down', x, y, 1)
    at('up', x, y)
    state(doc)
    at('down', x, y, 1)
    at('drag', x + 70, y + 40)
    at('up', x + 70, y + 40)
    state(doc)
  }
  look(doc, 0)
}

/** Everything there is in the document deleted, typed over and cleared of its formats, and each taken back. */
function everything(doc) {
  for (const work of [() => run(doc, 'text.backspace'), () => may(() => doc.typeKeys('a')), () => run(doc, 'format.clear'), () => run(doc, 'format.bold'), () => run(doc, 'format.color', { color: { rgb: '#C00000' } }), () => run(doc, 'paragraph.normal'), () => run(doc, 'paragraph.numbering'), () => run(doc, 'paragraph.multilevel'), () => key(doc, 'Enter'), () => run(doc, 'format.increaseFontSize'), () => run(doc, 'text.lineBreak'), () => run(doc, 'page.insertBreak'), () => run(doc, 'table.insert', { rows: 2, columns: 2 })]) {
    const since = may(() => doc.version())
    run(doc, 'edit.selectAll')
    work()
    look(doc, 0)
    look(doc, 700)
    follow(doc, since)
    run(doc, 'edit.undo')
    follow(doc, since)
  }
}

/** What `varies`, as another person does it: who has the document open too gets it from them. */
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

export async function edit(sdk, name, bytes, ran, another) {
  const doc = open(sdk, name, bytes, ran, 'edit')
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
  for (const key of ['Enter', 'Backspace', 'Delete', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Tab', 'Escape']) for (const shift of [false, true]) may(() => doc.toolKey(key, JSON.stringify({ shift, alt: false, command: false, control: false, space: false }), 1))
  typing(doc)
  since = follow(doc, since)
  may(() => doc.toolPreedit('ni', 1, 1))
  may(() => doc.toolPreedit('', 0, 1))
  state(doc)
  may(() => doc.setPreedit('ni', 2))
  may(() => doc.setPreedit('', 0))
  look(doc, 0)
  for (const [index, command] of KEYS.entries()) {
    run(doc, command)
    if (index % 8 === 0) since = follow(doc, since)
  }
  state(doc)
  for (const list of LISTS) for (let time = 0; time < 2; time++) run(doc, list, may(() => doc.listChosenAgain(list, '{}')) ? { off: true } : {})
  everyday(doc)
  everything(doc)
  presses(doc)
  cells(doc)
  tracked(doc)
  keys(doc)
  since = follow(doc, since)
  run(doc, 'format.fontSize', { fontSize: 18 })
  run(doc, 'format.fontName', { fontFamily: 'Arial' })
  run(doc, 'format.color', { color: { rgb: '#C00000' } })
  run(doc, 'format.highlight', { color: 'yellow' })
  run(doc, 'paragraph.lineSpacing', { value: 1.5 })
  // On what is there further down: a table, a title, coloured text.
  for (const [x, y] of [[250, 260], [320, 420], [400, 560], [500, 330]]) {
    run(doc, 'caret.set', { page: 0, x, y, extend: false })
    run(doc, 'select.word')
    for (const [command, params] of [['format.strikethrough', {}], ['format.color', { color: { rgb: '#1F4E79' } }], ['format.highlight', { color: 'green' }], ['format.fontSize', { fontSize: 14 }], ['format.clear', {}], ['paragraph.numbering', {}], ['paragraph.multilevel', {}], ['edit.undo', {}], ['paragraph.style', { style: 'Normal' }]]) run(doc, command, params)
    state(doc)
    look(doc, 0)
  }
  since = follow(doc, since)
  run(doc, 'table.insert', { rows: 3, columns: 3 })
  look(doc, 0)
  for (const text of 'ab') may(() => doc.typeKeys(text))
  run(doc, 'comment.add', { body: 'note' })
  for (const id of comments(doc).slice(0, 1)) {
    run(doc, 'comment.reply', { id, body: 'yes' })
    run(doc, 'comment.resolve', { id })
    run(doc, 'comment.delete', { id })
  }
  scopes(doc)
  for (const [command, params] of [['format.bold', {}], ['text.newParagraph', {}], ['edit.paste', {}], ['table.insert', { rows: 2, columns: 2 }], ['comment.add', { body: 'note' }]]) {
    may(() => doc.commandScopes(command, JSON.stringify(params)))
    may(() => doc.agentCommandScopes(command, JSON.stringify(params)))
  }
  for (const args of [['a'], ['Enter', '{}'], ['Backspace', '{}']]) may(() => doc.inputScopes(args.length > 1 ? 'toolKey' : 'toolText', JSON.stringify(args)))
  run(doc, 'edit.find', { text: 'a' })
  run(doc, 'change.track', { value: true })
  may(() => doc.typeKeys('z'))
  run(doc, 'change.track', { value: false })
  look(doc, 0)
  for (const member of ['version', 'snapshot', 'exportLive', 'save', 'lacking', 'markSaved', 'saveDropped']) if (typeof doc[member] === 'function') may(() => (member === 'save' ? doc.save(name) : member === 'lacking' ? doc.lacking('[]', true) : doc[member]()))
  since = follow(doc, since)
  for (let step = 0; step < 6; step++) may(() => doc.undo())
  follow(doc, since)
  look(doc, 0)
  for (const [file, text] of Object.entries(SMALL)) may(() => look(open(sdk, file, new TextEncoder().encode(text), () => undefined, 'edit'), 0))
  // With nobody else in the document: what is taken back is stepped another way then.
  const stored = await kept(another, name, bytes)
  const again = open(sdk, name, bytes, ran, 'edit', stored)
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
  state(again)
  // A value drawn along a control: each takes the place of the last one.
  run(again, 'format.fontSize', { fontSize: 20 })
  const step = may(() => again.undoStep())
  if (step !== null && step !== undefined) may(() => again.takeBackStep(step))
  for (const command of ['format.bold', 'edit.undo', 'edit.undo', 'edit.redo', 'edit.selectAll', 'format.italic', 'edit.undo']) {
    run(again, command)
    state(again)
    look(again, 0)
  }
  follow(again, since)
  // Who may only comment writes one, takes it back and has it kept.
  const commenter = open(sdk, name, bytes, ran, 'comment', stored)
  run(commenter, 'caret.docStart')
  run(commenter, 'select.word')
  // The worker reads all that is there before a comment, to tell what the comment changed.
  may(() => commenter.exportChanges(new Uint8Array(0)))
  since = may(() => commenter.version())
  run(commenter, 'comment.add', { body: 'note' })
  follow(commenter, since)
  for (const id of comments(commenter).slice(0, 1)) {
    run(commenter, 'comment.reply', { id, body: 'yes' })
    run(commenter, 'comment.edit', { id, body: 'a note' })
    run(commenter, 'comment.resolve', { id })
    follow(commenter, since)
  }
  look(commenter, 0)
  may(() => commenter.undo())
  may(() => commenter.redo())
  follow(commenter, since)
  // In Kition's own format, which a save writes again.
  if (stored.named) {
    const own = open(sdk, 'a.kdoc', stored.named, ran, 'edit', stored)
    pictures(own, stored.had)
    may(() => own.selectTool('text', 1))
    may(() => own.startLive(0n))
    since = follow(own)
    run(own, 'caret.docEnd')
    may(() => own.typeKeys('x'))
    run(own, 'format.bold')
    typing(own)
    everyday(own)
    everything(own)
    cells(own)
    tracked(own)
    follow(own, since)
    look(own, 0)
    may(() => own.save('a.kdoc'))
    may(() => own.markSaved())
    run(own, 'edit.undo')
  }
  // Another person types in the same document meanwhile.
  const shared = open(sdk, name, bytes, ran, 'edit', stored)
  look(shared, 0)
  may(() => shared.startLive(0n))
  run(shared, 'caret.docEnd')
  may(() => shared.typeKeys('x'))
  // Theirs came first; what was typed here meanwhile goes after it.
  const number = receive(shared, stored, 1n)
  may(() => shared.typeKeys('y'))
  const sent = may(() => shared.exportLiveBatch?.()?.changes ?? shared.exportLive())
  if (sent) may(() => shared.acceptLive(number, sent))
  run(shared, 'edit.undo')
  state(shared)
  look(shared, 0)
}
