// What the editor calls of the engine is in the list its packs are cut by (engine-packs.json): what is in none
// waits for every pack, and holds up what a person types after it.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'

const { runs, reads } = JSON.parse(readFileSync(new URL('../engine-packs.json', import.meta.url), 'utf8'))
const listed = new Set(Object.values(runs).flat())
const calls = new Set(
  readdirSync(new URL('.', import.meta.url), { recursive: true })
    .filter((file) => /\.tsx?$/.test(file))
    .flatMap((file) => [...readFileSync(new URL(file, import.meta.url), 'utf8').matchAll(/\binvoke(?:<[^()]*>)?\(\s*'(\w+)'/g)].map(([, name]) => name)),
)

test('every member of the engine the editor calls is in the work of a pack', () => {
  assert(calls.size > 15, `the calls are found: ${[...calls]}`)
  assert.deepEqual([...calls].filter((name) => !listed.has(name)), [])
})

test('what who only looks at a document has the editor call is in the first pack', () => {
  // The rest is asked for a change, a save, or an agent.
  const writes = ['agentCommandScopes', 'bytesAs', 'listChosenAgain', 'repaste', 'setPreedit', 'typeKeys']
  assert.deepEqual([...calls].filter((name) => !runs.core.includes(name)).sort(), writes)
})

test('a member that is said only to read is one the work ran', () => {
  assert.deepEqual(reads.filter((name) => !listed.has(name)), [])
})
