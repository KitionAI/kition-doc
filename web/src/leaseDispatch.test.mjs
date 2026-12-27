// A drag on a frame or a table border takes its leases at the press and writes at the release.
// Before that release writes, the leases are confirmed (L2, owner 2026-12-03): if they expired while
// the connection was down and someone else holds them now, or the host cannot be reached, the drag
// is dropped, nothing is written and the person is told.
import test from 'node:test'
import assert from 'node:assert/strict'
import { leaseDispatch } from './leaseDispatch.ts'
import { CATALOGS } from './strings.ts'

const ME = { principalId: 'me', name: 'Me', self: true }
const ANN = { principalId: 'ann', name: 'Ann', color: '#bd4776', self: false }

const strings = locale => (key, values = {}) => CATALOGS[locale][key].replace(/\{(\w+)\}/g, (_, name) => String(values[name]))

/** A coordinating host and the SDK's lease calls over it, as `kitLeases` and `withObjectLease` behave. */
function fakeHost() {
  const notices = []
  const state = { leases: [], reachable: true, acquired: [] }
  const host = { init: { capabilities: ['lease'] }, readOnly: false, notify: notice => notices.push(notice) }
  const heldByOther = scope => state.leases.find(l => !l.holder.self && l.scope === scope) ?? null
  const store = {
    available: true,
    list: () => state.leases,
    heldByOther,
    acquire: async scope => {
      if (!state.reachable) return { granted: false, reason: 'unavailable', holder: null }
      const other = heldByOther(scope)
      if (other) return { granted: false, reason: 'held', holder: other.holder }
      const lease = { scope, holder: ME }
      state.leases = [...state.leases.filter(l => l.scope !== scope || !l.holder.self), lease]
      state.acquired.push(scope)
      return { granted: true, lease }
    },
    release: async scope => { state.leases = state.leases.filter(l => !(l.holder.self && l.scope === scope)) },
    reconfirm: async scope => {
      const mine = state.leases.find(l => l.holder.self && l.scope === scope)
      if (mine) return { granted: true, lease: mine }
      const other = heldByOther(scope)
      if (other) return { granted: false, reason: 'held', holder: other.holder }
      return store.acquire(scope)
    },
  }
  const kit = {
    kitLeases: () => store,
    colourOf: (principal, color) => color ?? `colour-of-${principal}`,
    notRun: (message, reason) => Object.assign(new Error(message), { data: { reason } }),
    withObjectLease: async (_host, scope, edit) => {
      const outcome = await store.acquire(scope)
      if (!outcome.granted) return outcome
      try { await edit(); return outcome } finally { await store.release(scope) }
    },
  }
  return { host, kit, state, notices }
}

/** An engine that records what reaches it: the pointer events and keys (a release is what writes). */
function fakeSession(scopes) {
  const sent = []
  let queue = Promise.resolve()
  const session = {
    doc: { invoke: async method => JSON.stringify(method === 'pointerScopes' ? scopes : []) },
    run: async () => null,
    tool: async (name, args) => {
      sent.push(name === 'pointer' ? JSON.parse(args[0]).action : `${name} ${args[0]}`)
      return { sent: sent.at(-1) }
    },
    inOrder: fn => (queue = queue.then(fn, fn)),
  }
  return { session, sent }
}

const pointer = (dispatch, action) => dispatch.tool('pointer', [JSON.stringify({ action, x: 10, y: 10, zoom: 1 })])

async function drag(dispatch, between = () => {}) {
  await pointer(dispatch, 'down')
  await pointer(dispatch, 'drag')
  await between()
  return pointer(dispatch, 'up')
}

