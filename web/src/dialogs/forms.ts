import type { PresentValues } from '../doc'

/**
 * What the editor asks a person for before it runs a command that needs values: the fields shown, in
 * order, each with its name and its choices in the editor's language, and what they start with. They show
 * in the editor frame's parameters dialog (`App.tsx` hands it the fields of the command's schema named
 * here, and no others), so nobody is asked for a parameter by the name an agent gives it. The commands
 * with a window of the editor's own are in `asks.ts`; an agent's call names its values and opens nothing.
 *
 * A form shows how things are (`values`), or that it does not know: a choice nothing fills opens on none, and
 * the command cannot be run until one is made; a value of the document's that is not among those offered is
 * one more of them.
 *
 * `form.*`, `field.*` and `choice.*` are keys of `strings.ts` (a test keeps them there, in every language, and
 * the choices those the engine takes).
 */

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/** One field: the key of its name, and of each choice by its value; `asked`: it must be filled in. */
export type Field = {
  label: string
  choices?: Readonly<Record<string, string>>
  /** More choices by the key of their name, whose values are no words of the engine's: a colour, a format of the clipboard. */
  also?: Readonly<Record<string, string>>
  /** More values without a key of their own (a language, a way to number), and the name of one in the language `locale`; null: none known. */
  more?: { values: readonly string[]; name: (value: string, locale: string) => string | null }
  asked?: boolean
}

/** What a form is opened with: the selected comment thread, what the document has now, what the caller gives (the clipboard's words), and whether that is this editor's own copy. */
export type Here = { thread: string | null; now: PresentValues | null; given: Readonly<Record<string, unknown>>; own: boolean }

export type Form = {
  fields: Readonly<Record<string, Field>>
  /** The command whose answer, without values, is what the fields start with: what the document has now. */
  now?: string
  /** That answer as the fields have it, where it is written another way. */
  from?: (now: Record<string, unknown>) => Record<string, unknown>
  /** What they start with otherwise; beside them, a value the dialog does not show and the run needs. Null: there is nothing to ask about. */
  values?: (query: Query, here: Here) => Promise<Record<string, unknown> | null>
  /** The choices there are of a field, when not all of them are. */
  offers?: (here: Here) => Readonly<Record<string, readonly string[]>>
  /** What an empty field shows: the document's present value, which the person writes another in place of. */
  hints?: (now: PresentValues) => Readonly<Record<string, string>>
  /** The command run without values changes nothing, or something nobody chose: it asks first. */
  first?: boolean
  /** What the command takes for what the person filled in, where they count or measure otherwise; `start`: what the form opened with. Null: there is nothing to run. */
  send?: (filled: Record<string, unknown>, start: Readonly<Record<string, unknown>>) => Record<string, unknown> | null
}

const NUMBERS = { decimal: 'choice.decimal', lowerRoman: 'choice.lowerRoman', upperRoman: 'choice.upperRoman', lowerLetter: 'choice.lowerLetter', upperLetter: 'choice.upperLetter' } as const

/** The other ways to number, by their first numbers. They are offered but for those of words, which show when the document has them. */
const SAMPLES: Readonly<Record<string, string>> = {
  decimalEnclosedCircle: '\u2460, \u2461, \u2462', decimalEnclosedCircleChinese: '\u2460, \u2461, \u2462', chineseCounting: '\u4E00, \u4E8C, \u4E09', chineseCountingThousand: '\u4E00, \u4E8C, \u4E09',
  chineseLegalSimplified: '\u58F9, \u8D30, \u53C1', ideographDigital: '\u4E00, \u4E8C, \u4E09', decimalZero: '01, 02, 03', ordinal: '1st, 2nd, 3rd', cardinalText: 'One, Two, Three', ordinalText: 'First, Second, Third', bullet: '\u2022',
}
const MORE_NUMBERS = { values: ['decimalEnclosedCircle', 'chineseCounting', 'chineseLegalSimplified', 'decimalZero'], name: (value: string) => SAMPLES[value] ?? null } as const

