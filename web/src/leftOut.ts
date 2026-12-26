/**
 * What a person reads of the pictures a file lacks (assets.ts): the notice after a save of the
 * document's own file, and why a copy was not written. Both say on which pages to look.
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

/** Why a copy was not written. */
export function copyWithout(t: Strings, left: LeftOut) {
  return said(t, left, ['copyWithoutOne', 'copyWithoutPictures', 'copyWithoutParts'])
}
