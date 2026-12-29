// What a person reads of what an answer says was left (leftOut.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { matchesLeft, openedFlattened, tellFlattened } from './leftOut.ts'
import { CATALOGS } from './strings.ts'

const t = (language) => (key, params = {}) => {
  const text = CATALOGS[language][key]
  assert.ok(text, `${language} has ${key}`)
  return text.replace(/\{(\w+)\}/g, (_, name) => String(params[name]))
}

test('a replacement tells of the matches it left that the find bar does not count', () => {
  // Every match in the text went; one in a footer's locked control stays.
  assert.equal(matchesLeft(t('en-US'), { count: 0, replaced: 3, remaining: 1 }).title, '1 match was not replaced')
  assert.equal(matchesLeft(t('zh-CN'), { count: 1, replaced: 3, remaining: 12 }).title, '有 12 处没有替换')
  for (const language of Object.keys(CATALOGS)) assert.ok(matchesLeft(t(language), { count: 0, remaining: 2 }).description)
  // What the bar counts needs no notice: a find, one match replaced, all of them, those left in the text.
  for (const answer of [null, {}, { count: 4, current: 1 }, { count: 3, replaced: 1, remaining: 3 }, { count: 0, replaced: 9 }, { count: 2, replaced: 9, remaining: 2 }]) {
    assert.equal(matchesLeft(t('en-US'), answer), null)
  }
})

test('a file nested too deep to be kept apart says how many fields and tables, and the limit', () => {
  assert.equal(openedFlattened(t('en-US'), { fields: 0, tables: 0 }), null)
  assert.equal(openedFlattened(t('en-US'), { fields: 1, tables: 0 }).description, '1 field is more than 32 levels deep.')
  assert.match(openedFlattened(t('en-US'), { fields: 3, tables: 2 }).description, /^3 fields .*32 levels.* 2 tables .*24 levels/)
  assert.match(openedFlattened(t('zh-CN'), { fields: 3, tables: 1 }).description, /3 个域.*32.*1 个表格.*24/)
  for (const language of Object.keys(CATALOGS)) assert.ok(openedFlattened(t(language), { fields: 2 }).title)
})

test('the editor tells of each file nested too deep as it opens, once', async () => {
  const opened = (fields) => ({ invoke: async (name) => (name === 'flattened' ? JSON.stringify({ fields, tables: 0 }) : '') })
  const [told, said] = [new WeakSet(), []]
  const open = (doc, language = 'en-US') => tellFlattened(told, doc, t(language), (title, description) => said.push([title, description]))
  const deep = opened(1)
  for (const doc of [opened(0), deep, opened(0), opened(1)]) await open(doc)
  assert.equal(said.length, 2)
  assert.deepEqual(said[0], [CATALOGS['en-US'].nestedTooDeep, '1 field is more than 32 levels deep.'])
  // The document in view is not told of again when the language changes.
  await open(deep, 'zh-CN')
  assert.equal(said.length, 2)
  // The editor does so with a notice, for each document it gets.
  const app = readFileSync(new URL('./App.tsx', import.meta.url), 'utf8')
  assert.match(app, /if \(doc\) void tellFlattened\(toldFlattened\.current, doc, t, \(title, description\) => toast\('warning', title, description\)\).*\n  \}, \[doc, t\]\)/)
})
