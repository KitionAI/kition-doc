import { PaintBucketIcon } from '@kition/tessera/icons/react'
import { CommandItem, CommandTab, MenuSeparator, RibbonGroup, useKitEditor } from '@kition/base/editor'
import { ColorChoices } from '../ColorMenus'
import { ChoiceMenu } from './ChoiceMenu'

/** The words of the ready-made watermarks (`strings.ts`, `watermark.*`): in the language of the person, as they are printed. */
const WATERMARKS = ['confidential', 'draft', 'noCopy', 'sample', 'urgent'] as const

/**
 * Design: the engine's commands (the themes, colours, fonts and spacings ask for a choice: dialogs/forms.ts), and
 * Page Background as menus: what each offers, and the row that takes it away again.
 */
export function DesignTab({ exclude }: { exclude: string[] }) {
  const { phrase: p, t } = useKitEditor()
  return (
    <>
      <CommandTab menu="Design" exclude={exclude} omit={['Page Background']} />
      <RibbonGroup id="menu:Design/Page Background" label={p('Page Background')} icon={PaintBucketIcon}>
        <ChoiceMenu command="page.watermark" testId="doc-watermark">
          {WATERMARKS.map((word) => (
            <CommandItem key={word} command="page.watermark" params={{ text: t(`watermark.${word}`), diagonal: true }} label={t(`watermark.${word}`)} />
          ))}
          <MenuSeparator />
          <CommandItem command="page.watermark" ask label={p('Custom Watermark…')} />
          <CommandItem command="page.watermark" params={{ remove: true }} label={p('Remove Watermark')} />
        </ChoiceMenu>
        <ChoiceMenu command="page.color" testId="doc-page-color">
          <ColorChoices command="page.color" noneColor={null} noneLabel={p('No Color')} testId="doc-page-color-colors" />
        </ChoiceMenu>
        <ChoiceMenu command="page.borders" testId="doc-page-borders">
          <CommandItem command="page.borders" params={{ kind: 'box' }} label={p('Box')} />
          <CommandItem command="page.borders" params={{ kind: 'none' }} label={t('menuBorders.none')} />
        </ChoiceMenu>
      </RibbonGroup>
    </>
  )
}
