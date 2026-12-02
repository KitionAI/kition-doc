// A document opened by the host with reading permission. Build the fixtures before opening them.
import assert from 'node:assert/strict'
import { makeDocument, open, segments } from './harness.mjs'

const TEXT = 'Alpha bravo charlie. Thiss sentense has mispelled wurds.'
const at = (path, off = 0) => ({ story: 'body', path, off })
async function fixture(e, build) {
  const bytes = await makeDocument('Viewer.docx', (run) => {
    run('text.insert', { text: TEXT })
    build?.(run)
  })
  await e.openFile('Viewer.docx', bytes)
  assert.ok(await e.until(async () => (await e.details()).blocks[0].text === TEXT))
}

// Read layout coordinates independently of any caret stroke on the screen.
async function point(e, path, off = 0) {
  await e.setup('caret.set', { pos: at(path, off) })
  const caret = await e.caretRect()
  return e.toScreen(caret.x, caret.top + caret.height / 2)
}

async function menuAt(e, pt) {
  await e.page.mouse.click(pt.x, pt.y, { button: 'right' })
  const menu = e.kit.getByTestId('doc-context-menu')
  await menu.waitFor()
  return menu.getByRole('menuitem').evaluateAll((rows) => rows.map((r) => r.dataset.testid))
}

const all = 'doc-cmd-edit.selectAll'
const copy = 'doc-clipboard-copy'

await segments('viewer', [
  ['menus', async (e) => {
    await fixture(e, (run) => {
      run('text.newParagraph')
      run('table.insert', { rows: 2, cols: 2 })
    })
    const word = await point(e, [0], 28)
    assert.deepEqual(await menuAt(e, word), [all])
    await e.kit.getByTestId(all).click()
    assert.ok(await e.until(async () => (await e.selection()).text.includes(TEXT)))
    assert.deepEqual(await menuAt(e, word), [copy, all])
    await e.kit.getByTestId(copy).click()
    if (e.which === 'chromium') assert.ok(await e.until(async () => (await e.clipboardText()).includes(TEXT)))
    const cell = await point(e, [1, 0, 0, 0])
    assert.deepEqual(await menuAt(e, cell), [all, 'doc-cmd-table.selectTable'])
    await e.kit.getByTestId('doc-cmd-table.selectTable').click()
    assert.ok(await e.until(async () => (await e.details()).cells != null))
  }],
  ['comments', async (e) => {
    await fixture(e)
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.kit.getByTestId('doc-cmd-file.wordCount').waitFor()
    for (const id of ['doc-comments', 'doc-comments-panel', 'doc-cmd-view.comments', 'doc-cmd-comment.add',
      'doc-cmd-change.track', 'doc-cmd-change.accept', 'doc-host-comment-add']) {
      assert.equal(await e.kit.getByTestId(id).count(), 0, id)
    }
    await fixture(e, (run) => {
      run('select.text', { text: 'bravo' })
      run('comment.add', { body: 'A note for the reader' })
    })
    await e.kit.getByTestId('doc-comments').click()
    const panel = e.kit.getByTestId('doc-comments-panel')
    assert.ok(await e.until(async () => (await panel.textContent()).includes('A note for the reader')))
    assert.equal(await e.kit.getByTestId('doc-comments-panel-new').count(), 0)
  }],
], (which) => open({ which, query: 'locale=en-US&modes=classic&role=viewer' }))
