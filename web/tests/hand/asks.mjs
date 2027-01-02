// What the editor asks a person for shows how things are, and what is chosen is what is done:
// node tests/hand/asks.mjs [chromium|webkit] [segment…]
// A form opens on the document's present setting, and on none it does not know; OK without a change changes nothing.
// A cross-reference goes to the heading that was chosen, of two with the same words too; two sources of one author and
// year stay two; Labels are made for each recipient; a list is read from a file whatever its letters are written in; a
// suggestion is decided with the caret in it; an edited comment keeps whom it mentions; any field code can be written; a
// saved part can be deleted; Change Picture puts the file's picture in the place of the other; Corrections with nothing
// filled in leaves the picture, and Position takes two numbers alone. The lists another program made, a bibliography and
// an index, stay as they are when a source changes and on an update, and words typed after them too; a notice says so.
// Kition's own bibliography follows a changed source until a person changes it by hand; then it stays, a notice says so,
// and Update Field writes it anew.
// Cases: regressions/issue-forms-show-what-is-so, issue-cross-reference-target, issue-sources-replaced,
// issue-labels-for-recipients, issue-recipients-file-encoding, issue-edit-comment-mentions,
// issue-suggestion-at-the-caret, issue-codes-and-parts-by-hand, issue-change-picture-by-hand,
// issue-lists-of-other-programs, issue-corrections-by-nothing, issue-picture-place-by-numbers.
import assert from 'node:assert/strict'
import { crc32 } from 'node:zlib'
import { makeDocument, open, segments } from './harness.mjs'

const at = (path, off = 0) => ({ story: 'body', path, off })
/** A 1 by 1 picture, and one of 8 by 8 red pixels. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='
const OTHER = 'iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEUlEQVR42mM4ISeHFTEMLQkAkL9BAc9woTwAAAAASUVORK5CYII='

/** A file's parts as an archive, none of them packed. */
function archive(parts) {
  const number = (size, value) => Buffer.from([0, 8, 16, 24].slice(0, size).map((bits) => (value >>> bits) & 255))
  const [files, entries] = [[], []]
  let at = 0
  for (const [name, text] of Object.entries(parts)) {
    const data = Buffer.from(text)
    const about = Buffer.concat([number(2, 20), Buffer.alloc(8), number(4, crc32(data)), number(4, data.length), number(4, data.length), number(2, name.length), number(2, 0)])
    files.push(Buffer.from('PK\x03\x04'), about, Buffer.from(name), data)
    entries.push(Buffer.from('PK\x01\x02'), number(2, 20), about, Buffer.alloc(10), number(4, at), Buffer.from(name))
    at += 30 + name.length + data.length
  }
  const list = Buffer.concat(entries)
  const count = number(2, Object.keys(parts).length)
  return Buffer.concat([...files, list, Buffer.from('PK\x05\x06'), Buffer.alloc(4), count, count, number(4, list.length), number(4, at), Buffer.alloc(2)])
}

