import { useState } from 'react'
import { MailIcon, TextCursorInputIcon } from '@kition/tessera/icons/react'
import { CommandGroupButtons, CommandItem, CommandTab, MenuItem, RibbonGroup, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { ChoiceMenu, Nothing } from './ChoiceMenu'

/** The kinds of merge that differ in what Finish & Merge makes: a letter for each recipient on pages of its own, or one list with all of them; and an ordinary document again. The engine's others are merged as letters are (envelopes and labels have buttons of their own). */
const KINDS = ['letters', 'directory', 'normal'] as const

/** The kind of merge the person chose: the engine says it only in the answer to the choice. */
let chosen: (typeof KINDS)[number] | null = null

/** The list's fields, asked for when the menu opens. */
function MergeFields() {
  const { t } = useKitEditor()
  const fields = useEngineQuery<{ fields?: string[] }>('mailMerge.matchFields')?.fields
  if (!fields) return null
  return fields.length ? fields.map((field) => <CommandItem key={field} command="mailMerge.insertField" params={{ field }} label={field} />) : <Nothing label={t('mergeNoFields')} />
}

/** Mailings: the engine's commands, with what is merged and the merge field chosen from menus. */
export function MailingsTab({ exclude }: { exclude: string[] }) {
  const { phrase: p, t, run } = useKitEditor()
  const [kind, setKind] = useState(chosen)
  const start = (next: (typeof KINDS)[number]) =>
    void run('mailMerge.start', { kind: next }).then((answer) => {
      if (answer == null) return
      chosen = next
      setKind(next)
    })
  return (
    <>
      <RibbonGroup id="menu:Mailings/Start Mail Merge" label={p('Start Mail Merge')} icon={MailIcon}>
        <ChoiceMenu command="mailMerge.start" testId="doc-merge-start">
          {KINDS.map((each) => (
            <MenuItem key={each} label={t(`merge.${each}`)} checked={(kind ?? 'normal') === each} onSelect={() => start(each)} testId={`doc-merge-start-${each}`} />
          ))}
        </ChoiceMenu>
        <CommandGroupButtons path="Mailings/Start Mail Merge" exclude={['mailMerge.start', ...exclude]} />
      </RibbonGroup>
      <RibbonGroup id="menu:Mailings/Write & Insert Fields" label={p('Write & Insert Fields')} icon={TextCursorInputIcon}>
        <ChoiceMenu command="mailMerge.insertField" testId="doc-merge-field">
          <MergeFields />
        </ChoiceMenu>
        <CommandGroupButtons path="Mailings/Write & Insert Fields" exclude={['mailMerge.insertField', ...exclude]} />
      </RibbonGroup>
      <CommandTab menu="Mailings" exclude={exclude} omit={['Start Mail Merge', 'Write & Insert Fields']} />
    </>
  )
}
