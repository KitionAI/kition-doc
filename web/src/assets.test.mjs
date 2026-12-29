// The document's assets in the host's store (assets.ts), without a browser.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { DocAssets, PicturesMissing, PicturesUnavailable, Saves, answersAfter, completeForCopy, keepPicture, ownFile, pictureMime, waitsForAssets } from './assets.ts'
import { copyWithout, openedElsewhere, openedWithout, savedWithout, wordWithout } from './leftOut.ts'
import { CATALOGS } from './strings.ts'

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

// A document of `held` assets (bytes the engine has) and `lacked` ones (it shows, without bytes). Its
// file, as `write` notes it, has the pictures held at that moment; every picture is on page 2.
function document(held, lacked = []) {
  const waiting = new Set(lacked)
  let written = [...waiting]
  return {
    write: () => void (written = [...waiting]),
    assets: async () => held.map((bytes) => ({ ref: refOf(bytes), mime: 'image/png' })),
    bytes: async (ref) => held.find((bytes) => refOf(bytes) === ref) ?? new Uint8Array(),
    wanted: async () => [...waiting],
    give: async (ref, bytes) => {
      held.push(bytes)
      return waiting.delete(ref)
    },
    lacking: async (refused, ofFile, of) => {
      const names = [...new Set([...(ofFile ? written : waiting), ...refused])].filter((ref) => !of || of.includes(ref))
      return { pictures: names.length, pages: names.length ? [2] : [], parts: 0, names }
    },
  }
}

const OTHER = new Uint8Array([0xff, 0xd8, 9])
const later = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const never = () => new Promise(() => {})
const WAIT = 40

/** What a save of `path` does: the wait, the bytes, the write; the notices the person gets go to `told`. */
function saving(engine, assets, path, told) {
  const written = []
  const files = ownFile({ stamp: () => 'kept', write: async (to) => (written.push(to), 'v2') }, () => assets, (left) => told.push(left.pictures))
  const save = async () => {
    await assets.beforeSave()
    engine.write()
    assert.equal(await files.write(path, new Uint8Array([1]), 'v1'), 'v2')
    await later(0)
  }
  return { files, save, written }
}

for (const path of ['/notes/Report.docx', '/notes/Report.kdoc']) {
  test(`${path}: a save waits for the pictures on their way and is held back by none`, async () => {
    // Read from the host while the document is saved: the file has it, and nobody is told anything.
    const slow = host()
    await slow.put(OTHER)
    const get = slow.get
    slow.get = async (ref) => (await later(5), get(ref))
    let engine = document([PNG], [refOf(OTHER)])
    let told = []
    let one = saving(engine, new DocAssets(slow, engine, () => WAIT), path, told)
    assert.equal(one.files.stamp(), 'kept', 'the rest of the host is as it was')
    await one.save()
    assert.deepEqual([one.written, told, await engine.wanted()], [[path], [], []])

    // One the host does not have, one it never answers for: the file is written, and the person
    // told once. The next save tries again, and one that is there then is told of no more.
    for (const answers of [async () => null, never]) {
      const store = host()
      const found = store.get
      store.get = answers
      engine = document([PNG], [refOf(OTHER)])
      told = []
      const assets = new DocAssets(store, engine, () => WAIT)
      one = saving(engine, assets, path, told)
      const since = Date.now()
      await one.save()
      assert.ok(Date.now() - since < WAIT * 4, 'no longer than a save may wait')
      await one.save()
      assert.deepEqual([one.written, told], [[path, path], [1]])
      if (answers === never) continue
      store.get = found
      await store.put(OTHER)
      await one.save()
      assert.deepEqual([one.written.length, told, await engine.wanted()], [3, [1], []])
    }
  })
}

