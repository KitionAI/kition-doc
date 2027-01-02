import type { KitEngineInfo, RasterRect } from '@kition/base/editor'
import type { CaretRect } from './followCaret'

/** What the editor reads from the engine's `inspect()`. */
/**
 * What the document, and the selection, have now of what a form sets (the kit's `present.rs`), as its
 * command takes it; null: none of what the command offers, or there is none.
 */
export type PresentValues = {
  restriction: string
  theme: string | null
  themeColors: string | null
  headingFont: string
  bodyFont: string
  paragraphSpacing: string | null
  watermark: { text: string; diagonal: boolean; color: unknown } | null
  /** The selected picture's, chart's or diagram's description. */
  altText: string | null
  rotation: { rotation: number; flipH: boolean; flipV: boolean } | null
  /** The kind of mail merge, and how many recipients it has. */
  merge: string
  recipients: number
  /** The comment thread the selection is in, when it suggests a change nobody decided yet. */
  suggestion: string | null
}

export type DocInfo = {
  documentRevision: number
  page: number
  /** Where the caret (the selection's moving end) is on the canvas, in points. */
  caret: CaretRect | null
  /** What an input method composes at the caret (its text and cursor, characters), shown by the engine. */
  preedit: { text: string; cursor: number } | null
  /** Where a composition starts on the canvas (the caret, or the selection's start), in points. */
  inputAt: CaretRect | null
  pages: RasterRect[]
  words: number
  /** Characters selected. */
  selected: number
  /** A short, single-line selection to seed Find. */
  findSeed: string
  /** Words selected, counted as `file.wordCount` counts them (a Chinese character or punctuation mark a word). */
  selectedWords: number
  /** Whether the selected words are among `words`: those of a text box or a note only when these count. */
  selectionCounted: boolean
  /** Where the caret is: `body`, `headerFooter`, `textBox`, `note` or `comment`. */
  story: string
  equation: boolean
  /** Whether what is typed in an equation is normal text. */
  equationNormalText: boolean
  /** The selected shape's id (`drawing.*`). */
  shape: string | null
  /** Every selected drawing object's id (the selected one, then those added with Shift). */
  shapes: string[]
  /** The selected picture: its box on the canvas (points, around it as turned) and how text wraps it. */
  picture: PictureBox | null
  /** The selected chart's id (`drawing.chart`). */
  chart: string | null
  /** Whether Escape has something to cancel: a gesture, a shape chosen to draw, or a selection. */
  escape: boolean
  /** Whether the selection is the whole story (Select All, three clicks in the selection bar). */
  all: boolean
  /** The format painter held: for one selection, or until put down (double-clicked); `null` when not. */
  painter: 'once' | 'sticky' | null
  /** Whether Cmd+A selects the table the caret is in first, not yet everything. */
  selectsTable: boolean
  /** Whether a block of whole table cells is selected: no floating toolbar over it. */
  cells: boolean
  /** The person's paste just made, while nothing happened after it: the paste options button's place. */
  pasted: PastedInfo | null
  /** The commands that have nothing to do where the caret is (Merge Cells with one cell): their buttons are grey. */
  idle: string[]
  /** What the forms and the menus show of what there is now. */
  now: PresentValues | null
}

/** The paste just made (`inspect().pasted`): the caret after it on the canvas (points), how it was pasted, its ends. */
export type PastedInfo = CaretRect & { mode: 'keep' | 'merge' | 'text'; from: unknown; to: unknown }

const pastedOf = (pasted: unknown): PastedInfo | null => {
  const caret = caretOf(pasted)
  if (!caret || !pasted || typeof pasted !== 'object') return null
  const { mode, from, to } = pasted as Record<string, unknown>
  return (mode === 'keep' || mode === 'merge' || mode === 'text') && from && to ? { ...caret, mode, from, to } : null
}

type Area = { x: number; y: number; width: number; height: number }

/** The selected picture: its page, its box on the canvas in points, its wrapping (`arrange.wrap`'s values), its angle. */
export type PictureBox = { page: number; x: number; y: number; width: number; height: number; wrap: string; rotation: number }

const pictureOf = (picture: unknown): PictureBox | null => {
  if (!picture || typeof picture !== 'object') return null
  const { page, x, y, width, height, wrap, rotation } = picture as Record<string, unknown>
  return [page, x, y, width, height].every((value) => typeof value === 'number' && Number.isFinite(value)) && typeof wrap === 'string'
    ? { page: page as number, x: x as number, y: y as number, width: width as number, height: height as number, wrap, rotation: typeof rotation === 'number' && Number.isFinite(rotation) ? rotation : 0 }
    : null
}

