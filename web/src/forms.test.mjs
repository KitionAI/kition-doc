// What the editor asks a person for (dialogs/forms.ts): every form is of a command the engine has, with its parameters
// and its choices, and everything it says is in every language of the editor.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { FORMS, formSchema } from './dialogs/forms.ts'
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
