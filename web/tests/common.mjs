// KitCommon 1.0's shared editor test on the Doc kit's sample, through the development host:
// node tests/common.mjs [chromium|webkit]. kition-base's `checkCommonEditor`
// (`@kition/base/dev-host/common-smoke`) checks what the editor frame draws for every kit: the status
// bar, the export button and the export dialog with the manifest's formats and Cancel before
// Export, the File menu's rows in their order, the comments button and panel, the find bar, the
// command palette and the zoom control. Keys this kit's commands hold (Mod+Shift+E Track Changes,
// Mod+Shift+P Font Size, Mod+Alt+F Footnote) stay the kit's, and the shared test does not press
// them; Mod+Alt+M is New Comment, as in every kit, and the shared test presses it. It runs once the
// frame says it is ready (`data-ready`). Prints PASS or FAIL per step. Run it with no HTTP proxy
// set: the dev server is on loopback.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { close } from './close.mjs'
import { checkCommonEditor } from '@kition/base/dev-host/common-smoke'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
let failures = 0
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage()
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto(`${origin}/dev.html?modes=classic&locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  const kit = await (await page.waitForSelector('#kit')).contentFrame()
  const results = await checkCommonEditor(kit, { exports: manifest.exports.length, comments: true, find: true, zoom: true })
  for (const result of results) {
    if (!result.ok) failures += 1
    console.log(`${result.ok ? 'PASS' : 'FAIL'} ${manifest.id} ${result.step} - ${result.detail}`)
  }
  await kit.getByTestId('ribbon-tab-File').click()
  const previousFiles = await page.evaluate(() => [...window.devHost.files.keys()])
  await kit.getByTestId('doc-cmd-file.saveCopy').click()
  await page.waitForFunction((previous) => [...window.devHost.files].some(([name, file]) => {
    const bytes = new Uint8Array(file.bytes)
    return !previous.includes(name) && name.endsWith('.docx') && bytes[0] === 0x50 && bytes[1] === 0x4b
  }), previousFiles)
  // The command palette: Font Size holds the shared Cmd+Shift+P, so this kit's key opens it (the
  // File menu has no row for it).
  await kit.getByTestId('kit-text-sink').focus()
  await page.keyboard.press('ControlOrMeta+Alt+Shift+P')
  await kit.getByTestId('doc-palette-field').waitFor({ state: 'visible' })
  await kit.getByTestId('doc-palette-field').press('Escape')
  await kit.getByTestId('kit-text-sink').focus()
  await page.keyboard.press('ControlOrMeta+f')
  const field = kit.getByTestId('doc-find-bar-input')
  await field.fill('charged part[ia]cles')
  const count = kit.getByTestId('doc-find-bar-count')
  await kit.getByTestId('doc-find-regex').click()
  await kit.waitForFunction(() => /^[1-9]/.test(document.querySelector('[data-testid=doc-find-bar-count]')?.textContent ?? ''))
  assert.match(await count.textContent(), /^[1-9]/)
  await field.fill('')
  await field.press('Escape')
  if (errors.length) failures += 1
  console.log(`${errors.length ? 'FAIL' : 'PASS'} no page errors${errors.length ? ` - ${errors.join(' | ')}` : ''}`)
} finally {
  await close('browser', browser)
  await close('server', server)
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)
