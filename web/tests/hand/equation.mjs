// An equation typed by hand, as a person does it:
// node tests/hand/equation.mjs [chromium|webkit] [segment…]
// Insert › Equation puts an empty equation in the text, with a box to type in on the screen, and the
// caret in it. What is typed then is the equation: a space builds `x^2` up, Backspace, Delete, the
// arrows, Home and End work in it, Right at its end leaves it and the typing goes on as text after
// it, and undo takes the typing back before the equation. A click on an equation goes into it. What
// an input method chose (Chromium) and what is pasted is typed into it, and a clipboard that has only
// a picture leaves it as it is. Saved and opened again, .docx and .kdoc, the equation is there. The
// equation is read back from the engine; the caret from what is drawn over the pages.
// Case: regressions/issue-typing-goes-into-the-equation.
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { makeDocument, open, segments } from './harness.mjs'

const press = async (e, key, ms = 200) => {
  await e.page.keyboard.press(key)
  await e.wait(ms)
}
/** The body paragraph `index`: its text with each equation as `#`, and its equations in linear format. */
async function line(e, index = 0) {
  const paragraph = (await e.paragraph(index))?.paragraph
  const equations = (paragraph?.objects ?? []).filter((object) => object.kind === 'equation').map((object) => object.linear)
  return `${(paragraph?.text ?? '').replace(/\uFFFC/g, '#')} | ${equations.join(' ; ')}`
}
/** Waits until paragraph `index` is `want` (`line`), and asserts it. */
async function becomes(e, want, message, index = 0) {
  await e.until(async () => (await line(e, index)) === want, 30)
  assert.equal(await line(e, index), want, message)
}
/** Opens `name`, a new document of one paragraph `text`, as a person picks a file, the caret at its end. */
async function start(e, name = 'equation.docx', text = 'Area ') {
  await e.openFile(name, await makeDocument(name, (run) => run('text.insert', { text })))
  await e.setup('caret.docEnd')
  await e.kit.getByTestId('kit-canvas-surface').click({ position: { x: 5, y: 5 } })
  await e.setup('caret.docEnd')
  await e.until(async () => (await e.active()).startsWith('textarea'))
}
/** Insert › Equation, by hand. */
async function insert(e) {
  await e.kit.getByTestId('ribbon-tab-insert').click()
  await (await e.ribbon('doc-cmd-equation.insert')).click()
  await e.until(async () => (await e.details()).equation === true)
  assert.equal((await e.details()).equation, true, 'the caret is in the new equation')
}
/**
 * The caret, and how many pixels darker than the paper the canvas shows right of it (the box an empty equation shows),
 * read from one drawing. A font that comes late lays the line out again: the letters are drawn in their new widths
 * before the caret follows, so a letter's end may stand where the line before had none.
 */
const inkAtCaret = (e) =>
  e.frame().evaluate(() => {
    const caret = window.__caret?.cur
    if (!caret) return null
    const canvas = document.querySelector('[data-testid=kit-canvas-surface]')
    const d = window.devicePixelRatio || 1
    const { data } = canvas.getContext('2d').getImageData((caret.x + 4) * d, (caret.y - 4) * d, 60 * d, (caret.height + 8) * d)
    let dark = 0
    for (let at = 0; at < data.length; at += 4) if (data[at] < 235 && data[at + 3] > 0) dark += 1
    return { x: caret.x, y: caret.y, dark }
  })
/** The same once the line stands still: two reads a while apart agree. */
const inkAtRest = async (e) => {
  let last = null
  await e.until(async () => {
    const now = await inkAtCaret(e)
    const still = now !== null && JSON.stringify(now) === JSON.stringify(last)
    last = now
    return still
  }, 30, 300)
  return last?.dark ?? 0
}
/** About half of what the box draws (79), and several times what a letter’s end can. */
const BOX_INK = 40

