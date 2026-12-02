import { useEffect, useMemo } from 'react'
import { kitLeases, withObjectLease, type HostConnection, type KitEngine, type KitSession, type LeaseOptions } from '@kition/sdk/editor'
import type { DocInfo } from './doc'

type Session = KitSession<DocInfo>

async function commandScopes(doc: KitEngine, command: string, params: Record<string, unknown>) {
  return JSON.parse(await doc.invoke<string>('commandScopes', command, JSON.stringify(params))) as string[]
}

/** The agent hook takes a single string. Its lease client expands a group into the same individual grants as a person's edit. */
export async function agentLeaseScope(command: string, params: Record<string, unknown>, doc: KitEngine) {
  const scopes = await commandScopes(doc, command, params)
  return scopes.length > 1 ? JSON.stringify(scopes) : scopes[0] ?? null
}

async function guarded<T>(host: HostConnection, scopes: string[], edit: () => Promise<T | null>, options?: LeaseOptions): Promise<T | null> {
  let result: T | null = null
  const acquire = async (i: number): Promise<void> => {
    if (i === scopes.length) { result = await edit(); return }
    await withObjectLease(host, scopes[i]!, () => acquire(i + 1), options)
  }
  await acquire(0)
  return result
}

export function useDocLeases(host: HostConnection, session: Session): Session {
  const { doc, tool, run, inOrder } = session
  const coordinated = !!doc && kitLeases(host).available
  useEffect(() => {
    if (!coordinated) return
    const leases = kitLeases(host)
    const { acquire, release } = leases
    leases.acquire = async (scope, options) => {
      if (!scope?.startsWith('[')) return acquire(scope, options)
      const taken: string[] = []
      let firstGrant = null as Extract<Awaited<ReturnType<typeof acquire>>, { granted: true }>['lease']
      try {
        for (const s of JSON.parse(scope) as string[]) {
          const conflict = leases.heldByOther(s)
          if (conflict) return { granted: false, reason: 'held', holder: conflict.holder }
          const result = await acquire(s, options)
          if (!result.granted) return result
          if (result.lease) { firstGrant ??= result.lease; taken.push(s) }
        }
        taken.length = 0
        return { granted: true, lease: firstGrant }
      } finally {
        await Promise.all(taken.map(release))
      }
    }
    leases.release = async scope => {
      if (!scope.startsWith('[')) return release(scope)
      await Promise.all((JSON.parse(scope) as string[]).map(release))
    }
    return () => { leases.acquire = acquire; leases.release = release }
  }, [coordinated, host])
  const dispatch = useMemo(() => {
    if (!coordinated || !doc) return null
    let finish: (() => void) | null = null
    let blocked = false
    const release = () => { finish?.(); finish = null }
    const command: Session['run'] = (id, params = {}, damage, options = {}) => {
      const edit = async () => {
        const scopes = await commandScopes(doc, id, params)
        return guarded(host, scopes, () => run(id, params, damage, { ...options, inOrder: true }), {
          permission: id.startsWith('comment.') ? 'comment' : 'edit',
        })
      }
      return options.inOrder ? edit() : inOrder(edit)
    }
    const input: Session['tool'] = <R,>(name: Parameters<Session['tool']>[0], args: unknown[] = [], settled = false) => {
      const act = () => tool<R>(name, args, settled)
      // The IME can already be inside the document queue when it refreshes the tool.
      if (name !== 'toolKey' && name !== 'toolText' && name !== 'pointer') return act()
      return inOrder(async () => {
        if (name !== 'pointer') {
          if (name === 'toolKey' && args[0] === 'Escape') { blocked = false; release(); return act() }
          const scopes: string[] = JSON.parse(await doc.invoke<string>('inputScopes', name, JSON.stringify(args)))
          return guarded(host, scopes, act)
        }
        const event = JSON.parse(String(args[0]))
        if (event.action === 'down' || event.action === 'doubleClick') {
          release()
          blocked = false
          const scopes: string[] = JSON.parse(await doc.invoke<string>('pointerScopes', event.x, event.y, event.zoom))
          if (!scopes.length) return act()
          // Keep the helper's callback open for the whole drag. Its result for the
          // press must reach the input queue immediately so drag and up can run.
          const end = new Promise<void>(resolve => { finish = resolve })
          return new Promise<R | null>((resolve, reject) => {
            let granted = false
            void guarded(host, scopes, async () => {
              granted = true
              const result = await act()
              resolve(result)
              if (event.action === 'down') await end
              return result
            }).then(() => { if (!granted && event.action === 'down') blocked = true; resolve(null) }, reject)
          })
        }
        try { return blocked ? null : await act() }
        finally { if (event.action === 'up') { blocked = false; release() } }
      })
    }
    return { run: command, tool: input, release }
  }, [host, doc, coordinated, run, tool, inOrder])
  useEffect(() => () => dispatch?.release(), [dispatch])
  return dispatch ? { ...session, run: dispatch.run, tool: dispatch.tool } : session
}
