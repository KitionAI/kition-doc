// Moving in and out of the text flows by hand: a double click on the page's top margin
// opens the header with the caret there, typing goes into it and the ribbon shows Header & Footer;
// Escape and a single click on the body stay; a double click on the body comes back with the caret
// where it was double-clicked and the tab it came from; with text in the header a double click
// goes in again; a single click on the footer area goes to the footer; a click on a text box's
// text goes into it; Cmd+click on a link has the host open it, the pointer a hand with Cmd held.
// node tests/hand/stories.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { open, segments } from './harness.mjs'

/** Setup (the agent's): three paragraphs, no header or footer, the person's caret at the start. */
async function document(e) {
  await e.agent([
    { command: 'edit.selectAll', params: {} },
    { command: 'text.delete', params: {} },
    { command: 'header.remove', params: {} },
    { command: 'footer.remove', params: {} },
    { command: 'text.insert', params: { text: 'The first paragraph of the stage 5B test.' } },
    { command: 'text.newParagraph', params: {} },
    { command: 'text.insert', params: { text: 'The second paragraph, where the caret comes back.' } },
    { command: 'text.newParagraph', params: {} },
    { command: 'text.insert', params: { text: 'The third paragraph of text.' } },
  ])
  await e.until(async () => (await e.paragraphs()).length === 3)
  await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
  await e.until(async () => (await e.details()).story === 'body')
  // Past the double click time: the last segment's clicks at the same place are not counted on.
  await e.wait(700)
}

/** The middle of the first page's header area and of its footer area, on the screen (40 points from the page's edge). */
async function areas(e) {
  const area = (await e.details()).pages?.[0]?.area
  assert(area, 'the first page is on the canvas')
  return { header: await e.toScreen(area.x + 140, area.y + 40), footer: await e.toScreen(area.x + 140, area.y + area.height - 40) }
}

const story = async (e) => (await e.details()).story
/** The text of the paragraph the person's caret is in (any story). */
async function storyText(e) {
  const { focus } = await e.read('file.selection')
  return (await e.read('file.paragraph', { path: focus.path, story: focus.story }))?.paragraph?.text ?? ''
}
const activeTab = (e) => e.frame().evaluate(() => document.querySelector('[data-testid^=ribbon-tab-][aria-selected=true]')?.dataset.testid?.replace('ribbon-tab-', '') ?? null)

/** A double click by the person's mouse on the header area: into the header. */
async function intoHeader(e) {
  const { header } = await areas(e)
  await e.page.mouse.dblclick(header.x, header.y)
  assert(await e.until(async () => (await story(e)) === 'headerFooter'), `in the header: ${await story(e)}`)
}

