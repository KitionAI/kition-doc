import { useCallback, useEffect, useState } from 'react'
import { useKitEditor, useReadOnly } from '@kition/sdk/editor'
import { ComboInput, type ComboInputOption } from '@kition/tessera/ui'
import type { FontEntry, FormatState } from './doc'
import { focusText } from './focus'

const GROUPS: Array<FontEntry['group']> = ['document', 'chinese', 'western', 'available']

/** The width of Tessera's ComboInput arrow, added to the typed field's width. */
const ARROW = 16

/**
 * Home › Font › Font: a box that takes a typed name, Enter applying it, and a list of the
 * document's fonts, the common Chinese fonts (宋体, 黑体, 楷体, 仿宋, 微软雅黑, 等线, 新宋体), the common Western
 * ones and the families the engine has faces for (`font.list`, asked again each time the list is
 * opened). On Chinese text the box shows the East Asian font. A font with no face of its name says
 * beside it which family draws it here (the box and each row of the list): nothing pretends a face
 * is there. A choice is one `format.fontName` (a Chinese font sets the Chinese text's font too);
 * the keyboard goes back to the text. Tessera's `ComboInput` with `keepFocus`: the arrow and the
 * list leave the caret in the document; with `listKeys`, Down, Up, PageDown and PageUp pressed in
 * the text move through the open list and Enter applies the row moved to, while letters still type
 * into the text.
 */
export function FontBox({ format, testId = 'doc-font', width = 104 }: { format: FormatState; testId?: string; width?: number }) {
  const { run, enabled, query, phrase: p, t } = useKitEditor()
  const readOnly = useReadOnly()
  // Something is typed in the box: the face note beside it waits until it is applied or dropped.
  const [typing, setTyping] = useState(false)
  const [fonts, setFonts] = useState<FontEntry[] | null>(null)
  const disabled = readOnly || !enabled('format.fontName')
  const current = (format.eastAsian ? format.fontEa : format.font) ?? ''
  const ask = useCallback(() => {
    void query<{ fonts?: FontEntry[] }>('font.list').then((answer) => setFonts(answer?.fonts ?? []))
  }, [query])
  useEffect(ask, [ask])
  const apply = (name: string) => {
    setTyping(false)
    const clean = name.trim()
    if (!clean) return
    void run('format.fontName', { name: clean }).finally(() => focusText())
  }
  const options: ComboInputOption[] = []
  const groupTestIds: Record<string, string> = {}
  for (const group of GROUPS) {
    const heading = t(`fontGroup.${group}`)
    groupTestIds[heading] = `doc-font-group-${group}`
    for (const font of (fonts ?? []).filter((entry) => entry.group === group)) {
      options.push({
        value: font.name,
        group: heading,
        label: (
          <span className="doc-font-row" title={font.shown ? t('fontShownAs', { name: font.shown }) : font.name}>
            <span>{font.name}</span>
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
      // The document's fonts change with it: the list is asked again as it opens (the arrow, or Down/Up in the box).
      onPointerDown={(event) => {
        if (event.target instanceof Element && event.target.closest('.kui-combo-input-arrow')) ask()
      }}
      onKeyDown={(event) => {
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') ask()
      }}
      onInput={() => setTyping(true)}
      onBlur={() => setTyping(false)}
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
        onDone={() => {
          setTyping(false)
          focusText()
        }}
        testId={testId}
      />
      {format.fontShown && !typing ? (
        <span className="doc-font-shown" title={t('fontShownAs', { name: format.fontShown })} data-testid={`${testId}-shown`}>
          {t('fontShownShort', { name: format.fontShown })}
        </span>
      ) : null}
    </span>
  )
}
