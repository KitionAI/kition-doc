import { useState } from 'react'
import { Select, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { savedParts, type PartName } from '../ribbon/savedParts'
import { DialogShell, Row } from './Shell'

/** Quick Parts › Delete a Saved Part: one of the parts saved with the document. OK runs one `quickPart.insert` that deletes it. */
export function DeletePart() {
  const { run, t } = useKitEditor()
  const parts = savedParts(useEngineQuery<{ parts?: string[]; sharedNames?: PartName[] }>('quickPart.insert'))
  const [chosen, setChosen] = useState(0)
  const part = parts[chosen]
  const ok = async () => {
    if (!part) return false
    const { name, ...place } = part
    return (await run('quickPart.insert', { delete: name, ...place })) != null
  }
  return (
    <DialogShell title={t('deletePartTitle')} testId="doc-delete-part" onOk={ok} okDisabled={!part}>
      <Row label={t('field.partName')}>
        <Select value={String(chosen)} onChange={(event) => setChosen(Number(event.target.value))} data-testid="doc-delete-part-name">
          {parts.map(({ name, category }, index) => (
            <option key={index} value={index}>
              {category ? `${name} (${category})` : name}
            </option>
          ))}
        </Select>
      </Row>
    </DialogShell>
  )
}
