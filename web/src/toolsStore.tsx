/**
 * The text tool's answers out of the editor's state. kit-editor's engine tools keep each answer of
 * the engine (the caret, the cursor, a hover's overlays) as React state of the component that runs
 * them; run by `App`, every hover and every drag sample rendered the whole editor again, all the
 * ribbon's tabs with it. Here they run in a component of their own (`EngineToolsHost`, which
 * renders nothing) that hands each answer to a store; only the canvas (`ToolCanvas`) follows it.
 * The editor itself and kit-editor's frame get the tools as one object that does not change
 * (`toolsProxy`), whose members are the latest answer's when they are read.
 */
import { useLayoutEffect, useMemo, useRef, useSyncExternalStore, type ComponentProps } from 'react'
import { useEngineTools, type KitTools, type RasterRect } from '@kition/base/editor'
import { ViewerCanvas } from './ViewerCanvas'
import { DocumentCanvas } from './DocumentCanvas'
import { edgeScrolling } from './edgeScroll'

/** The latest tools, for the components that follow them. */
export type ToolsStore = {
  get: () => KitTools | null
  /** Takes the latest tools (during the render that made them), telling no one yet. */
  take: (tools: KitTools) => void
  /** Tells the components that follow the tools, once the render that made them is committed. */
  tell: () => void
  subscribe: (listener: () => void) => () => void
}

export function createToolsStore(): ToolsStore {
  let current: KitTools | null = null
  let told: KitTools | null = null
  const listeners = new Set<() => void>()
  return {
    get: () => current,
    take: (tools) => {
      current = tools
    },
    tell: () => {
      if (told === current) return
      told = current
      for (const listener of listeners) listener()
    },
    subscribe: (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
  }
}

/**
 * The tools as one object that never changes: a member read is the latest answer's, and a method
 * calls the latest tools' (nothing before the first answer).
 */
export function toolsProxy(store: ToolsStore): KitTools {
  const calls = new Map<PropertyKey, (...args: unknown[]) => unknown>()
  return new Proxy({} as KitTools, {
    get: (_target, key) => {
      const value = (store.get() as Record<PropertyKey, unknown> | null)?.[key]
      if (typeof value !== 'function') return value ?? (key === 'tools' ? [] : undefined)
      let call = calls.get(key)
      if (!call) {
        call = (...args: unknown[]) => {
          const latest = (store.get() as Record<PropertyKey, unknown> | null)?.[key]
          return typeof latest === 'function' ? (latest as (...a: unknown[]) => unknown)(...args) : undefined
        }
        calls.set(key, call)
      }
      return call
    },
  })
}

type ToolArgs = Parameters<typeof useEngineTools>

/** Runs kit-editor's engine tools and hands each answer to `store`; renders nothing. */
export function EngineToolsHost({ store, tool, ready, change, options }: { store: ToolsStore; tool: ToolArgs[0]; ready: boolean; change: ToolArgs[2]; options: ToolArgs[3] }) {
  const tools = useEngineTools(tool, ready, change, options)
  // Taken while rendering: when the editor renders with it (a settled answer changes the session
  // too), the canvas, further down, renders with these tools in the same pass (one commit, the
  // canvas drawn with the editor's effects after it). Told once committed: an answer that changed
  // only the tools (a hover, a drag sample) renders the canvas alone.
  store.take(tools)
  useLayoutEffect(() => store.tell(), [store, tools])
  return null
}

/** The latest tools' `select`ed part, rendering again only when it changes. */
function useTools<R>(store: ToolsStore, select: (tools: KitTools | null) => R): R {
  const latest = useRef(select)
  latest.current = select
  return useSyncExternalStore(store.subscribe, () => latest.current(store.get()))
}

/**
 * The pages' canvas with the text tool on it: the tool's gestures (with the edge scroll), its
 * overlays under the editor's own decorations (`decorate`), its cursor. It alone renders again for
 * a tool's answer.
 */
type CanvasProps = Omit<ComponentProps<typeof DocumentCanvas>, 'tool' | 'decorate'> & {
  store: ToolsStore
  /** The canvas's size now, for the edge scroll. */
  size: () => { width: number; height: number } | null
}

export function ToolCanvas({ viewer, store, ...props }: CanvasProps & { viewer?: { pages: RasterRect[]; selected: boolean } }) {
  if (viewer) return <ViewerCanvas {...props} {...viewer} />
  return <EditingCanvas {...props} store={store} />
}

function EditingCanvas({ store, size, ...props }: CanvasProps) {
  const canvasTool = useTools(store, (tools) => tools?.canvasTool ?? null)
  const overlays = useTools(store, (tools) => tools?.decorate ?? null)
  // A drag past the window's edge scrolls the view (edgeScroll.ts), whatever the text tool's
  // gesture is; it reads the tool's cursor (the crosshair while drawing) at each frame.
  const cursor = useRef(canvasTool?.cursor)
  cursor.current = canvasTool?.cursor
  const latestSize = useRef(size)
  latestSize.current = size
  const tool = useMemo(() => (canvasTool ? edgeScrolling(canvasTool, () => ({ cursor: cursor.current ?? 'default', size: latestSize.current() })) : undefined), [canvasTool])
  return <DocumentCanvas {...props} tool={tool} decorate={overlays} />
}