/** A .docx as another program writes one: two cited sources, and a bibliography and an index whose entries have that program's styles. */
function theirs() {
  const office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
  const relations = (...list) => `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${list.map(([kind, target], index) => `<Relationship Id="rId${index + 1}" Type="${office}/${kind}" Target="${target}"/>`).join('')}</Relationships>`
  const text = (words) => `<w:r><w:t xml:space="preserve">${words}</w:t></w:r>`
  const begin = (code) => `<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> ${code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>`
  const end = '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
  const field = (code, result) => begin(code) + text(result) + end
  const styles = ['Bibliography', 'Index1', 'Index2'].map((id) => `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${id.replace(/^Index/, 'index ')}"/></w:style>`)
  const para = (style, inside) => `<w:p>${style ? `<w:pPr><w:pStyle w:val="${style}"/></w:pPr>` : ''}${inside}</w:p>`
  const source = (tag, last, first, title, year) =>
    `<b:Source><b:Tag>${tag}</b:Tag><b:SourceType>Book</b:SourceType><b:Author><b:Author><b:NameList><b:Person><b:Last>${last}</b:Last><b:First>${first}</b:First></b:Person></b:NameList></b:Author></b:Author><b:Title>${title}</b:Title><b:Year>${year}</b:Year><b:Publisher>Harbor Books</b:Publisher></b:Source>`
  const body = [
    para('', text('Ports grow ') + field('CITATION Riv19', '(Rivera, 2019)') + field('XE "Tides"', '')),
    para('', text('and shrink ') + field('CITATION Che21', '(Chen, 2021)') + field('XE "Tides:low"', '')),
    para('Bibliography', begin('BIBLIOGRAPHY') + text('Chen, M. (2021). Shared Spaces. Portland: Harbor Books.')),
    para('Bibliography', text('Rivera, A. (2019). Harbors. Portland: Harbor Books.')),
    para('', end),
    para('Index1', begin('INDEX') + text('Tides, 8')),
    para('Index2', text('low, 9')),
    para('', end + text('The end.')),
  ]
  const b = 'http://schemas.openxmlformats.org/officeDocument/2006/bibliography'
  const w = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
  const part = (name, kind) => `<Override PartName="/word/${name}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.${kind}+xml"/>`
  return archive({
    '[Content_Types].xml': `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${part('document', 'document.main')}${part('styles', 'styles')}</Types>`,
    '_rels/.rels': relations(['officeDocument', 'word/document.xml']),
    'word/document.xml': `<w:document ${w}><w:body>${body.join('')}</w:body></w:document>`,
    'word/_rels/document.xml.rels': relations(['styles', 'styles.xml'], ['customXml', '../customXml/item1.xml']),
    'word/styles.xml': `<w:styles ${w}>${styles.join('')}</w:styles>`,
    'customXml/item1.xml': `<b:Sources StyleName="APA" xmlns:b="${b}">${source('Riv19', 'Rivera', 'Alex', 'Harbors', '2019')}${source('Che21', 'Chen', 'Mei', 'Shared Spaces', '2021')}</b:Sources>`,
  })
}

/** Opens a new document made by `write`, as a person picks a file, the caret at its end. */
async function start(e, write = (run) => run('text.insert', { text: 'Field notes from the north' }), name = 'asks.docx') {
  await e.page.keyboard.press('Escape')
  await e.openFile(name, await makeDocument(name, write))
  await e.setup('caret.docEnd')
  await e.wait(150)
}
const tab = async (e, name) => {
  await e.until(async () => await e.kit.getByTestId(`ribbon-tab-${name}`).isVisible(), 30)
  await e.kit.getByTestId(`ribbon-tab-${name}`).click()
  await e.wait(150)
}
const press = async (e, id) => (await e.ribbon(id)).click()
const field = (e, name) => e.kit.locator(`#param-${name}`)
const dialog = (e) => e.kit.locator('[role=dialog]').locator('visible=true')
/** Presses the button `id` of the tab `name`, which opens a window. */
async function asks(e, name, id) {
  await tab(e, name)
  await press(e, `doc-cmd-${id}`)
  assert(await e.until(async () => (await dialog(e).count()) === 1, 40), `${id} opens a window`)
}
const okButton = (e) => dialog(e).locator('[data-testid$="-ok"], [data-testid=command-dialog-run]')
const ok = async (e) => {
  await okButton(e).click()
  assert(await e.until(async () => (await dialog(e).count()) === 0, 50), 'OK closes the window')
}
const cancel = async (e) => {
  await e.page.keyboard.press('Escape')
  assert(await e.until(async () => (await dialog(e).count()) === 0, 30), 'Escape closes the window')
}
const revision = async (e) => (await e.details()).documentRevision
const now = async (e) => (await e.details()).now
const rows = (e) => e.kit.locator('[role=menu] [role^=menuitem]').locator('visible=true')
const notices = (e) => e.frame().evaluate(() => [...document.querySelectorAll('[class*=toast]')].filter((item) => item.getBoundingClientRect().height > 0).map((item) => item.innerText.trim()).filter(Boolean))
const objects = async (e, index = 0) => (await e.paragraph(index))?.paragraph?.objects ?? []
/** The text of body paragraph `index`, its fields with what they show. */
async function shown(e, index) {
  const paragraph = (await e.paragraph(index))?.paragraph
  let object = 0
  return (paragraph?.text ?? '').replace(/\uFFFC/g, () => paragraph.objects?.[object++]?.result ?? '')
}
/** Puts a file beside the document, and has the host's picker answer with it next. */
const picks = (e, name, bytes) => e.page.evaluate(([path, list]) => {
  window.devHost.files.set(path, { bytes: Uint8Array.from(list).buffer, version: 1 })
  window.devHost.scriptHostPick(path)
}, [name, [...bytes]])

