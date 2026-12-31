// What the editor calls of the engine is in the list its packs are cut by (engine-packs.json): what is in none
// waits for every pack, and holds up what a person types after it.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { early } from '../scripts/engine-work.mjs'

const { runs, reads } = JSON.parse(readFileSync(new URL('../engine-packs.json', import.meta.url), 'utf8'))
const listed = new Set(Object.values(runs).flat())
const sources = readdirSync(new URL('.', import.meta.url), { recursive: true })
  .filter((file) => /\.tsx?$/.test(file))
  .map((file) => readFileSync(new URL(file, import.meta.url), 'utf8'))
const found = (pattern) => new Set(sources.flatMap((source) => [...source.matchAll(pattern)].map(([, name]) => name)))
const calls = found(/\binvoke(?:<[^()]*>)?\(\s*'(\w+)'/g)
/** The commands the editor asks a question with, which nobody waits for: `query('comment.list')`. */
const queries = found(/\bquery(?:<.*>)?\(\s*'([\w.]+)'/g)

test('every member of the engine the editor calls is in the work of a pack', () => {
  assert(calls.size > 15, `the calls are found: ${[...calls]}`)
  // The other formats, and a paste made again: they wait for every pack.
  assert.deepEqual([...calls].filter((name) => !listed.has(name)).sort(), ['bytesAs', 'repaste'])
})

test('before the whole engine is there a person writes, comments and saves; every other command waits for it', () => {
  const later = runs.edit.filter((name) => !runs.core.includes(name))
  assert.deepEqual(later.filter((name) => !early.includes(name)), [])
  // What they need is in what they are given, in what is there or in what was done before: one recorded document
  // does not tell what another one's need, and a person's text must not be lost to a pack that is not there.
  for (const name of ['edit.cut', 'edit.paste', 'edit.replace', 'edit.undo', 'edit.redo', 'undo', 'redo', 'takeBackStep', 'format.bold', 'format.set', 'paragraph.bullets', 'image.insert', 'link.insert', 'table.insert', 'table.merge', 'page.insertBreak', 'change.track', 'change.accept']) assert(!listed.has(name), name)
})

test('what who only looks at a document has the editor call is in the first pack', () => {
  // The rest is asked for a change, a save, or an agent.
  const writes = ['agentCommandScopes', 'bytesAs', 'listChosenAgain', 'repaste', 'setPreedit', 'typeKeys']
  assert.deepEqual([...calls].filter((name) => !runs.core.includes(name)).sort(), writes)
})

test('what the viewer offers runs with the first pack, but for what hands out a file', () => {
  const [, offered] = sources.map((source) => /READING_COMMANDS = new Set\(\[([^\]]+)\]/.exec(source)).find(Boolean)
  const commands = [...offered.matchAll(/'([\w.]+)'/g)].map(([, id]) => id)
  assert(commands.length > 15, `the commands are found: ${commands}`)
  assert.deepEqual(commands.filter((id) => !runs.core.includes(id)).sort(), ['file.export', 'file.print', 'file.saveCopy'])
})

test('every command the editor queries is in the work of a pack, and holds up nothing that is typed after it', () => {
  assert(queries.size > 8, `the queries are found: ${[...queries]}`)
  // A dialog reads a table's properties with the command that sets them, which waits for every pack.
  assert.deepEqual([...queries].filter((name) => !listed.has(name)), ['table.properties'])
  assert.deepEqual([...queries].filter((name) => !reads.includes(name)), ['table.properties'])
})

test('the marks of the comments, and going to one, are in the first pack: who only looks sees them', () => {
  assert.deepEqual(['comment.list', 'comment.locate', 'comment.goto', 'comment.anchor', 'change.list', 'file.selection'].filter((name) => !runs.core.includes(name)), [])
})

test('a member that is said only to read is one the work ran', () => {
  // But for another format of the document, which waits for every pack, and holds up nothing meanwhile.
  assert.deepEqual(reads.filter((name) => !listed.has(name)), ['bytesAs'])
})
