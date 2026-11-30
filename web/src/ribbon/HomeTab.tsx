import { TextAlignCenterIcon as AlignCenter, TextAlignJustifyIcon as AlignJustify, TextAlignStartIcon as AlignLeft, TextAlignEndIcon as AlignRight, ArrowDownAZIcon as ArrowDownAZ, BaselineIcon as Baseline, BoldIcon as Bold, CaseSensitiveIcon as CaseSensitive, ClipboardPasteIcon as ClipboardPaste, CopyIcon as Copy, EraserIcon as Eraser, HighlighterIcon as Highlighter, ListIndentDecreaseIcon as IndentDecrease, ListIndentIncreaseIcon as IndentIncrease, ItalicIcon as Italic, ListIcon as List, ListOrderedIcon as ListOrdered, ListTreeIcon as ListTree, PaintBucketIcon as PaintBucket, PaintbrushIcon as Paintbrush, PilcrowIcon as Pilcrow, ReplaceIcon as Replace, ScissorsIcon as Scissors, SearchIcon as Search, SquareDashedIcon as SquareDashed, StrikethroughIcon as Strikethrough, SubscriptIcon as Subscript, SuperscriptIcon as Superscript, TypeIcon as Type, UnderlineIcon as Underline, UnfoldVerticalIcon as UnfoldVertical, Grid2x2Icon as Grid2x2, MousePointer2Icon as MousePointer2, AArrowUpIcon as AArrowUp, AArrowDownIcon as AArrowDown, HeadingIcon as Heading } from '@kition/tessera/icons/react'
import {
  CommandButton,
  CommandItem,
  MenuItem,
  MenuSeparator,
  RibbonButton,
  RibbonGroup,
  RibbonItem,
  RibbonMenu,
  RibbonRow,
  RibbonStack,
  useKitEditor,
} from '@kition/sdk/editor'
import { useContext, useMemo } from 'react'
import { Gallery, RibbonPresentationContext, useDropPanelClose } from '@kition/tessera/ui'
import { type FormatState, type StyleEntry, type ViewState } from '../doc'
import { useDocQueries } from '../queries'
import { FontBox } from '../FontBox'
import { SizeBox } from '../SizeBox'
import { ColorChoices, HighlightChoices } from '../ColorMenus'

/** What the clipboard's buttons do: the system clipboard (`clipboard.ts`), as the keys do. */
export type ClipboardAction = 'copy' | 'cut' | 'paste' | 'pasteText' | 'pasteSpecial'

/**
 * `painter`: the format painter held (`inspect().painter`). One click holds it for one selection,
 * a double click until Escape or another click; the button is pressed meanwhile.
 */
