import { useState } from 'react'
import { Select, TextInput, useKitEditor } from '@kition/base/editor'
import { DialogShell, Row } from './Shell'

/** The fields offered by name: a code, and the key of what it shows. */
const FIELDS = { PAGE: 'choice.fieldPage', NUMPAGES: 'choice.fieldPages', DATE: 'choice.fieldDate', TIME: 'choice.fieldTime', TITLE: 'choice.fieldTitle', AUTHOR: 'choice.fieldAuthor', NUMWORDS: 'choice.fieldWords' } as const
/** The choice that has the person write the code. */
const WRITTEN = 'written'

/** Insert › Quick Parts › Field: one of the usual fields, or a field code the person writes. OK runs one `field.insert`. */
export function FieldCode() {
  const { run, t, phrase } = useKitEditor()
  const [chosen, setChosen] = useState('')
  const [written, setWritten] = useState('')
  const code = chosen === WRITTEN ? written.trim() : chosen
  return (
    <DialogShell title={phrase('Field')} testId="doc-field" onOk={async () => (await run('field.insert', { code })) != null} okDisabled={!code}>
      <Row label={t('field.field')}>
        <Select id="param-code" value={chosen} onChange={(event) => setChosen(event.target.value)} data-first data-testid="doc-field-kind">
          <option value="">{t('choice.choose')}</option>
          {Object.entries(FIELDS).map(([value, name]) => (
            <option key={value} value={value}>
              {t(name)}
            </option>
          ))}
          <option value={WRITTEN}>{t('fieldWritten')}</option>
        </Select>
      </Row>
      {chosen === WRITTEN ? (
        <Row label={t('fieldCode')}>
          <TextInput value={written} placeholder={'STYLEREF "Heading 1"'} onChange={(event) => setWritten(event.target.value)} spellCheck={false} data-testid="doc-field-code" />
        </Row>
      ) : null}
    </DialogShell>
  )
}
