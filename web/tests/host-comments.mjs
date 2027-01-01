// Comments on a host that offers to keep comment threads itself (Kit UI protocol 2.6 section 7k,
// `comment-anchors`), in a real browser against a mocked host (tests/host/comments.html):
// node tests/host-comments.mjs [chromium|webkit]
// Comments are the document's threads only (D2): the kit does not list `comment-anchors`, so a new
// comment written in the comments panel (its New comment, or Review › New Comment) goes into the
// document as on every other host. The panel shows it, a marker sits beside its text, the saved
// .docx holds it as a Word comment, and nothing is sent to the host's `comment.create`; the
// host's own threads (`comments/show`) are not drawn.
import { inflateRawSync } from 'node:zlib'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { close } from './close.mjs'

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
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${error.stack ?? error}`)
} finally {
  await close('browser', browser)
  await close('server', server)
}
console.log(failures ? `${failures} failed (${which})` : `all passed (${which})`)
process.exit(failures ? 1 : 0)