test('a .kdoc gives the store time to take its pictures, and says which it did not take', async () => {
  const order = []
  const store = host()
  const put = store.put
  store.put = async (bytes) => (await later(5), order.push('put'), put(bytes))
  let engine = document([PNG, OTHER])
  const files = ownFile({ write: async () => void order.push('write') }, () => new DocAssets(store, engine, () => WAIT), () => order.push('told'))
  await files.write('Report.kdoc', new Uint8Array([1]))
  await later(0)
  assert.deepEqual(order, ['put', 'put', 'write'])

  // The host takes one of the two, or none, or never answers for one, or keeps none at all.
  const cases = [[true, async (bytes) => bytes === PNG, 1], [true, async () => false, 2], [true, (bytes) => (bytes === PNG ? true : never()), 1], [false, async () => true, 2]]
  for (const [keeps, takes, count] of cases) {
    const refusing = host(keeps)
    const take = refusing.put
    refusing.put = async (bytes) => ((await takes(bytes)) ? take(bytes) : null)
    engine = document([PNG, OTHER])
    const told = []
    const one = saving(engine, new DocAssets(refusing, engine, () => WAIT), 'Report.kdoc', told)
    await one.save()
    await one.save()
    assert.deepEqual([one.written.length, told], [2, [count]], 'written, and told once')
  }
  // A .docx holds its pictures: the store's answer is nothing to it.
  engine = document([PNG])
  const told = []
  const one = saving(engine, new DocAssets(host(false), engine, () => WAIT), 'Report.docx', told)
  await one.save()
  assert.deepEqual([one.written.length, told], [1, []])
})

test('a page that goes away saves at once', async () => {
  const engine = document([PNG], [refOf(OTHER)])
  const store = { ...host(), get: never, put: never }
  let time = 200
  const assets = new DocAssets(store, engine, () => time)
  const saves = new Saves(() => assets.beforeSave(), () => time === 0)
  const done = []
  void saves.own(async () => void done.push('waits'), true)
  await later(5)
  assert.deepEqual(done, [])
  time = 0
  await saves.own(async ({ auto }) => void done.push(auto), false)
  assert.deepEqual(done, [false])
  assert.deepEqual(await assets.notStored(), [])
})

test('saves asked for while one waits are that one, and another\'s goes after it', async () => {
  let arrive
  const saves = new Saves(() => new Promise((resolve) => (arrive = resolve)))
  const order = []
  const save = (name) => async ({ auto }) => {
    order.push(`${name} begins, auto ${auto}`)
    await later(5)
    order.push(`${name} ends`)
  }
  const first = saves.own(save('editor'), true)
  const again = saves.own(save('again'), true)
  const host = saves.after(() => save('host')({ auto: false }))
  const person = saves.own(save('person'), false)
  arrive()
  await Promise.all([first, again, host, person])
  assert.deepEqual(order, ['editor begins, auto false', 'editor ends', 'host begins, auto false', 'host ends'])
  // A failed save, or a failed wait, holds up none after it.
  const failing = new Saves(() => Promise.reject(new Error('no engine')))
  const failed = failing.after(async () => { throw new Error('disk full') })
  const next = failing.after(async () => 'saved')
  await assert.rejects(failed, /disk full/)
  assert.equal(await next, 'saved')
})

test('a save that must write does so also when it joined one that waits, and each hears whether all is kept', async () => {
  let arrive
  const saves = new Saves(() => new Promise((resolve) => (arrive = resolve)))
  const asked = []
  const save = (kept) => async (options) => (asked.push(options), kept)
  const autosave = saves.own(save(false), true)
  const host = saves.own(save(true), false, true)
  arrive()
  assert.deepEqual(await Promise.all([autosave, host]), [false, false])
  assert.deepEqual(asked, [{ auto: false, always: true }])
  // The next one is its own, and a page that goes away asks the same at once.
  const next = saves.own(save(true), true)
  arrive()
  assert.equal(await next, true)
  assert.equal(await new Saves(async () => undefined, () => true).own(save(false), false, true), false)
  assert.deepEqual(asked.slice(1), [{ auto: true, always: false }, { auto: false, always: true }])
})

