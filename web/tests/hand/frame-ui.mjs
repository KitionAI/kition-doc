// The editor frame's menus and ribbon as Doc lays them out: the File menu has no row for the command
// palette (its key opens it) and no Info submenu (Properties… holds the file's facts), Options and
// Properties have icons of their own; the Font box shows the font's name alone, the face that
// draws it here in its tooltip; Insert has no buttons for what is not made; Review's Speech is one
// labelled Read Aloud menu; Layout's Arrange is one Arrange menu until something to arrange is
// selected; and an edit saves on its own.
// node tests/hand/frame-ui.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { open, segments } from './harness.mjs'

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='
const at = (path, off = 0) => ({ story: 'body', path, off })

const closeMenus = async (e) => {
  await e.page.keyboard.press('Escape')
  await e.until(async () => (await e.kit.locator('.kui-popover').count()) === 0, 20)
}
/** The rows of the open menu: test id, UI id, text, icon. */
const rowsOf = (menu) =>
  menu.evaluate((element) =>
    [...element.querySelectorAll('[role=menuitem]')].map((row) => ({
      testId: row.dataset.testid ?? null,
      uiId: row.dataset.kitUiId ?? null,
      text: row.textContent.trim(),
      icon: row.querySelector('svg.tessera-icon')?.getAttribute('class') ?? null,
      disabled: row.getAttribute('aria-disabled') === 'true' || row.hasAttribute('disabled'),
    })),
  )
/** The buttons a ribbon group draws (not those of a menu it opened). */
const groupButtons = (e, id) => e.kit.locator(`[data-kit-ui-id="${id}"] .kui-ribbon-group-body button.kui-ribbon-button`)

