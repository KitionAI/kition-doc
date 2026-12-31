// Comments by hand, with the real mouse and keyboard, in a real browser against the mocked host
// (tests/host/comments.html): node tests/comments-by-hand.mjs <chromium|webkit> [--record <dir>]
// A person selects text by dragging over it, starts a comment from beside the selection, posts it,
// presses its mark, goes to it from the panel, edits the commented text, comments as a person who
// may only comment, saves and opens the document again, tries every way to start a comment, starts
// one with nothing selected, keeps typing after sending or Escape, and looks as a person who may
// only view. Commands are only used to read the state back (`comment.list`, `comment.locate`,
// `file.selection`, `file.inspect`) and, as the host, to add pages to the sample and to save.
// Without --record every check must pass (exit status 1 otherwise). With --record <dir> it goes on
// past a failed check, takes a picture of the 1440 x 900 page after each step into <dir>, and
// writes <dir>/result.json (each step's id, rules, title, status, note and picture).
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { inflateSync } from 'node:zlib'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { close } from './close.mjs'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const recordAt = process.argv.indexOf('--record')
const recordDir = recordAt > 0 ? path.resolve(process.argv[recordAt + 1] ?? 'test-results/comments-by-hand') : null
if (recordDir) fs.mkdirSync(recordDir, { recursive: true })

/** The commit tested: git's, or KITION_COMMIT where the tree has no .git (a mirror). */
function commit() {
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], { cwd: new URL('..', import.meta.url), stdio: ['ignore', 'pipe', 'ignore'] }).toString().trim()
  } catch {
    return process.env.KITION_COMMIT ?? 'unknown'
  }
}

/** The pixels of a PNG (8 bits, RGB or RGBA, not interlaced, as a browser's screenshot): `{ width, height, at(x, y) → [r, g, b] }`. */
function decodePng(png) {
  let at = 8
  let width = 0
  let height = 0
  let type = 0
  const data = []
  while (at < png.length) {
    const length = png.readUInt32BE(at)
    const name = png.toString('latin1', at + 4, at + 8)
    const body = png.subarray(at + 8, at + 8 + length)
    if (name === 'IHDR') {
      width = body.readUInt32BE(0)
      height = body.readUInt32BE(4)
      type = body[9]
    } else if (name === 'IDAT') data.push(body)
    at += 12 + length
  }
  const channels = type === 6 ? 4 : 3
  const raw = inflateSync(Buffer.concat(data))
  const stride = width * channels
  const pixels = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)]
    for (let x = 0; x < stride; x += 1) {
      const value = raw[y * (stride + 1) + 1 + x]
      const left = x >= channels ? pixels[y * stride + x - channels] : 0
      const up = y > 0 ? pixels[(y - 1) * stride + x] : 0
      const corner = x >= channels && y > 0 ? pixels[(y - 1) * stride + x - channels] : 0
      let predicted = 0
      if (filter === 1) predicted = left
      else if (filter === 2) predicted = up
      else if (filter === 3) predicted = (left + up) >> 1
      else if (filter === 4) {
        const p = left + up - corner
        const pa = Math.abs(p - left)
        const pb = Math.abs(p - up)
        const pc = Math.abs(p - corner)
        predicted = pa <= pb && pa <= pc ? left : pb <= pc ? up : corner
      }
      pixels[y * stride + x] = (value + predicted) & 0xff
    }
  }
  return { width, height, at: (x, y) => [0, 1, 2].map((c) => pixels[y * stride + x * channels + c]) }
}

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
// The editor's autosave off: the saves are the ones this test makes.
await context.addInitScript(() => window.localStorage.setItem('kit.doc.autosave', 'off'))
const page = await context.newPage()
page.setDefaultTimeout(10_000)
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
const kit = page.frameLocator('#kit')
const frame = () => page.frames().find((item) => item !== page.mainFrame())
const until = async (check, tries = 60, gap = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(gap)
  }
  return false
}

// Reads, as the host: never a person's action.
const run = (command, params = {}) => page.evaluate(async ({ command, params }) => (await window.mock.connection.ai.run([{ command, params }], false, { origin: 'system' })).completed[0]?.result, { command, params })
const runAll = (commands) => page.evaluate(async (list) => (await window.mock.connection.ai.run(list, false, { origin: 'system' })).completed?.length ?? 0, commands)
const details = async () => {
  const info = await page.evaluate(async () => window.mock.connection.ai.inspect({ origin: 'system' }))
  return info.details ?? info.inspected ?? info
}
const threads = async () => {
  const answer = await run('comment.list')
  return Array.isArray(answer) ? answer : (answer?.threads ?? [])
}
const threadOn = async (quote) => (await threads()).find((thread) => thread.anchor?.quote === quote)
const selectionText = async () => (await run('file.selection'))?.text ?? ''
const bodyText = async () => ((await run('file.inspect', { text: true }))?.blocks ?? []).map((block) => block.text ?? '').join('\n')