const list = [
  ['double-click-header', async (e) => {
    await document(e)
    await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
    const tab = await activeTab(e)
    await intoHeader(e)
    await e.page.keyboard.type('Head')
    assert(await e.until(async () => (await storyText(e)) === 'Head'), `the typing is in the header: ${await storyText(e)}`)
    assert.deepEqual(await e.paragraphs(), ['The first paragraph of the stage 5B test.', 'The second paragraph, where the caret comes back.', 'The third paragraph of text.'], 'the body is as it was')
    assert(await e.until(async () => (await activeTab(e)) === 'headerFooter'), `the Header & Footer tab (it was ${tab}): ${await activeTab(e)}`)
    // Escape does not leave.
    await e.page.keyboard.press('Escape')
    await e.wait(200)
    assert.equal(await story(e), 'headerFooter', 'Escape stays in the header')
  }],
  ['leave-header', async (e) => {
    await document(e)
    const target = await e.textPoint(1, 12)
    assert(target, 'the second paragraph is in view')
    const expected = await e.caretRect()
    await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
    await intoHeader(e)
    // A single click on the body does nothing.
    await e.page.mouse.click(target.x, target.y)
    // Past the double click time, so the double click below is not a third click of this one.
    await e.wait(800)
    assert.equal(await story(e), 'headerFooter', 'one click on the body stays in the header')
    // A double click on the body comes back, the caret where it was double-clicked.
    await e.page.mouse.dblclick(target.x, target.y)
    assert(await e.until(async () => (await story(e)) === 'body'), `back in the body: ${await story(e)}`)
    const caret = await e.caretRect()
    assert(caret && Math.abs(caret.x - expected.x) < 1 && Math.abs(caret.top - expected.top) < 1, `the caret where it was double-clicked: ${JSON.stringify(caret)} for ${JSON.stringify(expected)}`)
    assert.equal((await e.selection()).text, '', 'no word selected')
    await e.page.keyboard.type('X')
    const second = 'The second paragraph, where the caret comes back.'
    assert(await e.until(async () => (await e.paragraphs())[1] === `${second.slice(0, 12)}X${second.slice(12)}`), `typed there: ${(await e.paragraphs())[1]}`)
    assert(await e.until(async () => (await activeTab(e)) !== 'headerFooter'), 'the Header & Footer tab went')
  }],
  ['header-with-text', async (e) => {
    await document(e)
    const target = await e.textPoint(2, 4)
    await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
    await intoHeader(e)
    await e.page.keyboard.type('Head')
    assert(await e.until(async () => (await storyText(e)) === 'Head'))
    await e.page.mouse.dblclick(target.x, target.y)
    assert(await e.until(async () => (await story(e)) === 'body'))
    // With text in it, a double click on the header still goes in.
    await intoHeader(e)
    assert.equal(await storyText(e), 'Head')
    assert.equal((await e.selection()).text, '', 'the double click selects no word')
  }],
  ['footer-one-click', async (e) => {
    await document(e)
    await intoHeader(e)
    const header = (await e.read('file.selection')).focus.story
    // The page's foot into view (the wheel moves the view, not the caret).
    const box = await e.surface()
    await e.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    let footer = (await areas(e)).footer
    for (let turn = 0; turn < 10 && footer.y > box.y + box.height - 40; turn += 1) {
      await e.page.mouse.wheel(0, 300)
      await e.wait(150)
      footer = (await areas(e)).footer
    }
    assert(footer.y < box.y + box.height - 40, 'the footer area is in view')
    assert.equal(await story(e), 'headerFooter', 'scrolling stays in the header')
    await e.page.mouse.click(footer.x, footer.y)
    assert(await e.until(async () => JSON.stringify((await e.read('file.selection')).focus.story) !== JSON.stringify(header)), 'one click on the footer area: the footer')
    assert.equal(await story(e), 'headerFooter')
    await e.page.keyboard.type('Foot')
    assert(await e.until(async () => (await storyText(e)) === 'Foot'), `the typing is in the footer: ${await storyText(e)}`)
  }],
  ['text-box-click', async (e) => {
    await document(e)
    const outside = await e.textPoint(0, 3)
    await e.setup('caret.set', { pos: { story: 'body', path: [2], off: 0 } })
    await e.setup('textBox.insert', { text: 'Boxed words', width: 220, height: 90 })
    assert(await e.until(async () => (await story(e)) === 'textBox'), `the new box has the caret: ${await story(e)}`)
    const rect = await e.caretRect()
    const inside = await e.toScreen(rect.x + 20, rect.top + rect.height / 2)
    await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
    assert(await e.until(async () => (await story(e)) === 'body'))
    await e.page.mouse.click(inside.x, inside.y)
    assert(await e.until(async () => (await story(e)) === 'textBox'), `a click on its text goes in: ${await story(e)}`)
    assert.equal(await storyText(e), 'Boxed words')
    await e.page.mouse.click(outside.x, outside.y, { delay: 20 })
    assert(await e.until(async () => (await story(e)) === 'body'), `a click outside comes back: ${await story(e)}`)
  }],
  ['cmd-click-link', async (e) => {
    await document(e)
    await e.setup('caret.set', { pos: { story: 'body', path: [1], off: 0 } })
    await e.setup('link.insert', { url: 'https://example.org/stage-5b', text: 'Example' })
    assert(await e.until(async () => (await e.paragraphs())[1].startsWith('Example')))
    const link = await e.textPoint(1, 3)
    await e.setup('caret.set', { pos: { story: 'body', path: [0], off: 0 } })
    await e.until(async () => (await e.caretRect())?.top < link.y)
    const opens = () => e.page.evaluate(() => window.devHost.opens.map((open) => ({ method: open.method, url: open.params.url ?? null })))
    const before = (await opens()).length
    // With Cmd held the pointer over the link is a hand; without, the I-beam.
    await e.page.mouse.move(link.x - 4, link.y)
    await e.page.keyboard.down('Meta')
    await e.page.mouse.move(link.x, link.y, { steps: 2 })
    assert(await e.until(async () => (await e.cursor()) === 'pointer', 30), `Cmd over the link: ${await e.cursor()}`)
    await e.page.mouse.click(link.x, link.y)
    await e.page.keyboard.up('Meta')
    assert(await e.until(async () => (await opens()).length > before), 'the host was asked to open it')
    assert.deepEqual((await opens()).at(-1), { method: 'host/openUrl', url: 'https://example.org/stage-5b' })
    await e.page.mouse.move(link.x + 2, link.y, { steps: 2 })
    assert(await e.until(async () => (await e.cursor()) === 'text', 30), `without Cmd: ${await e.cursor()}`)
    // A click without Cmd puts the caret in the link and opens nothing.
    const count = (await opens()).length
    await e.page.mouse.click(link.x, link.y)
    assert(await e.until(async () => (await e.selection()).focus?.path?.[0] === 1), 'the caret in the link')
    await e.wait(200)
    assert.equal((await opens()).length, count, 'nothing opened')
  }],
]

await segments('stories', list, (which) => open({ which, query: 'locale=en-US&open=1', mac: true }))
