import assert from 'node:assert/strict'
import { open } from './hand/harness.mjs'

const e = await open({ query: 'locale=en-US&presence=1&leases=1&kdm-state=1&live=1', init: () => {
  window.docNotices = []
  window.docGrants = []
  window.docKdmStateChanges = 0
  const post = MessagePort.prototype.postMessage
  MessagePort.prototype.postMessage = function(message, ...args) {
    if (message?.method === 'host/leaseAcquire') window.docGrants.push(message.params.scope)
    if (message?.method === 'host/notify') window.docNotices.push(message.params)
    if (message?.method === 'kdmState/changed') window.docKdmStateChanges++
    return post.call(this, message, ...args)
  }
} })
const peer = { name: 'Ada', principal: 'ada', color: '#bd4776', selection: [] }
const pos = off => ({ story: 'body', path: [0], off })
const hasPeerColour = png => e.page.evaluate(async encoded => {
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
}, png.toString('base64'))
try {
  const outputs = async () => {
    const result = []
    for (const format of ['pdf', 'png']) result.push((await e.ask('file.export', { format })).data)
    result.push((await e.ask('file.print', { copies: 2 })).data)
    result.push(await e.page.evaluate(async () => (await window.devHost.connection().ai.preview(256)).png))
    for (const bytes of result) assert(bytes?.length > 64)
    return result
  }
  await e.setup('select.range', { anchor: pos(0), focus: pos(3) })
  assert(await e.until(() => e.page.evaluate(() => Boolean(window.devHost.presences.at(-1)?.textRange))), 'presence carries both ends of the selected text')
  const current = await e.page.evaluate(() => window.devHost.presences.at(-1))
  for (const scheme of ['light', 'dark']) {
    await e.page.evaluate(s => { window.devHost.setPeers([], []); window.devHost.setScheme(s) }, scheme)
    await e.kit.locator('[data-mark="caret"]').waitFor({ state: 'hidden' })
    await e.frame().waitForFunction(s => document.documentElement.dataset.colorScheme === s, scheme)
    const clean = await outputs()
    await e.page.evaluate(({ current, peer }) => {
      window.devHost.setPeers([{ ...peer, selection: current.selection, caret: current.caret, textRange: current.textRange }])
    }, { current, peer })
    for (const kind of ['caret', 'selection']) {
      const mark = e.kit.locator('[data-mark="' + kind + '"]').first()
      await mark.waitFor()
      if (kind === 'caret') await e.page.mouse.move(...await mark.boundingBox().then(b => [b.x + 1, b.y + 3]))
      if (kind === 'caret') assert.equal(await mark.locator('.kui-collaborator-flag').textContent(), peer.name)
      const png = await mark.screenshot()
      assert(await hasPeerColour(png), scheme + ' ' + kind + ' includes the assigned colour')
    }
    assert.deepEqual(await outputs(), clean, 'PDF, raster export and thumbnail ignore peer marks')
  }
  await e.page.emulateMedia({ media: 'print' })
  assert(await e.kit.locator('[data-mark="caret"]').first().isHidden())
  await e.page.emulateMedia({ media: 'screen' })
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  await e.setup('caret.docEnd')
  await e.setup('text.newParagraph')
  await e.setup('table.insert', { rows: 2, columns: 2 })
  await e.setup('table.insertRowBelow')
  const scope = await e.frame().evaluate(() => window.docGrants.findLast(s => s.startsWith('table:')))
  assert(scope, 'inserting a row leases the table by identity')
  await e.page.evaluate(({ scope, peer }) => window.devHost.setPeers([peer], [{ scope, holder: { principalId: peer.principal, name: peer.name, color: peer.color, self: false } }]), { scope, peer })
  // Characters in a cell can still be edited while another person holds table structure.
  await e.setup('text.insert', { text: 'cell text' })
  assert((await e.read('file.paragraph', { path: (await e.read('file.selection')).focus.path })).paragraph.text.includes('cell text'))
  const before = await e.ask('file.inspect', { text: true })
  const undoState = async () => {
    const { canUndo, canRedo } = await e.details()
    return { canUndo, canRedo }
  }
  const history = await undoState()
  assert.equal(history.canUndo, true)
  const held = e.kit.locator('[data-mark="lease"]').first()
  await held.waitFor()
  for (const scheme of ['light', 'dark']) {
    await e.page.evaluate(s => window.devHost.setScheme(s), scheme)
    assert(await hasPeerColour(await held.screenshot()), scheme + ' held table includes the assigned colour')
    assert.equal(await held.evaluate(el => getComputedStyle(el).borderColor), 'rgb(189, 71, 118)')
  }
  await e.setup('table.deleteTable')
  assert(await e.until(() => e.frame().evaluate(() => window.docNotices.some(n => n.title.includes('Ada') && n.color === '#bd4776'))))
  assert.deepEqual((await e.ask('file.inspect', { text: true })).blocks, before.blocks)
  assert.deepEqual(await undoState(), history)
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  await e.setup('caret.docStart')
  const { id } = await e.setup('drawing.insert', { geometry: { preset: 'rect' }, frame: { x: 80, y: 125, width: 80, height: 50 } })
  await e.setup('drawing.transform', { ids: [id], dx: 4 })
  const frameScope = await e.frame().evaluate(() => window.docGrants.findLast(s => s.startsWith('frame:')))
  assert(frameScope)
  const drawing = () => e.ask('drawing.describe', { ids: [id] }).then(r => r.objects[0].frame)
  const original = await drawing()
  await e.page.evaluate(({ scope, peer }) => window.devHost.setPeers([peer], [{ scope, holder: { principalId: peer.principal, name: peer.name, color: peer.color, self: false } }]), { scope: frameScope, peer })
  await held.waitFor()
  await e.frame().evaluate(() => { window.docNotices.length = 0 })
  await e.setup('drawing.transform', { ids: [id], dx: 30 })
  assert.deepEqual(await drawing(), original)
  assert(await e.until(() => e.frame().evaluate(() => window.docNotices.some(n => n.title.includes('Ada') && n.color === '#bd4776'))))
  const box = await held.boundingBox()
  const frameHistory = await undoState()
  await e.frame().evaluate(() => { window.docNotices.length = 0 })
  await e.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
  await e.page.mouse.down()
  try {
    await e.page.mouse.move(box.x + box.width + 20, box.y + box.height, { steps: 4 })
  } finally { await e.page.mouse.up() }
  assert(await e.until(() => e.frame().evaluate(() => window.docNotices.some(n => n.title.includes('Ada') && n.color === '#bd4776'))))
  assert.deepEqual(await drawing(), original, 'a refused drag leaves the whole frame in place')
  assert.deepEqual(await undoState(), frameHistory)
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  // L2: the frame's lease is taken at the press and confirmed before the release writes. Mid-drag
  // the connection drops, this session's lease expires and Ada takes the frame: the release is
  // refused, the drag dropped and nothing written.
  await held.waitFor({ state: 'hidden' })
  await e.frame().evaluate(() => { window.docNotices.length = 0; window.docGrants.length = 0 })
  const centre = [box.x + box.width / 2, box.y + box.height / 2]
  await e.page.mouse.move(...centre)
  await e.page.mouse.down()
  try {
    await e.page.mouse.move(centre[0] + 40, centre[1] + 10, { steps: 4 })
    assert(await e.until(() => e.frame().evaluate(s => window.docGrants.includes(s), frameScope)), 'the press leases the frame')
    await e.page.evaluate(({ scope, peer }) => {
      const lease = { scope, holder: { principalId: peer.principal, name: peer.name, color: peer.color, self: false } }
      window.devHost.setPeers([peer], [lease])
      window.devHost.connection().leasesChanged([lease])
    }, { scope: frameScope, peer })
    await held.waitFor()
  } finally { await e.page.mouse.up() }
  assert(await e.until(() => e.frame().evaluate(() => window.docNotices.some(n => n.title === 'Ada is editing this object' && n.color === '#bd4776'))))
  assert.deepEqual(await drawing(), original, 'a drag whose lease was lost writes nothing')
  assert.deepEqual(await undoState(), frameHistory)
  await e.page.evaluate(() => window.devHost.setPeers([], []))
  await held.waitFor({ state: 'hidden' })
  // Still held at the release: the same drag commits.
  await e.frame().evaluate(() => { window.docNotices.length = 0 })
  await e.page.mouse.move(...centre)
  await e.page.mouse.down()
  try {
    await e.page.mouse.move(centre[0] + 40, centre[1] + 10, { steps: 4 })
  } finally { await e.page.mouse.up() }
  assert(await e.until(async () => (await drawing()).x > original.x), 'a drag whose lease is still held moves the frame')
  assert.equal(await e.frame().evaluate(() => window.docNotices.length), 0)
  await e.setup('caret.docEnd')
  await e.setup('text.insert', { text: 'saved with the KDM state' })
  assert(await e.until(() => e.frame().evaluate(() => window.docKdmStateChanges > 0)))
  await e.page.evaluate(async () => { await window.devHost.connection().save(); await window.devHost.reload() })
  await e.kit.getByTestId('kit-canvas-surface').waitFor()
  await e.read('file.selection')
  assert.equal(await e.frame().evaluate(() => window.docKdmStateChanges), 0, 'cold open emits no kdmState/changed')
  // Make the remote submissions in a separate Wasm engine and deliver them through the host protocol.
  const remote = await e.page.evaluate(async () => {
    const host = window.devHost
    const stored = host.history.kdmState('Sample.docx')
    const mod = await import('/engine/kition_doc_kit.js')
    await mod.default()
    const remote = mod.DocDocument.openWithKdmState('Sample.docx', new Uint8Array(), new Uint8Array(stored.snapshot), new Uint8Array(stored.blobs))
    remote.startLive(0n)
    const batches = []
    for (const n of [1, 2]) {
      remote.execute('caret.docStart', '{}')
      remote.execute('text.insert', JSON.stringify({ text: 'X' }))
      const bytes = remote.exportLive()
      batches.push(Array.from(bytes))
      remote.acceptLive(BigInt(n), bytes)
    }
    remote.free()
    return batches
  })
  const receive = i => e.page.evaluate(async ([seq, bytes]) => window.devHost.connection().live.receive(seq, new Uint8Array(bytes).buffer, new ArrayBuffer(0)), [i + 1, remote[i]])
  await e.setup('caret.set', { pos: pos(3) })
  const sink = e.kit.locator('textarea.kui-text-sink')
  await sink.focus()
  await sink.evaluate(field => {
    for (const type of ['compositionstart', 'compositionupdate']) field.dispatchEvent(new CompositionEvent(type, { bubbles: true, data: 'ni' }))
  })
  assert(await e.until(async () => (await e.details()).preedit?.text === 'ni'))
  const originalView = await e.view()
  await receive(0)
  assert.equal((await e.details()).preedit.text, 'ni')
  assert.equal((await e.read('presence.caret')).caret.offset, 4)
  assert.equal(await sink.evaluate(field => field === document.activeElement), true)
  assert.deepEqual(await e.view(), originalView)
  await sink.evaluate(field => field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '' })))
  const from = await e.textPoint(0, 2)
  const to = await e.textPoint(0, 7)
  await e.page.mouse.move(from.x, from.y)
  await e.page.mouse.down()
  try {
    await e.page.mouse.move(to.x, to.y, { steps: 4 })
    // The canvas hands the engine one move at a time: the last step may still be on its way.
    const reached = async () => {
      const { anchor, caret } = await e.read('presence.caret')
      return Boolean(anchor) && caret.offset === 7
    }
    assert(await e.until(reached), 'the drag reaches the seventh character')
    const selection = await e.read('presence.caret')
    assert(selection.anchor)
    await receive(1)
    const carried = await e.read('presence.caret')
    assert.equal(carried.anchor.offset, selection.anchor.offset + 1)
    assert.equal(carried.caret.offset, selection.caret.offset + 1)
    // The remote X is wider than some adjacent letters in the title. Move the
    // pointer to a measured character boundary in the updated line.
    const target = { ...carried.caret, offset: carried.caret.offset + 3 }
    const [{ caret: end }] = await e.read('presence.locate', { places: [{ caret: target }] })
    const { area } = (await e.details()).pages[end.page]
    const point = await e.toScreen(area.x + end.x, area.y + end.y + end.height / 2)
    await e.page.mouse.move(point.x, point.y, { steps: 3 })
    assert(await e.until(async () => (await e.read('presence.caret')).caret.offset === target.offset))
    const dragged = await e.read('presence.caret')
    assert.equal(dragged.anchor.offset, carried.anchor.offset)
    assert(dragged.caret.offset > carried.caret.offset)
  } finally { await e.page.mouse.up() }

  // A version viewer opens the file and the KDM state that supplied its durable IDs.
  await e.page.evaluate(async () => {
    const url = new URL(location.href)
    url.searchParams.set('role', 'viewer')
    history.replaceState(null, '', url)
    await window.devHost.reload()
  })
  await e.kit.getByTestId('kit-canvas-surface').waitFor()
  assert(await e.until(() => e.page.evaluate(() => Boolean(window.devHost.connection()?.historyAuthors))))
  await e.page.evaluate(async ({ caret, peer }) => {
    window.devHost.setPeers([{ ...peer, caret }])
    const { principal, name, color } = peer
    await window.devHost.connection().historyAuthors.show([{ author: { principal, name, color }, objects: [caret.object] }])
  }, { caret: current.caret, peer })
  const outline = e.kit.locator('[data-mark="history"]').first()
  await outline.waitFor()
  assert.equal(await outline.evaluate(el => getComputedStyle(el).outlineColor), 'rgb(189, 71, 118)')
  await e.page.evaluate(() => window.devHost.connection().historyAuthors.clear())
  await outline.waitFor({ state: 'hidden' })
  await e.kit.locator('[data-mark="caret"]').first().waitFor()
} finally {
  await e.close()
}
