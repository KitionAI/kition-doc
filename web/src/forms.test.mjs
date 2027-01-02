// What the editor asks a person for (dialogs/forms.ts): every form is of a command the engine has, with its parameters
// and its choices, and everything it says is in every language of the editor.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { FORMS, choiceName, formSchema } from './dialogs/forms.ts'
import { CATALOGS, outlineEffect } from './strings.ts'

const engine = new URL('../../crates/engine/engine/src/', import.meta.url)
const rust = readdirSync(new URL('cmd/', engine)).filter((file) => file.endsWith('.rs')).map((file) => readFileSync(new URL(`cmd/${file}`, engine), 'utf8')).join('\n')
/** What the engine says of a command: from its id to the next command. */
const declared = (id) => {
  const at = rust.indexOf(`CommandSpec::new("${id}"`) < 0 ? rust.indexOf(`CommandSpec::new(\n            "${id}"`) : rust.indexOf(`CommandSpec::new("${id}"`)
  assert(at >= 0, `the engine has ${id}`)
  const next = rust.indexOf('CommandSpec::new(', at + 20)
  return rust.slice(at, next < 0 ? undefined : next)
}

test('a form is of a command the engine has, and asks for parameters it takes', () => {
  for (const [id, form] of Object.entries(FORMS)) {
    const spec = declared(id)
    for (const param of Object.keys(form.fields)) assert.match(spec, new RegExp(`"${param}"`), `${id} takes ${param}`)
  }
})

test('the choices of a form are words the engine knows, the themes all it has', () => {
  for (const [id, form] of Object.entries(FORMS)) {
    // A language is any a document may name.
    if (id === 'spelling.language') continue
    for (const [param, { choices }] of Object.entries(form.fields)) {
      for (const choice of Object.keys(choices ?? {})) assert.match(rust, new RegExp(`["|]${choice}["|]`), `${id} ${param}: ${choice}`)
    }
  }
  const themes = [...(rust.match(/const THEMES[\s\S]*?\n\];/) ?? [''])[0].matchAll(/^ {4}\(\n {8}"([^"]+)"/gm)].map(([, name]) => name)
  assert.deepEqual(Object.keys(FORMS['theme.set'].fields.name.choices), themes)
})

test('every name and every choice of a form is in every language', () => {
  for (const [language, texts] of Object.entries(CATALOGS)) {
    for (const [id, { fields }] of Object.entries(FORMS)) {
      for (const { label, choices } of Object.values(fields)) for (const key of [label, ...Object.values(choices ?? {})]) assert(texts[key], `${language}: ${id} says ${key}`)
    }
  }
})

test('what the editor says in English it says in every language', () => {
  const said = Object.keys(CATALOGS['en-US'])
  for (const [language, texts] of Object.entries(CATALOGS)) assert.deepEqual(said.filter((key) => !texts[key]), [], language)
})

test('the dialog gets the fields of the form in its order, and nothing the schema says to an agent', () => {
  const schema = { text: { type: 'string' }, html: { type: 'string' }, as: { type: 'string', enum: ['formatted', 'rtf', 'html', 'text'], description: 'how it goes in' } }
  assert.deepEqual(formSchema(schema, FORMS['edit.pasteSpecial']), { as: { type: 'string', enum: ['formatted', 'html', 'text'], required: true } })
  assert.deepEqual(formSchema({}, FORMS['edit.pasteSpecial']), {}, 'a field the engine no longer has is not asked for')
})

const english = (key) => CATALOGS['en-US'][key]
/** What the document has, with `changed`. */
const present = (changed = {}) => ({ restriction: 'none', theme: 'Classic', themeColors: 'Classic', headingFont: 'Georgia', bodyFont: 'Georgia', paragraphSpacing: 'default', watermark: null, altText: null, rotation: null, merge: 'normal', recipients: 0, suggestion: null, ...changed })
const here = (changed = {}) => ({ thread: null, now: present(), given: {}, own: false, ...changed })
/** The form of `id` as it opens: the schema the dialog gets, and what its fields start with. */
async function opened(id, place = here(), answers = {}) {
  const form = FORMS[id]
  const query = async (command) => answers[command] ?? null
  const start = form.now ? (form.from?.(answers[form.now]) ?? answers[form.now]) : form.values ? await form.values(query, place) : {}
  const schema = Object.fromEntries(Object.entries(form.fields).map(([param, field]) => [param, { type: field.choices ? 'string' : field.also ? 'object' : 'boolean' }]))
  return { start, schema: start && formSchema(schema, form, start, form.offers?.(place)) }
}