const caretOf = (caret: unknown): CaretRect | null => {
  if (!caret || typeof caret !== 'object') return null
  const { page, x, top, height } = caret as Record<string, unknown>
  return [page, x, top, height].every((value) => typeof value === 'number' && Number.isFinite(value)) ? { page: page as number, x: x as number, top: top as number, height: height as number } : null
}

const preeditOf = (preedit: unknown): { text: string; cursor: number } | null => {
  if (!preedit || typeof preedit !== 'object') return null
  const { text, cursor } = preedit as Record<string, unknown>
  return typeof text === 'string' && typeof cursor === 'number' ? { text, cursor } : null
}

export function describe(info: KitEngineInfo): DocInfo {
  const inspected = info.inspected as { documentRevision: number; page?: number; caret?: CaretRect | null; preedit?: unknown; inputAt?: unknown; pages?: Array<{ area?: Area }>; words?: number; selected?: number; selectedWords?: number; selectionCounted?: boolean; findSeed?: string; story?: unknown; equation?: boolean; equationNormalText?: boolean; shape?: string | null; shapes?: string[]; picture?: unknown; chart?: string | null; escape?: boolean; all?: boolean; painter?: unknown; selectsTable?: boolean; cells?: unknown; pasted?: unknown; idle?: string[]; now?: PresentValues }
  return {
    documentRevision: inspected.documentRevision,
    page: inspected.page ?? 0,
    caret: caretOf(inspected.caret),
    preedit: preeditOf(inspected.preedit),
    inputAt: caretOf(inspected.inputAt),
    pages: (inspected.pages ?? []).map(({ area }) => (area ? { x0: area.x, y0: area.y, x1: area.x + area.width, y1: area.y + area.height } : { x0: 0, y0: 0, x1: 0, y1: 0 })),
    words: inspected.words ?? 0,
    selected: inspected.selected ?? 0,
    findSeed: inspected.findSeed ?? '',
    selectedWords: inspected.selectedWords ?? 0,
    selectionCounted: inspected.selectionCounted !== false,
    story: typeof inspected.story === 'string' ? inspected.story : 'body',
    equation: inspected.equation === true,
    equationNormalText: inspected.equationNormalText === true,
    shape: inspected.shape ?? null,
    shapes: Array.isArray(inspected.shapes) ? inspected.shapes : [],
    picture: pictureOf(inspected.picture),
    chart: inspected.chart ?? null,
    escape: inspected.escape === true,
    all: inspected.all === true,
    painter: inspected.painter === 'once' || inspected.painter === 'sticky' ? inspected.painter : null,
    selectsTable: inspected.selectsTable === true,
    cells: inspected.cells != null,
    pasted: pastedOf(inspected.pasted),
    idle: Array.isArray(inspected.idle) ? inspected.idle : [],
    now: inspected.now ?? null,
  }
}

/** What the status bar says of the words, as `t` takes it: "selected / total" with a selection, and the
 * selected ones alone when they are not among the total (those of a text box while text boxes do not
 * count), where the two together would say "3 of 2 words". */
export const wordsShown = ({ selected, selectedWords, selectionCounted, words }: Pick<DocInfo, 'selected' | 'selectedWords' | 'selectionCounted' | 'words'>): [string, Record<string, number>] => {
  if (!selected) return ['words', { count: words }]
  return selectionCounted ? ['wordsOf', { selected: selectedWords, count: words }] : ['wordsSelected', { selected: selectedWords }]
}

/** A colour as a document stores it (the shared colour `kdm.Color`; the bases the document uses). */
export type StoredColor =
  | { rgb: string; alpha?: number; mods?: { kind: string; amount?: number }[] }
  | { theme: string; alpha?: number; mods?: { kind: string; amount?: number }[] }
  | { preset: string; alpha?: number; mods?: { kind: string; amount?: number }[] }
  | { system: string; last: string; alpha?: number; mods?: { kind: string; amount?: number }[] }
  | { auto: true }

/** `format.state`: the formatting at the selection. `props` is what is set on the text itself (the
 * stored members, which `format.set` takes back as `props`), `mixed` the members the selected
 * characters set differently, `effective` what the text looks like once its styles resolve. */
export type FormatStateAnswer = {
  props?: Record<string, unknown>
  mixed?: string[]
  effective?: FormatState
}

