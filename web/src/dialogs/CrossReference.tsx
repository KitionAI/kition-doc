import { useEffect, useState } from 'react'
import { Select, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row } from './Shell'

const KINDS = ['heading', 'bookmark', 'figure', 'table'] as const
const SHOWS = ['text', 'page', 'number', 'aboveBelow'] as const

type Kind = (typeof KINDS)[number]

/** Which of the document's places of one kind is meant: the first until another is chosen. */
function Target({ to, target, onTarget }: { to: Kind; target: string; onTarget: (target: string) => void }) {
  const { t } = useKitEditor()
  const list = useEngineQuery<string[]>('crossReference.insert', { to })
  const targets = list && [...new Set(list)]
  useEffect(() => {
    if (list && !list.includes(target)) onTarget(list[0] ?? '')
  }, [list, onTarget, target])
  return (
    <Select value={target} disabled={!targets?.length} onChange={(event) => onTarget(event.target.value)} data-testid="doc-cross-reference-target">
      {targets?.length === 0 ? <option value="">{t(`crossReferenceNone.${to}`)}</option> : null}
      {targets?.map((each) => (
        <option key={each} value={each}>
          {each}
        </option>
      ))}
    </Select>
  )
}

/**
 * Cross-reference (Insert › Links): what kind of place it points at, which one of those the document
 * has (`crossReference.insert` without a target lists them and changes nothing), and what it shows. OK
 * runs one `crossReference.insert` at the caret.
 */
export function CrossReference() {
  const { run, t } = useKitEditor()
  const [to, setTo] = useState<Kind>('heading')
  const [target, setTarget] = useState('')
  const [show, setShow] = useState<(typeof SHOWS)[number]>('text')
  // Only a caption has a number of its own.
  const shows = SHOWS.filter((each) => each !== 'number' || to === 'figure' || to === 'table')
  const ok = async () => (await run('crossReference.insert', { to, target, show: shows.includes(show) ? show : 'text' })) != null
  return (
    <DialogShell title={t('crossReferenceTitle')} testId="doc-cross-reference" onOk={ok} okDisabled={!target}>
      <Row label={t('crossReferenceTo')}>
        <Select
          value={to}
          onChange={(event) => {
            setTarget('')
            setTo(event.target.value as Kind)
          }}
          data-testid="doc-cross-reference-to"
        >
          {KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {t(`crossReferenceTo.${kind}`)}
            </option>
          ))}
        </Select>
      </Row>
      <Row label={t('crossReferenceTarget')}>
        <Target key={to} to={to} target={target} onTarget={setTarget} />
      </Row>
      <Row label={t('crossReferenceShow')}>
        <Select value={shows.includes(show) ? show : 'text'} onChange={(event) => setShow(event.target.value as (typeof SHOWS)[number])} data-testid="doc-cross-reference-show">
          {shows.map((each) => (
            <option key={each} value={each}>
              {t(`crossReferenceShow.${each}`)}
            </option>
          ))}
        </Select>
      </Row>
    </DialogShell>
  )
}
