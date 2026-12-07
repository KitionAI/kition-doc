// What floats over the pages by hand: after a paste the paste options button sits at the foot of
// what was pasted; Keep Text Only there pastes it again without its bold, and two undos take the
// change and then the paste back; the next key puts the button away. A double click on a word
// brings the floating toolbar up about 11 px above its line, centred where the pointer let go; its
// Bold makes the word bold while the text keeps the keyboard and the selection; a key, a pointer
// gone away put it away; text selected with the keys brings none.
// node tests/hand/floating.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { open, segments } from './harness.mjs'

const FIRST = 'Alpha bravo charlie delta.'
const SECOND = 'Echo foxtrot golf hotel.'

/** Setup: two paragraphs of the person's own text. */
async function twoParagraphs(e) {
  await e.agent([
    { command: 'edit.selectAll', params: {} },
    { command: 'text.delete', params: {} },
    { command: 'text.insert', params: { text: FIRST } },
    { command: 'text.newParagraph', params: {} },
    { command: 'text.insert', params: { text: SECOND } },
  ])
  await e.until(async () => (await e.paragraphs()).join('\n') === `${FIRST}\n${SECOND}`)
  // Setup moves the caret: wait for its drawing to settle before the person's first press.
  await e.setup('caret.docStart')
  await e.wait(300)
}
const button = (e) => e.kit.getByTestId('doc-paste-options')
const bar = (e) => e.kit.getByTestId('doc-mini')
const shown = (locator) => locator.isVisible().catch(() => false)
/** Whether the character at byte `from` of body paragraph `index` is bold (its run's). */
const boldAt = async (e, index, from) => {
  const runs = (await e.paragraph(index))?.paragraph?.runs ?? []
  let at = 0
  for (const run of runs) {
    if (from >= at && from < at + run.len) return run.props?.bold === true
    at += run.len
  }
  return false
}
/** Presses `count` times at `at` as a person does (one multi-click), apart from any press before. */
async function clicks(e, at, count) {
  await e.wait(600)
  await e.page.mouse.move(at.x, at.y)
  for (let index = 1; index <= count; index += 1) {
    await e.page.mouse.down({ clickCount: index })
    await e.page.mouse.up({ clickCount: index })
  }
}
/** "bravo" made bold and copied with the person's keys; the caret at the end of the second paragraph. */
async function copyBoldBravo(e) {
  await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 6 } })
  await e.wait(200)
  await e.page.keyboard.down('Shift')
  for (let index = 0; index < 5; index += 1) await e.page.keyboard.press('ArrowRight')
  await e.page.keyboard.up('Shift')
  await e.until(async () => (await e.selection()).text === 'bravo')
  await e.page.keyboard.press('ControlOrMeta+b')
  await e.until(async () => (await e.read('format.state'))?.effective?.bold === true)
  await e.page.keyboard.press('ControlOrMeta+c')
  await e.wait(300)
  await e.setup('caret.set', { pos: { story: 'body', path: [1], off: Buffer.byteLength(SECOND) } })
  await e.wait(300)
}

