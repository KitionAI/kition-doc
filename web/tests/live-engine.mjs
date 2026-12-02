import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import init, { DocDocument } from '../public/engine/kition_doc_kit.js'

await init({ module_or_path: await readFile(new URL('../public/engine/kition_doc_kit_bg.wasm', import.meta.url)) })
const name = 'Shared.docx'
const first = DocDocument.create(name, 612, 792)
const editors = [first]
let seq = 0n
const run = (doc, command, params = {}) => JSON.parse(doc.execute(command, JSON.stringify(params)))
const text = doc => run(doc, 'file.paragraph', { path: [0] }).paragraph.text
const pos = off => ({ story: 'body', path: [0], off })
const caret = (doc, off) => run(doc, 'caret.set', { pos: pos(off) })
const type = (doc, value) => run(doc, 'text.insert', { text: value })

function join() {
  const snapshot = first.snapshot()
  const file = first.save(name)
  const peer = DocDocument.openWithReplica(name, file, snapshot, first.blobs())
  assert.deepEqual(peer.version(), first.version(), 'opening a saved file with its replica keeps its version')
  assert.deepEqual(peer.save(name), file, 'the checkpoint file reopens byte-identical')
  assert.deepEqual(peer.snapshot(), snapshot, 'opening the checkpoint preserves every snapshot byte')
  assert.deepEqual(peer.blobs(), first.blobs(), 'a cold open keeps the checkpoint media')
  assert.deepEqual(peer.exportChanges(new Uint8Array()), first.exportChanges(new Uint8Array()), 'the complete replica export reopens byte-identical')
  peer.startLive(seq)
  assert.equal(peer.exportLive().length, 0, 'a late join has nothing pending')
  return peer
}
function submit(author) {
  const batch = author.exportLive()
  if (!batch.length) return false
  seq += 1n
  for (const doc of editors) {
    if (doc === author) continue
    doc.addBlobs(author.blobs())
    doc.receiveLive(seq, batch)
  }
  author.acceptLive(seq, batch)
  return batch
}
function converged() {
  for (const doc of editors) {
    assert.deepEqual(doc.snapshot(), first.snapshot())
    assert.deepEqual(doc.version(), first.version())
    assert.equal(doc.exportLive().length, 0)
  }
}
try {
  type(first, 'xy')
  first.startLive(seq)
  const second = join()
  editors.push(second)
  const baseline = first.snapshot()
  for (const doc of editors) caret(doc, 1)
  type(first, 'A')
  type(second, 'B')
  second.toolPreedit('ni', 1, 1)
  const history = DocDocument.openWithReplica(name, new Uint8Array(), baseline, first.blobs())
  const a = submit(first)
  assert(a)
  assert.equal(text(second), 'xABy')
  assert.equal(run(second, 'presence.caret').caret.offset, 3)
  assert.deepEqual(JSON.parse(second.inspect()).preedit, { text: 'ni', cursor: 1 })
  assert(JSON.parse(history.touchedObjects([a]))[0].includes(run(second, 'presence.caret').caret.object))
  history.free()
  second.toolPreedit('', 0, 1)
  assert(submit(second))
  converged()
  first.undo()
  assert(submit(first))
  assert.equal(text(second), 'xBy', 'Undo keeps the peer insertion')
  const third = join()
  editors.push(third)
  // One formatting command changes marks on two paragraphs. A later insertion survives Undo.
  run(first, 'caret.docEnd')
  run(first, 'text.newParagraph')
  type(first, 'last')
  assert(submit(first))
  run(first, 'edit.selectAll')
  run(first, 'format.bold')
  assert(submit(first))
  run(second, 'caret.docEnd')
  run(second, 'text.insert', { text: '!', raw: true })
  assert(submit(second))
  first.undo()
  assert(submit(first))
  for (const doc of editors) {
    assert.equal(run(doc, 'file.paragraph', { path: [1] }).paragraph.text, 'last!')
    caret(doc, 1)
    assert(!run(doc, 'format.state').bold)
  }
  converged()
  // Concurrent insertions and overlapping deletions, with different writers going first.
  let seed = 31945
  const pick = max => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) % max)
  for (let round = 0; round < 32; round++) {
    for (const doc of editors) {
      const size = text(doc).length
      const offset = pick(size + 1)
      if (size && pick(3) === 0) {
        const start = Math.min(size - 1, offset)
        run(doc, 'select.range', { anchor: pos(start), focus: pos(start + 1) })
        run(doc, 'text.delete')
      } else {
        caret(doc, offset)
        type(doc, String.fromCharCode(97 + pick(26)))
      }
    }
    const start = pick(editors.length)
    editors.forEach((_, i) => submit(editors[(i + start) % editors.length]))
    converged()
  }
  run(first, 'caret.docEnd')
  run(first, 'text.newParagraph')
  run(first, 'table.insert', { rows: 2, cols: 1 })
  const table = run(first, 'file.inspect', { text: true }).blocks.findIndex(b => b.kind === 'table' || b.type === 'table')
  assert(table >= 0, 'inserted table is in the body')
  const cell = (doc, row, off = 0) => run(doc, 'caret.set', { pos: { story: 'body', path: [table, row, 0, 0], off } })
  cell(first, 0)
  type(first, 'Z')
  cell(first, 1)
  type(first, 'A')
  assert(submit(first))
  cell(second, 0, 1)
  run(second, 'text.insert', { text: '!', raw: true })
  cell(first, 0)
  run(first, 'table.sort', { column: 0, header: false })
  assert(submit(first))
  assert(submit(second))
  for (const doc of editors) {
    assert.equal(run(doc, 'file.paragraph', { path: [table, 1, 0, 0] }).paragraph.text, 'Z!', 'text follows its row through sort')
  }
  cell(second, 1, 1)
  type(second, 'pending')
  second.toolPreedit('ni', 1, 1)
  cell(first, 1)
  run(first, 'table.deleteTable')
  assert(submit(first))
  assert.equal(JSON.parse(second.inspect()).preedit, null, 'deleting the container closes its descendant composition')
  submit(second)
  converged()
  assert(!JSON.stringify(run(second, 'file.inspect', { text: true }).blocks).includes('pending'))
  const reopened = join()
  reopened.free()
} finally {
  editors.forEach(doc => doc.free())
}
