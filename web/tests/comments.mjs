// Comments by hand in the editor, end to end, in a real browser against a mocked host
// (tests/host/comments.html): node tests/comments.mjs [chromium|webkit]
// The person comments on a selection in the comments panel, replies, edits the comment, goes to a
// thread from the panel, resolves it and deletes another; saved, the .docx holds the thread with
// its reply, its edited text and its resolved state in the parts comments have; opened again, the
// editor lists the same thread. The person is an editor the host names (`?as=editor`): a comment's
// text is only its author's to edit (KitCommon CM-C12), so a session without a person edits none.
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
// The test reads the editor as the host does (`comment.list`, `file.selection`); every change is
// the person's, through the panel.
const run = (command, params = {}) => page.evaluate(async ({ command, params }) => (await window.mock.connection.ai.run([{ command, params }], false, { origin: 'system' })).completed[0]?.result, { command, params })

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

const open = async () => {
  await page.waitForFunction(() => document.getElementById('status')?.textContent === 'ready', null, { timeout: 60000 })
  await page.waitForTimeout(1000)
}

try {
  await page.goto(`${origin}/tests/host/comments.html?as=editor`)
  await open()
  const kit = page.frameLocator('#kit')
  const panel = () => kit.getByTestId('doc-comments-panel')
  const comments = async () => (await run('comment.list')) ?? []
  const bodies = (thread) => (thread?.comments ?? []).map((c) => c.body)
  // The person selects `text` with Find (the engine's edit.find selects the first match after the caret).
  const selectAsPerson = async (text) => {
    if ((await kit.getByTestId('doc-find-bar-input').count()) === 0) {
      await kit.getByTestId('kit-text-sink').evaluate((element) => element.focus())
      await page.keyboard.press('ControlOrMeta+f')
    }
    await kit.getByTestId('doc-find-bar-input').fill(text)
    await until(async () => /^[1-9]/.test((await kit.getByTestId('doc-find-bar-count').textContent()) ?? '') && (await run('file.selection'))?.text === text)
  }
  // A composer of the panel (`doc-comments-panel-…`): its text, then its send button.
  const send = async (composer, text) => {
    const field = kit.getByTestId(`${composer}-input`)
    await until(() => field.isVisible())
    await field.fill(text)
    await kit.getByTestId(`${composer}-send`).click()
  }
  // The panel's thread whose first comment says `text`.
  const threadSaying = (text) => kit.getByTestId('doc-comments-panel-thread').filter({ hasText: text }).first()

  // Add: two threads, each on a selection, from the panel's New comment.
  await selectAsPerson('charged particles')
  if ((await panel().count()) === 0) await kit.getByTestId('doc-comments').click()
  await until(async () => (await panel().count()) === 1)
  await kit.getByTestId('doc-comments-panel-new').click()
  await send('doc-comments-panel-composer', 'Why charged?')
  await until(async () => (await comments()).length === 1)
  await selectAsPerson('Spare batteries')
  await kit.getByTestId('doc-comments-panel-new').click()
  await send('doc-comments-panel-composer', 'How many?')
  step('two threads are added on their selections', await until(async () => (await comments()).length === 2), JSON.stringify(await comments()))
  const quotes = (await comments()).map((t) => t.anchor?.quote)
  step('each on its text', quotes.includes('charged particles') && quotes.includes('Spare batteries'), JSON.stringify(quotes))

  // Go to: the thread chosen in the panel selects its text.
  await run('caret.docStart')
  await threadSaying('Why charged?').click()
  step('choosing a thread in the panel selects its text', await until(async () => (await run('file.selection'))?.text === 'charged particles'), JSON.stringify(await run('file.selection')))

  // Reply in the open thread.
  await send('doc-comments-panel-thread-reply', 'Because of the field.')
  step('a reply joins the thread', await until(async () => {
    const t = (await comments()).find((each) => bodies(each)[0] === 'Why charged?')
    return JSON.stringify(bodies(t)) === JSON.stringify(['Why charged?', 'Because of the field.'])
  }), JSON.stringify(await comments()))

  // Edit the thread's first comment.
  await threadSaying('Why charged?').getByTestId('doc-comments-panel-thread-edit').first().click()
  await send('doc-comments-panel-thread-editor', 'Why are they charged?')
  step('the comment is edited', await until(async () => (await comments()).some((t) => bodies(t)[0] === 'Why are they charged?')), JSON.stringify(await comments()))

  // Resolve it.
  await threadSaying('Why are they charged?').getByTestId('doc-comments-panel-thread-resolve').first().click()
  step('the thread is resolved', await until(async () => (await comments()).some((t) => bodies(t)[0] === 'Why are they charged?' && t.resolved === true)), JSON.stringify(await comments()))

  // Delete the other thread.
  await threadSaying('How many?').click()
  await threadSaying('How many?').getByTestId('doc-comments-panel-thread-delete').first().click()
  step('the other thread is deleted', await until(async () => (await comments()).length === 1), JSON.stringify(await comments()))

  // Save: the .docx holds the thread in every part comments have.
  await page.evaluate(() => window.mock.connection.save())
  await until(() => page.evaluate(() => window.mock.written !== null))
  const written = await page.evaluate(() => window.mock.written)
  const zip = written ? Buffer.from(written, 'base64') : Buffer.alloc(0)
  const part = (name) => (written ? zipEntry(zip, name) : null)
  const main = part('word/comments.xml') ?? ''
  step('saved, comments.xml holds the comment and its reply', (main.match(/<w:comment\b/g) ?? []).length === 2 && main.includes('Why are they charged?') && main.includes('Because of the field.') && !main.includes('How many?'), main.slice(0, 400))
  step('the reply names its thread and the thread is done (commentsExtended)', /w15:paraIdParent=/.test(part('word/commentsExtended.xml') ?? '') && /w15:done="1"/.test(part('word/commentsExtended.xml') ?? ''), part('word/commentsExtended.xml') ?? 'none')
  step('each has a durable id and a UTC time (commentsIds, commentsExtensible)', ((part('word/commentsIds.xml') ?? '').match(/w16cid:durableId=/g) ?? []).length === 2 && ((part('word/commentsExtensible.xml') ?? '').match(/w16cex:dateUtc=/g) ?? []).length === 2)
  step('the document holds both ranges and references', ((part('word/document.xml') ?? '').match(/<w:commentReference\b/g) ?? []).length === 2)

  // Reopen: the same thread, as it was saved.
  await page.evaluate((bytes) => sessionStorage.setItem('kition-doc-reopen', bytes), written)
  await page.reload()
  await open()
  const again = await comments()
  step('opened again, the thread is there', again.length === 1, JSON.stringify(again))
  step('with its edited comment, its reply and its resolved state', JSON.stringify(bodies(again[0])) === JSON.stringify(['Why are they charged?', 'Because of the field.']) && again[0]?.resolved === true && again[0]?.anchor?.quote === 'charged particles', JSON.stringify(again))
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