test('the host\'s save and an agent\'s wait as well, and an agent\'s other steps do not', async () => {
  const handlers = new Map()
  const peer = { handle: (method, handler) => void handlers.set(method, handler) }
  let loads = 0
  const load = async () => void loads++
  answersAfter(peer, new Saves(load), load)
  for (const method of ['document/save', 'ai/run', 'ai/inspect']) peer.handle(method, (params) => ({ method, params }))
  const ask = async (method, params) => (await handlers.get(method)(params), loads)
  assert.deepEqual(await handlers.get('document/save')(undefined), { method: 'document/save', params: undefined })
  assert.equal(loads, 1)
  assert.equal(await ask('ai/run', { steps: [{ command: 'text.insert' }], save: false }), 1)
  assert.equal(await ask('ai/run', { steps: [{ command: 'text.insert' }], save: true, draft: true }), 1)
  assert.equal(await ask('ai/inspect', {}), 1)
  assert.equal(await ask('ai/run', { steps: [{ command: 'text.insert' }], save: true }), 2)
  assert.equal(await ask('ai/run', { steps: [{ command: 'file.export' }], save: false }), 3)
})

test('an export, a print and a copy wait for the pictures the document lacks', async () => {
  const store = host()
  await store.put(OTHER)
  const get = store.get
  store.get = async (ref) => (await later(5), get(ref))
  for (const command of ['file.export', 'file.print', 'file.saveCopy']) {
    const engine = document([PNG], [refOf(OTHER)])
    const assets = new DocAssets(store, engine)
    const run = waitsForAssets(async (id, params) => [id, params, (await engine.wanted()).length], () => assets.beforeSave())
    assert.deepEqual(await run('text.insert', 'x'), ['text.insert', 'x', 1], 'typing waits for nothing')
    assert.deepEqual(await run(command, 'y'), [command, 'y', 0], 'every picture is there')
  }
})

test('one asset the host never answers for holds up no other', async () => {
  const store = host()
  await store.put(OTHER)
  const get = store.get
  store.get = (ref) => (ref === refOf(PNG) ? never() : get(ref))
  const engine = document([], [refOf(PNG), refOf(OTHER)])
  assert.equal(await new DocAssets(store, engine, () => WAIT).beforeSave(), true, 'the engine took the other')
  assert.deepEqual(await engine.wanted(), [refOf(PNG)])
})

const says = (locale) => (key, params = {}) => CATALOGS[locale][key].replace(/\{(\w+)\}/g, (_, name) => String(params[name]))

test('six assets the host never answers for hold up no other for long, and one that comes late counts', async () => {
  const silent = [1, 2, 3, 4, 5, 6].map((n) => new Uint8Array([0xff, 0xd8, n]))
  const there = new Uint8Array([0xff, 0xd8, 9])
  const store = host()
  await store.put(there)
  const { get } = store
  const late = new Map()
  const asked = []
  store.get = (ref) => {
    asked.push(ref)
    return store.objects.has(ref) ? get(ref) : new Promise((answer) => late.set(ref, answer))
  }
  // How often each picture was asked for.
  const times = (refs) => [...new Set(refs)].map((ref) => [ref, refs.filter((other) => other === ref).length]).sort()
  const once = (pictures) => pictures.map((bytes) => [refOf(bytes), 1]).sort()
  const held = []
  const doc = document(held, [...silent, there].map(refOf))
  const assets = new DocAssets(store, doc, () => 60, undefined, 10)
  assert.equal(await assets.sync(), true, 'the seventh came')
  assert.deepEqual(held.map(refOf), [refOf(there)])
  assert.deepEqual(times(asked), once([...silent, there]), 'each was asked for once')
  await assets.sync()
  assert.deepEqual(times(asked), once([...silent, there]), 'and is not asked for again while it is on its way')
  late.get(refOf(silent[0]))({ bytes: silent[0].slice().buffer, mime: 'image/jpeg' })
  await assets.sync()
  assert.deepEqual(held.map(refOf), [refOf(there), refOf(silent[0])], 'and the first after all')
  // To the store it is the same.
  const puts = []
  store.put = (bytes) => {
    puts.push(refOf(bytes))
    return bytes[2] === 7 ? Promise.resolve(refOf(bytes)) : new Promise(() => {})
  }
  const last = new Uint8Array([0xff, 0xd8, 7])
  const full = document([...silent, last])
  const stored = new DocAssets(store, full, () => 60, undefined, 10)
  assert.deepEqual((await stored.notStored()).sort(), silent.map(refOf).sort(), 'only those it did not answer for')
  assert.deepEqual(times(puts), once([...silent, last]), 'each was given once')
})

