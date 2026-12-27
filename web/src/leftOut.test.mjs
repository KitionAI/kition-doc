// What a person reads of what an answer says was left (leftOut.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { matchesLeft } from './leftOut.ts'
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
