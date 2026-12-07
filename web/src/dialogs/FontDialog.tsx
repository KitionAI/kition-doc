import { useEffect, useMemo, useState } from 'react'
import { Checkbox, Select, TextInput, toast, useKitEditor } from '@kition/sdk/editor'
import { ColorMenu, ComboInput, MenuButton, SwatchButton } from '@kition/tessera/ui'
import { hex, rgbColor } from '../ColorMenus'
import { SIZES, type FormatState, type FormatStateAnswer } from '../doc'
import { useFontList } from '../fontList'
import { CHINESE_SIZES, sizeOf } from '../fontSizes'
import { DialogShell, Row, numberOf } from './Shell'

/**
 * Font (Cmd+D; Home › Font's launcher): the Chinese and the Western font, the style, the size (a
 * Chinese size name or points, chosen or typed), the colour, the underline, strikethrough,
 * superscript and subscript, and the spacing between characters, over a line of preview. It starts
 * from the selection's formatting; OK runs one `format.set` with only what was changed (one undo
 * step); a field left as it was keeps each character's own value.
 */
const UNDERLINES = ['none', 'single', 'double', 'thick', 'dotted', 'dashed', 'wavy', 'words'] as const
/** The stored `underlineStyle` of each underline other than none and single: its own word. */
const UNDERLINE_STYLES: Record<string, string | undefined> = { double: 'double', thick: 'thick', dotted: 'dotted', dashed: 'dashed', wavy: 'wavy', words: 'words' }
const STYLES = ['regular', 'italic', 'bold', 'boldItalic'] as const
type Style = (typeof STYLES)[number]

const styleOf = (format: FormatState): Style => (format.bold && format.italic ? 'boldItalic' : format.bold ? 'bold' : format.italic ? 'italic' : 'regular')

/** The Size field's list: the Chinese size names, then the points. */
const SIZE_NAMES = [...CHINESE_SIZES.map(([name]) => name), ...SIZES.map(String)]

type Fields = { eastAsia: string; font: string; style: Style; size: string; color: string; underline: string; strike: boolean; superscript: boolean; subscript: boolean; spacing: string }

