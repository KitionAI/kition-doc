// The first ten minutes: the 30 things someone used to a desktop word processor does first, one
// segment per thing, each done with a person's mouse and keys in the default Classic mode.
// Chromium drives an input method and the system clipboard; WebKit, which gives the test neither,
// checks the hidden field's place and copying inside the document instead.
// node tests/hand/first-ten-minutes.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { asCount, makeDocument, open, segments } from './harness.mjs'

const at = (path, off = 0) => ({ story: 'body', path, off })
/** Byte offset of character `ch` of `text`. */
const bytes = (text, ch) => Buffer.from([...text].slice(0, ch).join(''), 'utf8').length
const LONG = 'The harbour office opens at seven and the first ferry leaves at a quarter past. Tickets are sold at the green window, and anyone carrying a bicycle pays a little more.'
/** A 1×1 PNG, 160 × 100 pt once sized. */
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='

/** Setup (the agent's): `texts` as the body's paragraphs, no header or footer, the caret at the start, past the double click time. */
async function fresh(e, texts) {
  // The person's caret back in the body first (a segment may leave it in a header or a text box).
  await e.page.keyboard.press('Escape')
  await e.setup('caret.set', { pos: at([0]) })
  await e.until(async () => (await e.details()).story === 'body', 30)
  const commands = [
    { command: 'edit.selectAll', params: {} },
    { command: 'text.delete', params: {} },
    { command: 'header.remove', params: {} },
    { command: 'footer.remove', params: {} },
    // What is left is the sample's first paragraph, a Title: body text instead.
    { command: 'paragraph.style', params: { style: 'Normal' } },
    { command: 'format.clear', params: {} },
  ]
  texts.forEach((text, index) => {
    if (index) commands.push({ command: 'text.newParagraph', params: {} })
    if (text) commands.push({ command: 'text.insert', params: { text, raw: true } })
  })
  await e.agent(commands)
  await e.until(async () => JSON.stringify(await e.paragraphs()) === JSON.stringify(texts), 60)
  const got = await e.paragraphs()
  assert.equal(JSON.stringify(got), JSON.stringify(texts), `the setup text is in: ${JSON.stringify(got).slice(0, 300)}`)
  await e.setup('caret.set', { pos: at([0]) })
  await e.wait(700)
}
const words = (count) => Array.from({ length: count }, (_, index) => `Paragraph ${index + 1}: ${LONG}`)
const text = async (e, index) => (await e.paragraph(index))?.paragraph?.text ?? null
/** Where the selection runs (`path/off` of each end, in order) and its text. */
async function range(e) {
  const { anchor, focus, text: selected } = await e.selection()
  const [a, b] = [anchor, focus].sort((x, y) => x.path[0] - y.path[0] || x.off - y.off)
  return { from: `${a.path.join('.')}/${a.off}`, to: `${b.path.join('.')}/${b.off}`, text: selected }
}
/** `count` presses at `point` as one multi-click, apart from any press before. */
async function clicks(e, point, count = 1, options = {}) {
  await e.wait(600)
  await e.page.mouse.move(point.x, point.y)
  for (let index = 1; index <= count; index += 1) {
    await e.page.mouse.down({ clickCount: index, ...options })
    await e.page.mouse.up({ clickCount: index, ...options })
  }
  await e.wait(250)
}
/** A drag by the person's mouse in steps; `hold` runs before letting go. */
async function drag(e, from, to, { steps = 8, hold = async () => undefined } = {}) {
  await e.page.mouse.move(from.x, from.y)
  await e.page.mouse.down()
  for (let step = 1; step <= steps; step += 1) {
    await e.page.mouse.move(from.x + ((to.x - from.x) * step) / steps, from.y + ((to.y - from.y) * step) / steps)
    await e.wait(15)
  }
  await e.wait(250)
  await hold()
  await e.page.mouse.up()
  await e.wait(300)
}
const press = async (e, key, ms = 200) => {
  await e.page.keyboard.press(key)
  await e.wait(ms)
}
/** Undoes until `check` holds (at most `times`). */
async function undoUntil(e, check, times = 6) {
  for (let index = 0; index < times && !(await check()); index += 1) await press(e, 'ControlOrMeta+z', 300)
  assert(await check(), 'undone')
}
const shown = (locator) => locator.isVisible().catch(() => false)
const activeTab = (e) => e.frame().evaluate(() => document.querySelector('[data-testid^=ribbon-tab-][aria-selected=true]')?.dataset.testid?.replace('ribbon-tab-', '') ?? null)
const isMac = (e) => e.frame().evaluate(() => /Mac/.test(navigator.platform))
/** Puts `text` (and `html`, or a PNG) on the system clipboard as another application would (Chromium). */
const outside = (e, { text = null, html = null, png = null }) =>
  e.page.evaluate(async ([text, html, png]) => {
    const items = {}
    if (text != null) items['text/plain'] = new Blob([text], { type: 'text/plain' })
    if (html != null) items['text/html'] = new Blob([html], { type: 'text/html' })
    if (png != null) items['image/png'] = new Blob([Uint8Array.from(atob(png), (c) => c.charCodeAt(0))], { type: 'image/png' })
    await navigator.clipboard.write([new ClipboardItem(items)])
  }, [text, html, png])
