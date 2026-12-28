import type { ListRow } from '@kition/tessera/ui'

/** A heading of the document (the engine's `headings`): its block in the body, its level from 1, its text, its list number. */
export type Heading = { block: number; level: number; text: string; number: string | null }

/** The document's headings, and the index of the one the caret is under. */
export type Headings = { headings: readonly Heading[]; current: number | null }

export const NO_HEADINGS: Headings = { headings: [], current: null }

/**
 * The navigation pane's rows: each heading under the last one of a lower level before it (a level the
 * document skips adds no indent), open unless its key is in `closed`. A row's key names its heading
 * (its level and text, counted among its like), so a closed one stays closed as others come and go.
 */
export function headingRows(headings: readonly Heading[], closed: ReadonlySet<string>): ListRow[] {
  const above: number[] = []
  const seen = new Map<string, number>()
  return headings.map(({ level, text, number }, index) => {
    while (above.length && above[above.length - 1] >= level) above.pop()
    const depth = above.length
    above.push(level)
    const name = `${level} ${text}`
    const nth = seen.get(name) ?? 0
    seen.set(name, nth + 1)
    const key = `${name} ${nth}`
    const label = number ? `${number} ${text}` : text
    const parent = (headings[index + 1]?.level ?? 0) > level
    return { key, label, title: label, depth, ...(parent ? { expanded: !closed.has(key) } : {}), testId: 'doc-navigation-heading' }
  })
}

/** The row that shows where the caret is: the heading it is under, or the nearest one above it that is not in a closed one. */
export function shownRow(rows: readonly ListRow[], current: number | null): string | null {
  if (current === null || !rows[current]) return null
  let shown = current
  let depth = rows[current].depth ?? 0
  for (let index = current - 1; index >= 0 && depth > 0; index -= 1) {
    const at = rows[index].depth ?? 0
    if (at >= depth) continue
    depth = at
    if (rows[index].expanded === false) shown = index
  }
  return rows[shown].key
}
