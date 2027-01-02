import { AudioLinesIcon, FileDiffIcon as FileDiff, GaugeIcon, PlayIcon, SkipBackIcon, SkipForwardIcon, SquareIcon } from '@kition/tessera/icons/react'
import { CommandButton, CommandItem, CommandTab, MenuSeparator, RibbonGroup, RibbonMenu, useEngineQuery, useKitEditor, useReadOnly } from '@kition/base/editor'
import { Labelled } from './Labelled'

/**
 * The commands Review's buttons on them grey out without: comments, and tracked changes (App's
 * `greyed`; the button census). The engine runs them all the same (an agent's
 * call on a document without any changes nothing).
 */
export const REVIEW_OWN = {
  comments: ['comment.next', 'comment.previous', 'comment.delete', 'comment.resolve'],
  // On one thread, the selected one: an answer to it, the words of one's own comment.
  thread: ['comment.reply', 'comment.edit'],
  // The suggestion of the selected thread, else of the one the caret is in.
  suggestion: ['comment.accept', 'comment.reject'],
  changes: ['change.accept', 'change.reject', 'change.acceptAll', 'change.rejectAll', 'change.next', 'change.previous', 'change.markup', 'change.showMarkup'],
}

/**
 * Review's buttons that only answer an agent a list (proofing issues, suggestions, the reviewing
 * pane's list, the accessibility check) or need a word chosen first (Ignore All, Add to
 * Dictionary: the right-click menu on the word has them): not on the ribbon; the commands stay for agents and the command search.
 */
const HIDDEN = ['change.track', 'change.list', 'spelling.issues', 'spelling.suggestions', 'spelling.ignoreAll', 'spelling.addToDictionary', 'spelling.applySuggestion', 'spelling.thesaurus', 'file.accessibility']

/**
 * Review › Speech: one labelled Read Aloud menu of the player's commands (start, pause and go on,
 * the sentence before and after, stop, the speed, skipping citations). Read Aloud Status only
 * answers an agent; it stays for agents and the command palette.
 */
function ReadAloudGroup() {
  const { phrase: p } = useKitEditor()
  return (
    <RibbonGroup id="menu:Review/Speech" label={p('Speech')} icon={AudioLinesIcon}>
      <Labelled>
      <RibbonMenu icon={AudioLinesIcon} label={p('Read Aloud')} size="large" testId="doc-read-aloud">
        <CommandItem command="readAloud.open" icon={AudioLinesIcon} label={p('Read Aloud')} />
        <CommandItem command="readAloud.playPause" icon={PlayIcon} label={p('Play/Pause')} />
        <CommandItem command="readAloud.previous" icon={SkipBackIcon} label={p('Previous Sentence')} />
        <CommandItem command="readAloud.next" icon={SkipForwardIcon} label={p('Next Sentence')} />
        <CommandItem command="readAloud.stop" icon={SquareIcon} label={p('Stop Reading')} />
        <MenuSeparator />
        <CommandItem command="readAloud.speed" icon={GaugeIcon} label={p('Reading Speed')} ask />
        <CommandItem command="readAloud.skipCitations" label={p('Skip Citations and Bibliography')} />
      </RibbonMenu>
      </Labelled>
    </RibbonGroup>
  )
}

/**
 * Review: the engine's commands, with Track Changes pressed while changes are being tracked, and
 * Speech as one Read Aloud menu.
 */
export function ReviewTab() {
  const { phrase: p } = useKitEditor()
  const readOnly = useReadOnly()
  const info = useEngineQuery<{ trackChanges?: boolean }>('file.properties') ?? {}
  return (
    <>
      {!readOnly && <RibbonGroup label={p('Tracking')} icon={FileDiff}>
        <CommandButton command="change.track" icon={FileDiff} size="large" pressed={info.trackChanges === true} label={p('Track Changes')} />
      </RibbonGroup>}
      <CommandTab menu="Review" exclude={HIDDEN} omit={['Speech']} />
      <ReadAloudGroup />
    </>
  )
}
