/**
 * What a person reads of the pictures a file lacks (assets.ts): the notice after a save of the
 * document's own file, why a copy was not written, and the notice as a document opens where its
 * pictures are not. All say on which pages to look. The notice as a damaged file opens: what could
 * not be read of it. The one after a Word document was made of a document that holds more. And the one
 * after a replacement that left matches the find bar does not count.
 */
import type { LeftOut } from './assets'

type Strings = (key: string, params?: Record<string, string | number>) => string

/** How many pages a message names. */
const PAGES_NAMED = 6

/** ` (page 2)`, ` (pages 1, 3)`; nothing when no page is known. */
function where(t: Strings, pages: number[]) {
  if (!pages.length) return ''
  const more = pages.length > PAGES_NAMED ? '…' : ''
  return t(pages.length === 1 ? 'wherePage' : 'wherePages', { pages: pages.slice(0, PAGES_NAMED).join(t('pagesBetween')) + more })
}

/** The message `one` for one picture, `more` for several, `parts` when only parts are missing. */
function said(t: Strings, left: LeftOut, [one, more, parts]: [string, string, string]) {
  if (left.pictures === 0) return t(parts)
  return t(left.pictures === 1 ? one : more, { count: left.pictures, where: where(t, left.pages) })
}

/** The notice after a save: what the file lacks, and that the next save tries again. */
export function savedWithout(t: Strings, left: LeftOut) {
  return { title: said(t, left, ['savedWithoutOne', 'savedWithoutPictures', 'savedWithoutParts']), description: t('savedWithoutNext') }
}

/** The notice as a document opens without what it names: how many pictures, and how to get them. */
export function openedElsewhere(t: Strings, left: LeftOut) {
  return { title: said(t, left, ['notHereOne', 'notHerePictures', 'notHereParts']), description: t('notHereNext') }
}

/** Why a copy was not written. */
export function copyWithout(t: Strings, left: LeftOut) {
  return said(t, left, ['copyWithoutOne', 'copyWithoutPictures', 'copyWithoutParts'])
}

/** What else a Word document does not hold: how many pictures' images, the file's signature, how many unknown entries of the `.kdoc`. */
export interface WordLacks {
  pictures?: number
  signature?: boolean
  entries?: number
}

/** The notice after a Word document was made: what of the document it does not hold (`file.export`'s `note`, for a person). */
export function wordWithout(t: Strings, macros: boolean, controls: number, { pictures = 0, signature = false, entries = 0 }: WordLacks = {}) {
  const what = [
    ...(macros ? [t('wordWithoutMacros')] : []),
    ...(controls ? [t(controls === 1 ? 'wordWithoutControl' : 'wordWithoutControls', { count: controls })] : []),
    ...(pictures ? [t(pictures === 1 ? 'wordWithoutPicture' : 'wordWithoutPictures', { count: pictures })] : []),
    ...(signature ? [t('wordWithoutSignature')] : []),
    ...(entries ? [t('wordWithoutEntries')] : []),
  ]
  return { title: t('wordWithout'), description: what.join(' ') }
}

/**
 * The notice after `edit.replace` answered: how many matches stay as they are (`remaining`). The find bar
 * counts those of the text the caret is in; of others (locked content in a footer) nothing would be seen.
 */
export function matchesLeft(t: Strings, answer: { count?: unknown; remaining?: unknown } | null) {
  const [count, remaining] = [Number(answer?.count ?? 0), Number(answer?.remaining ?? 0)]
  if (!(remaining > count)) return null
  return { title: t(remaining === 1 ? 'matchLeft' : 'matchesLeft', { count: remaining }), description: t('matchesLeftWhy') }
}

/** The notice as a file opens with fields or tables found nested too deep to be kept apart: how many, and the limit. Nothing without any. */
export function openedFlattened(t: Strings, { fields = 0, tables = 0 }: { fields?: number; tables?: number }) {
  if (!fields && !tables) return null
  const what = [
    ...(fields ? [t(fields === 1 ? 'nestedField' : 'nestedFields', { count: fields })] : []),
    ...(tables ? [t(tables === 1 ? 'nestedTable' : 'nestedTables', { count: tables })] : []),
  ]
  return { title: t('nestedTooDeep'), description: what.join(' ') }
}

/** Tells the person of `doc` as it opens, once: another opening, of the same file too, is another document. `told`: those told of. */
export async function tellFlattened(told: WeakSet<object>, doc: { invoke<T>(name: string): Promise<T> }, t: Strings, tell: (title: string, description: string) => void) {
  const notice = openedFlattened(t, JSON.parse(await doc.invoke<string>('flattened')) as { fields: number; tables: number })
  if (!notice || told.has(doc)) return
  told.add(doc)
  tell(notice.title, notice.description)
}

/** What the parts of a file hold, by their names: the first that fits. */
const PARTS: Array<[RegExp, string]> = [
  [/\/fonts\//, 'damagedFonts'],
  [/\/theme\/|\/(web)?settings\.xml$/, 'damagedLook'],
  [/^docprops\/(core|app|custom)\.xml$/, 'damagedProperties'],
  [/\/comments[^/]+\.xml$/, 'damagedComments'],
]

/** The notice as a damaged file opens: what the document lacks of it. `names`: the parts not read. */
export function openedWithout(t: Strings, names: string[]) {
  const lower = names.map((name) => name.toLowerCase())
  const pictures = lower.filter((name) => name.includes('/media/')).length
  const others = lower.filter((name) => !name.includes('/media/')).map((name) => PARTS.find(([part]) => part.test(name))?.[1] ?? 'damagedOther')
  const what = [...new Set(others)].map((key) => t(key))
  if (pictures) what.unshift(t(pictures === 1 ? 'damagedPicture' : 'damagedPictures', { count: pictures }))
  return { title: t('damagedFile'), description: t('damagedWithout', { what: what.join(t('damagedBetween')) }) }
}
