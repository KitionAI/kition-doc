// The fonts the kit brings (the files `resources.lock.json` lists, which `pnpm engine` lays out in
// `public/resources/`), with the built engine and no browser:
//   node tests/fonts.mjs
// Every file the engine asks for is there, with its licence; a document asks only for the fonts its
// text is set in: one without Korean text never for the Korean face, so it is not laid out a second
// time; Korean text does, and once the engine has it the text draws real glyphs, each syllable its
// own, not the missing-glyph box. Needs `pnpm engine`. Prints PASS or FAIL per step.
import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const web = fileURLToPath(new URL('..', import.meta.url))
const engineDir = path.join(web, 'public/engine')
let failed = 0
const step = (what, ok, detail = '') => {
  if (!ok) failed += 1
  console.log(`${ok ? 'PASS' : 'FAIL'}: ${what}${detail ? ` (${detail})` : ''}`)
}

const lock = JSON.parse(fs.readFileSync(path.join(web, '../resources.lock.json'), 'utf8'))
const locked = new Map(lock.files.map((file) => [file.path, file]))
/** The bytes of a file of the lock: its name in the folder is its content's. */
const read = (name) => fs.readFileSync(path.join(web, 'public/resources/fonts', `${locked.get(name).sha256}${path.extname(name)}`))
const lacks = (names) => names.filter((name) => {
  try {
    return crypto.createHash('sha256').update(read(name)).digest('hex') !== locked.get(name).sha256
  } catch {
    return true
  }
})
const files = lock.files.filter((file) => file.license)
const missing = lacks(files.map((file) => file.path))
step('every font of the package is there', files.length > 0 && missing.length === 0, missing.join() || `${files.length}`)
const unlicensed = lacks(files.map((file) => file.license.text))
step('each with its licence', unlicensed.length === 0, unlicensed.join())

const engine = await import(pathToFileURL(path.join(engineDir, 'kition_doc_kit.js')).href)
await engine.default({ module_or_path: fs.readFileSync(path.join(engineDir, 'kition_doc_kit_bg.wasm')) })
/** The font files the engine asks for, by name; the page reads each as the lock names it. */
const FONTS = 'fonts/'
const names = (paths) => JSON.parse(paths).map((file) => {
  if (!file.startsWith(FONTS)) throw new Error(`${file} is no font`)
  return file.slice(FONTS.length)
})
const wanted = (doc) => names(doc.packageResources())
/** Gives the engine what `doc` asks for until it needs nothing new, as the editor's worker does; answers the files. */
function settle(doc) {
  const given = []
  for (let files = wanted(doc); files.length; files = wanted(doc)) {
    for (const file of files) {
      if (!engine.DocDocument.addPackageResource(FONTS + file, new Uint8Array(read(FONTS + file)))) throw new Error(`${file} has no face`)
      given.push(file)
    }
  }
  return given
}

/** A document that says `text`, in the font `fontFamily` when one is given. */
function document(text, fontFamily) {
  const doc = engine.DocDocument.create('Fonts.docx', 0, 0)
  doc.execute('text.insert', JSON.stringify({ text }))
  if (fontFamily) {
    doc.execute('edit.selectAll', '{}')
    doc.execute('format.fontName', JSON.stringify({ fontFamily }))
    doc.execute('caret.docEnd', '{}')
  }
  return doc
}
// The top of the first page, as the canvas draws it: at 1 : 1 and at a zoom, which the engine keeps
// in two ways between frames.
const drawn = (doc) => Buffer.concat([1, 1.5].map((zoom) => Buffer.from(doc.render(0, 0, zoom, 900, 400))))
const same = (a, b) => Buffer.compare(a, b) === 0

const english = document('Quarterly report', 'Calibri')
const latin = settle(english)
step('a document in English loads the stand-in for its font and no other', latin.join() === 'carlito/Carlito-Regular.ttf', latin.join())

// A Thai letter has no face at all: it asks for nothing the kit has.
const korean = 'nanum-gothic/NanumGothic-Regular.ttf'
const plain = document('Quarterly report \u4e2d\u6587 \u3042 \u0e01')
const files2 = settle(plain)
step('a document with Chinese text loads the Chinese font', files2.includes('droid-sans-fallback/DroidSansFallbackFull.ttf'), files2.join())
step('... and not the Korean one', !files2.includes(korean))
const before = drawn(plain)

const [an, nyeong] = [document('\uc548'), document('\ub155')]
const waiting = [drawn(an), drawn(nyeong)]
step('Korean text asks for the Korean font', wanted(an).includes(korean) && wanted(nyeong).includes(korean))
step('until it is there the text is left out, not drawn as boxes', same(waiting[0], waiting[1]))

const named = document('Report', 'NanumGothic')
const stand = drawn(named)
step('so does Latin text in that family', wanted(named).includes(korean))

step('it is given once', settle(an).includes(korean) && !settle(nyeong).includes(korean))
settle(named)
const glyphs = [drawn(an), drawn(nyeong)]
step('with it each syllable is its own glyph', !same(glyphs[0], glyphs[1]))
step('a page drawn before is drawn again with it', !same(glyphs[0], waiting[0]) && !same(glyphs[1], waiting[1]) && !same(drawn(named), stand))
step('text without Korean looks as it did', same(drawn(plain), before))
step('nothing is missing any more', [english, plain, an, nyeong, named].every((doc) => wanted(doc).length === 0))

if (failed) {
  console.log(`${failed} failed`)
  process.exit(1)
}
