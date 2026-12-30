// Suggested changes in comment threads, end to end, in a real browser against a mocked host
// (tests/host/comments.html?as=editor, then ?as=commenter): node tests/comment-suggestions.mjs [chromium|webkit]
// An agent (Helper) suggests three changes as an agent writes them (`comment.add` with `suggest`).
// The comments panel shows each thread's change (the text and what it would become) with Accept and
// Reject. Mia, an editor, accepts the first: the text changes, the thread is resolved and says
// so, and the saved .docx holds the change as a tracked deletion and insertion by Helper. She
// rejects the second: the text stays, the thread is resolved and says so. Opened again by a
// commenter, the third suggestion shows, but with no Accept or Reject.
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
// The host reads and moves the caret. Mia uses the panel.
const run = (command, params = {}) => page.evaluate(async ({ command, params }) => (await window.mock.connection.ai.run([{ command, params }], false, { origin: 'system' })).completed[0]?.result, { command, params })

/** The entries of a zip archive (stored or deflated): name to text. */
function zipEntries(zip) {
  const entries = new Map()
  let end = zip.length - 22
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end -= 1
  if (end < 0) return entries
  let at = zip.readUInt32LE(end + 16)
  for (let entry = 0, count = zip.readUInt16LE(end + 10); entry < count; entry += 1) {
    const method = zip.readUInt16LE(at + 10)
    const size = zip.readUInt32LE(at + 20)
    const nameLength = zip.readUInt16LE(at + 28)
    const skip = nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32)
    const local = zip.readUInt32LE(at + 42)
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28)
    const data = zip.subarray(start, start + size)
    entries.set(zip.toString('utf8', at + 46, at + 46 + nameLength), (method === 8 ? inflateRawSync(data) : data).toString('utf8'))
    at += 46 + skip
  }
  return entries
}

