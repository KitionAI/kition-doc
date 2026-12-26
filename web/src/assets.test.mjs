// The document's assets in the host's store (assets.ts), without a browser.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { DocAssets, PicturesNotStored, PicturesUnavailable, keepPicture, pictureMime, storedFirst, storedForCopy, waitsForAssets } from './assets.ts'

const refOf = (bytes) => `kition-asset:${createHash('sha256').update(bytes).digest('hex')}`

function host(keeps = true) {
  const objects = new Map()
  return {
    objects,
    keeps: () => keeps,
    put: async (bytes) => {
      const ref = refOf(bytes)
      objects.set(ref, bytes.slice())
      return ref
    },
    get: async (ref) => (objects.has(ref) ? { bytes: objects.get(ref).buffer, mime: 'image/png' } : null),
  }
}

const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3])

test('a picture is kept in the host before it is inserted, and refused where the host keeps none', async () => {
  const store = host()
  assert.equal(await keepPicture(store, PNG, 'no assets'), refOf(PNG))
  assert.ok(store.objects.has(refOf(PNG)))
  await assert.rejects(keepPicture(host(false), PNG, 'no assets'), (error) => error instanceof PicturesUnavailable && error.message === 'no assets')
  assert.equal(pictureMime(PNG), 'image/png')
})

test('the document\'s assets go to the host once, and the engine is handed the ones it lacks', async () => {
  const store = host()
  const other = new Uint8Array([0xff, 0xd8, 9])
  await store.put(other)
  const given = []
  let puts = 0
  const put = store.put
  store.put = (bytes) => {
    puts++
    return put(bytes)
  }
  const engine = {
    assets: async () => [{ ref: refOf(PNG), mime: 'image/png' }],
    bytes: async (ref) => (ref === refOf(PNG) ? PNG : new Uint8Array()),
    wanted: async () => (given.length ? [] : [refOf(other)]),
    give: async (ref, bytes) => {
      given.push([ref, bytes])
      return true
    },
  }
  const assets = new DocAssets(store, engine)
  assert.equal(await assets.sync(), true)
  assert.deepEqual(given.map(([ref]) => ref), [refOf(other)])
  assert.ok(store.objects.has(refOf(PNG)))
  assert.equal(await assets.sync(), false)
  assert.equal(puts, 1, 'kept once')
})

// A document of `held` assets (bytes the engine has) and `lacked` ones (it shows, without bytes).
function document(held, lacked = []) {
  const waiting = new Set(lacked)
  return {
    assets: async () => held.map((bytes) => ({ ref: refOf(bytes), mime: 'image/png' })),
    bytes: async (ref) => held.find((bytes) => refOf(bytes) === ref) ?? new Uint8Array(),
    wanted: async () => [...waiting],
    give: async (ref, bytes) => {
      held.push(bytes)
      return waiting.delete(ref)
    },
  }
}

const OTHER = new Uint8Array([0xff, 0xd8, 9])
const notStored = (count) => `${count} not stored`

test('a .kdoc is written once the host holds every picture it names, and a refusing host gets no file', async () => {
  const order = []
  const written = []
  const store = host()
  const put = store.put
  store.put = async (bytes) => {
    await new Promise((resolve) => setTimeout(resolve, 5))
    order.push('put')
    return put(bytes)
  }
  const assets = new DocAssets(store, document([PNG, OTHER]))
  const files = storedFirst({ stamp: () => 'kept', write: async (path) => void (order.push('write'), written.push(path)) }, () => assets.keepAll(), notStored)
  assert.equal(files.stamp(), 'kept', 'the rest of the host is as it was')
  await files.write('/notes/Report.kdoc', new Uint8Array([1]), 'stamp')
  assert.deepEqual(order, ['put', 'put', 'write'])

  // The host takes one of the two, then none: nothing is written and the person is told.
  for (const [keeps, takes, count] of [[true, (bytes) => bytes === PNG, 1], [true, () => false, 2], [false, () => true, 2]]) {
    const refusing = host(keeps)
    const take = refusing.put
    refusing.put = async (bytes) => (takes(bytes) ? take(bytes) : null)
    const held = new DocAssets(refusing, document([PNG, OTHER]))
    const before = written.length
    const guarded = storedFirst({ write: async (path) => void written.push(path) }, () => held.keepAll(), notStored)
    await assert.rejects(guarded.write('Report.kdoc', new Uint8Array([1])), (error) => error instanceof PicturesNotStored && error.message === `${count} not stored`)
    assert.equal(written.length, before, 'no such file')
    // A format that holds its pictures asks the host for nothing.
    await guarded.write('Report.docx', new Uint8Array([1]))
    assert.equal(written.length, before + 1)
  }
})

test('a .kdoc whose own pictures were lost before still takes what the person writes', async () => {
  const written = []
  const assets = new DocAssets(host(), document([PNG], [refOf(OTHER)]))
  const files = storedFirst({ write: async (path) => void written.push(path) }, () => assets.keepAll(), notStored)
  await files.write('Report.kdoc', new Uint8Array([1]))
  assert.deepEqual(written, ['Report.kdoc'])
  assert.deepEqual(await assets.keepAll(), { here: 0, lost: 1 })
  assert.equal(assets.waiting, true, 'the document still lacks it')
})

test('an export, a print and a copy wait for the pictures the document lacks', async () => {
  const store = host()
  await store.put(OTHER)
  const get = store.get
  store.get = async (ref) => {
    await new Promise((resolve) => setTimeout(resolve, 5))
    return get(ref)
  }
  for (const command of ['file.export', 'file.print', 'file.saveCopy']) {
    const engine = document([PNG], [refOf(OTHER)])
    const assets = new DocAssets(store, engine)
    const run = waitsForAssets(async (id, params) => [id, params, (await engine.wanted()).length], () => assets.sync())
    assert.deepEqual(await run('text.insert', 'x'), ['text.insert', 'x', 1], 'typing waits for nothing')
    assert.deepEqual(await run(command, 'y'), [command, 'y', 0], 'every picture is there')
    assert.equal(assets.waiting, false)
  }
})

test('Save as Kition Document stores every picture first, and makes no file that names one nobody holds', async () => {
  const store = host()
  await storedForCopy(new DocAssets(store, document([PNG, OTHER])), notStored)
  assert.ok(store.objects.has(refOf(PNG)) && store.objects.has(refOf(OTHER)))
  const refused = (count) => (error) => error instanceof PicturesNotStored && error.message === `${count} not stored`
  await assert.rejects(storedForCopy(new DocAssets(host(false), document([PNG, OTHER])), notStored), refused(2))
  await assert.rejects(storedForCopy(new DocAssets(host(), document([PNG], [refOf(OTHER)])), notStored), refused(1))
})