const list = [
  ['paste-options', async (e) => {
    await twoParagraphs(e)
    await copyBoldBravo(e)
    assert(!(await shown(button(e))), 'no button before a paste')
    await e.page.keyboard.press('ControlOrMeta+v')
    await e.until(async () => (await e.paragraphs())[1] === `${SECOND}bravo`)
    assert.equal((await e.paragraphs())[1], `${SECOND}bravo`, 'Cmd+V pastes the word')
    assert(await boldAt(e, 1, SECOND.length), 'bold, as it came')
    assert(await e.until(() => shown(button(e)), 40), 'the paste options button shows after the paste')
    // At the foot of what was pasted, to its right: the caret after it.
    const caret = await e.caretRect()
    const foot = await e.toScreen(caret.x, caret.top + caret.height)
    const box = await button(e).boundingBox()
    assert(box && Math.abs(box.x - foot.x) < 8 && box.y >= foot.y - 2 && box.y < foot.y + 10, `the button is at the pasted text's foot (${JSON.stringify(box)} vs ${JSON.stringify(foot)})`)
    await button(e).click()
    const rows = ['keep', 'merge', 'text', 'special']
    for (const row of rows) assert(await e.until(() => shown(e.kit.getByTestId(`doc-paste-options-${row}`)), 30), `its menu has ${row}`)
    assert.equal(await e.kit.getByTestId('doc-paste-options-keep').getAttribute('aria-checked'), 'true', 'the way it was pasted is checked')
    await e.kit.getByTestId('doc-paste-options-text').click()
    await e.until(async () => !(await boldAt(e, 1, SECOND.length)))
    assert.equal((await e.paragraphs())[1], `${SECOND}bravo`, 'Keep Text Only pastes the same word in its place')
    assert(!(await boldAt(e, 1, SECOND.length)), 'without its bold')
    assert(await e.until(() => shown(button(e)), 30), 'the button is still there')
    await e.until(async () => (await e.active()) === 'textarea.kui-text-sink')
    assert.equal(await e.active(), 'textarea.kui-text-sink', 'the keyboard is the text\'s again')
    await button(e).click()
    await e.until(() => shown(e.kit.getByTestId('doc-paste-options-text')), 30)
    assert.equal(await e.kit.getByTestId('doc-paste-options-text').getAttribute('aria-checked'), 'true', 'now Keep Text Only is checked')
    await e.page.keyboard.press('Escape')
    await e.wait(200)
    // Two steps: the first undo gives the bold paste back, the second takes it out.
    await e.until(async () => (await e.active()) === 'textarea.kui-text-sink')
    await e.page.keyboard.press('ControlOrMeta+z')
    await e.until(async () => await boldAt(e, 1, SECOND.length))
    assert.equal((await e.paragraphs())[1], `${SECOND}bravo`)
    assert(await boldAt(e, 1, SECOND.length), 'the first undo gives the first paste back')
    await e.page.keyboard.press('ControlOrMeta+z')
    await e.until(async () => (await e.paragraphs())[1] === SECOND)
    assert.equal((await e.paragraphs())[1], SECOND, 'the second takes the paste out')
    assert(!(await shown(button(e))), 'and the button is gone')
  }],
  ['paste-options-go-away', async (e) => {
    await twoParagraphs(e)
    await copyBoldBravo(e)
    await e.page.keyboard.press('ControlOrMeta+v')
    assert(await e.until(() => shown(button(e)), 40), 'the button after a paste')
    await e.page.keyboard.press('ArrowLeft')
    assert(await e.until(async () => !(await shown(button(e))), 30), 'a key that moves the caret puts it away')
    await e.page.keyboard.press('ArrowRight')
    await e.wait(400)
    assert(!(await shown(button(e))), 'for good, even with the caret back after the paste')
    await e.page.keyboard.press('ControlOrMeta+v')
    assert(await e.until(() => shown(button(e)), 40))
    await e.page.keyboard.type('x')
    assert(await e.until(async () => !(await shown(button(e))), 30), 'typing puts it away')
    await e.page.keyboard.press('ControlOrMeta+v')
    assert(await e.until(() => shown(button(e)), 40))
    await e.page.keyboard.press('Escape')
    assert(await e.until(async () => !(await shown(button(e))), 30), 'Escape puts it away')
  }],
  ['mini-double-click-bold', async (e) => {
    await twoParagraphs(e)
    const word = await e.textPoint(0, 8)
    await e.setup('caret.docStart')
    await e.wait(300)
    await clicks(e, word, 2)
    assert(await e.until(() => shown(bar(e)), 40), 'a double click on a word brings the floating toolbar up')
    assert.equal((await e.selection()).text.trim(), 'bravo')
    // About 11 px above the word's line, centred where the pointer let go.
    const caret = await e.caretRect()
    const line = await e.toScreen(caret.x, caret.top)
    const box = await bar(e).boundingBox()
    assert(box && Math.abs(box.y + box.height - (line.y - 11)) <= 3, `11 px above the line (${JSON.stringify(box)} vs line at ${line.y})`)
    assert(Math.abs(box.x + box.width / 2 - word.x) <= 3, `centred on the press (${box.x + box.width / 2} vs ${word.x})`)
    for (const id of ['copy', 'paste', 'font', 'size', 'increaseFontSize', 'decreaseFontSize', 'cut', 'formatPainter', 'bold', 'italic', 'underline', 'highlight', 'color', 'spacing', 'align']) {
      assert(await shown(e.kit.getByTestId(`doc-mini-${id}`)), `the bar has ${id}`)
    }
    await e.kit.getByTestId('doc-mini-bold').click()
    await e.until(async () => (await e.read('format.state'))?.effective?.bold === true)
    assert(await boldAt(e, 0, 6), 'Bold on the bar makes the word bold')
    assert.equal((await e.selection()).text.trim(), 'bravo', 'the word is still selected')
    assert.equal(await e.active(), 'textarea.kui-text-sink', 'the text keeps the keyboard')
    assert(await shown(bar(e)), 'the bar stays up')
    await e.page.keyboard.type('X')
    await e.until(async () => !(await e.paragraphs())[0].includes('bravo'))
    assert((await e.paragraphs())[0].startsWith('Alpha X'), `the key types over the word: ${(await e.paragraphs())[0]}`)
    assert(await e.until(async () => !(await shown(bar(e))), 30), 'typing puts the bar away')
  }],
  ['mini-drag-keys-away', async (e) => {
    await twoParagraphs(e)
    const from = await e.textPoint(1, 0)
    const to = await e.textPoint(1, 12)
    await e.setup('caret.docStart')
    await e.wait(600)
    // A drag through "Echo foxtrot".
    await e.page.mouse.move(from.x, from.y)
    await e.page.mouse.down()
    for (let step = 1; step <= 6; step += 1) await e.page.mouse.move(from.x + ((to.x - from.x) * step) / 6, from.y)
    assert(!(await shown(bar(e))), 'no bar while the drag goes on')
    await e.page.mouse.up()
    assert(await e.until(() => shown(bar(e)), 40), 'a drag let go brings the bar up')
    assert.equal((await e.selection()).text, 'Echo foxtrot')
    // Font Size on the bar: the list, then a size.
    await e.kit.getByTestId('doc-mini-size-arrow').click()
    await e.kit.getByTestId('doc-size-item-20').click()
    await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 20)
    assert.equal((await e.read('format.state'))?.effective?.fontSize, 20, 'the size from the bar')
    assert.equal((await e.selection()).text, 'Echo foxtrot', 'still selected')
    // The pointer gone far from it.
    const box = await bar(e).boundingBox()
    await e.page.mouse.move(box.x + box.width / 2, box.y + box.height + 60)
    await e.wait(200)
    assert(await shown(bar(e)), 'the bar stays while the pointer is near')
    await e.page.mouse.move(box.x + box.width / 2, box.y + box.height + 260, { steps: 4 })
    assert(await e.until(async () => !(await shown(bar(e))), 30), 'the pointer gone away puts it away')
    // A key that moves puts it away; the keys' selections bring none.
    await clicks(e, await e.textPoint(1, 6), 2)
    assert(await e.until(() => shown(bar(e)), 40))
    await e.page.keyboard.press('Shift+ArrowRight')
    assert(await e.until(async () => !(await shown(bar(e))), 30), 'Shift+→ puts it away')
    await e.page.keyboard.press('Shift+ArrowRight')
    await e.wait(600)
    assert(!(await shown(bar(e))), 'text selected with the keys brings no bar')
    // A click elsewhere: no bar, the selection gone.
    await clicks(e, await e.textPoint(0, 2), 1)
    await e.wait(600)
    assert(!(await shown(bar(e))), 'a click brings none')
  }],
]

await segments('floating', list, (which) => open({ which }))
