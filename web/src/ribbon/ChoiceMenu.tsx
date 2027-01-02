import { type ReactNode } from 'react'
import { CommandItem, MenuItem, RibbonMenu, commandIcon, useKitEditor } from '@kition/base/editor'

/** A command that needs a choice as a button whose menu has the choices, with the command's icon and name. */
export function ChoiceMenu({ command, testId, children }: { command: string; testId: string; children: ReactNode }) {
  const { byId, enabled, phrase } = useKitEditor()
  const known = byId.get(command)
  if (!known) return null
  return (
    <RibbonMenu icon={commandIcon(known)} label={phrase(known.title)} disabled={!enabled(command)} testId={testId}>
      {children}
    </RibbonMenu>
  )
}

/** The choices of one parameter as a menu's rows; `now`: the one that holds, marked (undefined marks none). */
export function Choices({ command, param, choices, now }: { command: string; param: string; choices: ReadonlyArray<readonly [value: unknown, label: string]>; now?: unknown }) {
  return (
    <>
      {choices.map(([value, label]) => (
        <CommandItem key={String(value)} command={command} params={{ [param]: value }} label={label} {...(now === undefined ? {} : { checked: now === value })} />
      ))}
    </>
  )
}

/** A menu's row that says why there is nothing to choose. */
export const Nothing = ({ label }: { label: string }) => <MenuItem label={label} disabled onSelect={() => undefined} />
