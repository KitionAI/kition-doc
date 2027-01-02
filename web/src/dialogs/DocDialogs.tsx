import { type MutableRefObject } from 'react'
import { usePickPicture, type PickPicture } from '../pickPicture'
import type { PresentValues } from '../doc'
import { CommentText } from './CommentText'
import { CrossReference } from './CrossReference'
import { DeletePart } from './DeletePart'
import { FieldCode } from './FieldCode'
import { FontDialog } from './FontDialog'
import { Labels } from './Labels'
import { LinkDialog } from './LinkDialog'
import { ParagraphDialog } from './ParagraphDialog'
import { PictureSize } from './PictureSize'
import { Recipients, type ReadRecipients } from './Recipients'
import { Sources } from './Sources'
import { TableProperties } from './TableProperties'
import { WordCount } from './WordCount'
import { useDocDialog } from './store'

/**
 * The editor's open dialog (`store.ts`), started again from the document at each opening; and
 * `pick`, the host's file picker for a picture, for the engine's request of it and Change Picture. `now`:
 * what the document has of what the dialogs set; `readRecipients`: has the engine read a file's list.
 */
export function DocDialogs({ pick, now, readRecipients }: { pick: MutableRefObject<PickPicture>; now: PresentValues | null; readRecipients: ReadRecipients }) {
  const { kind, count } = useDocDialog()
  const picture = usePickPicture()
  pick.current = (command) => {
    if (picture.can) picture.pick(command)
  }
  switch (kind) {
    case 'font':
      return <FontDialog key={count} />
    case 'paragraph':
      return <ParagraphDialog key={count} />
    case 'link':
      return <LinkDialog key={count} />
    case 'wordCount':
      return <WordCount key={count} />
    case 'tableProperties':
      return <TableProperties key={count} />
    case 'pictureSize':
      return <PictureSize key={count} />
    case 'crossReference':
      return <CrossReference key={count} />
    case 'citation':
      return <Sources key={count} cite />
    case 'sources':
      return <Sources key={count} cite={false} />
    case 'recipients':
      return <Recipients key={count} read={readRecipients} />
    case 'field':
      return <FieldCode key={count} />
    case 'labels':
      return <Labels key={count} recipients={now?.recipients ?? 0} />
    case 'comment':
      return <CommentText key={count} />
    case 'deletePart':
      return <DeletePart key={count} />
    default:
      return null
  }
}
