import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import {
  CommandTab,
  type CommandDialogOptions,
  HAND_TOOL,
  ChartDesignGroups,
  DrawingFormatGroup,
  KitEditorProvider,
  createKitStrings,
  getAsset,
  hostKeepsAssets,
  putAsset,
  fileTab,
  useKitEditorState,
  useKitSession,
  type CommentAnchor,
  type CommentsOptions,
  type ExportOptions,
  type FileMenuRow,
  type FindOptionsOfKit,
  type FrameTab,
  type HostConnection,
  type KitCanvasHandle,
  type KitCanvasView,
  type KitOwnKey,
  type KitRunOptions,
  type Phrases,
  type RasterRect,
  type RasterView,
  type ZoomControlOptions,
  isOpenableUrl,
  toast,
} from '@kition/base/editor'
import manifest from '../../kit.json'
import { DocFrame, PaletteAction, RegexOption } from './DocFrame'
import { engineManifest } from './engine'
import { useEngineBackdrop } from './backdrop'
import { CATALOGS } from './strings'
import { CONTEXT_TABS, HOST_FILE_COMMANDS, PICTURE_OFF, SHAPE_OWN, describe, wordsShown, type PresentValues } from './doc'
import { CommentMarks, CommentPlacesOf, marksOf, type CommentPlaces } from './CommentMarks'
import { anchorOf } from './hostAnchors'
import { DocAssets, completeForCopy, waitsForAssets, type AssetStore, type LeftOut, type PageAssets } from './assets'
import { leftBy, leftText } from './leftAsMade'
import { copyWithout, matchesLeft, openedElsewhere, openedWithout, tellFlattened, wordWithout } from './leftOut'
import { SCOPE_FORMATS, exportPath, scopeBaseName, scopeParams } from './exportFile'
import { sharedPresence, textPosition } from './presenceMarks'
import { Collaboration } from './Collaboration'
import { NavigationPane } from './NavigationPane'
import { agentLeaseScope, useDocLeases } from './leases'
import { DocQueriesProvider, useEngineReads, useReads } from './queries'
import { useTypingBursts } from './typing'
import { HomeTab } from './ribbon/HomeTab'
import { InsertTab } from './ribbon/InsertTab'
import { DesignTab } from './ribbon/DesignTab'
import { DrawTab } from './ribbon/DrawTab'
import { EquationTab } from './ribbon/EquationTab'
import { LayoutTab } from './ribbon/LayoutTab'
import { MailingsTab } from './ribbon/MailingsTab'
import { PictureAdjustGroup, PictureSizeGroup, PictureStylesGroup } from './ribbon/PictureStyles'
import { ReferencesTab } from './ribbon/ReferencesTab'
import { ViewTab } from './ribbon/ViewTab'
import { createToolsStore, EngineToolsHost, toolsProxy, ToolCanvas } from './toolsStore'
import { pageInView, pagePanBounds } from './pageView'
import { focusText, keyboardLost, takeKeyboardOnOpen, textInput, useKeyboardFallback } from './focus'
import { keyMatches, pressKey, type KeyContext } from './keys'
import { pastedSince } from './pasteEvents'
import type { PickPicture } from './pickPicture'
import { clipOf, copySelection, holdsOwnCopy, pasteClip, pasteCommand, pastedClip, pasteFromClipboard, type ClipboardEditor } from './clipboard'
import { PasteOptions, type PasteChoice } from './PasteOptions'
import { FloatingBar, useFloatingBar } from './FloatingBar'
import { SuggestBox, type Suggesting } from './SuggestBox'
import { MAX_ZOOM, MIN_ZOOM, pageWidthArea, wholePage, zoomKeepingMiddle } from './zoom'
import { useFollowCaret } from './followCaret'
import { useInputMethod } from './inputMethod'
import type { ZoomActions } from './ribbon/ViewTab'
import { DocContextMenu, type MenuAnswer, type OpenMenu } from './ContextMenu'
import { DocDialogs } from './dialogs/DocDialogs'
import { openDialog } from './dialogs/store'
import { ASKING, NOTICES, NOT_OFFERED, OWN_WINDOWS, PARAMS_FIRST, REQUESTS, unfilled, type AskContext } from './dialogs/asks'
import { FORMS, choiceName, formSchema, type Here } from './dialogs/forms'
import { ReviewTab, REVIEW_OWN } from './ribbon/ReviewTab'
import { ReadModeBar } from './ReadModeBar'
import { TableDesignGroups, TableLayoutGroups, TABLE_DESIGN_OWN, TABLE_LAYOUT_OWN } from './ribbon/TableGroups'
import { flowLabels } from './flowLabels'
import { LayoutOptionsButton, LayoutOptionsPanel, PictureArrangeGroup, buttonPlace } from './LayoutOptions'
import { NO_SUGGESTIONS, SuggestionActions, SuggestionsOf } from './SuggestionActions'

const NO_PAGES: RasterRect[] = []
const NO_PLACES: CommentPlaces = { threads: [], located: [] }

/**
 * Cmd+H is the system's Hide on a Mac, so the engine's Replace key runs nothing; Replace is
 * Ctrl+H (the editor frame's off a Mac, keys.ts on a Mac). The engine binds Escape to Collapse
 * Selection; the text tool runs it when there is a selection, and as a frame shortcut it would take
 * every Escape, so Escape could never close the find bar.
 */
const hiddenShortcut = (command: string) => command === 'select.collapse' || command === 'edit.replace'

/**
 * Buttons the generated tabs leave out: what they run is an agent's query (a list) with nothing a
 * person would see, or needs a service Kition does not have (the button census).
 * The commands stay, for agents and the command search.
 */
const HIDDEN_FROM_RIBBON = ['theme.list', 'research.open', 'mailMerge.matchFields']

/**
 * The engine's anchors (a selected object's handles) drawn round: paper inside, the engine's
 * colour as the ring.
 */
const OVERLAY_STYLE = { anchor: { shape: 'circle', ringWidth: 1.5 } } as const

/** The command palette's key in this kit (Cmd+Shift+P is Font Size's). */
const PALETTE_KEY = 'Cmd+Alt+Shift+P'

const TABS = ['home', 'insert', 'draw', 'design', 'layout', 'references', 'mailings', 'review', 'view'] as const
/** The commands that read a file the person chooses, and nothing else: grey where the host has no picker for them. */
const FILE_COMMANDS: ReadonlySet<string> = new Set(['object.insert', 'text.insertFromFile', 'file.compare', 'file.combine'])

const TAB_MENUS: Record<string, string> = { home: 'Home', insert: 'Insert', draw: 'Draw', design: 'Design', layout: 'Layout', references: 'References', mailings: 'Mailings', review: 'Review', view: 'View' }

/**
 * The File menu's own rows (KitCommon CM-S1, its fourth group): the engine's File commands that are
 * neither the host's (New, Open, Save, Save As, Close) nor shared (Export…, Print…, Properties…,
 * which `fileTab` places), by their submenu: Options.
 * The engine's Info commands have no rows: the file's facts are in Properties…, protecting it is
 * Review › Restrict Editing and its versions are the host's Version History; the commands stay for
 * agents and the command palette.
 */
/**
 * The File menu's rows for the document's other format (the kit's own, not engine commands): with
 * a `.docx` open, Save as Kition Document writes a `.kdoc` beside it; with a `.kdoc` open, Export ›
 * Word Document writes a `.docx` (its pictures in `word/media/`, its comments as Word comments,
 * with the document id). After Save as Kition Document the host opens the `.kdoc` in this tab;
 * after an export the document open stays as it is. Each is the extension it writes.
 */
const COPY_ROWS: ReadonlyMap<string, string> = new Map([
  ['file.saveAsKdoc', 'kdoc'],
  ['file.exportDocx', 'docx'],
])

/** The list buttons, on or off as the selected paragraphs are. */
const LIST_SWITCHES: ReadonlySet<string> = new Set(['paragraph.bullets', 'paragraph.numbering', 'paragraph.multilevel'])

/** The copy rows for the document at `path`: by its extension. */
export function copyRows(path: string, t: (key: string) => string): FileMenuRow[] {
  const ext = path.slice(path.lastIndexOf('.') + 1).toLowerCase()
  if (['docx', 'docm', 'dotx', 'dotm'].includes(ext)) return [{ label: t('saveAsKdoc'), command: 'file.saveAsKdoc' }]
  if (ext === 'kdoc') return [{ menu: 'Export', label: t('exportAs'), rows: [{ label: t('wordDocument'), command: 'file.exportDocx' }] }]
  return []
}

