// The engine comes in packs (engine-packs.json): who only looks at a document, or may comment on it, gets the
// first alone; who edits it sees it before the others came, and what is typed and saved meanwhile is done in its
// order once they did, also in a document others edit too.
//   node tests/packs.mjs <chromium|webkit>
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
/** The packs asked for, in order; while `held` is set the server has none of them, or not the one it names. */
let asked = []
let held = false
/** What the server says of a pack that is `held`: that it cannot now, or (404) that it has it no more. */
let answer = 503
const packs = {
  name: 'packs',
  configureServer(server) {
    server.middlewares.use((request, response, next) => {
      const pack = /\/engine\/(edit|rare)-[0-9a-f]+\.wasm/.exec(request.url ?? '')?.[1]
      if (!pack) return next()
      asked.push(pack)
      if (held !== true && held !== pack) return next()
      response.statusCode = answer
      response.end()
    })
  },
}
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, plugins: [packs], server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const PATH = 'Sample.docx'
const file = (page) => page.evaluate((path) => {
  const { version, bytes } = window.devHost.files.get(path)
  return { version, bytes: [...new Uint8Array(bytes)] }
}, PATH)
/** What the editor says of its document: how often it changed, and whether that is saved. */
const state = (page) => page.evaluate(() => window.devHost.connection().state())
const bodyText = (page) => page.evaluate(async () => {
  const { completed } = await window.devHost.connection().ai.run([{ command: 'file.inspect', params: {} }], false, { origin: 'system' })
  return completed[0].result.blocks.map((block) => block.text).join('\n')
})
async function until(page, check, what) {
  for (let tries = 0; tries < 200; tries += 1) {
    if (await check().catch(() => false)) return
    await page.waitForTimeout(100)
  }
  throw new Error(`timed out: ${what}`)
}

/** A page of the web that is nearly all a table. */
const WEB = `<!doctype html><html><head><title>Page</title></head><body><table border="1">${'<tr><td>one</td><td>two</td></tr>'.repeat(20)}</table></body></html>`

/** One in another encoding, and one with pictures of every kind a page may have. */
const { pictures, pages } = JSON.parse(readFileSync(new URL('../scripts/engine-samples.json', import.meta.url), 'utf8'))
const OTHERS = {
  'Chinese.html': Buffer.from(pages.gb18030, 'base64'),
  'Pictures.html': Buffer.from(Object.entries(pictures).map(([name, data]) => `<p><img alt="" src="data:image/${name.split('.').at(-1)};base64,${data}"></p>`).join('')),
}