/** The languages offered beside those with a name of their own here, by their codes; the browser has their names. */
const LANGUAGES = [
  'af-ZA', 'am-ET', 'ar-SA', 'az-Latn-AZ', 'be-BY', 'bg-BG', 'bn-BD', 'bs-Latn-BA', 'ca-ES', 'cs-CZ', 'cy-GB', 'da-DK', 'el-GR', 'en-AU', 'en-CA', 'en-IN', 'es-MX', 'et-EE', 'eu-ES', 'fa-IR', 'fi-FI', 'fil-PH', 'fr-CA', 'ga-IE', 'gl-ES',
  'gu-IN', 'he-IL', 'hi-IN', 'hr-HR', 'hu-HU', 'hy-AM', 'id-ID', 'is-IS', 'ka-GE', 'kk-KZ', 'km-KH', 'kn-IN', 'lo-LA', 'lt-LT', 'lv-LV', 'mk-MK', 'ml-IN', 'mn-MN', 'mr-IN', 'ms-MY', 'my-MM', 'nb-NO', 'ne-NP', 'nl-BE', 'nl-NL', 'nn-NO', 'pa-IN',
  'pl-PL', 'pt-PT', 'ro-RO', 'si-LK', 'sk-SK', 'sl-SI', 'sq-AL', 'sr-Cyrl-RS', 'sr-Latn-RS', 'sv-SE', 'sw-KE', 'ta-IN', 'te-IN', 'th-TH', 'tr-TR', 'uk-UA', 'ur-PK', 'uz-Latn-UZ', 'vi-VN', 'zh-HK',
] as const

/** A language's name as the browser writes it in `locale`; null for a code no name is known of. */
function languageName(code: string, locale: string): string | null {
  try {
    const name = new Intl.DisplayNames([locale], { type: 'language', fallback: 'none' }).of(code)
    return name ?? null
  } catch {
    return null
  }
}

/** The colours a form offers, by the shared colour's `rgb`. */
const COLORS = {
  '#C0C0C0': 'color.silver', '#808080': 'color.gray', '#000000': 'color.black', '#C00000': 'color.darkRed', '#FF0000': 'color.red', '#FFC000': 'color.orange', '#00B050': 'color.green', '#0070C0': 'color.blue', '#7030A0': 'color.purple',
} as const

/** The shared colour as a choice's value: `auto`, its `rgb`, or as it is written, for one of the theme. */
const colorChoice = (color: unknown) => {
  const { auto, rgb } = (color ?? {}) as { auto?: unknown; rgb?: unknown }
  return auto === true ? 'auto' : typeof rgb === 'string' ? rgb.toUpperCase() : color == null ? undefined : JSON.stringify(color)
}

/** The choice `value` as the shared colour (one of the theme is an object already: the dialog reads what is written). */
const colorChosen = (value: unknown) => (value === 'auto' ? { auto: true } : typeof value === 'string' ? { rgb: value } : value)

/** What the person filled in with its colours as the shared colour. */
const withColors = (filled: Record<string, unknown>, params: readonly string[]) => Object.fromEntries(Object.entries(filled).map(([param, value]) => [param, params.includes(param) ? colorChosen(value) : value]))

/** The themes the engine has (`design.rs`), by name. */
const THEMES = { Classic: 'choice.themeClassic', Studio: 'choice.themeStudio', Gallery: 'choice.themeGallery', Atelier: 'choice.themeAtelier', Darkroom: 'choice.themeDarkroom', Sketchbook: 'choice.themeSketchbook' } as const

/** The selected text, for a field that names what it is of. */
const selectedText = async (query: Query) => (await query<{ text?: string }>('file.selection'))?.text?.trim() ?? ''

const entryOf = async (query: Query) => ({ entry: await selectedText(query) })

/** The colours of the marks of tracked changes, in `change.options`. */
const MARK_COLORS = ['insertColor', 'deleteColor', 'changedLinesColor']

