import type { WordLacks } from '../leftOut'
import { openDialog, type DocDialogKind } from './store'
import { FORMS } from './forms'

/**
 * What opens when the person asks for a dialog. Two ways in, one table each:
 *
 * - The engine's requests (`ui_requests`, the places in `crates/engine/engine/src/cmd`), which the
 *   binding hands the editor as tool requests (`ToolRequest::Dialog`, `onDialog`): each name below
 *   opens something a person sees. A request no row names opens nothing, and `ENGINE_REQUESTS`
 *   lists every one the engine makes (a test keeps the two equal).
 * - The commands the editor has a window of its own for (`OWN_WINDOWS`): run without the values
 *   they need, or asked for (a ribbon button's parameters dialog, a key, the right-click menu),
 *   they open the window instead; its OK runs the command with the values filled in.
 *
 * Programmatic calls (an agent's) never open dialogs: the binding drops their requests, and an
 * agent's call names its values.
 */

/** What a request or a command can open in the editor. */
export type AskContext = {
  /** The editor's own dialog. */
  dialog: (kind: DocDialogKind) => void
  /** The editor frame's find bar (`replacing`: with its Replace row). */
  find: (replacing: boolean) => void
  /** The command's parameters (kit-editor's generic dialog). */
  params: (command: string) => void
  /** Brings the caret into view, as a person's move does. */
  showCaret: () => void
  /** Paste Special (the clipboard's formats). */
  pasteSpecial: () => void
  /** Insert › Pictures: the host's file picker. */
  picture: () => void
  /** Picture Format › Change Picture: the same picker, for the selected picture. */
  changePicture: () => void
  /** The status bar's zoom menu (Fit, Fit Width, Actual Size, 200%, 100%, 75%). */
  zoom: () => void
  /** A notice: what the host does instead (opening, saving under another name). */
  tell: (key: string) => void
  /** What of the document the Word document just made does not hold (its macros, how many controls' data, and the rest). */
  wordWithout: (macros: boolean, controls: number, lacks: WordLacks) => void
  /** Closes the document (the host's). */
  close: () => void
  /** The comments panel's new thread on the selection (the editor frame's). */
  comment: () => void
  /** Shows or hides the comments panel (the editor frame's). */
  commentsPane: () => void
  /** The Layout Options panel by the selected picture (its wrapping); the command's parameters for another object. */
  layoutOptions: () => void
  /** A web or mail address the host opens (Cmd+click on a link). */
  openUrl: (url: string) => void
}

/** Every request the engine's commands make (`s.ui_requests.push` in `crates/engine/engine/src/cmd`), and the command that makes it. */
export const ENGINE_REQUESTS: Record<string, string[]> = {
  find: ['edit.find', 'edit.advancedFind'],
  scrollTo: ['edit.goto'],
  goto: ['edit.goto'],
  font: ['format.fontDialog'],
  pageSetup: ['page.pageSetup'],
  manageStyles: ['style.manage'],
  paragraph: ['paragraph.dialog'],
  saveAs: ['file.share', 'file.save', 'file.saveAs'],
  pasteSpecial: ['edit.pasteSpecial'],
  insertPicture: ['image.insert'],
  link: ['link.insert'],
  newWindow: ['view.newWindow'],
  split: ['view.split'],
  zoom: ['view.zoom'],
  close: ['file.close'],
  options: ['file.options'],
  openFile: ['file.open'],
  wordWithout: ['file.export'],
}

/** The engine's requests: what each opens. */
export const REQUESTS: Record<string, (context: AskContext, params: Record<string, unknown>) => void> = {
  find: (c) => c.find(false),
  scrollTo: (c) => c.showCaret(),
  // Go To has no window of its own: its parameters (a page, a bookmark, a paragraph).
  goto: (c) => c.params('edit.goto'),
  font: (c) => c.dialog('font'),
  // Page Setup and Manage Styles have no window of their own yet: their parameters.
  pageSetup: (c) => c.params('page.pageSetup'),
  manageStyles: (c) => c.params('style.manage'),
  paragraph: (c) => c.dialog('paragraph'),
  pasteSpecial: (c) => c.pasteSpecial(),
  insertPicture: (c) => c.picture(),
  link: (c) => c.dialog('link'),
  zoom: (c) => c.zoom(),
  close: (c) => c.close(),
  // The host's: the editor says where they are.
  saveAs: (c) => c.tell('askSaveAs'),
  openFile: (c) => c.tell('askOpen'),
  options: (c) => c.tell('askOptions'),
  newWindow: (c) => c.tell('askNewWindow'),
  split: (c) => c.tell('askSplit'),
  wordWithout: (c, params) => {
    const count = (value: unknown) => (typeof value === 'number' ? value : 0)
    c.wordWithout(params.macros === true, count(params.controls), {
      pictures: count(params.pictures),
      signature: count(params.signature) > 0,
      entries: count(params.entries),
    })
  },
  // Nor these two the engine's commands': a person types in an equation the document's protection keeps as it is, and
  // Cmd+clicks a link.
  equationClosed: (c, params) => c.tell(params.tracked === true ? 'equationUntracked' : 'equationProtected'),
  openUrl: (c, params) => {
    if (typeof params.url === 'string') c.openUrl(params.url)
  },
}

