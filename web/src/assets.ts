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
 * - A save of the document's own file waits for the pictures still on their way, `PICTURES_WAIT_MS`
 *   at most ([`Saves`], [`ownFile`]), and is never held back by one: what a person wrote is
 *   saved, and they are told once which pictures the file lacks. A `.kdoc` only names its pictures,
 *   so it lacks those the host's store did not take too. One that opens where the store has not got
 *   them (its file alone was copied or mailed) says so at once ([`DocAssets.notHere`]), until they
 *   come after all ([`DocAssets.allHere`]).
 * - A copy, an export and a print wait the same ([`waitsForAssets`]), and are refused while a
 *   picture is missing ([`completeForCopy`], the engine for its own commands): one that lacks a
 *   picture looks done and is not.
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
  /**
   * What a file lacks: of the document as it is, or with `written` of its own file as last written.
   * `refused`: the assets the host's store did not take, which lack in a `.kdoc` as well. `of`: what
   * the document lacks of these assets alone.
   */
  lacking(refused: string[], written: boolean, of?: string[]): Promise<LeftOut>
}

/**
 * What a file lacks: how many of the document's pictures, the pages they are on, how many of the
 * parts it keeps from the file it came from, and what they are called inside.
 */
export type LeftOut = { pictures: number; pages: number[]; parts: number; names: string[] }

/** How long a save, a copy or a print waits in all for pictures still on their way. */
export const PICTURES_WAIT_MS = 20_000

/** How long after the host had no picture it is asked once more, in case it failed just then. */
const ASK_AGAIN_MS = 2_000

/** How long the pages wait to be drawn again with a picture that came, for others that come with it. */
const SHOW_REST_MS = 50

/** How many assets go to the host, and how many come from it, at once. */
const AT_ONCE = 6

/**
 * How long one asset takes a place among these: the host may never answer for it, and the ones after it
 * go on then. What it says later still counts.
 */
const TRANSFER_MS = 20_000

/** A picture refused because the host keeps no assets; its message is the person's notice. */
export class PicturesUnavailable extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'PicturesUnavailable'
  }
}

/** A copy not written because it would lack a picture; its message is the person's notice. */
export class PicturesMissing extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'PicturesMissing'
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

/** `work` when it is done within `ms`; else, or when it fails, nothing (what it does goes on). */
function within(work: Promise<unknown>, ms: number): Promise<void> {
  const done = work.then(() => undefined, () => undefined)
  if (ms <= 0) return Promise.resolve()
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms)
    void done.then(() => {
      clearTimeout(timer)
      resolve()
    })
  })
}

/**
 * Runs one job for an asset at a time, `AT_ONCE` together, each counted for `transfer` ms at most; asked
 * again for one under way, it answers that one.
 */
function handOver(transfer: number) {
  const underWay = new Map<string, Promise<void>>()
  const queued: Array<() => void> = []
  let running = 0
  return (ref: string, work: () => Promise<void>): Promise<void> => {
    const found = underWay.get(ref)
    if (found) return found
    const job = (async () => {
      if (running >= AT_ONCE) await new Promise<void>((next) => queued.push(next))
      running++
      let counted = true
      const leave = () => {
        if (!counted) return
        counted = false
        running--
        queued.shift()?.()
      }
      const timer: unknown = setTimeout(leave, transfer)
      // Without a browser this wait alone keeps no process open.
      ;(timer as { unref?: () => void }).unref?.()
      try {
        await work()
      } finally {
        clearTimeout(timer as number)
        underWay.delete(ref)
        leave()
      }
    })()
    underWay.set(ref, job)
    return job
  }
}

/**
 * Keeps the document's assets in the host's store and hands the engine the ones it lacks. Each
 * asset goes on its own, so one the host never answers for holds up no other.
 */
