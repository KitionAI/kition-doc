// Who may edit and delete a comment in the panel is the one rule of the shared comment commands
// (KitCommon CM-C12), which the editor's panel applies by default (kit-editor's `commentRights`):
// a comment's text only its author; one who may edit the document deletes any comment, a
// commenter only their own, a reader none. Doc gives the panel no rule of its own, so the panel
// and the engine agree.
import test from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'

const app = readFileSync(new URL('./App.tsx', import.meta.url), 'utf8')

test('the comments panel follows the shared permission rule: Doc gives no canEdit or canDelete', () => {
  assert.doesNotMatch(app, /\bcanEdit\s*[:=(]/, 'no canEdit of Doc’s own')
  assert.doesNotMatch(app, /\bcanDelete\s*[:=(]/, 'no canDelete of Doc’s own')
  assert.doesNotMatch(app, /commentRights/, 'no per-kit rule')
  assert.equal(existsSync(new URL('./commentRights.ts', import.meta.url)), false, 'the per-kit rule is gone')
})
