/**
 * The colour menus' content (Home › Font Color, Text Highlight Color, Shading; Table Design ›
 * Shading; the floating toolbar's): Tessera's `ColorMenu` inside the ribbon's (or the bar's) menu.
 * Font Color and the shadings: the row that sets no colour, the theme and standard colours under
 * their headings, a colour typed as `#RGB` or `#RRGGBB`, and the system's colour
 * well (More Colors). Text Highlight Color: the fifteen highlight colours of a document's
 * `w:highlight` and No Color; a highlight is one of those, so there is no typed colour. Each choice
 * is one command; no swatch is marked.
 */
import { toast, useKitEditor } from '@kition/base/editor'
import { ColorMenu } from '@kition/tessera/ui'
import type { StoredColor } from './doc'

/** A colour for the engine's commands: `RRGGBB` in capitals. */
export const hex = (color: string) => color.replace(/^#/, '').toUpperCase()

/** The highlight colours (`w:highlight`'s names) and how they are drawn. */
export const HIGHLIGHTS: Array<[string, string]> = [
  ['yellow', '#FFFF00'],
  ['brightGreen', '#00FF00'],
  ['turquoise', '#00FFFF'],
  ['pink', '#FF00FF'],
  ['blue', '#0000FF'],
  ['red', '#FF0000'],
  ['darkBlue', '#000080'],
  ['teal', '#008080'],
  ['green', '#008000'],
  ['violet', '#800080'],
  ['darkRed', '#800000'],
  ['darkYellow', '#808000'],
  ['gray50', '#808080'],
  ['gray25', '#C0C0C0'],
  ['black', '#000000'],
]

/** No swatch is marked as chosen: the menus pick a colour to apply. */
const noSwatchMarked = () => false

/** A picked colour as the shared colour the engine stores: `{ rgb: '#RRGGBB' }`. */
export const rgbColor = (color: string): StoredColor => ({ rgb: `#${hex(color)}` })

/**
 * A colour menu running `command` with `{ color: { rgb: '#RRGGBB' } }`; its first row
 * (`noneLabel`, test id `noneTestId`) runs it with `noneColor` (Automatic, No Color).
 */
export function ColorChoices({ command, noneColor, noneLabel, noneTestId, testId }: { command: string; noneColor: StoredColor | null; noneLabel: string; noneTestId?: string; testId?: string }) {
  const { run, t } = useKitEditor()
  return (
    <ColorMenu
      selected={noSwatchMarked}
      more="native"
      none={{ label: noneLabel, onPick: () => void run(command, { color: noneColor }), testId: noneTestId }}
      labels={{ theme: t('colorTheme'), standard: t('colorStandard'), more: t('colorMore'), hex: t('colorHex'), apply: t('colorApply') }}
      onBadHex={() => toast('error', t('colorBad'))}
      onPick={(color) => void run(command, { color: rgbColor(color) })}
      testId={testId}
    />
  )
}

/** Text Highlight Color's menu: the highlight colours, each picking its name, and No Color. */
export function HighlightChoices({ noneTestId, testId }: { noneTestId?: string; testId?: string }) {
  const { run, phrase: p } = useKitEditor()
  return (
    <ColorMenu
      selected={noSwatchMarked}
      theme={HIGHLIGHTS.map(([name, color]) => ({ color, value: name }))}
      standard={null}
      oneGrid
      hex={false}
      more={false}
      none={{ label: p('No Color'), onPick: () => void run('format.highlight', { color: 'none' }), testId: noneTestId }}
      onPick={(name) => void run('format.highlight', { color: name })}
      testId={testId}
    />
  )
}