test('a copy that would lack a picture is refused, and says on which page it is', async () => {
  const store = host()
  await completeForCopy(new DocAssets(store, document([PNG, OTHER])), true, String)
  assert.ok(store.objects.has(refOf(PNG)) && store.objects.has(refOf(OTHER)), 'a .kdoc\'s are stored first')
  const refused = (store, engine, named) =>
    completeForCopy(new DocAssets(store, engine, () => WAIT), named, (left) => copyWithout(says('en-US'), left)).then(
      () => null,
      (error) => {
        assert.ok(error instanceof PicturesMissing)
        return error.message
      },
    )
  assert.match(await refused(host(false), document([PNG, OTHER]), true), /lack 2 pictures \(page 2\)/)
  assert.match(await refused(host(), document([PNG], [refOf(OTHER)]), true), /lack 1 picture \(page 2\)/)
  assert.match(await refused(host(), document([PNG], [refOf(OTHER)]), false), /lack 1 picture \(page 2\)/)
  assert.equal(await refused(host(false), document([PNG, OTHER]), false), null, 'a .docx holds them itself')
})

test('the notice after a save counts the pictures and names their pages, in both languages', () => {
  const left = (pictures, pages, parts = 0) => ({ pictures, pages, parts, names: [] })
  assert.equal(savedWithout(says('en-US'), left(1, [2])).title, 'Saved, but 1 picture is missing from the file (page 2)')
  assert.equal(savedWithout(says('en-US'), left(3, [1, 4])).title, 'Saved, but 3 pictures are missing from the file (pages 1, 4)')
  assert.match(savedWithout(says('en-US'), left(9, [1, 2, 3, 4, 5, 6, 7])).title, /\(pages 1, 2, 3, 4, 5, 6…\)$/)
  assert.equal(savedWithout(says('en-US'), left(1, [])).title, 'Saved, but 1 picture is missing from the file')
  assert.match(savedWithout(says('en-US'), left(0, [], 2)).title, /attached content/)
  assert.equal(savedWithout(says('zh-CN'), left(2, [1, 3])).title, '已保存，但文件里缺 2 张图片（第 1、3 页）')
  for (const locale of ['en-US', 'zh-CN']) assert.ok(savedWithout(says(locale), left(1, [2])).description)
})

