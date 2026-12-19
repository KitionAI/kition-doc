/**
 * The document's pictures and kept package parts in the host's asset store (Kit UI protocol
 * section 7k, `asset.put` and `asset.get`; the kit asset standard). The KDM state names them
 * `kition-asset:<sha256>` and a change carries only that reference, never the bytes: the host keeps
 * the bytes (on the person's machine in the workspace's `.kition/objects/`, on Kition One in its
 * object store).
 *
 * - Every asset the document names is kept in the host's store once ([`DocAssets.sync`]): a picture
 *   inserted, pasted or dropped, and those a `.docx` brought when it was opened. A picture inserted
 *   from the ribbon is kept first ([`keepPicture`]), and refused with the person's notice where the
 *   host keeps no assets ([`PicturesUnavailable`]).
 * - The engine lays out and draws pictures itself, so it is handed the bytes of those it shows and
 *   lacks (a collaborator's picture, a document opened from its content), read from the host
 *   (`wantedAssets`, then `addAsset`; not an edit).
 *
 * The host and the engine come in as plain functions, so this module runs without a browser.
 */

/** The host's asset services, as the SDK offers them (`hostKeepsAssets`, `putAsset`, `getAsset`). */
export type AssetStore = {
  keeps(): boolean
  put(bytes: Uint8Array, mime: string, name?: string): Promise<string | null>
  get(ref: string): Promise<{ bytes: ArrayBuffer; mime: string } | null>
}

/** The engine's asset members. */
export type AssetEngine = {
  /** `[{ref, mime}]`: every asset the document names. */
  assets(): Promise<Array<{ ref: string; mime: string }>>
  /** The bytes of one, when the document holds them (else empty). */
  bytes(ref: string): Promise<Uint8Array>
  /** The references of the assets it shows and lacks. */
  wanted(): Promise<string[]>
  /** Hands it an asset's bytes; answers whether what it shows changed. */
  give(ref: string, bytes: Uint8Array): Promise<boolean>
}

/** A picture refused because the host keeps no assets; its message is the person's notice. */
export class PicturesUnavailable extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'PicturesUnavailable'
  }
}

/** The picture types the editor names by their first bytes. */
export function pictureMime(bytes: Uint8Array): string {
  const starts = (...head: number[]) => head.every((byte, i) => bytes[i] === byte)
  if (starts(0x89, 0x50, 0x4e, 0x47)) return 'image/png'
  if (starts(0xff, 0xd8)) return 'image/jpeg'
  if (starts(0x47, 0x49, 0x46, 0x38)) return 'image/gif'
  if (starts(0x52, 0x49, 0x46, 0x46) && bytes[8] === 0x57 && bytes[9] === 0x45 && bytes[10] === 0x42 && bytes[11] === 0x50) return 'image/webp'
  if (starts(0x42, 0x4d)) return 'image/bmp'
  return 'application/octet-stream'
}

/**
 * Keeps a picture's bytes in the host's store before it is inserted: answers its reference.
 * Refused with `unavailable` (the person's notice) where the host keeps no assets: the bytes never
 * go into the document instead.
 */
export async function keepPicture(store: AssetStore, bytes: Uint8Array, unavailable: string, name?: string): Promise<string> {
  if (!store.keeps()) throw new PicturesUnavailable(unavailable)
  if (bytes.byteLength === 0) throw new Error('the picture is empty')
  const ref = await store.put(bytes, pictureMime(bytes), name)
  if (!ref) throw new PicturesUnavailable(unavailable)
  return ref
}

/**
 * Keeps the document's assets in the host's store and hands the engine the ones it lacks. One
 * `sync` runs at a time; a call made meanwhile runs once more after it.
 */
export class DocAssets {
  private readonly kept = new Set<string>()
  private running: Promise<boolean> | null = null
  private again = false
  private readonly store: AssetStore
  private readonly engine: AssetEngine

  constructor(store: AssetStore, engine: AssetEngine) {
    this.store = store
    this.engine = engine
  }

  /** Answers whether the engine took bytes (what it shows changed). */
  sync(): Promise<boolean> {
    if (this.running) {
      this.again = true
      return this.running
    }
    const run = async () => {
      let took = false
      do {
        this.again = false
        took = (await this.once()) || took
      } while (this.again)
      return took
    }
    this.running = run().finally(() => {
      this.running = null
    })
    return this.running
  }

  /** Marks `ref` as kept in the host's store already (a picture kept before it was inserted). */
  keptAlready(ref: string): void {
    this.kept.add(ref)
  }

  private async once(): Promise<boolean> {
    if (!this.store.keeps()) return false
    for (const { ref, mime } of await this.engine.assets().catch(() => [])) {
      if (this.kept.has(ref)) continue
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      if (!bytes.byteLength) continue
      if ((await this.store.put(bytes, mime).catch(() => null)) === ref) this.kept.add(ref)
    }
    let took = false
    for (const ref of await this.engine.wanted().catch(() => [] as string[])) {
      const asset = await this.store.get(ref).catch(() => null)
      if (!asset) continue
      this.kept.add(ref)
      if (await this.engine.give(ref, new Uint8Array(asset.bytes)).catch(() => false)) took = true
    }
    return took
  }
}