const list = [
  ['settings', async (e) => {
    await start(e)
    for (const [name, id, param, command, value, key] of [
      ['design', 'theme.set', 'name', 'theme.set', 'Studio', 'theme'],
      ['design', 'theme.colors', 'name', 'theme.colors', 'Gallery', 'themeColors'],
      ['design', 'theme.paragraphSpacing', 'value', 'theme.paragraphSpacing', 'double', 'paragraphSpacing'],
      ['review', 'file.restrictEditing', 'mode', 'file.restrictEditing', 'readOnly', 'restriction'],
    ]) {
      await e.setup(command, { [param]: value })
      assert(await e.until(async () => (await now(e))[key] === value, 30), `setup: ${id}`)
      await asks(e, name, id)
      assert.equal(await field(e, param).inputValue(), value, `${id} opens on what the document has`)
      await ok(e)
      assert.equal((await now(e))[key], value, `${id}: looking and pressing Run leaves it`)
    }
    await e.setup('file.restrictEditing', { mode: 'none' })
    // A style set leaves nothing to read it by: the form says so, and waits for a choice.
    await asks(e, 'design', 'theme.styleSet')
    assert.equal(await field(e, 'name').inputValue(), '', 'no style set is shown as the present one')
    assert(await okButton(e).isDisabled(), 'nothing is set until one is chosen')
    await field(e, 'name').selectOption('lines')
    assert(await okButton(e).isEnabled())
    await cancel(e)
  }],
  ['language', async (e) => {
    await start(e)
    await e.setup('edit.selectAll')
    await e.setup('spelling.language', { lang: 'uk-UA', noProof: true })
    await asks(e, 'review', 'spelling.language')
    assert.equal(await field(e, 'lang').inputValue(), 'uk-UA')
    assert.match(await field(e, 'lang').locator('option:checked').textContent(), /Ukrainian/)
    assert(await field(e, 'noProof').isChecked(), 'the text is not checked')
    await field(e, 'lang').selectOption('et-EE')
    await ok(e)
    const text = async () => (await e.read('format.state'))?.effective
    assert(await e.until(async () => (await text())?.language === 'et-EE', 30), `the text is Estonian (${JSON.stringify(await text())})`)
    // Two languages, one part checked and one not: neither is changed by what is not chosen.
    await e.setup('select.range', { anchor: at([0], 0), focus: at([0], 5) })
    await e.setup('spelling.language', { lang: 'de-DE', noProof: false })
    await e.setup('edit.selectAll')
    await asks(e, 'review', 'spelling.language')
    assert.deepEqual([await field(e, 'lang').inputValue(), await field(e, 'noProof').inputValue()], ['', ''], 'the form does not know')
    assert(await okButton(e).isDisabled())
    await field(e, 'lang').selectOption('fr-FR')
    await ok(e)
    assert(await e.until(async () => (await text())?.language === 'fr-FR', 30))
    await e.setup('select.range', { anchor: at([0], 0), focus: at([0], 5) })
    assert(await e.until(async () => (await text())?.proofing === true, 30), 'the first part is checked still')
    await e.setup('select.range', { anchor: at([0], 6), focus: at([0], 10) })
    assert(await e.until(async () => (await text())?.proofing === false, 30), 'and the rest is not')
  }],
  ['alt-text', async (e) => {
    await start(e, (run) => {
      run('text.insert', { text: 'Before ' })
      run('edit.selectAll')
      run('comment.add', { body: 'Check this' })
      run('caret.docEnd')
      run('image.insert', { data: PICTURE })
      run('image.altText', { text: 'A river at dusk' })
    })
    const described = async () => (await objects(e)).map((object) => object.altText).filter((text) => text !== undefined)
    assert.deepEqual(await described(), ['A river at dusk'], 'setup')
    await e.setup('caret.docEnd')
    await e.until(async () => await e.kit.getByTestId('ribbon-tab-pictureFormat').isVisible(), 30)
    await asks(e, 'pictureFormat', 'image.altText')
    assert.equal(await field(e, 'text').inputValue(), 'A river at dusk', 'the picture after the comment’s mark is the one read')
    await ok(e)
    assert.deepEqual(await described(), ['A river at dusk'], 'its description stays')
    await asks(e, 'pictureFormat', 'image.altText')
    await field(e, 'text').fill('')
    await ok(e)
    assert(await e.until(async () => (await described()).join() === '', 30), 'taken out by hand it is empty')
    const before = await revision(e)
    await asks(e, 'pictureFormat', 'image.altText')
    await ok(e)
    await e.wait(300)
    assert.equal(await revision(e), before, 'an empty window over no description changes nothing')
  }],
  ['headings', async (e) => {
    await start(e, (run) => {
      for (const text of ['Results and discussion', 'Results', 'Results']) {
        run('paragraph.heading1')
        run('text.insert', { text })
        run('text.newParagraph')
        run('text.insert', { text: 'Words of the part.' })
        run('page.insertBreak')
        run('text.newParagraph')
      }
      run('text.insert', { text: 'See page ' })
    })
    const last = (await e.paragraphs()).length - 1
    const refer = async (choose) => {
      await asks(e, 'insert', 'crossReference.insert')
      const target = e.kit.getByTestId('doc-cross-reference-target')
      assert(await e.until(async () => (await target.locator('option').count()) === 3, 30), 'three headings, two of them alike')
      await choose(target)
      await e.kit.getByTestId('doc-cross-reference-show').selectOption('page')
      await ok(e)
      await e.setup('caret.docEnd')
      await e.setup('text.insert', { text: ', ' })
    }
    await refer((target) => target.selectOption({ index: 1 }))
    await refer((target) => target.selectOption({ index: 2 }))
    await refer((target) => target.selectOption({ index: 0 }))
    assert(await e.until(async () => (await shown(e, last)).includes('See page 2, 3, 1,'), 30), `each goes to the heading chosen (${await shown(e, last)})`)
  }],
  ['sources', async (e) => {
    await start(e)
    for (const title of ['Northern Rivers', 'Southern Rivers']) {
      await asks(e, 'references', 'citation.insert')
      await e.kit.getByTestId('doc-sources-source').selectOption('')
      await e.kit.getByTestId('doc-sources-author').fill('Ellis, Mara')
      await e.kit.getByTestId('doc-sources-title').fill(title)
      await e.kit.getByTestId('doc-sources-year').fill('2019')
      await ok(e)
      await e.setup('caret.docEnd')
    }
    const titles = async () => ((await e.read('citation.sources')) ?? []).map((source) => source.title)
    assert(await e.until(async () => (await titles()).join() === 'Northern Rivers,Southern Rivers', 30), `both are in the list (${await titles()})`)
    const cited = (await objects(e)).filter((object) => object.kind === 'citation' || object.kind === 'field')
    assert.equal(new Set(cited.map((object) => JSON.stringify(object.tag ?? object.code ?? object.instr))).size, 2, `two citations of two sources (${JSON.stringify(cited)})`)
    // The first one written anew stays first, and its citation says the new year.
    await asks(e, 'references', 'citation.sources')
    await e.kit.getByTestId('doc-sources-source').selectOption({ index: 1 })
    await e.kit.getByTestId('doc-sources-year').fill('2021')
    await ok(e)
    assert(await e.until(async () => /2021[^]*2019/.test(await shown(e, 0)), 30), `the citation in the text follows (${await shown(e, 0)})`)
    assert.deepEqual(await titles(), ['Northern Rivers', 'Southern Rivers'], 'in its place')
  }],
  ['lists-of-another-program', async (e) => {
    await e.page.keyboard.press('Escape')
    await e.openFile('theirs.docx', theirs())
    const text = async () => (await Promise.all((await e.paragraphs()).map((_, index) => shown(e, index)))).join('\n')
    let now = await text()
    assert(/Rivera, A\. \(2019\)\. Harbors\./.test(now) && now.includes('Tides, 8'), `setup: the lists are there (${now})`)
    const was = await revision(e)
    const source = async (change) => {
      await asks(e, 'references', 'citation.sources')
      await e.kit.getByTestId('doc-sources-source').selectOption({ index: 1 })
      for (const [name, value] of Object.entries(change)) await e.kit.getByTestId(`doc-sources-${name}`).fill(value)
      await ok(e)
      await e.wait(300)
    }
    const told = async (what, notice) => assert(await e.until(async () => (await notices(e)).some((text) => notice.test(text)), 50), `${what}: the person is told (${JSON.stringify(await notices(e))})`)
    await source({})
    assert.deepEqual([await text(), await revision(e)], [now, was], 'OK on a source as it is changes nothing')
    await source({ title: 'Harbors and Ports', year: '2020' })
    now = now.replace('(Rivera, 2019)', '(Rivera, 2020)')
    assert(await e.until(async () => (await text()) === now, 30), `its citation follows, and no list (${await text()})`)
    await told('a changed source', /Not updated: the bibliography\./)
    // The empty line after the bibliography, where its field ended, is the person's.
    const line = await e.textPoint(4)
    await e.page.mouse.click(line.x, line.y)
    await e.page.keyboard.type('Written after the list.')
    now = now.replace('Books.\n\n', 'Books.\nWritten after the list.\n')
    assert(await e.until(async () => (await text()) === now, 30), `setup: words after the list (${await text()})`)
    await source({ title: 'Harbors Once More' })
    await tab(e, 'references')
    await press(e, 'doc-cmd-index.update')
    await told('an update', /Not updated: the bibliography and the index\./)
    assert(!(await notices(e)).some((notice) => notice.includes('up to date')), 'and not that they are up to date')
    assert.equal(await text(), now, 'the lists and the words after them stay')
  }],
  ['bibliography-changed-by-hand', async (e) => {
    await start(e, (run) => {
      run('citation.insert', { source: { tag: 'Riv19', author: 'Rivera, Alex', title: 'Harbors', year: '2019', publisher: 'Harbor Books' } })
      run('citation.insert', { source: { tag: 'Che21', author: 'Chen, Mei', title: 'Shared Spaces', year: '2021', publisher: 'Harbor Books' } })
      run('bibliography.insert', {})
      run('select.text', { text: 'Shared Spaces' })
    }, 'bibliography.kdoc')
    const text = async () => (await Promise.all((await e.paragraphs()).map((_, index) => shown(e, index)))).join('\n')
    const entry = (title) => `Rivera, A. (2019). ${title}. Harbor Books.`
    const change = async (title) => {
      await asks(e, 'references', 'citation.sources')
      await e.kit.getByTestId('doc-sources-source').selectOption({ index: 1 })
      await e.kit.getByTestId('doc-sources-title').fill(title)
      await ok(e)
    }
    const told = async () => (await notices(e)).some((notice) => /changed by hand.*Update Field/.test(notice))
    await change('Harbors and Ports')
    assert(await e.until(async () => (await text()).includes(entry('Harbors and Ports')), 50), `nobody changed it, so it follows (${await text()})`)
    assert(!await told(), 'with nothing to tell')
    await e.setup('select.text', { text: 'Shared Spaces' })
    await e.page.keyboard.press('ControlOrMeta+i')
    const italic = async () => (await e.read('format.state'))?.effective?.italic === true
    assert(await e.until(italic, 30), 'setup: a title in italics')
    const was = await text()
    await change('Harbors Once More')
    assert(await e.until(told, 50), `the person is told (${JSON.stringify(await notices(e))})`)
    assert(!(await notices(e)).some((notice) => notice.includes('another program')), 'and of no other program')
    assert.equal(await text(), was, 'not a word of it is another one')
    await e.setup('select.text', { text: 'Shared Spaces' })
    assert(await italic(), 'the title is in italics still')
    await tab(e, 'references')
    await press(e, 'doc-cmd-field.updateAll')
    assert(await e.until(async () => (await text()).includes(entry('Harbors Once More')), 50), `an update writes it anew (${await text()})`)
  }],
  ['labels', async (e) => {
    await start(e)
    await e.setup('mailMerge.recipients', { csv: 'First Name,City\nIris,Oslo\nNoor,Cairo' })
    await asks(e, 'mailings', 'mailMerge.labels')
    assert.equal(await e.kit.getByTestId('doc-labels-on').inputValue(), 'recipients', 'a label for each recipient, where there is a list')
    await ok(e)
    const text = async () => JSON.stringify((await e.ask('file.text', {})) ?? '')
    assert(await e.until(async () => /Iris[^]*Oslo[^]*Noor[^]*Cairo/.test(await text()), 50), `each has one (${(await text()).slice(0, 200)})`)
    await asks(e, 'mailings', 'mailMerge.labels')
    await e.kit.getByTestId('doc-labels-on').selectOption('text')
    assert(await okButton(e).isDisabled(), 'the same text has to be written')
    await e.kit.getByTestId('doc-labels-text').fill('North hall')
    await ok(e)
    assert(await e.until(async () => (await text()).split('North hall').length === 31, 50), 'on each of the thirty labels')
  }],
  ['recipients-file', async (e) => {
    await start(e)
    // The same list of two people and their cities, in Chinese: as GBK, and as UTF-16.
    const gbk = Buffer.from('d0d5c3fb2cb3c7cad00ac0eec0d72cc9cfbaa30abaabc3b7c3b72cb1b1bea90a', 'hex')
    const want = { headers: ['\u59D3\u540D', '\u57CE\u5E02'], rows: [['\u674E\u96F7', '\u4E0A\u6D77'], ['\u97E9\u6885\u6885', '\u5317\u4EAC']] }
    const utf16 = Buffer.from(`\uFEFF${[want.headers, ...want.rows].map((row) => row.join(',')).join('\n')}\n`, 'utf16le')
    for (const [name, bytes] of [['people-gbk.csv', gbk], ['people-utf16.csv', utf16]]) {
      await e.setup('mailMerge.recipients', { csv: 'Name\nNobody' })
      await picks(e, name, bytes)
      await asks(e, 'mailings', 'mailMerge.recipients')
      await e.kit.getByTestId('doc-recipients-file').click()
      assert(await e.until(async () => (await e.kit.getByTestId('doc-recipients-chosen').innerText()).includes(name), 30), `${name} is chosen`)
      assert.deepEqual(((await e.read('mailMerge.editRecipients')) ?? {}).headers, ['Name'], 'the list there is stays until OK')
      await ok(e)
      assert(await e.until(async () => (await now(e)).recipients === 2, 30), `${name} has two recipients`)
      assert.deepEqual(await e.read('mailMerge.editRecipients'), want, name)
    }
  }],
  ['merge-kind', async (e) => {
    const marked = async () => {
      await tab(e, 'mailings')
      await press(e, 'doc-merge-start')
      assert(await e.until(async () => (await rows(e).count()) === 3, 30), 'the menu of kinds')
      const states = await rows(e).evaluateAll((items) => items.map((item) => item.getAttribute('aria-checked') === 'true'))
      await e.page.keyboard.press('Escape')
      await e.until(async () => (await e.kit.locator('[role=menu]').count()) === 0, 30)
      return states
    }
    await start(e)
    assert.deepEqual(await marked(), [false, false, true], 'an ordinary document')
    await e.setup('mailMerge.start', { kind: 'directory' })
    assert.deepEqual(await marked(), [false, true, false], 'what anybody else chose shows')
    await start(e, undefined, 'another.docx')
    assert.deepEqual(await marked(), [false, false, true], 'another document has a merge of its own')
  }],
  ['suggestion', async (e) => {
    await start(e, (run) => run('text.insert', { text: 'One two three' }))
    for (const [id, want] of [['comment.reject', 'One two three'], ['comment.accept', 'One 2 three']]) {
      await e.setup('select.range', { anchor: at([0], 4), focus: at([0], 7) })
      await e.setup('comment.add', { body: 'Shorter', suggest: { text: '2' } })
      await tab(e, 'review')
      await e.setup('caret.docEnd')
      const button = await e.ribbon(`doc-cmd-${id}`)
      assert(await e.until(async () => await button.isDisabled(), 30), `${id} has nothing to decide at the end of the text`)
      await e.setup('caret.set', { pos: at([0], 6) })
      assert(await e.until(async () => await button.isEnabled(), 30), `${id} decides the suggestion the caret is in`)
      await button.click()
      assert(await e.until(async () => await button.isDisabled(), 30), 'it is decided')
      await e.setup('change.acceptAll')
      assert(await e.until(async () => (await e.paragraphs())[0].replace(/\uFFFC/g, '') === want, 30), `${id} leaves “${await e.paragraphs()}”`)
    }
  }],
  ['comment-words', async (e) => {
    await start(e)
    await e.setup('select.range', { anchor: at([0], 0), focus: at([0], 5) })
    const mention = (body) => [{ person: 'user:ann', name: 'Ann Lee', start: body.indexOf('@'), length: 8 }]
    await e.setup('comment.add', { body: 'Ask @Ann Lee today', mentions: mention('Ask @Ann Lee today') })
    const thread = async () => ((await e.read('comment.list')) ?? [])[0]
    assert(await e.until(async () => (await thread())?.comments?.length === 1, 30), 'setup')
    await e.setup('comment.reply', { id: (await thread()).id, body: 'Or @Ann Lee tomorrow', mentions: mention('Or @Ann Lee tomorrow') })
    await tab(e, 'review')
    const panel = e.kit.getByTestId('doc-comments-panel')
    if (!(await panel.isVisible().catch(() => false))) await press(e, 'doc-cmd-view.comments').catch(() => e.kit.getByTestId('doc-comments').click())
    await e.kit.getByTestId('doc-comments-panel-thread').first().click()
    const button = await e.ribbon('doc-cmd-comment.edit')
    assert(await e.until(async () => await button.isEnabled(), 30), 'one’s own comment can be written anew')
    await button.click()
    assert(await e.until(async () => (await dialog(e).count()) === 1, 40), 'Edit Comment opens a window')
    const body = e.kit.getByTestId('doc-comment-body')
    assert.equal(await body.inputValue(), 'Or @Ann Lee tomorrow', 'the last one written')
    await body.fill('Or rather @Ann Lee on Friday')
    await ok(e)
    const said = async () => (await thread()).comments.map((comment) => [comment.body, (comment.mentions ?? []).map(({ name, start }) => `${name} ${start}`).join()])
    assert(await e.until(async () => (await said())[1][0] === 'Or rather @Ann Lee on Friday', 30), `the reply has its new words (${JSON.stringify(await said())})`)
    assert.deepEqual(await said(), [['Ask @Ann Lee today', 'Ann Lee 4'], ['Or rather @Ann Lee on Friday', 'Ann Lee 10']], 'and mentions whom it did')
    // The first of the two, by its words.
    await button.click()
    await e.kit.getByTestId('doc-comment-which').selectOption({ index: 0 })
    await body.fill('Ask somebody else')
    await ok(e)
    assert(await e.until(async () => (await said())[0].join('|') === 'Ask somebody else|', 30), `the first says and mentions nobody (${JSON.stringify(await said())})`)
  }],
  ['field-code', async (e) => {
    await start(e)
    await tab(e, 'insert')
    await press(e, 'doc-quick-parts')
    await rows(e).nth((await rows(e).count()) - 2).click()
    assert(await e.until(async () => (await dialog(e).count()) === 1, 40), 'Field opens a window')
    await e.kit.getByTestId('doc-field-kind').selectOption('written')
    assert(await okButton(e).isDisabled(), 'a code has to be written')
    await e.kit.getByTestId('doc-field-code').fill('SEQ Figure')
    await ok(e)
    assert(await e.until(async () => (await shown(e, 0)).endsWith('north1'), 30), `the field is in the text, and shows what it is (${await shown(e, 0)})`)
  }],
  ['delete-part', async (e) => {
    await start(e)
    await e.setup('edit.selectAll')
    await e.setup('quickPart.insert', { save: 'Opening' })
    await e.setup('quickPart.insert', { save: 'Closing' })
    await e.setup('caret.docEnd')
    const parts = async () => (await e.read('quickPart.insert'))?.parts
    assert(await e.until(async () => (await parts())?.length === 2, 30), 'setup')
    await tab(e, 'insert')
    await press(e, 'doc-quick-parts')
    await e.kit.getByTestId('doc-delete-saved-part').click()
    await e.kit.getByTestId('doc-delete-part-name').selectOption({ label: 'Opening' })
    await ok(e)
    assert(await e.until(async () => JSON.stringify(await parts()) === '["Closing"]', 30), `the one chosen is gone (${JSON.stringify(await parts())})`)
  }],
  ['corrections', async (e) => {
    await start(e, (run) => run('image.insert', { data: PICTURE }))
    assert(await e.until(() => e.kit.getByTestId('ribbon-tab-pictureFormat').isVisible(), 30), 'setup: the picture is the one meant')
    const before = [await objects(e), await revision(e)]
    // Corrections has no button: the command search has it.
    await e.kit.getByTestId('kit-text-sink').focus()
    await e.page.keyboard.press('ControlOrMeta+Alt+Shift+P')
    await e.kit.getByTestId('doc-palette-field').fill('Corrections')
    await e.wait(200)
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await field(e, 'brightness').count()) === 1, 40), 'Corrections opens a window')
    await ok(e)
    await e.wait(300)
    assert.deepEqual([await objects(e), await revision(e)], before, 'corrected by nothing it is the picture it was')
  }],
  ['picture-place', async (e) => {
    await start(e, (run) => {
      run('text.insert', { text: 'A paragraph beside the picture.' })
      run('image.insert', { data: PICTURE })
      run('arrange.wrap', { wrap: 'square' })
      run('arrange.position', { preset: 'topRight' })
    })
    await e.until(async () => (await e.details()).picture != null, 30)
    await asks(e, 'layout', 'arrange.position')
    assert.equal(await field(e, 'preset').inputValue(), '', 'no place is chosen')
    await field(e, 'x').fill('30')
    await field(e, 'y').fill('40')
    await ok(e)
    const picture = async () => (await objects(e)).find((object) => object.kind === 'image')
    const place = async () => ((object) => [object?.float?.x, object?.float?.y])(await picture())
    assert(await e.until(async () => (await place()).join() === '30,40', 30), `it is where the numbers say (${JSON.stringify(await picture())})`)
  }],
  ['change-picture', async (e) => {
    await start(e, (run) => {
      run('text.insert', { text: 'A paragraph beside the picture.' })
      run('image.insert', { data: PICTURE })
      run('image.size', { width: 160, height: 100, lockAspect: false })
      run('arrange.wrap', { wrap: 'square' })
      run('arrange.position', { preset: 'topRight' })
      run('image.altText', { text: 'A river' })
    })
    const picture = async () => (await objects(e)).find((object) => object.kind === 'image')
    const before = await picture()
    assert(before && before.width === 160 && before.height === 100, `setup: a picture of its own size (${JSON.stringify(before)})`)
    await e.until(async () => (await e.details()).picture != null, 30)
    await tab(e, 'pictureFormat')
    await picks(e, 'other.png', Buffer.from(OTHER, 'base64'))
    const asked = await e.page.evaluate(() => window.devHost.hostPicks.length)
    await press(e, 'doc-picture')
    assert(await e.until(async () => (await picture())?.media !== before.media, 50), `the picture is the file’s (${JSON.stringify(await picture())})`)
    assert.equal(await e.page.evaluate(() => window.devHost.hostPicks.length), asked + 1, 'the host’s picker asked once')
    const { media: _, ...kept } = before
    const { media: __, ...has } = await picture()
    assert.deepEqual(has, kept, 'its size, its place, its wrapping and its description stay')
    await e.page.keyboard.press('ControlOrMeta+z')
    assert(await e.until(async () => (await picture())?.media === before.media, 50), 'one Undo brings the other back')
  }],
]

await segments('asks', list, (which) => open({ which, width: 1900 }))
