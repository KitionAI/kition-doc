import { useEffect, useState } from 'react'
import { Select, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row } from './Shell'

const KINDS = ['heading', 'bookmark', 'figure', 'table'] as const
const SHOWS = ['text', 'page', 'number', 'aboveBelow'] as const

type Kind = (typeof KINDS)[number]
/** A place by its text and where it is in the list of its kind. */
type Place = { target: string; index: number }

/** Which of the document's places of one kind is meant: the first until another is chosen. Two with the same text are two. */
function Target({ to, place, onPlace }: { to: Kind; place: Place | null; onPlace: (place: Place | null) => void }) {
  const { t } = useKitEditor()
  const list = useEngineQuery<string[]>('crossReference.insert', { to })
  const choose = (index: number) => onPlace(list?.[index] == null ? null : { target: list[index], index })
  useEffect(() => {
    if (list && (!place || list[place.index] !== place.target)) choose(0)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- per list of places
  }, [list])
  // No line break is in a place's text: the second of two alike has a value of its own.
  const value = (at: Place) => (list?.indexOf(at.target) === at.index ? at.target : `${at.target}\n${at.index}`)
  return (
    <Select value={place ? value(place) : ''} disabled={!list?.length} onChange={(event) => choose(event.target.selectedIndex)} data-testid="doc-cross-reference-target">
      {list?.length === 0 ? <option value="">{t(`crossReferenceNone.${to}`)}</option> : null}
      {list?.map((each, index) => (
        <option key={index} value={value({ target: each, index })}>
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
  const [place, setPlace] = useState<Place | null>(null)
  const [show, setShow] = useState<(typeof SHOWS)[number]>('text')
  // Only a caption has a number of its own.
  const shows = SHOWS.filter((each) => each !== 'number' || to === 'figure' || to === 'table')
  const ok = async () => (await run('crossReference.insert', { to, ...place, show: shows.includes(show) ? show : 'text' })) != null
  return (
    <DialogShell title={t('crossReferenceTitle')} testId="doc-cross-reference" onOk={ok} okDisabled={!place}>
      <Row label={t('crossReferenceTo')}>
        <Select
          value={to}
          onChange={(event) => {
            setPlace(null)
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
        <Target key={to} to={to} place={place} onPlace={setPlace} />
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
