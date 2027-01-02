import { BookBookmarkIcon as BookMarked, CalendarClockIcon as CalendarClock, FileTextIcon as FileText, FilePlusCornerIcon as FilePlus2, ImageIcon as Image, LinkIcon as Link, MessageSquarePlusIcon as MessageSquarePlus, OmegaIcon as Omega, PanelBottomIcon as PanelBottom, PanelTopIcon as PanelTop, PilcrowIcon as Pilcrow, HashIcon as Hash, SigmaIcon as Sigma, SignatureIcon as Signature, TableIcon as Table, TextCursorInputIcon as TextCursorInput, TypeIcon as Type, SeparatorHorizontalIcon as SeparatorHorizontal, BoxIcon as Box, CaseUpperIcon as CaseUpper, PuzzleIcon as Puzzle } from '@kition/tessera/icons/react'
import {
  CommandButton,
  CommandItem,
  ChartInsertMenu,
  DrawingInsertGroup,
  MenuItem,
  MenuSeparator,
  RibbonButton,
  RibbonGroup,
  RibbonMenu,
  RibbonStack,
  TableSizePicker,
  useEngineQuery,
  useKitEditor,
} from '@kition/base/editor'
import { openDialog } from '../dialogs/store'
import { PictureButton } from './PictureButton'
import { savedParts, type PartName } from './savedParts'
import { Gallery } from '@kition/tessera/ui'

/**
 * Quick Parts' menu: the parts saved with the document, each put in at the caret (of several with one name, which of
 * them is meant goes with it), keeping the selection as one, and deleting one. Asked for when the menu opens.
 */
function SavedParts() {
  const { ask, t } = useKitEditor()
  const parts = savedParts(useEngineQuery<{ parts?: string[]; sharedNames?: PartName[] }>('quickPart.insert'))
  const selected = useEngineQuery<{ text?: string }>('file.selection')?.text
  return (
    <>
      {parts.map(({ name, ...place }) => (
        <CommandItem key={JSON.stringify([name, place])} command="quickPart.insert" params={{ insert: name, ...place }} label={place.category ? `${name} (${place.category})` : name} />
      ))}
      {parts.length ? <MenuSeparator /> : null}
      <MenuItem label={t('savePart')} disabled={!selected} onSelect={() => ask('quickPart.insert')} testId="doc-save-part" />
      {parts.length ? <MenuItem label={t('deletePart')} onSelect={() => openDialog('deletePart')} testId="doc-delete-saved-part" /> : null}
    </>
  )
}

const SYMBOLS = ['©', '®', '™', '§', '¶', '€', '£', '¥', '°', '±', '≠', '≤', '≥', '÷', '×', '∞', 'µ', 'α', 'β', 'π', 'Ω', '∑', '√', '→', '←', '✓', '★', '♥', '—', '…']