/** The canvas's view (document point at its top-left, zoom), from the editor's React tree. */
const view = () =>
  frame().evaluate(() => {
    const element = document.querySelector('[data-testid=kit-canvas-surface]')
    if (!element) return null
    const key = Object.keys(element).find((name) => name.startsWith('__reactFiber'))
    for (let fiber = element[key], depth = 0; fiber && depth < 120; depth += 1, fiber = fiber.return) {
      const memory = fiber.memoizedProps?.viewMemory?.current
      if (memory) return { ...memory }
    }
    return null
  })
const surface = () => kit.getByTestId('kit-canvas-surface').boundingBox()

/**
 * Where `quote` (its first occurrence in the body) is on the screen now: its line boxes, read with
 * the engine's `comment.locate` (a read), placed by the canvas's view.
 */
async function textBoxes(quote) {
  const [place] = (await run('comment.locate', { anchors: [{ ids: ['doc:body'], quote }] })) ?? []
  if (!place?.found) return []
  return boxesOf(place.rects)
}
async function boxesOf(rects) {
  const pages = (await details()).pages ?? []
  const shown = await view()
  const box = await surface()
  if (!shown || !box) return []
  return rects.flatMap((rect) => {
    const index = Number(String(rect.page).replace('page:', '')) - 1
    // The page's place on the canvas (`inspect().pages`: each page's `area`).
    const on = pages[index]?.area
    if (!on) return []
    const x = box.x + (on.x + rect.x - shown.x) * shown.zoom
    const y = box.y + (on.y + rect.y - shown.y) * shown.zoom
    return [{ x, y, width: rect.width * shown.zoom, height: rect.height * shown.zoom }]
  })
}
/** Whether every box is inside the canvas on the screen. */
async function inView(boxes) {
  const box = await surface()
  return boxes.length > 0 && boxes.every((b) => b.y >= box.y - 1 && b.y + b.height <= box.y + box.height + 1 && b.x >= box.x - 1 && b.x + b.width <= box.x + box.width + 1)
}

/**
 * How much of `boxes` is shaded as a person sees it (a selection's highlight, a comment's tint):
 * the share of pixels that are light but not white (not the text's dark strokes, not the page).
 */
async function shaded(boxes) {
  if (!boxes.length) return 0
  let light = 0
  let all = 0
  for (const b of boxes) {
    const clip = { x: Math.round(b.x + 2), y: Math.round(b.y + 1), width: Math.max(1, Math.round(b.width - 4)), height: Math.max(1, Math.round(b.height - 2)) }
    const png = decodePng(await page.screenshot({ clip, type: 'png' }))
    for (let y = 0; y < png.height; y += 1) {
      for (let x = 0; x < png.width; x += 1) {
        const [r, g, bl] = png.at(x, y)
        const low = Math.min(r, g, bl)
        const high = Math.max(r, g, bl)
        all += 1
        // Light grey or tinted (a highlight, a shade), not the page's white, not the letters' dark.
        if ((low >= 150 && low <= 246) || (high - low >= 18 && low >= 90)) light += 1
      }
    }
  }
  return all ? light / all : 0
}

/** The person scrolls with the wheel until `quote` (its first occurrence) is in view; answers its boxes. */
async function bringIntoView(quote) {
  for (let i = 0; i < 40; i += 1) {
    const boxes = await textBoxes(quote)
    if (!boxes.length) throw new Error(`"${quote}" is not on the pages`)
    if (await inView(boxes)) return boxes
    const box = await surface()
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await page.mouse.wheel(0, boxes[0].y < box.y ? -400 : 400)
    await page.waitForTimeout(150)
  }
  throw new Error(`"${quote}" does not come into view`)
}
/** The person drags over `quote` (its first occurrence) with the mouse, from its first letter to its last. */
async function dragOver(quote) {
  let boxes = await bringIntoView(quote)
  // A click elsewhere first (after the title), as a press inside a selection would drag the
  // selected text away; then a pause, so the press that starts the drag is no double click.
  const [title] = await textBoxes('Field Notes: Northern Lights')
  if (title && (await inView([title]))) await page.mouse.click(title.x + title.width + 30, title.y + title.height / 2)
  else await page.mouse.click(boxes[0].x + 1, boxes[0].y + boxes[0].height / 2)
  await page.waitForTimeout(900)
  // Where the text is now (the click may have brought the view along).
  boxes = await bringIntoView(quote)
  const first = boxes[0]
  const last = boxes[boxes.length - 1]
  const from = { x: first.x + 1, y: first.y + first.height / 2 }
  const to = { x: last.x + last.width - 1, y: last.y + last.height / 2 }
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 })
  await page.mouse.move(to.x, to.y, { steps: 4 })
  await page.mouse.up()
  await until(async () => (await selectionText()) === quote, 30)
  return boxes
}
/** The person clicks just after `before` (its first occurrence), inside its line. */
async function clickAfter(before) {
  const boxes = await bringIntoView(before)
  const last = boxes[boxes.length - 1]
  if (!last) throw new Error(`"${before}" is not on the pages`)
  await page.mouse.click(last.x + last.width, last.y + last.height / 2)
  await page.waitForTimeout(250)
}
/** The person clicks in the middle of `word` (its first occurrence). */
async function clickInside(word) {
  const [b] = await bringIntoView(word)
  if (!b) throw new Error(`"${word}" is not on the pages`)
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2)
  await page.waitForTimeout(250)
}

