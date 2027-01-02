import { TextAlignCenterIcon as AlignCenter, Grid2x2Icon as Grid2x2, PaintBucketIcon as PaintBucket } from '@kition/tessera/icons/react'
import { CommandItem, RibbonGroup, RibbonMenu, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { ColorChoices } from '../ColorMenus'
import type { StyleEntry } from '../doc'
import { ChoiceMenu } from './ChoiceMenu'

/**
 * Table Design's Table Styles, Shading and Borders, and Table Layout's cell Alignment, as menus: run without a
 * choice they changed nothing a person sees. Table Styles are the document's, the table's marked; Shading and Borders are the menus Home's paragraph
 * ones are, for the selected cells (the table's with the caret in it); Alignment is the nine places
 * of the cell.
 */
export const TABLE_DESIGN_OWN = ['table.style', 'table.shading', 'table.borders']
export const TABLE_LAYOUT_OWN = ['table.cellAlign']

const BORDERS = ['all', 'outside', 'inside', 'none', 'top', 'bottom', 'left', 'right'] as const
const ALIGNS = ['topLeft', 'top', 'topRight', 'left', 'center', 'right', 'bottomLeft', 'bottom', 'bottomRight'] as const

/** The document's table styles, asked for when the menu opens. */
function TableStyles() {
  const { phrase: p } = useKitEditor()
  const styles = useEngineQuery<StyleEntry[]>('style.list')
  const now = useEngineQuery<{ style?: string }>('table.properties')?.style
  return (styles ?? []).filter(({ kind }) => kind === 'table').map(({ id, name }) => <CommandItem key={id} command="table.style" params={{ style: id }} label={p(name)} checked={id === now} />)
}

export function TableDesignGroups() {
  const { enabled, t, phrase: p } = useKitEditor()
  return (
    <RibbonGroup label={p('Borders')} icon={Grid2x2}>
      <ChoiceMenu command="table.style" testId="doc-table-style">
        <TableStyles />
      </ChoiceMenu>
      <RibbonMenu icon={PaintBucket} label={p('Shading')} disabled={!enabled('table.shading')} testId="doc-table-shading">
        <ColorChoices command="table.shading" noneColor={null} noneLabel={p('No Color')} testId="doc-table-shading-colors" />
      </RibbonMenu>
      <RibbonMenu icon={Grid2x2} label={p('Borders')} disabled={!enabled('table.borders')} testId="doc-table-borders">
        {BORDERS.map((kind) => (
          <CommandItem key={kind} command="table.borders" params={{ kind }} label={t(`menuBorders.${kind}`)} />
        ))}
      </RibbonMenu>
    </RibbonGroup>
  )
}

export function TableLayoutGroups() {
  const { enabled, t, phrase: p } = useKitEditor()
  return (
    <RibbonGroup label={p('Alignment')} icon={AlignCenter}>
      <RibbonMenu icon={AlignCenter} label={p('Alignment')} disabled={!enabled('table.cellAlign')} testId="doc-table-cell-align">
        {ALIGNS.map((value) => (
          <CommandItem key={value} command="table.cellAlign" params={{ value }} label={t(`menuAlign.${value}`)} />
        ))}
      </RibbonMenu>
    </RibbonGroup>
  )
}