/** `format.state`'s `effective`: the formatting the selection shows (read only). */
export type FormatState = {
  fontFamily?: string
  /** The East Asian font (Chinese, Japanese, Korean text), when the selection has one. */
  fontFamilyEastAsian?: string | null
  /** Whether the text at the selection is Chinese (the Font box shows `fontFamilyEastAsian` then). */
  eastAsian?: boolean
  /** The family drawing the shown font when there is no face of that name. */
  fontFamilyShown?: string | null
  /** Points. */
  fontSize?: number | null
  bold?: boolean
  italic?: boolean
  underline?: boolean
  /** The underline's style word (`single`, `double`, `wavy`, ...) when the whole selection is underlined one way. */
  underlineStyle?: string | null
  /** `none`, `single` or `double`; `null` when the selection mixes them. */
  strikethrough?: 'none' | 'single' | 'double' | null
  subscript?: boolean
  superscript?: boolean
  border?: boolean
  /** The caret's paragraph's style id and name. */
  paragraphStyle?: string
  paragraphStyleName?: string
  /** The text colour as stored: the shared colour `kdm.Color` (`{"rgb":"#C00000"}`,
   * `{"theme":"accent1","mods":[{"kind":"luminanceMultiply","amount":0.75}]}`, `{"auto":true}`);
   * `null` when the selection mixes colours. */
  color?: StoredColor | null
  /** The text colour as shown: `RRGGBB` resolved through the document's theme, or `auto`. */
  colorShown?: string | null
  /** The caret's paragraph's alignment (`left`, `center`, `right`, `justify`). */
  align?: string | null
}

/** `view.state`: the view's options and the drawing mode. */
export type ViewState = {
  mode?: string
  marks?: boolean
  ruler?: boolean
  gridlines?: boolean
  navPane?: boolean
  readMode?: boolean
  focusMode?: boolean
  draw?: { mode?: string }
}

export type StyleEntry = { id: string; name: string; kind: string; gallery: boolean }

/**
 * The contextual tabs and when they show: while the caret is in a table, on a picture or shape,
 * in a header or footer, or in an equation.
 */
export const CONTEXT_TABS: Array<{ id: string; menu: string; when: (enabled: (id: string) => boolean, info: DocInfo) => boolean; extra?: string[]; label?: string }> = [
  { id: 'tableDesign', menu: 'Table Design', when: (enabled) => enabled('table.style') },
  { id: 'tableLayout', menu: 'Table Layout', when: (enabled) => enabled('table.insertRowBelow') },
  // Its own Arrange group (Wrap Text, which opens the Layout Options panel beside the picture, and
  // Rotate) is `PictureArrangeGroup`; Crop and Corrections are off it (PICTURE_OFF).
  { id: 'pictureFormat', menu: 'Picture Format', when: (enabled) => enabled('image.size') && !enabled('shape.fill') && !enabled('arrange.ungroup') },
  // A shape, or a group (Arrange › Ungroup applies), takes Shape Format.
  { id: 'shapeFormat', menu: 'Shape Format', when: (enabled) => enabled('shape.fill') || enabled('arrange.ungroup') },
  { id: 'chartDesign', menu: 'Chart Design', label: 'chartDesign', when: (_, info) => info.chart != null },
  { id: 'headerFooter', menu: 'Header & Footer', when: (_, info) => info.story === 'headerFooter' },
  { id: 'equation', menu: 'Equation', when: (_, info) => info.equation },
]

/**
 * Picture Format's buttons left off the tab: Crop and Corrections have no window
 * a person would do them in (no crop handles, no gallery of corrections), only the command's
 * numbers; the commands stay for agents and the command search. The Picture Styles and Size are groups of the
 * editor's own (ribbon/PictureStyles.tsx).
 */
export const PICTURE_OFF = ['image.crop', 'image.corrections', 'image.style', 'image.border', 'image.size']

/** The engine's commands the frame's drawing groups on Shape Format do with their menus: the buttons of the same name would stand beside them twice. */
export const SHAPE_OWN = ['shape.fill', 'shape.outline', 'shape.effects', 'shape.change']

/** File commands the host's own Save, Open, and Close already cover. */
export const HOST_FILE_COMMANDS = ['file.new', 'file.open', 'file.save', 'file.saveAs', 'file.close', 'file.share', 'file.options']

/** The Font Size list's points, after the Chinese sizes (`fontSizes.ts`). */
export const SIZES = [5, 5.5, 6.5, 7.5, 8, 9, 10, 10.5, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72]

/** One font of the Font box's list (`font.list`). */
/** `localName`: a family the host lends (the person's installed fonts), named in another language by the font ("宋体" for SimSun). */
export type FontEntry = { name: string; group: 'document' | 'chinese' | 'western' | 'available'; eastAsian: boolean; shown: string | null; localName?: string }
