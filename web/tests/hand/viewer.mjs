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

async function drag(e, from, to) {
  await e.page.mouse.move(from.x, from.y)
  await e.page.mouse.down()
  await e.page.mouse.move(to.x, to.y, { steps: 6 })
  await e.page.mouse.up()
}

const all = 'doc-cmd-edit.selectAll'
const copy = 'doc-clipboard-copy'

await segments('viewer', [
  ['menus', async (e) => {
    await fixture(e, (run) => {
      run('text.newParagraph')
      run('table.insert', { rows: 2, columns: 2 })
    })
    await e.page.evaluate(() => window.devHost.configure({ hide: ['tab:*'] }))
    assert.ok(await e.until(async () => (await e.kit.getByTestId('ribbon-tab-review').count()) === 0))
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
  ['selection', async (e) => {
    await fixture(e, (run) => {
      run('header.edit')
      run('text.insert', { text: 'HEADER HEADER HEADER' })
      run('header.close')
    })
    const page = (await e.details()).pages[0].area
    const header = await e.toScreen(page.x + 140, page.y + 40)
    const footer = await e.toScreen(page.x + 140, page.y + page.height - 40)
    const from = await point(e, [0], 6)
    const to = await point(e, [0], 11)
    await e.page.mouse.click(from.x, from.y)
    assert.ok(await e.until(async () => (await e.selection()).focus.off === 6))
    assert.equal(await e.caretDrawn(), null, 'no insertion caret or margin guide')
    await e.page.keyboard.press('Shift+ArrowRight')
    assert.ok(await e.until(async () => (await e.selection()).text === 'b'), 'extend with the keyboard')
    await e.wait(600)
    await drag(e, from, to)
    assert.ok(await e.until(async () => (await e.selection()).text === 'bravo'))
    assert.ok(await e.until(async () => (await e.fillsDrawn()).some((f) =>
      !f.rect && f.x0 <= from.x + 2 && f.x1 >= to.x - 2 && f.y0 <= from.y && f.y1 >= from.y)), 'the passage is highlighted')
    assert.equal(await e.kit.getByTestId('doc-mini').count(), 0)
    const bounds = await e.surface()
    for (const pt of [header, footer]) {
      assert.ok(pt.y > bounds.y && pt.y < bounds.y + bounds.height)
      await e.page.mouse.dblclick(pt.x, pt.y)
      assert.equal((await e.details()).story, 'body')
      assert.equal(await e.kit.getByTestId('ribbon-tab-headerFooter').count(), 0)
    }

    // Sample the rendered page itself, away from other UI. A printed header uses black
    // ink and spelling errors in the body have no red squiggles.
    const start = await e.toScreen(page.x, page.y)
    const end = await e.toScreen(page.x + page.width, page.y + 180)
    const body = await e.toScreen(page.x, page.y + 72)
    const surface = await e.surface()
    const sample = () => e.kit.getByTestId('kit-canvas-surface').evaluate((canvas, { start, end, body, surface }) => {
      const scale = canvas.width / surface.width
      const x = Math.ceil((start.x - surface.x + 2) * scale)
      const y = Math.ceil((start.y - surface.y + 2) * scale)
      const width = Math.floor((end.x - start.x - 4) * scale)
      const height = Math.floor((end.y - start.y - 4) * scale)
      const bytes = canvas.getContext('2d').getImageData(x, y, width, height).data
      const headerEnd = (Math.floor((body.y - surface.y) * scale) - y) * width * 4
      let ink = false, bodyInk = false, red = false
      for (let i = 0; i < bytes.length; i += 4) {
        const [r, g, b] = [bytes[i], bytes[i + 1], bytes[i + 2]]
        if (i < headerEnd && Math.max(r, g, b) < 60) ink = true
        if (i >= headerEnd && Math.max(r, g, b) < 60) bodyInk = true
        if (r > g + 50 && g === b) red = true
      }
      return ink && bodyInk && !red
    }, { start, end, body, surface })
    assert.ok(await e.until(sample), 'the page is drawn as printed')
    await e.wait(600)
    await e.page.mouse.dblclick(from.x + 2, from.y)
    assert.ok(await e.until(async () => (await e.selection()).text.trim() === 'bravo'))
  }],
  ['objects', async (e) => {
    await fixture(e, (run) => {
      run('text.newParagraph')
      run('image.insert', { data: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==' })
      run('select.range', { anchor: at([1]), focus: at([1], 1) })
      run('image.size', { width: 60, height: 45, lockAspect: false })
      run('caret.docEnd')
      run('text.newParagraph')
      run('table.insert', { rows: 2, columns: 2 })
    })
    const first = await point(e, [2, 0, 0, 0])
    const col = await point(e, [2, 0, 1, 0])
    const border = { x: col.x - 5.4 * (await e.view()).zoom, y: col.y }
    await e.page.mouse.move(border.x, border.y)
    assert.equal(await e.cursor(), 'text')
    await drag(e, border, { x: border.x + 38, y: first.y })
    assert.deepEqual(await point(e, [2, 0, 1, 0]), col, 'the border stays in place')
    await e.setup('select.range', { anchor: at([1]), focus: at([1], 1) })
    const picture = (await e.details()).picture
    const middle = await e.toScreen(picture.x + picture.width / 2, picture.y + picture.height / 2)
    assert.deepEqual(await menuAt(e, middle), [copy, all])
    await e.page.keyboard.press('Escape')
    assert.equal(await e.kit.getByTestId('doc-layout-options').count(), 0)
    assert.equal(await e.kit.getByTestId('ribbon-tab-pictureFormat').count(), 0)
    assert.deepEqual(await e.circlesDrawn(), [], 'no object resize handles')

    await fixture(e, (run) => {
      run('drawing.insert', { geometry: { preset: 'rect' }, frame: { x: 160, y: 240, width: 80, height: 50 } })
    })
    const shape = async () => (await e.ask('drawing.describe')).objects[0].frame
    const before = await shape()
    const page = (await e.details()).pages[0].area
    const center = await e.toScreen(page.x + before.x + before.width / 2, page.y + before.y + before.height / 2)
    assert.deepEqual(await menuAt(e, center), [copy, all])
    await e.page.keyboard.press('Escape')
    assert.equal(await e.kit.getByTestId('ribbon-tab-shapeFormat').count(), 0)
    assert.deepEqual(await e.circlesDrawn(), [], 'no shape handles')
    await drag(e, center, { x: center.x + 40, y: center.y + 20 })
    assert.deepEqual(await shape(), before, 'dragging the shape leaves it in place')
  }],
  ['input', async (e) => {
    await fixture(e)
    const sink = e.kit.getByTestId('kit-text-sink')
    await sink.focus()
    assert.equal(await sink.evaluate((el) => el.readOnly), true)
    const popups = e.kit.locator('[role="dialog"], .kui-toast, [data-testid="doc-paste-options"], [data-testid="doc-mini"]')
    assert.equal(await popups.count(), 0, 'the document opens quietly')
    await e.page.keyboard.press('ControlOrMeta+a')
    assert.ok(await e.until(async () => (await e.selection()).text === TEXT))
    if (e.which === 'chromium') await e.page.evaluate(() => navigator.clipboard.writeText('kept'))
    await e.page.keyboard.press('ControlOrMeta+x')
    assert.equal((await e.selection()).text, TEXT)
    assert.equal(await popups.count(), 0, 'Cut is silent')
    if (e.which === 'chromium') assert.equal(await e.clipboardText(), 'kept')
    await e.page.keyboard.press('ControlOrMeta+c')
    if (e.which === 'chromium') assert.ok(await e.until(async () => (await e.clipboardText()) === TEXT))

    for (const key of ['ControlOrMeta+d', 'ControlOrMeta+Alt+p', 'ControlOrMeta+Alt+m', 'ControlOrMeta+k', 'Control+h',
      'ControlOrMeta+Alt+v', 'ControlOrMeta+v']) {
      await e.page.keyboard.press(key)
      assert.equal(await popups.count(), 0, key)
      assert.equal(await e.kit.getByTestId('doc-find-bar-replace-input').count(), 0, key)
    }
    // Use cancelable native events as well as keys. A drop must not open a file or
    // change the hidden input; Find and the comment composer live outside the viewport.
    for (const [type, target] of [['cut', sink], ['paste', sink], ['dragover', e.kit.getByTestId('kit-canvas-surface')], ['drop', e.kit.getByTestId('kit-canvas-surface')]]) {
      assert.ok(await target.evaluate((el, type) => {
        const data = new DataTransfer()
        data.setData('text/plain', 'should not appear')
        const event = new Event(type, { bubbles: true, cancelable: true })
        Object.defineProperty(event, type === 'paste' || type === 'cut' ? 'clipboardData' : 'dataTransfer', { value: data })
        return !el.dispatchEvent(event)
      }, type), type)
    }
    await sink.evaluate((el) => {
      el.dispatchEvent(new CompositionEvent('compositionupdate', { data: 'あ', bubbles: true }))
    })
    await e.page.keyboard.type('XYZ')
    await e.page.keyboard.press('Backspace')
    assert.equal((await e.details()).preedit, null)
    assert.equal((await e.ask('file.text')).text, TEXT)
    assert.equal(await e.page.evaluate(() => window.devHost.changes.some((change) => change.dirty)), false)
    assert.equal(await e.page.evaluate(() => window.devHost.files.get('Viewer.docx').version), 1)

    await e.page.keyboard.press('ControlOrMeta+f')
    const find = e.kit.getByTestId('doc-find-bar-input')
    await find.fill('bravo')
    assert.ok(await e.until(async () => (await e.selection()).text === 'bravo'))
    assert.equal(await e.kit.getByTestId('doc-find-bar-replace-input').count(), 0)
    await find.press('Escape')
    await sink.focus()
    await e.page.keyboard.press('ControlOrMeta+=')
    await e.kit.getByText('This document is view only', { exact: true }).waitFor()
  }],
  ['backspace', async (e) => {
    await fixture(e)
    // A page to go back to, and whether the browser went there.
    await e.page.evaluate(() => {
      window.wentBack = false
      window.addEventListener('popstate', () => { window.wentBack = true })
      window.history.pushState({}, '')
    })
    const from = await point(e, [0], 6)
    await e.page.mouse.click(from.x, from.y)
    await e.page.keyboard.press('ControlOrMeta+a')
    assert.ok(await e.until(async () => (await e.selection()).text === TEXT))
    await e.page.keyboard.press('Backspace')
    await e.page.keyboard.press('Shift+Backspace')
    await e.wait(500)
    assert.equal(await e.page.evaluate(() => window.wentBack), false, 'Backspace stays in the document')
    assert.equal((await e.ask('file.text')).text, TEXT)
    // Whether the browser goes back is its own setting, so the key itself is asked too: taken.
    for (const shiftKey of [false, true]) {
      assert.ok(await e.kit.getByTestId('kit-text-sink').evaluate((el, shiftKey) =>
        !el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', code: 'Backspace', shiftKey, bubbles: true, cancelable: true })), shiftKey), 'the key is taken')
    }
    await e.page.evaluate(() => window.history.back())
    assert.ok(await e.until(() => e.page.evaluate(() => window.wentBack)), 'the page there was to go back to')
  }],
  ['agent-read', async (e) => {
    const tail = 'The shipment arrives on Friday.'
    const long = 'Reading the document. '.repeat(12) + tail
    await fixture(e, (run) => {
      run('text.newParagraph')
      run('text.insert', { text: long })
    })
    const blocks = (await e.details()).blocks
    assert.equal(blocks[0].text, TEXT, 'agent inspect gives paragraph text')
    assert.ok(!blocks[1].text.includes(tail))
    // An agent reads the whole text with file.inspect (file.text is the editor's command).
    const catalog = await e.page.evaluate(() => window.devHost.connection().ai.commands('file.inspect'))
    assert.ok(catalog.some((c) => c.id === 'file.inspect' && c.mutates === false && c.enabled !== false))
    const read = await e.page.evaluate(async () => (await window.devHost.connection().ai.run([{ command: 'file.inspect', params: {} }], false)).completed[0].result)
    assert.equal(read.blocks.map((block) => block.text).join('\n'), TEXT + '\n' + long)
  }],
  ['comments', async (e) => {
    await fixture(e)
    // The host may keep the attachment's toolbar hidden across file opens.
    await e.page.evaluate(() => window.devHost.configure({ hide: [] }))
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.kit.getByTestId('doc-cmd-file.wordCount').waitFor()
    for (const id of ['doc-comments', 'doc-comments-panel', 'doc-cmd-view.comments', 'doc-cmd-comment.add',
      'doc-cmd-change.track', 'doc-cmd-change.accept', 'doc-host-comment-add']) {
      assert.equal(await e.kit.getByTestId(id).count(), 0, id)
    }
    await e.kit.getByTestId('kit-text-sink').focus()
    await e.page.keyboard.press('ControlOrMeta+Shift+p')
    const palette = e.kit.getByTestId('doc-palette-field')
    await palette.fill('format.fontDialog')
    await e.kit.getByTestId('doc-palette-empty').waitFor()
    await palette.fill('edit.find')
    await e.kit.locator('[data-testid="doc-palette-item"][data-command="edit.find"]').waitFor()
    await palette.press('Escape')
    await fixture(e, (run) => {
      run('select.text', { text: 'bravo' })
      run('comment.add', { body: 'A note for the reader' })
    })
    // The panel opens with a document that has comments.
    const panel = e.kit.getByTestId('doc-comments-panel')
    assert.ok(await e.until(async () => (await panel.textContent()).includes('A note for the reader')))
    assert.equal(await e.kit.getByTestId('doc-comments-panel-new').count(), 0)

    // A read-only commenter has permission to start a thread from the same menu.
    const url = new URL(e.page.url())
    url.searchParams.set('role', 'commenter')
    await e.page.goto(url.href)
    await e.page.waitForFunction(() => document.getElementById('status')?.textContent.includes(' open in '))
    await fixture(e)
    const word = await point(e, [0], 8)
    assert.deepEqual(await menuAt(e, word), [all, 'doc-menu-new-comment'])
    await e.kit.getByTestId('doc-menu-new-comment').click()
    await e.kit.getByTestId('doc-comments-panel-composer-input').waitFor()
  }],
], (which) => open({ which, height: 1450, query: 'locale=en-US&modes=classic&role=viewer' }))
