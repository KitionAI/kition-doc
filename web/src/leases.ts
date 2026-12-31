import { useEffect, useMemo } from 'react'
import { aroundTool, colourOf, kitLeases, withObjectLease, type HostConnection, type KitEngine, type KitSession, type Strings } from '@kition/base/editor'
import { KitRpcError } from '@kition/base/protocol'
import type { DocInfo } from './doc'
import { agentCommandScopes, leaseDispatch, type LeaseKit } from './leaseDispatch'

const SDK: LeaseKit = { kitLeases, withObjectLease, colourOf, notRun: (message, reason) => new KitRpcError(-32000, message, { reason }) }

type Session = KitSession<DocInfo>

/** The agent hook takes a single string. Its lease client expands a group into the same individual grants as a person's edit. */
export async function agentLeaseScope(command: string, params: Record<string, unknown>, doc: KitEngine) {
  const scopes = await agentCommandScopes(doc, command, params)
  return scopes.length > 1 ? JSON.stringify(scopes) : scopes[0] ?? null
}

export function useDocLeases(host: HostConnection, session: Session, t: Strings): Session {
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
  const dispatch = useMemo(
    () => (coordinated && doc ? leaseDispatch(host, { doc, tool, run, inOrder }, t, SDK) : null),
    [host, doc, coordinated, run, tool, inOrder, t],
  )
  useEffect(() => () => dispatch?.release(), [dispatch])
  // Commands and saves come after what is still to be sent through the leased tool, too.
  const leased = useMemo(() => dispatch && aroundTool(tool, dispatch.tool), [dispatch, tool])
  return dispatch && leased ? { ...session, run: dispatch.run, tool: leased } : session
}