export const FORMS: Readonly<Record<string, Form>> = {
  // Design
  'theme.set': { first: true, fields: { name: { label: 'field.theme', asked: true, choices: THEMES } }, values: async (_, { now }) => ({ name: now?.theme }) },
  'theme.colors': { first: true, fields: { name: { label: 'field.themeColors', asked: true, choices: THEMES } }, values: async (_, { now }) => ({ name: now?.themeColors }) },
  'theme.fonts': {
    first: true,
    fields: { heading: { label: 'field.headingFont', asked: true }, body: { label: 'field.bodyFont' } },
    hints: ({ headingFont, bodyFont }) => ({ heading: headingFont, body: bodyFont }),
  },
  'theme.styleSet': {
    first: true,
    fields: {
      name: {
        label: 'field.styleSet',
        asked: true,
        choices: { default: 'choice.setDefault', basic: 'choice.setBasic', lines: 'choice.setLines', shaded: 'choice.setShaded', casual: 'choice.setCasual', centered: 'choice.setCentered', minimalist: 'choice.setMinimalist', title: 'choice.setTitle' },
      },
    },
  },
  'theme.paragraphSpacing': {
    first: true,
    fields: {
      value: {
        label: 'field.paragraphSpacing',
        asked: true,
        choices: { default: 'choice.spacingDefault', none: 'choice.spacingNone', compact: 'choice.spacingCompact', tight: 'choice.spacingTight', open: 'choice.spacingOpen', relaxed: 'choice.spacingRelaxed', double: 'choice.spacingDouble' },
      },
    },
    values: async (_, { now }) => ({ value: now?.paragraphSpacing }),
  },
  'page.watermark': {
    fields: { text: { label: 'field.watermark', asked: true }, diagonal: { label: 'field.diagonal' }, color: { label: 'field.color', asked: true, also: COLORS } },
    // A new one is as the ready-made ones are: light grey, across the page.
    values: async (_, { now }) => ({ text: now?.watermark?.text, diagonal: now?.watermark?.diagonal ?? true, color: colorChoice(now?.watermark?.color ?? { rgb: '#C0C0C0' }) }),
    send: (filled) => withColors(filled, ['color']),
  },

  // Insert
  'bookmark.insert': { fields: { name: { label: 'field.bookmarkName', asked: true } } },
  'field.insert': {
    first: true,
    fields: {
      code: {
        label: 'field.field',
        asked: true,
        choices: { PAGE: 'choice.fieldPage', NUMPAGES: 'choice.fieldPages', DATE: 'choice.fieldDate', TIME: 'choice.fieldTime', TITLE: 'choice.fieldTitle', AUTHOR: 'choice.fieldAuthor', NUMWORDS: 'choice.fieldWords' },
      },
    },
  },
  'field.insertDocProperty': {
    first: true,
    fields: {
      name: {
        label: 'field.property',
        asked: true,
        choices: { title: 'choice.propertyTitle', author: 'choice.propertyAuthor', subject: 'choice.propertySubject', keywords: 'choice.propertyKeywords', comments: 'choice.propertyComments', category: 'choice.propertyCategory' },
      },
    },
  },
  // Run with a name of a part they put it in; asked for, they keep the selection as one.
  'quickPart.insert': { first: true, fields: { save: { label: 'field.partName', asked: true } } },
  'autoText.insert': { first: true, fields: { save: { label: 'field.partName', asked: true } } },
  'symbol.insert': { first: true, fields: { char: { label: 'field.symbol', asked: true }, fontFamily: { label: 'field.font' } } },

  'object.insert': { first: true, fields: { path: { label: 'field.file', asked: true } } },
  'text.insertFromFile': { first: true, fields: { path: { label: 'field.file', asked: true } } },

  // References
  'footnote.options': {
    first: true,
    fields: { footnoteFormat: { label: 'field.footnoteNumbers', asked: true, choices: NUMBERS, more: MORE_NUMBERS }, endnoteFormat: { label: 'field.endnoteNumbers', asked: true, choices: NUMBERS, more: MORE_NUMBERS } },
    now: 'footnote.options',
  },
  'index.markEntry': { first: true, fields: { entry: { label: 'field.indexEntry', asked: true } }, values: entryOf },
  'tableOfAuthorities.markCitation': { first: true, fields: { entry: { label: 'field.authority', asked: true } }, values: entryOf },

  // Mailings
  'mailMerge.rules': {
    first: true,
    fields: {
      rule: { label: 'field.rule', asked: true, choices: { IF: 'choice.ruleIf', SKIPIF: 'choice.ruleSkip', NEXT: 'choice.ruleNext', MERGEREC: 'choice.ruleNumber' } },
      field: { label: 'field.ruleField' },
      value: { label: 'field.ruleValue' },
      then: { label: 'field.ruleThen' },
      else: { label: 'field.ruleElse' },
    },
  },
  'mailMerge.findRecipient': { first: true, fields: { text: { label: 'field.findRecipient', asked: true } } },
  'mailMerge.finish': { first: true, fields: { from: { label: 'field.fromRecipient' }, to: { label: 'field.toRecipient' } } },
  'mailMerge.envelopes': {
    first: true,
    fields: { delivery: { label: 'field.delivery', asked: true }, return: { label: 'field.returnAddress' }, size: { label: 'field.envelopeSize', asked: true, choices: { envelope10: 'choice.envelope10', envelopeDl: 'choice.envelopeDl' } } },
    values: async () => ({ size: 'envelope10' }),
  },
  'mailMerge.labels': { first: true, fields: { text: { label: 'field.labelText', asked: true }, rows: { label: 'field.labelRows' }, columns: { label: 'field.labelColumns' } }, values: async () => ({ rows: 10, columns: 3 }) },

  // Review
  'comment.reply': { first: true, fields: { body: { label: 'field.reply', asked: true } }, values: async (_, { thread }) => (thread ? { id: thread } : null) },
  'spelling.language': {
    first: true,
    fields: {
      lang: {
        label: 'field.language',
        asked: true,
        choices: {
          'en-US': 'choice.langEnUs', 'en-GB': 'choice.langEnGb', 'zh-CN': 'choice.langZhCn', 'zh-TW': 'choice.langZhTw', 'ja-JP': 'choice.langJa', 'ko-KR': 'choice.langKo', 'fr-FR': 'choice.langFr',
          'de-DE': 'choice.langDe', 'es-ES': 'choice.langEs', 'it-IT': 'choice.langIt', 'pt-BR': 'choice.langPtBr', 'ru-RU': 'choice.langRu',
        },
        more: { values: LANGUAGES, name: languageName },
      },
      noProof: { label: 'field.noProof' },
    },
    // Null of either: the selected text has several.
    values: async (query) => {
      const text = (await query<{ effective?: { language?: string | null; proofing?: boolean | null } }>('format.state'))?.effective
      return { lang: text?.language, noProof: typeof text?.proofing === 'boolean' ? !text.proofing : null }
    },
  },
  'file.restrictEditing': {
    first: true,
    fields: { mode: { label: 'field.restriction', asked: true, choices: { none: 'choice.restrictNone', readOnly: 'choice.restrictReadOnly', comments: 'choice.restrictComments', trackedChanges: 'choice.restrictTracked', forms: 'choice.restrictForms' } } },
    values: async (_, { now }) => ({ mode: now?.restriction }),
  },
  'change.options': {
    first: true,
    fields: {
      balloons: { label: 'field.balloons', asked: true, choices: { revisions: 'choice.balloonsRevisions', inline: 'choice.balloonsInline', commentsAndFormatting: 'choice.balloonsComments' } },
      insertMark: {
        label: 'field.insertMark',
        asked: true,
        choices: { underline: 'choice.markUnderline', doubleUnderline: 'choice.markDoubleUnderline', bold: 'choice.markBold', italic: 'choice.markItalic', strikethrough: 'choice.markStrikethrough', colorOnly: 'choice.markColorOnly', none: 'choice.markNone' },
      },
      insertColor: { label: 'field.insertColor', asked: true, also: { auto: 'color.author', ...COLORS } },
      deleteMark: {
        label: 'field.deleteMark',
        asked: true,
        choices: { strikethrough: 'choice.markStrikethrough', doubleStrikethrough: 'choice.markDoubleStrikethrough', hidden: 'choice.markHidden', caret: 'choice.markCaret', hash: 'choice.markHash', underline: 'choice.markUnderline', colorOnly: 'choice.markColorOnly' },
      },
      deleteColor: { label: 'field.deleteColor', asked: true, also: { auto: 'color.author', ...COLORS } },
      changedLines: { label: 'field.changedLines', asked: true, choices: { outside: 'choice.linesOutside', left: 'choice.linesLeft', right: 'choice.linesRight', none: 'choice.linesNone' } },
      changedLinesColor: { label: 'field.changedLinesColor', asked: true, also: { auto: 'color.auto', ...COLORS } },
      insertionsDeletions: { label: 'field.showChanges' },
      formatting: { label: 'field.showFormatting' },
      showComments: { label: 'field.showComments' },
      ink: { label: 'field.showInk' },
      trackFormatting: { label: 'field.trackFormatting' },
    },
    now: 'change.options',
    from: (now) => Object.fromEntries(Object.entries(now).map(([name, value]) => [name, MARK_COLORS.includes(name) ? colorChoice(value) : value])),
    send: (filled) => withColors(filled, MARK_COLORS),
  },
  'file.compare': { first: true, fields: { path: { label: 'field.revised', asked: true } } },
  'file.combine': { first: true, fields: { path: { label: 'field.revised', asked: true } } },
  'readAloud.speed': { first: true, fields: { value: { label: 'field.speed', asked: true } }, values: async () => ({ value: 1 }) },

  // Table Design and Table Layout
  'table.look': {
    first: true,
    fields: { headerRow: { label: 'field.headerRow' }, totalRow: { label: 'field.totalRow' }, bandedRows: { label: 'field.bandedRows' }, firstColumn: { label: 'field.firstColumn' }, lastColumn: { label: 'field.lastColumn' }, bandedColumns: { label: 'field.bandedColumns' } },
    now: 'table.properties',
  },
  'table.split': { first: true, fields: { columns: { label: 'field.labelColumns', asked: true } }, values: async () => ({ columns: 2 }) },
  'table.autofit': {
    first: true,
    fields: { mode: { label: 'field.autofit', asked: true, choices: { contents: 'choice.fitContents', window: 'choice.fitWindow', fixed: 'choice.fitFixed' } } },
    // Of the three, a table only says that its columns stay as wide as they are.
    values: async (query) => ({ mode: (await query<{ fixed?: boolean }>('table.properties'))?.fixed === true ? 'fixed' : undefined }),
  },
  'table.sort': {
    first: true,
    fields: { column: { label: 'field.sortColumn', asked: true }, descending: { label: 'field.descending' }, header: { label: 'field.hasHeader' } },
    values: async () => ({ column: 1, header: true }),
    // The first column is 1 to a person.
    send: ({ column, ...rest }) => ({ ...rest, ...(typeof column === 'number' ? { column: Math.max(0, column - 1) } : {}) }),
  },
  'table.toText': { first: true, fields: { separator: { label: 'field.separator', asked: true, choices: { tab: 'choice.sepTab', comma: 'choice.sepComma', paragraph: 'choice.sepParagraph' } } }, values: async () => ({ separator: 'tab' }) },
  'table.formula': { first: true, fields: { formula: { label: 'field.formula', asked: true } }, values: async () => ({ formula: '=SUM(ABOVE)' }) },

  // Picture Format, and Layout's Arrange
  'image.altText': {
    first: true,
    fields: { text: { label: 'field.altText' } },
    values: async (_, { now }) => (now?.altText == null ? null : { text: now.altText }),
    // Nothing written is no description only where there was one, which the person took out.
    send: ({ text }, start) => (text !== undefined ? { text } : start.text ? { text: '' } : null),
  },
  'image.color': {
    first: true,
    fields: {
      mode: { label: 'field.recolor', asked: true, choices: { grayscale: 'choice.grayscale', sepia: 'choice.sepia', washout: 'choice.washout', blackAndWhite: 'choice.blackAndWhite', tint: 'choice.tint', saturation: 'choice.saturation' } },
      saturation: { label: 'field.saturation' },
    },
  },
  'image.effects': { first: true, fields: { effect: { label: 'field.effect', asked: true, choices: { blur: 'choice.blur', sharpen: 'choice.sharpen', invert: 'choice.invert', posterize: 'choice.posterize', pixelate: 'choice.pixelate' } } } },
  'image.corrections': { first: true, fields: { brightness: { label: 'field.brightness' }, contrast: { label: 'field.contrast' }, sharpen: { label: 'field.sharpness' } } },
  'image.transparency': {
    first: true,
    fields: { opacity: { label: 'field.transparency', asked: true } },
    send: ({ opacity }) => ({ opacity: 1 - Math.min(100, Math.max(0, Number(opacity))) / 100 }),
  },
  'image.compress': { first: true, fields: { maxPixels: { label: 'field.longestSide', asked: true } }, values: async () => ({ maxPixels: 1600 }) },
  'image.style': { first: true, fields: { style: { label: 'field.pictureStyle', asked: true, choices: { simpleFrame: 'choice.simpleFrame', thickFrame: 'choice.thickFrame', rounded: 'choice.rounded', softEdge: 'choice.softEdge', shadow: 'choice.shadow' } } } },
  'arrange.rotation': {
    first: true,
    fields: { rotation: { label: 'field.angle', asked: true }, flipH: { label: 'field.flipH' }, flipV: { label: 'field.flipV' } },
    values: async (_, { now }) => now?.rotation ?? null,
  },
  'arrange.position': {
    first: true,
    fields: {
      preset: {
        label: 'field.place',
        asked: true,
        choices: {
          topLeft: 'menuAlign.topLeft', top: 'menuAlign.top', topRight: 'menuAlign.topRight', left: 'menuAlign.left', center: 'menuAlign.center', right: 'menuAlign.right',
          bottomLeft: 'menuAlign.bottomLeft', bottom: 'menuAlign.bottom', bottomRight: 'menuAlign.bottomRight',
        },
      },
      x: { label: 'field.fromLeft' },
      y: { label: 'field.fromTop' },
    },
  },
  'arrange.align': { first: true, fields: { value: { label: 'field.alignTo', asked: true, choices: { left: 'choice.alignLeft', center: 'choice.alignCenter', right: 'choice.alignRight' } } } },

  // Header & Footer
  'headerFooter.position': {
    first: true,
    fields: { header: { label: 'field.headerDistance', asked: true }, footer: { label: 'field.footerDistance', asked: true } },
    now: 'page.section',
  },

  // Home
  'edit.goto': { first: true, fields: { page: { label: 'field.page' }, bookmark: { label: 'field.bookmark' } } },
  'edit.pasteSpecial': {
    fields: { as: { label: 'field.pasteAs', asked: true, choices: { formatted: 'choice.pasteFormatted', html: 'choice.pasteHtml', text: 'choice.pasteText' }, also: { rtf: 'choice.pasteRtf' } } },
    values: async (_, here) => ({ as: pastable(here)[0] }),
    offers: (here) => ({ as: pastable(here) }),
  },
}