test('a form shows what the document has, and that it does not know what it has not', async () => {
  const settings = [
    ['file.restrictEditing', 'mode', 'restriction', 'readOnly'],
    ['theme.set', 'name', 'theme', 'Studio'],
    ['theme.colors', 'name', 'themeColors', 'Gallery'],
    ['theme.paragraphSpacing', 'value', 'paragraphSpacing', 'double'],
  ]
  for (const [id, param, key, value] of settings) {
    const known = await opened(id, here({ now: present({ [key]: value }) }))
    assert.equal(known.start[param], value, id)
    assert(known.schema[param].enum.includes(value) && !known.schema[param].enum.includes(''), id)
    // None of those offered: nothing is chosen, and the command waits for a choice.
    const unknown = await opened(id, here({ now: present({ [key]: null }) }))
    assert(unknown.start[param] == null && unknown.schema[param].enum[0] === '' && unknown.schema[param].required, id)
  }
  assert.deepEqual(FORMS['theme.fonts'].hints(present({ headingFont: 'Courier' })), { heading: 'Courier', body: 'Georgia' })
  const mark = { text: 'Copy', diagonal: false, color: { rgb: '#c00000' } }
  assert.deepEqual((await opened('page.watermark', here({ now: present({ watermark: mark }) }))).start, { text: 'Copy', diagonal: false, color: '#C00000' })
})

test('a choice nobody made yet is none: no form of actions opens on one of them', async () => {
  for (const [id, param] of [['theme.styleSet', 'name'], ['image.effects', 'effect'], ['image.color', 'mode'], ['image.style', 'style'], ['arrange.align', 'value'], ['mailMerge.rules', 'rule'], ['field.insertDocProperty', 'name']]) {
    const { schema } = await opened(id)
    assert.equal(schema[param].enum[0], '', id)
    assert.equal(choiceName(FORMS[id].fields[param], '', english, 'en-US'), english('choice.choose'))
  }
  assert.equal((await opened('table.autofit')).schema.mode.enum[0], '')
  assert.equal((await opened('table.autofit', here(), { 'table.properties': { fixed: true } })).start.mode, 'fixed')
})

test('a position is one of the places or how far from the left and the top, and none of them is asked for', async () => {
  const { send, fields } = FORMS['arrange.position']
  const { schema } = await opened('arrange.position')
  assert.deepEqual(schema.preset, { type: 'string', enum: Object.keys(fields.preset.choices) }, 'left alone unless it is chosen')
  assert(!schema.x.required && !schema.y.required)
  assert.deepEqual(send({ x: 0, y: 40 }, {}), { x: 0, y: 40 })
  assert.deepEqual(send({ preset: 'top' }, {}), { preset: 'top' })
  assert.equal(send({}, {}), null, 'nowhere to put it')
})

test('a picture corrected by nothing is not written again', () => {
  const { send } = FORMS['image.corrections']
  assert.equal(send({}, {}), null)
  assert.equal(send({ brightness: 0, contrast: 0 }, {}), null)
  assert.deepEqual(send({ brightness: 0, sharpen: -5 }, {}), { brightness: 0, sharpen: -5 })
})

test('a value of the document that is not offered is one more choice, by its name', async () => {
  const language = FORMS['spelling.language'].fields.lang
  for (const [lang, name] of [['uk-UA', /Ukrainian/], ['et-EE', /Estonian/], ['sr-Cyrl-RS', /Serbian/], ['yo-NG', /Yoruba/], ['de-AT', /Austrian/]]) {
    const { schema, start } = await opened('spelling.language', here(), { 'format.state': { effective: { language: lang, proofing: false } } })
    assert(start.lang === lang && start.noProof === true && schema.lang.enum.includes(lang))
    assert.match(choiceName(language, lang, english, 'en-US'), name)
  }
  for (const code of language.more.values) assert(language.more.name(code, 'zh-CN') && language.more.name(code, 'en-US'), code)
  // Text of two languages, some of it unchecked.
  const mixed = await opened('spelling.language', here(), { 'format.state': { effective: { language: null, proofing: null } } })
  assert.equal(mixed.schema.lang.enum[0], '')
  assert.deepEqual(mixed.schema.noProof, { enum: [true, false] }, 'left alone unless it is chosen')
  assert.deepEqual([true, false].map((value) => choiceName(FORMS['spelling.language'].fields.noProof, value, english, 'en-US')), ['Yes', 'No'])

  const notes = await opened('footnote.options', here(), { 'footnote.options': { footnoteFormat: 'decimalEnclosedCircle', endnoteFormat: 'cardinalText' } })
  assert(notes.schema.footnoteFormat.enum.includes('decimalEnclosedCircle') && notes.schema.endnoteFormat.enum[0] === 'cardinalText')
  assert.equal(choiceName(FORMS['footnote.options'].fields.footnoteFormat, 'decimalEnclosedCircle', english, 'en-US'), '\u2460, \u2461, \u2462')
  assert.equal(choiceName(FORMS['footnote.options'].fields.footnoteFormat, 'unheardOf', english, 'en-US'), english('choice.asIs'))
})