/** Opens the sample in a page of its own and waits until its first page is drawn. */
async function opened(query) {
  asked = []
  const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
  await page.addInitScript(() => window.localStorage.setItem('kit.doc.autosave', 'off'))
  await page.goto(`${origin}/dev.html?locale=en-US${query}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.match(/ open in |: revision /), null, { timeout: 60_000 })
  const surface = page.frameLocator('#kit').getByTestId('kit-canvas-surface')
  const ink = () => surface.evaluate((canvas) => {
    const pixels = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data
    let dark = 0
    for (let at = 0; at < pixels.length; at += 4) if (pixels[at + 3] > 200 && pixels[at] + pixels[at + 1] + pixels[at + 2] < 420) dark += 1
    return dark
  })
  await assert.doesNotReject(async () => {
    for (let tries = 0; (await ink()) < 200; tries += 1) {
      if (tries > 200) throw new Error('no text is drawn')
      await page.waitForTimeout(100)
    }
  })
  return { page, surface, ink }
}

try {
  for (const role of ['viewer', 'commenter']) {
    const { page, surface } = await opened(`&role=${role}`)
    await surface.hover()
    await page.mouse.wheel(0, 800)
    await page.mouse.wheel(0, -800)
    const at = await surface.boundingBox()
    await page.mouse.dblclick(at.x + at.width / 2, at.y + 160)
    await page.keyboard.press('ControlOrMeta+c')
    await page.keyboard.press('ControlOrMeta+f')
    const kit = page.frameLocator('#kit')
    await kit.getByTestId('doc-find-bar-input').fill('atmosphere')
    await kit.getByTestId('doc-find-bar-count').filter({ hasText: /^[1-9]/ }).waitFor()
    await page.waitForTimeout(1500)
    assert.deepEqual(asked, [], `a ${role} who looks at the document and searches it needs the first pack alone`)
    // A page of the web, and the table the caret is in, which Select All takes.
    await page.evaluate((bytes) => window.devHost.open('Page.html', new Uint8Array(bytes).buffer), [...new TextEncoder().encode(WEB)])
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.startsWith('Page.html'))
    await page.waitForTimeout(500)
    await page.mouse.click(at.x + at.width / 2 - 40, at.y + 140)
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.press('ControlOrMeta+c')
    await page.waitForTimeout(1500)
    assert.deepEqual(asked, [], `a ${role} of a page of the web needs the first pack alone, also to select its table`)
    for (const [name, bytes] of Object.entries(OTHERS)) {
      await page.evaluate(([name, bytes]) => window.devHost.open(name, new Uint8Array(bytes).buffer), [name, [...bytes]])
      await page.waitForFunction((name) => document.getElementById('status')?.textContent?.startsWith(name), name)
      await page.waitForTimeout(500)
      await surface.hover()
      await page.mouse.wheel(0, 2000)
      await page.waitForTimeout(1000)
      assert.deepEqual(asked, [], `a ${role} of ${name} needs the first pack alone`)
    }
    await page.close()
    console.log(`PASS ${which}: a ${role} reads only the first pack`)
  }

  // Every letter once and in its place, and nothing else other: the text without them is the sample's.
  const TYPED = 'Quick 1 brown 2 fox'
  const LATER = ' later'
  const first = await opened('')
  const sample = await bodyText(first.page)
  await first.page.close()
  const without = (text, typed) => (text.split(typed).length === 2 ? text.replace(typed, '') : null)

  // Alone, and in a document others edit too, whose host lends each paragraph to one person at a time.
  for (const [query, how] of [['', ''], ['&presence=1&leases=1&kdm-state=1&live=1', ', with leases']]) {
    held = true
    const editor = await opened(query)
    const { revision } = await state(editor.page)
    await editor.page.waitForTimeout(500)
    assert(asked.length > 0 && asked.every((pack) => pack === 'edit'), `the next pack is asked for once the page is drawn, and again while it cannot be had: ${asked}`)
    const before = await editor.ink()
    const box = await editor.surface.boundingBox()
    await editor.page.mouse.click(box.x + box.width / 2, box.y + 160)
    await editor.page.keyboard.press('Home')
    await editor.page.keyboard.type(TYPED)
    const { version } = await file(editor.page)
    await until(editor.page, async () => (await state(editor.page)).dirty, 'the document is unsaved from the first letter on')
    await editor.page.keyboard.press('ControlOrMeta+s')
    await editor.page.keyboard.type(LATER)
    await editor.page.waitForTimeout(500)
    assert.equal((await state(editor.page)).revision, revision, 'nothing is typed yet')
    assert.equal((await file(editor.page)).version, version, 'nothing is saved yet')
    held = false
    await until(editor.page, async () => without(await bodyText(editor.page), TYPED + LATER) === sample, 'what was typed is in the document, each letter once and in its place')
    await until(editor.page, async () => (await editor.ink()) > before, 'what was typed is drawn')
    await until(editor.page, async () => (await file(editor.page)).version > version, 'the save is done')
    await until(editor.page, async () => asked.at(-1) === 'rare', 'the last pack comes after it')
    const saved = (await file(editor.page)).bytes
    const reader = await opened('')
    await reader.page.evaluate(([path, bytes]) => window.devHost.open(path, new Uint8Array(bytes).buffer), [PATH, saved])
    // A save takes what is there in its turn, which may be some of what was typed after it was asked for.
    const whole = Array.from({ length: LATER.length + 1 }, (_, letters) => TYPED + LATER.slice(0, letters))
    await until(reader.page, async () => {
      const text = await bodyText(reader.page)
      return whole.some((typed) => without(text, typed) === sample)
    }, 'the saved file has what was typed before it was saved, and is else as it was')
    await reader.page.close()
    await editor.page.close()

    // A list button acts on the text there when it is pressed, and what an input method wrote is typed once.
    held = true
    const list = await opened(query)
    const place = await list.surface.boundingBox()
    await list.page.mouse.click(place.x + place.width / 2, place.y + 160)
    await list.page.keyboard.press('End')
    await list.page.keyboard.press('Enter')
    const kit = list.page.frameLocator('#kit')
    await kit.getByTestId('doc-bullets').first().click()
    await kit.getByTestId('doc-cmd-paragraph.bullets').first().click()
    await list.page.waitForTimeout(200)
    await list.page.keyboard.insertText('\u4f60\u597d')
    await list.page.keyboard.press('Enter')
    await list.page.keyboard.type('Two')
    await list.page.waitForTimeout(300)
    assert.equal((await state(list.page)).revision, revision, 'none of it is done yet')
    held = false
    const items = () => list.page.evaluate(async () => {
      const { completed } = await window.devHost.connection().ai.run([{ command: 'file.inspect', params: {} }], false, { origin: 'system' })
      return completed[0].result.blocks.slice(2, 4).map(({ text, list }) => [text, list != null])
    })
    await until(list.page, async () => JSON.stringify(await items()) === JSON.stringify([['\u4f60\u597d', true], ['Two', true]]), 'both lines are in the list')
    await list.page.close()
    console.log(`PASS ${which}: what is typed and saved before a pack came is done once it did, a list and an input method's text too${how}`)
  }

  // The keys that move and delete go where they would, though the engine has not said yet that it takes them.
  held = true
  const keys = await opened('')
  const spot = await keys.surface.boundingBox()
  await keys.page.mouse.click(spot.x + spot.width / 2, spot.y + 160)
  await keys.page.keyboard.press('Home')
  await keys.page.keyboard.type('one')
  await keys.page.keyboard.press('ControlOrMeta+ArrowLeft')
  await keys.page.keyboard.type('X')
  await keys.page.keyboard.press('Tab')
  await keys.page.keyboard.type('two')
  await keys.page.waitForTimeout(300)
  held = false
  await until(keys.page, async () => without(await bodyText(keys.page), 'X\ttwoone') === sample, 'every key is done in its turn')
  await keys.page.close()
  // Two clicks a while after each other are no double click, though they are done one right after the other: the next letter takes the place of nothing.
  held = true
  const slow = await opened('')
  const point = await slow.surface.boundingBox()
  for (let time = 0; time < 3; time += 1) {
    await slow.page.mouse.click(point.x + point.width / 2, point.y + 160)
    await slow.page.waitForTimeout(700)
  }
  await slow.page.keyboard.type('Quick')
  held = false
  await until(slow.page, async () => without(await bodyText(slow.page), 'Quick') === sample, 'what is typed after slow clicks takes the place of nothing')
  await slow.page.close()
  console.log(`PASS ${which}: the keys that move and delete wait too, and a click is as many as it was`)

  // The marks of the comments are asked for after every change: they hold up nothing that is typed, and no reader needs another pack for them.
  held = false
  const writer = await opened('')
  await writer.page.evaluate(() => window.devHost.connection().ai.run([{ command: 'caret.docStart', params: {} }, { command: 'select.word', params: {} }, { command: 'comment.add', params: { body: 'note' } }], false, { origin: 'system' }))
  const { version: unnoted } = await file(writer.page)
  await writer.page.keyboard.press('ControlOrMeta+s')
  await until(writer.page, async () => (await file(writer.page)).version > unnoted, 'the comment is saved')
  const noted = (await file(writer.page)).bytes
  await writer.page.close()
  /** Opens the document with the comment in a page of its own, and waits for its marks. */
  const commented = async (query) => {
    const shown = await opened(query)
    await shown.page.evaluate(([path, bytes]) => window.devHost.open(path, new Uint8Array(bytes).buffer), ['Noted.docx', noted])
    await shown.page.waitForFunction(() => document.getElementById('status')?.textContent?.startsWith('Noted.docx'))
    await shown.page.waitForTimeout(1500)
    return shown
  }
  for (const role of ['viewer', 'commenter']) {
    const { page } = await commented(`&role=${role}`)
    assert.deepEqual(asked, [], `a ${role} of a document with a comment needs the first pack alone`)
    await page.close()
  }
  // What the host keeps beside the file is compared with it, which for some of what the editor puts in takes writing the file once: no reader waits for that either, nor where another program saved the file since.
  const maker = await opened('&kdm-state=1')
  const put = [['caret.docEnd'], ['equation.insert', { latex: 'x^2' }], ['caret.docEnd'], ['chart.insert'], ['caret.docEnd'], ['table.insert', { rows: 2, columns: 2 }], ['change.track', { value: true }], ['table.insertRowBelow'], ['caret.docStart'], ['select.word'], ['comment.add', { body: 'note' }]]
  await maker.page.evaluate((put) => window.devHost.connection().ai.run(put.map(([command, params = {}]) => ({ command, params })), false, { origin: 'system' }), put)
  const { version: unkept } = await file(maker.page)
  await maker.page.keyboard.press('ControlOrMeta+s')
  await until(maker.page, async () => (await file(maker.page)).version > unkept, 'what was put in is saved')
  await until(maker.page, () => maker.page.evaluate((path) => window.devHost.history.kdmState(path) !== null, PATH), 'and kept beside the file')
  const made = (await file(maker.page)).bytes
  const beside = await maker.page.evaluate((path) => {
    const { snapshot, blobs, comments } = window.devHost.history.kdmState(path)
    return { snapshot: [...new Uint8Array(snapshot)], blobs: [...new Uint8Array(blobs)], comments }
  }, PATH)
  await maker.page.close()
  // Another program: an editor that knows nothing of what is kept.
  const program = await opened('')
  await program.page.evaluate(([path, bytes]) => window.devHost.open(path, new Uint8Array(bytes).buffer), [PATH, made])
  await program.page.evaluate(() => window.devHost.connection().ai.run([{ command: 'caret.docStart', params: {} }, { command: 'text.insert', params: { text: 'Quick ' } }], false, { origin: 'system' }))
  const { version: unchanged } = await file(program.page)
  await program.page.keyboard.press('ControlOrMeta+s')
  await until(program.page, async () => (await file(program.page)).version > unchanged, 'the other program saved it')
  const changed = (await file(program.page)).bytes
  await program.page.close()
  for (const role of ['viewer', 'commenter']) for (const [bytes, how] of [[made, 'as it was saved'], [changed, 'as another program saved it since']]) {
    const { page } = await opened(`&role=${role}&kdm-state=1`)
    await page.evaluate(async ([path, file, { snapshot, blobs, comments }, same]) => {
      const buffer = (bytes) => new Uint8Array(bytes).buffer
      // It names the version of the file it was kept with: the one this page is about to have, or another.
      const fileStamp = same ? String(window.devHost.files.get(path).version + 1) : 'earlier'
      await window.devHost.history.handlers().kdmStateWrite({ path, version: new ArrayBuffer(0), snapshot: buffer(snapshot), blobs: buffer(blobs), comments, fileStamp })
      await window.devHost.reopenChanged(buffer(file))
    }, [PATH, bytes, beside, bytes === made])
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60_000 })
    await page.waitForTimeout(1500)
    assert.deepEqual(asked, [], `a ${role} of a file with what is kept beside it, ${how}, needs the first pack alone`)
    // Asked last: what an agent or the host reads of the text may need another pack.
    assert.equal((await bodyText(page)).startsWith('Quick '), bytes === changed, `a ${role} sees the file ${how}`)
    await page.close()
  }
  held = 'rare'
  const { page, surface } = await commented('')
  await until(page, async () => asked.includes('rare'), 'the pack of everyday editing is there')
  const { revision: untouched } = await state(page)
  const at = await surface.boundingBox()
  await page.mouse.click(at.x + at.width / 2, at.y + 160)
  await page.keyboard.type('Quick')
  await until(page, async () => (await state(page)).revision >= untouched + 5, 'typing goes on without the last pack')
  // A click on what is selected puts the caret there: the next letter does not take its place.
  await page.keyboard.press('Home')
  await page.keyboard.press('Shift+End')
  // Beside the click before, or it would be the second of a double click.
  await page.mouse.click(at.x + at.width / 2 - 40, at.y + 160)
  await page.keyboard.type('s')
  await until(page, async () => (await state(page)).revision >= untouched + 6, 'nor does a click on the selected text wait for it')
  held = false
  assert.equal((await bodyText(page)).length, sample.length + 'Quicks'.length, 'every letter is there')
  await page.close()
  console.log(`PASS ${which}: comments need no other pack`)

  // What is pasted, or is under a press that is not a single one on text, may need any part of the engine, so it waits for all of them; where the last one is gone it is refused, and what was typed stays and is saved.
  const paste = (page) => page.frameLocator('#kit').locator('.kui-text-sink').first().evaluate((sink) => {
    const clipboardData = new DataTransfer()
    clipboardData.setData('text/html', '<p>Read <a href="https://example.com">this page</a></p><table><tr><td>cell</td></tr></table>')
    clipboardData.setData('text/plain', 'Read this page')
    sink.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }))
  })
  /** Opens what the page saved in another one, with every pack: `right` says whether its text is what it should be. */
  const readAgain = async (page, right) => {
    const { bytes } = await file(page)
    held = false
    const reader = await opened('')
    await reader.page.evaluate(([path, saved]) => window.devHost.open(path, new Uint8Array(saved).buffer), [PATH, bytes])
    await until(reader.page, async () => right(await bodyText(reader.page)), 'the saved file has what was typed, and nothing else')
    await reader.page.close()
  }
  /** A double click above the text opens the header. */
  const openHeader = async (page) => {
    const { x, y, width } = await page.frameLocator('#kit').getByTestId('kit-canvas-surface').boundingBox()
    await page.mouse.dblclick(x + width / 2, y + 50)
  }
  for (const [act, gone] of [[paste, false], [paste, true]]) {
    held = 'rare'
    answer = gone ? 404 : 503
    const pasting = await opened('')
    const spot = await pasting.surface.boundingBox()
    await pasting.page.mouse.click(spot.x + spot.width / 2, spot.y + 160)
    await pasting.page.keyboard.press('Home')
    const { revision: fresh } = await state(pasting.page)
    const { version } = await file(pasting.page)
    await pasting.page.keyboard.type('Quick')
    await until(pasting.page, async () => (await state(pasting.page)).revision >= fresh + 5, 'typing goes on without the last pack')
    const { revision: typed } = await state(pasting.page)
    await act(pasting.page)
    await pasting.page.keyboard.type(' fox')
    if (!gone) {
      await pasting.page.waitForTimeout(500)
      assert.equal((await state(pasting.page)).revision, typed, 'the paste, and what was typed after it, wait')
      held = false
      await until(pasting.page, async () => /Quick\s*Read this page[\s\S]*fox/.test(await bodyText(pasting.page)), 'it is pasted, and what was typed comes after it')
    } else {
      await until(pasting.page, async () => (await state(pasting.page)).revision > typed, 'it is refused after a while, and what was typed after it goes on')
      await pasting.page.keyboard.press('ControlOrMeta+s')
      await until(pasting.page, async () => (await file(pasting.page)).version > version, 'it is saved')
      await readAgain(pasting.page, (text) => without(without(text, 'Quick') ?? '', ' fox') === sample)
    }
    await pasting.page.close()
  }
  // A press that cannot be done leaves the caret, and what is selected, where it was: what is typed behind it was meant for another place and is refused too, until a press says anew where. So it is behind a command for what is selected.
  const extend = async (page) => {
    const { x, y, width } = await page.frameLocator('#kit').getByTestId('kit-canvas-surface').boundingBox()
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.down('Shift')
    await page.mouse.click(x + width / 2, y + 160)
    await page.keyboard.up('Shift')
  }
  /** A command for what is selected, which some put the caret elsewhere for. */
  const bullets = async (page) => {
    const kit = page.frameLocator('#kit')
    await page.keyboard.press('Shift+End')
    await kit.getByTestId('doc-bullets').first().click()
    await kit.getByTestId('doc-cmd-paragraph.bullets').first().click()
  }
  for (const act of [openHeader, extend, bullets]) {
    held = 'rare'
    answer = 404
    const pressed = await opened('')
    const spot = await pressed.surface.boundingBox()
    await pressed.page.mouse.click(spot.x + spot.width / 2, spot.y + 160)
    await pressed.page.keyboard.press('Home')
    const { revision: fresh } = await state(pressed.page)
    const { version } = await file(pressed.page)
    await pressed.page.keyboard.type('Quick')
    await until(pressed.page, async () => (await state(pressed.page)).revision >= fresh + 5, 'typing goes on without the last pack')
    const { revision: typed } = await state(pressed.page)
    await act(pressed.page)
    await pressed.page.keyboard.type('xyz')
    await pressed.page.keyboard.press('Backspace')
    // It is refused after some tries; the next one at once.
    await pressed.page.waitForTimeout(20_000)
    assert.equal((await state(pressed.page)).revision, typed, 'nothing is written or deleted behind it')
    await pressed.page.mouse.click(spot.x + spot.width / 2 - 40, spot.y + 160)
    await pressed.page.keyboard.press('Home')
    await pressed.page.keyboard.type('fox ')
    await until(pressed.page, async () => (await state(pressed.page)).revision >= typed + 4, 'a press in the text has typing go on there')
    await pressed.page.keyboard.press('ControlOrMeta+s')
    await until(pressed.page, async () => (await file(pressed.page)).version > version, 'it is saved')
    await readAgain(pressed.page, (text) => without(text, 'fox Quick') === sample)
    await pressed.page.close()
  }
  console.log(`PASS ${which}: a paste and a press wait for the whole engine, and take nothing with them where that cannot be had`)
} finally {
  await browser.close()
  await server.close()
}
