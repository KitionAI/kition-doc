/** The narrowest editor the comments panel opens in by itself: a page at 100% with the panel beside it. */
const ROOM = 960

/**
 * Whether the comments panel opens with the document: it has a comment still to be seen to (an
 * open thread in `comment.list`'s answer, a list of threads or `{threads}`) and there is room beside the page.
 */
export function opensWithComments(answer: unknown, width: number): boolean {
  const threads = Array.isArray(answer) ? answer : (answer as { threads?: unknown } | null)?.threads
  return width >= ROOM && Array.isArray(threads) && threads.some((thread: { resolved?: boolean } | null) => thread != null && thread.resolved !== true)
}
