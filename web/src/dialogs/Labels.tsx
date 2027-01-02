import { useState } from 'react'
import { Select, TextInput, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row, numberOf } from './Shell'

/**
 * Mailings › Labels: a label for each recipient of the list, where there is one (`recipients`: how many), or the same
 * text on every label; and how many rows and columns a sheet has. OK runs one `mailMerge.labels`.
 */
export function Labels({ recipients }: { recipients: number }) {
  const { run, t, phrase } = useKitEditor()
  const [each, setEach] = useState(recipients > 0)
  const [text, setText] = useState('')
  const [rows, setRows] = useState('10')
  const [columns, setColumns] = useState('3')
  const [down, across] = [numberOf(rows), numberOf(columns)]
  const ok = async () => (await run('mailMerge.labels', { ...(each ? { fromRecipients: true } : { text: text.trim() }), rows: down, columns: across })) != null
  return (
    <DialogShell title={phrase('Labels')} testId="doc-labels" onOk={ok} okDisabled={down == null || across == null || (!each && !text.trim())}>
      {recipients > 0 ? (
        <Row label={t('labelsOn')}>
          <Select value={each ? 'recipients' : 'text'} onChange={(event) => setEach(event.target.value === 'recipients')} data-testid="doc-labels-on">
            <option value="recipients">{t('labelsEach', { count: recipients })}</option>
            <option value="text">{t('labelsSame')}</option>
          </Select>
        </Row>
      ) : null}
      {each ? null : (
        <Row label={t('field.labelText')}>
          <textarea className="kui-field" rows={4} value={text} onChange={(event) => setText(event.target.value)} data-first data-testid="doc-labels-text" />
        </Row>
      )}
      <Row label={t('field.labelRows')}>
        <TextInput type="number" min={1} max={40} value={rows} onChange={(event) => setRows(event.target.value)} data-testid="doc-labels-rows" />
      </Row>
      <Row label={t('field.labelColumns')}>
        <TextInput type="number" min={1} max={10} value={columns} onChange={(event) => setColumns(event.target.value)} data-testid="doc-labels-columns" />
      </Row>
    </DialogShell>
  )
}