export class DocAssets {
  private readonly kept = new Set<string>()
  private readonly putting: ReturnType<typeof handOver>
  private readonly getting: ReturnType<typeof handOver>
  /** What the host last said of each asset asked for: it gave it, has none, or failed to say. */
  private readonly answers = new Map<string, 'here' | 'none' | 'failed'>()
  /** What the person was told is not here (all the document lacks, when it is not known by asset). */
  private gone: string[] | undefined
  private soon: ReturnType<typeof setTimeout> | undefined
  /** How many times the engine took bytes, and how many of these the pages show. */
  private taken = 0
  private seen = 0
  private showing: Promise<unknown> = Promise.resolve()
  /** Who waits for the next bytes the engine takes. */
  private arrivals: Array<() => void> = []
  /** What is left of a save's time to wait. */
  private left: number
  /** What the person was told the file lacks. */
  private told = new Set<string>()
  private readonly store: AssetStore
  private readonly engine: AssetEngine
  private readonly wait: () => number
  private readonly show: () => Promise<unknown>

  /**
   * `wait`: how long a save may wait for pictures now. `show`: draws the document again, with the
   * bytes the engine took; called whoever asked for them, and when they came later than that.
   * `transfer`: how long one asset the host does not answer for holds a place of the ones on their way.
   */
  constructor(store: AssetStore, engine: AssetEngine, wait: () => number = () => PICTURES_WAIT_MS, show: () => Promise<unknown> = async () => {}, transfer = TRANSFER_MS) {
    this.store = store
    this.engine = engine
    this.wait = wait
    this.show = show
    this.putting = handOver(transfer)
    this.getting = handOver(transfer)
    this.left = wait()
  }

  /** Hands every asset over, both ways; answers whether the engine took bytes (what it shows changed). */
  async sync(): Promise<boolean> {
    const before = this.taken
    await within(Promise.all([this.keep(), this.load()]), this.wait())
    await this.showTaken()
    return this.taken !== before
  }

  /**
   * Before the document is written out: asks the host for the pictures the document lacks and waits
   * for them as long as a save may. Those it holds go to the store meanwhile, and
   * [`DocAssets.notStored`] waits for them with what is left of that time. Answers whether the
   * engine took bytes.
   */
  async beforeSave(): Promise<boolean> {
    const before = this.taken
    this.left = this.wait()
    void this.keep()
    await this.patiently(this.load())
    await this.showTaken()
    return this.taken !== before
  }

  /** The assets the document holds and the host's store has not taken, once it had time to. */
  async notStored(): Promise<string[]> {
    await this.patiently(this.keep())
    this.left = this.wait()
    // No time at all (the page goes away): what is written matters, and nobody is left to be told.
    if (this.left <= 0) return []
    const named = await this.engine.assets().catch(() => [])
    return named.map(({ ref }) => ref).filter((ref) => !this.kept.has(ref))
  }

  /** What a copy written now would lack; `refused`: what the host's store did not take. */
  lacking(refused: string[]): Promise<LeftOut> {
    return this.engine.lacking(refused, false)
  }

  /**
   * What the document's own file, just written, lacks, when the person was not told of it: they are
   * told once, and again when it had been there meanwhile.
   */
  async untold(refused: string[]): Promise<LeftOut | null> {
    const left = await this.engine.lacking(refused, true)
    const news = left.names.some((name) => !this.told.has(name))
    this.told = new Set(left.names)
    return news ? left : null
  }

  /**
   * What the document at `path` lacks as it opens, because the host's store does not have it; `null`
   * when that is nothing. A `.kdoc` names its pictures and holds none: its file alone, copied or
   * mailed out of the workspace it was made in, opens without them. One that is only late, or that the
   * host failed to give, is not missing: only the store's answer that it has none is, given twice. Those
   * that are not here are said once a save would have waited for the others.
   */
  async notHere(path: string): Promise<LeftOut | null> {
    if (!namesItsPictures(path)) return null
    if (!this.store.keeps()) return this.missing()
    const gone: string[] = []
    const wanted = await this.engine.wanted().catch(() => [])
    await new Promise<void>((said) => {
      let waited = false
      const all = Promise.all(wanted.map(async (ref) => {
        if (await this.isGone(ref)) gone.push(ref)
        if (waited && gone.length) said()
      }))
      void all.then(() => said())
      void within(all, this.wait()).then(() => {
        waited = true
        if (gone.length) said()
      })
    })
    await this.showTaken()
    if (!gone.length) return null
    this.gone = [...gone]
    return this.missing(this.gone)
  }

  /** Once the document has what it was said to lack, that having come after all. */
  async allHere(): Promise<void> {
    for (;;) {
      const next = new Promise<void>((arrived) => this.arrivals.push(arrived))
      if (!(await this.missing(this.gone))) return
      await next
    }
  }

