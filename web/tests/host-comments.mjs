// Comments on a host that offers to keep comment threads itself (Kit UI protocol 2.6 section 7k,
// `comment-anchors`), in a real browser against a mocked host (tests/host/comments.html):
// node tests/host-comments.mjs [chromium|webkit] [--host-comments]
// Without explicit host ownership, the kit does not list `comment-anchors`, so a new
// comment written in the comments panel (its New comment, or Review › New Comment) goes into the
// document. The panel shows it, a marker sits beside its text, the saved
// .docx holds it as a Word comment, and nothing is sent to the host's `comment.create`; the
// host's own threads (`comments/show`) are not drawn. The saved Word comments are then opened
// in host mode. The editor and viewer can create external threads without changing the file.
import { isDeepStrictEqual } from 'node:util'
import { inflateRawSync } from 'node:zlib'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage()
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 150) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
// The test's reads of the editor (the person's selection, the comments the panel draws) are the host's:
// `file.selection` is the editor's command, and the panel's markers name threads by the editor's ids.
const run = (command, params = {}) => page.evaluate(async ({ command, params }) => (await window.mock.connection.ai.run([{ command, params }], false, { origin: 'system' })).completed[0]?.result, { command, params })
const mock = () => page.evaluate(() => ({ created: window.mock.created, activated: window.mock.activated, capabilities: window.mock.connection.capabilities }))

/** One entry of a zip archive (stored or deflated), as text, or null when it has none. */
function zipEntry(zip, name) {
  let end = zip.length - 22
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end -= 1
  if (end < 0) return null
  let at = zip.readUInt32LE(end + 16)
  for (let entry = 0, count = zip.readUInt16LE(end + 10); entry < count; entry += 1) {
    const method = zip.readUInt16LE(at + 10)
    const size = zip.readUInt32LE(at + 20)
    const nameLength = zip.readUInt16LE(at + 28)
    const skip = nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32)
    const local = zip.readUInt32LE(at + 42)
    if (zip.toString('utf8', at + 46, at + 46 + nameLength) === name) {
      const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28)
      const data = zip.subarray(start, start + size)
      return (method === 8 ? inflateRawSync(data) : data).toString('utf8')
    }
    at += 46 + skip
  }
  return null
}