/** Bold at character `ch` of paragraph `index`. */
async function boldAt(e, index, ch) {
  let start = 0
  for (const run of (await e.paragraph(index)).paragraph.runs ?? []) {
    const end = start + (run.len ?? 0)
    if (ch >= start && ch < end) return run.props?.bold === true
    start = end
  }
  return false
}
/** Setup: a 3 × 3 table A1..C3 between "Before" and "After" (block 1). */
async function table(e) {
  await fresh(e, ['Before', 'After'])
  const commands = [{ command: 'select.range', params: { anchor: at([1]), focus: at([1]) } }, { command: 'table.insert', params: { rows: 3, cols: 3 } }]
  for (let r = 0; r < 3; r += 1) {
    for (let c = 0; c < 3; c += 1) {
      commands.push({ command: 'select.range', params: { anchor: at([1, r, c, 0]), focus: at([1, r, c, 0]) } })
      commands.push({ command: 'text.insert', params: { text: `${'ABC'[c]}${r + 1}`, raw: true } })
    }
  }
  await e.agent(commands)
  await e.until(async () => (await cell(e, 2, 2)) === 'C3')
  await e.setup('caret.docStart')
  await e.wait(600)
}
const cell = async (e, r, c, block = 1) => (await e.ask('file.paragraph', { path: [block, r, c, 0] }))?.paragraph?.text ?? null
const tableOf = async (e, block = 1) => ((await e.ask('file.inspect', { text: true })).blocks ?? [])[block]
/** The selected picture's box on the screen. */
async function pictureBox(e) {
  let picture = null
  await e.until(async () => (picture = (await e.details()).picture) != null, 40)
  assert(picture, 'a picture is selected')
  const a = await e.toScreen(picture.x, picture.y)
  const b = await e.toScreen(picture.x + picture.width, picture.y + picture.height)
  return { x0: a.x, y0: a.y, x1: b.x, y1: b.y, cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2 }
}
const pictureOf = async (e, index) => {
  const o = (await e.paragraph(index))?.paragraph?.objects?.[0]
  return o ? { w: o.w, h: o.h, wrap: o.float?.wrap ?? 'inline', x: o.float?.x ?? null } : null
}
/** Setup: a picture (160 × 100 pt) inline after "Picture: " in paragraph 1, the caret elsewhere; the person then clicks it. */
async function picture(e) {
  await fresh(e, ['A first paragraph.', 'Picture: ', `The third paragraph. ${LONG}`, LONG])
  await e.setup('caret.set', { pos: at([1], 9) })
  await e.setup('image.insert', { data: PNG })
  await e.setup('select.range', { anchor: at([1], 9), focus: at([1], 12) })
  await e.setup('image.size', { width: 160, height: 100, lockAspect: false })
  const box = await pictureBox(e)
  await e.setup('caret.set', { pos: at([0]) })
  await e.until(async () => (await e.details()).picture == null)
  await clicks(e, { x: box.cx, y: box.cy })
  return pictureBox(e)
}