const SHARED_FILE_ROWS = ['file.import', 'file.place', 'file.saveCopy', 'file.export', 'file.print', 'file.properties']
function ownFileRows(commands: readonly { id: string; title: string; menu?: string[] | null }[], phrase: Phrases): FileMenuRow[] {
  const rows: FileMenuRow[] = []
  const submenus = new Map<string, FileMenuRow[]>()
  for (const command of commands) {
    const menu = command.menu ?? []
    if (menu[0] !== 'File' || menu[1] === 'Info' || HOST_FILE_COMMANDS.includes(command.id) || SHARED_FILE_ROWS.includes(command.id)) continue
    const row = { label: phrase(command.title), command: command.id }
    const under = menu[1] && menu[1] !== 'Save As' ? menu[1] : null
    if (!under) {
      rows.push(row)
      continue
    }
    if (!submenus.has(under)) {
      const inner: FileMenuRow[] = []
      submenus.set(under, inner)
      rows.push({ menu: under, label: phrase(under), rows: inner })
    }
    submenus.get(under)?.push(row)
  }
  return rows
}

// Commands offered by Doc's viewer in the ribbon, command palette and shortcut list.
const READING_COMMANDS = new Set([
  'edit.copy', 'edit.selectAll', 'edit.find', 'edit.advancedFind', 'edit.goto', 'file.wordCount',
  'file.export', 'file.print', 'file.saveCopy', 'file.properties', 'change.next', 'change.previous',
  'change.markup', 'change.showMarkup', 'table.selectTable', 'table.selectRow', 'table.selectCell',
  'footnote.next', 'footnote.show',
])
function viewerCommand(id: string, commenter: boolean, commentsAvailable: boolean, threads: number) {
  if (id === 'view.comments') return commentsAvailable
  if (id === 'comment.next' || id === 'comment.previous') return threads > 0
  if (commenter && (manifest.collaboration.comments.commands.includes(id) || id === 'edit.undo' || id === 'edit.redo')) return true
  return READING_COMMANDS.has(id) || id.startsWith('caret.') || id.startsWith('select.') ||
    (id.startsWith('view.') && !['view.stylesPane', 'view.marks', 'view.ruler', 'view.gridlines'].includes(id))
}

/**
 * A new thread being written by hand: whether New Comment selected the word at the caret for it,
 * whether it was sent, whether its field has gone, whether the caret was put after its text, and
 * how many threads the document had when it started.
 */
type Writing = { word: boolean; sent: boolean; ended: boolean; collapsed: boolean; threads: Promise<number | null> }

/** How many threads `comment.list` lists, or null when it answers nothing. */
async function countThreads(query: <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>) {
  const answer = await query<unknown>('comment.list').catch(() => null)
  const list = Array.isArray(answer) ? answer : (answer as { threads?: unknown } | null)?.threads
  return Array.isArray(list) ? list.length : null
}

/**
 * Selects the word at the caret without the spaces after it (`select.word`, then its end moved back
 * over them, while `wanted`): the text `comment.add` comments on when nothing is selected. Answers
 * whether a word is selected now.
 */
async function selectWordAtCaret(editor: { run: (id: string, params?: Record<string, unknown>) => Promise<string | null>; query: <R>(id: string, params?: Record<string, unknown>) => Promise<R | null> }, wanted: () => boolean) {
  try {
    await editor.run('select.word')
    type Place = { story: unknown; path: unknown; off: number }
    const selection = await editor.query<{ text?: string; anchor?: Place; focus?: Place }>('file.selection')
    const text = selection?.text ?? ''
    const { anchor, focus } = selection ?? {}
    if (!text.trim() || !anchor || !focus) return false
    // The spaces after the word, in bytes of its text (one each).
    const spaces = text.length - text.trimEnd().length
    if (spaces > 0 && focus.off >= anchor.off && wanted()) await editor.run('select.range', { anchor, focus: { ...focus, off: focus.off - spaces } })
    return true
  } catch {
    return false
  }
}

/** The room kept over a heading the navigation pane shows, in CSS pixels. */
const HEADING_ROOM = 24

/** A commenter's session (read-only content, comments allowed; Kit UI protocol `document.comments`). */
function commenting(host: HostConnection) {
  return host.readOnly === true && host.init.document.comments?.canComment === true
}

/**
 * The status bar's zoom (KitCommon CM-S2): − and + go 10 points at a time to a multiple of 10,
 * 10%–500%, the percentage's menu has Fit (the current page whole), Fit Width, Actual Size and
 * 200%, 100%, 75%; − and + keep their test ids. The ribbon's zoom commands and the palette drive the
 * same view (`commands: 'frame'`); Cmd+0, Cmd+= and Cmd+- are this kit's own keys (keys.ts).
 */
/** How long the document rests after an edit before its assets are handed over (assets.ts). */
const ASSET_REST_MS = 250

const ZOOM_CONTROL: ZoomControlOptions = { presets: [2, 1, 0.75], min: MIN_ZOOM, max: MAX_ZOOM, step: 'tens', testIds: { out: 'doc-zoom-out', in: 'doc-zoom-in' }, commands: 'frame' }

