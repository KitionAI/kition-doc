// A browser test ends, and as failed, when its browser does not close; what it had to say is written, also
// when its page has stopped answering: node --test tests/close.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { test } from 'node:test'
import { close, within } from './close.mjs'

const from = (file) => JSON.stringify(new URL(file, import.meta.url).href)
/** What each script begins with: a browser that is still there keeps its process going. */
const BEGIN = `
  import { close } from ${from('./close.mjs')}
  import { segments } from ${from('./hand/segments.mjs')}
  setInterval(() => {}, 1000)
  const never = () => new Promise(() => {})
  const soon = { patience: 100, rest: 200 }
  const server = { close: async () => console.log('the server is closed') }
`
/** A process that runs `script`: what it wrote, and how it ended (`null` for one that had to be stopped). */
function run(script) {
  const { stdout, stderr, status } = spawnSync(process.execPath, ['--input-type=module', '-e', BEGIN + script], { encoding: 'utf8', timeout: 30_000 })
  return { lines: stdout.trim().split('\n'), stderr, status }
}
const LATE = 'FAIL the browser did not close in 0.1 s: it is ended with the test'

test('a test whose browser does not close ends as failed, with what it wrote after it', () => {
  const ends = { 'the last line': '', 'an exit of its own': 'process.exit(0)' }
  for (const [name, end] of Object.entries(ends)) {
    const { lines, stderr, status } = run(`
      await close('browser', { close: never }, soon)
      await close('server', server, soon)
      console.log('the record is written')
      ${end}`)
    assert.deepEqual(lines, [LATE, 'the server is closed', 'the record is written'], `${name}: ${stderr}`)
    assert.equal(status, 1, name)
  }
})

test('close() gives on an error of the browser, and one that comes too late fails the test', () => {
  const failing = (after) => `{ close: () => new Promise((_, reject) => setTimeout(reject, ${after}, new Error('the browser crashed'))) }`
  const soon = run(`await close('browser', ${failing(1)}, soon)`)
  assert.match(soon.stderr, /the browser crashed/)
  assert.equal(soon.status, 1)
  const late = run(`
    await close('browser', ${failing(150)}, soon)
    await new Promise((resolve) => setTimeout(resolve, 100))
    process.exit(0)`)
  assert.deepEqual(late.lines, [LATE], late.stderr)
  assert.equal(late.status, 1)
})

test('what a test failed of is told when its browser does not close either', () => {
  const { lines, stderr, status } = run(`
    try {
      throw new Error('no page')
    } finally {
      await close('browser', { close: never }, soon)
    }`)
  assert.deepEqual(lines, [LATE])
  assert.match(stderr, /no page/)
  assert.equal(status, 1)
})

test('a hand test whose page stops says so and ends as failed', () => {
  const { lines, stderr, status } = run(`
    const page = { keyboard: { press: never }, mouse: { up: never } }
    const editor = { page, errors: [], close: () => close('browser', { close: never }, soon) }
    const list = [['first', async () => {}], ['second', async () => { throw new Error('no tab') }], ['third', async () => {}]]
    await segments('hand', list, async () => editor, { patience: 100 })`)
  assert.deepEqual(
    lines,
    [
      'PASS hand first (chromium)',
      'FAIL hand second (chromium): no tab',
      'FAIL hand (chromium): the page no longer answers: the segments after second are not run',
      LATE,
    ],
    stderr,
  )
  assert.equal(status, 1)
})

test('a hand test that passed fails when its browser does not close', () => {
  const { lines, stderr, status } = run(`
    const editor = { page: {}, errors: [], close: () => close('browser', { close: never }, soon) }
    await segments('hand', [['first', async () => {}]], async () => editor)`)
  assert.deepEqual(lines, ['PASS hand first (chromium)', LATE], stderr)
  assert.equal(status, 1)
})

test('a hand test goes on after a segment that fails while its page answers', () => {
  const { lines, stderr, status } = run(`
    const page = { keyboard: { press: async () => {} }, mouse: { up: async () => {} } }
    const list = [['first', async () => { throw new Error('no tab') }], ['second', async () => {}]]
    await segments('hand', list, async () => ({ page, errors: [], close: async () => {} }))`)
  assert.deepEqual(lines, ['FAIL hand first (chromium): no tab', 'PASS hand second (chromium)'], stderr)
  assert.equal(status, 1)
})

test('a browser that closes is closed, and the test ends as it did', async () => {
  const { lines, stderr, status } = run(`
    await close('browser', { close: async () => {} }, soon)
    await close('server', server, soon)
    process.exit(0)`)
  assert.deepEqual(lines, ['the server is closed'], stderr)
  assert.equal(status, 0)
  await assert.rejects(close('browser', { close: async () => Promise.reject(new Error('crashed')) }), /crashed/)
  assert.equal(await within(10, new Promise(() => {})), false)
})
