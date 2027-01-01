// The editor's dialogs and the buttons that showed nothing: Cmd+D opens Font, a size typed
// there is the selection's after OK, one undo step back; Paragraph (Alt+Cmd+P, Layout › Indents)
// takes a first-line indent of 2 characters, 24 pt for 12 pt text; Cmd+Alt+M on a selected word
// opens the new comment's box with the keyboard in it, the word stays, Cmd+Enter adds the comment;
// Cmd+K makes the selected word a link; Track Changes is pressed while on; Show/Hide ¶ draws the
// marks; Table Design's Shading is a menu; Read Mode says so and has a way out; the alignment
// buttons show the paragraph's; the dialogs' labels are Chinese in Chinese.
// node tests/hand/dialogs.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { makeDocument, open, segments } from './harness.mjs'

const at = (path, off = 0) => ({ story: 'body', path, off })

/** Setup (the agent's): two plain 12 pt paragraphs, "alpha beta gamma" and "second paragraph here". */
async function plain(e) {
  await e.agent([
    { command: 'edit.selectAll', params: {} },
    { command: 'text.delete', params: {} },
    { command: 'text.insert', params: { text: 'alpha beta gamma' } },
    { command: 'text.newParagraph', params: {} },
    { command: 'text.insert', params: { text: 'second paragraph here' } },
    { command: 'edit.selectAll', params: {} },
    { command: 'format.set', params: { props: { fontSize: 12 } } },
    { command: 'paragraph.set', params: { props: { indentFirstLine: 0, indentLeft: 0, align: 'left' } } },
  ])
  await e.until(async () => (await e.paragraphs()).join('|') === 'alpha beta gamma|second paragraph here')
  // The person's own session has the agent's edit too (it arrives there a moment later).
  const mine = async (index) => (await e.read('file.paragraph', { path: [index] }))?.paragraph?.text
  await e.until(async () => (await mine(0)) === 'alpha beta gamma' && (await mine(1)) === 'second paragraph here')
  // And its 12 pt: the size can arrive after the text, and a size the person sets before it would be overwritten.
  const twelve = async (index) => {
    const runs = (await e.read('file.paragraph', { path: [index] }))?.paragraph?.runs ?? []
    return runs.length > 0 && runs.every((run) => run?.props?.fontSize === 12)
  }
  assert(await e.until(async () => (await twelve(0)) && (await twelve(1))), "setup: the agent's 12 pt reaches the person's session")
  await e.wait(200)
}
/** Setup: "beta" selected, as the person's own selection. */
const selectBeta = async (e) => {
  await e.setup('select.range', { anchor: at([0], 6), focus: at([0], 10) })
  await e.until(async () => (await e.selection())?.text === 'beta')
  await e.wait(150)
  assert.equal((await e.selection())?.text, 'beta', 'setup: "beta" is selected')
}
const dialog = (e, id) => e.kit.getByTestId(id)
const shown = async (e, id) => assert(await e.until(() => dialog(e, id).isVisible(), 40), `${id} opens`)
/** The dialog closes `after` what the person did; when it does not, the message has what there is to see of it. */
const gone = async (e, id, after) => {
  if (await e.until(async () => (await dialog(e, id).count()) === 0, 40)) return
  const seen = await e.frame().evaluate((id) => {
    const ok = document.querySelector(`[data-testid="${id}-ok"]`)
    const texts = (selector) => [...document.querySelectorAll(selector)].map((item) => item.textContent)
    const keyboard = document.activeElement?.getAttribute('data-testid') ?? document.activeElement?.tagName
    return { ok: ok && !ok.disabled, keyboard, lists: document.querySelectorAll('[role=listbox]').length, toasts: texts('.kui-toast') }
  }, id)
  assert.fail(`${id} closes after ${after} (${JSON.stringify(seen)})`)
}
/** The element with the keyboard: its test id. */
const focused = (e) => e.frame().evaluate(() => document.activeElement?.getAttribute('data-testid') ?? document.activeElement?.tagName ?? null)
const threads = (e) => e.read('comment.list')

