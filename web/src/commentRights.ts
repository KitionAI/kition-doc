import type { CommentData, CommentThreadData } from '@kition/tessera/ui'

/**
 * Who may edit and delete which comment in the comments panel (the engine checks the same): a
 * comment's text is edited only by its author, editors included; an editor deletes any comment, a
 * commenter only their own (a thread with its replies only when every comment in it is theirs);
 * a reader neither.
 */
export type CommentRole = 'editor' | 'commenter' | 'reader'

/** The person, as the host names them (`document.comments`' `me` and `name`). */
export type CommentIdentity = { me: string; name: string }

/**
 * Whether `comment` (as `comment.list` answers it: `author` its writer's principal id, or the name
 * people see when it has none; `name` that name) is `who`'s own: by principal id, else (a comment
 * read from a file, or written by name only) by name.
 */
export function isOwnComment(comment: Pick<CommentData, 'author' | 'name'>, who: CommentIdentity): boolean {
  const name = comment.name ?? comment.author
  const principal = comment.author !== '' && comment.author !== name
  if (principal) return who.me !== '' && comment.author === who.me
  return (who.name !== '' && name === who.name) || (who.me !== '' && name === who.me)
}

/** The panel's `canEdit` and `canDelete` for `role`. */
export function commentRights(role: CommentRole, who: CommentIdentity) {
  const own = (comment: CommentData) => isOwnComment(comment, who)
  // A host that names no one: the editor's person is whoever wrote (the engine checks no author then).
  const anonymous = who.me === '' && who.name === ''
  const canEdit = (comment: CommentData) => role !== 'reader' && (anonymous ? role === 'editor' : own(comment))
  const canDelete = (comment: CommentData, thread: CommentThreadData) => {
    if (role === 'editor') return true
    if (role !== 'commenter') return false
    // Deleting a thread's first comment deletes the thread.
    return thread.comments[0]?.id === comment.id ? thread.comments.every(own) : own(comment)
  }
  return { canEdit, canDelete }
}