/** `assets`: the open document's assets, for what writes its file (main.tsx). */
export function App({ host, phrase, assets }: { host: HostConnection; phrase: Phrases; assets: PageAssets }) {
  const t = useMemo(() => createKitStrings(CATALOGS, host.init.locale), [host])
  // A commenter's session stays read-only: kit-editor runs only the manifest's comment commands, and
  // the engine writes comments and refuses every other edit itself (`setCommentOnly`).
  const readOnly = host.readOnly === true
  const commenter = commenting(host)
  const engine = useMemo(() => engineManifest(host), [host])
  const leased = useDocLeases(host, useKitSession(host, engine, describe, { agentLeaseScope }), t)
  const { doc, change, state } = leased
  // The document's pictures and kept parts in the host's asset store (assets.ts): kept there once,
  // and the engine handed the bytes of those it shows and lacks, at open and after every change.
  const assetStore = useMemo<AssetStore>(
    () => ({ keeps: () => hostKeepsAssets(host), put: (bytes, mime, name) => putAsset(host, bytes, mime, name), get: (ref) => getAsset(host, ref) }),
    [host],
  )
  // Bytes handed over change what the pages show: the editor takes the engine's new state.
  const showAssets = useRef(leased.tool)
  showAssets.current = leased.tool
  const docAssets = useMemo(
    () =>
      doc
        ? new DocAssets(
          assetStore,
          {
            assets: async () => JSON.parse(await doc.invoke<string>('assets')) as Array<{ ref: string; mime: string }>,
            bytes: (ref) => doc.invoke<Uint8Array>('assetBytes', ref),
            wanted: async () => JSON.parse(await doc.invoke<string>('wantedAssets')) as string[],
            give: (ref, bytes) => doc.invoke<boolean>('addAsset', ref, bytes),
            lacking: async (refused, written, of) => JSON.parse(await doc.invoke<string>('lacking', JSON.stringify(refused), written, of && JSON.stringify(of))) as LeftOut,
          },
          assets.wait,
          () => showAssets.current('tool', [], true),
        )
        : null,
    [assetStore, assets, doc],
  )
  const settleTool = leased.tool
  // What is written out waits for the pictures on their way, for a while: a save, a file or a print
  // that holds them.
  const loadAssets = useCallback(async () => void await docAssets?.beforeSave(), [docAssets])
  assets.open = docAssets && { assets: docAssets, load: loadAssets }
  const { run: runNow, save: saveNow, saveCheckpoint: checkpointNow } = leased
  // The engine's requests wait in the tool's next answer: asked for after a run that may make one.
  const refreshTools = useRef<() => void>(() => undefined)
  const run = useMemo<typeof runNow>(() => {
    const waiting = waitsForAssets(runNow, loadAssets)
    return async (command, ...rest) => {
      const answer = await waiting(command, ...rest)
      // The export dialog and the copies run it here: what the file does not hold is such a request.
      if (command === 'file.export') refreshTools.current()
      return answer
    }
  }, [loadAssets, runNow])
  const save = useCallback<typeof saveNow>((options) => assets.saves.own(saveNow, options?.auto === true, options?.always === true), [assets, saveNow])
  const saveCheckpoint = useCallback<typeof checkpointNow>((checkpoint) => assets.saves.after(() => checkpointNow(checkpoint)), [assets, checkpointNow])
  const session = { ...leased, run, save, saveCheckpoint }
  const ownEditor = useKitEditorState(session, host, t, 'doc', phrase)
  // The KDM state's version (an edit, a peer's batch): the assets are what the KDM state names. A click
  // or a selection move changes the revision but not this. Without a KDM state the file holds its
  // own bytes, and they are kept once the KDM state is made (a save that stores it, a shared edit).
  const assetContent = doc?.info.kdmState?.join(',') ?? 'none'
  useEffect(() => {
    if (!docAssets) return undefined
    const sync = () => void docAssets.sync().catch(() => undefined)
    // At once for the document as it opens; after an edit, once the typing rests.
    if (assetContent === 'none') {
      sync()
      return undefined
    }
    const rest = window.setTimeout(sync, ASSET_REST_MS)
    return () => window.clearTimeout(rest)
  }, [assetContent, docAssets])
  // A document whose file alone was copied or mailed opens without its pictures: the person is told
  // once, before they work on it or send it on, and how it comes with them. The notice goes when they came.
  useEffect(() => {
    let open = true
    void docAssets?.notHere(host.init.document.path).then(async (left) => {
      if (!open || !left) return
      const { title, description } = openedElsewhere(t, left)
      const notice = toast('warning', title, description)
      await docAssets.allHere()
      toast.dismiss(notice)
    }).catch(() => undefined)
    return () => {
      open = false
    }
  }, [docAssets, host, t])
  // A damaged file opens without what could not be read of it: the person is told what, once.
  const toldUnread = useRef('')
  useEffect(() => {
    void doc?.invoke<string>('unreadParts').then((unread) => {
      const names = JSON.parse(unread) as string[]
      if (!names.length || toldUnread.current === unread) return
      toldUnread.current = unread
      const { title, description } = openedWithout(t, names)
      toast('warning', title, description)
    }).catch(() => undefined)
  }, [doc, t])
  // So does one nested deeper than the document keeps: the person is told how much, once for each opening.
  const toldFlattened = useRef(new WeakSet<object>())
  useEffect(() => {
    if (doc) void tellFlattened(toldFlattened.current, doc, t, (title, description) => toast('warning', title, description)).catch(() => undefined)
  }, [doc, t])
  // A font given late (src/fonts.ts) lays the document out again: the canvas draws it, and the
  // editor takes the new pages (their count, the caret) from the engine.
  useEffect(() => doc?.onResources(() => void settleTool('tool', [], true)), [doc, settleTool])
  // Select All keeps the view where it is: the caret it leaves at the end of the document does not
  // bring the last page into view, until the person's next key or press.
  const holdView = useRef(false)
  // A table just made from Insert: the ribbon goes to its Table Design tab once it shows. A caret
  // only moved into a table leaves the tab where it is.
  const tableMade = useRef(false)
  // The editor's own runs (the ribbon, the keys table, dialogs) are the person's moves: the view
  // follows the caret after them (followCaret.ts).
  const personActed = useRef<(now?: boolean) => void>(() => undefined)
  // What the dialogs a person asks for open (dialogs/asks.ts); filled in below, once the parts exist.
  const asks = useRef<AskContext | null>(null)
  // What the commands' buttons are greyed by beyond the engine's own conditions.
  const greyed = useRef<(id: string) => boolean>(() => false)
  // A run the editor does its own way first (Next Footnote with none), and what follows a run (a notice).
  const special = useRef<(id: string, params?: Record<string, unknown>, options?: KitRunOptions) => Promise<string | null> | null>(() => null)
  const afterRun = useRef<(id: string, answer: Promise<string | null>) => void>(() => undefined)
  // The comment thread a form is about, and what the command it runs is given beside the form's fields.
  const threadHere = useRef<string | null>(null)
  const beside = useRef<{ id: string; start: Record<string, unknown>; values: Record<string, unknown> } | null>(null)
  // What the document has now of what the forms set, and the editor's words, as the last drawing of the editor has them.
  const presentValues = useRef<PresentValues | null>(null)
  const translate = useRef(t)
  translate.current = t
  const [threadCount, setThreadCount] = useState(0)
  const [commentsAvailable, setCommentsAvailable] = useState(false)
  const editor = useMemo(() => {
    const offered = (id: string) => !readOnly || viewerCommand(id, commenter, commentsAvailable, threadCount)
    const ownWindow = (id: string, params?: Record<string, unknown>) => {
      const own = OWN_WINDOWS[id]
      if (!own || !asks.current || !unfilled(params, own.fills)) return false
      own.open(asks.current)
      return true
    }
    // The command's form (dialogs/forms.ts): its fields of the schema, from what the document has now. What the caller gives
    // that no field shows (the clipboard's words for Paste Special) goes with the form's answer.
    const showForm = (id: string, given: Record<string, unknown> = {}) => {
      const form = FORMS[id]
      const command = ownEditor.byId.get(id)
      if (!form || !command || !ownEditor.enabled(id)) return false
      const here: Here = { thread: threadHere.current, now: presentValues.current, given, own: holdsOwnCopy(given.text) }
      const show = (values: Record<string, unknown> | null) => {
        if (!values) return
        // Of what the document has, only the thread a comment's form is about.
        const kept = { ...(values.id === undefined ? {} : { id: values.id }), ...given }
        const start = Object.fromEntries(Object.entries({ ...values, ...given }).filter(([name]) => name in form.fields))
        beside.current = { id, start, values: Object.fromEntries(Object.entries(kept).filter(([name]) => !(name in form.fields))) }
        const schema = formSchema(command.schema ?? {}, form, start, form.offers?.(here))
        for (const [name, value] of Object.entries((here.now && form.hints?.(here.now)) ?? {})) schema[name] = { ...(schema[name] as object), description: translate.current('formNow', { value }) }
        ownEditor.setDialog({ ...command, schema }, Object.fromEntries(Object.entries(start).filter(([, value]) => value != null)))
      }
      if (form.now) void ownEditor.query<Record<string, unknown>>(form.now, {}).then((now) => now && show({ ...(form.from?.(now) ?? now), id: undefined }))
      else if (form.values) void form.values(ownEditor.query, here).then(show)
      else show({})
      return true
    }
    const ask: typeof ownEditor.ask = (id, values) => {
      if (!offered(id)) return
      if (!ownWindow(id, values) && !showForm(id, values)) ownEditor.ask(id, values)
    }
    const run: typeof ownEditor.run = (id, params, options) => {
      if (!offered(id)) {
        // Ignore a shortcut asking for an editing window. A direct edit still gets
        // the shell's read-only notice.
        const dialog = OWN_WINDOWS[id]
        if (dialog && unfilled(params, dialog.fills)) return Promise.resolve(null)
        if (ownEditor.byId.get(id)?.mutates) return ownEditor.run(id, params ?? {}, options)
        return Promise.resolve(null)
      }
      if (id === 'edit.selectAll') holdView.current = true
      if (id === 'table.insert' || id === 'table.quick' || id === 'table.fromText') tableMade.current = true
      personActed.current()
      if (ownWindow(id, params)) return Promise.resolve(null)
      // The answer of the form that is open (nothing of it filled in, too), with what goes beside it.
      const form = beside.current?.id === id && ownEditor.dialog?.command.id === id ? beside.current : null
      if (form) {
        const send = FORMS[id]?.send
        const filled = send ? send(params ?? {}, form.start) : params
        // Nothing of it changes anything.
        if (filled === null) return Promise.resolve(null)
        params = { ...form.values, ...filled }
      } else if (PARAMS_FIRST.has(id) && unfilled(params, [])) {
        if (!showForm(id)) ownEditor.ask(id)
        return Promise.resolve(null)
      }
      const own = special.current(id, params, options)
      if (own) return own
      const answer = ownEditor.run(id, params, options)
      if (ASKING.has(id)) void answer.then(() => refreshTools.current())
      afterRun.current(id, answer)
      return answer
    }
    /** Whether the person may run it at all, whatever is selected (the comments panel's Accept is on its own thread). */
    const may = (id: string) => offered(id) && (COPY_ROWS.has(id) || ownEditor.enabled(id))
    const enabled = (id: string) => may(id) && !greyed.current(id)
    const commands = ownEditor.commands.filter(({ id }) => !NOT_OFFERED.has(id) && offered(id))
    return { ...ownEditor, commands, run, ask, enabled, may }
  }, [ownEditor, readOnly, commenter, commentsAvailable, threadCount])
  // Select All holds the view until the person's next key (but Cmd+A itself) or press.
  useEffect(() => {
    const release = (event: Event) => {
      if (event instanceof KeyboardEvent && (event.key === 'a' || event.key === 'A' || event.code === 'KeyA') && (event.metaKey || event.ctrlKey)) return
      holdView.current = false
    }
    document.addEventListener('keydown', release, true)
    document.addEventListener('pointerdown', release, true)
    return () => {
      document.removeEventListener('keydown', release, true)
      document.removeEventListener('pointerdown', release, true)
    }
  }, [])
  // Escape cancels first (KitPointer 4.4): the text tool takes Escape only while the engine has
  // something for it to cancel (`escape`: a gesture, a shape chosen to draw, a selection). Any
  // other Escape is left untaken, for the find bar and the frame.
  // The header's and footer's labels while one of them is edited, in the person's language.
  const drawOverlay = useMemo(() => flowLabels((area) => t(area === 'header' ? 'flowHeader' : 'flowFooter')), [t])
  // The text tool runs in a component of its own, its answers in a store only the canvas follows
  // (toolsStore.tsx): the editor gets the tools as one object.
  const toolsStore = useMemo(() => createToolsStore(), [])
  const tools = useMemo(() => toolsProxy(toolsStore), [toolsStore])
  const toolOptions: Parameters<typeof EngineToolsHost>[0]['options'] = {
    initial: readOnly ? HAND_TOOL.id : 'text',
    initialTakesText: !readOnly,
    hostTools: {},
    overlayStyle: OVERLAY_STYLE,
    drawOverlay,
    escapable: () => latestEscape.current,
    // A dialog the engine asks for (its `ui_requests`, the binding's tool requests): dialogs/asks.ts.
    onDialog: (name, params) => {
      const open = REQUESTS[name]
      if (open && asks.current) open(asks.current, params && typeof params === 'object' ? (params as Record<string, unknown>) : {})
    },
  }
  const latestEscape = useRef(false)
  latestEscape.current = state?.escape === true
  presentValues.current = state?.now ?? null
  refreshTools.current = tools.refresh
  // Keys typed while the engine is still answering go in together (typing.ts).
  const typingTools = useTypingBursts(tools, { doc, pending: session.pending, inOrder: session.inOrder, settle: () => session.tool('tool', [], true) }, host.readOnly !== true && !host.init.capabilities.includes('lease'))
  const canvas = useRef<KitCanvasHandle>(null)
  useEngineBackdrop(doc, canvas)
  const canvasSize = useCallback(() => {
    const view = canvas.current?.view()
    return view ? { width: view.width, height: view.height } : null
  }, [])
  // The keyboard is the text's from the moment the document opens, and comes back to it when what
  // had it goes away (the find bar, a dialog): focus.ts.
  useKeyboardFallback()
  useEffect(() => {
    if (!doc) return undefined
    let frame = 0
    let tries = 0
    const take = () => {
      if (textInput()) takeKeyboardOnOpen()
      else if (tries++ < 120) frame = window.requestAnimationFrame(take)
    }
    take()
    return () => window.cancelAnimationFrame(frame)
  }, [doc])
  const viewMemory = useRef<RasterView | null>(null)
  const [zoom, setZoom] = useState(1)
  const [canvasHeight, setCanvasHeight] = useState(0)
  const lastCanvasView = useRef<KitCanvasView | null>(null)
  // The page the status bar names: it follows the view as the person scrolls, the caret as it moves.
  const [statusPage, setStatusPage] = useState(0)
  useEffect(() => {
    if (state) setStatusPage(pageInView(state.pages, state.caret, state.page, lastCanvasView.current))
  }, [state])
  const [tab, setTab] = useState('home')
  // The comment threads' places on the pages, the one selected in the comments panel, how many
  // there are, and the selection's line for a host's Comment button (CommentMarks.tsx).
  const [places, setPlaces] = useState<CommentPlaces>(NO_PLACES)
  const [selectedThread, setSelectedThread] = useState<string | null>(null)
  const [ownComment, setOwnComment] = useState(false)
  threadHere.current = selectedThread
  // A thread's suggested change (`comment.add`'s `suggest`), with Accept and Reject for a person the
  // engine lets decide it (an editor; not a commenter or a reader); read by SuggestionsOf below.
  const [suggestions, setSuggestions] = useState(NO_SUGGESTIONS)

  // The editor's reads after each change, at once (queries.tsx): the formatting and the view follow
  // the caret, the styles and the threads the document.
  const presenceShared = host.init.capabilities.includes('presence')
  const reads = useEngineReads(doc, change.revision, presenceShared)
  // Presence (Kit UI protocol section 7e): this person's caret and selection as KDM state text
  // positions, and the other people's placed on these pages (`presence.ts`).
  const shared = useReads(reads, (answers) => answers.presence)
  const local = useMemo(() => {
    const presence = sharedPresence(shared)
    const anchor = textPosition(shared?.anchor)
    return presence?.caret && anchor ? { ...presence, textRange: { anchor, focus: presence.caret } } : presence
  }, [shared])
  const pages = state?.pages ?? NO_PAGES
  const panBounds = useMemo(() => pagePanBounds(pages, canvasHeight, zoom), [pages, canvasHeight, zoom])
  const commentMarks = useMemo(() => marksOf(places, pages, selectedThread), [pages, places, selectedThread])
  // What moves a comment's place: the document's content and its pages, not the caret or a click.
  const pagesKey = useMemo(() => pages.map((page) => JSON.stringify(page)).join('|'), [pages])
  const placesRevision = `${state?.documentRevision ?? ''}#${pagesKey}`

  // The view follows the caret after the person's own key, press or command, at the same zoom, only
  // as far as shows its line (followCaret.ts). A caret pushed on by an agent's or the host's edit
  // does not move the person's view, nor does Select All.
  const page = state?.pages[state.page]
  // The whole document selected (Select All, three clicks in the selection bar) holds the view too.
  const allSelected = useRef(false)
  allSelected.current = state?.all === true
  const holding = useCallback(() => holdView.current || allSelected.current, [])
  personActed.current = useFollowCaret({ canvas, caret: state?.caret, editedBy: session.editedBy, held: holding })
  // A thread chosen in the comments panel (with the mouse or the keys) or by its mark: the panel's
  // `comment.goto` selects its text, and the view goes there as after the person's own move. The
  // selection is how Doc shows the place (the text selected, its mark the selected one).
  useEffect(() => {
    if (selectedThread) personActed.current(true)
  }, [selectedThread])
  // A press on a thread in the panel, the thread already the selected one (its text selected, the
  // view scrolled away since): the view goes back to it all the same.
  useEffect(() => {
    const press = (event: MouseEvent) => {
      if (event.target instanceof Element && event.target.closest('.kui-comments-panel .kui-comment-thread:not([data-new])')) personActed.current(true)
    }
    document.addEventListener('click', press, true)
    return () => document.removeEventListener('click', press, true)
  }, [])

  // An input method composes in the text at the caret, its candidate window under the line
  // (inputMethod.ts).
  const placeInput = useInputMethod({
    composer: {
      invoke: doc && !readOnly ? (method, ...args) => doc.invoke(method, ...args) : null,
      inOrder: session.inOrder,
      settle: () => session.tool('tool', [], true),
      refresh: () => tools.refresh(),
    },
    canvas,
    at: readOnly ? null : state?.inputAt,
  })

  // A heading chosen in the navigation pane: the caret goes to its start, and the view after it,
  // the heading near the top. The view moves once the caret's new place is known.
  const [headingShown, setHeadingShown] = useState(0)
  const showHeading = (block: number) => {
    void editor.run('caret.set', { pos: { story: 'body', path: [block], off: 0 } }).then((answer) => {
      if (answer !== null) setHeadingShown((shown) => shown + 1)
    })
  }
  useEffect(() => {
    const view = canvas.current?.view()
    if (headingShown && view && state?.caret) canvas.current?.panTo(view.x, state.caret.top - HEADING_ROOM / view.zoom)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once for each heading chosen
  }, [headingShown])

  // The zoom (zoom.ts, ZoomControl.tsx): the status bar, View › Zoom, and the frame's Fit.
  const zoomActions: ZoomActions = {
    zoom,
    zoomTo: (to) => {
      if (canvas.current) zoomKeepingMiddle(canvas.current, to)
    },
    pageWidth: () => {
      if (page) canvas.current?.show(pageWidthArea(page))
    },
    onePage: () => {
      if (page) canvas.current?.show(wholePage(page))
    },
  }

  // The system clipboard (clipboard.ts): Copy and Cut from the keys and the ribbon; Cmd+V is the
  // browser's paste event, which carries the clipboard without asking for permission.
  const clipEditor: ClipboardEditor = { run: (command, params) => editor.run(command, params), enabled: editor.enabled, ask: editor.ask, t }
  const clipboard = (action: 'copy' | 'cut' | 'paste' | 'pasteText' | 'pasteSpecial') => {
    if (readOnly && (action !== 'copy' || !editor.enabled('edit.copy'))) return
    if (action === 'copy' || action === 'cut') void copySelection(clipEditor, action === 'cut', (state?.selected ?? 0) > 0 || state?.shape != null || (readOnly && (state?.picture != null || state?.chart != null)) || editor.enabled('edit.cut'))
    else void pasteFromClipboard(clipEditor, action === 'paste' ? 'keep' : action === 'pasteText' ? 'text' : 'special')
  }
  const latestClip = useRef(clipEditor)
  latestClip.current = clipEditor
  useEffect(() => {
    if (readOnly) return
    const inText = (target: EventTarget | null) => target instanceof HTMLTextAreaElement && target.classList.contains('kui-text-sink')
    // Cmd+V in the text goes on to the browser, which pastes: the editor's shortcuts do not see it
    // (they would prevent the paste event).
    // A browser that pastes nothing on the key (no paste event follows it) still pastes, from the
    // clipboard API or the engine's own copy.
    let unpasted = 0
    const onKey = (event: globalThis.KeyboardEvent) => {
      const command = event.metaKey || event.ctrlKey
      if (!command || (event.metaKey && event.ctrlKey) || event.shiftKey || event.altKey || !(event.code === 'KeyV' || event.key.toLowerCase() === 'v') || !inText(event.target) || event.isComposing) return
      event.stopPropagation()
      window.clearTimeout(unpasted)
      const pressed = performance.now()
      unpasted = window.setTimeout(() => {
        if (!pastedSince(pressed)) void pasteFromClipboard(latestClip.current, 'keep')
      }, 100)
    }
    const onPaste = (event: ClipboardEvent) => {
      if (!inText(event.target) || !event.clipboardData) return
      window.clearTimeout(unpasted)
      event.preventDefault()
      void pasteClip(latestClip.current, clipOf(event.clipboardData), 'keep')
    }
    window.addEventListener('keydown', onKey, true)
    document.addEventListener('paste', onPaste, true)
    return () => {
      window.clearTimeout(unpasted)
      window.removeEventListener('keydown', onKey, true)
      document.removeEventListener('paste', onPaste, true)
    }
  }, [readOnly])

  // The right-click menu (ContextMenu.tsx): the engine settles the selection for the press (in the
  // editor's input order, after the presses before it) and says what the menu is for; it opens at
  // the pointer, or from the keyboard at the caret's foot.
  const [menu, setMenu] = useState<OpenMenu | null>(null)
  const closeMenu = useCallback(() => setMenu(null), [])
  const latestMenu = useRef({ session, tools })
  latestMenu.current = { session, tools }
  const openMenu = (client: { x: number; y: number } | null) => {
    const { session: now } = latestMenu.current
    const engine = now.doc
    const handle = canvas.current
    const shown = handle?.view()
    const surface = document.querySelector<HTMLCanvasElement>('[data-testid=kit-canvas-surface]')
    if (!engine || !shown || !surface || !(shown.zoom > 0)) return
    const box = surface.getBoundingClientRect()
    const point = client ? { x: shown.x + (client.x - box.left) / shown.zoom, y: shown.y + (client.y - box.top) / shown.zoom } : null
    void now
      .inOrder(async () => {
        const answer = await engine.invoke<string>('contextMenu', point?.x ?? Number.NaN, point?.y ?? Number.NaN, shown.zoom)
        // A settled tool call brings the editor's state up to date (the selection may have moved).
        await now.tool('tool', [], true)
        return answer
      })
      .then((raw) => {
        latestMenu.current.tools.refresh()
        const answer = JSON.parse(raw) as MenuAnswer
        const view = canvas.current?.view() ?? shown
        const at = client ?? (answer.at ? { x: box.left + (answer.at[0] - view.x) * view.zoom, y: box.top + (answer.at[1] - view.y) * view.zoom } : { x: box.left + 40, y: box.top + 40 })
        setMenu({ ...answer, client: at })
      })
      .catch(() => undefined)
  }
  // The paste options button (PasteOptions.tsx): a choice pastes the last paste again another way
  // in its place (the binding's `repaste`, one undo step), in the input order.
  const pasteAgain = (choice: PasteChoice) => {
    const pasted = state?.pasted
    if (!pasted) return
    const clip = pastedClip() ?? { text: '', html: '', image: null }
    personActed.current()
    if (choice === 'special') {
      // Paste Special's dialog replaces what was pasted: it is selected first.
      void editor.run('select.range', { anchor: pasted.from, focus: pasted.to }).then(() => pasteClip(clipEditor, clip, 'special'))
      return
    }
    const [command, params] = pasteCommand(clip, choice)
    const { session: now } = latestMenu.current
    const engine = now.doc
    if (!engine) return
    void now
      .inOrder(async () => {
        await engine.invoke<string>('repaste', command, JSON.stringify(params))
        await now.tool('tool', [], true)
      })
      .then(() => latestMenu.current.tools.refresh())
      .catch((error: unknown) => void toast('error', t('pasteFailed'), error instanceof Error ? error.message : String(error)))
  }
  // The floating toolbar over text selected with the mouse (FloatingBar.tsx): all of it for an
  // editor, Copy and the comment buttons for a commenter, none for a reader.
  const floating = useFloatingBar({ state, pending: session.pending, canvas, mode: !readOnly ? 'edit' : commenter ? 'comment' : 'none' })

  // New Comment (Cmd/Ctrl+Alt+M, the editor frame's key; Review, Insert, the right-click menu, the floating toolbar): the
  // comments panel's new thread on the selection, which takes the keyboard; the text stays selected.
  const newComment = () => void editor.run('comment.add')

  // Suggest a Change (the floating toolbar, the right-click menu): the box under the selection, on
  // the selection as it is now (SuggestBox.tsx).
  const [suggesting, setSuggesting] = useState<Suggesting | null>(null)
  const closeSuggest = useCallback(() => setSuggesting(null), [])
  const startSuggest = () => {
    void ownEditor.query<unknown>('comment.anchor').then((answer) => {
      const anchor = anchorOf(answer) as CommentAnchor | null
      const at = (answer as { at?: { page?: unknown; x?: unknown; y?: unknown; height?: unknown } } | null)?.at
      const index = typeof at?.page === 'string' ? Number(at.page.replace(/^page:/, '')) - 1 : -1
      const on = pages[index]
      if (!anchor?.quote || !on || typeof at?.x !== 'number' || typeof at.y !== 'number' || typeof at.height !== 'number') return
      setSuggesting({ anchor, line: { x: on.x0 + at.x, y: on.y0 + at.y, height: at.height } })
    })
  }

  // Layout Options (LayoutOptions.tsx): the panel by the selected picture, from its button or a
  // Wrap Text button; another object gets the command's parameters.
  const [layoutAt, setLayoutAt] = useState<{ x: number; y: number } | null>(null)
  const closeLayout = useCallback(() => setLayoutAt(null), [])
  const picture = state?.picture ?? null
  const openLayoutOptions = () => {
    const shown = canvas.current?.view()
    const surface = document.querySelector<HTMLCanvasElement>('[data-testid=kit-canvas-surface]')
    if (!picture || !shown || !surface) {
      ownEditor.ask('arrange.wrap')
      return
    }
    const box = surface.getBoundingClientRect()
    const { left, top } = buttonPlace({ ...shown, width: box.width, height: box.height }, picture)
    setLayoutAt({ x: box.left + left, y: box.top + top + 28 })
  }
  useEffect(() => {
    if (!picture) setLayoutAt(null)
  }, [picture])

  // The host's file picker for a picture, for the engine's request of it and Change Picture.
  const pickPicture = useRef<PickPicture>(() => undefined)
  asks.current = {
    dialog: openDialog,
    find: (replacing) => openFind(replacing),
    params: (command) => ownEditor.ask(command),
    showCaret: () => personActed.current(),
    pasteSpecial: () => clipboard('pasteSpecial'),
    picture: () => pickPicture.current('image.insert'),
    changePicture: () => pickPicture.current('image.change'),
    // The status bar's zoom menu.
    zoom: () => document.querySelector<HTMLButtonElement>('[data-testid=kit-zoom-menu]')?.click(),
    tell: (key) => void toast('info', t(key)),
    wordWithout: (macros, controls, lacks) => {
      const { title, description } = wordWithout(t, macros, controls, lacks)
      toast('warning', title, description)
    },
    close: () => host.close(),
    comment: () => void ownEditor.run('comment.add'),
    commentsPane: () => void ownEditor.run('view.comments'),
    layoutOptions: () => openLayoutOptions(),
    // Cmd+click on a link: the host opens web and mail addresses, after the person
    // confirms; a host that cannot, or another address, is said.
    openUrl: (url) => {
      if (!host.init.capabilities.includes('open-url') || !isOpenableUrl(url)) {
        toast('info', t('linkNotOpened'))
        return
      }
      host.peer.request('host/openUrl', { url }).catch(() => toast('info', t('linkNotOpened')))
    },
  }
  // Review's buttons on comments and tracked changes are grey when the document has none (REVIEW_OWN).
  const [revisions, setRevisions] = useState<number | null>(null)
  useEffect(() => {
    if (tab !== 'review' || !doc) {
      setRevisions(null)
      return undefined
    }
    let stale = false
    void ownEditor.query<unknown[]>('change.list').then((list) => {
      if (!stale) setRevisions(Array.isArray(list) ? list.length : null)
    })
    return () => {
      stale = true
    }
  }, [tab, doc, change.revision, ownEditor.query])
  // The suggestion Accept and Reject decide: the selected thread's, else the one the caret is in.
  const open = selectedThread != null && suggestions.has(selectedThread) && suggestions.get(selectedThread)?.outcome === undefined
  const suggested = open ? selectedThread : (state?.now?.suggestion ?? null)
  greyed.current = (id) => {
    if (state?.idle.includes(id)) return true
    if (REVIEW_OWN.comments.includes(id)) return threadCount === 0
    if (REVIEW_OWN.changes.includes(id)) return revisions === 0
    if (REVIEW_OWN.suggestion.includes(id)) return suggested == null
    if (REVIEW_OWN.thread.includes(id)) return selectedThread == null || (id === 'comment.edit' && !ownComment)
    if (id === 'image.change') return !host.init.capabilities.includes('pick-file')
    return FILE_COMMANDS.has(id) && host.kitFiles?.canPick !== true
  }
  special.current = (id, params, options) => {
    if (REVIEW_OWN.suggestion.includes(id) && suggested && unfilled(params, [])) return ownEditor.run(id, { id: suggested }, options)
    const extension = COPY_ROWS.get(id)
    if (extension) return doc ? writeCopy(extension) : Promise.resolve(null)
    // The list buttons are switches: the list every selected paragraph is in already comes off. The
    // command itself only makes the list, or takes it off with `off`.
    if (doc && LIST_SWITCHES.has(id) && params?.off === undefined) {
      // Asked and run in one step of the person's input: what is typed next goes into that list.
      const work = async () => {
        const off = await doc.invoke<boolean>('listChosenAgain', id, JSON.stringify(params ?? {})).catch(() => false)
        return ownEditor.run(id, off ? { off: true } : params, { ...options, inOrder: true })
      }
      return options?.inOrder ? work() : session.inOrder(work)
    }
    // Next Footnote, and Show Notes (which only lists them to an agent), go to the next note's
    // reference; with none in the text the caret stays, and they say so.
    if (id !== 'footnote.next' && id !== 'footnote.show') return null
    const where = () => ownEditor.query<{ anchor?: unknown; focus?: unknown }>('file.selection').then((selection) => JSON.stringify([selection?.anchor, selection?.focus]))
    return where().then(async (before) => {
      const answer = await ownEditor.run('footnote.next')
      if ((await where()) === before) toast('info', t('noNotes'))
      return answer
    })
  }
  /** The recipients of a mail merge from a file the person chose: the engine reads it, whatever its letters are written in, lent to it for the one run. */
  const readRecipients = async (file: ArrayBuffer) => {
    if (!doc) return null
    // A granted file's name for the engine (contract E15) begins so.
    const handle = 'fh_chosen-recipients'
    try {
      await doc.lendHandle(handle, file)
      return await session.run('mailMerge.recipients', { path: handle })
    } catch {
      toast('error', t('recipientsUnread'), t('recipientsUnreadHelp'))
      return null
    } finally {
      await doc.lendHandle(handle, null).catch(() => undefined)
    }
  }
  /** The document as a Word document: `file.export`, which also says what that does not hold. */
  const wordCopy = async () => {
    const answer = await session.run('file.export', { format: 'docx' })
    if (answer == null) throw new Error(t('copyNotMade'))
    return Uint8Array.from(atob((JSON.parse(answer) as { data: string }).data), (byte) => byte.charCodeAt(0))
  }
  /** Writes the document in `extension`'s format beside it, through the host, and says where. */
  const writeCopy = async (extension: string): Promise<string | null> => {
    if (!doc || !docAssets) return null
    try {
      const { path, name } = host.init.document
      // The copy holds the pictures, or names them (.kdoc) for a host that holds them all.
      await loadAssets()
      await completeForCopy(docAssets, extension === 'kdoc', (left) => copyWithout(t, left))
      const written = await host.exportFile(exportPath(path, name, extension), extension === 'docx' ? await wordCopy() : await doc.invoke<Uint8Array>('bytesAs', `document.${extension}`))
      toast('success', t('copyWritten', { name: written.slice(written.lastIndexOf('/') + 1) }))
      // Saved as the kit's own format: the person goes on in the new file, in this tab (the host
      // replaces the tab only for a file this frame just wrote; the .docx stays as last saved).
      if (extension === 'kdoc') void host.peer.request('host/open', { link: { path: `/${written}` }, placement: 'tab' }).catch(() => undefined)
      return JSON.stringify({ path: written })
    } catch (error) {
      toast('error', t('copyFailed'), error instanceof Error ? error.message : String(error))
      return null
    }
  }
  afterRun.current = (id, answer) => {
    const notice = NOTICES[id]
    void answer.then((done) => {
      const left = leftBy(id, done)
      if (left.length) toast('warning', t('leftAsMade'), leftText(left, t, host.init.locale))
      else if (notice && done != null) toast('success', t(notice))
    })
    // What these find shows nothing on the page: the spelling when there is nothing (more) to change, and the merge's check.
    if (id === 'spelling.check') void answer.then((done) => done && (JSON.parse(done) as { done?: boolean }).done === true && toast('success', t('spellingDone')))
    if (id === 'mailMerge.checkErrors') {
      void answer.then((done) => {
        if (!done) return
        const { ok, unknownFields = [], records = 0, reason } = JSON.parse(done) as { ok?: boolean; unknownFields?: string[]; records?: number; reason?: string }
        if (ok) toast('success', t(records ? 'mergeFits' : 'mergeNoList', { count: records }))
        else toast('warning', t('mergeDoesNotFit'), unknownFields.length ? t('mergeUnknownFields', { fields: unknownFields.join(', ') }) : reason)
      })
    }
  }

  // Find and Replace are the editor frame's bar (KitCommon CM-S7): `edit.find` and `edit.replace`
  // run without values open it. Mod+F puts the selected text in it, unless it is what the bar holds
  // already; Cmd+G, F3 and Cmd+Shift+G with the bar closed open it on the text searched for and go
  // on (the key goes on to the frame's next and previous once the bar is open).
  const [regex, setRegex] = useState(false)
  const hasFindMatch = useRef(false)
  const findOpen = useRef(false)
  const lastQuery = useRef('')
  const selectedText = state?.findSeed ?? ''
  // The match the bar left selected when it closed: opened again on it, the bar keeps its query.
  const closedOn = useRef<string | null>(null)
  const seedless = useRef(false)
  const findField = () => document.querySelector<HTMLInputElement>('[data-testid=doc-find-bar-input]')
  const openFind = (replacing: boolean) => {
    if (!replacing || !readOnly) void ownEditor.run(replacing ? 'edit.replace' : 'edit.find')
  }
  const findOptions: FindOptionsOfKit = {
    options: <RegexOption checked={regex} set={setRegex} />,
    params: () => ({ regex }),
    onMatch: (match) => {
      hasFindMatch.current = (match?.current ?? 0) > 0
      const left = matchesLeft(t, match)
      if (left) toast('info', left.title, left.description)
    },
    selectionText: () => {
      const text = selectedText
      if (seedless.current || !text || text === closedOn.current) return undefined
      return text === (findField()?.value ?? lastQuery.current) ? undefined : text
    },
    onOpenChange: (open) => {
      findOpen.current = open
      if (open) return
      lastQuery.current = findField()?.value ?? lastQuery.current
      closedOn.current = hasFindMatch.current ? selectedText : null
      // The keyboard goes back to the text, the last match selected.
      window.requestAnimationFrame(() => focusText())
    },
  }
  const latestOpenFind = useRef(openFind)
  latestOpenFind.current = openFind
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (findOpen.current || event.isComposing || event.altKey) return
      const mod = event.metaKey || event.ctrlKey
      const step = (mod && (event.code === 'KeyG' || event.key.toLowerCase() === 'g')) || (event.key === 'F3' && !mod && !event.shiftKey)
      if (!step || !lastQuery.current || document.querySelector('.kui-dialog-backdrop')) return
      seedless.current = true
      try {
        latestOpenFind.current(false)
      } finally {
        seedless.current = false
      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])
  // The editor's own keys are a table (keys.ts), each through the editor's ordered runs.
  const keyContext: KeyContext = {
    run: (command, params = {}) => void editor.run(command, params),
    ask: (command) => editor.ask(command),
    openFind,
    clipboard,
    // Page Up and Page Down go a screen (the canvas's height), the view with them, so the caret
    // keeps its place on the screen; with Cmd, to the page before or after.
    page: (direction, extend, screen) => {
      const command = direction > 0 ? 'caret.pageDown' : 'caret.pageUp'
      const handle = canvas.current
      const view = handle?.view()
      if (!screen || !handle || !view || !(view.zoom > 0) || view.height <= 0) {
        void editor.run(command, { extend })
        return
      }
      const distance = view.height / view.zoom
      handle.panTo(view.x, view.y + direction * distance)
      void editor.run(command, { extend, distance })
    },
    contextMenu: () => openMenu(null),
    selectAll: () => void editor.run(state?.selectsTable ? 'table.selectTable' : 'edit.selectAll'),
  }
  const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (readOnly) {
      if (keyMatches('Cmd+V', event)) return true
      // Nothing here takes Backspace, and WebKit then leaves the document: back a page, forward with Shift.
      if (event.key === 'Backspace' && !event.metaKey && !event.ctrlKey && !event.altKey) return true
      // The engine's text tool normally extends movement with Shift. Use the same
      // navigation commands and platform shortcuts while the editing tool is inactive.
      if (event.shiftKey && /^(Arrow(Left|Right|Up|Down)|Home|End)$/.test(event.key)) {
        const key = { ...event, key: event.key.replace(/^Arrow/, ''), shiftKey: false }
        const movement = editor.commands.find((c) => c.id.startsWith('caret.') && c.shortcut && keyMatches(c.shortcut, key))
        if (movement) {
          void editor.run(movement.id, { extend: true })
          return true
        }
      }
    }
    return pressKey(event, keyContext)
  }

  // The commands the editor has a window for never show their parameters dialog, whatever asked
  // for it (a ribbon tab's command list, the command search): the window opens instead.
  const askedFor = ownEditor.dialog?.command.id
  useLayoutEffect(() => {
    if (!askedFor || !asks.current) return
    const own = OWN_WINDOWS[askedFor]
    const values = ownEditor.dialog?.values
    if (own && unfilled(values, own.fills)) {
      ownEditor.setDialog(null)
      own.open(asks.current)
    } else if (FORMS[askedFor] && ownEditor.dialog?.command === ownEditor.byId.get(askedFor)) {
      // The command as it is, with every parameter an agent has: its form, in the person's words.
      ownEditor.setDialog(null)
      editor.ask(askedFor, values)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- per dialog asked for
  }, [ownEditor.dialog])

  // The names of a form's fields and of their choices, in the person's language.
  const commandDialog = useMemo<CommandDialogOptions>(
    () => ({
      label: (param, command) => {
        const field = FORMS[command.id]?.fields[param]
        return field ? t(field.label) : null
      },
      choice: (param, value, command) => {
        const field = FORMS[command.id]?.fields[param]
        return field ? choiceName(field, value, t, host.init.locale) : null
      },
    }),
    [host, t],
  )
  const contextTabs = state && !readOnly ? CONTEXT_TABS.filter((context) => context.when(editor.enabled, state)) : []
  const ribbons: Record<(typeof TABS)[number], ReactNode> = {
    home: <HomeTab onFind={openFind} onClipboard={clipboard} painter={state?.painter ?? null} />,
    insert: <InsertTab />,
    draw: <DrawTab />,
    design: <DesignTab exclude={HIDDEN_FROM_RIBBON} />,
    layout: <LayoutTab />,
    references: <ReferencesTab exclude={HIDDEN_FROM_RIBBON} />,
    mailings: <MailingsTab exclude={HIDDEN_FROM_RIBBON} kind={state?.now?.merge ?? 'normal'} />,
    review: <ReviewTab />,
    view: <ViewTab zoom={zoomActions} />,
  }
  // The File menu first (KitCommon CM-S1): Export…, Print… where the host prints, the kit's own
  // rows (Options), Properties….
  const documentPath = host.init.document.path
  const fileRows = useMemo(() => [...copyRows(documentPath, t), ...ownFileRows(editor.commands, phrase)], [documentPath, editor.commands, phrase, t])
  const fileMenuTab = fileTab(editor, { own: fileRows })
  // The command palette: Font Size holds the shared Cmd+Shift+P, so the palette has a key of this
  // kit's (PALETTE_KEY), in the list of shortcuts too.
  const palette = useRef<{ show: () => void } | null>(null)
  const frameKeys = useMemo(() => [{ key: PALETTE_KEY, run: () => palette.current?.show() }], [])
  const shortcutRows = useMemo(() => [{ group: t('paletteGroup'), label: t('commandPalette'), keys: [PALETTE_KEY] }], [t])
  const tabs: FrameTab[] = [
    fileMenuTab,
    ...TABS.map((id) => ({ id, label: phrase(TAB_MENUS[id]), view: id === 'review' || id === 'view', ribbon: ribbons[id] })),
    ...contextTabs.map((context) => ({
      id: context.id,
      label: context.label ? t(context.label) : phrase(context.menu),
      ribbon: context.id === 'equation' ? <EquationTab normalText={state?.equationNormalText === true} /> : (
        <>
          {context.id === 'shapeFormat' && state?.shape ? <DrawingFormatGroup ids={state.shapes?.length ? state.shapes : [state.shape]} testId="doc-drawing" /> : null}
          {context.id === 'chartDesign' && state?.chart ? <ChartDesignGroups id={state.chart} testId="doc-chart" /> : null}
          {context.id === 'tableDesign' ? <TableDesignGroups /> : null}
          {context.id === 'tableLayout' ? <TableLayoutGroups /> : null}
          {context.id === 'pictureFormat' ? <PictureArrangeGroup /> : null}
          {context.id === 'pictureFormat' ? <PictureAdjustGroup /> : null}
          {context.id === 'pictureFormat' ? <PictureStylesGroup /> : null}
          {context.id === 'pictureFormat' ? <PictureSizeGroup /> : null}
          <CommandTab
            menu={context.menu}
            extra={context.extra}
            omit={context.id === 'pictureFormat' ? ['Adjust'] : undefined}
            exclude={context.id === 'tableDesign' ? TABLE_DESIGN_OWN : context.id === 'tableLayout' ? TABLE_LAYOUT_OWN : context.id === 'pictureFormat' ? PICTURE_OFF : context.id === 'shapeFormat' && state?.shape ? SHAPE_OWN : undefined}
          />
        </>
      ),
    })),
  ]
  const activeTab = tabs.some((item) => item.id === tab) ? tab : 'home'
  const tableTabShown = contextTabs.some((context) => context.id === 'tableDesign')
  useEffect(() => {
    if (tableMade.current && tableTabShown) {
      tableMade.current = false
      setTab('tableDesign')
    }
  }, [tableTabShown, state])
  // A contextual tab that went (the caret left the table, the picture was let go) gives the ribbon
  // back to Home, so coming back in later does not switch to it.
  useEffect(() => {
    if (state && tab !== activeTab) setTab(activeTab)
  }, [state, tab, activeTab])
  // A picture selected brings its Picture Format tab; let go, the tab it came from comes back.
  // Another picture selected after it keeps the tab.
  const pictureSelected = picture != null
  const pictureShown = contextTabs.some((context) => context.id === 'pictureFormat')
  const pictureFrom = useRef<string | null>(null)
  useEffect(() => {
    if (pictureSelected && pictureShown && pictureFrom.current == null) {
      pictureFrom.current = activeTab === 'pictureFormat' ? 'home' : activeTab
      setTab('pictureFormat')
    } else if (!pictureSelected && pictureFrom.current != null) {
      const back = pictureFrom.current
      pictureFrom.current = null
      if (tab === 'pictureFormat' || activeTab !== tab) setTab(back)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- on the picture coming and going
  }, [pictureSelected, pictureShown])
  // Going into a header or footer brings its Header & Footer tab; coming back to the body, the tab
  // it came from.
  const headerFooterShown = contextTabs.some((context) => context.id === 'headerFooter')
  const headerFooterFrom = useRef<string | null>(null)
  useEffect(() => {
    if (headerFooterShown && headerFooterFrom.current == null) {
      headerFooterFrom.current = activeTab === 'headerFooter' ? 'home' : activeTab
      setTab('headerFooter')
    } else if (!headerFooterShown && headerFooterFrom.current != null) {
      const back = headerFooterFrom.current
      headerFooterFrom.current = null
      if (tab === 'headerFooter' || activeTab !== tab) setTab(back)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- on the header or footer coming and going
  }, [headerFooterShown])
  // A double click on the selected picture shows its tab again.
  const showPictureTab = useRef<() => void>(() => undefined)
  showPictureTab.current = () => {
    if (pictureShown) setTab('pictureFormat')
  }
  useEffect(() => {
    const onDouble = (event: MouseEvent) => {
      const target = event.target
      if (target instanceof HTMLCanvasElement && target.classList.contains('kui-canvas-surface')) window.setTimeout(() => showPictureTab.current(), 60)
    }
    document.addEventListener('dblclick', onDouble)
    return () => document.removeEventListener('dblclick', onDouble)
  }, [])

  // Export… (KitCommon CM-F): the editor frame's dialog over `file.export`, with this kit's scopes:
  // every page and a range of pages as PDF, the current page as PDF or PNG; one page of a document
  // of several pages is named after its page.
  const pageNow = (state?.page ?? 0) + 1
  const pageCount = state?.pages.length ?? 1
  const formatLabels = useMemo(() => ({ docx: t('wordDocument') }), [t])
  const exportOptions: ExportOptions = {
    formatLabels,
    scopes: [
      { id: 'all', label: t('exportAllPages'), formats: SCOPE_FORMATS.all },
      { id: 'current', label: t('exportCurrentPage'), formats: SCOPE_FORMATS.current, params: () => scopeParams('current', pageNow) },
      { id: 'range', label: t('exportPageRange'), formats: SCOPE_FORMATS.range, range: true },
    ],
    ppi: 72,
    baseName: (_, scope) => scopeBaseName(scope, host.init.document.path, host.init.document.name, pageNow, pageCount),
  }
  // Comments (KitCommon CM-C): the editor frame's panel and button over the engine's `comment.*`;
  // a new thread's place is the selection (`comment.anchor`), labelled with its page.
  const commentRevision = doc?.info.kdmState?.join(',') ?? state?.documentRevision
  // The new thread being written: whether New Comment selected the word at the caret for it, and
  // whether it was sent. When its field goes, a sent comment leaves the caret after the comment's end
  // mark (the mark shows what it is on, and the next key neither types over the text nor widens the
  // comment), and a dropped one on a word New Comment selected leaves it at the word's end; a
  // person's own selection stays when they drop the comment.
  const writing = useRef<Writing | null>(null)
  const composingEnded = (composing: boolean) => {
    const ended = writing.current
    if (composing || !ended) return
    writing.current = null
    ended.ended = true
    if (ended.collapsed || !(ended.sent || ended.word)) return
    ended.collapsed = true
    if (!ended.sent) {
      void editor.run('caret.right')
      return
    }
    // The panel ran `comment.add` on the selection before its field went, so this collapse comes
    // after it: the caret at the commented text's end, just before the end mark the comment put
    // there. When the comment is in (one thread more than at the start), the caret set to where it is
    // goes after the mark (a caret is set beside a comment that ends there, not in it).
    void (async () => {
      await editor.run('select.collapse', { end: true })
      const before = await ended.threads
      const at = (await ownEditor.query<{ focus?: { story?: unknown; path?: number[]; off: number } }>('file.selection'))?.focus
      if (at && before != null && ((await countThreads(ownEditor.query)) ?? 0) > before) await editor.run('caret.set', { pos: at })
    })().catch(() => undefined)
  }
  const decider = useRef(editor)
  decider.current = editor
  const commentOptions = useMemo<CommentsOptions>(
    () => ({
      revisionKey: commentRevision,
      // The panel's search, its filters and its sort (in the document's order, or newest first).
      searchable: true,
      filters: ['open', 'resolved', 'all', 'mine'],
      sort: 'position',
      threadActions: (thread) => {
        const suggestion = suggestions.get(thread.id)
        if (!suggestion) return null
        const { may, run } = decider.current
        return (
          <SuggestionActions
            suggestion={suggestion}
            canAccept={may('comment.accept')}
            canReject={may('comment.reject')}
            onAccept={() => void run('comment.accept', { id: thread.id })}
            onReject={() => void run('comment.reject', { id: thread.id })}
            t={t}
          />
        )
      },
      selectionAnchor: async () => {
        const mine: Writing = { word: false, sent: false, ended: false, collapsed: false, threads: countThreads(ownEditor.query) }
        writing.current = mine
        let answer = await ownEditor.query<unknown>('comment.anchor')
        // Nothing selected: the word at the caret (without the spaces after it), which
        // `comment.add` comments on too, is selected, so the person sees what the comment is on and
        // the field quotes it.
        if (answer == null) {
          mine.word = await selectWordAtCaret(ownEditor, () => !mine.ended)
          if (mine.word && !mine.ended) answer = await ownEditor.query<unknown>('comment.anchor')
          // The field went while the word was being selected: the word is let go all the same.
          if (mine.word && mine.ended && !mine.collapsed) {
            mine.collapsed = true
            void ownEditor.run('caret.right')
          }
        }
        const page = (answer as { page?: unknown } | null)?.page
        // The page by its part id (`page:2`): the label shows its number.
        return anchorOf(answer, typeof page === 'string' ? t('commentAnchorLabel', { page: page.replace(/^page:/, '') }) : undefined) as CommentAnchor | null
      },
      markerVariant: () => 'range',
      markers: 'kit',
      // Who edits and deletes which comment: the one rule of the shared comment commands (KitCommon
      // CM-C12), the panel's default; Doc gives no canEdit or canDelete of its own.
    }),
    [commentRevision, ownEditor.query, ownEditor.run, t, suggestions],
  )
  // Sent or dropped, a new comment gives the keyboard back to the text.
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      const target = event.target
      if (!(target instanceof HTMLTextAreaElement) || !target.closest('.kui-comments-panel') || event.isComposing) return
      const sending = event.key === 'Enter' && (event.metaKey || event.ctrlKey) && !event.altKey && target.closest('[data-new]') != null
      if (sending && writing.current) writing.current.sent = true
      if (event.key === 'Escape' || sending) {
        window.setTimeout(() => {
          if (keyboardLost()) focusText()
        }, 0)
      }
    }
    // The new thread's Send button.
    const onSend = (event: MouseEvent) => {
      if (event.target instanceof Element && event.target.closest('[data-new] [data-testid$="-composer-send"]') && writing.current) writing.current.sent = true
    }
    document.addEventListener('keydown', onKey, true)
    document.addEventListener('click', onSend, true)
    return () => {
      document.removeEventListener('keydown', onKey, true)
      document.removeEventListener('click', onSend, true)
    }
  }, [])

  return (
    <KitEditorProvider editor={editor} tools={typingTools}>
      <EngineToolsHost store={toolsStore} tool={session.tool} ready={doc != null && !readOnly} change={change} options={toolOptions} />
      <DocQueriesProvider value={reads}>
      <DocFrame
        tabs={tabs}
        tab={activeTab}
        onTab={setTab}
        canvas={canvas}
        onKeyDown={keyDown}
        zoom={state ? zoom : null}
        onFit={zoomActions.onePage}
        onFitWidth={zoomActions.pageWidth}
        zoomControl={{ ...ZOOM_CONTROL, fit: page != null, onActualSize: () => zoomActions.zoomTo(1) }}
        keyboardHome={textInput}
        hiddenCommands={hiddenShortcut}
        ownKeys={manifest.ui.keys as KitOwnKey[]}
        frameKeys={frameKeys}
        shortcuts={shortcutRows}
        autosave
        saveCopy={{ extension: 'docx' }}
        exportOptions={exportOptions}
        commentOptions={commentOptions}
        commandDialog={commandDialog}
        findOptions={findOptions}
        sidebar={<NavigationPane doc={doc} revision={change.revision} caret={state?.caret} onShow={showHeading} />}
        status={
          state ? (
            <>
              <span data-testid="doc-status">{t('pageOf', { page: statusPage + 1, pages: state.pages.length })}</span>
              {/* Words: "selected / total" with a selection, counted as the word count counts them; the selected ones alone where the total leaves them out. */}
              <span data-testid="doc-words">{t(...wordsShown(state))}</span>
            </>
          ) : null
        }
      >
        <PaletteAction action={palette} />
        <ReadModeBar />
        <CommentPlacesOf query={editor.query} revision={placesRevision} onPlaces={setPlaces} onComposing={composingEnded} onThreads={(count, selected, available, own) => {
          setCommentsAvailable(available)
          setThreadCount(count)
          setSelectedThread(selected)
          setOwnComment(own)
        }} />
        <SuggestionsOf query={editor.query} onSuggestions={setSuggestions} />
        <ToolCanvas
          viewer={readOnly ? { pages, selected: (state?.selected ?? 0) > 0 || state?.cells === true } : undefined}
          store={toolsStore}
          size={canvasSize}
          page={state?.pages[0]}
          canvas={canvas}
          viewMemory={viewMemory}
          panBounds={panBounds}
          framed={false}
          onMenu={openMenu}
          onView={(view) => {
            const previous = lastCanvasView.current
            lastCanvasView.current = view
            setZoom(view.zoom)
            setCanvasHeight(view.height)
            if (state) setStatusPage(pageInView(state.pages, state.caret, state.page, view))
            if (previous && previous.height !== view.height && previous.zoom === view.zoom) canvas.current?.panTo(view.x, previous.y)
            placeInput(view)
          }}
          overlay={(view) => (
            <>
              {doc && <Collaboration doc={doc} revision={change.revision} pages={pages} view={view} local={local} />}
              <CommentMarks view={view} marks={commentMarks} pages={pages} />
              {!readOnly && picture && !layoutAt ? <LayoutOptionsButton view={view} picture={picture} onOpen={setLayoutAt} /> : null}
              {!readOnly && <PasteOptions view={view} pasted={state?.pasted ?? null} onChoose={pasteAgain} />}
              {floating.anchor && state?.caret ? <FloatingBar view={view} anchor={floating.anchor} caret={state.caret} element={floating.element} mode={!readOnly ? 'edit' : 'comment'} onClipboard={clipboard} onHide={floating.hide} onComment={newComment} onSuggest={startSuggest} /> : null}
              {suggesting ? <SuggestBox view={view} suggesting={suggesting} onClose={closeSuggest} /> : null}
            </>
          )}
        />
        {!readOnly && <LayoutOptionsPanel at={layoutAt} wrap={picture?.wrap ?? null} onClose={closeLayout} />}
        <DocContextMenu menu={menu} onClose={closeMenu} onClipboard={clipboard} onNewComment={newComment} onSuggest={startSuggest} />
        <DocDialogs pick={pickPicture} now={state?.now ?? null} readRecipients={readRecipients} />
      </DocFrame>
      </DocQueriesProvider>
    </KitEditorProvider>
  )
}
