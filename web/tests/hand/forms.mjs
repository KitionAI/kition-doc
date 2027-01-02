// The ribbon's buttons that need something of the person ask for it, in the editor's language:
// node tests/hand/forms.mjs [chromium|webkit] [segment…]
// The editor is Chinese here, so a parameter's name, an id or an English choice shows at once: no dialog has one.
// Vertical Alignment is a menu with the page's present one marked; Quick Parts' Field puts in the field chosen; Insert
// Citation writes a source and cites it, and Cross-reference lists the places there are; a mail merge is started, its
// list typed, its fields chosen from a menu; the equation's and the table's tabs ask too; the kinds of break and the
// margins have names of their own. What only a file could give is grey where the host has no picker, and what nothing
// in the editor does is not offered, on the ribbon or in the command search.
// Cases: regressions/issue-ribbon-buttons-ask, regressions/issue-names-in-the-editors-language.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { makeDocument, open, segments } from './harness.mjs'
import { CATALOGS } from '../../src/strings.ts'

const SAID = CATALOGS['zh-CN']
const NAMES = readFileSync(new URL('../../src/i18n/upstream/zh-hans.tsv', import.meta.url), 'utf8').split('\n').map((line) => line.split('\t'))
const at = (path, off = 0) => ({ story: 'body', path, off })
const han = /\p{Script=Han}/u
/** Words of another language: letters, but for numbers written with them (i, ii, iii) and a standard's name. */
const english = (line) => /[a-z]{3}/i.test(line) && !han.test(line) && !/^[ivx, ]+$|^B5 \(JIS\)$/i.test(line)

/** The Chinese name the phrase catalogue has for `name`. */
const phrase = (name) => NAMES.find((row) => row[1] === name)?.[2]

/** Opens a new document made by `write`, as a person picks a file, the caret at its end. */
async function start(e, write = (run) => run('text.insert', { text: 'Field notes from the north' }), name = 'forms.docx') {
  await e.page.keyboard.press('Escape')
  await e.openFile(name, await makeDocument(name, write))
  await e.setup('caret.docEnd')
  await e.wait(150)
}
const tab = async (e, name) => {
  await e.kit.getByTestId(`ribbon-tab-${name}`).click()
  await e.wait(150)
}
const press = async (e, id) => (await e.ribbon(id)).click()
const rows = (e) => e.kit.locator('[role=menu] [role^=menuitem]').locator('visible=true')
/** Opens the menu button `id`, and answers its rows' texts and which are marked. */
async function menu(e, id) {
  await press(e, id)
  assert(await e.until(async () => (await rows(e).count()) > 0, 30), `${id} opens a menu`)
  await e.wait(200)
  return rows(e).evaluateAll((items) => items.map((item) => ({ text: item.textContent.trim(), marked: item.getAttribute('aria-checked') === 'true' })))
}
const dialog = (e) => e.kit.locator('[role=dialog]').locator('visible=true')
const opens = async (e, what) => assert(await e.until(async () => (await dialog(e).count()) === 1, 40), `${what} asks for what it needs`)
/** What the open dialog says, line by line: its text, its choices, and what its empty fields show. */
const said = (e) =>
  dialog(e).evaluate((box) => [...new Set([...box.innerText.split('\n'), ...[...box.querySelectorAll('option')].map((option) => option.textContent), ...[...box.querySelectorAll('[placeholder]')].map((field) => field.placeholder), ...[...box.querySelectorAll('[aria-label]')].map((field) => field.getAttribute('aria-label'))].map((line) => line.trim()).filter(Boolean))])
const notices = (e) => e.frame().evaluate(() => [...document.querySelectorAll('[class*=toast]')].filter((item) => item.getBoundingClientRect().height > 0).map((item) => item.innerText.trim()).filter(Boolean))
/** The dialog has words, all in Chinese but for the file's own (`own`) and for letters that are the same in every language. */
async function inChinese(e, what, own = /^$/) {
  const lines = await said(e)
  assert(lines.some((line) => han.test(line)), `${what} says what it asks for`)
  const foreign = lines.filter((line) => english(line) && !own.test(line))
  assert.deepEqual(foreign, [], `${what} has no name of a parameter and no English (${foreign.join(' / ')})`)
}
const cancel = async (e) => {
  await e.page.keyboard.press('Escape')
  assert(await e.until(async () => (await dialog(e).count()) === 0, 30), 'Escape closes the dialog')
}
const ok = async (e) => {
  await dialog(e).locator('[data-testid$="-ok"], [data-testid=command-dialog-run]').click()
  assert(await e.until(async () => (await dialog(e).count()) === 0, 40), `OK closes the dialog (${JSON.stringify(await notices(e))})`)
}
const text = async (e, index = 0) => (await e.paragraph(index))?.paragraph?.text ?? ''