export function HomeTab({ onFind, onClipboard, painter }: { onFind: (replace: boolean) => void; onClipboard: (action: ClipboardAction) => void; painter: 'once' | 'sticky' | null }) {
  const { run, enabled, phrase: p, testId, host } = useKitEditor()
  const chinese = host.init.locale.toLowerCase().startsWith('zh')
  const reads = useDocQueries()
  const format: FormatState = reads.format ?? {}
  const view: ViewState = reads.view ?? {}
  const styles = (reads.styles ?? []).filter((style) => style.quick && style.kind === 'paragraph')
  const size = format.size ?? null

  return (
    <>
      <RibbonGroup label={p('Clipboard')} icon={ClipboardPaste}>
        <RibbonMenu icon={ClipboardPaste} label={p('Paste')} size="large" testId={`${testId}-paste`} primary>
          <MenuItem label={p('Paste')} disabled={!enabled('edit.paste')} onSelect={() => onClipboard('paste')} testId="doc-paste-keep" />
          <MenuItem label={p('Keep Text Only')} disabled={!enabled('edit.pasteText')} onSelect={() => onClipboard('pasteText')} testId="doc-paste-text" />
          <MenuItem label={p('Paste Special')} disabled={!enabled('edit.pasteSpecial')} onSelect={() => onClipboard('pasteSpecial')} testId="doc-paste-special" />
        </RibbonMenu>
        <RibbonStack>
          <RibbonButton icon={Scissors} label={p('Cut')} disabled={!enabled('edit.cut')} onClick={() => onClipboard('cut')} data-testid="doc-cmd-edit.cut" />
          <RibbonButton icon={Copy} label={p('Copy')} disabled={!enabled('edit.copy')} onClick={() => onClipboard('copy')} data-testid="doc-cmd-edit.copy" />
          {/* On Single line's row too, so a double click can hold it (in the More panel the first click closed the panel). */}
          <CommandButton command="edit.formatPainter" primary icon={Paintbrush} label={p('Format Painter')} pressed={painter != null} onDoubleClick={() => void run('edit.formatPainter', { sticky: true })} />
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Font')} icon={Type}>
        <RibbonStack>
          <RibbonRow>
            <RibbonItem primary>
              <FontBox format={format} />
            </RibbonItem>
            <RibbonItem primary>
              <SizeBox size={size} chinese={chinese} />
            </RibbonItem>
            <CommandButton command="format.increaseFontSize" icon={AArrowUp} size="icon" label={p('Increase Font Size')} title={p('Increase Font Size')} />
            <CommandButton command="format.decreaseFontSize" icon={AArrowDown} size="icon" label={p('Decrease Font Size')} title={p('Decrease Font Size')} />
            <RibbonMenu icon={CaseSensitive} label={p('Change Case')} size="icon">
              <CommandItem command="format.changeCase" params={{ mode: 'sentence' }} label={p('Sentence case.')} />
              <CommandItem command="format.changeCase" params={{ mode: 'lower' }} label={p('lowercase')} />
              <CommandItem command="format.changeCase" params={{ mode: 'upper' }} label={p('UPPERCASE')} />
              <CommandItem command="format.changeCase" params={{ mode: 'title' }} label={p('Capitalize Each Word')} />
              <CommandItem command="format.changeCase" params={{ mode: 'toggle' }} label={p('tOGGLE cASE')} />
            </RibbonMenu>
            <CommandButton command="format.clear" icon={Eraser} size="icon" label={p('Clear All Formatting')} title={p('Clear All Formatting')} />
          </RibbonRow>
          <RibbonRow>
            <CommandButton command="format.bold" primary icon={Bold} size="icon" pressed={format.bold} label={p('Bold')} title={p('Bold')} />
            <CommandButton command="format.italic" primary icon={Italic} size="icon" pressed={format.italic} label={p('Italic')} title={p('Italic')} />
            <CommandButton command="format.underline" primary icon={Underline} size="icon" pressed={format.underline} label={p('Underline')} title={p('Underline')} />
            <CommandButton command="format.strikethrough" icon={Strikethrough} size="icon" pressed={format.strike} label={p('Strikethrough')} title={p('Strikethrough')} />
            <CommandButton command="format.subscript" icon={Subscript} size="icon" pressed={format.subscript} label={p('Subscript')} title={p('Subscript')} />
            <CommandButton command="format.superscript" icon={Superscript} size="icon" pressed={format.superscript} label={p('Superscript')} title={p('Superscript')} />
            <CommandButton command="format.border" icon={SquareDashed} size="icon" pressed={format.border} label={p('Character Border')} title={p('Character Border')} />
            <RibbonMenu icon={Type} label={p('Text Effects and Typography')} size="icon">
              <CommandItem command="format.outline" label={p('Outline')} />
              <CommandItem command="format.shadow" label={p('Shadow')} />
              <CommandItem command="format.smallCaps" label={p('Small Caps')} />
              <CommandItem command="format.allCaps" label={p('All Caps')} />
              <CommandItem command="format.doubleStrikethrough" label={p('Double Strikethrough')} />
            </RibbonMenu>
            <RibbonMenu icon={Highlighter} label={p('Text Highlight Color')} size="icon" disabled={!enabled('format.highlight')} testId="doc-highlight" primary>
              <HighlightChoices testId="doc-highlights" />
            </RibbonMenu>
            <RibbonMenu icon={Baseline} label={p('Font Color')} size="icon" disabled={!enabled('format.color')} testId="doc-font-color" primary>
              <ColorChoices command="format.color" noneColor="auto" noneLabel={p('Automatic')} testId="doc-font-colors" />
            </RibbonMenu>
          </RibbonRow>
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Paragraph')} icon={Pilcrow}>
        <RibbonStack>
          <RibbonRow>
            <RibbonMenu icon={List} label={p('Bullets')} size="icon" testId="doc-bullets" primary>
              {['•', '○', '▪', '◆', '✓', '–'].map((kind) => (
                <CommandItem key={kind} command="paragraph.bullets" params={{ kind }} label={kind} />
              ))}
              <MenuSeparator />
              <CommandItem command="paragraph.bullets" params={{ off: true }} label={p('None')} />
            </RibbonMenu>
            <RibbonMenu icon={ListOrdered} label={p('Numbering')} size="icon" testId="doc-numbering" primary>
              {[
                ['1. 2. 3.', 'numbered'],
                ['1) 2) 3)', 'numberedParen'],
                ['I. II. III.', 'outline'],
                ['A. B. C.', 'upperLetter'],
                ['a) b) c)', 'lowerLetter'],
                ['i. ii. iii.', 'lowerRoman'],
              ].map(([label, kind]) => (
                <CommandItem key={kind} command="paragraph.numbering" params={{ kind }} label={label} />
              ))}
              <MenuSeparator />
              {/* The Chinese numbers of the numbering library: a new list of chineseCounting numbers. */}
              {[
                ['一、 二、 三、', '%1、'],
                ['（一） （二） （三）', '（%1）'],
                ['第一章 第二章', '第%1章'],
              ].map(([label, text]) => (
                <CommandItem key={text} command="list.define" params={{ levels: [{ format: 'chineseCounting', text }] }} label={label} />
              ))}
              <MenuSeparator />
              <CommandItem command="paragraph.restartNumbering" label={p('Restart at 1')} />
              <CommandItem command="paragraph.numbering" params={{ off: true }} label={p('None')} />
            </RibbonMenu>
            <RibbonMenu icon={ListTree} label={p('Multilevel List')} size="icon">
              <CommandItem command="paragraph.multilevel" params={{ kind: 'legal' }} label="1. 1.1. 1.1.1." />
              <CommandItem command="paragraph.multilevel" params={{ kind: 'outline' }} label="I. A. 1. a." />
              <MenuSeparator />
              {[0, 1, 2, 3, 4].map((level) => (
                <CommandItem key={level} command="paragraph.listLevel" params={{ level }} label={p('Change to Level {n}').replace('{n}', String(level + 1))} />
              ))}
            </RibbonMenu>
            <CommandButton command="paragraph.outdent" icon={IndentDecrease} size="icon" label={p('Decrease Indent')} title={p('Decrease Indent')} />
            <CommandButton command="paragraph.indent" icon={IndentIncrease} size="icon" label={p('Increase Indent')} title={p('Increase Indent')} />
            <CommandButton command="paragraph.sort" icon={ArrowDownAZ} size="icon" label={p('Sort')} title={p('Sort')} />
            <CommandButton command="view.marks" icon={Pilcrow} size="icon" pressed={view.marks} label={p('Show/Hide ¶')} title={p('Show/Hide ¶')} />
          </RibbonRow>
          <RibbonRow>
            {/* The caret's paragraph's alignment is the pressed one; all four are in Single line's row. */}
            <CommandButton command="format.alignLeft" primary icon={AlignLeft} size="icon" pressed={format.align === 'left'} label={p('Align Left')} title={p('Align Left')} />
            <CommandButton command="format.alignCenter" primary icon={AlignCenter} size="icon" pressed={format.align === 'center'} label={p('Center')} title={p('Center')} />
            <CommandButton command="format.alignRight" primary icon={AlignRight} size="icon" pressed={format.align === 'right'} label={p('Align Right')} title={p('Align Right')} />
            <CommandButton command="format.justify" primary icon={AlignJustify} size="icon" pressed={format.align === 'justify'} label={p('Justify')} title={p('Justify')} />
            <RibbonMenu icon={UnfoldVertical} label={p('Line and Paragraph Spacing')} size="icon">
              {[1, 1.15, 1.5, 2, 2.5, 3].map((value) => (
                <CommandItem key={value} command="paragraph.lineSpacing" params={{ value }} label={String(value)} />
              ))}
              <MenuSeparator />
              <CommandItem command="paragraph.addSpaceBefore" label={p('Add Space Before Paragraph')} />
              <CommandItem command="paragraph.removeSpaceAfter" label={p('Remove Space After Paragraph')} />
            </RibbonMenu>
            <RibbonMenu icon={PaintBucket} label={p('Shading')} size="icon" disabled={!enabled('paragraph.shading')}>
              <ColorChoices command="paragraph.shading" noneColor={null} noneLabel={p('No Color')} testId="doc-shading-colors" />
            </RibbonMenu>
            <RibbonMenu icon={Grid2x2} label={p('Borders')} size="icon">
              {[
                ['Bottom Border', 'bottom'],
                ['Top Border', 'top'],
                ['Left Border', 'left'],
                ['Right Border', 'right'],
                ['No Border', 'none'],
                ['All Borders', 'all'],
                ['Outside Borders', 'outside'],
                ['Inside Borders', 'inside'],
              ].map(([label, kind]) => (
                <CommandItem key={kind} command="paragraph.borders" params={{ kind }} label={p(label)} />
              ))}
              <MenuSeparator />
              <CommandItem command="horizontalLine.insert" label={p('Horizontal Line')} />
            </RibbonMenu>
          </RibbonRow>
        </RibbonStack>
      </RibbonGroup>

      <RibbonGroup label={p('Styles')} icon={Heading}>
        <StylesGallery styles={styles.slice(0, 8)} current={format.styleName} />
      </RibbonGroup>

      <RibbonGroup label={p('Editing')} icon={Search}>
        <RibbonStack>
          <RibbonButton icon={Search} label={p('Find')} onClick={() => onFind(false)} data-testid="doc-find" primary />
          <RibbonButton icon={Replace} label={p('Replace')} onClick={() => onFind(true)} data-testid="doc-replace" />
          <RibbonMenu icon={MousePointer2} label={p('Select')}>
            <CommandItem command="edit.selectAll" label={p('Select All')} />
            <CommandItem command="select.paragraph" label={p('Select Paragraph')} />
            <CommandItem command="select.sentence" label={p('Select Sentence')} />
          </RibbonMenu>
        </RibbonStack>
      </RibbonGroup>
    </>
  )
}