const list = [
  ['open-a-docx', async (e) => {
    // A .docx picked in the host (dev.html's file input; Kition Desktop's Open is the host's).
    const file = await makeDocument('notes.docx', (run) => {
      run('text.insert', { text: 'Opened from the disk.' })
      run('text.newParagraph')
      run('text.insert', { text: 'Its second paragraph.' })
    })
    await e.openFile('notes.docx', file)
    assert(await e.until(async () => (await e.paragraphs())[0] === 'Opened from the disk.'), `the file's text is shown: ${JSON.stringify(await e.paragraphs())}`)
    const first = (await e.details()).pages[0].area
    const view = await e.view()
    assert(view.y <= first.y + 1, `the first page's top is in view (${view.y} vs ${first.y})`)
    // The keyboard is the text's at once (no click first).
    await e.page.keyboard.type('Now ')
    assert(await e.until(async () => (await text(e, 0)) === 'Now Opened from the disk.'), `the first key goes in at the start: ${await text(e, 0)}`)
    await undoUntil(e, async () => (await text(e, 0)) === 'Opened from the disk.')
  }],
  ['page-scroll-zoom', async (e) => {
    await fresh(e, words(30))
    assert(await e.until(async () => /of [2-9]/.test(await e.kit.getByTestId('doc-status').textContent())), 'the status bar says the page and how many')
    const zoom = await e.zoom()
    const box = await e.surface()
    const before = await e.view()
    await e.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await e.page.mouse.wheel(0, 300)
    await e.until(async () => (await e.view()).y > before.y + 100)
    assert((await e.view()).y > before.y + 100, 'the wheel scrolls')
    assert.equal(await e.zoom(), zoom, 'without zooming')
    // Ctrl+wheel: 10 points a notch; the status bar's + and −: 10 more or less.
    await e.kit.getByTestId('kit-zoom-menu').click()
    await e.kit.getByTestId('kit-zoom-menu-100').click()
    await e.until(async () => (await e.zoom()) === 100)
    await e.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await e.page.keyboard.down('Control')
    await e.page.mouse.wheel(0, -100)
    await e.page.keyboard.up('Control')
    assert(await e.until(async () => (await e.zoom()) === 110), `Ctrl+wheel: 110% (${await e.zoom()})`)
    await e.kit.getByTestId('doc-zoom-in').click()
    assert(await e.until(async () => (await e.zoom()) === 120), '+: 120%')
    await e.kit.getByTestId('doc-zoom-out').click()
    await e.kit.getByTestId('doc-zoom-out').click()
    assert(await e.until(async () => (await e.zoom()) === 100), '− twice: 100%')
  }],
  ['click-and-type', async (e) => {
    await fresh(e, ['Short line.', LONG])
    const point = await e.textPoint(1, 4)
    await e.setup('caret.docEnd')
    await e.wait(400)
    await clicks(e, point)
    assert(await e.until(async () => (await range(e)).from === `1/${bytes(LONG, 4)}`), `the click puts the caret at that character: ${JSON.stringify(await range(e))}`)
    await e.page.keyboard.type('Q')
    assert(await e.until(async () => (await text(e, 1)) === `The Qharbour${LONG.slice(11)}`), 'typing goes in there')
    // Right of a short line: the end of that line.
    const end = await e.textPoint(0, 11)
    await clicks(e, { x: end.x + 200, y: end.y })
    assert(await e.until(async () => (await range(e)).from === '0/11'), `right of the line: its end (${JSON.stringify(await range(e))})`)
    await undoUntil(e, async () => (await text(e, 1)) === LONG)
  }],
  ['input-method', async (e) => {
    await fresh(e, ['输入法在这里。', LONG])
    const point = await e.textPoint(0, 3)
    await clicks(e, point)
    const caret = await e.caretDrawn()
    const sink = await e.kit.locator('textarea.kui-text-sink').boundingBox()
    assert(sink && Math.abs(sink.x - caret.x) <= 8 && Math.abs(sink.y - caret.y) <= 8, `the input method's field is at the caret, so its candidates open by it (${JSON.stringify(sink)} vs ${JSON.stringify(caret)})`)
    if (e.which === 'chromium') {
      const cdp = await e.page.context().newCDPSession(e.page)
      await cdp.send('Input.imeSetComposition', { text: 'ni hao', selectionStart: 6, selectionEnd: 6 })
      let lines = []
      await e.until(async () => (lines = await e.underDrawn()).length > 0, 40)
      assert(lines.length > 0, 'what is composed shows in the text, underlined')
      assert(Math.abs(Math.min(...lines.map((line) => line.x0)) - caret.x) < 4, 'at the caret')
      assert.equal(await text(e, 0), '输入法在这里。', 'the document is as it was while composing')
      await cdp.send('Input.insertText', { text: '你好' })
      assert(await e.until(async () => (await text(e, 0)) === '输入法你好在这里。'), `the commit goes in at the caret: ${await text(e, 0)}`)
      await press(e, 'ControlOrMeta+z', 400)
      assert(await e.until(async () => (await text(e, 0)) === '输入法在这里。'), 'one undo step')
    } else {
      await e.page.keyboard.insertText('你好')
      assert(await e.until(async () => (await text(e, 0)) === '输入法你好在这里。'), 'a commit goes in at the caret')
      await undoUntil(e, async () => (await text(e, 0)) === '输入法在这里。')
    }
  }],
  ['double-and-triple-click', async (e) => {
    const chinese = '我们一起去公园散步的时候很开心。'
    await fresh(e, ['Alpha bravo charlie delta.', chinese, LONG, 'After.'])
    await clicks(e, await e.textPoint(0, 8), 2)
    assert(await e.until(async () => (await range(e)).text === 'bravo '), `two clicks: the word and its space (${(await range(e)).text})`)
    const a = await e.textPoint(1, 5)
    const b = await e.textPoint(1, 6)
    await clicks(e, { x: (a.x + b.x) / 2, y: a.y }, 2)
    assert(await e.until(async () => (await range(e)).text === '公园'), `two clicks in Chinese: the word 公园 (${(await range(e)).text})`)
    await clicks(e, await e.textPoint(2, 20), 3)
    assert(await e.until(async () => (await range(e)).to === '3/0'), `three clicks: the paragraph and its mark (${JSON.stringify(await range(e))})`)
    assert.equal((await range(e)).from, '2/0')
  }],
  ['drag-to-the-edge', async (e) => {
    await fresh(e, words(40))
    await e.kit.getByTestId('kit-zoom-menu').click()
    await e.kit.getByTestId('kit-zoom-menu-100').click()
    await e.until(async () => (await e.zoom()) === 100)
    const start = await e.textPoint(1, 3)
    const box = await e.surface()
    const before = await e.view()
    await e.wait(600)
    await drag(e, start, { x: start.x, y: box.y + box.height + 20 }, { hold: () => e.wait(2000) })
    const after = await e.view()
    assert(after.y > before.y + 300, `held past the edge, the view scrolled (${before.y} → ${after.y})`)
    const { anchor, focus } = await e.selection()
    assert(Math.max(anchor.path[0], focus.path[0]) > 15, `the selection reaches text that was out of view (paragraph ${Math.max(anchor.path[0], focus.path[0]) + 1})`)
    assert.equal(await e.zoom(), 100, 'the zoom stays')
  }],
  ['shift-click-and-shift-arrows', async (e) => {
    await fresh(e, ['Alpha bravo charlie delta.', LONG])
    const target = await e.textPoint(1, 3)
    await clicks(e, await e.textPoint(0, 6))
    await e.page.keyboard.down('Shift')
    await e.page.mouse.click(target.x, target.y)
    await e.page.keyboard.up('Shift')
    await e.wait(250)
    assert(await e.until(async () => (await range(e)).from === '0/6' && (await range(e)).to === `1/3`), `Shift+click extends from the caret (${JSON.stringify(await range(e))})`)
    await e.setup('caret.set', { pos: at([0], 6) })
    for (let index = 0; index < 5; index += 1) await press(e, 'Shift+ArrowRight', 60)
    assert(await e.until(async () => (await range(e)).text === 'bravo'), `Shift+→ five times: bravo (${(await range(e)).text})`)
    await press(e, 'Shift+ArrowLeft', 100)
    assert(await e.until(async () => (await range(e)).text === 'brav'), 'Shift+← takes one back, the start stays')
  }],
  ['selection-bar', async (e) => {
    await fresh(e, words(4))
    const line = await e.textPoint(1, 0)
    const pageArea = (await e.details()).pages[0].area
    const margin = { x: (await e.toScreen(pageArea.x + 20, 0)).x, y: line.y }
    await clicks(e, margin)
    assert(await e.until(async () => (await range(e)).from === '1/0' && (await range(e)).text.length > 20 && !(await range(e)).text.includes('\n')), `a click in the left margin selects that line (${JSON.stringify(await range(e))})`)
    await clicks(e, margin, 2)
    assert(await e.until(async () => (await range(e)).to === '2/0'), 'two clicks: the paragraph')
    await clicks(e, margin, 3)
    assert(await e.until(async () => (await range(e)).from === '0/0' && (await range(e)).to.startsWith('3/')), 'three clicks: everything')
    assert.match(await e.cursor(), /url\(/, 'the pointer is the selection bar\'s arrow')
  }],
  ['arrows-home-end', async (e) => {
    await fresh(e, [`${LONG} ${LONG}`, 'Short.'])
    const mac = await isMac(e)
    await clicks(e, await e.textPoint(0, 30))
    const x = (await e.caretRect()).x
    await press(e, 'ArrowDown')
    await press(e, 'ArrowDown')
    await press(e, 'ArrowUp')
    assert(await e.until(async () => Math.abs((await e.caretRect()).x - x) < 6), '↓ ↓ ↑ keeps the place across')
    await press(e, 'End')
    const end = await e.selection()
    await press(e, 'Home')
    const home = await e.selection()
    assert(end.focus.off > home.focus.off && home.focus.off > 0, 'Home and End go to this line\'s ends (not the paragraph\'s)')
    // A Mac: Cmd+← / → the line's ends, Option+← / → a word. Elsewhere Ctrl+← / → a word.
    if (mac) {
      await press(e, 'End')
      await press(e, 'Meta+ArrowLeft')
      assert.equal((await e.selection()).focus.off, home.focus.off, 'Cmd+← to the line\'s start')
      await press(e, 'Meta+ArrowRight')
      assert.equal((await e.selection()).focus.off, end.focus.off, 'Cmd+→ to its end')
    }
    await e.setup('caret.set', { pos: at([0]) })
    await press(e, mac ? 'Alt+ArrowRight' : 'Control+ArrowRight')
    assert(await e.until(async () => (await e.selection()).focus.off === 4), `${mac ? 'Option' : 'Ctrl'}+→ a word: after "The " (${(await e.selection()).focus.off})`)
  }],
  ['page-down', async (e) => {
    await fresh(e, words(40))
    await e.kit.getByTestId('kit-zoom-menu').click()
    await e.kit.getByTestId('kit-zoom-menu-100').click()
    await e.until(async () => (await e.zoom()) === 100)
    await clicks(e, await e.textPoint(1, 12))
    const before = await e.caretRect()
    const view = await e.view()
    const box = await e.surface()
    await press(e, 'PageDown', 400)
    const after = await e.caretRect()
    const screen = box.height / view.zoom
    assert(after.top - before.top > screen * 0.6 && after.top - before.top < screen * 1.3, `the caret goes about a screen down (${after.top - before.top} of ${screen} pt), not to the next page's top`)
    assert(Math.abs(after.x - before.x) < 30, 'keeping its place across')
    assert(await e.until(() => e.caretInView(), 30), 'and the view follows it')
    assert.equal(await e.zoom(), 100, 'the zoom stays')
    await press(e, 'PageUp', 400)
    assert(Math.abs((await e.caretRect()).top - before.top) < 30, 'PageUp comes back')
  }],
  ['delete-and-join', async (e) => {
    await fresh(e, ['First half', 'second half.'])
    await clicks(e, await e.textPoint(1, 0))
    await press(e, 'Backspace')
    assert(await e.until(async () => (await e.paragraphs())[0] === 'First halfsecond half.'), 'Backspace at a paragraph\'s start joins it to the one before')
    await press(e, 'Delete')
    assert(await e.until(async () => (await e.paragraphs())[0] === 'First halfecond half.'), 'Delete takes the character after')
    await press(e, 'Backspace')
    assert(await e.until(async () => (await e.paragraphs())[0] === 'First halecond half.'), 'Backspace the one before')
    await undoUntil(e, async () => (await e.paragraphs()).length === 2)
  }],
  ['undo-a-little-at-a-time', async (e) => {
    await fresh(e, [''])
    // One run of typing is one step, however long, and a pause inside it does not cut it. A move of
    // the caret ends a run.
    await e.page.keyboard.type('Alpha bravo', { delay: 20 })
    await e.until(async () => (await text(e, 0)) === 'Alpha bravo')
    await e.wait(1800)
    await e.page.keyboard.type(' x', { delay: 20 })
    await e.until(async () => (await text(e, 0)) === 'Alpha bravo x')
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await text(e, 0)) === ''), `a pause does not cut a run: one undo takes "Alpha bravo x" (${await text(e, 0)})`)
    await press(e, 'ControlOrMeta+Shift+z', 400)
    await e.until(async () => (await text(e, 0)) === 'Alpha bravo x')
    await press(e, 'ArrowLeft')
    await press(e, 'ArrowRight')
    await e.page.keyboard.type(' charlie', { delay: 20 })
    await e.until(async () => (await text(e, 0)) === 'Alpha bravo x charlie')
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await text(e, 0)) === 'Alpha bravo x'), `after an arrow key, one undo takes back the new run only (${await text(e, 0)})`)
    await press(e, 'ControlOrMeta+Shift+z', 400)
    assert(await e.until(async () => (await text(e, 0)) === 'Alpha bravo x charlie'), 'Cmd+Shift+Z redoes it')
    await press(e, 'ControlOrMeta+y', 400)
    await press(e, 'ControlOrMeta+z', 400)
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await text(e, 0)) === ''), `and the next undo the run before (${await text(e, 0)})`)
  }],
  ['bold-italic-underline', async (e) => {
    await fresh(e, ['Alpha bravo charlie.'])
    await clicks(e, await e.textPoint(0, 8), 2)
    await e.until(async () => (await range(e)).text === 'bravo ')
    await press(e, 'ControlOrMeta+b')
    await press(e, 'ControlOrMeta+i')
    await press(e, 'ControlOrMeta+u')
    assert(await e.until(async () => {
      const state = (await e.read('format.state'))?.effective
      return state?.bold && state?.italic && state?.underline
    }), `Cmd+B, I, U on the selection (${JSON.stringify(await e.read('format.state'))})`)
    assert.equal((await range(e)).text, 'bravo ', 'the selection stays')
    // Nothing selected: Cmd+B is for what is typed next.
    await e.setup('caret.docEnd')
    await press(e, 'ControlOrMeta+b')
    await e.page.keyboard.type('Z')
    await e.until(async () => (await text(e, 0)).endsWith('Z'))
    assert(await boldAt(e, 0, 20), 'the letter typed after Cmd+B is bold')
    assert(!(await boldAt(e, 0, 18)), 'the text before it is not')
  }],
  ['font-size-colour', async (e) => {
    await fresh(e, ['Alpha bravo charlie.'])
    await clicks(e, await e.textPoint(0, 8), 2)
    await e.until(async () => (await range(e)).text === 'bravo ')
    const font = e.kit.getByTestId('doc-font')
    await font.click()
    await e.page.keyboard.press('ControlOrMeta+a')
    await e.page.keyboard.type('宋体')
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontFamilyEastAsian === '宋体'), 'a Chinese font typed in the Font box')
    const size = e.kit.getByTestId('doc-size')
    await size.click()
    await e.page.keyboard.press('ControlOrMeta+a')
    await e.page.keyboard.type('小四')
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 12), `a Chinese size typed in the Size box: 小四 is 12 pt (${(await e.read('format.state'))?.effective?.fontSize})`)
    await e.until(async () => (await e.active()) === 'textarea.kui-text-sink')
    await (await e.ribbon('doc-font-color')).click()
    const swatch = e.kit.locator('.kui-popover [data-color], .kui-popover button[title]').nth(5)
    assert(await e.until(() => shown(swatch), 30), 'the ribbon\'s Font Color menu has its colours')
    await swatch.click()
    assert(await e.until(async () => Boolean((await e.read('format.state'))?.effective?.color)), `a colour chosen (${(await e.read('format.state'))?.effective?.color})`)
    assert.equal((await range(e)).text, 'bravo ', 'the selection stays')
    assert(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink'), 'and the keyboard is the text\'s')
  }],
  ['centre-spacing-first-line', async (e) => {
    await fresh(e, [LONG, LONG])
    await clicks(e, await e.textPoint(0, 10))
    await press(e, 'ControlOrMeta+e')
    assert(await e.until(async () => (await e.paragraph(0)).resolved?.align === 'center'), 'Cmd+E centres')
    assert.equal(await (await e.ribbon('doc-cmd-format.alignCenter')).getAttribute('aria-pressed'), 'true', 'and the ribbon shows Center pressed')
    // Paragraph… (Option+Cmd+M): line spacing, and a first line indent of 2 characters.
    await press(e, 'ControlOrMeta+Alt+KeyM', 400)
    await e.until(() => shown(e.kit.getByTestId('doc-paragraph-dialog')), 40)
    await e.kit.getByTestId('doc-paragraph-dialog-special').selectOption('firstLine')
    await e.kit.getByTestId('doc-paragraph-dialog-by-unit').selectOption('char')
    await e.kit.getByTestId('doc-paragraph-dialog-by').fill('2')
    await e.kit.getByTestId('doc-paragraph-dialog-rule').selectOption('multiple')
    await e.kit.getByTestId('doc-paragraph-dialog-at').fill('1.5')
    await e.kit.getByTestId('doc-paragraph-dialog-ok').click()
    assert(await e.until(async () => (await e.paragraph(0)).resolved?.indentFirst === 24), `2 characters of 12 pt: 24 pt (${(await e.paragraph(0)).resolved?.indentFirst})`)
    assert(Math.abs((await e.paragraph(0)).resolved.lineSpacing.value - 1.5) < 0.01, `1.5 lines (${JSON.stringify((await e.paragraph(0)).resolved.lineSpacing)})`)
    // Tab at the start of a paragraph: its first line indents, no tab goes in.
    await clicks(e, await e.textPoint(1, 0))
    await press(e, 'Tab')
    assert(await e.until(async () => ((await e.paragraph(1)).resolved?.indentFirst ?? 0) > 0), 'Tab at the start indents the first line')
    assert.equal(await text(e, 1), LONG, 'and puts no tab in the text')
  }],
  ['heading', async (e) => {
    await fresh(e, ['Make me a heading', LONG])
    await clicks(e, await e.textPoint(0, 3))
    await e.kit.getByTestId('ribbon-tab-home').click()
    await (await e.ribbon('doc-style-Heading1')).click()
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.paragraphStyleName === 'Heading 1'), 'the Styles gallery\'s Heading 1, the whole paragraph')
    assert(await e.until(async () => (await e.kit.locator('.kui-drop-panel').count()) === 0, 30), 'no Styles panel is left open')
    // Enter at the heading's end: the next paragraph is body text.
    await e.setup('caret.set', { pos: at([0], 17) })
    await press(e, 'End')
    await press(e, 'Enter')
    await e.page.keyboard.type('Body')
    await e.until(async () => (await text(e, 1)) === 'Body')
    assert.equal((await e.paragraph(1)).paragraph.props?.style ?? 'Normal', 'Normal', 'Enter after a heading: Normal')
    // Cmd+Option+2.
    await press(e, 'ControlOrMeta+Alt+2')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.paragraphStyleName === 'Heading 2'), 'Cmd+Option+2: Heading 2')
  }],
  ['lists', async (e) => {
    await fresh(e, [''])
    await (await e.ribbon('doc-bullets')).click()
    await e.kit.locator('.kui-popover').getByRole('menuitem').first().click()
    assert(await e.until(async () => Boolean((await e.paragraph(0)).paragraph.props?.numbering)), 'the ribbon\'s Bullets make a list')
    await e.until(async () => (await e.active()) === 'textarea.kui-text-sink')
    await e.page.keyboard.type('One')
    await e.until(async () => (await text(e, 0)) === 'One')
    await press(e, 'Enter')
    await e.page.keyboard.type('Two')
    await press(e, 'Home')
    await press(e, 'Tab')
    assert(await e.until(async () => (await e.paragraph(1)).paragraph.props?.numbering?.level === 1), `Tab at an item's start demotes it (${JSON.stringify((await e.paragraph(1)).paragraph.props)})`)
    await press(e, 'Shift+Tab')
    await press(e, 'End')
    await press(e, 'Enter')
    await press(e, 'Enter')
    assert(await e.until(async () => !(await e.paragraph(2)).paragraph.props?.numbering), 'Enter on an empty item ends the list')
    // "1. " starts a numbered list; one undo takes the numbering back, the typing stays.
    await e.page.keyboard.type('1. First')
    assert(await e.until(async () => (await text(e, 2)) === 'First' && Boolean((await e.paragraph(2)).paragraph.props?.numbering)), `"1. " numbers the paragraph (${await text(e, 2)})`)
  }],
  ['chinese-numbering', async (e) => {
    await fresh(e, ['第一项', '第二项'])
    await clicks(e, await e.textPoint(0, 1))
    await (await e.ribbon('doc-numbering')).click()
    const item = e.kit.getByText('一、 二、 三、')
    assert(await e.until(() => shown(item)), 'the Numbering menu has 一、二、三、')
    await item.click()
    const level = async () => (await e.read('list.get').catch(() => null))?.levels?.[0] ?? null
    assert(await e.until(async () => (await level())?.format === 'chineseCounting'), `numbered in Chinese (${JSON.stringify(await level())})`)
    assert.equal((await level()).text, '%1、')
  }],
  ['paste-then-text-only', async (e) => {
    await fresh(e, ['Paste here: ', 'Bold source.'])
    if (e.which === 'chromium') await outside(e, { text: 'From the web', html: '<p><b>From</b> the web</p>' })
    else {
      // WebKit gives the test no clipboard: a bold word copied inside the document instead.
      await e.setup('select.range', { anchor: at([1]), focus: at([1], 4) })
      await e.setup('format.bold', {})
      await e.wait(300)
      await press(e, 'ControlOrMeta+c')
    }
    const word = e.which === 'chromium' ? 'From the web' : 'Bold'
    await clicks(e, await e.textPoint(0, 12))
    await press(e, 'ControlOrMeta+v', 400)
    assert(await e.until(async () => (await text(e, 0)) === `Paste here: ${word}`), `pasted (${await text(e, 0)})`)
    assert(await boldAt(e, 0, 13), 'with its bold (Cmd+V keeps the source formatting)')
    const button = e.kit.getByTestId('doc-paste-options')
    assert(await e.until(() => shown(button), 40), 'the paste options button shows')
    await button.click()
    await e.kit.getByTestId('doc-paste-options-text').click()
    assert(await e.until(async () => !(await boldAt(e, 0, 13))), 'Keep Text Only drops the formatting')
    assert.equal(await text(e, 0), `Paste here: ${word}`, 'the same text')
  }],
  ['drag-a-sentence', async (e) => {
    await fresh(e, ['Alpha bravo charlie delta.', 'Second paragraph.'])
    await clicks(e, await e.textPoint(0, 8), 2)
    await e.until(async () => (await range(e)).text === 'bravo ')
    const on = await e.textPoint(0, 8)
    const end = await e.textPoint(1, 17)
    await e.setup('select.range', { anchor: at([0], 6), focus: at([0], 12) })
    await e.wait(600)
    let bar = null
    await drag(e, on, end, { hold: async () => e.until(async () => (bar = await e.dashedDrawn()) !== null, 30) })
    assert(bar, 'a dashed bar shows where it lands')
    assert(await e.until(async () => (await e.paragraphs())[1] === 'Second paragraph.bravo '), `the words moved (${JSON.stringify(await e.paragraphs())})`)
    assert.equal((await e.paragraphs())[0], 'Alpha charlie delta.')
    assert.equal((await range(e)).text, 'bravo ', 'and stay selected')
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await e.paragraphs())[0] === 'Alpha bravo charlie delta.'), 'one undo puts them back')
  }],
  ['format-painter', async (e) => {
    await fresh(e, ['Alpha bravo charlie delta echo.'])
    await e.setup('select.range', { anchor: at([0]), focus: at([0], 5) })
    await e.setup('format.bold', {})
    await e.setup('caret.set', { pos: at([0], 2) })
    await e.wait(300)
    // The Format Painter on the Home tab: one click paints once, pressed while held.
    await e.kit.getByTestId('ribbon-tab-home').click()
    const painter = await e.ribbon('doc-cmd-edit.formatPainter')
    await painter.click()
    assert(await e.until(async () => (await painter.getAttribute('aria-pressed')) === 'true', 30), 'pressed while held')
    await clicks(e, await e.textPoint(0, 14), 2)
    assert(await e.until(async () => await boldAt(e, 0, 14), 30), 'one click on the painter, one selection painted')
    await clicks(e, await e.textPoint(0, 22), 2)
    assert(!(await boldAt(e, 0, 22)), 'and it lets go after one')
    // Double-clicked, it paints until Escape.
    await e.setup('caret.set', { pos: at([0], 2) })
    await e.wait(300)
    await painter.dblclick()
    assert(await e.until(async () => (await painter.getAttribute('aria-pressed')) === 'true', 30), 'held')
    await clicks(e, await e.textPoint(0, 22), 2)
    assert(await e.until(async () => await boldAt(e, 0, 22), 30), 'held: the first selection painted')
    await clicks(e, await e.textPoint(0, 27), 2)
    assert(await e.until(async () => await boldAt(e, 0, 27), 30), 'and the second')
    await press(e, 'Escape')
    assert(await e.until(async () => (await painter.getAttribute('aria-pressed')) !== 'true', 30), 'Escape puts it down')
  }],
  ['table-from-the-grid', async (e) => {
    await fresh(e, ['Above the table.', ''])
    await clicks(e, await e.textPoint(1, 0))
    await e.kit.getByTestId('ribbon-tab-insert').click()
    await (await e.ribbon('doc-table')).click()
    const grid = e.kit.getByTestId('kui-table-3x3')
    assert(await e.until(() => shown(grid), 30), 'the ribbon\'s table grid shows its cells')
    await grid.click()
    assert(await e.until(async () => (await tableOf(e))?.type === 'table'), 'a 3 × 3 table')
    assert.deepEqual([(await tableOf(e)).rows, (await tableOf(e)).cols], [3, 3])
    for (const [index, word] of ['A1', 'B1', 'C1', 'A2', 'B2', 'C2', 'A3', 'B3', 'C3'].entries()) {
      await e.page.keyboard.type(word)
      if (index < 8) await press(e, 'Tab', 120)
    }
    assert(await e.until(async () => (await cell(e, 2, 2)) === 'C3'), `Tab fills cell after cell (${await cell(e, 2, 2)})`)
    await press(e, 'Tab', 400)
    assert(await e.until(async () => (await tableOf(e)).rows === 4), 'Tab in the last cell adds a row')
    // Shift+Tab goes back a cell; Tab into a filled cell selects its content. Shift+Tab
    // could select too: here it puts the caret at the cell's start (the agent declarations pin it).
    await press(e, 'Shift+Tab', 300)
    assert(await e.until(async () => (await e.selection()).focus.path.slice(1, 3).join(',') === '2,2'), 'Shift+Tab: back in C3')
    await press(e, 'Shift+Tab', 300)
    await press(e, 'Tab', 300)
    assert(await e.until(async () => (await e.selection()).text === 'C3'), `Tab into a filled cell selects its text (${(await e.selection()).text})`)
  }],
  ['drag-a-column-line-merge', async (e) => {
    await table(e)
    const before = (await tableOf(e)).cols
    const width = async () => {
      const a = (await e.pathPoint([1, 0, 0, 0], 0)) && (await e.caretRect()).x
      const b = (await e.pathPoint([1, 0, 1, 0], 0)) && (await e.caretRect()).x
      return b - a
    }
    const w0 = await width()
    await e.pathPoint([1, 0, 1, 0], 0)
    const caret = await e.caretRect()
    const line = await e.toScreen(caret.x - 5.4, caret.top + caret.height / 2)
    await e.setup('caret.docStart')
    await e.wait(600)
    await e.page.mouse.move(line.x + 30, line.y)
    await e.page.mouse.move(line.x + 1, line.y)
    assert(await e.until(async () => (await e.cursor()) === 'col-resize', 30), `over the column line the pointer is ⟺ (${await e.cursor()})`)
    await drag(e, { x: line.x + 1, y: line.y }, { x: line.x + 61, y: line.y })
    assert(await e.until(async () => (await width()) > w0 + 25), 'the first column is wider')
    // Two cells by a drag, merged from Table Layout.
    await e.setup('caret.docStart')
    await e.wait(600)
    await drag(e, await e.pathPoint([1, 2, 0, 0], 1), await e.pathPoint([1, 2, 1, 0], 1))
    assert(await e.until(async () => (await e.details()).cells?.count === 2), `two cells selected (${JSON.stringify((await e.details()).cells)})`)
    await e.kit.getByTestId('ribbon-tab-tableLayout').click()
    await e.kit.getByTestId('doc-cmd-table.merge').first().click()
    assert(await e.until(async () => ((await tableOf(e)).cells?.[2] ?? []).length < before), `the two are one cell (${JSON.stringify((await tableOf(e)).cells)})`)
  }],
  ['select-a-row-add-a-row', async (e) => {
    await table(e)
    const a2 = await e.pathPoint([1, 1, 0, 0], 1)
    await e.setup('caret.docStart')
    await e.wait(600)
    await clicks(e, { x: a2.x - 40, y: a2.y })
    assert(await e.until(async () => (await e.details()).cells?.whole === 'rows'), 'a click left of the row selects it')
    await press(e, 'Backspace')
    assert(await e.until(async () => (await cell(e, 1, 2)) === ''), 'Backspace empties the row')
    assert.equal((await tableOf(e)).rows, 3, 'the row stays')
    // A row more, from the right-click menu.
    const c1 = await e.pathPoint([1, 0, 2, 0], 1)
    await e.setup('caret.docStart')
    await e.wait(400)
    await e.page.mouse.click(c1.x, c1.y, { button: 'right' })
    const insert = e.kit.getByTestId('doc-menu-table-insert')
    assert(await e.until(() => shown(insert), 30), 'the cell\'s right-click menu has Insert')
    await insert.hover()
    const below = e.kit.getByRole('menuitem', { name: 'Insert Rows Below', exact: true })
    await e.until(() => shown(below), 30)
    await below.click()
    assert(await e.until(async () => (await tableOf(e)).rows === 4), 'Insert Rows Below adds a row')
  }],
  ['picture-corner', async (e) => {
    let box
    if (e.which === 'chromium') {
      // A picture from another application, pasted.
      await fresh(e, ['A first paragraph.', 'Picture: ', LONG])
      await outside(e, { png: PNG })
      await clicks(e, await e.textPoint(1, 9))
      await press(e, 'ControlOrMeta+v', 500)
      assert(await e.until(async () => (await pictureOf(e, 1)) != null, 40), 'a pasted picture goes in at the caret')
      await e.setup('select.range', { anchor: at([1], 9), focus: at([1], 12) })
      await e.setup('image.size', { width: 160, height: 100, lockAspect: false })
      const placed = await pictureBox(e)
      await e.setup('caret.set', { pos: at([0]) })
      await e.until(async () => (await e.details()).picture == null)
      await clicks(e, { x: placed.cx, y: placed.cy })
      box = await pictureBox(e)
    } else box = await picture(e)
    await drag(e, { x: box.x1, y: box.y1 }, { x: box.x1 - 50, y: box.y1 - 20 })
    let after = null
    await e.until(async () => (after = await pictureOf(e, 1))?.w < 159, 40)
    assert(after && after.w < 159, `the corner made it smaller (${JSON.stringify(after)})`)
    assert(Math.abs(after.w / after.h - 1.6) < 0.01, `keeping its ratio (${after.w} × ${after.h})`)
    assert.equal(after.wrap, 'inline', 'still in the text')
  }],
  ['wrap-and-move-the-picture', async (e) => {
    let box = await picture(e)
    const button = e.kit.getByTestId('doc-layout-options')
    assert(await e.until(() => shown(button), 30), 'Layout Options beside the selected picture')
    await button.click()
    await e.kit.getByTestId('doc-layout-wrap-square').click()
    assert(await e.until(async () => (await pictureOf(e, 1))?.wrap === 'square', 40), 'Square: the text wraps round it')
    box = await pictureBox(e)
    const x = (await pictureOf(e, 1)).x
    await drag(e, { x: box.cx, y: box.cy }, { x: box.cx + 150, y: box.cy })
    assert(await e.until(async () => ((await pictureOf(e, 1))?.x ?? x) > (x ?? 0) + 60, 40), `dragged to the right (${x} → ${(await pictureOf(e, 1))?.x})`)
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await pictureOf(e, 1))?.x === x, 40), 'one undo takes the move back')
  }],
  ['draw-a-box-and-write-in-it', async (e) => {
    await fresh(e, ['A paragraph above.', LONG])
    // A shape drawn on the page with a drag (the Office kits' shared drawing controls).
    await e.kit.getByTestId('ribbon-tab-insert').click()
    await (await e.ribbon('doc-drawing-shapes')).click()
    await e.kit.getByTestId('doc-drawing-shape-ellipse').click()
    const area = (await e.details()).pages[0].area
    const from = await e.toScreen(area.x + 200, area.y + 200)
    const to = await e.toScreen(area.x + 360, area.y + 290)
    await drag(e, from, to)
    const shapes = async () => (await e.ask('drawing.describe')).objects ?? []
    assert(await e.until(async () => (await shapes()).length === 1, 40), 'the shape is drawn where it was dragged')
    const frame = (await shapes())[0].frame
    assert(Math.abs(frame.w - 160) < 4 && Math.abs(frame.h - 90) < 4, `its size is the drag's (${JSON.stringify(frame)})`)
    // A text box takes typing once clicked into.
    await e.setup('caret.set', { pos: at([1]) })
    await e.setup('textBox.insert', { text: 'Boxed', width: 200, height: 80 })
    await e.until(async () => (await e.details()).story === 'textBox')
    const rect = await e.caretRect()
    const inside = await e.toScreen(rect.x + 10, rect.top + rect.height / 2)
    await e.setup('caret.set', { pos: at([0]) })
    await e.until(async () => (await e.details()).story === 'body')
    await clicks(e, inside)
    assert(await e.until(async () => (await e.details()).story === 'textBox'), 'a click on the box\'s text goes in')
    await press(e, 'End')
    await e.page.keyboard.type(' words')
    const { focus } = await e.read('file.selection')
    assert(await e.until(async () => (await e.read('file.paragraph', { path: focus.path, story: focus.story }))?.paragraph?.text === 'Boxed words'), 'typing goes into the box')
  }],
  ['header-and-page-number', async (e) => {
    await fresh(e, ['Body text.', LONG])
    const area = (await e.details()).pages[0].area
    const header = await e.toScreen(area.x + 140, area.y + 40)
    await e.wait(600)
    await e.page.mouse.dblclick(header.x, header.y)
    assert(await e.until(async () => (await e.details()).story === 'headerFooter'), 'a double click on the top margin opens the header')
    assert(await e.until(async () => (await activeTab(e)) === 'headerFooter'), 'the Header & Footer tab shows')
    await e.page.keyboard.type('Report header')
    const { focus } = await e.read('file.selection')
    assert(await e.until(async () => (await e.read('file.paragraph', { path: focus.path, story: focus.story }))?.paragraph?.text === 'Report header'), 'typing goes into the header')
    // A page number from Insert's ribbon.
    await e.kit.getByTestId('ribbon-tab-insert').click()
    await (await e.ribbon('doc-page-number')).click()
    await e.kit.getByRole('menuitem', { name: 'Bottom of Page', exact: true }).click()
    const footers = async () => (await e.ask('file.inspect', { text: true })).sections?.[0]?.props?.footers?.default
    assert(await e.until(async () => (await footers()) != null, 40), 'a footer with the page number')
    // A double click on the body comes back.
    const body = await e.toScreen(area.x + 200, area.y + area.height / 2 - 200)
    await e.wait(600)
    await e.page.mouse.dblclick(body.x, body.y)
    assert(await e.until(async () => (await e.details()).story === 'body'), 'a double click on the body leaves the header')
  }],
  ['find-replace-all', async (e) => {
    await fresh(e, ['one cat, two cats.', 'A cat again.', 'No dog here.'])
    await press(e, 'ControlOrMeta+f', 300)
    assert(await e.until(() => shown(e.kit.getByTestId('doc-find-bar-input')), 30), 'Cmd+F opens the find bar')
    await e.page.keyboard.type('cat')
    assert(await e.until(async () => asCount(await e.kit.getByTestId('doc-find-bar-count').textContent()) === '1/3'), `three found (${await e.kit.getByTestId('doc-find-bar-count').textContent()})`)
    assert(await e.until(async () => (await range(e)).from === '0/4'), `the first one after the caret is selected (${JSON.stringify(await range(e))})`)
    await press(e, 'Enter', 300)
    assert(await e.until(async () => (await range(e)).from === '0/13'), `Enter: the next one (${JSON.stringify(await range(e))})`)
    await press(e, 'Escape', 300)
    await press(e, 'Control+h', 300)
    const replace = e.kit.getByTestId('doc-find-bar-replace-input')
    assert(await e.until(() => shown(replace), 30), 'Ctrl+H: Replace')
    await replace.fill('dog')
    await e.kit.getByTestId('doc-find-bar-replace-all').click()
    assert(await e.until(async () => (await e.paragraphs()).join('|') === 'one dog, two dogs.|A dog again.|No dog here.'), `Replace All (${(await e.paragraphs()).join('|')})`)
    await press(e, 'Escape', 300)
    await press(e, 'ControlOrMeta+z', 400)
    assert(await e.until(async () => (await e.paragraphs()).join('|') === 'one cat, two cats.|A cat again.|No dog here.'), 'one undo takes them all back')
  }],
  ['save-export-pdf', async (e) => {
    await fresh(e, ['Saved by Cmd+S.'])
    // The file the editor has open: the one the host's status names, of those it keeps.
    const name = await e.page.evaluate(() => {
      const status = document.getElementById('status')?.textContent ?? ''
      const files = [...window.devHost.files.keys()].filter((file) => file.endsWith('.docx'))
      return files.find((file) => status.includes(file)) ?? files[0]
    })
    const before = await e.page.evaluate((file) => window.devHost.files.get(file)?.version, name)
    await press(e, 'ControlOrMeta+s', 400)
    assert(await e.until(async () => (await e.page.evaluate((file) => window.devHost.files.get(file)?.version, name)) !== before, 60), 'Cmd+S saves through the host')
    // File › Export › PDF: every page.
    await e.kit.getByTestId('ribbon-tab-File').click()
    await e.kit.getByTestId('doc-file-export-menu').hover()
    await e.kit.getByTestId('doc-file-export-pdf').click()
    await e.until(() => e.kit.getByTestId('doc-export-dialog').isVisible(), 30)
    await e.kit.getByTestId('doc-export-dialog-format-pdf').click()
    await e.kit.getByTestId('doc-export-dialog-scope-all').click()
    await e.kit.getByTestId('doc-export-dialog-export').click()
    const pdf = name.replace(/\.docx$/, '.pdf')
    const head = () => e.page.evaluate((file) => {
      const found = window.devHost.files.get(file)
      return found ? String.fromCharCode(...new Uint8Array(found.bytes).slice(0, 5)) : null
    }, pdf)
    assert(await e.until(async () => (await head()) === '%PDF-', 100), `File › Export PDF writes ${pdf}`)
  }],
]

await segments('first-ten-minutes', list, (which) => open({ which }))