export function InsertTab() {
  const { run, enabled, ask, phrase: p, t, testId } = useKitEditor()
  return (
    <>
      <RibbonGroup label={p('Pages')} icon={FileText}>
        <RibbonStack>
          <CommandButton command="page.insertCover" icon={FileText} label={p('Cover Page')} />
          <CommandButton command="page.insertBlank" icon={FilePlus2} label={p('Blank Page')} />
          <CommandButton command="page.insertBreak" icon={SeparatorHorizontal} label={p('Page Break')} />
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Tables')} icon={Table}>
        <RibbonMenu icon={Table} label={p('Table')} size="large" disabled={!enabled('table.insert')} testId={`${testId}-table`}>
          <TableSizePicker onPick={(rows, cols) => void run('table.insert', { rows, columns: cols })} label={(rows, columns) => (rows ? t('tableSize', { rows, columns }) : t('insertTable'))} />
          <MenuSeparator />
          <CommandItem command="table.fromText" label={p('Convert Text to Table…')} />
          <CommandItem command="table.quick" params={{ kind: 'tabular' }} label={p('Tabular List')} />
          <CommandItem command="table.quick" params={{ kind: 'matrix' }} label={p('Matrix')} />
          <CommandItem command="table.quick" params={{ kind: 'calendar' }} label={p('Calendar')} />
        </RibbonMenu>
      </RibbonGroup>

      <RibbonGroup label={p('Illustrations')} icon={Image}>
        <PictureButton command="image.insert" label={p('Pictures')} size="large" />
        <ChartInsertMenu testId="doc-chart" size="large" />
      </RibbonGroup>

      <DrawingInsertGroup testId="doc-drawing" label={p('Shapes')} />

      <RibbonGroup label={p('Links')} icon={Link}>
        <RibbonStack>
          <CommandButton command="link.insert" icon={Link} label={p('Link')} ask />
          <CommandButton command="bookmark.insert" icon={BookMarked} label={p('Bookmark')} ask />
          <CommandButton command="crossReference.insert" icon={Pilcrow} label={p('Cross-reference')} />
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Comments')} icon={MessageSquarePlus}>
        <CommandButton command="comment.add" icon={MessageSquarePlus} size="large" label={p('Comment')} />
      </RibbonGroup>

      <RibbonGroup label={p('Header & Footer')} icon={PanelTop}>
        <RibbonMenu icon={PanelTop} label={p('Header')} size="large" testId="doc-header">
          <CommandItem command="header.insert" params={{ preset: 'blank' }} label={p('Blank')} />
          <CommandItem command="header.insert" params={{ preset: 'blankThree' }} label={p('Blank (Three Columns)')} />
          <CommandItem command="header.insert" params={{ preset: 'title' }} label={p('Document Title')} />
          <MenuSeparator />
          <CommandItem command="header.edit" label={p('Edit Header')} />
          <CommandItem command="header.remove" label={p('Remove Header')} />
        </RibbonMenu>
        <RibbonMenu icon={PanelBottom} label={p('Footer')} size="large">
          <CommandItem command="footer.insert" params={{ preset: 'blank' }} label={p('Blank')} />
          <CommandItem command="footer.insert" params={{ preset: 'blankThree' }} label={p('Blank (Three Columns)')} />
          <CommandItem command="footer.insert" params={{ preset: 'pageNumber' }} label={p('Page Number')} />
          <MenuSeparator />
          <CommandItem command="footer.edit" label={p('Edit Footer')} />
          <CommandItem command="footer.remove" label={p('Remove Footer')} />
        </RibbonMenu>
        <RibbonMenu icon={Hash} label={p('Page Number')} size="large" testId="doc-page-number">
          <CommandItem command="pageNumber.insert" params={{ position: 'top', align: 'right' }} label={p('Top of Page')} />
          <CommandItem command="pageNumber.insert" params={{ position: 'bottom', align: 'center' }} label={p('Bottom of Page')} />
          <CommandItem command="pageNumber.insert" params={{ position: 'bottom', format: 'x of y' }} label={p('Page X of Y')} />
          <CommandItem command="pageNumber.insert" params={{ position: 'current' }} label={p('Current Position')} />
        </RibbonMenu>
      </RibbonGroup>

      <RibbonGroup label={p('Text')} icon={Type}>
        <RibbonStack>
          <RibbonMenu icon={Puzzle} label={p('Quick Parts')} testId="doc-quick-parts">
            <SavedParts />
            <MenuSeparator />
            <CommandItem command="field.insert" label={p('Field…')} />
            <CommandItem command="field.insertDocProperty" label={p('Document Property')} />
          </RibbonMenu>
          <CommandButton command="artText.insert" icon={Type} label={p('Art text')} />
          <CommandButton command="dropCap.set" icon={CaseUpper} label={p('Drop Cap')} />
        </RibbonStack>
        <RibbonStack>
          <CommandButton command="signatureLine.insert" icon={Signature} label={p('Signature Line')} />
          <CommandButton command="field.insertDateTime" icon={CalendarClock} label={p('Date & Time')} />
          <CommandButton command="object.insert" icon={Box} label={p('Object')} />
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Symbols')} icon={Omega}>
        <CommandButton command="equation.insert" icon={Sigma} size="large" label={p('Equation')} />
        <RibbonMenu icon={Omega} label={p('Symbol')} size="large" disabled={!enabled('symbol.insert')} testId={`${testId}-symbol`}>
          <Gallery
            label={p('Symbol')}
            cellRole="menuitem"
            columns={6}
            cellSize={28}
            disabled={!enabled('symbol.insert')}
            className="doc-symbols"
            items={SYMBOLS.map((char) => ({ key: char, glyph: char, label: char, testId: `doc-symbol-item-${char}` }))}
            onPick={(char) => void run('symbol.insert', { char })}
            testId="doc-symbols"
          />
          <MenuSeparator />
          <RibbonButton label={p('More Symbols…')} onClick={() => ask('symbol.insert')} />
        </RibbonMenu>
      </RibbonGroup>
    </>
  )
}
