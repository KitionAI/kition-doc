// Who may edit and delete a comment in the panel: its text only its author (by principal id, or by
// name for a comment that has none); an editor deletes any, a commenter their own, a reader none.
import test from 'node:test'
import assert from 'node:assert/strict'
import { commentRights, isOwnComment } from './commentRights.ts'

const bob = { me: 'user:bob', name: 'Bob' }
const comment = (id, author, name) => ({ id, author, name, body: id, created: '2026-12-14T00:00:00Z' })
const fromFile = comment('c0', 'Bob', 'Bob')
const signedIn = comment('c1', 'user:bob', 'Bob')
const other = comment('c2', 'user:cy', 'Cy')
const otherByName = comment('c3', 'Ann', 'Ann')

test('a comment is its writer’s by principal id, or by name when it has none', () => {
  assert.equal(isOwnComment(signedIn, bob), true)
  assert.equal(isOwnComment(fromFile, bob), true, 'a comment read from a file, by the name people see')
  assert.equal(isOwnComment(other, bob), false)
  assert.equal(isOwnComment(otherByName, bob), false)
  assert.equal(isOwnComment(comment('c4', 'user:bob2', 'Bob'), bob), false, 'another principal of the same name')
})

test('an editor deletes any comment and edits their own, a commenter edits and deletes their own, a reader none', () => {
  const thread = { id: 't', anchor: { ids: [] }, resolved: false, comments: [other, signedIn] }
  const mine = { id: 'u', anchor: { ids: [] }, resolved: false, comments: [signedIn, fromFile] }
  const editor = commentRights('editor', bob)
  assert.equal(editor.canEdit(other), false, 'a comment’s text is its author’s to edit, an editor’s too')
  assert.equal(editor.canEdit(signedIn), true)
  assert.equal(editor.canEdit(fromFile), true, 'a comment read from a file, by its author’s name')
  assert.equal(editor.canDelete(other, thread), true)
  const commenter = commentRights('commenter', bob)
  assert.equal(commenter.canEdit(signedIn), true)
  assert.equal(commenter.canEdit(other), false)
  assert.equal(commenter.canDelete(signedIn, thread), true, 'their reply')
  assert.equal(commenter.canDelete(other, thread), false)
  assert.equal(commenter.canDelete(signedIn, mine), true, 'a thread all theirs')
  assert.equal(commenter.canDelete(signedIn, { ...mine, comments: [signedIn, other] }), false, 'a thread with another’s reply')
  assert.equal(commentRights('editor', { me: '', name: '' }).canEdit(other), true, 'a host that names no one: the engine checks no author')
  const reader = commentRights('reader', bob)
  assert.equal(reader.canEdit(signedIn), false)
  assert.equal(reader.canDelete(signedIn, mine), false)
})
