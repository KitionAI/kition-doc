import { useEffect, useState } from 'react'
import { Button, toast, useEngineQuery, useHostPick, useKitEditor } from '@kition/base/editor'
import { DialogShell } from './Shell'

const LISTS = ['csv', 'tsv', 'txt']

/** A list as the text of its table: a line for each row, commas between the cells. */
export const csvOf = (rows: readonly (readonly string[])[]) => rows.map((row) => row.map((cell) => (/[",;\t\r\n]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell)).join(',')).join('\n')

/** Hands over the list there is, once, as text. */
function Present({ onList }: { onList: (text: string) => void }) {
  const list = useEngineQuery<{ headers?: string[]; rows?: string[][] }>('mailMerge.editRecipients')
  useEffect(() => {
    if (list) onList(list.headers?.length ? csvOf([list.headers, ...(list.rows ?? [])]) : '')
    // eslint-disable-next-line react-hooks/exhaustive-deps -- per list
  }, [list])
  return null
}

/** Has the engine read a file's list as the recipients: its answer, or null when it could not (the person was told). */
export type ReadRecipients = (file: ArrayBuffer) => Promise<string | null>

/**
 * The recipients of a mail merge (Mailings › Select Recipients, Edit Recipient List): a table as text, its first
 * line the fields' names, typed or pasted here or read from a file the person chooses. It starts from the list there
 * is. OK runs one `mailMerge.recipients`; the engine reads the file (`read`), which knows the ways a text is written.
 */
export function Recipients({ read }: { read: ReadRecipients }) {
  const { run, t, enabled } = useKitEditor()
  const picker = useHostPick()
  // Without a list there is none to read.
  const [listed] = useState(() => enabled('mailMerge.editRecipients'))
  const [text, setText] = useState<string | null>(listed ? null : '')
  const [file, setFile] = useState<{ name: string; bytes: ArrayBuffer } | null>(null)
  const choose = async () => {
    const chosen = await picker.pick('recipients', LISTS)
    if (chosen) setFile({ name: chosen.name, bytes: chosen.bytes })
  }
  const ok = async () => {
    // A copy: what the engine takes is gone here, and a list it refuses leaves the window open.
    const answer = file ? await read(file.bytes.slice(0)) : await run('mailMerge.recipients', { csv: text ?? '' })
    if (answer == null) return false
    toast('success', t('recipientsRead', { count: (JSON.parse(answer) as { records?: number }).records ?? 0 }))
    return true
  }
  return (
    <DialogShell title={t('recipientsTitle')} testId="doc-recipients" onOk={ok} okDisabled={!file && !text?.trim()} wide>
      <p>{t('recipientsHint')}</p>
      {listed ? <Present onList={(now) => setText((was) => was ?? now)} /> : null}
      {file ? (
        <div data-testid="doc-recipients-chosen">
          <p>{t('recipientsChosen', { name: file.name })}</p>
          <Button variant="secondary" onClick={() => setFile(null)} data-testid="doc-recipients-write">
            {t('recipientsWrite')}
          </Button>
        </div>
      ) : text == null ? null : <textarea className="kui-field doc-recipients" value={text} rows={8} spellCheck={false} placeholder={t('recipientsExample')} aria-label={t('recipientsTitle')} onChange={(event) => setText(event.target.value)} data-first data-testid="doc-recipients-text" />}
      {picker.can ? (
        <div>
          <Button variant="secondary" onClick={() => void choose()} data-testid="doc-recipients-file">
            {t('recipientsFile')}
          </Button>
        </div>
      ) : null}
    </DialogShell>
  )
}