/** The commands whose run may ask for a dialog: after the person runs one, the editor reads the engine's requests. */
export const ASKING = new Set(Object.values(ENGINE_REQUESTS).flat())

/**
 * The commands with a window of their own, and when it opens instead of running: `true` when the
 * run names none of the values the window fills (`fills`).
 */
export const OWN_WINDOWS: Record<string, { open: (context: AskContext) => void; fills: string[] }> = {
  'format.fontDialog': { open: (c) => c.dialog('font'), fills: [] },
  'paragraph.dialog': { open: (c) => c.dialog('paragraph'), fills: [] },
  'paragraph.indents': { open: (c) => c.dialog('paragraph'), fills: ['left', 'right', 'firstLine'] },
  'paragraph.spacing': { open: (c) => c.dialog('paragraph'), fills: ['before', 'after'] },
  'link.insert': { open: (c) => c.dialog('link'), fills: ['url'] },
  'file.wordCount': { open: (c) => c.dialog('wordCount'), fills: ['includeTextBoxes'] },
  // Table Properties takes what it answers: the table's own members, the caret's `row` and `cell`,
  // and `columnWidth`.
  'table.properties': {
    open: (c) => c.dialog('tableProperties'),
    fills: ['style', 'width', 'align', 'indent', 'borders', 'cellInsets', 'cellSpacing', 'fixed', 'headerRow', 'totalRow', 'bandedRows', 'bandedColumns', 'firstColumn', 'lastColumn', 'fill', 'caption', 'float', 'row', 'cell', 'columnWidth'],
  },
  'table.cellInsets': { open: (c) => c.dialog('tableProperties'), fills: ['top', 'left', 'bottom', 'right'] },
  'table.columnWidth': { open: (c) => c.dialog('tableProperties'), fills: ['width', 'by'] },
  'table.rowHeight': { open: (c) => c.dialog('tableProperties'), fills: ['height'] },
  'image.size': { open: (c) => c.dialog('pictureSize'), fills: ['width', 'height', 'scale'] },
  'image.change': { open: (c) => c.changePicture(), fills: ['path', 'data'] },
  // Picture Format's and Layout's Wrap Text: the panel beside the picture.
  'arrange.wrap': { open: (c) => c.layoutOptions(), fills: ['wrap'] },
  // Advanced Find: the editor frame's find bar (Find and Replace open it themselves).
  'edit.advancedFind': { open: (c) => c.find(false), fills: ['text', 'highlight'] },
  'view.zoom': { open: (c) => c.zoom(), fills: ['zoom', 'fit'] },
  'crossReference.insert': { open: (c) => c.dialog('crossReference'), fills: ['target'] },
  'citation.insert': { open: (c) => c.dialog('citation'), fills: ['tag', 'source'] },
  'citation.sources': { open: (c) => c.dialog('sources'), fills: ['add', 'remove'] },
  'field.insert': { open: (c) => c.dialog('field'), fills: ['code'] },
  'mailMerge.labels': { open: (c) => c.dialog('labels'), fills: ['text', 'fromRecipients'] },
  // The selected thread's (the button is grey without one).
  'comment.edit': { open: (c) => c.dialog('comment'), fills: ['body'] },
  'mailMerge.recipients': { open: (c) => c.dialog('recipients'), fills: ['csv', 'path', 'rows'] },
  'mailMerge.editRecipients': { open: (c) => c.dialog('recipients'), fills: ['csv', 'path', 'rows'] },
}

/**
 * The commands whose work shows nothing on the page when the document is already as they would
 * leave it (nothing to update): a notice says it is done, in words true either way.
 */
export const NOTICES: Record<string, string> = {
  'toc.update': 'done.tocUpdate',
  'toc.remove': 'done.tocRemove',
  'tableOfFigures.update': 'done.generatedUpdate',
  'index.update': 'done.generatedUpdate',
  'field.updateAll': 'done.fieldsUpdate',
  'mailMerge.envelopes': 'done.madeOver',
  'mailMerge.labels': 'done.madeOver',
  'mailMerge.finish': 'done.madeOver',
}

/**
 * The commands that, run with no values, change nothing a person sees, so the ribbon's button
 * asks for them first, as its menu would: those with a form of their own (`first` in forms.ts), and these with the
 * command's parameters dialog.
 */
export const PARAMS_FIRST = new Set([...Object.entries(FORMS).flatMap(([id, form]) => (form.first ? [id] : [])), 'image.crop'])

/**
 * The commands no person is offered, in the ribbon, the command search or a menu: what they say they do, nothing in the
 * editor does (another set of effects, the settings new documents start with, the merge fields marked on the page, a pen
 * that draws borders or a table, an eraser of a cell's border: they work at a place on a page an agent's call names), or there is no window to choose it in (the formatting of a table style's parts). They stay
 * commands, for agents.
 */
export const NOT_OFFERED: ReadonlySet<string> = new Set(['theme.effects', 'theme.setDefault', 'mailMerge.highlightFields', 'table.borderPainter', 'table.draw', 'table.eraser', 'table.newStyle', 'table.setStyle'])

/** Whether `params` names none of `fills` (an empty run: the window opens). */
export function unfilled(params: Record<string, unknown> | undefined, fills: string[]) {
  if (!params) return true
  const given = Object.keys(params).filter((key) => params[key] !== undefined)
  return fills.length ? !given.some((key) => fills.includes(key)) : given.length === 0
}

export { openDialog }
