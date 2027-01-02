/**
 * What the editor asks a person for before it runs a command that needs values: the fields shown, in
 * order, each with its name and its choices in the editor's language, and what they start with. They show
 * in the editor frame's parameters dialog (`App.tsx` hands it the fields of the command's schema named
 * here, and no others), so nobody is asked for a parameter by the name an agent gives it. The commands
 * with a window of the editor's own are in `asks.ts`; an agent's call names its values and opens nothing.
 *
 * `form.*`, `field.*` and `choice.*` are keys of `strings.ts` (a test keeps them there, in every language, and
 * the choices those the engine takes).
 */

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/** One field: the key of its name, and of each choice by its value; `asked`: it must be filled in. */
export type Field = {
  label: string
  choices?: Readonly<Record<string, string>>
  asked?: boolean
}

export type Form = {
  fields: Readonly<Record<string, Field>>
  /** The command whose answer, without values, is what the fields start with: what the document has now. */
  now?: string
  /** What they start with otherwise (the selected text); beside them, a value the dialog does not show and the run needs. Null: there is nothing to ask about. */
  values?: (query: Query, here: { thread: string | null }) => Promise<Record<string, unknown> | null>
  /** The command run without values changes nothing, or something nobody chose: it asks first. */
  first?: boolean
  /** What the command takes for what the person filled in, where they count or measure otherwise. */
  send?: (filled: Record<string, unknown>) => Record<string, unknown>
}

const NUMBERS = { decimal: 'choice.decimal', lowerRoman: 'choice.lowerRoman', upperRoman: 'choice.upperRoman', lowerLetter: 'choice.lowerLetter', upperLetter: 'choice.upperLetter' } as const

/** The themes the engine has (`design.rs`), by name. */
const THEMES = { Classic: 'choice.themeClassic', Studio: 'choice.themeStudio', Gallery: 'choice.themeGallery', Atelier: 'choice.themeAtelier', Darkroom: 'choice.themeDarkroom', Sketchbook: 'choice.themeSketchbook' } as const

/** The selected text, for a field that names what it is of. */
const selectedText = async (query: Query) => (await query<{ text?: string }>('file.selection'))?.text?.trim() ?? ''

const entryOf = async (query: Query) => ({ entry: await selectedText(query) })

/** Where the selected object stands in its paragraph, and the description it has (`altText`). */
const description = async (query: Query) => {
  type Place = { story?: unknown; path?: number[]; off?: number }
  const { anchor, focus } = (await query<{ anchor?: Place; focus?: Place }>('file.selection')) ?? {}
  if (!focus?.path) return {}
  const paragraph = (await query<{ paragraph?: { text?: string; objects?: Array<{ altText?: string }> } }>('file.paragraph', { path: focus.path, ...(focus.story ? { story: focus.story } : {}) }))?.paragraph
  const before = [...(paragraph?.text ?? '')].slice(0, Math.min(anchor?.off ?? 0, focus.off ?? 0)).filter((char) => char === '\uFFFC').length
  return { text: paragraph?.objects?.[before]?.altText ?? '' }
}

/** The words of the comment a person edits: the first of the selected thread. */
const commentWords = async (query: Query, thread: string | null) => {
  if (!thread) return null
  const threads = await query<Array<{ id: string; comments?: Array<{ body?: string }> }>>('comment.list')
  const body = threads?.find(({ id }) => id === thread)?.comments?.[0]?.body
  return body === undefined ? null : { id: thread, body }
}

