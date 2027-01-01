// File › Export › in a real browser, through the development host: node tests/export.mjs [chromium|webkit]
// The editor frame's export dialog (KitCommon CM-F): the engine draws the file and the host writes
// it as a new file (`host/write` mode `export`): the editor says it exported only when the host
// answers, names the file the host wrote, and shows the host's error when it refuses. The agent's
// export command answers the same bytes.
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
// The first bytes of a workspace file, as text, or null while it is not there.
const head = (name) => page.evaluate((file) => {
  const found = window.devHost.files.get(file)
  return found ? String.fromCharCode(...new Uint8Array(found.bytes).slice(0, 8)) : null
}, name)
const names = () => page.evaluate(() => [...window.devHost.files.keys()])
// Whether a workspace file's bytes hold `text` (read as Latin-1).
const holds = (name, text) => page.evaluate(([file, wanted]) => {
  const found = window.devHost.files.get(file)
  return found ? new TextDecoder('latin1').decode(found.bytes).includes(wanted) : false
}, [name, text])

try {
  await page.goto(`${origin}/dev.html?modes=classic&locale=en-US`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  const kit = page.frameLocator('#kit')
  const toasts = (level) => kit.locator(`.kui-toast[data-level=${level}]`).allTextContents().then((all) => all.join(' | '))
  await page.waitForTimeout(1000)
  const pages = Number((await kit.getByTestId('doc-status').textContent()).match(/of (\d+)/)?.[1] ?? 1)

  // File › Export › More Export Options… opens the export dialog; Export with a format and a scope writes the file.
  const dialog = kit.getByTestId('doc-export-dialog')
  const openExport = async () => {
    await kit.getByTestId('ribbon-tab-File').click()
    await kit.getByTestId('doc-file-export-menu').hover()
    await kit.getByTestId('doc-file-export-more').click()
    await dialog.waitFor({ state: 'visible' })
  }
  const exportAs = async (format, scope) => {
    await openExport()
    await kit.getByTestId(`doc-export-dialog-format-${format}`).click()
    // A format with one scope (PNG: the current page) shows no scope row.
    const scoped = kit.getByTestId(`doc-export-dialog-scope-${scope}`)
    if (await scoped.count()) await scoped.click()
    await kit.getByTestId('doc-export-dialog-export').click()
  }
  await kit.getByTestId('ribbon-tab-File').click()
  step('the File menu offers one Export ›', (await kit.getByTestId('doc-file-export-menu').count()) === 1)
  step('no export command of one format in the File menu', (await kit.locator('[data-testid^="doc-cmd-file.export"]').count()) === 0)
  // File is a menu now, not a tab: close it before the next opens it.
  await page.keyboard.press('Escape')

  await openExport()
  const choices = []
  for (const format of ['pdf', 'png', 'docx']) choices.push(await kit.getByTestId(`doc-export-dialog-format-${format}`).allTextContents())
  step('the dialog offers PDF, PNG and Word Document', JSON.stringify(choices) === '[["PDF"],["PNG"],["Word Document"]]', JSON.stringify(choices))
  await kit.getByTestId('doc-export-dialog-cancel').click()
  await dialog.waitFor({ state: 'hidden' })

  await exportAs('pdf', 'all')
  await until(async () => (await head('Sample.pdf')) != null || (await toasts('error')) !== '')
  step('Export PDF writes Sample.pdf through the host', (await head('Sample.pdf'))?.startsWith('%PDF-'), `${await head('Sample.pdf')} ${await toasts('error')} files ${await names()}`)
  step('the PDF carries the document\'s text in embedded fonts', (await holds('Sample.pdf', '/FontFile')) && (await holds('Sample.pdf', '/Type /Page') || await holds('Sample.pdf', '/Type/Page')))
  await until(async () => (await toasts('success')).includes('Sample.pdf'))
  step('says it exported, naming the file the host wrote', (await toasts('success')).includes('Sample.pdf'), await toasts('success'))

  const png = pages > 1 ? 'Sample - 1.png' : 'Sample.png'
  await exportAs('png', 'current')
  await until(async () => (await head(png)) != null || (await toasts('error')) !== '')
  step('Export Page as PNG writes the current page through the host', (await head(png))?.startsWith('\x89PNG'), `${png}: ${await head(png)} files ${await names()}`)

  // A second PDF: the host never replaces a file, and the editor names the one it chose.
  await exportAs('pdf', 'all')
  await until(async () => (await head('Sample 2.pdf')) != null)
  await until(async () => (await toasts('success')).includes('Sample 2.pdf'))
  step('a second export is the new file the host names', (await head('Sample 2.pdf'))?.startsWith('%PDF-') && (await toasts('success')).includes('Sample 2.pdf'), await toasts('success'))

  // The host receives the requested name even when it chooses a different name for a collision.
  const requested = await page.evaluate(() => window.devHost.exportNames.slice())
  step('the host received the document and page names', JSON.stringify(requested) === JSON.stringify(['Sample.pdf', png, 'Sample.pdf']), JSON.stringify(requested))

  await openExport()
  await kit.getByTestId('doc-export-dialog-format-png').click()
  const name = kit.getByTestId('doc-export-dialog-file-name')
  step('the file name suggests the current page', await name.inputValue() === png.slice(0, -4))
  await name.fill('Review proof')
  await kit.getByTestId('doc-export-dialog-field-scale-3').click()
  await kit.getByTestId('doc-export-dialog-format-pdf').click()
  await kit.getByTestId('doc-export-dialog-export').click()
  await dialog.waitFor({ state: 'hidden' })
  const typed = await page.evaluate((start) => window.devHost.exportNames.slice(start), requested.length)
  step('changing from PNG to PDF exports once with the typed stem and the new extension',
    JSON.stringify(typed) === '["Review proof.pdf"]' && (await head('Review proof.pdf'))?.startsWith('%PDF-'), JSON.stringify(typed))

  // A Word document is the whole document: no scope to choose, and the file is a package.
  await openExport()
  await kit.getByTestId('doc-export-dialog-format-docx').click()
  step('a Word document takes no scope', (await kit.locator('[data-testid^="doc-export-dialog-scope-"]').count()) === 0)
  await name.fill('Handed on')
  await kit.getByTestId('doc-export-dialog-export').click()
  await dialog.waitFor({ state: 'hidden' })
  await until(async () => (await head('Handed on.docx')) != null)
  step('Export Word Document writes a .docx through the host', (await head('Handed on.docx'))?.startsWith('PK'), `${await head('Handed on.docx')} files ${await names()}`)

  // The host refuses the write: the editor shows its error in the dialog, which stays open, and
  // claims nothing.
  await page.evaluate(() => {
    const files = window.devHost.files
    files.set = () => {
      throw new Error('the workspace disk is full')
    }
  })
  const before = (await names()).length
  await exportAs('pdf', 'all')
  const error = kit.getByTestId('doc-export-dialog-error')
  await until(async () => ((await error.count()) ? (await error.textContent()) : '').includes('the workspace disk is full'))
  step('the host\'s refusal shows as the export\'s error', (await error.count()) === 1 && (await error.textContent()).includes('the workspace disk is full'), (await error.count()) ? await error.textContent() : 'no error shown')
  step('and no file is claimed or written', (await names()).length === before && !(await toasts('success')).includes('Sample 3.pdf'))
  await kit.getByTestId('doc-export-dialog-cancel').click()
  await page.evaluate(() => {
    delete window.devHost.files.set
  })

  // The agent's export (kit.json `agent.export`): the open editor runs the engine's command, which
  // answers the file for the host to write.
  const agent = await page.evaluate(async () => {
    const result = await window.devHost.connection().ai.run([{ command: 'file.export', params: { format: 'pdf' } }], false)
    return result.completed[0].result
  })
  step('the agent\'s export command answers the PDF bytes', agent?.extension === 'pdf' && atob(agent.data.slice(0, 8)).startsWith('%PDF-'), JSON.stringify(agent).slice(0, 120))
  const changes = await page.evaluate(() => window.devHost.changes.filter((state) => state.dirty).length)
  step('exporting does not change the document', changes === 0, `${changes} dirty changes`)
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
