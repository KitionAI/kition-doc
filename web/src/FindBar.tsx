import { useEffect, useRef, useState } from 'react'
import { CaseSensitiveIcon as CaseSensitive, ChevronDownIcon as ChevronDown, ChevronUpIcon as ChevronUp, WholeWordIcon as WholeWord, XIcon as X } from '@kition/tessera/icons/react'
import { Button, IconButton, TextInput, useKitEditor } from '@kition/sdk/editor'
import { Panel } from '@kition/tessera/ui'

/** A place in the document, as the engine's selection reports it. */
type Pos = { story: string; path: number[]; off: number }
/** Document order of two places in one story: by path, then offset. */
const order = (a: Pos, b: Pos) => {
  for (let index = 0; index < Math.max(a.path.length, b.path.length); index += 1) {
    const step = (a.path[index] ?? -1) - (b.path[index] ?? -1)
    if (step) return step
  }
  return a.off - b.off
}

/** A step asked for from outside the bar (Cmd+G, F3, Cmd+Shift+G): `id` grows with each press. */
export type FindRequest = { direction: 1 | -1; id: number }

/**
 * Find and replace under the ribbon (the engine's `edit.find`, `edit.findNext`, `edit.replace`).
 * Enter finds the next match and Shift+Enter the previous one; Match Case and Whole Words narrow
 * the search; Escape and Close leave the last match selected, and the keyboard goes back to the text.
 * `initial` is the text last searched for, shown again when the bar opens; `request` steps
 * through the matches from the keys; `focus` (a counter) puts the keyboard back in the field.
 */
