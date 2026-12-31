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
const status = (page) => page.locator('#status').textContent()
const PATH = 'Sample.docx'
const file = (page) => page.evaluate((path) => {
  const { version, bytes } = window.devHost.files.get(path)
  return { version, bytes: [...new Uint8Array(bytes)] }
}, PATH)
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

  held = true
  const editor = await opened('')
  await editor.page.waitForTimeout(500)
  assert(asked.length > 0 && asked.every((pack) => pack === 'edit'), `the next pack is asked for once the page is drawn, and again while it cannot be had: ${asked}`)
  const before = await editor.ink()
  const box = await editor.surface.boundingBox()
  await editor.page.mouse.click(box.x + box.width / 2, box.y + 160)
  await editor.page.keyboard.press('Home')
  await editor.page.keyboard.type('Quick 1 brown 2 fox')
  const { version } = await file(editor.page)
  await until(editor.page, async () => (await status(editor.page)).includes('unsaved'), 'the document is unsaved from the first letter on')
  await editor.page.keyboard.press('ControlOrMeta+s')
  await editor.page.keyboard.type(' later')
  await editor.page.waitForTimeout(500)
  assert(!/revision [1-9]/.test(await status(editor.page)), 'nothing is typed yet')
  assert.equal((await file(editor.page)).version, version, 'nothing is saved yet')
  held = false
  await until(editor.page, async () => (await bodyText(editor.page)).includes('Quick 1 brown 2 fox later'), 'what was typed is in the document, each letter once and in its place')
  await until(editor.page, async () => (await editor.ink()) > before, 'what was typed is drawn')
  await until(editor.page, async () => (await file(editor.page)).version > version, 'the save is done')
  await until(editor.page, async () => asked.at(-1) === 'rare', 'the last pack comes after it')
  const saved = (await file(editor.page)).bytes
  const reader = await opened('')
  await reader.page.evaluate(([path, bytes]) => window.devHost.open(path, new Uint8Array(bytes).buffer), [PATH, saved])
  const line = async (page) => (await bodyText(page)).split('\n').find((text) => text.includes('Quick 1'))
  await until(reader.page, async () => Boolean(await line(reader.page)), 'the saved file has what was typed before it was saved')
  // A save takes what is there in its turn, which may be some of what was typed after it was asked for.
  const [kept, typed] = [await line(reader.page), await line(editor.page)]
  assert([' later', ' late', ' lat', ' la', ' l', ' ', ''].some((later) => kept === typed.replace(' later', later)), `and nothing else is other in it: ${kept}`)
  await reader.page.close()
  console.log(`PASS ${which}: what is typed and saved before a pack came is done once it did`)
} finally {
  await browser.close()
  await server.close()
}