/**
 * The ways the clipboard can go in, the one that keeps most first (`paste.rs` `source`): this editor's own copy
 * (`own`), Rich Text (`text` that is its source), a web page's HTML, and always the text alone.
 */
function pastable({ given: { text, html }, own }: Here): string[] {
  const source = typeof text === 'string' ? text.trimStart() : ''
  const markup = typeof html === 'string' || (source.startsWith('<') && /<\/|\/>/.test(source))
  return [...(own ? ['formatted'] : []), ...(source.startsWith('{\\rtf') ? ['rtf'] : []), ...(markup ? ['html'] : []), 'text']
}

/** The name of the choice `value` of `field`, in the editor's language. */
export function choiceName(field: Field, value: unknown, t: (key: string) => string, locale: string): string {
  if (value === '') return t('choice.choose')
  if (typeof value === 'boolean') return t(value ? 'choice.yes' : 'choice.no')
  const key = field.choices?.[String(value)] ?? field.also?.[String(value)]
  if (key) return t(key)
  // The document's own value, which the form does not offer: a colour by what it is, another without a name.
  return field.more?.name(String(value), locale) ?? (/^#[0-9A-F]{6}$/.test(String(value)) ? String(value) : t('choice.asIs'))
}

/**
 * A form's fields as the parameters dialog takes them: of the command's schema, without what the schema says to an
 * agent. `start`: what it opens with. A choice that has to be made and starts with none has an empty one first, a
 * value of the document's that is not offered comes first, and a check box the selection has both of (null) is a
 * choice that may be left alone.
 */
export function formSchema(schema: Record<string, unknown>, form: Form, start?: Readonly<Record<string, unknown>>, offers: Readonly<Record<string, readonly string[]>> = {}): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(form.fields).flatMap(([param, field]): Array<[string, unknown]> => {
      const node = schema[param] as Record<string, unknown> | undefined
      if (!node) return []
      const { description: _, enum: __, required: ___, ...kept } = node
      if (start?.[param] === null && node.type === 'boolean') return [[param, { enum: [true, false] }]]
      const values = start ? choicesOf(field, start[param], offers[param]) : field.choices && Object.keys(field.choices)
      return [[param, { ...kept, ...(values ? { enum: values } : {}), ...(field.asked ? { required: true } : {}) }]]
    }),
  )
}

function choicesOf(field: Field, now: unknown, offered: readonly string[] | undefined): string[] | undefined {
  if (!field.choices && !field.also) return undefined
  const all = [...Object.keys(field.choices ?? {}), ...Object.keys(field.also ?? {}), ...(field.more?.values ?? [])].filter((value) => offered?.includes(value) ?? true)
  if (now == null) return field.asked ? ['', ...all] : all
  return all.includes(String(now)) ? all : [String(now), ...all]
}
