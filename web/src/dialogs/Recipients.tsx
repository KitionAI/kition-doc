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

/**
 * The recipients of a mail merge (Mailings › Select Recipients, Edit Recipient List): a table as text, its first
 * line the fields' names, typed or pasted here or read from a file the person chooses. It starts from the list there
 * is. OK runs one `mailMerge.recipients`.
 */
export function Recipients() {
  const { run, t, enabled } = useKitEditor()
  const picker = useHostPick()
  // Without a list there is none to read.
  const [listed] = useState(() => enabled('mailMerge.editRecipients'))
  const [text, setText] = useState<string | null>(listed ? null : '')
  const choose = async () => {
    const file = await picker.pick('recipients', LISTS)
    if (file) setText(new TextDecoder().decode(file.bytes).replace(/^\uFEFF/, ''))
  }
  const ok = async () => {
    const answer = await run('mailMerge.recipients', { csv: text ?? '' })
    if (answer == null) return false
    toast('success', t('recipientsRead', { count: (JSON.parse(answer) as { records?: number }).records ?? 0 }))
    return true
  }
  return (
    <DialogShell title={t('recipientsTitle')} testId="doc-recipients" onOk={ok} okDisabled={!text?.trim()} wide>
      <p>{t('recipientsHint')}</p>
      {listed ? <Present onList={(now) => setText((was) => was ?? now)} /> : null}
      {text == null ? null : <textarea className="kui-field doc-recipients" value={text} rows={8} spellCheck={false} placeholder={t('recipientsExample')} aria-label={t('recipientsTitle')} onChange={(event) => setText(event.target.value)} data-first data-testid="doc-recipients-text" />}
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