const list = [
  ['file-menu', async (e) => {
    await e.kit.getByTestId('ribbon-tab-File').click()
    const menu = e.kit.locator('.kui-popover').first()
    await e.until(() => menu.isVisible(), 30)
    const rows = await rowsOf(menu)
    assert.equal(await e.kit.getByTestId('doc-open-palette').count(), 0, 'no row opens the command palette')
    assert(!rows.some((row) => row.text === 'Commands'), `no Commands row: ${rows.map((row) => row.text).join(' | ')}`)
    assert(!rows.some((row) => row.text === 'Info' || row.uiId === 'menu:File/Info'), `no Info submenu: ${rows.map((row) => row.text).join(' | ')}`)
    const options = rows.find((row) => row.uiId === 'menu:File/Options')
    const properties = rows.find((row) => row.testId === 'doc-cmd-file.properties')
    assert(options?.icon && properties?.icon, `Options and Properties have icons: ${JSON.stringify([options, properties])}`)
    assert.notEqual(options.icon, properties.icon, `each its own icon: ${options.icon} / ${properties.icon}`)
    // Properties… holds the file's facts.
    await e.kit.getByTestId('doc-cmd-file.properties').click()
    const dialog = e.kit.getByTestId('doc-properties')
    await e.until(() => dialog.isVisible(), 30)
    const text = await dialog.innerText()
    for (const fact of ['Pages', 'Words', 'Paragraphs', 'Sections', 'Comments', 'Track Changes', 'Encrypted']) assert(text.includes(fact), `Properties shows ${fact}: ${text}`)
    await e.page.keyboard.press('Escape')
    await e.until(async () => !(await dialog.isVisible()), 20)
  }],
  ['palette-key', async (e) => {
    await e.kit.getByTestId('kit-text-sink').focus()
    await e.page.keyboard.press('ControlOrMeta+Alt+Shift+P')
    const field = e.kit.getByTestId('doc-palette-field')
    assert(await e.until(() => field.isVisible(), 30), 'Cmd+Alt+Shift+P opens the command palette')
    await field.press('Escape')
    await e.until(async () => !(await field.isVisible()), 20)
  }],
  ['font-box', async (e) => {
    await e.kit.getByTestId('ribbon-tab-home').click()
    await e.setup('caret.set', { pos: at([0]) })
    assert(await e.until(async () => Boolean((await e.read('format.state'))?.effective?.fontFamilyShown)), 'the title\'s font has no face of its name here')
    const state = (await e.read('format.state'))?.effective
    const holder = e.kit.getByTestId('doc-font-box')
    assert(await e.until(async () => (await e.kit.getByTestId('doc-font').inputValue()) === state.fontFamily), `the box shows ${state.fontFamily}`)
    assert.equal(await holder.getAttribute('data-font-shown'), state.fontFamilyShown, 'the face that draws it here, for tests')
    assert.equal(await holder.getAttribute('title'), `Shown with ${state.fontFamilyShown}`, 'in the box\'s tooltip')
    assert(!(await holder.innerText()).includes(state.fontFamilyShown), `not beside the name: ${await holder.innerText()}`)
  }],
  ['insert-made-only', async (e) => {
    await e.kit.getByTestId('ribbon-tab-insert').click()
    await e.wait(200)
    assert.equal(await e.kit.locator('[data-testid="doc-cmd-insert.icon"], [data-testid="doc-cmd-insert.smartGraphic"]').count(), 0, 'no Icons or Smart graphics buttons')
    const labels = await e.kit.locator('.kui-ribbon-button').evaluateAll((buttons) => buttons.map((button) => button.getAttribute('aria-label') ?? button.textContent.trim()))
    assert(!labels.includes('Icons') && !labels.includes('Smart graphics'), `Insert: ${labels.join(' | ')}`)
    assert(await e.kit.getByTestId('doc-chart-insert').isVisible(), 'Chart stays')
  }],
  ['read-aloud-menu', async (e) => {
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.wait(200)
    const buttons = groupButtons(e, 'menu:Review/Speech')
    assert.equal(await buttons.count(), 1, 'Speech is one button')
    const button = e.kit.getByTestId('doc-read-aloud')
    assert.equal((await button.innerText()).trim(), 'Read Aloud', 'labelled Read Aloud')
    await button.click()
    const menu = e.kit.locator('.kui-ribbon-group-body .kui-popover').first()
    await e.until(() => menu.isVisible(), 30)
    const rows = (await rowsOf(menu)).map((row) => row.text)
    for (const row of ['Read Aloud', 'Play/Pause', 'Previous Sentence', 'Next Sentence', 'Stop Reading', 'Reading Speed', 'Skip Citations and Bibliography']) assert(rows.some((text) => text.startsWith(row)), `the menu has ${row}: ${rows.join(' | ')}`)
    await closeMenus(e)
  }],
  // The engine in a page has no speech program: the player's commands are off, not on and silent.
  ['read-aloud-off', async (e) => {
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.wait(200)
    await e.kit.getByTestId('doc-read-aloud').click()
    const menu = e.kit.locator('.kui-ribbon-group-body .kui-popover').first()
    await e.until(() => menu.isVisible(), 30)
    const rows = await rowsOf(menu)
    assert(rows.length >= 7 && rows.every((row) => row.disabled), `its rows, greyed: ${JSON.stringify(rows.map((row) => [row.text, row.disabled]))}`)
    await closeMenus(e)
  }],
  ['arrange-collapses', async (e) => {
    await e.setup('caret.set', { pos: at([1]) })
    await e.kit.getByTestId('ribbon-tab-layout').click()
    await e.wait(200)
    const buttons = groupButtons(e, 'menu:Layout/Arrange')
    assert(await e.until(async () => (await buttons.count()) === 1), `nothing to arrange: one button (${await buttons.count()})`)
    const arrange = e.kit.getByTestId('doc-arrange')
    assert.equal((await arrange.innerText()).trim(), 'Arrange', 'labelled Arrange')
    await arrange.click()
    const menu = e.kit.locator('.kui-ribbon-group-body .kui-popover').first()
    await e.until(() => menu.isVisible(), 30)
    const rows = await rowsOf(menu)
    assert(rows.length >= 8 && rows.every((row) => row.disabled), `its rows, greyed: ${JSON.stringify(rows.map((row) => [row.text, row.disabled]))}`)
    await closeMenus(e)
    // A picture selected: the whole group.
    await e.setup('image.insert', { data: PNG })
    await e.setup('select.range', { anchor: at([1]), focus: at([1], 1) })
    assert(await e.until(async () => (await e.read('file.selection'))?.text != null), 'the picture is selected')
    await e.kit.getByTestId('ribbon-tab-layout').click()
    assert(await e.until(async () => (await buttons.count()) > 4), `a picture selected: the group's buttons (${await buttons.count()})`)
    assert.equal(await arrange.count(), 0, 'no Arrange menu then')
    assert(await e.kit.getByTestId('doc-cmd-arrange.position').isEnabled(), 'Position can run')
    await e.setup('edit.undo')
    assert(await e.until(async () => (await buttons.count()) === 1), 'the picture gone: one Arrange button again')
  }],
  ['autosave', async (e) => {
    await e.kit.getByTestId('ribbon-tab-home').click()
    const name = await e.page.evaluate(() => {
      const status = document.getElementById('status')?.textContent ?? ''
      const files = [...window.devHost.files.keys()].filter((file) => file.endsWith('.docx'))
      return files.find((file) => status.includes(file)) ?? files[0]
    })
    const version = () => e.page.evaluate((file) => window.devHost.files.get(file)?.version, name)
    const before = await version()
    await e.setup('caret.set', { pos: at([1]) })
    await e.kit.getByTestId('kit-text-sink').focus()
    await e.page.keyboard.type('Saved by itself. ')
    assert(await e.until(async () => (await version()) !== before, 60), `the edit saves without Save (${before} → ${await version()})`)
    assert(await e.until(async () => (await e.kit.getByTestId('doc-save-state').getAttribute('data-state').catch(() => null)) === 'saved', 40), 'and says Saved')
    assert.equal(await e.kit.getByTestId('doc-save').count(), 0, 'no Save button left')
  }],
]

await segments('frame-ui', list, (which) => open({ which, autosave: true }))