test('a drag whose lease is still held commits at the release', async () => {
  const { host, kit, state, notices } = fakeHost()
  const { session, sent } = fakeSession(['frame:7'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  assert.deepEqual(await drag(dispatch), { sent: 'up' })
  assert.deepEqual(sent, ['down', 'drag', 'up'])
  assert.deepEqual(notices, [])
  await new Promise(resolve => setTimeout(resolve))
  assert.deepEqual(state.leases, [], 'the lease is released after the drag')
})

test('another person holding the lease at the release: nothing is written and the holder is named', async () => {
  const { host, kit, state, notices } = fakeHost()
  const { session, sent } = fakeSession(['frame:7'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  // The connection dropped mid-drag, this session's lease expired, and Ann took the frame.
  const answer = await drag(dispatch, () => { state.leases = [{ scope: 'frame:7', holder: ANN }] })
  assert.deepEqual(sent, ['down', 'drag', 'toolKey Escape'], 'the engine drops the drag instead of committing it')
  assert.deepEqual(answer, { sent: 'toolKey Escape' })
  assert.deepEqual(notices, [{ level: 'info', title: 'Ann is editing this object', color: '#bd4776' }])
  // The next drag starts clean: no leftover hold blocks or commits it.
  state.leases = []
  sent.length = 0
  await drag(dispatch)
  assert.deepEqual(sent, ['down', 'drag', 'up'])
})

test('any one of several leases lost refuses the release', async () => {
  const { host, kit, state, notices } = fakeHost()
  const { session, sent } = fakeSession(['part:2', 'frame:7'])
  const dispatch = leaseDispatch(host, session, strings('zh-CN'), kit)
  await drag(dispatch, () => {
    state.leases = [...state.leases.filter(l => l.scope !== 'frame:7'), { scope: 'frame:7', holder: { ...ANN, color: undefined } }]
  })
  assert.deepEqual(sent, ['down', 'drag', 'toolKey Escape'])
  assert.deepEqual(notices, [{ level: 'info', title: 'Ann 正在编辑这个对象' }])
})

test('a host that cannot be reached at the release: nothing is written and the person is told', async () => {
  const { host, kit, state, notices } = fakeHost()
  const { session, sent } = fakeSession(['table:3'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  await drag(dispatch, () => { state.leases = []; state.reachable = false })
  assert.deepEqual(sent, ['down', 'drag', 'toolKey Escape'])
  assert.deepEqual(notices, [{ level: 'warning', title: 'The other editors cannot be reached: the change was not made' }])
  const zh = fakeHost()
  const other = fakeSession(['table:3'])
  await drag(leaseDispatch(zh.host, other.session, strings('zh-CN'), zh.kit), () => { zh.state.leases = []; zh.state.reachable = false })
  assert.deepEqual(zh.notices, [{ level: 'warning', title: '无法连接其他编辑者：修改没有生效' }])
})

test('a lease that expired but nobody took is asked for again and the release commits', async () => {
  const { host, kit, state, notices } = fakeHost()
  const { session, sent } = fakeSession(['frame:7'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  await drag(dispatch, () => { state.leases = [] })
  assert.deepEqual(sent, ['down', 'drag', 'up'])
  assert.deepEqual(state.acquired, ['frame:7', 'frame:7'])
  assert.deepEqual(notices, [])
})

test('a press that takes no lease (text) is not confirmed at the release', async () => {
  const { host, kit, state } = fakeHost()
  const { session, sent } = fakeSession([])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  await drag(dispatch, () => { state.reachable = false })
  assert.deepEqual(sent, ['down', 'drag', 'up'])
})

/** A session whose commands take `scopes` and record what ran. */
function commandSession(scopes) {
  const { session } = fakeSession([])
  const ran = []
  session.doc = { invoke: async () => JSON.stringify(scopes) }
  session.run = async id => { ran.push(id); return '{}' }
  return { session, ran }
}

test('a comment whose thread someone else holds is not written, and says so to who sent it', async () => {
  const { host, kit, state } = fakeHost()
  const { session, ran } = commandSession(['thread:4'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  state.leases = [{ scope: 'thread:4', holder: ANN }]
  await assert.rejects(dispatch.run('comment.reply', { id: 'thread:4', body: 'Hello' }), error => error.data.reason === 'cancelled')
  state.leases = []
  state.reachable = false
  await assert.rejects(dispatch.run('comment.edit', { id: 'comment:5', body: 'Hello' }), error => error.data.reason === 'cancelled')
  assert.deepEqual(ran, [])
  // The next one runs.
  state.reachable = true
  assert.equal(await dispatch.run('comment.reply', { id: 'thread:4', body: 'Hello' }), '{}')
  assert.deepEqual(ran, ['comment.reply'])
})

test('another command whose lease is refused answers nothing, as before', async () => {
  const { host, kit, state } = fakeHost()
  const { session, ran } = commandSession(['frame:7'])
  const dispatch = leaseDispatch(host, session, strings('en-US'), kit)
  state.leases = [{ scope: 'frame:7', holder: ANN }]
  assert.equal(await dispatch.run('frame.delete', {}), null)
  assert.equal(await dispatch.run('comment.accept', { id: 'thread:4' }), null)
  assert.deepEqual(ran, [])
})