/** A style cell's room around its name: padding and border (app.css `.doc-styles .kui-gallery-item`) and 2 px to spare. */
const STYLE_CELL_ROOM = 14
/**
 * How wide the style cells may be: as narrow as the gallery's cells were, and so wide that a
 * heading's bold name fits. Tessera's cells all have one width, so wider cells would take room the
 * ribbon's other groups had; a longer name ends in … and shows whole in its tooltip.
 */
const STYLE_CELL_MIN = 68
const STYLE_CELL_MAX = 74

/** The style cells' width: the widest name as the cell draws it (a heading's bold, the title's large size), within those bounds. */
function styleCellWidth(names: Array<{ id: string; name: string }>) {
  const context = typeof document === 'undefined' ? null : document.createElement('canvas').getContext('2d')
  if (!context) return STYLE_CELL_MIN
  const root = getComputedStyle(document.documentElement)
  const family = getComputedStyle(document.body).fontFamily
  const small = root.getPropertyValue('--kui-font-size-sm').trim() || '12px'
  const large = root.getPropertyValue('--kui-font-size-xl').trim() || '18px'
  let widest = 0
  for (const { id, name } of names) {
    context.font = id === 'Title' ? `${large} ${family}` : `${id.startsWith('Heading') ? '600 ' : ''}${small} ${family}`
    widest = Math.max(widest, context.measureText(name).width)
  }
  return Math.min(STYLE_CELL_MAX, Math.max(STYLE_CELL_MIN, Math.ceil(widest) + STYLE_CELL_ROOM))
}

