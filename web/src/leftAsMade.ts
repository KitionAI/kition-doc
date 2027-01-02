/**
 * The commands that write citations and lists made from fields. What of them another program made stays as it is, and
 * after a changed source so does a bibliography that was changed by hand: their answer says which (the engine's `left`),
 * and a notice tells the person.
 */
const WRITES_LISTS = new Set([
  'citation.sources', 'citation.insert', 'citation.style', 'field.insert', 'field.updateAll', 'index.update', 'tableOfFigures.update',
  'bibliography.insert', 'index.insert', 'tableOfFigures.insert', 'tableOfAuthorities.insert',
])

/** What the run of `id` with this `answer` left as it was, in the engine's words. */
export function leftBy(id: string, answer: string | null): string[] {
  if (!answer || !WRITES_LISTS.has(id)) return []
  const said = JSON.parse(answer) as { left?: string[] } | { left?: string[] }[]
  return [said].flat().flatMap(({ left }) => left ?? [])
}

/** What the engine's words have a sentence of their own for; the others are named in one. */
const SENTENCES: Record<string, string> = { citationStyle: 'leftStyle', editedBibliography: 'leftEdited' }

/** What the notice says of it: why it stayed, and what to do. */
export function leftText(left: string[], t: (key: string, values?: Record<string, string>) => string, language: string): string {
  const names = left.filter((word) => !(word in SENTENCES)).map((word) => t(`left.${word}`))
  const list = new Intl.ListFormat(language, { type: 'conjunction' }).format(names)
  const own = left.filter((word) => word in SENTENCES).map((word) => t(SENTENCES[word]))
  return [...own, ...(names.length ? [t('leftList', { names: list })] : [])].join(' ')
}
