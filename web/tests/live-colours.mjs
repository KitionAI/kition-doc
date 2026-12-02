import assert from 'node:assert/strict'
import { open } from './hand/harness.mjs'

const e = await open({ query: 'locale=en-US&presence=1&leases=1&replica=1&live=1', init: () => {
  window.docNotices = []
  window.docGrants = []
  window.docReplicaChanges = 0
  const post = MessagePort.prototype.postMessage
  MessagePort.prototype.postMessage = function(message, ...args) {
    if (message?.method === 'host/leaseAcquire') window.docGrants.push(message.params.scope)
    if (message?.method === 'host/notify') window.docNotices.push(message.params)
    if (message?.method === 'replica/changed') window.docReplicaChanges++
    return post.call(this, message, ...args)
  }
} })
const peer = { name: 'Ada', principal: 'ada', color: '#bd4776', selection: [] }
const pos = off => ({ story: 'body', path: [0], off })
try {
  const outputs = async () => {
    const result = []
    for (const format of ['pdf', 'png']) result.push((await e.ask('file.export', { format })).data)
    result.push(await e.page.evaluate(async () => (await window.devHost.connection().ai.preview(256)).png))
    for (const bytes of result) assert(bytes?.length > 64)
    return result
  }
  const clean = await outputs()
  await e.setup('select.range', { anchor: pos(0), focus: pos(3) })
  assert(await e.until(() => e.page.evaluate(() => Boolean(window.devHost.presences.at(-1)?.textRange))), 'presence carries both ends of the selected text')
  const current = await e.page.evaluate(() => window.devHost.presences.at(-1))
  for (const scheme of ['light', 'dark']) {
    await e.page.evaluate(({ current, peer, scheme }) => {
      window.devHost.setScheme(scheme)
      window.devHost.setPeers([{ ...peer, selection: current.selection, caret: current.caret, textRange: current.textRange }])
    }, { current, peer, scheme })
    for (const kind of ['caret', 'selection']) {
      const mark = e.kit.locator('[data-mark="' + kind + '"]').first()
      await mark.waitFor()
      if (kind === 'caret') await e.page.mouse.move(...await mark.boundingBox().then(b => [b.x + 1, b.y + 3]))
      if (kind === 'caret') assert.equal(await mark.locator('.kui-collaborator-flag').textContent(), peer.name)
      const png = await mark.screenshot()
      assert(await e.page.evaluate(async encoded => {
        const image = new Image()
        image.src = 'data:image/png;base64,' + encoded
        await image.decode()
        const canvas = document.createElement('canvas')
        canvas.width = image.width
        canvas.height = image.height
        const ctx = canvas.getContext('2d')
        ctx.drawImage(image, 0, 0)
        const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height).data
        for (let i = 0; i < pixels.length; i += 4) {
          if (pixels[i] === 189 && pixels[i + 1] === 71 && pixels[i + 2] === 118) return true
        }
        return false
      }, png.toString('base64')), scheme + ' ' + kind + ' includes the assigned colour')
    }
  }
  assert.deepEqual(await outputs(), clean, 'PDF, raster export and thumbnail ignore peer marks')
  await e.page.emulateMedia({ media: 'print' })
  assert(await e.kit.locator('[data-mark="caret"]').first().isHidden())
  await e.page.emulateMedia({ media: 'screen' })
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  await e.setup('caret.docEnd')
  await e.setup('text.newParagraph')
  await e.setup('table.insert', { rows: 2, cols: 2 })
  await e.setup('table.insertRowBelow')
  const scope = await e.frame().evaluate(() => window.docGrants.findLast(s => s.startsWith('table:')))
  assert(scope, 'inserting a row leases the table by identity')
  await e.page.evaluate(({ scope, peer }) => window.devHost.setPeers([peer], [{ scope, holder: { principalId: peer.principal, name: peer.name, color: peer.color, self: false } }]), { scope, peer })
  const before = await e.ask('file.inspect', { text: true })
  const history = (await e.details()).undo
  const held = e.kit.locator('[data-mark="lease"]').first()
  await held.waitFor()
  for (const scheme of ['light', 'dark']) {
    await e.page.evaluate(s => window.devHost.setScheme(s), scheme)
    assert(await held.screenshot().then(png => png.length > 64))
    assert.equal(await held.evaluate(el => getComputedStyle(el).borderColor), 'rgb(189, 71, 118)')
  }
  await e.setup('table.deleteTable')
  assert(await e.until(() => e.frame().evaluate(() => window.docNotices.some(n => n.title.includes('Ada') && n.color === '#bd4776'))))
  assert.deepEqual((await e.ask('file.inspect', { text: true })).blocks, before.blocks)
  assert.deepEqual((await e.details()).undo, history)
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  await e.setup('text.insert', { text: 'saved with the replica' })
  assert(await e.until(() => e.frame().evaluate(() => window.docReplicaChanges > 0)))
  await e.page.evaluate(async () => { await window.devHost.connection().save(); await window.devHost.reload() })
  await e.kit.getByTestId('kit-canvas-surface').waitFor()
  await e.read('file.selection')
  assert.equal(await e.frame().evaluate(() => window.docReplicaChanges), 0, 'cold open emits no replica/changed')
} finally {
  await e.close()
}
