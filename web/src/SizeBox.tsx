import { toast, useKitEditor, useReadOnly } from '@kition/base/editor'
import { ComboInput, type ComboInputOption } from '@kition/tessera/ui'
import { SIZES } from './doc'
import { CHINESE_SIZES, sizeLabel, sizeOf } from './fontSizes'
import { focusText } from './focus'

/**
 * Home › Font › Font Size: a box that takes any size typed in points (13, 10.5) or as a Chinese
 * size (小四), Enter applying it (anything else is refused with a message and the box goes back), and
 * a list of the Chinese sizes (初号 to 八号, each with its points) and then the points. In a Chinese
 * interface a size that is a Chinese size shows by its name (12 as 小四), and that row is the checked
 * one. Each choice is one `format.fontSize`; the keyboard goes back to the text. Tessera's
 * `ComboInput` with `keepFocus`: the arrow and the list leave the caret in the document; with
 * `listKeys`, Down, Up, PageDown and PageUp pressed in the text move through the open list and
 * Enter applies the row moved to.
 */
export function SizeBox({ size, chinese, testId = 'doc-size' }: { size: number | null; chinese: boolean; testId?: string }) {
  const { run, enabled, phrase: p, t } = useKitEditor()
  const readOnly = useReadOnly()
  const disabled = readOnly || !enabled('format.fontSize')
  const enter = (text: string) => {
    const points = sizeOf(text)
    if (points == null) {
      if (text.trim()) toast('error', t('fontSizeBad'))
      return
    }
    void run('format.fontSize', { fontSize: points }).finally(() => focusText())
  }
  // A row's value is the name the box shows for it, so the row equal to the box is the checked one.
  const options: ComboInputOption[] = [
    ...CHINESE_SIZES.map(([name, points]) => ({
      value: name,
      label: (
        <span className="doc-font-row">
          <span>{name}</span>
          <span className="doc-font-note">{points}</span>
        </span>
      ),
      testId: `doc-size-item-${name}`,
    })),
    ...SIZES.map((points) => ({ value: String(points), testId: `doc-size-item-${points}` })),
  ]
  return (
    <ComboInput
      value={sizeLabel(size, chinese)}
      options={options}
      label={p('Font Size')}
      arrowLabel={t('fontSizeList')}
      width={56}
      keepFocus
      listKeys
      disabled={disabled}
      className="doc-size-combo"
      onCommit={enter}
      onDone={() => focusText()}
      testId={testId}
    />
  )
}