export function FindBar({ replacing, initial, request, focus, onText, onClose }: { replacing: boolean; initial: string; request?: FindRequest; focus: number; onText: (text: string) => void; onClose: () => void }) {
  const { run, query, enabled, t } = useKitEditor()
  // Replacing edits the document: a viewer (or a document that cannot be edited) finds only.
  const canReplace = enabled('edit.replace')
  const [text, setText] = useState(initial)
  const [replacement, setReplacement] = useState('')
  const [matchCase, setMatchCase] = useState(false)
  const [wholeWord, setWholeWord] = useState(false)
  const [found, setFound] = useState<{ count: number; index: number } | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Typing starts a search per key; only the latest one's answer is shown.
  const latest = useRef(0)
  const options = { matchCase, wholeWord }
  // Where the search starts: the selection's start when the bar opened, then the match Enter went
  // to. Each typed key searches again from there, not from the end of the match the key
  // before selected, which would step past "cat" to the next one while "cat" is typed.
  const origin = useRef<Pos | null>(null)
  const remember = async () => {
    const selection = await query<{ anchor?: Pos; focus?: Pos }>('file.selection').catch(() => null)
    const ends = [selection?.anchor, selection?.focus].filter((end): end is Pos => end != null)
    origin.current = ends.sort(order)[0] ?? null
  }
  // Read before the first key's search: a key typed at once waits for it.
  const ready = useRef<Promise<void> | null>(null)
  const searches = useRef<Promise<unknown>>(Promise.resolve())
  useEffect(() => {
    ready.current = remember()
    // Once, when the bar opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const find = async (value: string, with_ = options) => {
    setText(value)
    onText(value)
    const ask = ++latest.current
    if (!value) {
      setFound(null)
      return
    }
    // The caret back where the search starts (a caret move, no edit), then the search: the engine
    // selects the first match after the caret. One key's pair after the other's, as fast keys come.
    const search = searches.current.then(async () => {
      await ready.current
      if (origin.current) await run('caret.set', { pos: origin.current })
      return run('edit.find', { text: value, ...with_ })
    })
    searches.current = search.catch(() => undefined)
    const answer = await search
    if (ask !== latest.current) return
    const result = answer ? (JSON.parse(answer) as { count: number; matches?: Array<{ start: Pos }> }) : { count: 0 }
    const after = origin.current ? (result.matches ?? []).findIndex((match) => order(match.start, origin.current as Pos) >= 0) : 0
    setFound({ count: result.count, index: result.count ? Math.max(0, after) : -1 })
  }
  // Escape and Close let the searches of the keys typed before them finish first: the match of
  // the whole text stays selected, not the caret one key's search had put back meanwhile.
  const close = () => void searches.current.then(onClose)
  const step = async (command: 'edit.findNext' | 'edit.findPrevious') => {
    const answer = await run(command, {})
    if (answer) setFound(JSON.parse(answer) as { count: number; index: number })
    await remember()
  }
  const toggle = (next: typeof options) => {
    setMatchCase(next.matchCase)
    setWholeWord(next.wholeWord)
    void find(text, next)
  }

  // Cmd+G and Cmd+Shift+G: the next or the previous match of the text searched for.
  const stepRef = useRef(step)
  stepRef.current = step
  const textRef = useRef(text)
  textRef.current = text
  useEffect(() => {
    if (request && textRef.current) void stepRef.current(request.direction > 0 ? 'edit.findNext' : 'edit.findPrevious')
  }, [request])
  useEffect(() => {
    if (focus) {
      field.current?.focus()
      field.current?.select()
    }
  }, [focus])

  return (
    <Panel role="search" aria-label={t('findPlaceholder')} className="doc-bar" bodyProps={{ className: 'doc-bar-row' }} testId="doc-find-bar">
      <TextInput
        ref={field}
        size="xs"
        width={220}
        autoFocus
        value={text}
        placeholder={t('findPlaceholder')}
        onFocus={(event) => event.currentTarget.select()}
        onChange={(event) => void find(event.target.value)}
        onKeyDown={(event) => {
          // Enter, Cmd+G and F3 find the next match; with Shift the previous one (the editor's keys
          // do not reach a field).
          const command = event.metaKey || event.ctrlKey
          if (event.key === 'Enter' || event.key === 'F3' || (command && !event.altKey && event.code === 'KeyG')) {
            event.preventDefault()
            void step(event.shiftKey ? 'edit.findPrevious' : 'edit.findNext')
          }
          // Closing the bar is what this Escape cancelled.
          if (event.key === 'Escape') {
            event.preventDefault()
            close()
          }
        }}
        data-testid="doc-find-text"
      />
      <IconButton icon={CaseSensitive} label={t('matchCase')} pressed={matchCase} onClick={() => toggle({ matchCase: !matchCase, wholeWord })} data-testid="doc-find-case" />
      <IconButton icon={WholeWord} label={t('wholeWord')} pressed={wholeWord} onClick={() => toggle({ matchCase, wholeWord: !wholeWord })} data-testid="doc-find-word" />
      <span className="doc-find-count" data-testid="doc-find-count">
        {found ? `${found.count ? found.index + 1 : 0}/${found.count}` : ''}
      </span>
      <IconButton icon={ChevronUp} label={t('findPrevious')} disabled={!found?.count} onClick={() => void step('edit.findPrevious')} />
      <IconButton icon={ChevronDown} label={t('findNext')} disabled={!found?.count} onClick={() => void step('edit.findNext')} />
      {replacing ? (
        <>
          <TextInput size="xs" width={200} value={replacement} disabled={!canReplace} placeholder={t('replacePlaceholder')} onChange={(event) => setReplacement(event.target.value)} data-testid="doc-replace-text" />
          <Button size="xs" disabled={!canReplace || !found?.count} onClick={() => void run('edit.replace', { text, with: replacement }).then(() => find(text))}>
            {t('replace')}
          </Button>
          <Button size="xs" disabled={!enabled('edit.replaceAll') || !text} onClick={() => void run('edit.replaceAll', { text, with: replacement, ...options }).then(() => find(text))} data-testid="doc-replace-all">
            {t('replaceAll')}
          </Button>
        </>
      ) : null}
      <span style={{ flex: 1 }} />
      <IconButton icon={X} label={t('close')} onClick={close} data-testid="doc-find-close" />
    </Panel>
  )
}