/** The tracked changes of kind `tag` (`ins`, `del`) in a part: each one's author and text. */
function revisions(xml, tag, textTag) {
  return [...xml.matchAll(new RegExp(`<w:${tag}\\b([^>]*[^/])>([\\s\\S]*?)</w:${tag}>`, 'g'))].map(([, attrs, inner]) => ({
    author: /w:author="([^"]*)"/.exec(attrs)?.[1] ?? '',
    text: [...inner.matchAll(new RegExp(`<w:${textTag}\\b[^>]*>([^<]*)</w:${textTag}>`, 'g'))].map((match) => match[1]).join(''),
  }))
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
  const showPanel = async () => {
    if ((await panel().count()) === 0) await kit.getByTestId('doc-comments').click()
    await until(async () => (await panel().count()) === 1)
  }
  const comments = async () => (await run('comment.list')) ?? []
  const threadOf = async (body) => (await comments()).find((thread) => thread.comments?.[0]?.body === body)
  const text = async () => (await run('file.text'))?.text ?? ''
  const selectAsPerson = async (text) => {
    if ((await kit.getByTestId('doc-find-bar-input').count()) === 0) {
      await kit.getByTestId('kit-text-sink').evaluate((element) => element.focus())
      await page.keyboard.press('ControlOrMeta+f')
    }
    await kit.getByTestId('doc-find-bar-input').fill(text)
    await until(async () => /^[1-9]/.test((await kit.getByTestId('doc-find-bar-count').textContent()) ?? '') && (await run('file.selection'))?.text === text)
  }
  // The batch names the agent. The command names the selected text.
  const suggest = async (quote, body, text) => {
    await selectAsPerson(quote)
    const anchor = await run('comment.anchor')
    await page.evaluate((params) => window.mock.connection.model.batch({
      origin: { kind: 'agent', principal: 'agent:helper', label: 'Helper' },
      ops: [{ op: 'command', id: 'comment.add', params }],
    }), { anchor, body, suggest: { text } })
  }
  const thread = (body) => kit.getByTestId('doc-comments-panel-thread').filter({ hasText: body }).first()
  const part = (body, id) => thread(body).getByTestId(id)

  const ACCEPT = 'Plainer word?'
  const REJECT = 'Shorter?'
  const OPEN = 'Hands free?'
  await suggest('charged particles', ACCEPT, 'ionized particles')
  await suggest('Spare batteries', REJECT, 'Extra batteries')
  await suggest('A red flashlight', OPEN, 'A red headlamp')
  step('the agent\'s three suggestions are listed', JSON.stringify((await comments()).map((t) => t.comments?.[0]?.suggest).map((each) => each && { text: each.text, quote: each.quote, ...(each.outcome ? { outcome: each.outcome } : {}) })) === JSON.stringify([{ text: 'ionized particles', quote: 'charged particles' }, { text: 'Extra batteries', quote: 'Spare batteries' }, { text: 'A red headlamp', quote: 'A red flashlight' }]), JSON.stringify(await comments()))
  await run('caret.docStart')

  // The panel shows each change, with Accept and Reject.
  await showPanel()
  step('a thread shows the text and what it would become', await until(async () => (await part(ACCEPT, 'doc-suggestion-change').getAttribute('title', { timeout: 1000 }))?.includes('“charged particles” to “ionized particles”')), await part(ACCEPT, 'doc-suggestion-change').getAttribute('title').catch(() => 'none'))
  step('struck through, and what it becomes', (await part(ACCEPT, 'doc-suggestion-change').locator('del').textContent()) === 'charged particles' && (await part(ACCEPT, 'doc-suggestion-change').locator('ins').textContent()) === 'ionized particles')
  step('with Accept and Reject', (await part(ACCEPT, 'doc-suggestion-accept').count()) === 1 && (await part(ACCEPT, 'doc-suggestion-reject').count()) === 1 && (await part(REJECT, 'doc-suggestion-accept').count()) === 1)

  // Accept: the text changes as Helper's tracked change, and the thread is resolved.
  const before = await text()
  await part(ACCEPT, 'doc-suggestion-accept').click()
  step('accepted, the thread is resolved with its outcome', await until(async () => {
    const accepted = await threadOf(ACCEPT)
    return accepted?.resolved === true && accepted.comments[0].suggest?.outcome === 'accepted'
  }), JSON.stringify(await threadOf(ACCEPT)))
  const after = await text()
  step('the text in the document changed', after.includes('ionized particles') && !before.includes('ionized particles'), after)
  const changes = (await run('change.list')) ?? []
  const by = (kind, said) => changes.some((change) => change.kind === kind && change.author === 'Helper' && change.text === said)
  step('as a tracked deletion and insertion by who suggested it', by('delete', 'charged particles') && by('insert', 'ionized particles'), JSON.stringify(changes))
  step('the panel shows it accepted, without the buttons', await until(async () => (await part(ACCEPT, 'doc-suggestion-outcome').textContent({ timeout: 1000 })) === 'Accepted' && (await part(ACCEPT, 'doc-suggestion-accept').count()) === 0 && (await thread(ACCEPT).getAttribute('data-resolved')) === 'true'))

  // Reject: the thread is resolved and the text stays.
  const kept = await text()
  const tracked = changes.length
  await part(REJECT, 'doc-suggestion-reject').click()
  step('rejected, the thread is resolved with its outcome', await until(async () => {
    const rejected = await threadOf(REJECT)
    return rejected?.resolved === true && rejected.comments[0].suggest?.outcome === 'rejected'
  }), JSON.stringify(await threadOf(REJECT)))
  step('the text is unchanged', (await text()) === kept && kept.includes('Spare batteries') && !kept.includes('Extra batteries'))
  step('and no change is tracked', ((await run('change.list')) ?? []).length === tracked)
  step('the panel shows it rejected, without the buttons', await until(async () => (await part(REJECT, 'doc-suggestion-outcome').textContent({ timeout: 1000 })) === 'Rejected' && (await part(REJECT, 'doc-suggestion-reject').count()) === 0 && (await thread(REJECT).getAttribute('data-resolved')) === 'true'))
  step('the third is still open', (await threadOf(OPEN))?.resolved === false && (await part(OPEN, 'doc-suggestion-accept').count()) === 1)

  // Saved: the accepted change is Helper's w:del and w:ins; Kition's part keeps the suggestions.
  await page.evaluate(() => window.mock.connection.save())
  await until(() => page.evaluate(() => window.mock.written !== null))
  const written = await page.evaluate(() => window.mock.written)
  const parts = written ? zipEntries(Buffer.from(written, 'base64')) : new Map()
  const main = parts.get('word/document.xml') ?? ''
  const deleted = revisions(main, 'del', 'delText').filter((change) => change.author === 'Helper').map((change) => change.text).join('')
  const inserted = revisions(main, 'ins', 't').filter((change) => change.author === 'Helper').map((change) => change.text).join('')
  step('saved, the .docx holds a deletion by Helper (w:del)', deleted === 'charged particles', JSON.stringify(revisions(main, 'del', 'delText')))
  step('and an insertion by Helper (w:ins)', inserted === 'ionized particles', JSON.stringify(revisions(main, 'ins', 't')))
  const own = [...parts].find(([name, text]) => /^customXml\/item\d+\.xml$/.test(name) && text.includes('urn:kition:doc:1'))?.[1] ?? ''
  step('Kition\'s custom XML part keeps each suggestion and its outcome', own.includes('<suggest text="ionized particles" quote="charged particles" outcome="accepted"/>') && own.includes('<suggest text="Extra batteries" quote="Spare batteries" outcome="rejected"/>') && own.includes('<suggest text="A red headlamp" quote="A red flashlight"/>'), own || [...parts.keys()].join(' '))

  // Opened again by a commenter: the open suggestion shows, without Accept or Reject.
  await page.evaluate((bytes) => sessionStorage.setItem('kition-doc-reopen', bytes), written)
  await page.goto(`${origin}/tests/host/comments.html?as=commenter`)
  await open()
  step('opened again, the suggestions and their outcomes are there', JSON.stringify((await comments()).map((t) => t.comments?.[0]?.suggest?.outcome ?? 'open')) === JSON.stringify(['accepted', 'rejected', 'open']), JSON.stringify(await comments()))
  step('the panel opens with the document', await until(async () => (await panel().count()) === 1))
  step('a commenter sees the open suggestion', await until(async () => (await part(OPEN, 'doc-suggestion-change').locator('ins').textContent({ timeout: 1000 })) === 'A red headlamp'))
  step('but gets no Accept or Reject', (await part(OPEN, 'doc-suggestion-accept').count()) === 0 && (await part(OPEN, 'doc-suggestion-reject').count()) === 0)
  step('the accepted one still says so', (await part(ACCEPT, 'doc-suggestion-outcome').textContent()) === 'Accepted')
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
