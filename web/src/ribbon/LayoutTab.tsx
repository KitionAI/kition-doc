import { BringToFrontIcon, Columns2Icon as Columns2, FileDigitIcon as FileDigit, RulerIcon as Ruler, RectangleHorizontalIcon as RectangleHorizontal, ScalingIcon as Scaling, SeparatorHorizontalIcon as SeparatorHorizontal, TextWrapIcon as WrapText } from '@kition/tessera/icons/react'
import { CommandGroupButtons, CommandItem, CommandTab, RibbonGroup, RibbonMenu, RibbonStack, commandIcon, commandsOfGroup, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { ChoiceMenu, Choices } from './ChoiceMenu'
import { Labelled } from './Labelled'

const MARGINS: Array<[string, string]> = [
  ['Narrow', 'narrow'],
  ['Moderate', 'moderate'],
  ['Wide', 'wide'],
  ['Mirrored', 'mirrored'],
  ['Office 2003 Default', 'office2003'],
]

/** The papers with a name of their own (`strings.ts`, `paper.*`), first in the Size gallery. */
const PAPERS = ['letter', 'legal', 'executive'] as const

/** The other papers of the Size gallery: the names `page.size` takes, and what the gallery shows in every language. */
const SIZES: ReadonlyArray<readonly [string, string]> = [
  ['a3', 'A3'],
  ['a4', 'A4'],
  ['a5', 'A5'],
  ['b5Jis', 'B5 (JIS)'],
]

const BREAKS: Array<[string, string]> = [
  ['Page Break', 'page'],
  ['Column Break', 'column'],
  ['Text Wrapping Break', 'textWrapping'],
  ['Next Page', 'nextPage'],
  ['Continuous', 'continuous'],
  ['Even Page', 'evenPage'],
  ['Odd Page', 'oddPage'],
]

/**
 * Arrange's commands not on the ribbon: Selection Pane answers an agent the objects' list (the editor has no pane of
 * it); Move or Resize is what dragging the object and its handles does, Nudge what the arrow keys do.
 */
const ARRANGE_HIDDEN = ['arrange.selectionPane', 'arrange.bounds', 'arrange.nudge']

/**
 * Layout › Arrange: the engine's Arrange commands as buttons while something they act on is
 * selected (a picture, a shape); with nothing to arrange, one Arrange menu of the same commands,
 * greyed, in place of a group of grey buttons.
 */
function ArrangeGroup() {
  const { commands, enabled, phrase: p } = useKitEditor()
  const items = commandsOfGroup(commands.filter((command) => !ARRANGE_HIDDEN.includes(command.id)), 'Layout/Arrange')
  if (items.length === 0) return null
  const arrangeable = items.some((command) => enabled(command.id))
  return (
    <RibbonGroup id="menu:Layout/Arrange" label={p('Arrange')} icon={BringToFrontIcon}>
      {arrangeable ? (
        <CommandGroupButtons path="Layout/Arrange" exclude={ARRANGE_HIDDEN} />
      ) : (
        <Labelled>
          <RibbonMenu icon={BringToFrontIcon} label={p('Arrange')} size="large" testId="doc-arrange">
            {items.map((command) => (
              <CommandItem key={command.id} command={command.id} icon={commandIcon(command)} />
            ))}
          </RibbonMenu>
        </Labelled>
      )}
    </RibbonGroup>
  )
}

const LINE_NUMBERS: Array<[string, string]> = [
  ['none', 'None'],
  ['continuous', 'Continuous'],
  ['restartPage', 'Restart Each Page'],
  ['restartSection', 'Restart Each Section'],
]

/** Where a page's text stands between its margins: the three places, the one of the caret's section marked. Asked for when the menu opens. */
function VerticalAlignments() {
  const { phrase: p } = useKitEditor()
  const now = useEngineQuery<{ verticalAlign?: string }>('page.section')?.verticalAlign
  return <Choices command="page.verticalAlign" param="value" choices={[['top', p('Top')], ['center', p('Center')], ['bottom', p('Bottom')]]} now={now} />
}

export function LayoutTab() {
  const { phrase: p, t } = useKitEditor()
  return (
    <>
      <RibbonGroup label={p('Page Setup')} icon={Ruler}>
        <RibbonMenu icon={Ruler} label={p('Margins')} size="large" testId="doc-margins">
          {/* "Normal" alone is the style's name in the phrase catalogues. */}
          <CommandItem command="page.margins" params={{ preset: 'normal' }} label={t('marginsNormal')} />
          {MARGINS.map(([label, preset]) => (
            <CommandItem key={preset} command="page.margins" params={{ preset }} label={p(label)} />
          ))}
        </RibbonMenu>
        <RibbonMenu icon={RectangleHorizontal} label={p('Orientation')} size="large" testId="doc-orientation">
          <CommandItem command="page.orientation" params={{ value: 'portrait' }} label={p('Portrait')} />
          <CommandItem command="page.orientation" params={{ value: 'landscape' }} label={p('Landscape')} />
        </RibbonMenu>
        <RibbonMenu icon={Scaling} label={p('Size')} size="large" testId="doc-page-size">
          {PAPERS.map((name) => (
            <CommandItem key={name} command="page.size" params={{ name }} label={t(`paper.${name}`)} />
          ))}
          {SIZES.map(([name, label]) => (
            <CommandItem key={name} command="page.size" params={{ name }} label={label} />
          ))}
        </RibbonMenu>
        <RibbonMenu icon={Columns2} label={p('Columns')} size="large" testId="doc-columns">
          <CommandItem command="page.columns" params={{ count: 1 }} label={p('One')} />
          <CommandItem command="page.columns" params={{ count: 2 }} label={p('Two')} />
          <CommandItem command="page.columns" params={{ count: 3 }} label={p('Three')} />
          <CommandItem command="page.columns" params={{ preset: 'left' }} label={p('Left')} />
          <CommandItem command="page.columns" params={{ preset: 'right' }} label={p('Right')} />
        </RibbonMenu>
        <RibbonStack>
          <RibbonMenu icon={SeparatorHorizontal} label={p('Breaks')} testId="doc-breaks">
            {BREAKS.map(([label, kind]) => (
              <CommandItem key={kind} command="page.break" params={{ kind }} label={p(label)} />
            ))}
          </RibbonMenu>
          <RibbonMenu icon={FileDigit} label={p('Line Numbers')} testId="doc-line-numbers">
            <Choices command="page.lineNumbers" param="value" choices={LINE_NUMBERS.map(([value, label]) => [value, p(label)])} />
          </RibbonMenu>
          <RibbonMenu icon={WrapText} label={p('Hyphenation')}>
            <CommandItem command="page.hyphenation" params={{ value: true }} label={p('Automatic')} />
            <CommandItem command="page.hyphenation" params={{ value: false }} label={p('None')} />
          </RibbonMenu>
        </RibbonStack>
        <RibbonStack>
          <ChoiceMenu command="page.verticalAlign" testId="doc-vertical-align">
            <VerticalAlignments />
          </ChoiceMenu>
        </RibbonStack>
      </RibbonGroup>
      <CommandTab menu="Layout" exclude={['page.margins', 'page.orientation', 'page.size', 'page.columns', 'page.break', 'page.lineNumbers', 'page.hyphenation', 'page.pageSetup', 'page.section', 'page.verticalAlign', 'text.columnBreak', ...ARRANGE_HIDDEN]} omit={['Arrange']} />
      <ArrangeGroup />
    </>
  )
}
