/**
 * A mocked host that offers to keep comment threads itself (Kit UI protocol 2.6 section 7k,
 * `comment-anchors`), for `tests/host-comments.mjs`: it serves `comment.create` (a new thread on
 * the anchor a kit sends, shown back with `comments/show`), hears `comments/activated`, keeps the
 * document's KDM state and records the bytes a save writes. The Doc kit takes no part in it (D2).
 * `tests/comments.mjs` opens it on the bytes it saved (`kition-doc-reopen` in session storage),
 * and `tests/comments-by-hand.mjs` also with the KDM state an earlier page kept
 * (`kition-doc-reopen-kdm-state`, from `mock.kept()`).
 *
 * Its address may ask for more (`comments.html?as=editor&people`, for `tests/comment-panel.mjs`
 * and `tests/comment-suggestions.mjs`): `as=editor` or `as=commenter` gives the session the
 * person Mia Park (`user:mia`), editing or commenting only (a read-only document that takes
 * comments); `as=viewer` gives her a read-only document she may not comment on
 * (`tests/comments-by-hand.mjs`); `people` offers the services `people.mention` (the people below whose names hold
 * what is typed) and `people.notify` (each call recorded in `mock.notified`).
 */
import { mountKit, type KitConnection } from '@kition/sdk/host'
import type { KitCommentAnchor, KitShownThread, StoredKdmState } from '@kition/sdk/protocol'

declare global {
  interface Window {
    mock: {
      connection: KitConnection | null
      created: Array<{ anchor: KitCommentAnchor; text?: string }>
      activated: string[]
      threads: KitShownThread[]
      /** What `people.mention` was asked, and each `people.notify` call. */
      mentionQueries: string[]
      notified: Array<{ people: string[]; message: string; anchor?: KitCommentAnchor }>
      /** The bytes of the last write (a save), base64. */
      written: string | null
      /**
       * The KDM state this host keeps beside the file (the last `kdmStateWrite`), base64, with the
       * file's version on this page: what a test hands to the next page (`kition-doc-reopen-kdm-state`)
       * to open the file with it, as a host that keeps KDM states does.
       */
      kept: () => { snapshot: string; blobs: string; fileStamp: string; version: string } | null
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
  mentionQueries: [],
  notified: [],
  written: null,
  kept: () => (kdmState ? { snapshot: encode(kdmState.snapshot), blobs: encode(kdmState.blobs), fileStamp: kdmState.fileStamp, version: String(version) } : null),
  show: (threads) => {
    mock.threads = threads
    mock.connection?.showComments(threads)
  },
}
window.mock = mock
/** Bytes as base64. */
function encode(buffer: ArrayBuffer | Uint8Array): string {
  const view = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer)
  let text = ''
  for (let at = 0; at < view.length; at += 0x8000) text += String.fromCharCode(...view.subarray(at, at + 0x8000))
  return btoa(text)
}
const decode = (text: string): ArrayBuffer => Uint8Array.from(atob(text), (c) => c.charCodeAt(0)).buffer
// The KDM state an earlier page kept (`mock.kept()`), when a test opens the file with it.
const keptBefore = sessionStorage.getItem('kition-doc-reopen-kdm-state')
sessionStorage.removeItem('kition-doc-reopen-kdm-state')
const seed = keptBefore ? (JSON.parse(keptBefore) as { snapshot: string; blobs: string; fileStamp: string; version: string }) : null
let kdmState: StoredKdmState | null = seed ? { snapshot: decode(seed.snapshot), blobs: decode(seed.blobs), fileStamp: seed.fileStamp } : null
/** The file's version on the mocked disk. */
let version = seed ? Number(seed.version) : 1

const asked = new URLSearchParams(location.search)
const role = asked.get('as')
/** The person of a session the address asks for (`as`): editing, commenting only, or viewing only. */
const person = role === 'editor' || role === 'commenter' || role === 'viewer' ? { me: 'user:mia', name: 'Mia Park', canComment: role !== 'viewer', othersReadOnly: false } : null
/** The people `people.mention` finds. */
const PEOPLE = [
  { id: 'user:ann', name: 'Ann Lee' },
  { id: 'user:bob', name: 'Bob Stone' },
  { id: 'user:cy', name: 'Cy Wu' },
  { id: 'user:mia', name: 'Mia Park' },
]
const people = asked.has('people')
  ? {
      'people.mention': ({ query, limit }: { query: string; limit?: number }) => {
        mock.mentionQueries.push(query)
        const wanted = query.toLowerCase()
        return { people: PEOPLE.filter((each) => each.name.toLowerCase().includes(wanted)).slice(0, limit ?? PEOPLE.length) }
      },
      'people.notify': (notice: { people: string[]; message: string; anchor?: KitCommentAnchor }) => {
        mock.notified.push(notice)
        return { notified: notice.people }
      },
    }
  : {}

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
    ...(person ? { readOnly: role === 'commenter' || role === 'viewer', comments: person } : {}),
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
      mock.written = encode(written)
      version += 1
      return { path: 'Sample.docx', version: String(version) }
    },
    changed: () => {},
    kdmStateRead: () => kdmState,
    kdmStateWrite: ({ snapshot, blobs, fileStamp }) => {
      // Copies: the frame may transfer the buffers it sent.
      kdmState = { snapshot: snapshot.slice(0), blobs: blobs.slice(0), fileStamp }
    },
    services: {
      'comment.create': ({ anchor, text }) => {
        mock.created.push({ anchor, ...(text ? { text } : {}) })
        const id = `t${mock.created.length}`
        mock.show([...mock.threads, { id, anchor, resolved: false, count: 1 }])
        return { thread: id }
      },
      ...people,
    },
    comments: { activated: (id) => mock.activated.push(id) },
  },
})
status.textContent = 'ready'