const panel = () => kit.getByTestId('doc-comments-panel')
const panelShown = async () => (await panel().count()) > 0 && (await panel().isVisible())
/** Until the canvas, its view and the panel have stayed as they are for a second. */
async function settle() {
  let before = ''
  let same = 0
  for (let i = 0; i < 40 && same < 4; i += 1) {
    await page.waitForTimeout(250)
    const now = JSON.stringify([await surface(), await view(), await panelShown()])
    same = now === before ? same + 1 : 0
    before = now
  }
}
/** The person presses the top bar's Comments button until the panel is `shown`. */
async function showPanel(shown) {
  if ((await panelShown()) === shown) return
  await kit.getByTestId('doc-comments').click()
  await until(async () => (await panelShown()) === shown, 30)
  // The page moves over as the panel comes or goes.
  await settle()
}
const composer = () => kit.getByTestId('doc-comments-panel-composer-input')
const newThread = () => kit.getByTestId('doc-comments-panel-new-thread')
/** The quote the new comment's field shows ('' when none). */
const composerQuote = async () => ((await newThread().count()) ? ((await newThread().locator('.kui-comment-quote').first().textContent().catch(() => '')) ?? '') : '')
const focusedInComposer = () => frame().evaluate(() => document.activeElement?.closest?.('[data-testid="doc-comments-panel-new-thread"]') != null)
/** The marks drawn for thread `id`: its tint's boxes on the screen. */
const markBoxes = async (id) => {
  const rects = kit.locator(`[data-testid^="doc-comment-marker-${id}-rect-"]`)
  const out = []
  for (let i = 0; i < (await rects.count()); i += 1) {
    const b = await rects.nth(i).boundingBox()
    if (b) out.push(b)
  }
  return out
}
/** Whether two lists of boxes cover the same text (each edge within 3 px). */
const sameBoxes = (a, b) => a.length === b.length && a.every((x, i) => Math.abs(x.x - b[i].x) < 3 && Math.abs(x.width - b[i].width) < 3 && Math.abs(x.y - b[i].y) < 3)
/** The context menu, opened by a right click at the middle of `boxes`. */
async function contextMenuOn(boxes) {
  const b = boxes[0]
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2, { button: 'right' })
  const menu = kit.getByTestId('doc-context-menu')
  await until(() => menu.isVisible(), 30)
  return menu
}
/** The floating bar's comment button over the selection (null when the kit has none). */
async function selectionButton(id = 'doc-mini-comment') {
  const button = kit.getByTestId(id)
  await until(async () => (await button.count()) > 0 && (await button.isVisible()), 15)
  return (await button.count()) > 0 && (await button.isVisible()) ? button : null
}
/** The person types `text` into the new comment's field and presses its send button. */
async function typeAndSend(text) {
  await until(() => composer().isVisible(), 30)
  await composer().click()
  await page.keyboard.type(text)
  await kit.getByTestId('doc-comments-panel-composer-send').click()
}

const SAMPLE = 'charged particles from the Sun'
const FIRST_COMMENT = 'Which particles, and how fast?'
/** The host's pages after the sample's: the document runs on for three more pages. */
const MORE_PAGES = (() => {
  const nights = [
    ['Night two', 'We waited by the lake from ten until two. The sky stayed clear and the wind dropped after midnight.', 'A faint arc rose in the north at half past eleven and grew brighter for twenty minutes.', 'By one the arc had broken into curtains that moved slowly from east to west.'],
    ['Night three', 'Clouds came in from the west before dark, and the forecast gave a short gap after midnight.', 'The gap came at a quarter to one and lasted long enough for six photographs.', 'Every picture shows the same pale band low over the hills.'],
    ['Night four', 'The last night was the coldest, and the lenses fogged twice before the sky opened.', 'A corona formed straight overhead just after midnight, the brightest display of the trip.', 'We packed up at three, tired and happy, with the cameras still warm in their bags.'],
  ]
  const commands = [{ command: 'caret.docEnd', params: {} }]
  for (const [title, ...lines] of nights) {
    commands.push({ command: 'page.insertBreak', params: {} }, { command: 'text.insert', params: { text: title } })
    for (let repeat = 0; repeat < 3; repeat += 1) {
      for (const line of lines) commands.push({ command: 'text.newParagraph', params: {} }, { command: 'text.insert', params: { text: line } })
    }
  }
  commands.push({ command: 'caret.docStart', params: {} })
  return commands
})()

/**
 * Opens the mocked host as `as` (editor, commenter or viewer) on the sample, or on `bytes` (base64),
 * with the KDM state an earlier page kept beside them (`kept`, from `mock.kept()`) when given.
 */
