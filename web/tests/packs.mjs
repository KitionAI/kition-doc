// The engine comes in packs (engine-packs.json): who only looks at a document, or may comment on it, gets the
// first alone; who edits it sees it before the others came, and what is typed and saved meanwhile is done in its
// order once they did.
//   node tests/packs.mjs <chromium|webkit>
import assert from 'node:assert/strict'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
/** The packs asked for, in order; while `held` is set the server has none of them. */
let asked = []
let held = false
const packs = {
  name: 'packs',
  configureServer(server) {
    server.middlewares.use((request, response, next) => {
      const pack = /\/engine\/(edit|rare)-[0-9a-f]+\.wasm/.exec(request.url ?? '')?.[1]
      if (!pack) return next()
      asked.push(pack)
      if (!held) return next()
      response.statusCode = 503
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

/** Opens the sample in a page of its own and waits until its first page is drawn. */
async function opened(query) {
  asked = []
  const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
  await page.addInitScript(() => window.localStorage.setItem('kit.doc.autosave', 'off'))
  await page.goto(`${origin}/dev.html?locale=en-US${query}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60_000 })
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
    await page.waitForTimeout(1500)
    assert.deepEqual(asked, [], `a ${role} who only looks at the document needs the first pack alone`)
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

  held = true
  const editor = await opened('')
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
  console.log(`PASS ${which}: what is typed and saved before a pack came is done once it did`)
} finally {
  await browser.close()
  await server.close()
}
