import { useEffect, useMemo, useRef, useState } from 'react'
import { Panel, TreeView } from '@kition/tessera/ui'
import { IconButton, useKitEditor, type KitEngine } from '@kition/base/editor'
import { XIcon } from '@kition/tessera/icons/react'
import { focusText } from './focus'
import { NO_HEADINGS, headingRows, shownRow, type Headings } from './headings'
import { useDocQueries } from './queries'

/** The headings follow typing once it pauses this long, in milliseconds. */
const PAUSE_MS = 150

/**
 * View › Navigation Pane: the document's headings on the left (KitCommon CM-S9), a level under
 * another, the one the caret is under selected. A heading pressed goes to its text, which takes the
 * keyboard; the arrow keys go from heading to heading and Enter goes to the text.
 */
export function NavigationPane(props: { doc: KitEngine | null; revision: number; caret: unknown; onShow: (block: number) => void }) {
  return useDocQueries().view?.navPane && props.doc ? <HeadingsPanel {...props} doc={props.doc} /> : null
}

function HeadingsPanel({ doc, revision, caret, onShow }: { doc: KitEngine; revision: number; caret: unknown; onShow: (block: number) => void }) {
  const { phrase: p, t, run } = useKitEditor()
  const [{ headings, current }, setHeadings] = useState<Headings>(NO_HEADINGS)
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set())
  const read = useRef(false)
  useEffect(() => {
    let stale = false
    const timer = window.setTimeout(() => {
      void doc.invoke<string>('headings').then((answer) => {
        read.current = true
        if (!stale) setHeadings(JSON.parse(answer) as Headings)
      }).catch(() => undefined)
    }, read.current ? PAUSE_MS : 0)
    return () => {
      stale = true
      window.clearTimeout(timer)
    }
  }, [doc, revision, caret])
  const rows = useMemo(() => headingRows(headings, closed), [headings, closed])
  const shown = shownRow(rows, current)
  // A press gives the keyboard to the text; the arrow keys keep it in the list.
  const pressed = useRef(false)
  const title = p('Navigation Pane')
  return (
    <Panel
      side="left"
      width={240}
      title={title}
      aria-label={title}
      actions={<IconButton icon={XIcon} label={p('Close')} onClick={() => void run('view.navigationPane', { value: false })} data-testid="doc-navigation-close" />}
      testId="doc-navigation"
      onPointerDownCapture={() => {
        pressed.current = true
      }}
      onKeyDownCapture={() => {
        pressed.current = false
      }}
    >
      <TreeView
        label={title}
        rows={rows}
        selected={shown === null ? [] : [shown]}
        onSelect={(_keys, { key }) => {
          const heading = headings[rows.findIndex((row) => row.key === key)]
          if (!heading) return
          onShow(heading.block)
          if (pressed.current) focusText()
        }}
        onActivate={() => focusText()}
        onToggle={(key, expanded) =>
          setClosed((before) => {
            const next = new Set(before)
            if (expanded) next.delete(key)
            else next.add(key)
            return next
          })
        }
        empty={t('navigationEmpty')}
      />
    </Panel>
  )
}