const list = [
  ['typed', async (e) => {
    await start(e)
    const before = await inkAtRest(e)
    await insert(e)
    const box = await inkAtRest(e)
    console.log(`  ink right of the caret: ${before} before, ${box} with the empty equation's box`)
    assert(box >= before + BOX_INK, `the empty equation shows where to type: ${before} dark pixels before, ${box} after`)
    await e.page.keyboard.type('x^2', { delay: 40 })
    await becomes(e, 'Area # | x^2', 'what is typed is in the equation')
    const typedTo = await e.caretDrawn()
    await press(e, 'Space')
    await e.until(async () => (await e.caretDrawn())?.x !== typedTo.x)
    assert((await e.caretDrawn()).x < typedTo.x, 'the space built the power up: the caret moved back')
    await e.page.keyboard.type('+12', { delay: 40 })
    await becomes(e, 'Area # | x^2+12', 'typing goes on after the power')
    await press(e, 'Backspace')
    await becomes(e, 'Area # | x^2+1', 'Backspace takes the last character')
    await press(e, 'Home')
    // The first goes into the power, as Backspace does from behind one.
    await press(e, 'Delete')
    await press(e, 'Delete')
    await e.page.keyboard.type('y')
    await becomes(e, 'Area # | y^2+1', 'Home and Delete at its start')
    await press(e, 'End')
    await press(e, 'ArrowLeft')
    await e.page.keyboard.type('3')
    await becomes(e, 'Area # | y^2+31', 'an arrow moves inside it')
    await press(e, 'End')
    await press(e, 'ArrowRight')
    assert.equal((await e.details()).equation, false, 'Right at its end leaves it')
    await e.page.keyboard.type(' in total', { delay: 20 })
    await becomes(e, 'Area # in total | y^2+31', 'and typing goes on as text after it')
  }],
  ['undo', async (e) => {
    await start(e)
    await insert(e)
    await e.page.keyboard.type('a/b c', { delay: 40 })
    await becomes(e, 'Area # | a/bc', 'typed')
    await press(e, 'ControlOrMeta+z', 400)
    await becomes(e, 'Area # | ', 'the typing is taken back first')
    await press(e, 'ControlOrMeta+z', 400)
    await becomes(e, 'Area  | ', 'then the equation')
    await press(e, 'ControlOrMeta+Shift+z', 400)
    await press(e, 'ControlOrMeta+Shift+z', 400)
    await becomes(e, 'Area # | a/bc', 'and both come again')
  }],
  ['enter', async (e) => {
    await start(e)
    await insert(e)
    await e.page.keyboard.type('k=1', { delay: 40 })
    await press(e, 'Enter')
    await e.page.keyboard.type('After')
    await becomes(e, 'Area # | k=1', 'Enter ends the equation')
    await becomes(e, 'After | ', 'and starts a paragraph', 1)
  }],
  ['clicked', async (e) => {
    await start(e)
    await insert(e)
    await e.page.keyboard.type('a+b', { delay: 40 })
    await becomes(e, 'Area # | a+b', 'typed')
    // Drawn too: the caret stands still.
    let end = await e.caretDrawn()
    await e.until(async () => {
      const last = end
      await e.wait(200)
      end = await e.caretDrawn()
      return end.x === last.x
    }, 30)
    await press(e, 'ArrowRight')
    await e.page.keyboard.type(' is the sum.', { delay: 20 })
    await becomes(e, 'Area # is the sum. | a+b', 'an equation in a sentence')
    await e.page.mouse.click(end.x - 1, end.y + end.height / 2)
    await e.until(async () => (await e.details()).equation === true)
    assert.equal((await e.details()).equation, true, 'the click went into the equation')
    await e.page.keyboard.type('c')
    await becomes(e, 'Area # is the sum. | a+bc', 'and typing changes it there')
    // Later than the click before it, or the three together select the paragraph.
    await e.wait(900)
    await e.page.mouse.dblclick(end.x - 1, end.y + end.height / 2)
    await e.page.keyboard.type('2')
    await e.until(async () => (await line(e)).includes('2'))
    assert.match(await line(e), /^Area # is the sum\. \| a\+b(2c|c2)$/, 'a double click stays in it')
    await e.page.mouse.click(end.x + 60, end.y + end.height / 2)
    await e.wait(200)
    assert.equal((await e.details()).equation, false, 'a click beside it is in the text')
  }],
  ['pasted', async (e) => {
    if (e.which !== 'chromium') return
    await start(e)
    await insert(e)
    await e.page.keyboard.type('y=')
    await e.page.evaluate(() => navigator.clipboard.write([new ClipboardItem({ 'text/plain': new Blob(['m x+c'], { type: 'text/plain' }), 'text/html': new Blob(['<b>m x+c</b>'], { type: 'text/html' }) })]))
    await press(e, 'ControlOrMeta+v', 400)
    await becomes(e, 'Area # | y=m x+c', 'pasted text is typed into the equation')
    await e.page.evaluate(async () => {
      const canvas = Object.assign(document.createElement('canvas'), { width: 8, height: 8 })
      canvas.getContext('2d').fillRect(0, 0, 8, 8)
      const png = await new Promise((done) => canvas.toBlob(done, 'image/png'))
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })])
    })
    await press(e, 'ControlOrMeta+v', 800)
    assert.match(await line(e), /\| y=m x\+c$/, 'a picture leaves the equation as it is')
  }],
  ['composed', async (e) => {
    if (e.which !== 'chromium') return
    await start(e)
    await insert(e)
    const cdp = await e.page.context().newCDPSession(e.page)
    await cdp.send('Input.imeSetComposition', { text: 'ni', selectionStart: 2, selectionEnd: 2 })
    await e.wait(200)
    assert.equal(await line(e), 'Area # | ', 'while composing the document stays as it was')
    await cdp.send('Input.insertText', { text: '\u4f60' })
    await becomes(e, 'Area # | \u4f60', 'the chosen text is in the equation')
  }],
  ['saved', async (e) => {
    const engine = await import(new URL('../../public/engine/kition_doc_kit.js', import.meta.url).href)
    await engine.default({ module_or_path: await fs.readFile(new URL('../../public/engine/kition_doc_kit_bg.wasm', import.meta.url)) })
    for (const name of ['equation.docx', 'equation.kdoc']) {
      await start(e, name)
      await insert(e)
      await e.page.keyboard.type('x^2 +1', { delay: 40 })
      await press(e, 'ArrowRight')
      await e.page.keyboard.type(' m', { delay: 40 })
      await becomes(e, 'Area # m | x^2+1', name)
      const version = () => e.page.evaluate((file) => window.devHost.files.get(file)?.version ?? null, name)
      const before = await version()
      await press(e, 'ControlOrMeta+s')
      await e.until(async () => (await version()) !== before, 100)
      const bytes = await e.page.evaluate((file) => Array.from(new Uint8Array(window.devHost.files.get(file).bytes)), name)
      const saved = engine.DocDocument.open(name, Uint8Array.from(bytes))
      const { paragraph } = JSON.parse(saved.execute('file.paragraph', JSON.stringify({ path: [0] })))
      saved.free()
      assert.equal(paragraph.text, 'Area \uFFFC m', `${name}: the text around it`)
      assert.deepEqual(paragraph.objects.map((object) => object.linear), ['x^2+1'], `${name}: the equation is in the file`)
    }
  }],
]

await segments('equation', list, (which) => open({ which }))