test('a .kdoc that opens where its pictures are not says so, and one whose pictures are there says nothing', async () => {
  const words = { 'en-US': '1 picture of this document is not here (page 2)', 'zh-CN': '这里没有这个文档的 1 张图片（第 2 页）' }
  // Mailed or copied as a file: the store of the workspace it is opened in never had its picture, or
  // the host keeps none at all.
  for (const store of [host(), host(false)]) {
    const left = await new DocAssets(store, document([], [refOf(OTHER)]), () => WAIT).notHere('Report.kdoc')
    assert.equal(left?.pictures, 1)
    for (const [locale, title] of Object.entries(words)) {
      const t = (key, params = {}) => Object.entries(params).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, String(value)), CATALOGS[locale][key])
      assert.equal(openedElsewhere(t, left).title, title)
      assert.match(openedElsewhere(t, left).description, /Send a Copy|发送副本/)
    }
  }
  // The host has not answered yet, however long that takes: nothing is said. Once it answers that it has
  // none, that is.
  const silent = host()
  let answer
  const answered = new Promise((resolve) => (answer = resolve))
  silent.get = () => answered
  const asked = new DocAssets(silent, document([], [refOf(OTHER)]), () => WAIT).notHere('Report.kdoc')
  assert.equal(await Promise.race([asked, later(WAIT * 4).then(() => 'waits')]), 'waits')
  answer(null)
  assert.equal((await asked)?.pictures, 1)
  // Where it was made, or unpacked from a copy sent with its pictures: they are read, late or not.
  const store = host()
  await store.put(OTHER)
  const get = store.get
  store.get = async (ref) => (await later(5), get(ref))
  const engine = document([PNG], [refOf(OTHER)])
  assert.equal(await new DocAssets(store, engine, () => WAIT).notHere('Report.kdoc'), null)
  assert.deepEqual(await engine.wanted(), [], 'and shown')
})

test('a picture that is late, or that the host failed to give once, is not said to be missing', async () => {
  const store = host()
  await store.put(OTHER)
  const get = store.get
  const opened = async (answers, path = 'Report.kdoc') => {
    store.get = answers
    const engine = document([], [refOf(OTHER)])
    let shown = 0
    const left = new DocAssets(store, engine, () => WAIT, async () => void shown++).notHere(path)
    return { left: await Promise.race([left, later(WAIT * 4).then(() => 'waits')]), shown, wanted: (await engine.wanted()).length }
  }
  // Later than a save waits, without an answer yet, and after an answer of none.
  assert.deepEqual(await opened(async (ref) => (await later(WAIT * 2), get(ref))), { left: null, shown: 1, wanted: 0 })
  assert.deepEqual(await opened(never), { left: 'waits', shown: 0, wanted: 1 })
  let asked = 0
  assert.deepEqual(await opened(async (ref) => (asked++ ? get(ref) : null)), { left: null, shown: 1, wanted: 0 })
  // A Word document holds its pictures: none of them lies in a workspace.
  assert.deepEqual(await opened(async () => null, 'Report.docx'), { left: null, shown: 0, wanted: 1 })
})

test('a picture that is not here is said while another is late, and only that one', async () => {
  const third = new Uint8Array([0x89, 0x50, 7])
  const store = host()
  await store.put(OTHER)
  const get = store.get
  // One is not in the store, one takes long, and for one the host fails.
  let give
  const slow = new Promise((resolve) => (give = resolve))
  store.get = async (ref) => {
    if (ref === refOf(third)) throw new Error('the host is busy')
    if (ref === refOf(OTHER)) await slow
    return get(ref)
  }
  const engine = document([], [refOf(PNG), refOf(OTHER), refOf(third)])
  let shown = 0
  const assets = new DocAssets(store, engine, () => WAIT, async () => void shown++)
  const left = await assets.notHere('Report.kdoc')
  assert.deepEqual([left?.pictures, left?.names, shown], [1, [refOf(PNG)], 0])
  // The notice goes when that one comes, and not for another.
  let here = false
  const all = assets.allHere().then(() => (here = true))
  give()
  await later(WAIT * 2)
  assert.deepEqual([here, shown, await engine.wanted()], [false, 1, [refOf(PNG), refOf(third)]])
  await store.put(PNG)
  void assets.sync()
  await all
  assert.equal(shown, 2)
  // The host failing is no answer that it has none: nothing is said of that one.
  assert.equal(await new DocAssets(store, document([], [refOf(third)]), () => WAIT).notHere('Report.kdoc'), null)
})

