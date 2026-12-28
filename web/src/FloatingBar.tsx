/**
 * The floating toolbar over selected text. Text selected with the mouse (a drag let go, a double or
 * triple click, a Shift+click, the selection bar) brings a small two-row bar up about 11 px above
 * the line the pointer let go on, centred where it let go: Copy, Paste, the Font and Font Size
 * boxes, Increase and Decrease Font Size; Cut, Format Painter, Bold, Italic, Underline, Text
 * Highlight Color, Font Color, Line Spacing, Alignment, and, for a person who may comment, New
 * Comment and Suggest a Change (the comments panel's new thread on the selection; SuggestBox.tsx).
 * Text selected with the keys brings none. Each button runs the ribbon's command on the selection;
 * the text keeps the keyboard and the selection (but in the Font and Font Size boxes, which give it
 * back after Enter, and the comment buttons, whose fields take it).
 *
 * The engine places it: the caret it reports (the selection's moving end, `inspect().caret`) gives
 * the line (the pointer's own when the caret is on another, as after a paragraph selected), the
 * pointer's place the middle. It goes away when the pointer moves away from it, at a
 * key that types or moves (not a shortcut with Cmd or Ctrl), an input method starting, Escape, a
 * press elsewhere, and when the selection goes (or becomes a picture or a block of cells). None
 * shows while the format painter is held, or over a picture or a block of whole cells. A person who
 * may only comment (a read-only document that takes comments) gets a bar of Copy, New Comment and
 * Suggest a Change; a person who may only read gets none.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react'
import {
  AArrowDownIcon as AArrowDown,
  AArrowUpIcon as AArrowUp,
  BaselineIcon as Baseline,
  BoldIcon as Bold,
  ChevronDownIcon as ChevronDown,
  ClipboardPasteIcon as ClipboardPaste,
  CopyIcon as Copy,
  HighlighterIcon as Highlighter,
  ItalicIcon as Italic,
  MessageSquarePlusIcon as MessageSquarePlus,
  PaintbrushIcon as Paintbrush,
  PencilLineIcon as PencilLine,
  ScissorsIcon as Scissors,
  TextAlignCenterIcon as AlignCenter,
  TextAlignJustifyIcon as AlignJustify,
  TextAlignEndIcon as AlignRight,
  TextAlignStartIcon as AlignLeft,
  UnderlineIcon as Underline,
  UnfoldVerticalIcon as UnfoldVertical,
  type IconComponent,
} from '@kition/tessera/icons/react'
import { Button, IconButton, MenuButton, MenuItem, useFrameComments, useKitEditor, type KitCanvasHandle, type KitCanvasView } from '@kition/base/editor'
import type { DocInfo, FormatState } from './doc'
import { useDocQueries } from './queries'
import { FontBox } from './FontBox'
import { SizeBox } from './SizeBox'
import type { ClipboardAction } from './ribbon/HomeTab'
import { ColorChoices, HighlightChoices } from './ColorMenus'
import { giveBackToText } from './focus'

/** The gap between the bar and the line under it, in pixels (about 11). */
const GAP = 11
/** How far the pointer may go from the bar before it goes away, in pixels. */
const REACH = 120
/** Keys that only change another key: they leave the bar up. */
const MODIFIERS = new Set(['Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'Fn', 'OS', 'Hyper', 'Super'])

/**
 * Where the pointer let go, in canvas points: the bar is centred on `x`, over the line at `y` (the
 * caret's line when it is that one).
 */
export type BarAnchor = { x: number; y: number }

const onSurface = (target: EventTarget | null) => target instanceof HTMLCanvasElement && target.classList.contains('kui-canvas-surface')
const inside = (element: RefObject<HTMLElement | null>, target: EventTarget | null) => target instanceof Node && element.current?.contains(target) === true

/** Whether `state` has text selected that the bar is for. */
const hasText = (state: DocInfo | null) => state != null && state.selected > 0 && !state.picture && !state.shape && !state.chart && !state.cells && !state.preedit && !state.equation && state.caret != null

/**
 * What the bar offers: everything to an editor, the comment buttons and Copy to a person who may
 * only comment, nothing to a person who may only read (no bar).
 */
export type BarMode = 'edit' | 'comment' | 'none'

/**
 * Whether the bar shows and where, kept in step with the person's presses and the selection:
 * `state` the editor's, `pending` whether the engine still has the person's input to answer,
 * `mode` what the person may do here (`none`: no bar).
 */
export function useFloatingBar({ state, pending, canvas, mode }: { state: DocInfo | null; pending: () => boolean; canvas: RefObject<KitCanvasHandle | null>; mode: BarMode }) {
  const readOnly = mode === 'none'
  const [anchor, setAnchor] = useState<BarAnchor | null>(null)
  // A press let go, its answers in: the selection it made is looked at then.
  const [asked, setAsked] = useState<{ ticket: number; at: BarAnchor } | null>(null)
  const element = useRef<HTMLDivElement | null>(null)
  const ticket = useRef(0)
  // A left press on the pages is down (and whether the format painter was held at it).
  const pressing = useRef<{ painter: boolean } | null>(null)
  const latest = useRef({ state, pending, anchor })
  latest.current = { state, pending, anchor }
  const hide = useCallback(() => {
    ticket.current += 1
    setAsked(null)
    setAnchor(null)
  }, [])

  useEffect(() => {
    const down = (event: PointerEvent) => {
      if (inside(element, event.target)) return
      hide()
      pressing.current = event.button === 0 && onSurface(event.target) ? { painter: latest.current.state?.painter != null } : null
    }
    const up = (event: PointerEvent) => {
      const press = pressing.current
      if (!press || event.button !== 0) return
      pressing.current = null
      if (press.painter || readOnly) return
      const handle = canvas.current
      const view = handle?.view()
      const surface = document.querySelector<HTMLCanvasElement>('[data-testid=kit-canvas-surface]')
      if (!view || !surface || !(view.zoom > 0)) return
      const box = surface.getBoundingClientRect()
      const at = { x: view.x + (event.clientX - box.left) / view.zoom, y: view.y + (event.clientY - box.top) / view.zoom }
      const mine = ++ticket.current
      // The canvas sends the press to the engine after this; its answer (and the selection it
      // made) is in once nothing of the person's is still on its way.
      let frames = 0
      const wait = () => {
        if (mine !== ticket.current) return
        if (latest.current.pending() && frames++ < 120) {
          window.requestAnimationFrame(wait)
          return
        }
        setAsked({ ticket: mine, at })
      }
      window.setTimeout(() => window.requestAnimationFrame(wait), 0)
    }
    const key = (event: KeyboardEvent) => {
      if (!latest.current.anchor || inside(element, event.target)) return
      if (event.key !== 'Escape' && (MODIFIERS.has(event.key) || event.metaKey || event.ctrlKey)) return
      hide()
    }
    const move = (event: PointerEvent) => {
      const bar = element.current
      if (!latest.current.anchor || !bar || inside(element, event.target) || event.buttons) return
      const box = bar.getBoundingClientRect()
      const dx = Math.max(box.left - event.clientX, 0, event.clientX - box.right)
      const dy = Math.max(box.top - event.clientY, 0, event.clientY - box.bottom)
      if (Math.hypot(dx, dy) > REACH) hide()
    }
    window.addEventListener('pointerdown', down, true)
    window.addEventListener('pointerup', up, true)
    window.addEventListener('pointermove', move, true)
    document.addEventListener('keydown', key, true)
    document.addEventListener('compositionstart', hide, true)
    return () => {
      window.removeEventListener('pointerdown', down, true)
      window.removeEventListener('pointerup', up, true)
      window.removeEventListener('pointermove', move, true)
      document.removeEventListener('keydown', key, true)
      document.removeEventListener('compositionstart', hide, true)
    }
  }, [canvas, hide, readOnly])

  // The press's answers are in: text selected brings the bar up.
  useEffect(() => {
    if (!asked || asked.ticket !== ticket.current) return
    setAsked(null)
    if (hasText(state)) setAnchor(asked.at)
  }, [asked, state])
  // The selection went (another command, an agent's edit): the bar with it.
  useEffect(() => {
    if (anchor && !hasText(state)) hide()
  }, [anchor, state, hide])

  return { anchor, element, hide }
}

/** A bar's button: its command's name as its tooltip. */
function BarButton({ icon, label, pressed, disabled, onClick, testId }: { icon: IconComponent; label: string; pressed?: boolean; disabled?: boolean; onClick: () => void; testId: string }) {
  return <IconButton icon={icon} label={label} size="2xs" pressed={pressed} disabled={disabled} onClick={onClick} data-testid={testId} />
}

/** A bar's menu (the colors, the spacing, the alignment): a button with an arrow. */
function BarMenu({ icon: Icon, label, disabled, testId, children }: { icon: IconComponent; label: string; disabled?: boolean; testId: string; children: ReactNode }) {
  return (
    <MenuButton
      trigger={({ toggle, open }) => (
        <Button variant="ghost" size="2xs" className="doc-mini-menu" title={label} aria-label={label} aria-haspopup="menu" aria-expanded={open} disabled={disabled} onClick={toggle} onFocus={giveBackToText} data-testid={testId}>
          <Icon size={16} aria-hidden="true" />
          <ChevronDown size={10} aria-hidden="true" />
        </Button>
      )}
    >
      {children}
    </MenuButton>
  )
}

const ALIGNS: Array<[string, string, IconComponent, string]> = [
  ['format.alignLeft', 'Align Left', AlignLeft, 'left'],
  ['format.alignCenter', 'Center', AlignCenter, 'center'],
  ['format.alignRight', 'Align Right', AlignRight, 'right'],
  ['format.justify', 'Justify', AlignJustify, 'justify'],
]

/**
 * The bar over the selected text, on the canvas's overlay (`view`, the canvas's view now): centred
 * on `anchor`, `GAP` above the caret's line, below it when there is no room above, inside the view.
 */
export function FloatingBar({ view, anchor, caret, element, mode, onClipboard, onHide, onComment, onSuggest }: {
  view: KitCanvasView
  anchor: BarAnchor
  caret: NonNullable<DocInfo['caret']>
  element: RefObject<HTMLDivElement | null>
  mode: BarMode
  onClipboard: (action: ClipboardAction) => void
  onHide: () => void
  /** New Comment and Suggest a Change on the selection (each opens its own field). */
  onComment: () => void
  onSuggest: () => void
}) {
  const { run, enabled, phrase: p, t, host } = useKitEditor()
  const comments = useFrameComments()
  // The comment buttons, for a person who may comment.
  const commenting = comments?.canComment === true && enabled('comment.add')
  const commentButtons = commenting ? (
    <>
      <BarButton icon={MessageSquarePlus} label={t('commonNewComment')} onClick={() => { onHide(); onComment() }} testId="doc-mini-comment" />
      <BarButton icon={PencilLine} label={t('suggestChange')} onClick={() => { onHide(); onSuggest() }} testId="doc-mini-suggest" />
    </>
  ) : null
  const chinese = host.init.locale.toLowerCase().startsWith('zh')
  const format: FormatState = useDocQueries().format ?? {}
  const [size, setSize] = useState<{ width: number; height: number } | null>(null)
  useLayoutEffect(() => {
    const own = element.current
    if (own) setSize((before) => (before && before.width === own.offsetWidth && before.height === own.offsetHeight ? before : { width: own.offsetWidth, height: own.offsetHeight }))
  })
  const place = (() => {
    if (!size) return null
    const middle = (anchor.x - view.x) * view.zoom
    // The line the pointer let go on: the caret's when it is that one; else (the caret at the start
    // of the next paragraph after a paragraph or line selected) the line through the pointer, so the
    // bar never covers the place the next click goes.
    const onCaretLine = anchor.y >= caret.top && anchor.y <= caret.top + caret.height
    const lineTop = onCaretLine ? caret.top : Math.min(caret.top, anchor.y - caret.height / 2)
    const line = (lineTop - view.y) * view.zoom
    let top = line - GAP - size.height
    if (top < 4) top = line + caret.height * view.zoom + GAP
    const left = Math.max(4, Math.min(middle - size.width / 2, view.width - size.width - 4))
    return { left: Math.round(left), top: Math.round(top) }
  })()
  const command = (id: string, icon: IconComponent, label: string, pressed?: boolean) => (
    <BarButton key={id} icon={icon} label={p(label)} pressed={pressed} disabled={!enabled(id)} onClick={() => void run(id)} testId={`doc-mini-${id.slice(id.indexOf('.') + 1)}`} />
  )
  const alignIcon = ALIGNS.find(([, , , value]) => value === format.align)?.[2] ?? AlignLeft
  const own = (rows: ReactNode) => (
    <div className="doc-layout-options">
      <div
        ref={element}
        className="doc-mini"
        role="toolbar"
        aria-label={t('miniToolbar')}
        style={place ?? { left: 0, top: 0, visibility: 'hidden' }}
        // A press on the bar keeps the keyboard in the text (the selection stays), but in a box.
        onMouseDown={(event) => {
          if (!(event.target instanceof HTMLInputElement)) event.preventDefault()
        }}
        onContextMenu={(event) => event.preventDefault()}
        data-testid="doc-mini"
      >
        {rows}
      </div>
    </div>
  )
  // A person who may only comment: Copy and the comment buttons.
  if (mode === 'comment') {
    return own(
      <div className="doc-mini-row">
        <BarButton icon={Copy} label={p('Copy')} disabled={!enabled('edit.copy')} onClick={() => onClipboard('copy')} testId="doc-mini-copy" />
        {commentButtons}
      </div>,
    )
  }
  return (
    <div className="doc-layout-options">
      <div
        ref={element}
        className="doc-mini"
        role="toolbar"
        aria-label={t('miniToolbar')}
        style={place ?? { left: 0, top: 0, visibility: 'hidden' }}
        // A press on the bar keeps the keyboard in the text (the selection stays), but in a box.
        onMouseDown={(event) => {
          if (!(event.target instanceof HTMLInputElement)) event.preventDefault()
        }}
        onContextMenu={(event) => event.preventDefault()}
        data-testid="doc-mini"
      >
        <div className="doc-mini-row">
          <BarButton icon={Copy} label={p('Copy')} disabled={!enabled('edit.copy')} onClick={() => onClipboard('copy')} testId="doc-mini-copy" />
          <BarButton icon={ClipboardPaste} label={p('Paste')} disabled={!enabled('edit.paste')} onClick={() => onClipboard('paste')} testId="doc-mini-paste" />
          <FontBox format={format} testId="doc-mini-font" width={96} />
          <SizeBox size={format.fontSize ?? null} chinese={chinese} testId="doc-mini-size" />
          {command('format.increaseFontSize', AArrowUp, 'Increase Font Size')}
          {command('format.decreaseFontSize', AArrowDown, 'Decrease Font Size')}
          {commentButtons}
        </div>
        <div className="doc-mini-row">
          <BarButton icon={Scissors} label={p('Cut')} disabled={!enabled('edit.cut')} onClick={() => onClipboard('cut')} testId="doc-mini-cut" />
          <BarButton
            icon={Paintbrush}
            label={p('Format Painter')}
            disabled={!enabled('edit.formatPainter')}
            onClick={() => {
              // The painter takes this selection's formatting; the next selection gets it.
              void run('edit.formatPainter')
              onHide()
            }}
            testId="doc-mini-formatPainter"
          />
          {command('format.bold', Bold, 'Bold', format.bold)}
          {command('format.italic', Italic, 'Italic', format.italic)}
          {command('format.underline', Underline, 'Underline', format.underline)}
          <BarMenu icon={Highlighter} label={p('Text Highlight Color')} disabled={!enabled('format.highlight')} testId="doc-mini-highlight">
            <HighlightChoices noneTestId="doc-mini-highlight-none" testId="doc-mini-highlights" />
          </BarMenu>
          <BarMenu icon={Baseline} label={p('Font Color')} disabled={!enabled('format.color')} testId="doc-mini-color">
            <ColorChoices command="format.color" noneColor={{ auto: true }} noneLabel={p('Automatic')} noneTestId="doc-mini-color-auto" testId="doc-mini-colors" />
          </BarMenu>
          <BarMenu icon={UnfoldVertical} label={p('Line and Paragraph Spacing')} disabled={!enabled('paragraph.lineSpacing')} testId="doc-mini-spacing">
            {[1, 1.15, 1.5, 2, 2.5, 3].map((value) => (
              <MenuItem key={value} label={String(value)} onSelect={() => void run('paragraph.lineSpacing', { value })} testId={`doc-mini-spacing-${value}`} />
            ))}
          </BarMenu>
          <BarMenu icon={alignIcon} label={t('miniAlign')} disabled={!enabled('format.alignLeft')} testId="doc-mini-align">
            {ALIGNS.map(([id, label, icon, value]) => (
              <MenuItem key={id} icon={icon} label={p(label)} checked={format.align === value ? true : undefined} disabled={!enabled(id)} onSelect={() => void run(id)} testId={`doc-mini-${id.slice('format.'.length)}`} />
            ))}
          </BarMenu>
        </div>
      </div>
    </div>
  )
}