  /** Whether the host's store has not got the asset: it says so, and once more a little later. */
  private async isGone(ref: string): Promise<boolean> {
    await this.ask(ref)
    if (this.answers.get(ref) === 'here') return false
    await new Promise((next) => setTimeout(next, Math.min(ASK_AGAIN_MS, this.wait())))
    await this.ask(ref)
    return this.answers.get(ref) === 'none'
  }

  /** Marks `ref` as kept in the host's store already (a picture kept before it was inserted). */
  keptAlready(ref: string): void {
    this.kept.add(ref)
  }

  /** What the document lacks now (`of` these assets alone), or `null`. */
  private async missing(of?: string[]): Promise<LeftOut | null> {
    const left = await this.engine.lacking([], false, of)
    return left.pictures + left.parts > 0 ? left : null
  }

  /** Shows what came in a moment, whatever else is still waited for. */
  private showSoon(): void {
    this.soon ??= setTimeout(() => {
      this.soon = undefined
      void this.showTaken()
    }, SHOW_REST_MS)
  }

  /** Has the pages show the bytes the engine took, once for all that came together. */
  private showTaken(): Promise<unknown> {
    if (this.taken !== this.seen) {
      this.seen = this.taken
      this.showing = this.show().catch(() => undefined)
      this.arrivals.splice(0).forEach((arrived) => arrived())
    }
    return this.showing
  }

  private async patiently(work: Promise<unknown>): Promise<void> {
    const since = Date.now()
    await within(work, Math.min(this.left, this.wait()))
    this.left = Math.max(0, this.left - (Date.now() - since))
  }

  /** Puts what the document holds in the host's store. */
  private async keep(): Promise<void> {
    if (!this.store.keeps()) return
    const named = await this.engine.assets().catch(() => [])
    const put = async (ref: string, mime: string) => {
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      if (bytes.byteLength && (await this.store.put(bytes, mime).catch(() => null)) === ref) this.kept.add(ref)
    }
    await Promise.all(named.filter(({ ref }) => !this.kept.has(ref)).map(({ ref, mime }) => this.putting(ref, () => put(ref, mime))))
  }

  /** Hands the engine what the document shows and lacks. */
  private async load(): Promise<void> {
    if (!this.store.keeps()) return
    const wanted = await this.engine.wanted().catch(() => [])
    await Promise.all(wanted.map((ref) => this.ask(ref)))
    await this.showTaken()
  }

  /** Asks the host for one asset the document shows and lacks, and hands it to the engine. */
  private ask(ref: string): Promise<void> {
    return this.getting(ref, async () => {
      const answer = await this.store.get(ref).then((asset) => asset ?? ('none' as const), () => 'failed' as const)
      this.answers.set(ref, typeof answer === 'string' ? answer : 'here')
      if (typeof answer === 'string') return
      this.kept.add(ref)
      if (!(await this.engine.give(ref, new Uint8Array(answer.bytes)).catch(() => false))) return
      this.taken++
      this.showSoon()
    })
  }
}

/** Whether `path` is Kition Doc's own format, which names its pictures and holds none. */
function namesItsPictures(path: string) {
  return path.toLowerCase().endsWith('.kdoc')
}

type Write = (path: string, bytes: Uint8Array, expected?: string | null) => Promise<string | null | void>

/**
 * `files` writing the document's own file whatever became of its pictures. A `.kdoc` first gives the
 * host's store time to take them. Once the file is written, `tell` says to the person what it lacks,
 * when that is new to them. `open`: the open document's assets, or `null`.
 */
export function ownFile<F extends { write: Write }>(files: F, open: () => Pick<DocAssets, 'notStored' | 'untold'> | null, tell: (left: LeftOut) => void): F {
  const write: Write = async (path, bytes, expected) => {
    const assets = open()
    const refused = assets && namesItsPictures(path) ? await assets.notStored() : []
    const version = await files.write(path, bytes, expected)
    // Asked at once, so the engine knows it before anyone asks for the document's summary.
    void assets?.untold(refused).then((left) => left && tell(left), () => undefined)
    return version
  }
  return { ...files, write }
}

/**
 * Before a copy of the document is written beside its file: refused with `refusal` when it would lack
 * a picture or a part. `named`: the copy is a `.kdoc`, which only names them, so the host's store
 * has to hold each.
 */
