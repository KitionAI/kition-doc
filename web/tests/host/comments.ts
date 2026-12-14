/**
 * A mocked host that offers to keep comment threads itself (Kit UI protocol 2.6 section 7k,
 * `comment-anchors`), for `tests/host-comments.mjs`: it serves `comment.create` (a new thread on
 * the anchor a kit sends, shown back with `comments/show`), hears `comments/activated`, keeps the
 * document's replica and records the bytes a save writes. The Doc kit takes no part in it (D2).
 * `tests/comments.mjs` opens it on the bytes it saved (`kition-doc-reopen` in session storage).
 */
import { mountKit, type KitConnection } from '@kition/sdk/host'
import type { KitCommentAnchor, KitShownThread, StoredReplica } from '@kition/sdk/protocol'

declare global {
  interface Window {
    mock: {
      connection: KitConnection | null
      created: Array<{ anchor: KitCommentAnchor; text?: string }>
      activated: string[]
      threads: KitShownThread[]
      /** The bytes of the last write (a save), base64. */
      written: string | null
      show: (threads: KitShownThread[]) => void
    }
  }
}

const frame = document.getElementById('kit') as HTMLIFrameElement
const status = document.getElementById('status') as HTMLElement
const theme = { colorScheme: 'light' as const, tokens: { '--kit-primary': '#5645d4', '--kit-surface': '#ffffff', '--kit-surface-muted': '#fafaf9', '--kit-canvas': '#f6f5f4', '--kit-text': '#1a1a1a', '--kit-text-muted': '#5d5b54', '--kit-border': '#e5e3df' } }
const mock: Window['mock'] = {
  connection: null,
  created: [],
  activated: [],
  threads: [],
  written: null,
  show: (threads) => {
    mock.threads = threads
    mock.connection?.showComments(threads)
  },
}
window.mock = mock
let replica: StoredReplica | null = null
/** The file's version on the mocked disk. */
let version = 1

// The sample, or the bytes a test saved and opens again (base64, in this tab's session storage).
const saved = sessionStorage.getItem('kition-doc-reopen')
sessionStorage.removeItem('kition-doc-reopen')
const bytes = saved
  ? Uint8Array.from(atob(saved), (c) => c.charCodeAt(0)).buffer
  : await (await fetch('/sample/Sample.docx')).arrayBuffer()
frame.src = `/index.html?${Date.now()}`
mock.connection = await mountKit(frame, {
  origin: location.origin,
  host: { name: 'Comment host', version: '1' },
  document: {
    path: 'Sample.docx',
    name: 'Sample.docx',
    bytes,
    version: '1',
  },
  theme,
  locale: 'en-US',
  shortcuts: [],
  ui: { hide: [], modes: { allowed: ['classic'], default: 'classic' } },
  handlers: {
    read: () => ({ bytes: bytes.slice(0), version: String(version), size: bytes.byteLength }),
    // The file's version moves with each write (an autosave before Save included), as on disk.
    stamp: () => ({ version: String(version) }),
    write: ({ bytes: written }) => {
      const view = new Uint8Array(written)
      let text = ''
      for (let at = 0; at < view.length; at += 0x8000) text += String.fromCharCode(...view.subarray(at, at + 0x8000))
      mock.written = btoa(text)
      version += 1
      return { path: 'Sample.docx', version: String(version) }
    },
    changed: () => {},
    replicaRead: () => replica,
    replicaWrite: ({ snapshot, blobs, fileStamp }) => {
      replica = { snapshot, blobs, fileStamp }
    },
    services: {
      'comment.create': ({ anchor, text }) => {
        mock.created.push({ anchor, ...(text ? { text } : {}) })
        const id = `t${mock.created.length}`
        mock.show([...mock.threads, { id, anchor, resolved: false, count: 1 }])
        return { thread: id }
      },
    },
    comments: { activated: (id) => mock.activated.push(id) },
  },
})
status.textContent = 'ready'
