// The comments panel's search, filters, sort and mentions, end to end, in a real browser against a
// mocked host (tests/host/comments.html?as=editor&people): node tests/comment-panel.mjs [chromium|webkit]
// Mia Park (`user:mia`) mentions Ann in the panel. The host finds people (`people.mention`)
// and receives mentions (`people.notify`). Ann and Bob write in their own sessions.
// - Search narrows the list to the threads whose text says every word typed.
// - The filters: open, resolved, all, and mine (the threads Mia wrote in or that mention her).
// - Sort: in the document's order, or newest first.
// - Mentions: `@` and a few letters offer the host's people, in a new comment, a reply and an
//   edit; the comment lists `mentions`, the panel marks them, and the host is told once per
//   comment, an edit telling only the people it adds. Saved, the .docx's comment text says
//   "@Name" as plain text and the names and their places are in Kition's own custom XML part;
//   opened again from the file alone, `comment.list` gives the same mentions by name (the file
//   holds no user id) and the panel marks them again.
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
// The host reads the document and resolves a thread. Mia uses the panel.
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

const open = async () => {
  await page.waitForFunction(() => document.getElementById('status')?.textContent === 'ready', null, { timeout: 60000 })
  await page.waitForTimeout(1000)
}

try {
  await page.goto(`${origin}/tests/host/comments.html?as=editor&people`)
  await open()
  const kit = page.frameLocator('#kit')
  const panel = () => kit.getByTestId('doc-comments-panel')
  const showPanel = async () => {
    if ((await panel().count()) === 0) await kit.getByTestId('doc-comments').click()
    await until(async () => (await panel().count()) === 1)
  }
  const comments = async () => (await run('comment.list')) ?? []
  const first = (thread) => thread?.comments?.[0]
  // A comment's mentions, each with its members in one order.
  const mentionsOf = (comment) => JSON.stringify((comment?.mentions ?? []).map(({ person, name, start, length }) => ({ person, name, start, length })))
  const threadOf = async (start) => (await comments()).find((thread) => first(thread)?.body?.startsWith(start))
  const mock = (key) => page.evaluate((key) => window.mock[key], key)
  // The person selects `text` with Find (the engine's edit.find selects the first match after the caret).
  const selectAsPerson = async (text) => {
    if ((await kit.getByTestId('doc-find-bar-input').count()) === 0) {
      await kit.getByTestId('kit-text-sink').evaluate((element) => element.focus())
      await page.keyboard.press('ControlOrMeta+f')
    }
    await kit.getByTestId('doc-find-bar-input').fill(text)
    await until(async () => /^[1-9]/.test((await kit.getByTestId('doc-find-bar-count').textContent()) ?? '') && (await run('file.selection'))?.text === text)
  }
  // A host step writes as the host. Give each writer their own session on the same document.
  const peerThread = async (text, { author, name, ...params }) => {
    await selectAsPerson(text)
    const anchor = await run('comment.anchor')
    return page.evaluate(async ({ author, name, params }) => {
      const { default: init, DocDocument } = await import('/engine/kition_doc_kit.js')
      await init()
      const state = window.mock.connection.kdmState
      const { changes, blobs } = await state.exportChanges(new ArrayBuffer(0))
      const peer = DocDocument.openWithKdmState('Sample.docx', new Uint8Array(), new Uint8Array(changes), new Uint8Array(blobs))
      try {
        const since = peer.version()
        peer.setCommentIdentity(author, name)
        const { id } = JSON.parse(peer.execute('comment.add', JSON.stringify(params)))
        await state.importChanges(peer.exportChanges(since).buffer, peer.blobs().buffer)
        return id
      } finally {
        peer.free()
      }
    }, { author, name, params: { ...params, anchor } })
  }
  // The panel's threads as listed: each one's first comment.
  const listed = () => kit.locator('[data-testid="doc-comments-panel-thread"]').evaluateAll((threads) => threads.map((thread) => thread.querySelector('[data-testid="doc-comments-panel-thread-body"]')?.textContent ?? ''))
  const listedIs = (bodies) => until(async () => JSON.stringify(await listed()) === JSON.stringify(bodies))
  // Typed into a composer's field (`${composer}-input`): `text`, then `@` and `typed` and the person
  // named `name` chosen from the host's people.
  const mention = async (composer, typed, name) => {
    const field = kit.getByTestId(`${composer}-input`)
    await field.pressSequentially(`@${typed}`)
    const person = kit.getByTestId(`${composer}-people`).getByRole('option', { name })
    await until(() => person.isVisible())
    await person.click()
  }
  const thread = (start) => kit.getByTestId('doc-comments-panel-thread').filter({ hasText: start }).first()
  const marked = (where, person) => where.locator(`.kui-comment-mention[data-person="${person}"]`)

  // Ann's thread and Bob's two threads, one resolved.
  const TITLE = 'Is the title final?'
  const LAMP = '@Mia Park can you bring one?'
  const SOURCE = 'Source for this?'
  await peerThread('Northern Lights', { body: TITLE, author: 'user:ann', name: 'Ann Lee', created: '2020-01-01T09:00:00Z' })
  await peerThread('A red flashlight', { body: LAMP, author: 'user:bob', name: 'Bob Stone', created: '2020-01-03T09:00:00Z', mentions: [{ person: 'user:mia', name: 'Mia Park', start: 0, length: 9 }] })
  const resolved = await peerThread('nitrogen', { body: SOURCE, author: 'user:bob', name: 'Bob Stone', created: '2020-01-02T09:00:00Z' })
  await run('comment.resolve', { id: resolved })
  step('three threads come in from Ann and Bob', (await comments()).length === 3, JSON.stringify(await comments()))

  // Mia's thread, mentioning Ann: `@An` offers the host's Ann Lee.
  await selectAsPerson('charged particles')
  step('opened without comments, the panel stays closed, also when comments come in', (await panel().count()) === 0)
  await showPanel()
  await kit.getByTestId('doc-comments-panel-new').click()
  const composer = 'doc-comments-panel-composer'
  await until(() => kit.getByTestId(`${composer}-input`).isVisible())
  await kit.getByTestId(`${composer}-input`).fill('Please check ')
  await mention(composer, 'An', 'Ann Lee')
  await kit.getByTestId(`${composer}-input`).pressSequentially('today')
  step('the composer has the name picked', (await kit.getByTestId(`${composer}-input`).inputValue()) === 'Please check @Ann Lee today', await kit.getByTestId(`${composer}-input`).inputValue())
  await kit.getByTestId(`${composer}-send`).click()
  const PLEASE = 'Please check @Ann Lee today'
  step('the host was asked for the people', (await mock('mentionQueries')).some((query) => query === 'An'), JSON.stringify(await mock('mentionQueries')))
  step('the comment lists the mention', await until(async () => mentionsOf(first(await threadOf('Please check'))) === JSON.stringify([{ person: 'user:ann', name: 'Ann Lee', start: 13, length: 8 }])), JSON.stringify(await threadOf('Please check')))
  step('it is Mia\'s', first(await threadOf('Please check'))?.author === 'user:mia', JSON.stringify(first(await threadOf('Please check'))))
  step('the panel marks the mention', await until(async () => (await marked(thread('Please check'), 'user:ann').textContent({ timeout: 1000 })) === '@Ann Lee'))
  step('the host is told once, of Ann', await until(async () => (await mock('notified')).length === 1) && JSON.stringify((await mock('notified'))[0]?.people) === JSON.stringify(['user:ann']) && (await mock('notified'))[0]?.message.includes(PLEASE), JSON.stringify(await mock('notified')))
  step('Bob\'s mention of Mia is marked too', await until(async () => (await marked(thread('can you bring one'), 'user:mia').count()) === 1))

  // Search: the threads whose text says every word typed (comment text, author, quoted text).
  await until(async () => (await listed()).length === 4)
  const ALL = [TITLE, PLEASE, LAMP, SOURCE]
  step('in the document\'s order at first', await listedIs(ALL), JSON.stringify(await listed()))
  const search = kit.getByTestId('doc-comments-panel-search')
  await search.fill('source')
  step('search narrows the list to the thread that says it', await listedIs([SOURCE]), JSON.stringify(await listed()))
  await search.fill('bob stone')
  step('an author\'s name finds their threads', await listedIs([LAMP, SOURCE]), JSON.stringify(await listed()))
  await search.fill('flashlight')
  step('the quoted text finds its thread', await listedIs([LAMP]), JSON.stringify(await listed()))
  await search.fill('nothing like this')
  step('words no thread says list none', await listedIs([]), JSON.stringify(await listed()))
  await search.fill('')
  step('an empty search lists them all', await listedIs(ALL), JSON.stringify(await listed()))

  // Filters.
  const filter = (name) => kit.getByTestId(`doc-comments-panel-filter-${name}`).click()
  await filter('open')
  step('open: the threads not resolved', await listedIs([TITLE, PLEASE, LAMP]), JSON.stringify(await listed()))
  await filter('resolved')
  step('resolved: the resolved thread', await listedIs([SOURCE]), JSON.stringify(await listed()))
  await filter('mine')
  step('mine: the thread Mia wrote and the one that mentions her', await listedIs([PLEASE, LAMP]), JSON.stringify(await listed()))
  await filter('all')
  step('all: every thread', await listedIs(ALL), JSON.stringify(await listed()))

  // Sort: newest first (Mia's thread now, then Bob's of 3 and 2 January, then Ann's of 1 January), and back.
  const sort = kit.getByTestId('doc-comments-panel-sort')
  step('the sort starts in the document\'s order', (await sort.inputValue()) === 'position', await sort.inputValue())
  await sort.selectOption('newest')
  step('newest first reorders the threads', await listedIs([PLEASE, LAMP, SOURCE, TITLE]), JSON.stringify(await listed()))
  await sort.selectOption('position')
  step('back in the document\'s order', await listedIs(ALL), JSON.stringify(await listed()))

  // A reply mentioning Bob, in Mia's thread.
  await thread('Please check').click()
  const reply = 'doc-comments-panel-thread-reply'
  await until(() => kit.getByTestId(`${reply}-input`).isVisible())
  await kit.getByTestId(`${reply}-input`).fill('Thanks ')
  await mention(reply, 'Bo', 'Bob Stone')
  await kit.getByTestId(`${reply}-send`).click()
  const replyOf = async () => (await threadOf('Please check'))?.comments?.[1]
  step('the reply lists its mention', await until(async () => mentionsOf(await replyOf()) === JSON.stringify([{ person: 'user:bob', name: 'Bob Stone', start: 7, length: 10 }])), JSON.stringify(await replyOf()))
  step('the host is told of Bob, once', await until(async () => (await mock('notified')).length === 2) && JSON.stringify((await mock('notified'))[1]?.people) === JSON.stringify(['user:bob']), JSON.stringify(await mock('notified')))

  // An edit adding Cy: the host is told of Cy only.
  await thread('Please check').getByTestId('doc-comments-panel-thread-edit').first().click()
  const editor = 'doc-comments-panel-thread-editor'
  await until(() => kit.getByTestId(`${editor}-input`).isVisible())
  await kit.getByTestId(`${editor}-input`).pressSequentially(' and ')
  await mention(editor, 'Cy', 'Cy Wu')
  await kit.getByTestId(`${editor}-send`).click()
  const EDITED = 'Please check @Ann Lee today and @Cy Wu'
  const edited = [{ person: 'user:ann', name: 'Ann Lee', start: 13, length: 8 }, { person: 'user:cy', name: 'Cy Wu', start: EDITED.indexOf('@Cy Wu'), length: 6 }]
  step('the edited comment lists both mentions', await until(async () => first(await threadOf('Please check'))?.body === EDITED && mentionsOf(first(await threadOf('Please check'))) === JSON.stringify(edited)), JSON.stringify(await threadOf('Please check')))
  step('the edit tells the host of Cy only', await until(async () => (await mock('notified')).length === 3) && JSON.stringify((await mock('notified'))[2]?.people) === JSON.stringify(['user:cy']), JSON.stringify(await mock('notified')))
  step('the panel marks both', await until(async () => (await marked(thread('Please check'), 'user:ann').count()) === 1 && (await marked(thread('Please check'), 'user:cy').textContent({ timeout: 1000 })) === '@Cy Wu'))

  // Saved: the comment text says "@Name"; the names and their places are in Kition's part, with no
  // user id (KitCommon CM-C13: the ids are the comments part's, which this host does not keep).
  const mentionsBefore = (await comments()).flatMap((each) => each.comments.map((comment) => [comment.body, comment.mentions ?? []]))
  await page.evaluate(() => window.mock.connection.save())
  await until(() => page.evaluate(() => window.mock.written !== null))
  const written = await page.evaluate(() => window.mock.written)
  const parts = written ? zipEntries(Buffer.from(written, 'base64')) : new Map()
  const commentsXml = parts.get('word/comments.xml') ?? ''
  const textOf = (xml) => xml.replace(/<[^>]+>/g, '')
  step('saved, the comment text says @Name as plain text', textOf(commentsXml).includes(EDITED) && textOf(commentsXml).includes('Thanks @Bob Stone') && textOf(commentsXml).includes(LAMP), commentsXml.slice(0, 600))
  const own = [...parts].find(([name, text]) => /^customXml\/item\d+\.xml$/.test(name) && text.includes('urn:kition:doc:1'))?.[1] ?? ''
  const mentioned = (name, start, length) => own.includes(`<mention name="${name}" start="${start}" length="${length}"/>`)
  step('Kition\'s custom XML part holds the names and their places', mentioned('Ann Lee', 13, 8) && mentioned('Cy Wu', edited[1].start, 6) && mentioned('Bob Stone', 7, 10) && mentioned('Mia Park', 0, 9), own || [...parts.keys()].join(' '))
  step('and no user id', !own.includes('person=') && !own.includes('user:'), own)

  // Opened again from the file alone: the same mentions, each named by its name, marked in the panel.
  await page.evaluate((bytes) => sessionStorage.setItem('kition-doc-reopen', bytes), written)
  await page.reload()
  await open()
  const mentionsAfter = (await comments()).flatMap((each) => each.comments.map((comment) => [comment.body, comment.mentions ?? []]))
  const byName = mentionsBefore.map(([body, mentions]) => [body, mentions.map((mention) => ({ ...mention, person: mention.name }))])
  step('opened again, comment.list gives the same mentions by name', JSON.stringify(mentionsAfter) === JSON.stringify(byName), `${JSON.stringify(byName)} / ${JSON.stringify(mentionsAfter)}`)
  step('a document with comments opens with the panel', await until(async () => (await panel().count()) === 1))
  step('and the panel marks them', await until(async () => (await marked(thread('Please check'), 'Ann Lee').count()) === 1 && (await marked(thread('Please check'), 'Cy Wu').count()) === 1 && (await marked(thread('can you bring one'), 'Mia Park').count()) === 1))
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
