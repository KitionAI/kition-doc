// View › Navigation Pane by hand: the document's headings on the left, a level under another; a
// press on one goes to its text with the heading near the top; the pane follows the caret and what
// is typed in a heading; a heading closed hides those under it; the pane closes.
// node tests/hand/navigation.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { open, segments } from './harness.mjs'

const HEADINGS = [['Heading 1', 'Alpha'], ['Heading 2', 'Beta'], ['Heading 1', 'Gamma']]

/** A document of three headings with a page or so of text under each. */
async function write(e) {
  await e.setup('edit.selectAll')
  for (const [style, text] of HEADINGS) {
    await e.setup('text.insert', { text })
    await e.setup('style.apply', { style })
    for (let index = 0; index < 40; index += 1) {
      await e.setup('text.newParagraph')
      if (index === 0) await e.setup('style.apply', { style: 'Normal' })
      await e.setup('text.insert', { text: `Line ${index} under ${text}` })
    }
    if (text !== 'Gamma') await e.setup('text.newParagraph')
  }
  await e.setup('caret.docStart')
}
const rows = (e) => e.kit.getByTestId('doc-navigation-heading')
const texts = async (e) => (await rows(e).allTextContents()).map((text) => text.trim())
const current = async (e) => (await e.kit.locator('[data-testid="doc-navigation-heading"][aria-selected="true"]').allTextContents()).map((text) => text.trim())
const caretBlock = async (e) => (await e.selection()).focus.path[0]

const list = [
  ['headings', async (e) => {
    await write(e)
    assert.equal(await e.kit.getByTestId('doc-navigation').count(), 0, 'closed until asked for')
    await e.kit.getByTestId('ribbon-tab-view').click()
    const button = e.kit.getByTestId('doc-cmd-view.navigationPane')
    await button.click()
    assert(await e.until(async () => (await texts(e)).join() === 'Alpha,Beta,Gamma'), `the headings are listed (${await texts(e)})`)
    assert(await e.until(async () => (await current(e)).join() === 'Alpha'), 'the caret is under the first')

    const zoom = await e.zoom()
    await rows(e).nth(2).click()
    const paragraphs = await e.paragraphs()
    const gamma = paragraphs.indexOf('Gamma')
    assert(await e.until(async () => (await caretBlock(e)) === gamma), 'a press puts the caret at its heading')
    await e.wait(400)
    const place = await e.textPoint(gamma, 1)
    const surface = await e.surface()
    assert(place && place.y > surface.y && place.y < surface.y + surface.height / 3, `the heading is near the top (${place?.y} in ${surface.y}+${surface.height})`)
    assert.equal(await e.zoom(), zoom, 'at the same zoom')
    assert(await e.until(async () => (await current(e)).join() === 'Gamma'), 'and is the one shown')

    await e.page.keyboard.type('New ')
    assert(await e.until(async () => (await texts(e)).at(-1) === 'New Gamma'), `typing goes into the text, and the pane follows (${await texts(e)})`)
    await e.setup('caret.set', { pos: { story: 'body', path: [paragraphs.indexOf('Beta') + 3], off: 0 } })
    assert(await e.until(async () => (await current(e)).join() === 'Beta'), 'the pane follows the caret')

    await e.kit.getByTestId('doc-navigation-heading-toggle').first().click()
    assert(await e.until(async () => (await texts(e)).join() === 'Alpha,New Gamma'), 'a closed heading hides those under it')
    assert.deepEqual(await current(e), ['Alpha'], 'and stands for the one the caret is under')

    await e.kit.getByTestId('doc-navigation-close').click()
    assert(await e.until(async () => (await e.kit.getByTestId('doc-navigation').count()) === 0), 'the pane closes')
  }],
]

await segments('navigation', list, (which) => open({ which }))
