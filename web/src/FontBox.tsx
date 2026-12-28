import { useKitEditor, useReadOnly } from '@kition/base/editor'
import { ComboInput, type ComboInputOption } from '@kition/tessera/ui'
import type { FontEntry, FormatState } from './doc'
import { useFontList } from './fontList'
import { focusText } from './focus'

const GROUPS: Array<FontEntry['group']> = ['document', 'chinese', 'western', 'available']

/** The width of Tessera's ComboInput arrow, added to the typed field's width. */
const ARROW = 16

/**
 * Home › Font › Font: a box that takes a typed name, Enter applying it, and a list of the
 * document's fonts, the common Chinese fonts (宋体, 黑体, 楷体, 仿宋, 微软雅黑, 等线, 新宋体), the common Western
 * ones and the families the engine has faces for (`font.list`, shared by all the font pickers). On Chinese text the box shows the East Asian font. The box shows the
 * document's font name alone; a font with no face of its name says which family draws it here in
 * the box's tooltip (and `data-font-shown`), and beside each row of the list: nothing pretends a
 * face is there. A choice is one `format.fontName` (a Chinese font sets the Chinese text's font too);
 * the keyboard goes back to the text. Tessera's `ComboInput` with `keepFocus`: the arrow and the
 * list leave the caret in the document; with `listKeys`, Down, Up, PageDown and PageUp pressed in
 * the text move through the open list and Enter applies the row moved to, while letters still type
 * into the text.
 */
export function FontBox({ format, testId = 'doc-font', width = 104 }: { format: FormatState; testId?: string; width?: number }) {
  const { run, enabled, phrase: p, t } = useKitEditor()
  const readOnly = useReadOnly()
  const { fonts, load } = useFontList()
  const disabled = readOnly || !enabled('format.fontName')
  const current = (format.eastAsian ? format.fontFamilyEastAsian : format.fontFamily) ?? ''
  const apply = (name: string) => {
    const clean = name.trim()
    if (!clean) return
    void run('format.fontName', { fontFamily: clean }).finally(() => focusText())
  }
  const options: ComboInputOption[] = []
  const groupTestIds: Record<string, string> = {}
  for (const group of GROUPS) {
    const heading = t(`fontGroup.${group}`)
    groupTestIds[heading] = `doc-font-group-${group}`
    for (const font of fonts.filter((entry) => entry.group === group)) {
      options.push({
        value: font.name,
        group: heading,
        label: (
          <span className="doc-font-row" title={font.shown ? t('fontShownAs', { name: font.shown }) : font.name}>
            <span>{font.name}</span>
            {font.localName ? <span className="doc-font-note">{font.localName}</span> : null}
            {font.shown ? <span className="doc-font-note">{t('fontShownShort', { name: font.shown })}</span> : null}
          </span>
        ),
        testId: `doc-font-item-${font.name}`,
      })
    }
  }
  return (
    <span
      className="doc-combo"
      // The face that draws the font here, when it is not the font's own: in the tooltip, not beside the name.
      title={format.fontFamilyShown ? t('fontShownWith', { name: format.fontFamilyShown }) : undefined}
      data-font-shown={format.fontFamilyShown || undefined}
      data-testid={`${testId}-box`}
      // The document's fonts change with it: load the current list as it opens (the arrow, or Down/Up in the box).
      onPointerDown={(event) => {
        if (event.target instanceof Element && event.target.closest('.kui-combo-input-arrow')) load()
      }}
      onKeyDown={(event) => {
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') load()
      }}
    >
      <ComboInput
        value={current}
        options={options}
        groupTestIds={groupTestIds}
        label={p('Font')}
        arrowLabel={t('fontList')}
        emptyText="…"
        width={width + ARROW}
        keepFocus
        listKeys
        disabled={disabled}
        className="doc-font-combo"
        onCommit={apply}
        onDone={() => focusText()}
        testId={testId}
      />
    </span>
  )
}
