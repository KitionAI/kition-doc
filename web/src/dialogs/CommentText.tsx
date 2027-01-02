import { useState } from 'react'
import { Select, useFrameComments, useKitEditor } from '@kition/base/editor'
import { keptMentions, type Mention } from '../mentions'
import { DialogShell, Row } from './Shell'

/** How much of a comment its row in the list shows. */
const SHOWN = 60

/**
 * Review › Edit Comment: the words of one of the selected thread's comments that are this person's to change, the last
 * of them at first. The people the new words still mention stay mentioned. OK runs one `comment.edit`.
 */
export function CommentText() {
  const { run, t, phrase } = useKitEditor()
  const comments = useFrameComments()
  const thread = comments?.threads.find(({ id }) => id === comments.selected)
  // As the window opens: an answer that comes in meanwhile changes nothing of what is being written.
  const [own] = useState(() => thread?.comments.filter((comment) => comments?.panelProps.canEdit?.(comment, thread) === true) ?? [])
  const [chosen, setChosen] = useState(() => own.at(-1))
  const [body, setBody] = useState(chosen?.body ?? '')
  const choose = (id: string) => {
    const next = own.find((comment) => comment.id === id)
    setChosen(next)
    setBody(next?.body ?? '')
  }
  const ok = async () => {
    if (!chosen) return false
    const before = (chosen as { mentions?: readonly Mention[] }).mentions ?? []
    return (await run('comment.edit', { id: chosen.id, body, mentions: keptMentions(chosen.body, before, body) })) != null
  }
  return (
    <DialogShell title={phrase('Edit Comment')} testId="doc-comment" onOk={ok} okDisabled={!chosen || !body.trim()}>
      {own.length > 1 ? (
        <Row label={t('commentWhich')}>
          <Select value={chosen?.id} onChange={(event) => choose(event.target.value)} data-testid="doc-comment-which">
            {own.map((comment) => (
              <option key={comment.id} value={comment.id}>
                {comment.body.length > SHOWN ? `${comment.body.slice(0, SHOWN)}…` : comment.body}
              </option>
            ))}
          </Select>
        </Row>
      ) : null}
      <Row label={t('field.comment')}>
        <textarea className="kui-field" rows={4} value={body} onChange={(event) => setBody(event.target.value)} data-first data-testid="doc-comment-body" />
      </Row>
    </DialogShell>
  )
}