export function FontDialog() {
  const { run, query, t } = useKitEditor()
  const [start, setStart] = useState<Fields | null>(null)
  const [fields, setFields] = useState<Fields | null>(null)
  // The names the two font fields offer: the Font box's list (`font.list`), East Asian ones for the Chinese font.
  const { fonts, load } = useFontList()
  useEffect(load, [load])
  useEffect(() => {
    let stale = false
    void query<FormatStateAnswer>('format.state').then((answer) => {
      if (stale) return
      const format = answer?.effective
      const now: Fields = {
        eastAsia: '',
        font: format?.fontFamily ?? '',
        style: styleOf(format ?? {}),
        size: format?.fontSize != null ? String(format.fontSize) : '',
        color: format?.colorShown ?? '',
        underline: format?.underline ? (UNDERLINES.find((word) => word === format.underlineStyle) ?? 'single') : 'none',
        strike: format?.strikethrough === 'single',
        superscript: format?.superscript === true,
        subscript: format?.subscript === true,
        spacing: '',
      }
      setStart(now)
      setFields(now)
    })
    return () => {
      stale = true
    }
  }, [query])
  const eastAsian = useMemo(() => fonts.filter((font) => font.eastAsian).map((font) => font.name), [fonts])
  const western = useMemo(() => fonts.filter((font) => !font.eastAsian).map((font) => font.name), [fonts])
  const set = <K extends keyof Fields>(key: K, value: Fields[K]) => setFields((was) => (was ? { ...was, [key]: value } : was))
  const size = fields ? sizeOf(fields.size) : null
  const badSize = fields != null && fields.size.trim() !== '' && size == null

  const ok = async () => {
    if (!fields || !start) return false
    const props: Record<string, unknown> = {}
    if (fields.eastAsia.trim()) props.fontFamilyEastAsian = fields.eastAsia.trim()
    if (fields.font.trim() && fields.font !== start.font) props.fontFamily = fields.font.trim()
    if (fields.style !== start.style) {
      props.bold = fields.style === 'bold' || fields.style === 'boldItalic'
      props.italic = fields.style === 'italic' || fields.style === 'boldItalic'
    }
    if (size != null && fields.size !== start.size) props.fontSize = size
    if (fields.color && fields.color !== start.color) props.color = fields.color === 'auto' ? { auto: true } : rgbColor(fields.color)
    // The shared run marks' names and values: an underline and its style, a strike word, a baseline shift.
    if (fields.underline !== start.underline) {
      props.underline = fields.underline !== 'none'
      const style = UNDERLINE_STYLES[fields.underline]
      if (style) props.underlineStyle = style
    }
    if (fields.strike !== start.strike) props.strikethrough = fields.strike ? 'single' : 'none'
    if (fields.superscript !== start.superscript || fields.subscript !== start.subscript) props.baseline = fields.superscript ? 0.3 : fields.subscript ? -0.25 : 0
    const spacing = numberOf(fields.spacing)
    if (spacing != null) props.spacing = Math.max(-100, Math.min(100, spacing))
    if (!Object.keys(props).length) return true
    return (await run('format.set', { props })) != null
  }

  const preview = fields
    ? {
        fontFamily: [fields.font, fields.eastAsia].filter(Boolean).map((name) => `"${name}"`).join(', ') || undefined,
        fontSize: `${Math.min(48, (size ?? 12) * (4 / 3))}px`,
        fontWeight: fields.style === 'bold' || fields.style === 'boldItalic' ? 700 : 400,
        fontStyle: fields.style === 'italic' || fields.style === 'boldItalic' ? 'italic' : 'normal',
        textDecoration: [fields.underline !== 'none' ? 'underline' : '', fields.strike ? 'line-through' : ''].filter(Boolean).join(' ') || 'none',
        color: fields.color && fields.color !== 'auto' ? `#${fields.color}` : undefined,
        letterSpacing: numberOf(fields.spacing) != null ? `${numberOf(fields.spacing)}pt` : undefined,
      }
    : {}

  return (
    <DialogShell title={t('fontTitle')} testId="doc-font-dialog" onOk={ok} okDisabled={!fields || badSize} wide>
      {fields ? (
        <>
          <div className="doc-dialog-columns">
            <Row label={t('fontEastAsia')}>
              <NameField label={t('fontEastAsia')} value={fields.eastAsia} options={eastAsian} placeholder={t('fontUnchanged')} onChange={(text) => set('eastAsia', text)} testId="doc-font-dialog-ea" />
            </Row>
            <Row label={t('fontWestern')}>
              <NameField label={t('fontWestern')} value={fields.font} options={western} placeholder={t('fontUnchanged')} onChange={(text) => set('font', text)} testId="doc-font-dialog-font" />
            </Row>
          </div>
          <div className="doc-dialog-columns">
            <Row label={t('fontStyle')}>
              <Select value={fields.style} onChange={(event) => set('style', event.target.value as Style)} data-testid="doc-font-dialog-style">
                {STYLES.map((style) => (
                  <option key={style} value={style}>
                    {t(`fontStyle.${style}`)}
                  </option>
                ))}
              </Select>
            </Row>
            <Row label={t('fontSize')}>
              <NameField label={t('fontSize')} value={fields.size} options={SIZE_NAMES} invalid={badSize} onChange={(text) => set('size', text)} testId="doc-font-dialog-size" />
            </Row>
          </div>
          <div className="doc-dialog-columns">
            <div className="doc-dialog-row">
              <span>{t('fontColor')}</span>
              <ColorSwatch value={fields.color} onChange={(color) => set('color', color)} testId="doc-font-dialog-color" />
            </div>
            <Row label={t('fontUnderline')}>
              <Select value={fields.underline} onChange={(event) => set('underline', event.target.value)} data-testid="doc-font-dialog-underline">
                {UNDERLINES.map((kind) => (
                  <option key={kind} value={kind}>
                    {t(`underline.${kind}`)}
                  </option>
                ))}
              </Select>
            </Row>
          </div>
          <div className="doc-dialog-checks">
            <Checkbox label={t('fontStrike')} checked={fields.strike} onChange={(checked) => set('strike', checked)} testId="doc-font-dialog-strike" />
            <Checkbox label={t('fontSuperscript')} checked={fields.superscript} onChange={(checked) => setFields((was) => (was ? { ...was, superscript: checked, subscript: checked ? false : was.subscript } : was))} testId="doc-font-dialog-superscript" />
            <Checkbox label={t('fontSubscript')} checked={fields.subscript} onChange={(checked) => setFields((was) => (was ? { ...was, subscript: checked, superscript: checked ? false : was.superscript } : was))} testId="doc-font-dialog-subscript" />
          </div>
          <Row label={t('fontSpacing')}>
            <TextInput inputMode="decimal" value={fields.spacing} placeholder={t('fontUnchanged')} onChange={(event) => set('spacing', event.target.value)} data-testid="doc-font-dialog-spacing" />
          </Row>
          <div className="doc-dialog-preview" aria-label={t('fontPreview')} data-testid="doc-font-dialog-preview">
            <span style={preview}>{t('fontPreviewText')}</span>
          </div>
        </>
      ) : null}
    </DialogShell>
  )
}