/** Each button of these tabs that asks with a form or a window, as it is pressed. */
const ASKS = {
  insert: ['bookmark.insert', 'crossReference.insert'],
  design: ['theme.set', 'theme.colors', 'theme.fonts', 'theme.styleSet', 'theme.paragraphSpacing'],
  references: ['footnote.options', 'citation.insert', 'citation.sources', 'index.markEntry', 'tableOfAuthorities.markCitation'],
  mailings: ['mailMerge.recipients', 'mailMerge.envelopes', 'mailMerge.labels'],
  review: ['spelling.language', 'change.options', 'file.restrictEditing'],
}

const list = [
  ['asked', async (e) => {
    await start(e)
    for (const [name, ids] of Object.entries(ASKS)) {
      await tab(e, name)
      for (const id of ids) {
        await press(e, `doc-cmd-${id}`)
        await opens(e, id)
        await inChinese(e, id)
        await cancel(e)
      }
    }
    assert.deepEqual(await text(e), 'Field notes from the north', 'asking changes nothing')
  }],
  ['alignment', async (e) => {
    await start(e)
    await tab(e, 'layout')
    const before = await menu(e, 'doc-vertical-align')
    assert.equal(before.length, 3, 'the menu has the three places')
    assert(before.every((row) => han.test(row.text)), `in Chinese (${before.map((row) => row.text)})`)
    assert.deepEqual(before.map((row) => row.marked), [true, false, false], 'the page is at the top now')
    await rows(e).nth(1).click()
    assert(await e.until(async () => (await e.read('page.section'))?.verticalAlign === 'center', 30), 'the text stands in the middle of the page')
    assert.deepEqual((await menu(e, 'doc-vertical-align')).map((row) => row.marked), [false, true, false], 'and the menu says so')
    await e.page.keyboard.press('Escape')
    await e.setup('edit.undo')
    assert(await e.until(async () => ((await e.read('page.section'))?.verticalAlign ?? 'top') === 'top', 30), 'one undo step')
  }],
  ['names', async (e) => {
    await start(e)
    await tab(e, 'layout')
    const breaks = (await menu(e, 'doc-breaks')).map((row) => row.text)
    const kinds = ['Page Break', 'Column Break', 'Text Wrapping Break'].map(phrase)
    assert(kinds.every((name) => han.test(name)), 'the catalogue names them')
    assert.deepEqual(breaks.slice(0, 3), kinds, 'each row is a kind of break')
    await e.page.keyboard.press('Escape')
    await tab(e, 'home')
    const levels = (await menu(e, 'doc-multilevel')).map((row) => row.text)
    assert.deepEqual(levels.filter((name) => /level/i.test(name)), [], `the list levels in Chinese (${levels.join(' / ')})`)
    await e.page.keyboard.press('Escape')
    await tab(e, 'layout')
    for (const id of ['doc-margins', 'doc-page-size']) {
      const names = (await menu(e, id)).map((row) => row.text)
      assert.deepEqual(names.filter(english), [], `${id} in Chinese (${names.join(' / ')})`)
      await e.page.keyboard.press('Escape')
    }
  }],
  ['field', async (e) => {
    await start(e)
    await tab(e, 'insert')
    await menu(e, 'doc-quick-parts')
    // The last but one: Field…; after it the document's properties.
    const count = await rows(e).count()
    await rows(e).nth(count - 2).click()
    await opens(e, 'Quick Parts › Field')
    await inChinese(e, 'Field')
    await e.kit.locator('#param-code').selectOption('NUMWORDS')
    await ok(e)
    assert(await e.until(async () => ((await e.paragraph(0))?.paragraph?.objects ?? []).some((object) => object.kind === 'field'), 30), 'the field is in the text')
    // What only a file the host picks could give is grey here (dev.html has no picker).
    assert(await (await e.ribbon('doc-cmd-object.insert')).isDisabled(), 'Object is grey without the host’s file picker')
  }],
  ['cite', async (e) => {
    await start(e)
    await tab(e, 'references')
    await press(e, 'doc-cmd-citation.insert')
    await opens(e, 'Insert Citation')
    await e.kit.getByTestId('doc-sources-author').fill('Ellis, Mara')
    await e.kit.getByTestId('doc-sources-title').fill('Northern Rivers')
    await e.kit.getByTestId('doc-sources-year').fill('2019')
    await ok(e)
    assert(await e.until(async () => /Ellis/.test(await shownText(e)), 30), `the citation is in the text (${await shownText(e)})`)
    await press(e, 'doc-cmd-citation.insert')
    await opens(e, 'Insert Citation again')
    const sources = () => e.kit.getByTestId('doc-sources-source').locator('option').allTextContents()
    assert(await e.until(async () => (await sources()).some((source) => source.includes('Northern Rivers')), 30), `the source written before is offered (${await sources()})`)
    await cancel(e)
  }],
  ['cross-reference', async (e) => {
    await start(e, (run) => {
      run('paragraph.heading1')
      run('text.insert', { text: 'River survey' })
      run('text.newParagraph')
      run('text.insert', { text: 'See ' })
    })
    await tab(e, 'insert')
    await press(e, 'doc-cmd-crossReference.insert')
    await opens(e, 'Cross-reference')
    await inChinese(e, 'Cross-reference', /^River survey$/)
    assert.equal(await e.kit.getByTestId('doc-cross-reference-target').inputValue(), 'River survey', 'the heading is offered')
    await e.kit.getByTestId('doc-cross-reference-to').selectOption('bookmark')
    assert(await e.until(async () => await e.kit.getByTestId('doc-cross-reference-ok').isDisabled(), 30), 'with no bookmark there is nothing to refer to')
    await inChinese(e, 'Cross-reference to a bookmark', /^River survey$/)
    await e.kit.getByTestId('doc-cross-reference-to').selectOption('heading')
    assert(await e.until(async () => await e.kit.getByTestId('doc-cross-reference-ok').isEnabled(), 30), 'the heading again')
    await ok(e)
    assert(await e.until(async () => /See River survey/.test(await shownText(e)), 30), `the reference shows the heading (${await shownText(e)})`)
  }],
  ['merge', async (e) => {
    await start(e, (run) => run('text.insert', { text: 'Dear ' }))
    await tab(e, 'mailings')
    const kinds = await menu(e, 'doc-merge-start')
    assert(kinds.every((row) => han.test(row.text)), 'the kinds of merge are in Chinese')
    assert.equal(kinds.filter((row) => row.marked).length, 1, 'the present one is marked')
    await e.kit.getByTestId('doc-merge-start-letters').click()
    assert(await e.until(async () => (await e.kit.locator('[role=menu]').count()) === 0, 30))
    assert.deepEqual((await menu(e, 'doc-merge-start')).map((row) => row.marked), [true, false, false], 'letters now')
    await e.page.keyboard.press('Escape')
    await press(e, 'doc-cmd-mailMerge.recipients')
    await opens(e, 'Select Recipients')
    await e.kit.getByTestId('doc-recipients-text').fill('Name,City\nIris,Oslo\nNoor,Cairo')
    await ok(e)
    await e.setup('caret.docEnd')
    const fields = await menu(e, 'doc-merge-field')
    assert.equal(fields.map((row) => row.text).join(' / '), 'Name / City', 'the fields are the list’s')
    await rows(e).nth(0).click()
    assert(await e.until(async () => /Name/.test(await shownText(e)), 30), `the field is in the letter (${await shownText(e)})`)
  }],
  ['equation', async (e) => {
    await start(e, (run) => run('text.insert', { text: 'Area ' }))
    await e.setup('equation.insert', { linear: 'a' })
    assert(await e.until(async () => await e.kit.getByTestId('ribbon-tab-equation').isVisible(), 30), 'setup: the caret is in the equation')
    await tab(e, 'equation')
    for (const id of ['doc-equation-structures', 'doc-equation-convert', 'doc-equation-display', 'doc-equation-justify']) {
      const names = (await menu(e, id)).map((row) => row.text)
      assert(names.every((name) => han.test(name)), `${id} in Chinese (${names})`)
      await e.page.keyboard.press('Escape')
    }
    await menu(e, 'doc-equation-structures')
    await rows(e).first().click()
    const linear = async () => ((await e.paragraph(0))?.paragraph?.objects ?? []).find((object) => object.kind === 'equation')?.linear
    assert(await e.until(async () => /\//.test((await linear()) ?? ''), 30), `a fraction is in the equation (${await linear()})`)
  }],
  ['table', async (e) => {
    await start(e)
    await e.setup('table.insert', { rows: 3, columns: 2 })
    for (const [row, word] of [[0, 'Name'], [1, 'Pear'], [2, 'Apple']]) {
      await e.setup('caret.set', { pos: at([1, row, 0, 0]) })
      await e.setup('text.insert', { text: word })
    }
    await e.until(async () => await e.kit.getByTestId('ribbon-tab-tableDesign').isVisible(), 30)
    await tab(e, 'tableDesign')
    const styles = await menu(e, 'doc-table-style')
    assert(styles.length > 0 && styles.every((row) => han.test(row.text)), `the table styles by their Chinese names (${styles.map((row) => row.text)})`)
    await e.page.keyboard.press('Escape')
    await press(e, 'doc-cmd-table.look')
    await opens(e, 'Table Style Options')
    await inChinese(e, 'Table Style Options')
    await cancel(e)
    await tab(e, 'tableLayout')
    for (const id of ['table.split', 'table.autofit', 'table.columnWidth', 'table.rowHeight', 'table.sort', 'table.toText', 'table.formula']) {
      await press(e, `doc-cmd-${id}`)
      await opens(e, id)
      await inChinese(e, id, /^=SUM\(ABOVE\)$/)
      await cancel(e)
    }
    // The first column is 1 to a person, and its header row stays.
    await press(e, 'doc-cmd-table.sort')
    await opens(e, 'Sort')
    assert.equal(await e.kit.locator('#param-column').inputValue(), '1')
    await ok(e)
    const cell = async (row) => (await e.ask('file.paragraph', { path: [1, row, 0, 0] }))?.paragraph?.text
    assert(await e.until(async () => (await cell(1)) === 'Apple', 30), 'sorted')
    assert.deepEqual([await cell(0), await cell(1), await cell(2)], ['Name', 'Apple', 'Pear'])
  }],
  ['grey', async (e) => {
    await start(e)
    const off = async (name, id, want, why) => {
      await tab(e, name)
      const button = e.kit.getByTestId(`doc-cmd-${id}`)
      assert(await e.until(async () => (await button.count()) > 0 && (await button.isDisabled()) === want, 30), `${id} is ${want ? 'grey' : 'there to press'}: ${why}`)
    }
    await e.setup('table.insert', { rows: 3, columns: 2 })
    await e.until(async () => await e.kit.getByTestId('ribbon-tab-tableLayout').isVisible(), 30)
    await off('tableLayout', 'table.merge', true, 'one cell')
    await off('tableLayout', 'table.splitTable', true, 'the first row')
    await off('tableDesign', 'table.deleteStyle', true, 'a style every document has')
    await e.setup('caret.set', { pos: at([1, 1, 0, 0]) })
    await off('tableLayout', 'table.splitTable', false, 'the second row')
    await e.setup('table.selectRow')
    await off('tableLayout', 'table.merge', false, 'two cells')
    await e.setup('header.edit')
    await off('headerFooter', 'headerFooter.next', true, 'one header')
    // A shape in line with the text has no place in the stack until it floats.
    await start(e)
    await e.setup('shape.insert', { kind: 'rectangle', width: 90, height: 60 })
    for (const [wrap, want] of [['inline', true], ['square', false]]) {
      await e.setup('arrange.wrap', { wrap })
      await e.until(async () => await e.kit.getByTestId('ribbon-tab-shapeFormat').isVisible(), 30)
      await tab(e, 'shapeFormat')
      for (const id of ['bring', 'send']) {
        assert(await e.until(async () => (await e.kit.getByTestId(`doc-drawing-${id}`).isDisabled()) === want, 30), `${id} a shape wrapped ${wrap} is ${want ? 'grey' : 'there to press'}`)
      }
    }
  }],
  ['not-offered', async (e) => {
    await start(e)
    for (const [name, ids] of [['design', ['theme.effects', 'theme.setDefault']], ['mailings', ['mailMerge.highlightFields']]]) {
      await tab(e, name)
      assert(await e.until(async () => (await e.kit.locator('.kui-ribbon-group-body button').locator('visible=true').count()) > 3, 30), `${name} shows its buttons`)
      for (const id of ids) assert.equal(await e.kit.getByTestId(`doc-cmd-${id}`).count(), 0, `${id} is not on the ribbon`)
    }
    await e.setup('table.insert', { rows: 2, columns: 2 })
    for (const [name, ids] of [['tableDesign', ['table.borderPainter', 'table.newStyle', 'table.setStyle']], ['tableLayout', ['table.eraser']]]) {
      await e.until(async () => await e.kit.getByTestId(`ribbon-tab-${name}`).isVisible(), 30)
      await tab(e, name)
      assert(await e.until(async () => (await e.kit.locator('.kui-ribbon-group-body button').locator('visible=true').count()) > 3, 30), `${name} shows its buttons`)
      for (const id of ids) assert.equal(await e.kit.getByTestId(`doc-cmd-${id}`).count(), 0, `${id} is not on the ribbon`)
    }
    // An agent has them still.
    assert((await e.ask('theme.effects', { name: 'Studio' })) != null, 'the command stays for agents')
    assert(SAID['field.theme'], 'the names are in the catalogue')
  }],
]

/** The body paragraphs' text as the page shows it: a field with what it shows. */
async function shownText(e) {
  const lines = []
  for (let index = 0; index < (await e.paragraphs()).length; index += 1) {
    const paragraph = (await e.paragraph(index))?.paragraph
    let object = 0
    lines.push((paragraph?.text ?? '').replace(/\uFFFC/g, () => paragraph.objects?.[object++]?.result ?? ''))
  }
  return lines.join('\n')
}

await segments('forms', list, (which) => open({ which, query: 'locale=zh-CN', width: 1900 }))
