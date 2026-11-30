// The counted task ("完整任务"): what someone used to a desktop word processor does first, from an
// empty document, in the default Single line mode, counted action by action (a key or shortcut, a
// click, a drag, or a run of typed text is one action; setup and reads are not). No click to start,
// the row's Bullets and the row's table grid: at most 50 actions (47 is the reference count) and
// never stuck, and the saved .docx holds what was done. Its two-page variant writes past the first
// page's foot, scrolls away and types, finds a word back on the first page, and saves: never stuck,
// the zoom the same all along. Each segment prints its count ("ACTIONS n STUCK n by part {...}").
// node tests/hand/timed-task.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { makeDocument, open, segments } from './harness.mjs'

/** The saved .docx `name` as the engine reads it back in Node: the body's blocks and paragraphs. */
async function reopen(bytes, name) {
  const engine = await import(new URL('../../public/engine/kition_doc_kit.js', import.meta.url).href)
  await engine.default({ module_or_path: await fs.readFile(new URL('../../public/engine/kition_doc_kit_bg.wasm', import.meta.url)) })
  const doc = engine.DocDocument.open(name, bytes)
  const read = (command, params = {}) => JSON.parse(doc.execute(command, JSON.stringify(params)))
  const blocks = read('file.inspect', { text: true }).blocks ?? []
  const paragraph = (index) => read('file.paragraph', { path: [index] })
  return { blocks, paragraph, free: () => doc.free() }
}
/** The bytes of the host's file `name` once its version is past `version`; null if it never is. */
async function savedBytes(e, name, version) {
  const ok = await e.until(async () => (await e.page.evaluate((file) => window.devHost.files.get(file)?.version ?? null, name)) !== version, 100)
  if (!ok) return null
  return Buffer.from(await e.page.evaluate((file) => Array.from(new Uint8Array(window.devHost.files.get(file).bytes)), name))
}
const version = (e, name) => e.page.evaluate((file) => window.devHost.files.get(file)?.version ?? null, name)

/** The counter: actions by part, and the times the person was stuck (what they did had no result). */
function counter() {
  const state = { actions: 0, stuck: [], parts: {}, part: 'start' }
  return {
    state,
    part: (name) => {
      state.part = name
    },
    act: (n = 1) => {
      state.actions += n
      state.parts[state.part] = (state.parts[state.part] ?? 0) + n
    },
    stuck: (why) => state.stuck.push(`${state.part}: ${why}`),
    report: (title) => console.log(`${title} ACTIONS ${state.actions} STUCK ${state.stuck.length} by part ${JSON.stringify(state.parts)}${state.stuck.length ? ` stuck at ${state.stuck.join(' | ')}` : ''}`),
  }
}

/** Opens a new, empty document `name` the way a person picks a file (the host's file input). */
async function emptyDocument(e, name) {
  await e.openFile(name, await makeDocument(name, () => undefined))
  await e.wait(800)
}