/**
 * The dialog's font colour: a swatch with the colour's name (`RRGGBB`, Automatic, or unchanged when
 * the selection's colours differ) whose menu has Automatic, the theme and standard colours and a
 * colour typed as `#RGB` or `#RRGGBB` (Tessera's `ColorMenu` in a `MenuButton`, drawn over the
 * dialog); a choice closes it and the keyboard goes back to the swatch, Escape closes the menu only.
 */
function ColorSwatch({ value, onChange, testId }: { value: string; onChange: (color: string) => void; testId: string }) {
  const { t } = useKitEditor()
  const color = value && value !== 'auto' ? `#${value}` : null
  return (
    <MenuButton
      label={t('fontColor')}
      menuTestId={`${testId}-popup`}
      trigger={({ open, toggle }) => (
        <SwatchButton
          color={color}
          label={color ?? (value === 'auto' ? t('fontColorAuto') : t('fontUnchanged'))}
          size="sm"
          className="doc-dialog-color"
          aria-label={t('fontColor')}
          aria-expanded={open}
          onClick={toggle}
          data-testid={testId}
        />
      )}
    >
      <ColorMenu
        selected={() => false}
        more={false}
        none={{ label: t('fontColorAuto'), onPick: () => onChange('auto') }}
        labels={{ theme: t('colorTheme'), standard: t('colorStandard'), hex: t('colorHex'), apply: t('colorApply') }}
        onBadHex={() => toast('error', t('colorBad'))}
        onPick={(picked) => onChange(hex(picked))}
        testId={`${testId}-menu`}
      />
    </MenuButton>
  )
}

/**
 * A font name or size, typed or picked from the list under it (Tessera's `ComboInput` with
 * `formKeys`): typing narrows the list; Enter with no row moved to keeps what is typed and presses
 * the dialog's OK, Escape with the list closed is its Cancel, as a native field's are.
 * The field follows every keystroke (the preview, the size check): ComboInput reports only a commit,
 * so the box's input events are read here as they bubble.
 */
function NameField({ label, value, options, placeholder, invalid, onChange, testId }: { label: string; value: string; options: readonly string[]; placeholder?: string; invalid?: boolean; onChange: (text: string) => void; testId: string }) {
  return (
    <span
      className="doc-dialog-combo"
      data-invalid={invalid || undefined}
      onInput={(event) => {
        if (event.target instanceof HTMLInputElement) onChange(event.target.value)
      }}
    >
      <ComboInput label={label} value={value} options={options} placeholder={placeholder} onCommit={onChange} filter formKeys size="sm" testId={testId} />
    </span>
  )
}
