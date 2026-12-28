import { useEffect, useState } from 'react'
import { Checkbox, useKitEditor } from '@kition/base/editor'
import { DialogShell } from './Shell'

/**
 * Word Count (Review › Word Count): the pages, words, characters with and without spaces,
 * paragraphs and lines of the selection, or of the document with none (`file.wordCount`, which
 * counts a Chinese character or punctuation mark as a word). It changes nothing in the document;
 * whether text boxes, footnotes and endnotes count stays as it is set here, in the status bar too.
 */
type Counts = { pages?: number; words?: number; characters?: number; charactersWithSpaces?: number; paragraphs?: number; lines?: number; includeTextBoxes?: boolean }
const ROWS = ['pages', 'words', 'characters', 'charactersWithSpaces', 'paragraphs', 'lines'] as const

export function WordCount() {
  const { query, run, t } = useKitEditor()
  const [counts, setCounts] = useState<Counts | null>(null)
  useEffect(() => {
    let stale = false
    void query<Counts>('file.wordCount').then((answer) => {
      if (!stale) setCounts(answer ?? {})
    })
    return () => {
      stale = true
    }
  }, [query])
  const include = async (includeTextBoxes: boolean) => {
    // Run, not asked: the status bar's words follow.
    if ((await run('file.wordCount', { includeTextBoxes })) == null) return
    setCounts((await query<Counts>('file.wordCount')) ?? {})
  }
  return (
    <DialogShell title={t('wordCountTitle')} testId="doc-word-count" onOk={() => true}>
      <table className="doc-dialog-table">
        <tbody>
          {ROWS.map((row) => (
            <tr key={row}>
              <th scope="row">{t(`count.${row}`)}</th>
              <td data-testid={`doc-word-count-${row}`}>{counts?.[row] ?? '…'}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <Checkbox label={t('countTextBoxes')} checked={counts?.includeTextBoxes === true} onChange={(value) => void include(value)} testId="doc-word-count-text-boxes" />
    </DialogShell>
  )
}