async function openAs(as, bytes = null, kept = null) {
  if (bytes) {
    await page.goto(`${origin}/tests/host/comments.html?as=${as}`)
    await page.evaluate(([saved, kdmState]) => {
      sessionStorage.setItem('kition-doc-reopen', saved)
      if (kdmState) sessionStorage.setItem('kition-doc-reopen-kdm-state', JSON.stringify(kdmState))
    }, [bytes, kept])
    await page.reload()
  } else await page.goto(`${origin}/tests/host/comments.html?as=${as}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent === 'ready', null, { timeout: 90_000 })
  await until(() => kit.getByTestId('kit-canvas-surface').isVisible(), 100)
  await until(async () => ((await details()).pages ?? []).length > 0, 100)
  // The comments panel may open a moment later and move the page.
  await settle()
}
/** The host saves the document (as a host's Save does) and answers the bytes written, base64. */
async function hostSave() {
  const before = await page.evaluate(() => window.mock.written)
  await page.evaluate(() => window.mock.connection.save())
  await until(() => page.evaluate((was) => window.mock.written !== null && window.mock.written !== was, before), 100)
  return page.evaluate(() => window.mock.written)
}

// The steps, each with its checks; a step with a check that fails is `fail`, one the kit has no
// way to do is `missing`.
const steps = []
let current = null
const check = (name, ok, detail = '') => {
  current.checks.push({ name, ok: !!ok, detail })
  console.log(`  ${ok ? 'ok  ' : 'FAIL'} ${name}${!ok && detail ? ` - ${detail}` : ''}`)
  return !!ok
}
/**
 * A picture of the moment a step's result is on screen, `<id>-<what>.png` (recording only); `main`
 * makes it the step's picture in result.json.
 */
const snap = async (what, main = false) => {
  if (!recordDir) return
  const name = `${current.id}-${what}.png`
  await page.screenshot({ path: path.join(recordDir, name) }).catch(() => undefined)
  if (main) current.shot = name
}
const missing = (note) => {
  current.missing = note
  console.log(`  MISSING ${note}`)
}
async function step(id, rule, title, body) {
  current = { id, rule, title, checks: [], missing: null, shot: null }
  console.log(`${id}: ${title}`)
  try {
    await body()
  } catch (error) {
    current.checks.push({ name: 'the step ran to its end', ok: false, detail: String(error?.message ?? error).split('\n')[0] })
    console.log(`  FAIL ${String(error?.message ?? error).split('\n')[0]}`)
  }
  const failed = current.checks.find((c) => !c.ok)
  const status = current.missing ? 'missing' : failed ? 'fail' : 'pass'
  const note = current.missing ?? (failed ? `${failed.name}${failed.detail ? `: ${failed.detail}` : ''}`.slice(0, 300) : '')
  // The step's picture: the moment it chose, else the screen at its end.
  const shot = current.shot ?? `${id}.png`
  if (recordDir && !current.shot) await page.screenshot({ path: path.join(recordDir, shot) }).catch(() => undefined)
  steps.push({ id, rule, title, status, ...(note ? { note } : {}), ...(recordDir ? { shot } : {}) })
  console.log(`${status.toUpperCase()} ${id}`)
  // A test stops at its first failed step; a recording goes on.
  if (status !== 'pass' && !recordDir) throw new Error(`${id} ${status}`)
}

let firstThread = null
let saved = null
try {
  await openAs('editor')
  // Setup, the host's: three more pages after the sample's, so the document scrolls.
  await runAll(MORE_PAGES)
  await until(async () => ((await details()).pages ?? []).length >= 4, 100)

  let selectionBoxes = []
  await step('1-select', ['H1'], 'Drag over "charged particles from the Sun" in the sample with the mouse', async () => {
    selectionBoxes = await dragOver(SAMPLE)
    check('the text is selected', (await selectionText()) === SAMPLE, await selectionText())
    check('the selection shows', (await shaded(selectionBoxes)) > 0.4, `shaded ${(await shaded(selectionBoxes)).toFixed(2)}`)
  })

  await step('2-start', ['H3', 'H4'], "Start a comment from the selection's button (else the right-click menu)", async () => {
    const button = await selectionButton()
    if (button) await button.click()
    else {
      const menu = await contextMenuOn(selectionBoxes)
      await menu.getByTestId('doc-menu-new-comment').click()
    }
    check('the comment field opens', await until(() => composer().isVisible(), 30))
    check('the field has the keyboard', await until(focusedInComposer, 20))
    check('the field shows the quoted text', await until(async () => (await composerQuote()) === SAMPLE, 30), await composerQuote())
    // Where the text is now (the panel took room: the page moved).
    await page.waitForTimeout(400)
    const share = await shaded(await textBoxes(SAMPLE))
    check('the selected text stays marked while the field has the keyboard', share > 0.4, `shaded ${share.toFixed(2)}`)
    check('the selection is still the text', (await selectionText()) === SAMPLE, await selectionText())
    await snap('field', true)
    if (!button) check("the selection's own comment button", false, 'the floating toolbar has no comment button; started from the right-click menu')
  })

  await step('3-posted', ['H1', 'H5'], 'Type a sentence, send, close the panel: the mark is on exactly that text', async () => {
    await typeAndSend(FIRST_COMMENT)
    check('the thread is posted', await until(async () => (await threadOn(SAMPLE)) != null, 50), JSON.stringify(await threads()))
    firstThread = (await threadOn(SAMPLE))?.id ?? null
    await showPanel(false)
    check('the panel is closed', !(await panelShown()))
    // Click away from the text: nothing selected.
    const [where] = await textBoxes('Colors by height')
    if (where) await page.mouse.click(where.x + where.width + 30, where.y + where.height / 2)
    await page.waitForTimeout(300)
    check('the mark covers exactly the text', await until(async () => firstThread != null && sameBoxes(await markBoxes(firstThread), await textBoxes(SAMPLE)), 30), JSON.stringify({ marks: firstThread ? await markBoxes(firstThread) : [], text: await textBoxes(SAMPLE) }))
    const text = await textBoxes(SAMPLE)
    const share = await shaded(text)
    check('the commented text is shaded', share > 0.4, `shaded ${share.toFixed(2)}`)
    await snap('marked', true)
    // Review › Display for Review at No Markup (set by the host here): the text is still marked.
    await run('change.markup', { value: 'noMarkup' })
    await page.waitForTimeout(500)
    const plain = await shaded(await textBoxes(SAMPLE))
    await snap('no-markup')
    check('with No Markup shown, the commented text is still shaded', plain > 0.4, `shaded ${plain.toFixed(2)}`)
    await run('change.markup', { value: 'allMarkup' })
    await page.waitForTimeout(300)
  })

  await step('4-mark-press', ['H6'], 'Press the mark: the thread shows beside it', async () => {
    const flag = kit.getByTestId(`doc-comment-marker-${firstThread}-flag`)
    check('the mark has a flag', (await flag.count()) === 1)
    const rect = kit.getByTestId(`doc-comment-marker-${firstThread}-rect-0`)
    const target = (await rect.count()) ? rect : flag
    const box = await target.boundingBox()
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
    const popover = kit.getByTestId(`doc-comment-marker-${firstThread}-popover`)
    check('the thread shows beside the mark', await until(() => popover.isVisible(), 30))
    check('it is the thread', await until(async () => ((await popover.textContent().catch(() => '')) ?? '').includes(FIRST_COMMENT), 20))
    check('the panel stays closed', !(await panelShown()))
    check('the click put the caret in the text (nothing selected)', await until(async () => (await selectionText()) === '', 20), await selectionText())
    await page.waitForTimeout(300)
    await snap('thread', true)
    await page.keyboard.press('Escape')
    await until(async () => !(await popover.isVisible().catch(() => false)), 20)
  })

  await step('5-panel-to-place', ['H7'], 'Scroll to page three, select the thread in the panel with the mouse: the document comes back to it', async () => {
    const box = await surface()
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    for (let i = 0; i < 6; i += 1) {
      await page.mouse.wheel(0, 700)
      await page.waitForTimeout(120)
    }
    await page.waitForTimeout(400)
    check('scrolled away: the commented text is out of view', !(await inView(await textBoxes(SAMPLE))))
    await snap('away')
    await showPanel(true)
    const row = kit.getByTestId('doc-comments-panel-thread').filter({ hasText: FIRST_COMMENT }).first()
    await row.click()
    check('the commented text comes into view', await until(async () => inView(await textBoxes(SAMPLE)), 30), JSON.stringify({ text: await textBoxes(SAMPLE), view: await view() }))
    const marker = kit.getByTestId(`doc-comment-marker-${firstThread}`)
    check('the mark is stronger (selected)', await until(async () => (await marker.getAttribute('data-selected').catch(() => null)) != null, 20))
    await page.waitForTimeout(300)
    await snap('back', true)
    await showPanel(false)
  })

  await step('6-edit-follows', ['H8'], 'Type before the commented text, inside it, delete part of it, then delete all of it', async () => {
    // Before it: " only" after "appear".
    await clickAfter('Auroras appear')
    await page.keyboard.type(' only')
    check('typed before: the thread keeps its text', await until(async () => (await threadOn(SAMPLE))?.id === firstThread, 30), JSON.stringify((await threads()).map((t) => t.anchor?.quote)))
    await snap('before')
    check('the mark moved with the text', await until(async () => sameBoxes(await markBoxes(firstThread), await textBoxes(SAMPLE)), 30), JSON.stringify({ marks: await markBoxes(firstThread), text: await textBoxes(SAMPLE) }))
    // Inside it: " solar" after "charged".
    await clickAfter('only when charged')
    await page.keyboard.type(' solar')
    const wider = 'charged solar particles from the Sun'
    check('typed inside: the thread widens', await until(async () => (await threadOn(wider))?.id === firstThread, 30), JSON.stringify((await threads()).map((t) => t.anchor?.quote)))
    check('the mark widens', await until(async () => sameBoxes(await markBoxes(firstThread), await textBoxes(wider)), 30))
    await snap('widened', true)
    // Part of it: " from the Sun" deleted from after "particles".
    await clickAfter('solar particles')
    for (let i = 0; i < ' from the Sun'.length; i += 1) await page.keyboard.press('Delete')
    const narrower = 'charged solar particles'
    check('deleted a part: the thread narrows', await until(async () => (await threadOn(narrower))?.id === firstThread, 30), JSON.stringify((await threads()).map((t) => t.anchor?.quote)))
    check('the mark narrows', await until(async () => sameBoxes(await markBoxes(firstThread), await textBoxes(narrower)), 30))
    await snap('narrowed')
    // All of it: the thread goes with its text, and comes back with Undo (doc's own rule, D2).
    await dragOver(narrower)
    await page.keyboard.press('Backspace')
    check('deleted all of it: the thread is deleted with its text', await until(async () => (await threads()).every((t) => t.id !== firstThread), 30), JSON.stringify(await threads()))
    await snap('deleted')
    await page.keyboard.press('ControlOrMeta+z')
    check('Undo brings the text and the thread back', await until(async () => (await threadOn(narrower)) != null, 30), JSON.stringify((await threads()).map((t) => t.anchor?.quote)))
    await snap('undone')
    firstThread = (await threadOn(narrower))?.id ?? firstThread
  })

  const COMMENTER_TEXT = 'Spare batteries'
  const COMMENTER_COMMENT = 'How many spares are enough?'
  await step('7-commenter', ['H9', 'H1', 'H3', 'H4'], 'Reopen as a person who may only comment: drag, start from beside the selection, send', async () => {
    saved = await hostSave()
    await openAs('commenter', saved)
    const boxes = await dragOver(COMMENTER_TEXT)
    check('the commenter selects the text with the mouse', (await selectionText()) === COMMENTER_TEXT, await selectionText())
    const button = await selectionButton()
    if (button) await button.click()
    else {
      const menu = await contextMenuOn(boxes)
      await menu.getByTestId('doc-menu-new-comment').click()
    }
    check("the selection's own comment button", button != null, 'none for a commenter; started from the right-click menu')
    check('the field shows the quoted text', await until(async () => (await composerQuote()) === COMMENTER_TEXT, 30), await composerQuote())
    await page.waitForTimeout(400)
    const share = await shaded(await textBoxes(COMMENTER_TEXT))
    check('the selected text stays marked while the field has the keyboard', share > 0.4, `shaded ${share.toFixed(2)}`)
    await snap('field')
    await typeAndSend(COMMENTER_COMMENT)
    check('the commenter\'s thread is posted on the text', await until(async () => (await threadOn(COMMENTER_TEXT))?.comments?.[0]?.body === COMMENTER_COMMENT, 50), JSON.stringify(await threads()))
    await showPanel(false)
    const id = (await threadOn(COMMENTER_TEXT))?.id
    check('its mark covers exactly the text', id != null && (await until(async () => sameBoxes(await markBoxes(id), await textBoxes(COMMENTER_TEXT)), 30)))
    await snap('posted', true)
  })

  await step('8-reopen', ['H5'], "Save, reopen: the threads, their places and their marks are the same (the editor's file; a commenter's session cannot save)", async () => {
    // The editor's document as step 7 opened it, with the KDM state the host kept beside it: a
    // commenter cannot write the file, so their comments live in the KDM state alone (UI-R7), which
    // the frame writes after each comment; the file is unchanged since, so they stay.
    await until(() => page.evaluate(() => window.mock.kept() != null), 100)
    await page.waitForTimeout(500)
    const kept = await page.evaluate(() => window.mock.kept())
    check("the host keeps the commenter's KDM state", kept != null)
    const editorsFile = saved
    await openAs('editor', saved, kept)
    const before = (await threads()).map((t) => ({ quote: t.anchor?.quote, body: t.comments?.[0]?.body })).sort((a, b) => String(a.quote).localeCompare(String(b.quote)))
    check('the editor\'s thread is there', before.length > 0, JSON.stringify(before))
    check("the commenter's thread is there", before.some((t) => t.quote === COMMENTER_TEXT && t.body === COMMENTER_COMMENT), JSON.stringify(before))
    saved = await hostSave()
    await openAs('editor', saved)
    const after = (await threads()).map((t) => ({ quote: t.anchor?.quote, body: t.comments?.[0]?.body })).sort((a, b) => String(a.quote).localeCompare(String(b.quote)))
    check('the same threads on the same text', JSON.stringify(after) === JSON.stringify(before), JSON.stringify({ before, after }))
    for (const thread of await threads()) {
      check(`the mark of "${thread.anchor?.quote}" is on its text`, await until(async () => sameBoxes(await markBoxes(thread.id), await textBoxes(thread.anchor.quote)), 30))
    }
    // The steps after this one start from the editor's file as step 7 saved it, without the
    // commenter's thread: its flag, above "Spare batteries", covers the start of the line above,
    // where step 9 starts its drags.
    saved = editorsFile
    await openAs('editor', saved)
  })

  const ENTRY_TEXT = 'A tripod and a wide lens'
  await step('9-entries', ['H3'], 'Each way to start a comment on a selection: panel New, the shortcut, the right-click menu, the selection button', async () => {
    const opensOn = async (name, start, picture) => {
      const boxes = await dragOver(ENTRY_TEXT)
      const started = await start(boxes)
      if (started === false) return
      const ok = await until(async () => (await composerQuote()) === ENTRY_TEXT, 30)
      check(`${name}: the field opens on the selection`, ok, await composerQuote())
      await snap(`${picture}-field`)
      if (await composer().isVisible().catch(() => false)) {
        await composer().click()
        await page.keyboard.press('Escape')
        await until(async () => !(await composer().isVisible().catch(() => false)), 20)
      }
    }
    await showPanel(true)
    await opensOn("the panel's New", async () => {
      const button = kit.getByTestId('doc-comments-panel-new')
      if (!check("the panel's New is there", (await button.count()) > 0)) return false
      await button.click()
    }, 'panel-new')
    await opensOn('the shortcut (Cmd/Ctrl+Alt+M)', async () => {
      await page.keyboard.press('ControlOrMeta+Alt+m')
    }, 'shortcut')
    await showPanel(false)
    await opensOn('the right-click menu', async (boxes) => {
      const menu = await contextMenuOn(boxes)
      await snap('menu', true)
      const row = menu.getByTestId('doc-menu-new-comment')
      if (!check('the menu has New Comment', (await row.count()) > 0)) return false
      await row.click()
    }, 'menu')
    await showPanel(false)
    await opensOn("the selection's button", async () => {
      const button = await selectionButton()
      if (!check("the selection has a comment button", button != null, 'the floating toolbar has no comment button')) return false
      await snap('button')
      await button.click()
    }, 'button')
    await showPanel(false)
  })

  await step('10-nothing', ['H2'], 'Nothing selected (caret in "oxygen"), New Comment: the word at the caret', async () => {
    await clickInside('oxygen')
    check('nothing is selected', (await selectionText()) === '', await selectionText())
    await page.keyboard.press('ControlOrMeta+Alt+m')
    check('the field opens', await until(() => composer().isVisible(), 30))
    check('the field shows the word', await until(async () => (await composerQuote()) === 'oxygen', 20), await composerQuote())
    await page.waitForTimeout(300)
    await snap('field', true)
    await typeAndSend('Which kind of oxygen?')
    check('the thread is on the word', await until(async () => (await threadOn('oxygen')) != null, 50), JSON.stringify((await threads()).map((t) => t.anchor?.quote)))
    await showPanel(false)
  })

  await step('11-keyboard', ['H10'], 'After sending (Cmd/Ctrl+Enter) and after Escape, the next key goes to the document', async () => {
    await clickAfter('A red flashlight')
    await page.keyboard.press('ControlOrMeta+Alt+m')
    await until(() => composer().isVisible(), 30)
    await until(focusedInComposer, 20)
    // The person reads what the field is on (the word at the caret), then writes.
    await until(async () => (await composerQuote()) === 'flashlight', 30)
    await page.keyboard.type('Bring two.')
    await page.keyboard.press('ControlOrMeta+Enter')
    check('sent', await until(async () => (await threads()).some((t) => t.comments?.[0]?.body === 'Bring two.'), 50))
    check('sent, the caret is after the commented word (nothing selected to type over)', await until(async () => (await selectionText()) === '', 30), await selectionText())
    await page.keyboard.type('X')
    check('after sending, the next key types in the document', await until(async () => (await bodyText()).includes('X'), 20))
    // The caret is after the comment's end mark: what is typed on is not commented.
    const sent = (await threads()).find((t) => t.comments?.[0]?.body === 'Bring two.')
    check('the key typed after sending is outside the comment', sent?.anchor?.quote === 'flashlight', sent?.anchor?.quote)
    await page.waitForTimeout(300)
    await snap('typed-after-send', true)
    await page.keyboard.press('Backspace')
    await page.keyboard.press('ControlOrMeta+Alt+m')
    await until(() => composer().isVisible(), 30)
    await until(focusedInComposer, 20)
    await until(async () => (await composerQuote()) === 'flashlight', 30)
    await page.keyboard.type('Never mind')
    await page.keyboard.press('Escape')
    check('dropped, the word New Comment selected is let go', await until(async () => (await selectionText()) === '', 30), await selectionText())
    await page.keyboard.type('Y')
    check('after Escape, the next key types in the document', await until(async () => (await bodyText()).includes('Y'), 20))
    await page.waitForTimeout(300)
    await snap('typed-after-escape')
    await page.keyboard.press('Backspace')
    await showPanel(false)
  })

  await step('12-viewer', ['H9', 'H6'], 'A person who may only view: sees the marks, opens a thread, has no New', async () => {
    saved = await hostSave()
    await openAs('viewer', saved)
    const all = await threads()
    const marked = all.filter((t) => !t.resolved)
    let shown = 0
    for (const t of marked) if ((await kit.getByTestId(`doc-comment-marker-${t.id}`).count()) > 0) shown += 1
    check('the marks show', marked.length > 0 && shown === marked.length, `${shown} of ${marked.length}`)
    const one = marked.find((t) => t.anchor?.quote === COMMENTER_TEXT) ?? marked[0]
    const flag = kit.getByTestId(`doc-comment-marker-${one.id}-flag`)
    await flag.click()
    const popover = kit.getByTestId(`doc-comment-marker-${one.id}-popover`)
    check('pressing a mark opens its thread', await until(() => popover.isVisible(), 30))
    await page.waitForTimeout(400)
    await snap('thread', true)
    await page.keyboard.press('Escape')
    await showPanel(true)
    check("the panel has no New", (await kit.getByTestId('doc-comments-panel-new').count()) === 0)
    const boxes = await dragOver(ENTRY_TEXT)
    const menu = await contextMenuOn(boxes)
    check('the right-click menu has no New Comment', (await menu.getByTestId('doc-menu-new-comment').count()) === 0)
    await snap('menu')
    await page.keyboard.press('Escape')
    check('no comment button by the selection', (await selectionButton()) == null)
    await page.keyboard.press('ControlOrMeta+Alt+m')
    await page.waitForTimeout(400)
    check('the shortcut opens no field', !(await composer().isVisible().catch(() => false)))
  })

  /** The person suggests `text` for `quote` by hand (the selection's button, else the right-click menu), with `comment`. */
  const suggestByHand = async (quote, text, comment, picture) => {
    const boxes = await dragOver(quote)
    check(`"${quote}" is selected`, (await selectionText()) === quote, JSON.stringify({ selected: await selectionText(), boxes, view: await view(), panel: await panelShown() }))
    const button = await selectionButton('doc-mini-suggest')
    if (button) await button.click()
    else {
      const menu = await contextMenuOn(boxes)
      const row = menu.getByTestId('doc-menu-suggest')
      if ((await row.count()) === 0) {
        await page.keyboard.press('Escape')
        return false
      }
      await row.click()
    }
    const field = kit.getByTestId('doc-suggest-text')
    check('the suggestion field opens', await until(() => field.isVisible(), 30))
    check('it shows the text to change', ((await kit.getByTestId('doc-suggest').textContent().catch(() => '')) ?? '').includes(quote))
    await field.click()
    await page.keyboard.type(text)
    await kit.getByTestId('doc-suggest-comment').click()
    await page.keyboard.type(comment)
    await snap(`box-${picture}`, picture === 'editor')
    await kit.getByTestId('doc-suggest-send').click()
    check(`the suggestion on "${quote}" is posted`, await until(async () => (await threadOn(quote))?.comments?.[0]?.suggest?.text === text, 50), JSON.stringify(await threads()))
    return true
  }
  await step('13-suggest', ['H3', 'H9'], 'Suggest a change for a selection by hand: an editor, who may accept it, then a commenter, who may not', async () => {
    // The editor's file as step 12 saved it.
    await openAs('editor', saved)
    if (!(await suggestByHand('Colors by height', 'Colours by height', 'British spelling, as elsewhere.', 'editor'))) {
      missing('No way to write a suggestion by hand: neither the selection nor the right-click menu has "Suggest a change".')
      return
    }
    await showPanel(true)
    const row = kit.getByTestId('doc-comments-panel-thread').filter({ hasText: 'British spelling' }).first()
    await row.click()
    const accept = row.getByTestId('doc-suggestion-accept')
    check('an editor has Accept', await until(async () => (await accept.count()) > 0, 30))
    await snap('accept')
    if ((await accept.count()) > 0) await accept.click()
    check('accepted: the text changes', await until(async () => (await bodyText()).includes('Colours by height'), 30))
    await snap('accepted')
    saved = await hostSave()
    await openAs('commenter', saved)
    await suggestByHand('A red flashlight', 'A red headlamp', 'Hands free.', 'commenter')
    await showPanel(true)
    const mine = kit.getByTestId('doc-comments-panel-thread').filter({ hasText: 'Hands free.' }).first()
    check('a commenter sees the suggestion in the panel', await until(async () => (await mine.count()) > 0 && (await mine.getByTestId('doc-suggestion').count()) > 0, 50))
    // Chosen in the panel, the thread shows its change.
    await mine.click()
    await page.waitForTimeout(300)
    check('with no Accept', (await mine.getByTestId('doc-suggestion-accept').count()) === 0)
    await snap('commenter-panel')
  })

  if (!recordDir) {
    current = { checks: [] }
    if (errors.length) throw new Error(`page errors: ${errors.slice(0, 3).join(' | ')}`)
  }
} catch (error) {
  if (!String(error?.message).match(/^\d+-[a-z-]+ (fail|missing)$/)) {
    console.log(`FAIL ${error?.stack ?? error}`)
    steps.push({ id: 'error', rule: [], title: 'The script stopped', status: 'fail', note: String(error?.message ?? error).split('\n')[0] })
  }
} finally {
  await close('browser', browser).catch(() => undefined)
  await close('server', server).catch(() => undefined)
}

if (recordDir) {
  fs.writeFileSync(path.join(recordDir, 'result.json'), `${JSON.stringify({ kit: 'doc', browser: which, commit: commit(), steps }, null, 2)}\n`)
  console.log(`recorded ${steps.length} steps in ${recordDir}`)
}
const bad = steps.filter((s) => s.status === 'fail' || s.status === 'missing')
if (errors.length) console.log(`page errors: ${errors.slice(0, 5).join(' | ')}`)
console.log(bad.length || errors.length ? `${bad.length} step(s) not passing (${which})` : `all passed (${which})`)
process.exit(recordDir ? 0 : bad.length || errors.length ? 1 : 0)