export const FORMS: Readonly<Record<string, Form>> = {
  // Design
  'theme.set': { first: true, fields: { name: { label: 'field.theme', asked: true, choices: THEMES } } },
  'theme.colors': { first: true, fields: { name: { label: 'field.themeColors', asked: true, choices: THEMES } } },
  'theme.fonts': { first: true, fields: { heading: { label: 'field.headingFont', asked: true }, body: { label: 'field.bodyFont' } } },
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
  },
  'page.watermark': { fields: { text: { label: 'field.watermark', asked: true }, diagonal: { label: 'field.diagonal' } }, values: async () => ({ diagonal: true }) },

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
    fields: { footnoteFormat: { label: 'field.footnoteNumbers', asked: true, choices: NUMBERS }, endnoteFormat: { label: 'field.endnoteNumbers', asked: true, choices: NUMBERS } },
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
  },
  'mailMerge.labels': { first: true, fields: { text: { label: 'field.labelText', asked: true }, rows: { label: 'field.labelRows' }, columns: { label: 'field.labelColumns' } }, values: async () => ({ rows: 10, columns: 3 }) },

  // Review
  'comment.edit': { first: true, fields: { body: { label: 'field.comment', asked: true } }, values: (query, { thread }) => commentWords(query, thread) },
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
      },
      noProof: { label: 'field.noProof' },
    },
    values: async (query) => {
      const props = (await query<{ props?: { lang?: unknown; noProof?: unknown } }>('format.state'))?.props
      return { ...(typeof props?.lang === 'string' ? { lang: props.lang } : {}), noProof: props?.noProof === true }
    },
  },
  'file.restrictEditing': {
    first: true,
    fields: { mode: { label: 'field.restriction', asked: true, choices: { none: 'choice.restrictNone', readOnly: 'choice.restrictReadOnly', comments: 'choice.restrictComments', trackedChanges: 'choice.restrictTracked', forms: 'choice.restrictForms' } } },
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
      deleteMark: {
        label: 'field.deleteMark',
        asked: true,
        choices: { strikethrough: 'choice.markStrikethrough', doubleStrikethrough: 'choice.markDoubleStrikethrough', hidden: 'choice.markHidden', caret: 'choice.markCaret', hash: 'choice.markHash', underline: 'choice.markUnderline', colorOnly: 'choice.markColorOnly' },
      },
      changedLines: { label: 'field.changedLines', asked: true, choices: { outside: 'choice.linesOutside', left: 'choice.linesLeft', right: 'choice.linesRight', none: 'choice.linesNone' } },
      insertionsDeletions: { label: 'field.showChanges' },
      formatting: { label: 'field.showFormatting' },
      showComments: { label: 'field.showComments' },
      trackFormatting: { label: 'field.trackFormatting' },
    },
    now: 'change.options',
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
  'table.autofit': { first: true, fields: { mode: { label: 'field.autofit', asked: true, choices: { contents: 'choice.fitContents', window: 'choice.fitWindow', fixed: 'choice.fitFixed' } } } },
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
  'image.altText': { first: true, fields: { text: { label: 'field.altText' } }, values: description, send: ({ text }) => ({ text: text ?? '' }) },
  'image.color': { first: true, fields: { mode: { label: 'field.recolor', asked: true, choices: { grayscale: 'choice.grayscale', sepia: 'choice.sepia', washout: 'choice.washout', blackAndWhite: 'choice.blackAndWhite', tint: 'choice.tint' } } } },
  'image.effects': { first: true, fields: { effect: { label: 'field.effect', asked: true, choices: { blur: 'choice.blur', sharpen: 'choice.sharpen', invert: 'choice.invert', posterize: 'choice.posterize', pixelate: 'choice.pixelate' } } } },
  'image.corrections': { first: true, fields: { brightness: { label: 'field.brightness' }, contrast: { label: 'field.contrast' }, sharpen: { label: 'field.sharpness' } } },
  'image.transparency': {
    first: true,
    fields: { opacity: { label: 'field.transparency', asked: true } },
    values: async () => ({ opacity: 50 }),
    send: ({ opacity }) => ({ opacity: 1 - Math.min(100, Math.max(0, Number(opacity))) / 100 }),
  },
  'image.compress': { first: true, fields: { maxPixels: { label: 'field.longestSide', asked: true } }, values: async () => ({ maxPixels: 1600 }) },
  'image.style': { first: true, fields: { style: { label: 'field.pictureStyle', asked: true, choices: { simpleFrame: 'choice.simpleFrame', thickFrame: 'choice.thickFrame', rounded: 'choice.rounded', softEdge: 'choice.softEdge', shadow: 'choice.shadow' } } } },
  'arrange.rotation': { first: true, fields: { rotation: { label: 'field.angle', asked: true } } },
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
  'edit.pasteSpecial': { fields: { as: { label: 'field.pasteAs', asked: true, choices: { formatted: 'choice.pasteFormatted', html: 'choice.pasteHtml', text: 'choice.pasteText' } } } },
}

/** A form's fields as the parameters dialog takes them: of the command's schema, without what the schema says to an agent. */
export function formSchema(schema: Record<string, unknown>, form: Form): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(form.fields).flatMap(([param, field]) => {
      const node = schema[param] as Record<string, unknown> | undefined
      if (!node) return []
      const { description: _, enum: __, required: ___, ...kept } = node
      const values = field.choices && Object.keys(field.choices)
      return [[param, { ...kept, ...(values ? { enum: values } : {}), ...(field.asked ? { required: true } : {}) }]]
    }),
  )
}
