// File › Export…: the editor frame's export dialog over the engine's `file.export`. The kit gives
// it its scopes, the parameters each adds, and the new file's name; the frame asks the engine for
// the bytes and the host writes them (kition-sdk's useExport tests cover the writing, the notice
// and a refusal).
import test from 'node:test'
import assert from 'node:assert/strict'
import { SCOPE_FORMATS, exportParams, exportPath, scopeBaseName, scopeParams } from './exportFile.ts'

test('asks the engine for the whole document as PDF, or one page as PNG', () => {
  assert.deepEqual(exportParams('pdf', 3), { format: 'pdf' })
  assert.deepEqual(exportParams('png', 3), { format: 'png', pages: '3' })
  assert.deepEqual(exportParams('png', 0), { format: 'png', pages: '1' })
})

test('names the new file after the document, in its folder', () => {
  assert.equal(exportPath('Reports/Q3.docx', 'Q3.docx', 'pdf'), 'Reports/Q3.pdf')
  assert.equal(exportPath('Q3.docx', 'Q3.docx', 'png', 2), 'Q3 - 2.png')
  assert.equal(exportPath('a/b/Plan.docx', '', 'pdf'), 'a/b/Plan.pdf')
  assert.equal(exportPath('x.docx', 'Why: now?.docx', 'pdf'), 'Why_ now_.pdf')
  assert.equal(exportPath('', '', 'pdf'), 'Document.pdf')
})

test('the scopes: the whole document and a range for PDF, the current page for both', () => {
  assert.deepEqual(SCOPE_FORMATS, { all: ['pdf'], current: ['pdf', 'png'], range: ['pdf'] })
  assert.deepEqual(scopeParams('current', 4), { pages: '4' })
  assert.deepEqual(scopeParams('all', 4), {})
  assert.deepEqual(scopeParams('range', 4), {}, 'a range adds the pages typed in the dialog')
})

test('one page of a document of several pages says which; a one-page document needs no number', () => {
  assert.equal(scopeBaseName('current', 'Docs/Report.docx', 'Report.docx', 4, 9), 'Report - 4')
  assert.equal(scopeBaseName('current', 'Docs/Report.docx', 'Report.docx', 1, 1), 'Report')
  assert.equal(scopeBaseName('all', 'Docs/Report.docx', 'Report.docx', 4, 9), 'Report')
  assert.equal(scopeBaseName('range', 'Docs/Report.docx', 'Report.docx', 4, 9), 'Report')
})