test('the colours of the marks are chosen by name and sent as the shared colour', async () => {
  const form = FORMS['change.options']
  const now = { insertMark: 'underline', insertColor: { auto: true }, deleteColor: { rgb: '#FF0000' }, changedLinesColor: { rgb: '#123456' } }
  const { start, schema } = await opened('change.options', here(), { 'change.options': now })
  assert.deepEqual([start.insertColor, start.deleteColor, start.changedLinesColor], ['auto', '#FF0000', '#123456'])
  assert.equal(schema.changedLinesColor.enum[0], '#123456', 'the document’s own colour is one of the choices')
  assert.deepEqual(form.send(start, start), now)
  const theme = { theme: 'accent1' }
  const [own] = (await opened('page.watermark', here({ now: present({ watermark: { text: 'A', diagonal: true, color: theme } }) }))).schema.color.enum
  assert.deepEqual(FORMS['page.watermark'].send({ color: JSON.parse(own) }, {}), { color: theme })
})

test('Alt Text stores an empty description only where the person took one out', async () => {
  const { send, values } = FORMS['image.altText']
  assert.equal(await values(null, here()), null, 'no picture')
  assert.deepEqual(await values(null, here({ now: present({ altText: 'A river' }) })), { text: 'A river' })
  assert.deepEqual(send({ text: 'A bridge' }, { text: 'A river' }), { text: 'A bridge' })
  assert.deepEqual(send({}, { text: 'A river' }), { text: '' })
  assert.equal(send({}, { text: '' }), null, 'nothing was there and nothing was written')
})

test('Paste Special offers what the clipboard has', async () => {
  const offered = async (given, own = false) => (await opened('edit.pasteSpecial', here({ given, own }))).schema.as.enum
  assert.deepEqual(await offered({ text: 'a' }), ['text'])
  assert.deepEqual(await offered({ text: 'a', html: '<b>a</b>' }), ['html', 'text'])
  assert.deepEqual(await offered({ text: 'a', html: '<b>a</b>' }, true), ['formatted', 'html', 'text'])
  assert.deepEqual(await offered({ text: '{\\rtf1 a}' }), ['text', 'rtf'])
  assert.equal((await opened('edit.pasteSpecial', here({ given: { text: '{\\rtf1 a}' } }))).start.as, 'rtf', 'what keeps most is chosen')
  assert.equal((await opened('edit.pasteSpecial', here({ given: { html: '<b>a</b>' } }))).start.as, 'html')
})

test('the names of the further choices are in every language', () => {
  for (const [language, texts] of Object.entries(CATALOGS)) {
    for (const [id, { fields }] of Object.entries(FORMS)) for (const { also } of Object.values(fields)) for (const key of Object.values(also ?? {})) assert(texts[key], `${language}: ${id} says ${key}`)
  }
})

test('the font effect Outline keeps the word a language without texts of the editor’s own has for it', () => {
  const words = (file) => new Map(readFileSync(new URL(`./i18n/upstream/${file}.tsv`, import.meta.url), 'utf8').split('\n').map((line) => line.split('\t')).map(([, from, to]) => [from, to]))
  for (const file of ['ja', 'es', 'pt-br', 'et', 'sr', 'sr-latn', 'uk']) {
    const phrases = words(file)
    assert(phrases.get('Outline') && phrases.get('Outline') !== 'Outline', file)
    assert.equal(outlineEffect(english, (word) => phrases.get(word) ?? word), phrases.get('Outline'), file)
  }
  assert.equal(outlineEffect((key) => CATALOGS['zh-CN'][key], () => 'not this'), CATALOGS['zh-CN'].textOutline)
  assert.equal(outlineEffect(english, (word) => word), 'Outline')
})