export async function completeForCopy(assets: Pick<DocAssets, 'notStored' | 'lacking'>, named: boolean, refusal: (left: LeftOut) => string): Promise<void> {
  const left = await assets.lacking(named ? await assets.notStored() : [])
  if (left.pictures + left.parts > 0) throw new PicturesMissing(refusal(left))
}

/**
 * The document's saves, each once the pictures on their way are there: `load` asks for them and
 * waits `PICTURES_WAIT_MS` at most. `hurried`: there is no time to wait (the page goes away).
 */
export class Saves {
  /** The last save that waits, behind which the next goes; none once the wait is over. */
  private last: Promise<unknown> | null = null
  /** The editor's own save, until it begins. */
  private asked: { auto: boolean; always: boolean; done: Promise<boolean> } | null = null
  private readonly load: () => Promise<unknown>
  private readonly hurried: () => boolean

  constructor(load: () => Promise<unknown>, hurried: () => boolean = () => false) {
    this.load = load
    this.hurried = hurried
  }

  /** Runs `save` after the wait. Two that waited together go one after the other: at once, each would find the other's file. */
  after<R>(save: () => Promise<R>): Promise<R> {
    if (this.hurried()) return save()
    this.last ??= this.load().then(() => undefined, () => undefined).then(() => {
      this.last = null
    })
    const turn = this.last.then(save)
    this.last = turn.then(() => undefined, () => undefined)
    return turn
  }

  /**
   * The editor's own save (Save, the autosave): asked for again before it began, it is that one; one
   * person asking makes it theirs, and one that writes `always` makes it write. Answers as `save`
   * does: whether the document data is kept too.
   */
  own(save: (options: { auto: boolean; always: boolean }) => Promise<boolean>, auto: boolean, always = false): Promise<boolean> {
    if (this.hurried()) return save({ auto, always })
    if (this.asked) {
      this.asked.auto &&= auto
      this.asked.always ||= always
      return this.asked.done
    }
    const asked = { auto, always, done: Promise.resolve(true) }
    this.asked = asked
    asked.done = this.after(() => {
      this.asked = null
      return save({ auto: asked.auto, always: asked.always })
    })
    return asked.done
  }
}

/** The commands whose answer holds the document's pictures: a file, or the pages to print. */
const HOLDS_PICTURES = new Set(['file.export', 'file.print', 'file.saveCopy'])

/** `run` waiting for the assets the document lacks (`load`) before a command that writes them out. */
export function waitsForAssets<A extends unknown[], R>(run: (command: string, ...rest: A) => Promise<R>, load: () => Promise<unknown>) {
  return async (command: string, ...rest: A): Promise<R> => {
    if (HOLDS_PICTURES.has(command)) await load().catch(() => undefined)
    return run(command, ...rest)
  }
}

/** What the page keeps of the open document's assets: `load` asks for the pictures on their way, as a save does, and shows them. */
export type PageAssets = {
  open: { assets: DocAssets; load: () => Promise<unknown> } | null
  readonly saves: Saves
  /** How long a save may wait now. */
  readonly wait: () => number
}

type Handler = (params: never) => unknown

/** Whether an agent's steps write the document out: its file, or an answer that holds the pictures. */
function writesOut(params: { save?: unknown; draft?: unknown; steps?: unknown } | undefined) {
  if (!params || params.draft === true) return false
  return params.save === true || (Array.isArray(params.steps) && params.steps.some((step) => HOLDS_PICTURES.has((step as { command?: string } | null)?.command ?? '')))
}

/**
 * Has the frame's answers to the host wait for the pictures as the editor's own saves do: the host's
 * save (`document/save`), and an agent's steps that write the document out (`ai/run`). `peer` is
 * where the frame sets its answers, after this.
 */
export function answersAfter(peer: { handle(method: string, handler: Handler): void }, saves: Saves, load: () => Promise<unknown>): void {
  const handle = peer.handle.bind(peer)
  peer.handle = (method, handler) => {
    if (method === 'document/save') return handle(method, (params) => saves.after(async () => handler(params)))
    if (method !== 'ai/run') return handle(method, handler)
    return handle(method, async (params) => {
      if (writesOut(params)) await load().catch(() => undefined)
      return handler(params)
    })
  }
}
