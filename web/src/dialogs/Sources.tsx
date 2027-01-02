import { useEffect, useState } from 'react'
import { Button, Select, TextInput, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row } from './Shell'

const KINDS = ['book', 'article', 'website', 'report', 'film', 'other'] as const
const TEXTS = ['author', 'title', 'year', 'publisher', 'journal', 'url'] as const
type Source = { tag: string; kind?: string } & Partial<Record<(typeof TEXTS)[number], string>>
type Fields = { kind: string } & Record<(typeof TEXTS)[number], string>

const EMPTY: Fields = { kind: 'book', author: '', title: '', year: '', publisher: '', journal: '', url: '' }
const fieldsOf = (source: Source | undefined): Fields => (source ? { ...EMPTY, ...Object.fromEntries(Object.entries(source).filter(([key, value]) => key in EMPTY && typeof value === 'string' && value)) } : EMPTY)
const nameOf = (source: Source) => [source.author, source.title, source.year].filter(Boolean).join(', ') || source.tag

/**
 * The document's sources. `cite` (References › Insert Citation): one of them, or a new one written here, and
 * the pages; OK puts its citation at the caret (one `citation.insert`). Else (Manage Sources): OK keeps what
 * was written of the chosen source, or adds the new one (one `citation.sources`); Delete takes the chosen one
 * out of the list. `citation.sources` without values lists them and changes nothing.
 */
export function Sources({ cite }: { cite: boolean }) {
  const { run, t } = useKitEditor()
  const sources = useEngineQuery<Source[]>('citation.sources')
  // Null until the sources are there: which of them is chosen ('': a new one).
  const [chosen, setTag] = useState<string | null>(null)
  const tag = chosen ?? ''
  const [fields, setFields] = useState<Fields>(EMPTY)
  const [pages, setPages] = useState('')
  const choose = (next: string) => {
    setTag(next)
    setFields(fieldsOf(sources?.find((source) => source.tag === next)))
  }
  useEffect(() => {
    // As it opens, and when the chosen one is gone from the list.
    if (!sources || (chosen != null && (chosen === '' || sources.some((source) => source.tag === chosen)))) return
    choose(cite ? (sources[0]?.tag ?? '') : '')
    // eslint-disable-next-line react-hooks/exhaustive-deps -- per list of sources
  }, [sources])
  const set = (key: keyof Fields, value: string) => setFields((was) => ({ ...was, [key]: value }))
  const writing = !cite || !tag
  const told = fields.author.trim() !== '' || fields.title.trim() !== ''
  const ok = async () => {
    const source: Record<string, string> = { kind: fields.kind }
    for (const key of TEXTS) if (fields[key].trim()) source[key] = fields[key].trim()
    if (!cite) return (await run('citation.sources', { add: { ...sources?.find((each) => each.tag === tag), ...Object.fromEntries(TEXTS.map((key) => [key, ''])), ...source } })) != null
    return (await run('citation.insert', { ...(tag ? { tag } : { source }), ...(pages.trim() ? { pages: pages.trim() } : {}) })) != null
  }
  return (
    <DialogShell title={t(cite ? 'sourceCite' : 'sourceManage')} testId="doc-sources" onOk={ok} okDisabled={sources == null || (writing && !told)}>
      {sources == null ? null : (
        <>
          <Row label={t('source')}>
            <Select value={tag} onChange={(event) => choose(event.target.value)} data-testid="doc-sources-source">
              <option value="">{t('sourceNew')}</option>
              {sources.map((source) => (
                <option key={source.tag} value={source.tag}>
                  {nameOf(source)}
                </option>
              ))}
            </Select>
          </Row>
          {writing ? (
            <>
              <Row label={t('sourceKind')}>
                <Select value={fields.kind} onChange={(event) => set('kind', event.target.value)} data-testid="doc-sources-kind">
                  {KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {t(`sourceKind.${kind}`)}
                    </option>
                  ))}
                </Select>
              </Row>
              {TEXTS.map((key) => (
                <Row key={key} label={t(`sourceText.${key}`)}>
                  <TextInput value={fields[key]} placeholder={key === 'author' ? t('sourceAuthorHint') : undefined} onChange={(event) => set(key, event.target.value)} data-testid={`doc-sources-${key}`} {...(key === 'author' ? { 'data-first': true } : {})} />
                </Row>
              ))}
            </>
          ) : null}
          {cite ? (
            <Row label={t('sourcePages')}>
              <TextInput value={pages} onChange={(event) => setPages(event.target.value)} data-testid="doc-sources-pages" {...(tag ? { 'data-first': true } : {})} />
            </Row>
          ) : null}
          {!cite && tag ? (
            <div>
              <Button variant="secondary" onClick={() => void run('citation.sources', { remove: tag })} data-testid="doc-sources-delete">
                {t('sourceDelete')}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </DialogShell>
  )
}