test('a picture that came is shown while another is still waited for', async () => {
  const store = host()
  await store.put(OTHER)
  const get = store.get
  store.get = (ref) => (ref === refOf(PNG) ? never() : get(ref))
  const engine = document([], [refOf(PNG), refOf(OTHER)])
  let shown = 0
  const assets = new DocAssets(store, engine, () => WAIT * 10, async () => void shown++)
  let over = false
  const synced = assets.sync().then((took) => ((over = true), took))
  await later(WAIT * 4)
  assert.deepEqual([over, shown], [false, 1])
  assert.equal(await synced, true)
  assert.equal(shown, 1, 'once')
})

test('what comes after all is shown, whoever asked for it, and the notice that it is missing goes', async () => {
  const store = host()
  const engine = document([], [refOf(OTHER)])
  let shown = 0
  const assets = new DocAssets(store, engine, () => WAIT, async () => void shown++)
  assert.equal((await assets.notHere('Report.kdoc'))?.pictures, 1)
  let here = false
  const all = assets.allHere().then(() => (here = true))
  assert.equal(await assets.sync(), false)
  await later(0)
  assert.deepEqual([here, shown], [false, 0])
  // It is there now, and slower than the save that asks for it waits.
  await store.put(OTHER)
  const get = store.get
  store.get = async (ref) => (await later(WAIT * 2), get(ref))
  assert.equal(await assets.beforeSave(), false)
  assert.equal(shown, 0)
  await all
  assert.deepEqual([here, shown, await engine.wanted()], [true, 1, []])
  assert.equal(await assets.sync(), false)
  assert.equal(shown, 1, 'drawn again once')
})

test('the notice after a Word document was made says in plain words what it does not hold', () => {
  const said = (locale, macros, controls) => wordWithout(says(locale), macros, controls).description
  assert.equal(said('en-US', true, 0), 'Its macros are left out.')
  assert.equal(said('en-US', false, 1), '1 control keeps its text, but not its link to the data it shows.')
  assert.equal(said('en-US', true, 2), 'Its macros are left out. 2 controls keep their text, but not their link to the data they show.')
  assert.match(said('zh-CN', true, 2), /宏没有写进去。.*有 2 个控件/)
  for (const locale of ['en-US', 'zh-CN']) assert.ok(wordWithout(says(locale), true, 0).title)
})

test('the notice after a Word document was made names empty pictures, the signature and unknown content', () => {
  const said = (locale, lacks) => wordWithout(says(locale), false, 0, lacks).description
  assert.equal(said('en-US', { pictures: 1 }), '1 picture is an empty frame, as in this document.')
  assert.equal(
    said('en-US', { pictures: 2, signature: true, entries: 3 }),
    '2 pictures are empty frames, as in this document. It is not signed: the signature was of the file as it was. Some content that Kition Doc does not know is left out.',
  )
  assert.equal(said('en-US', { pictures: 0, signature: false, entries: 0 }), '')
  assert.match(said('zh-CN', { pictures: 2, signature: true, entries: 1 }), /有 2 张图片只有空框.*签名.*不认识的内容/)
})

test('the notice as a damaged file opens says in plain words what the document lacks of it', () => {
  const said = (locale, names) => openedWithout(says(locale), names).description
  assert.match(said('en-US', ['word/media/image1.png']), /without 1 picture\./)
  assert.match(said('en-US', ['word/theme/theme1.xml', 'word/media/image1.png', 'word/media/image2.png', 'word/settings.xml']), /without 2 pictures, its theme or settings\./)
  assert.match(said('en-US', ['docProps/core.xml', 'word/commentsExtended.xml', 'word/fonts/font1.odttf', 'customXml/item1.xml', '_rels/.rels']), /without its properties, which comments are replies or resolved, its embedded fonts, some attached content\./)
  assert.match(said('zh-CN', ['word/media/image1.png', 'docProps/thumbnail.jpeg']), /缺少：1 张图片、附带的部分内容。/)
  for (const locale of ['en-US', 'zh-CN']) assert.ok(openedWithout(says(locale), ['x']).title)
})
