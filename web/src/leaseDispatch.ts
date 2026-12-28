import type { HostConnection, KitEngine, KitLease, KitLeases, KitSession, LeaseOptions, LeaseOutcome, Strings } from '@kition/base/editor'
import type { DocInfo } from './doc'

type Session = KitSession<DocInfo>
type Refusal = Extract<LeaseOutcome, { granted: false }>

/** What of the SDK the dispatch uses: passed in, so a unit test runs it against a fake host. */
export type LeaseKit = {
  kitLeases: (host: HostConnection) => KitLeases
  withObjectLease: (host: HostConnection, scope: string | null, edit: () => void | Promise<void>, options?: LeaseOptions) => Promise<LeaseOutcome>
  colourOf: (principalId: string, color?: string) => string
  /** The error of a command that was not run, with the `reason` the protocol gives one. */
  notRun: (message: string, reason: 'read-only' | 'cancelled') => Error
}

export async function commandScopes(doc: KitEngine, command: string, params: Record<string, unknown>) {
  return JSON.parse(await doc.invoke<string>('commandScopes', command, JSON.stringify(params))) as string[]
}

/** [`commandScopes`] of an agent's command: what it pastes is what its own call copied, not the person's clipboard. */
export async function agentCommandScopes(doc: KitEngine, command: string, params: Record<string, unknown>) {
  return JSON.parse(await doc.invoke<string>('agentCommandScopes', command, JSON.stringify(params))) as string[]
}

/** Runs `edit` while this session holds every one of `scopes`; a refusal of any runs nothing, and is told to `refused`. */
async function guarded<T>(kit: LeaseKit, host: HostConnection, scopes: string[], edit: () => Promise<T | null>, options?: LeaseOptions, refused?: (why: Refusal) => void): Promise<T | null> {
  let result: T | null = null
  const acquire = async (i: number): Promise<void> => {
    if (i === scopes.length) { result = await edit(); return }
    const outcome = await kit.withObjectLease(host, scopes[i]!, () => acquire(i + 1), options)
    if (!outcome.granted) refused?.(outcome as Refusal)
  }
  await acquire(0)
  return result
}

/**
 * Before a drag's release writes (L2): whether this session still holds every scope it took at the
 * press. The lease may have expired while the connection was down, and someone else may hold it now.
 */
export async function confirmHeld(leases: Pick<KitLeases, 'reconfirm'>, scopes: readonly string[]): Promise<Refusal | null> {
  for (const scope of scopes) {
    const outcome = await leases.reconfirm(scope)
    if (!outcome.granted) return outcome as Refusal
  }
  return null
}

/** Tells the person why a drag's change was not made. */
function tellRefusal(host: HostConnection, kit: LeaseKit, t: Strings, refusal: Refusal) {
  if (refusal.reason === 'held') {
    const holder: KitLease['holder'] | null = refusal.holder
    const title = holder ? t('leaseHeld', { name: holder.name }) : t('leaseHeldSomeone')
    const coloured = holder && (holder.color || host.init.capabilities.includes('notice-color'))
    host.notify(coloured ? { level: 'info', title, color: kit.colourOf(holder.principalId, holder.color) } : { level: 'info', title })
  } else if (refusal.reason === 'unavailable') {
    host.notify({ level: 'warning', title: t('leaseUnreachable') })
  }
}

/**
 * The session's `run` and `tool` under leases, for a host that coordinates them. A command takes
 * the scopes its dry run plans and holds them while it runs; a key or a piece of text the same. A
 * press on an object or a table border takes its scopes at the press and holds them until the
 * release, which writes: the release first confirms they are still this session's, and when they
 * are not, the drag is dropped (as Escape drops it) and nothing is written.
 */
export function leaseDispatch(host: HostConnection, session: Pick<Session, 'doc' | 'tool' | 'run' | 'inOrder'>, t: Strings, kit: LeaseKit) {
  const { tool, run, inOrder } = session
  const doc = session.doc!
  let finish: (() => void) | null = null
  // The scopes the drag under way holds since its press.
  let held: string[] = []
  let blocked = false
  const release = () => { finish?.(); finish = null; held = [] }
  const command: Session['run'] = (id, params = {}, damage, options = {}) => {
    const comment = id.startsWith('comment.')
    // Accept and Reject write no comment.
    const writes = comment && id !== 'comment.accept' && id !== 'comment.reject'
    const edit = async () => {
      const scopes = await commandScopes(doc, id, params)
      let refusal = null as Refusal | null
      const result = await guarded(kit, host, scopes, () => run(id, params, damage, { ...options, inOrder: true }), {
        permission: comment ? 'comment' : 'edit',
      }, why => { refusal = why })
      // A comment that was not written fails for who sent it, so nobody it mentions is told of it.
      // The person has been told why already: `cancelled` says so.
      if (refusal && writes) {
        throw kit.notRun(t(refusal.reason === 'unavailable' ? 'leaseUnreachable' : 'leaseHeldSomeone'), refusal.reason === 'read-only' ? 'read-only' : 'cancelled')
      }
      return result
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
        return guarded(kit, host, scopes, act)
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
          void guarded(kit, host, scopes, async () => {
            granted = true
            if (event.action === 'down') held = scopes
            const result = await act()
            resolve(result)
            if (event.action === 'down') await end
            return result
          }).then(() => { if (!granted && event.action === 'down') blocked = true; resolve(null) }, reject)
        })
      }
      try {
        if (blocked) return null
        if (event.action === 'up' && held.length) {
          const refusal = await confirmHeld(kit.kitLeases(host), held)
          if (refusal) {
            tellRefusal(host, kit, t, refusal)
            // The engine drops the drag and its preview; the release never reaches it.
            return await tool<R>('toolKey', ['Escape', '{}', event.zoom ?? 1], settled)
          }
        }
        return await act()
      } finally { if (event.action === 'up') { blocked = false; release() } }
    })
  }
  return { run: command, tool: input, release }
}