/**
 * Home › Styles: the first eight quick paragraph styles, Tessera's `Gallery` of toggle cells (the
 * current paragraph's style pressed; arrows move between the cells, one Tab stop). A choice is one
 * `paragraph.style`; in Single line the gallery sits in the group's panel, which the choice closes,
 * as a menu's does. It is no primary item, so Single line's row draws none of it.
 */
function StylesGallery({ styles, current }: { styles: StyleEntry[]; current: string | undefined }) {
  const { run, enabled, phrase: p } = useKitEditor()
  const closePanel = useDropPanelClose()
  const selected = styles.find((style) => style.name === current)?.id ?? null
  const shown = styles.map((style) => ({ id: style.id, name: p(style.name) }))
  const names = shown.map((style) => `${style.id}\u0000${style.name}`).join('\u0001')
  // eslint-disable-next-line react-hooks/exhaustive-deps -- measured again when a name changes
  const width = useMemo(() => styleCellWidth(shown), [names])
  if (useContext(RibbonPresentationContext) === 'primary') return null
  return (
    <Gallery
      label={p('Styles')}
      cellRole="button"
      cellSize={{ width, height: 60 }}
      gap={4}
      columns={Math.max(1, styles.length)}
      selected={selected}
      disabled={!enabled('paragraph.style')}
      className="doc-styles"
      items={styles.map((style) => ({
        key: style.id,
        label: p(style.name),
        preview: <span className="doc-style-name">{p(style.name)}</span>,
        data: { style: style.id },
        testId: `doc-style-${style.id}`,
      }))}
      onPick={(id) => {
        void run('paragraph.style', { style: id })
        closePanel?.()
      }}
      testId="doc-styles"
    />
  )
}
