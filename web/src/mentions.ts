/** A person a comment's text mentions (`comment.list`): `length` UTF-16 units of the text from `start` say `@` and their name. */
export type Mention = { person: string; name: string; start: number; length: number }

const LETTER = /[\p{L}\p{N}]/u

/**
 * The mentions of the text `before` that its new wording `after` still has, where each stands there: one
 * in the part nobody changed moves with it, one in the changed part is looked for by its words, and one
 * whose words are gone, or grew into another word, mentions nobody.
 */
export function keptMentions(before: string, mentions: readonly Mention[], after: string): Mention[] {
  const shorter = Math.min(before.length, after.length)
  let head = 0
  while (head < shorter && before[head] === after[head]) head += 1
  let tail = 0
  while (tail < shorter - head && before[before.length - 1 - tail] === after[after.length - 1 - tail]) tail += 1
  const moved = after.length - before.length
  /** Where `mention` stands when nobody changed it; null in the changed part. */
  const unchanged = ({ start, length }: Mention) => (start + length <= head ? start : start >= before.length - tail ? start + moved : null)
  const kept: Mention[] = []
  const free = (start: number, length: number) => kept.every((other) => other.start + other.length <= start || start + length <= other.start)
  const keep = (mention: Mention, start: number) => {
    const next = after[start + mention.length]
    const grew = next !== undefined && LETTER.test(next) && !LETTER.test(before[mention.start + mention.length] ?? '')
    if (!grew && free(start, mention.length)) kept.push({ ...mention, start })
  }
  for (const mention of mentions) {
    const start = unchanged(mention)
    if (start !== null) keep(mention, start)
  }
  for (const mention of mentions) {
    if (unchanged(mention) !== null) continue
    const words = before.slice(mention.start, mention.start + mention.length)
    let start = after.indexOf(words)
    while (start >= 0 && !free(start, words.length)) start = after.indexOf(words, start + 1)
    if (start >= 0) keep(mention, start)
  }
  return kept.sort((a, b) => a.start - b.start)
}
