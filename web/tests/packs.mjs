// The engine comes in packs (engine-packs.json): who only looks at a document gets the first alone; who edits
// it sees it before the others came, and what is typed meanwhile is done once they did.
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

/** Opens the sample in a page of its own and waits until its first page is drawn. */
async function opened(query) {
  asked = []
  const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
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
  const viewer = await opened('&role=viewer')
  await viewer.surface.hover()
  await viewer.page.mouse.wheel(0, 800)
  await viewer.page.mouse.wheel(0, -800)
  const at = await viewer.surface.boundingBox()
  await viewer.page.mouse.dblclick(at.x + at.width / 2, at.y + 160)
  await viewer.page.keyboard.press('ControlOrMeta+c')
  await viewer.page.waitForTimeout(1500)
  assert.deepEqual(asked, [], 'who only looks at the document needs the first pack alone')
  await viewer.page.close()
  console.log(`PASS ${which}: a viewer reads only the first pack`)

  held = true
  const editor = await opened('')
  await editor.page.waitForTimeout(500)
  assert(asked.length > 0 && asked.every((pack) => pack === 'edit'), `the next pack is asked for once the page is drawn, and again while it cannot be had: ${asked}`)
  const before = await editor.ink()
  const box = await editor.surface.boundingBox()
  await editor.page.mouse.click(box.x + box.width / 2, box.y + 160)
  await editor.page.keyboard.type('MMMMMMMMMM')
  await editor.page.waitForTimeout(500)
  assert(!/revision [1-9]/.test(await status(editor.page)), 'nothing is typed yet')
  held = false
  await editor.page.waitForFunction(() => /revision \d{2}/.test(document.getElementById('status')?.textContent ?? ''), null, { timeout: 40_000 })
  await editor.page.waitForTimeout(500)
  assert((await editor.ink()) > before, 'what was typed is drawn')
  for (let tries = 0; !asked.includes('rare') && tries < 100; tries += 1) await editor.page.waitForTimeout(100)
  assert.equal(asked.at(-1), 'rare', 'the last pack comes after it')
  console.log(`PASS ${which}: what is typed before a pack came is done once it did`)
} finally {
  await browser.close()
  await server.close()
}
