// The fonts the editor serves its engine (src/fonts.ts), with the built engine and no browser:
//   node tests/fonts.mjs
// Every listed file is in the package with its licence; a document without Korean text never asks
// for the lazy one, so it is not laid out a second time; Korean text does, and once the engine has
// it the text draws real glyphs, each syllable its own, not the missing-glyph box. Needs
// `pnpm engine`. Prints PASS or FAIL per step.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { FONTS, LAZY_FONTS } from '../src/fonts.ts'

const web = fileURLToPath(new URL('..', import.meta.url))
const fonts = path.join(web, 'public/fonts')
const engineDir = path.join(web, 'public/engine')
let failed = 0
const step = (what, ok, detail = '') => {
  if (!ok) failed += 1
  console.log(`${ok ? 'PASS' : 'FAIL'}: ${what}${detail ? ` (${detail})` : ''}`)
}

const absent = [...FONTS, ...LAZY_FONTS].filter((file) => !fs.existsSync(path.join(fonts, file)))
step('every served font is in the package', absent.length === 0, absent.join(', '))
step('Nanum Gothic is served lazily, with its licence', LAZY_FONTS.includes('NanumGothic-Regular.ttf') && fs.existsSync(path.join(fonts, 'nanum-gothic-OFL.txt')))

const engine = await import(pathToFileURL(path.join(engineDir, 'kition_doc_kit.js')).href)
await engine.default({ module_or_path: fs.readFileSync(path.join(engineDir, 'kition_doc_kit_bg.wasm')) })
const give = (files) => files.reduce((faces, file) => faces + engine.addFont(fs.readFileSync(path.join(fonts, file))), 0)
give(FONTS)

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

// A Thai letter has no face at all: it asks for nothing the kit has.
const plain = document('Quarterly report \u4e2d\u6587 \u3042 \u0e01')
const before = drawn(plain)
step('a document without Korean text asks for no more fonts', engine.wantsFonts() === false)

const [an, nyeong] = [document('\uc548'), document('\ub155')]
const boxes = [drawn(an), drawn(nyeong)]
step('Korean text asks for them', engine.wantsFonts() === true)
step('... once', engine.wantsFonts() === false)
step('without them each syllable is the same box', same(boxes[0], boxes[1]))

const named = document('Report', 'NanumGothic')
const stand = drawn(named)
step('so does Latin text in that family', engine.wantsFonts() === true)

step('the lazy fonts add faces', give(LAZY_FONTS) > 0)
const glyphs = [drawn(an), drawn(nyeong)]
step('with them each syllable is its own glyph', !same(glyphs[0], glyphs[1]))
step('a page drawn before is drawn again with them', !same(glyphs[0], boxes[0]) && !same(glyphs[1], boxes[1]) && !same(drawn(named), stand))
step('text without Korean looks as it did', same(drawn(plain), before))
step('nothing is missing any more', engine.wantsFonts() === false)

if (failed) {
  console.log(`${failed} failed`)
  process.exit(1)
}