const list = [
  ['one-page', async (e) => {
    const c = counter()
    const { page, kit } = e
    await emptyDocument(e, 'task.docx')
    const type = async (text) => {
      await page.keyboard.type(text, { delay: 15 })
      c.act()
    }
    const press = async (key) => {
      await page.keyboard.press(key)
      await e.wait(150)
      c.act()
    }
    const click = async (at, count = 1) => {
      await e.wait(600)
      await page.mouse.move(at.x, at.y)
      for (let index = 1; index <= count; index += 1) {
        await page.mouse.down({ clickCount: index })
        await page.mouse.up({ clickCount: index })
      }
      await e.wait(250)
      c.act()
    }
    const button = async (locator) => {
      await locator.click()
      await e.wait(250)
      c.act()
    }

    c.part('title and paragraphs')
    // Straight away, no click first (the caret is at the start, the keyboard there).
    await type('Trip report')
    if (!(await e.until(async () => (await e.paragraphs())[0] === 'Trip report', 40))) c.stuck(`typed the title right after opening: ${JSON.stringify(await e.paragraphs())} (keyboard on ${await e.active()})`)
    await press('Enter')
    const lines = ['We left on Monday and came back on Friday.', 'The weather was fine most of the week.', 'Costs stayed under the budget we had agreed.']
    for (const line of lines) {
      await type(line)
      await press('Enter')
    }
    await e.until(async () => (await e.paragraphs()).length === 5)
    assert.deepEqual(await e.paragraphs(), ['Trip report', ...lines, ''], 'a title and three paragraphs')

    c.part('heading')
    // A click in the title, the Styles panel on the row, Heading 1.
    await click(await e.textPoint(0, 3))
    await button(kit.getByTestId('kui-line-group-Styles'))
    const heading = kit.getByTestId('doc-style-Heading1')
    if (!(await e.until(() => heading.isVisible(), 30))) c.stuck('the Styles panel showed no Heading 1')
    await button(heading)
    if (!(await e.until(async () => (await e.read('format.state'))?.styleName === 'Heading 1', 30))) c.stuck(`Styles › Heading 1 gave ${(await e.read('format.state'))?.styleName}`)
    if (!(await e.until(async () => (await kit.locator('.kui-drop-panel').count()) === 0, 20))) {
      c.stuck('the Styles panel stayed open')
      await press('Escape')
    }

    c.part('bold')
    await click(await e.textPoint(1, 13), 2)
    if (!(await e.until(async () => (await e.selection()).text?.startsWith('Monday'), 30))) c.stuck(`a double click selected ${JSON.stringify((await e.selection()).text)}`)
    await press('ControlOrMeta+b')
    if (!(await e.until(async () => (await e.read('format.state'))?.bold === true, 30))) c.stuck('Cmd+B made nothing bold')

    c.part('list')
    await click(await e.textPoint(4, 0))
    await button(kit.locator('.kui-line-inline').getByTestId('doc-bullets'))
    const bullet = kit.locator('.kui-popover').getByRole('menuitem').first()
    if (!(await e.until(() => bullet.isVisible(), 30))) c.stuck('the row\'s Bullets menu showed no bullet')
    else await button(bullet)
    if (!(await e.until(async () => Boolean((await e.paragraph(4)).paragraph.props?.numbering), 30))) c.stuck('no list was made')
    for (const item of ['Train tickets', 'Two hotel nights', 'Museum passes']) {
      await type(item)
      await press('Enter')
    }
    // Enter on the empty item leaves the list.
    await press('Enter')
    await e.until(async () => (await e.paragraphs()).length >= 8)
    if ((await e.paragraph(7)).paragraph.props?.numbering) c.stuck('Enter on the empty item did not leave the list')

    c.part('table')
    await button(kit.getByTestId('ribbon-tab-insert'))
    await button(kit.locator('.kui-line-inline').getByTestId('doc-table'))
    const grid = kit.getByTestId('kui-table-3x3')
    if (!(await e.until(() => grid.isVisible(), 30))) c.stuck('the row\'s table grid was empty')
    else await button(grid)
    const tableAt = async () => ((await e.ask('file.inspect', { text: true })).blocks ?? []).findIndex((block) => block.type === 'table')
    if (!(await e.until(async () => (await tableAt()) >= 0, 30))) c.stuck('no table was inserted')
    const cells = ['Item', 'Qty', 'Cost', 'Train', '2', '180', 'Hotel', '2', '240']
    for (const [index, text] of cells.entries()) {
      await type(text)
      if (index < cells.length - 1) await press('Tab')
    }
    const t = await tableAt()
    const cell = async (r, k) => (await e.ask('file.paragraph', { path: [t, r, k, 0] }))?.paragraph?.text
    if (!(await e.until(async () => (await cell(2, 2)) === '240', 40))) c.stuck(`the table did not fill as typed: ${await cell(2, 2)}`)

    c.part('undo')
    // Twice: each typed cell is one step, a Tab none.
    await press('ControlOrMeta+z')
    if (!(await e.until(async () => (await cell(2, 2)) === '', 30))) c.stuck(`the first undo left the last cell ${JSON.stringify(await cell(2, 2))}`)
    await press('ControlOrMeta+z')
    if (!(await e.until(async () => (await cell(2, 1)) === '', 30))) c.stuck(`the second undo left the cell before ${JSON.stringify(await cell(2, 1))}`)

    c.part('save')
    const before = await version(e, 'task.docx')
    await press('ControlOrMeta+s')
    const bytes = await savedBytes(e, 'task.docx', before)
    if (!bytes) c.stuck('Cmd+S did not reach the host')

    c.report('timed-task one-page')
    assert.deepEqual(c.state.stuck, [], 'never stuck')
    assert(c.state.actions <= 50, `at most 50 actions: ${c.state.actions}`)
    // The saved file.
    const saved = await reopen(bytes, 'task.docx')
    try {
      const paragraphs = saved.blocks.filter((block) => block.type === 'paragraph')
      assert.equal(saved.blocks[0].text, 'Trip report')
      assert.equal(saved.blocks[0].style, 'Heading1', 'the title is Heading 1')
      assert.equal(saved.blocks[1].text, lines[0])
      // The double click took "Monday " with its space: that is what is bold.
      assert.deepEqual(saved.blocks[1].runs, [{ start: 11, end: 18, props: { bold: true } }], `"Monday " is bold, and only it: ${JSON.stringify(saved.blocks[1].runs)}`)
      const items = paragraphs.filter((block) => block.list)
      assert.deepEqual(items.map((block) => block.text), ['Train tickets', 'Two hotel nights', 'Museum passes'], 'three items in a list')
      assert.equal(new Set(items.map((block) => block.list.num)).size, 1, 'one list')
      const table = saved.blocks.find((block) => block.type === 'table')
      assert(table, 'a table')
      assert.deepEqual([table.rows, table.cols], [3, 3], '3 × 3')
      assert.deepEqual(table.cells, [['Item', 'Qty', 'Cost'], ['Train', '2', '180'], ['Hotel', '', '']], 'filled, less the two undone cells')
    } finally {
      saved.free()
    }
  }],
  ['two-pages', async (e) => {
    const c = counter()
    const { page } = e
    await emptyDocument(e, 'long-task.docx')
    const zoom = await e.zoom()
    const zoomStays = async () => {
      if ((await e.zoom()) !== zoom) c.stuck(`the zoom went from ${zoom}% to ${await e.zoom()}%`)
    }
    const type = async (text) => {
      await page.keyboard.type(text)
      c.act()
    }
    const press = async (key) => {
      await page.keyboard.press(key)
      await e.wait(150)
      c.act()
    }
    const SENTENCE = 'The office opens at seven and the first ferry leaves at a quarter past, so the morning crew sets out the tickets, the timetables and the bicycles before the doors open.'

    c.part('write past the page')
    await type('Long report')
    await press('Enter')
    let count = 1
    const written = []
    // Paragraph after paragraph until two more are on the second page: the caret stays in view.
    for (let extra = 0; extra < 2 && count < 40; ) {
      const text = `${count === 1 ? 'At the harbour. ' : `Part ${count}. `}${SENTENCE}`
      await type(text)
      await press('Enter')
      written.push(text)
      count += 1
      await e.until(async () => (await e.paragraphs()).length === count + 1, 60)
      if (!(await e.until(() => e.caretInView(), 30))) c.stuck(`after paragraph ${count - 1} the caret is out of view`)
      await zoomStays()
      if ((await e.details()).page >= 1) extra += 1
    }
    assert((await e.details()).page >= 1, 'the caret is on the second page')

    c.part('scroll away and type')
    const box = await e.surface()
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await page.mouse.wheel(0, -100000)
    await e.wait(400)
    c.act()
    assert(!(await e.caretInView()), 'the wheel took the view to the top, away from the caret')
    await type('Closing words.')
    if (!(await e.until(async () => (await e.paragraphs()).at(-1) === 'Closing words.', 40))) c.stuck('the typing did not arrive')
    if (!(await e.until(() => e.caretInView(), 30))) c.stuck('the view did not come back to the caret')
    await zoomStays()

    c.part('find on page 1')
    await press('ControlOrMeta+f')
    if (!(await e.until(() => e.kit.getByTestId('doc-find-text').isVisible(), 30))) c.stuck('Cmd+F showed no find bar')
    await type('harbour')
    if (!(await e.until(async () => (await e.selection()).text === 'harbour', 40))) c.stuck(`the match is not selected: ${JSON.stringify((await e.selection()).text)}`)
    if (!(await e.until(async () => (await e.details()).page === 0 && (await e.caretInView()), 30))) c.stuck('the view did not go to the match on page 1')
    await zoomStays()
    await press('Escape')
    // The match stays selected, the keyboard the text's.
    if (!(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink', 30))) c.stuck(`after Escape the keyboard is on ${await e.active()}`)
    assert.equal((await e.selection()).text, 'harbour', 'the match stays selected')
    await type('port')
    if (!(await e.until(async () => (await e.paragraphs())[1]?.startsWith('At the port.'), 30))) c.stuck('typing did not replace the match')

    c.part('save')
    const before = await version(e, 'long-task.docx')
    await press('ControlOrMeta+s')
    const bytes = await savedBytes(e, 'long-task.docx', before)
    if (!bytes) c.stuck('Cmd+S did not reach the host')
    await zoomStays()

    c.report('timed-task two-pages')
    assert.deepEqual(c.state.stuck, [], 'never stuck')
    assert.equal(await e.zoom(), zoom, 'the zoom is as it opened')
    const pages = (await e.details()).pages.length
    assert(pages >= 2, `two pages (${pages})`)
    const saved = await reopen(bytes, 'long-task.docx')
    try {
      const texts = saved.blocks.map((block) => block.text)
      assert.equal(texts[0], 'Long report')
      assert.equal(texts[1], written[0].replace('harbour', 'port'), 'the found word replaced')
      assert.deepEqual(texts.slice(2, written.length + 1), written.slice(1), 'every paragraph typed')
      assert.equal(texts.at(-1), 'Closing words.', 'the words typed after the scroll, at the caret')
    } finally {
      saved.free()
    }
  }],
]

await segments('timed-task', list, (which) => open({ which }))