try {
  await page.goto(`${origin}/tests/host/comments.html`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent === 'ready', null, { timeout: 60000 })
  await page.waitForTimeout(1000)
  const kit = page.frameLocator('#kit')
  // The person selects `text` with Find (Cmd/Ctrl+F; the engine's edit.find selects the first
  // match after the caret).
  const selectAsPerson = async (text) => {
    if ((await kit.getByTestId('doc-find-bar-input').count()) === 0) {
      await kit.getByTestId('kit-text-sink').evaluate((element) => element.focus())
      await page.keyboard.press('ControlOrMeta+f')
    }
    await kit.getByTestId('doc-find-bar-input').fill(text)
    await until(async () => /^[1-9]/.test((await kit.getByTestId('doc-find-bar-count').textContent()) ?? '') && (await run('file.selection'))?.text === text)
  }
  // The comments panel's new thread: its text, then Send.
  const write = async (text) => {
    const field = kit.getByTestId('doc-comments-panel-composer-input')
    await until(() => field.isVisible())
    await field.fill(text)
    await kit.getByTestId('doc-comments-panel-composer-send').click()
  }
  const comments = async () => (await run('comment.list')) ?? []
  const panel = () => kit.getByTestId('doc-comments-panel')

  // The host offers comment anchors; the kit does not take them.
  const caps = (await mock()).capabilities
  step('host operations require opt-in', !caps.some(id => ['host-comments', 'comment-reveal', 'comment-pick'].includes(id)))
  step('the kit does not list comment-anchors', Array.isArray(caps) && !caps.includes('comment-anchors'), caps?.join(' '))
  step('the kit finds no host anchor (comments/locate)', JSON.stringify(await page.evaluate(() => window.mock.connection.locateComments([{ ids: ['nowhere'], quote: 'charged particles' }]))) === '[false]')

  // The comments panel's New comment on a selection writes the document's thread.
  await selectAsPerson('charged particles')
  if ((await panel().count()) === 0) await kit.getByTestId('doc-comments').click()
  await until(async () => (await panel().count()) === 1)
  await kit.getByTestId('doc-comments-panel-new').click()
  await write('Why charged?')
  await until(async () => (await comments()).length === 1)
  const first = await comments()
  step('New comment writes a comment into the document', first.length === 1 && JSON.stringify(first).includes('Why charged?'), JSON.stringify(first))
  step('the panel shows it', await until(async () => (await panel().textContent({ timeout: 1000 }))?.includes('Why charged?')))
  step('nothing goes to the host\'s comment.create', (await mock()).created.length === 0, JSON.stringify((await mock()).created))
  const id = first[0]?.id
  step('a marker sits beside its text', await until(async () => (await kit.getByTestId(`doc-comment-marker-${id}-flag`).count()) === 1), String(id))

  // Review › New Comment (the kit's own command) is the document's thread too.
  await kit.getByTestId('ribbon-tab-review').click()
  await selectAsPerson('Spare batteries')
  await until(async () => !(await kit.getByTestId('doc-cmd-comment.add').isDisabled()))
  await kit.getByTestId('doc-cmd-comment.add').click()
  await write('How many?')
  await until(async () => (await comments()).length === 2)
  step('Review › New Comment writes a second comment into the document', JSON.stringify(await comments()).includes('How many?'), JSON.stringify(await comments()))
  step('the panel shows both', await until(async () => {
    const text = (await panel().textContent({ timeout: 1000 })) ?? ''
    return text.includes('Why charged?') && text.includes('How many?')
  }))
  step('still nothing goes to comment.create', (await mock()).created.length === 0, JSON.stringify((await mock()).created))

  // The host's own threads are not drawn: the kit does not anchor them.
  await page.evaluate(() => window.mock.show([{ id: 'h1', anchor: { ids: ['nowhere'], quote: 'charged particles' }, resolved: false, count: 1 }]))
  await page.waitForTimeout(500)
  step('a thread the host shows gets no marker', (await kit.getByTestId('doc-comment-marker-h1-flag').count()) === 0)

  // Saved, the .docx holds both as Word comments.
  await page.evaluate(() => window.mock.connection.save())
  await until(() => page.evaluate(() => window.mock.written !== null))
  const written = await page.evaluate(() => window.mock.written)
  const part = written ? zipEntry(Buffer.from(written, 'base64'), 'word/comments.xml') : null
  step('the saved .docx has word/comments.xml', part !== null, written ? `${written.length} base64 chars` : 'nothing written')
  step('with both comments as Word comments', part !== null && (part.match(/<w:comment\b/g) ?? []).length === 2 && part.includes('Why charged?') && part.includes('How many?'), part?.slice(0, 400))

  if (process.argv.includes('--host-comments')) {
    // Open the saved file again with a fresh replica. File comments remain readable, and the
    // same selection can be discussed without adding a Word comment, including in the viewer.
    await page.route('**/sample/Sample.docx', (route) => route.fulfill({ body: Buffer.from(written, 'base64') }))
    const openWithHostComments = async (mode) => {
      await page.goto(`${origin}/tests/host/comments.html?host&${mode}`)
      await page.waitForFunction(() => document.getElementById('status')?.textContent === 'ready')
      await kit.getByTestId('doc-comments').waitFor()
      await kit.getByTestId('doc-comments').click()
      await panel().getByText('Why charged?').waitFor()
      step('file comments are read-only', await kit.getByTestId('doc-comments-panel-composer-input').count() === 0)
    }
    await openWithHostComments('edit')
    if (!await page.evaluate(() => typeof window.mock.connection.hostComments?.reveal === 'function')) throw new Error('Host review was not negotiated')
    step('anchor support is negotiated', (await mock()).capabilities.includes('comment-anchors'))
    await kit.getByTestId('ribbon-tab-review').click()
    await selectAsPerson('a wide lens')
    step('Review can still start a host discussion', await kit.getByTestId('doc-cmd-comment.add').isEnabled())
    const button = kit.getByTestId('doc-host-comment-add')
    await button.waitFor()
    const captured = await page.evaluate(() => window.mock.connection.hostComments.captureSelection())
    await page.evaluate(() => window.mock.connection.configure({ hide: ['command:comment.add'] }))
    await button.waitFor({ state: 'detached' })
    step('the host can hide the selection button', (await button.count()) === 0)
    await page.evaluate(() => window.mock.connection.configure({ hide: [], disable: ['command:comment.add'] }))
    step('the selection button cannot run a disabled command', await until(() => button.isDisabled()))
    await page.evaluate(() => window.mock.connection.configure({ hide: [], disable: [] }))
    await button.waitFor()
    await button.click()
    await page.waitForFunction(() => window.mock.created.length === 1)
    const anchor = (await mock()).created[0].anchor
    step('capturing the selection returns the same anchor as New Comment', captured !== null && isDeepStrictEqual(captured, anchor), JSON.stringify(captured))
    step('the host gets a story range with its quote', anchor?.ids?.[0] === 'doc:body' && anchor.quote === 'a wide lens' && anchor.range.end - anchor.range.start === 11, JSON.stringify(anchor))
    const marker = kit.getByTestId('doc-host-comment-marker-t1-flag')
    await marker.waitFor()
    await marker.click()
    step('pressing its flag activates the host thread', await until(async () => (await mock()).activated[0] === 't1'))
    const many = await page.evaluate(async (anchor) => {
      const anchors = Array(1025).fill(anchor)
      anchors[1023] = { ...anchor, quote: 'a missing lens' }
      return window.mock.connection.locateComments(anchors)
    }, anchor)
    step('the last anchor still resolves across the engine batch limit', many.length === 1025 && many.every((found, i) => found === (i !== 1023)))

    // Same text and thread id, different owners. Each flag has its own click target.
    await selectAsPerson('charged particles')
    const shared = await page.evaluate(() => window.mock.connection.hostComments.captureSelection())
    const native = (await comments()).find((thread) => thread.comments[0].body === 'Why charged?')
    const nativeId = native.id
    await page.evaluate(({ id, anchor }) => window.mock.show([{ id, anchor, resolved: false, count: 1 }]), { id: nativeId, anchor: shared })
    const fileFlag = kit.getByTestId(`doc-comment-marker-${nativeId}-flag`)
    const hostFlag = kit.getByTestId(`doc-host-comment-marker-${nativeId}-flag`)
    await hostFlag.click()
    step('the host flag activates only the host thread', await until(async () => (await mock()).activated[1] === nativeId))
    await kit.getByTestId('doc-comments').click()
    await panel().waitFor({ state: 'hidden' })
    await fileFlag.click()
    await panel().getByText('Why charged?').waitFor()
    step('the file flag still opens the native thread', await fileFlag.getAttribute('aria-pressed') === 'true' && (await mock()).activated.length === 2)
    await page.keyboard.press('Escape')
    const refused = await page.evaluate(async () => {
      try {
        await window.mock.connection.ai.run([{ command: 'comment.delete', params: { all: true } }], false, { origin: 'system' })
        return false
      } catch (error) {
        return error.data?.reason === 'not-allowed'
      }
    })
    step('direct writes to file comments are refused in an editable document', refused)
    const protectedStory = await page.evaluate(async () => {
      const commands = [
        { command: 'caret.set', params: { pos: { story: { part: 1 }, path: [0], off: 0 } } },
        { command: 'text.insert', params: { text: 'Updated ' } },
      ]
      try {
        await window.mock.connection.ai.run(commands, false, { origin: 'system' })
        return false
      } catch (error) {
        return /file comments are read-only/.test(error.message)
      }
    })
    step('ordinary text commands cannot edit a file comment', protectedStory)
    const batchRefused = await page.evaluate(async () => {
      try {
        await window.mock.connection.model.batch({ ops: [
          { op: 'command', id: 'caret.set', params: { pos: { story: { part: 1 }, path: [0], off: 0 } } },
          { op: 'command', id: 'text.insert', params: { text: 'Updated ' } },
        ] })
        return false
      } catch (error) {
        return /file comments are read-only/.test(error.message)
      }
    })
    step('batch edits also protect the comment story', batchRefused)
    const modelRefused = await page.evaluate(async (thread) => {
      for (const op of [
        { op: 'set', target: thread.toolId, field: 'resolved', value: true },
        { op: 'text.set', target: thread.comments[0].toolId, field: 'body', text: 'Changed' },
      ]) {
        try {
          await window.mock.connection.model.batch({ ops: [op] })
          return false
        } catch (error) {
          if (error.data?.code !== 'read-only') throw error
        }
      }
      return true
    }, native)
    step('the object model keeps the file comment and its thread read-only', modelRefused)
    const unchanged = await comments()
    step('the document still holds only the two original comments', unchanged.length === 2 && unchanged.some((thread) => thread.comments[0].body === 'Why charged?'))
    await openWithHostComments('viewer')
    const found = await page.evaluate((anchor) => window.mock.connection.locateComments([anchor, { ...anchor, quote: 'a missing lens' }]), anchor)
    step('locate verifies the quote after reopening', JSON.stringify(found) === '[true,false]', JSON.stringify(found))
    step('reveal finds a host anchor in the viewer', await page.evaluate((anchor) => window.mock.connection.hostComments.reveal(anchor, 't1'), anchor))
    step('reveal refuses a missing anchor', !(await page.evaluate((anchor) => window.mock.connection.hostComments.reveal({ ...anchor, quote: 'a missing lens' }), anchor)))
    await selectAsPerson('A red flashlight')
    await button.waitFor()
    await kit.getByTestId('doc-find-bar-input').press('Escape')
    await kit.getByTestId('kit-text-sink').focus()
    await page.keyboard.press('Backspace')
    await page.keyboard.press('ControlOrMeta+Alt+KeyA')
    step('a viewer can start a host thread by keyboard', await until(async () => (await mock()).created[0]?.anchor?.quote === 'A red flashlight'))
    step('the viewer made no write', await page.evaluate(() => window.mock.written === null))
    await openWithHostComments('observe')
    await selectAsPerson('a wide lens')
    step('without create access the selection has no comment button', (await button.count()) === 0)
    await page.evaluate((anchor) => window.mock.show([{ id: 't1', anchor, resolved: false, count: 1 }]), anchor)
    await marker.waitFor()
    await page.evaluate((anchor) => window.mock.show([{ id: 't1', anchor, resolved: true, count: 1 }]), anchor)
    await marker.waitFor({ state: 'detached' })
    step('resolved host threads lose their markers', (await marker.count()) === 0)
  }
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${error.stack ?? error}`)
} finally {
  await browser.close()
  await server.close()
}
console.log(failures ? `${failures} failed (${which})` : `all passed (${which})`)
process.exit(failures ? 1 : 0)
