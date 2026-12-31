// What is typed while the engine is busy goes into the document in turns (typing.ts): every key once, in its order.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { typingTurns } from './typing.ts'

/** A session whose turns come when `next` lets them, or at once; the engine's answers when `answer` does. */
function session(atOnce) {
  const waiting = []
  const answers = []
  const typed = []
  const now = {
    doc: { invoke: (name, text) => (typed.push([name, text]), new Promise((answer) => answers.push(answer))) },
    pending: () => true,
    inOrder: (work) => (atOnce ? work() : new Promise((resolve, reject) => waiting.push(Object.assign(() => work().then(resolve, reject), { refused: reject })))),
    settle: async () => undefined,
  }
  const rest = async () => {
    for (let turn = 0; turn < 5; turn += 1) await null
  }
  return { turns: typingTurns(() => now), typed, refuse: () => (waiting.shift()?.refused(new Error('the document was closed')), rest()), next: () => (waiting.shift()?.(), rest()), answer: () => (answers.shift()?.(), rest()) }
}

test('the keys typed while an event has its turn go in together when theirs comes', async () => {
  const { turns, typed, next, answer } = session(false)
  for (const key of 'fox') turns.gather(key)
  assert.deepEqual(typed, [])
  await next()
  assert.deepEqual(typed, [['typeKeys', 'fox']])
  assert.equal(turns.typing(), true)
  turns.gather('e')
  turns.gather('s')
  await answer()
  assert.equal(turns.typing(), false)
  await next()
  assert.deepEqual(typed, [['typeKeys', 'fox'], ['typeKeys', 'es']])
})

test('a key whose turn comes at once is typed: a command is on its way that has no turn itself, a paste say', async () => {
  const { turns, typed } = session(true)
  for (const key of ' fox') turns.gather(key)
  assert.equal(typed.map(([, text]) => text).join(''), ' fox')
})

test('a turn that is refused, its document closed, takes nothing with it that is typed later', async () => {
  const { turns, typed, refuse, next } = session(false)
  turns.gather('a')
  await refuse()
  turns.gather('b')
  await next()
  assert.deepEqual(typed, [['typeKeys', 'b']])
})

test('what else is done meanwhile ends the turn: what is typed after it goes after it', async () => {
  const { turns, typed, next, answer } = session(false)
  turns.gather('a')
  turns.close()
  turns.gather('b')
  await next()
  await answer()
  await next()
  assert.deepEqual(typed, [['typeKeys', 'a'], ['typeKeys', 'b']])
})