const list = [
  ['design-formatting', async (e) => {
    const name = 'design-formatting.docx'
    await e.openFile(name, await makeDocument(name, (run) => {
      run('paragraph.heading1')
      run('text.insert', { text: 'Review' })
    }))
    await e.kit.getByTestId('ribbon-tab-design').click()
    await (await e.ribbon('doc-cmd-theme.set')).click()
    const theme = e.kit.locator('#param-name')
    assert(await e.until(() => theme.isVisible(), 30), 'Themes offers a choice')
    await theme.selectOption('Gallery')
    await e.kit.getByRole('button', { name: 'Cancel', exact: true }).click()
    assert.equal(await e.kit.getByRole('dialog').count(), 0, 'Cancel closes Themes')
    for (const [command, key, value] of [
      ['theme.set', 'name', 'Studio'],
      ['theme.fonts', 'heading', 'Palatino'],
      ['theme.colors', 'name', 'Gallery'],
      ['theme.styleSet', 'name', 'lines'],
      ['theme.paragraphSpacing', 'value', 'double'],
    ]) {
      await (await e.ribbon(`doc-cmd-${command}`)).click()
      const field = e.kit.locator(`#param-${key}`)
      assert(await e.until(() => field.isVisible(), 30), `${command} asks for ${key}`)
      if (command === 'theme.fonts') {
        assert.match(await e.kit.locator('label[for="param-heading"]').innerText(), /Headings/)
        assert.match(await e.kit.locator('label[for="param-body"]').innerText(), /Body Text/)
        assert(await e.kit.getByTestId('command-dialog-run').isDisabled(), 'heading font is required')
        await field.fill(value)
      } else {
        await field.selectOption(value)
      }
      await e.kit.getByTestId('command-dialog-run').click()
      assert(await e.until(async () => !(await field.isVisible())), `${command} closes after Run`)
    }
    const bytes = await e.page.evaluate(async (file) => {
      await window.devHost.connection().save()
      return Array.from(new Uint8Array(window.devHost.files.get(file).bytes))
    }, name)
    const engine = await import('../../public/engine/kition_doc_kit.js')
    await engine.default({ module_or_path: await fs.readFile(new URL('../../public/engine/kition_doc_kit_bg.wasm', import.meta.url)) })
    const saved = engine.DocDocument.open(name, Uint8Array.from(bytes))
    try {
      const model = JSON.parse(new TextDecoder().decode(saved.save('Model.json')))
      assert.equal(model.theme.name, 'Studio')
      assert.equal(model.theme.fonts.major.latin, 'Palatino')
      assert.equal(model.theme.colors.accent1.rgb, '#222222')
      const heading = JSON.parse(saved.execute('file.paragraph', JSON.stringify({ path: [0] })))
      assert.equal(heading.resolved.borders.bottom.style, 'single')
      assert.equal(model.styles.defaultParagraph.lineSpacing, 2)
    } finally {
      saved.free()
    }
  }],
  ['font-dialog', async (e) => {
    await plain(e)
    await selectBeta(e)
    await e.page.keyboard.press('ControlOrMeta+d')
    await shown(e, 'doc-font-dialog')
    assert(await e.until(async () => ((await focused(e)) ?? '').startsWith('doc-font-dialog-')), `a field of the dialog has the keyboard (${await focused(e)})`)
    const size = e.kit.getByTestId('doc-font-dialog-size')
    assert.equal(await size.inputValue(), '12', 'the dialog starts from the selection')
    await size.fill('13')
    await e.kit.getByTestId('doc-font-dialog-ok').click()
    await gone(e, 'doc-font-dialog', 'OK')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 13), 'the selection is 13 pt')
    assert.equal((await e.selection())?.text, 'beta', 'the selection stays')
    await e.page.keyboard.press('ControlOrMeta+z')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 12), 'one undo step takes it back')
  }],
  ['font-dialog-chinese-size', async (e) => {
    await plain(e)
    await selectBeta(e)
    await e.page.keyboard.press('ControlOrMeta+d')
    await shown(e, 'doc-font-dialog')
    await e.until(async () => (await e.kit.getByTestId('doc-font-dialog-size').inputValue()) === '12')
    await e.kit.getByTestId('doc-font-dialog-size').fill('小三')
    await e.kit.getByTestId('doc-font-dialog-ea').fill('黑体')
    assert.equal(await e.kit.getByTestId('doc-font-dialog-size').inputValue(), '小三', 'entering the Chinese font keeps the typed size')
    await e.kit.getByTestId('doc-font-dialog-ok').click()
    await gone(e, 'doc-font-dialog', 'OK')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 15), `小三 is 15 pt (${JSON.stringify(await e.read('format.state'))}, ${await dialog(e, 'doc-font-dialog').count()})`)
    const runs = (await e.paragraph(0))?.paragraph?.runs ?? []
    assert(JSON.stringify(runs).includes('黑体'), `the Chinese font is the selection's (${JSON.stringify(runs).slice(0, 300)})`)
    // Escape drops a dialog with nothing changed.
    await e.page.keyboard.press('ControlOrMeta+d')
    await shown(e, 'doc-font-dialog')
    // It is drawn a moment before it takes the keyboard: Escape is pressed in it.
    assert(await e.until(async () => ((await focused(e)) ?? '').startsWith('doc-font-dialog-')), `a field of the dialog has the keyboard (${await focused(e)})`)
    await e.page.keyboard.press('Escape')
    await gone(e, 'doc-font-dialog', 'Escape')
  }],
  ['paragraph-dialog', async (e) => {
    await plain(e)
    await e.setup('caret.set', { pos: at([1], 3) })
    await e.wait(200)
    await e.page.keyboard.press('ControlOrMeta+Alt+KeyP')
    await shown(e, 'doc-paragraph-dialog')
    await e.until(async () => (await e.kit.getByTestId('doc-paragraph-dialog-special').count()) > 0)
    await e.kit.getByTestId('doc-paragraph-dialog-special').selectOption('firstLine')
    await e.kit.getByTestId('doc-paragraph-dialog-by-unit').selectOption('char')
    await e.kit.getByTestId('doc-paragraph-dialog-by').fill('2')
    await e.kit.getByTestId('doc-paragraph-dialog-ok').click()
    await gone(e, 'doc-paragraph-dialog', 'OK')
    assert(await e.until(async () => (await e.paragraph(1))?.resolved?.indentFirstLine === 24), `2 characters of 12 pt text are 24 pt (${(await e.paragraph(1))?.resolved?.indentFirstLine})`)
    assert.equal((await e.paragraph(0))?.resolved?.indentFirstLine ?? 0, 0, 'the other paragraph is as it was')
    await e.page.keyboard.press('ControlOrMeta+z')
    assert(await e.until(async () => ((await e.paragraph(1))?.resolved?.indentFirstLine ?? 0) === 0), 'one undo step takes it back')
  }],
  ['layout-indents', async (e) => {
    await plain(e)
    await e.setup('caret.set', { pos: at([0], 2) })
    await e.kit.getByTestId('ribbon-tab-layout').click()
    await e.wait(250)
    const button = await e.ribbon('doc-cmd-paragraph.indents')
    await button.click()
    await shown(e, 'doc-paragraph-dialog')
    await e.until(async () => (await e.kit.getByTestId('doc-paragraph-dialog-left').count()) > 0)
    await e.kit.getByTestId('doc-paragraph-dialog-left-unit').selectOption('pt')
    await e.kit.getByTestId('doc-paragraph-dialog-left').fill('36')
    await e.kit.getByTestId('doc-paragraph-dialog-before').fill('6')
    assert.equal(await e.kit.getByTestId('doc-paragraph-dialog-left').inputValue(), '36', 'entering the space before keeps the left indent')
    await e.kit.getByTestId('doc-paragraph-dialog-ok').click()
    await gone(e, 'doc-paragraph-dialog', 'OK')
    assert(await e.until(async () => (await e.paragraph(0))?.resolved?.indentLeft === 36), 'Layout › Indents sets the left indent')
    assert.equal((await e.paragraph(0))?.resolved?.spaceBefore, 6, 'and the space before, in the same OK')
  }],
  ['new-comment', async (e) => {
    await plain(e)
    const before = (await threads(e))?.length ?? 0
    await selectBeta(e)
    await e.page.keyboard.press('ControlOrMeta+Alt+KeyM')
    const box = e.kit.getByTestId('doc-comments-panel-composer-input')
    assert(await e.until(() => box.isVisible(), 40), 'the new comment box opens')
    assert(await e.until(async () => (await focused(e)) === 'doc-comments-panel-composer-input'), `the box has the keyboard (${await focused(e)})`)
    await e.page.keyboard.type('check this')
    await box.press('Enter')
    assert.equal(await box.inputValue(), 'check this\n', 'Enter starts another line in the comment')
    assert.equal((await threads(e))?.length, before, 'Enter leaves the comment unsent')
    assert.equal((await e.paragraphs())[0], 'alpha beta gamma', 'typing goes into the comment, not over the selected word')
    await e.page.keyboard.press('ControlOrMeta+Enter')
    assert(await e.until(async () => ((await threads(e))?.length ?? 0) === before + 1), 'Cmd+Enter adds the comment')
    const made = (await threads(e)).at(-1)
    assert.equal(made?.comments?.[0]?.body ?? made?.comments?.[0]?.text, 'check this', `the comment says what was typed (${JSON.stringify(made).slice(0, 200)})`)
    assert.equal((await e.paragraphs())[0], 'alpha beta gamma', 'the word is still there')
    // Escape on a new box drops it: no empty comment.
    await e.page.keyboard.press('ControlOrMeta+Alt+KeyM')
    assert(await e.until(() => box.isVisible(), 40))
    // The box takes the keyboard a moment after it shows: Escape is pressed in it.
    assert(await e.until(async () => (await focused(e)) === 'doc-comments-panel-composer-input'), `the box has the keyboard (${await focused(e)})`)
    await e.page.keyboard.press('Escape')
    assert(await e.until(async () => (await box.count()) === 0), 'Escape closes the box')
    assert.equal((await threads(e))?.length, before + 1, 'no empty comment')
    assert(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink'), `the keyboard is back in the text (${await e.active()})`)

    await e.kit.getByTestId('doc-comments').click()
    const panel = e.kit.getByTestId('doc-comments-panel')
    assert(await e.until(async () => !(await panel.isVisible())), 'the panel is closed')
    const marker = `doc-comment-marker-${made.id}`
    await e.kit.getByTestId(`${marker}-rect-0`).click()
    const popover = e.kit.getByTestId(`${marker}-popover`)
    assert(await e.until(() => popover.isVisible()), 'pressing the range opens its thread beside the marker')
    assert((await popover.textContent()).includes('check this'), 'the popover shows the selected thread')
    assert.equal(await panel.isVisible(), false, 'the marker leaves the panel closed')
  }],
  ['insert-comment-button', async (e) => {
    await plain(e)
    await selectBeta(e)
    await e.kit.getByTestId('ribbon-tab-insert').click()
    await e.wait(250)
    await (await e.ribbon('doc-cmd-comment.add')).click()
    assert(await e.until(() => e.kit.getByTestId('doc-comments-panel-composer-input').isVisible(), 40), 'Insert › Comment opens the comment box, not a parameters table')
    assert.equal(await e.kit.getByTestId('command-dialog').count(), 0, 'no parameters dialog')
    await e.page.keyboard.press('Escape')
  }],
  ['link-dialog', async (e) => {
    await plain(e)
    await selectBeta(e)
    await e.page.keyboard.press('ControlOrMeta+k')
    await shown(e, 'doc-link-dialog')
    assert(await e.until(async () => (await focused(e)) === 'doc-link-dialog-url'), 'the address has the keyboard')
    assert.equal(await e.kit.getByTestId('doc-link-dialog-text').inputValue(), 'beta', 'the selected text is the link text')
    await e.page.keyboard.type('example.com')
    await e.page.keyboard.press('Enter')
    await gone(e, 'doc-link-dialog', 'Enter')
    assert(await e.until(async () => JSON.stringify((await e.paragraph(0))?.paragraph?.runs ?? []).includes('https://example.com')), 'the selected word is a link')
    assert.equal((await e.paragraphs())[0], 'alpha beta gamma', 'its text is the same')
  }],
  ['track-changes-state', async (e) => {
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.wait(250)
    const button = await e.ribbon('doc-cmd-change.track')
    assert.equal(await button.getAttribute('aria-pressed'), 'false', 'off at first')
    await button.click()
    assert(await e.until(async () => (await button.getAttribute('aria-pressed')) === 'true'), 'pressed while tracking')
    await button.click()
    assert(await e.until(async () => (await button.getAttribute('aria-pressed')) === 'false'), 'not pressed after')
    await e.kit.getByTestId('ribbon-tab-home').click()
  }],
  ['show-marks', async (e) => {
    await plain(e)
    await e.setup('caret.docStart')
    await e.wait(300)
    const box = await e.surface()
    const clip = { x: box.x, y: box.y, width: box.width, height: Math.min(box.height, 400) }
    const before = await e.page.screenshot({ clip })
    await e.page.keyboard.press('ControlOrMeta+8')
    assert(await e.until(async () => (await e.read('view.state'))?.marks === true), 'Show/Hide ¶ is on')
    assert(await e.until(async () => !(await e.page.screenshot({ clip })).equals(before)), 'the marks are drawn on the page')
    await e.page.keyboard.press('ControlOrMeta+8')
    assert(await e.until(async () => (await e.read('view.state'))?.marks === false), 'and off again')
  }],
  ['table-design-menus', async (e) => {
    await plain(e)
    await e.agent([{ command: 'select.range', params: { anchor: at([1], 0), focus: at([1], 0) } }, { command: 'table.insert', params: { rows: 2, columns: 2 } }])
    await e.until(async () => (await e.ask('file.paragraph', { path: [1, 0, 0, 0] }))?.paragraph != null)
    await e.setup('caret.set', { pos: at([1, 0, 0, 0]) })
    await e.until(async () => (await e.kit.getByTestId('ribbon-tab-tableDesign').count()) > 0)
    await e.kit.getByTestId('ribbon-tab-tableDesign').click()
    await e.wait(250)
    await (await e.ribbon('doc-table-shading')).click()
    const menu = e.kit.locator('.kui-popover').first()
    assert(await e.until(() => menu.isVisible(), 30), 'Shading is a menu')
    await menu.locator('button').nth(2).click()
    assert(await e.until(async () => (await e.read('table.properties'))?.cell?.fill != null), 'a colour chosen shades the cell')
    await (await e.ribbon('doc-table-borders')).click()
    assert(await e.until(async () => (await e.kit.locator('.kui-popover [role=menuitem], .kui-popover button').count()) >= 8, 30), 'Borders is a menu of the kinds')
    await e.page.keyboard.press('Escape')
  }],
  ['read-mode', async (e) => {
    await e.kit.getByTestId('ribbon-tab-view').click()
    await e.wait(250)
    await (await e.ribbon('doc-cmd-view.readMode')).click()
    assert(await e.until(() => e.kit.getByTestId('doc-read-mode').isVisible()), 'Read Mode says so')
    await e.kit.getByTestId('doc-read-mode-exit').click()
    assert(await e.until(async () => (await e.kit.getByTestId('doc-read-mode').count()) === 0), 'and has the way out')
    assert.equal((await e.read('view.state'))?.readMode, false)
    await e.kit.getByTestId('ribbon-tab-home').click()
  }],
  ['read-mode-reads-only', async (e) => {
    // In Read Mode a person's typing and keys change nothing, as its bar says; the arrows move.
    await plain(e)
    const before = await e.paragraphs()
    const undoable = (await e.details()).canUndo
    await e.kit.getByTestId('ribbon-tab-view').click()
    await e.wait(250)
    await (await e.ribbon('doc-cmd-view.readMode')).click()
    try {
      assert(await e.until(() => e.kit.getByTestId('doc-read-mode').isVisible()), 'Read Mode is on')
      const point = await e.textPoint(1, 3)
      await e.setup('caret.docEnd')
      await e.wait(600)
      await e.page.mouse.click(point.x, point.y)
      await e.wait(300)
      await e.page.keyboard.type('Read')
      for (const key of ['Backspace', 'Delete', 'Enter', 'Tab']) await e.page.keyboard.press(key)
      await e.wait(600)
      assert.deepEqual(await e.paragraphs(), before, 'nothing typed or deleted')
      assert.equal((await e.details()).canUndo, undoable, 'and no undo step was added')
      const { focus } = await e.selection()
      await e.page.keyboard.press('ArrowRight')
      assert(await e.until(async () => (await e.selection()).focus.off === focus.off + 1), 'the arrows still move the caret')
      await e.kit.getByTestId('doc-read-mode-exit').click()
      assert(await e.until(async () => (await e.kit.getByTestId('doc-read-mode').count()) === 0))
      await e.page.keyboard.type('Z')
      assert(await e.until(async () => (await e.paragraphs()).join('').includes('Z')), 'out of Read Mode, typing goes in again')
      await e.page.keyboard.press('ControlOrMeta+z')
    } finally {
      // Never leave Read Mode on for the segments after (they edit).
      if ((await e.read('view.state'))?.readMode) await e.setup('view.printLayout')
      await e.kit.getByTestId('ribbon-tab-home').click()
    }
  }],
  ['alignment-pressed', async (e) => {
    await plain(e)
    await e.setup('caret.set', { pos: at([0], 2) })
    await e.kit.getByTestId('ribbon-tab-home').click()
    await e.wait(250)
    for (const id of ['format.alignLeft', 'format.alignCenter', 'format.alignRight', 'format.justify']) assert.equal(await (await e.ribbon(`doc-cmd-${id}`)).count(), 1, `${id} is on the ribbon`)
    const left = await e.ribbon('doc-cmd-format.alignLeft')
    const center = await e.ribbon('doc-cmd-format.alignCenter')
    assert(await e.until(async () => (await left.getAttribute('aria-pressed')) === 'true'), 'Align Left is pressed')
    await center.click()
    assert(await e.until(async () => (await center.getAttribute('aria-pressed')) === 'true'), 'Center is pressed after')
    assert.equal(await left.getAttribute('aria-pressed'), 'false', 'and Align Left is not')
  }],
  ['table-properties', async (e) => {
    await plain(e)
    await e.agent([{ command: 'select.range', params: { anchor: at([1], 0), focus: at([1], 0) } }, { command: 'table.insert', params: { rows: 2, columns: 2 } }])
    await e.until(async () => (await e.ask('file.paragraph', { path: [1, 0, 0, 0] }))?.paragraph != null)
    const point = await e.pathPoint([1, 0, 0, 0])
    await e.page.mouse.click(point.x, point.y, { button: 'right' })
    const row = e.kit.getByTestId('doc-menu-table-properties')
    assert(await e.until(() => row.isVisible(), 30), 'the cell menu has Table Properties…')
    await row.click()
    await shown(e, 'doc-table-properties')
    await e.until(async () => (await e.kit.getByTestId('doc-table-properties-align').count()) > 0)
    const undo = (await e.details()).canUndo
    await e.kit.getByTestId('doc-table-properties-align').selectOption('center')
    await e.kit.getByTestId('doc-table-properties-ok').click()
    await gone(e, 'doc-table-properties', 'OK')
    assert(await e.until(async () => (await e.read('table.properties'))?.align === 'center'), 'the table is centred')
    assert.equal(undo, true)
  }],
  ['word-count', async (e) => {
    await plain(e)
    await e.setup('caret.docStart')
    await e.setup('textBox.insert', { text: 'two more', width: 200, height: 80 })
    await e.setup('caret.docStart')
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.wait(250)
    await (await e.ribbon('doc-cmd-file.wordCount')).click()
    await shown(e, 'doc-word-count')
    const words = e.kit.getByTestId('doc-word-count-words')
    const status = e.kit.getByTestId('doc-words')
    assert(await e.until(async () => (await words.textContent()) === '6'), `the words are counted, without the text box (${await words.textContent()})`)
    const boxes = e.kit.getByTestId('doc-word-count-text-boxes')
    await boxes.click()
    assert(await e.until(async () => (await words.textContent()) === '8'), `ticked: the text box too (${await words.textContent()})`)
    assert(await e.until(async () => (await status.textContent()) === '8 words'), `the status bar says the same (${await status.textContent()})`)
    await boxes.click()
    assert(await e.until(async () => (await words.textContent()) === '6' && (await status.textContent()) === '6 words'), `unticked: as before (${await words.textContent()}, ${await status.textContent()})`)
    await e.kit.getByTestId('doc-word-count-ok').click()
    await gone(e, 'doc-word-count', 'OK')
    await e.kit.getByTestId('ribbon-tab-home').click()
  }],
  ['zh-dialog-labels', async () => {
    const zh = await open({ which: process.argv[2] ?? 'chromium', query: 'locale=zh-CN' })
    try {
      await plain(zh)
      await selectBeta(zh)
      for (const [key, id] of [['ControlOrMeta+d', 'doc-font-dialog'], ['ControlOrMeta+Alt+KeyP', 'doc-paragraph-dialog'], ['ControlOrMeta+k', 'doc-link-dialog']]) {
        await zh.page.keyboard.press(key)
        await shown(zh, id)
        await zh.until(async () => (await dialog(zh, id).locator('.doc-dialog-row').count()) > 0)
        const labels = await dialog(zh, id).locator('.doc-dialog-row > span:first-child, .doc-dialog-heading, .doc-dialog-choice, h2, button').allTextContents()
        const english = labels.map((label) => label.trim()).filter((label) => label && /[A-Za-z]{2,}/.test(label) && !/[一-鿿]/.test(label))
        assert.deepEqual(english, [], `${id}: no English field names in Chinese (${labels.join(' / ')})`)
        await zh.page.keyboard.press('Escape')
        await gone(zh, id, 'Escape')
      }
    } finally {
      await zh.close()
    }
  }],
]

await segments('dialogs', list, (which) => open({ which }))
