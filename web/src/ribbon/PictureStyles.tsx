import { ContrastIcon, ImageIcon, ScalingIcon } from '@kition/tessera/icons/react'
import { CommandButton, CommandGroupButtons, RibbonGroup, useKitEditor } from '@kition/base/editor'
import { ColorChoices } from '../ColorMenus'
import { ChoiceMenu } from './ChoiceMenu'
import { PICTURE_OFF } from '../doc'
import { PictureButton } from './PictureButton'

/** Picture Format › Picture Styles: the styles (asked for by name: dialogs/forms.ts) and the line around the picture as a menu of colours. */
export function PictureStylesGroup() {
  const { phrase: p, t } = useKitEditor()
  return (
    <RibbonGroup id="menu:Picture Format/Picture Styles" label={p('Picture Styles')} icon={ImageIcon}>
      <CommandButton command="image.style" label={p('Picture Styles')} />
      <ChoiceMenu command="image.border" testId="doc-picture-border">
        <ColorChoices command="image.border" noneColor={null} noneLabel={t('menuBorders.none')} testId="doc-picture-border-colors" />
      </ChoiceMenu>
    </RibbonGroup>
  )
}

/** Picture Format › Adjust: the engine's commands, and Change Picture, which asks for the other picture as Insert › Pictures does. */
export function PictureAdjustGroup() {
  const { phrase: p } = useKitEditor()
  return (
    <RibbonGroup id="menu:Picture Format/Adjust" label={p('Adjust')} icon={ContrastIcon}>
      <CommandGroupButtons path="Picture Format/Adjust" exclude={[...PICTURE_OFF, 'image.change']} />
      <PictureButton command="image.change" label={p('Change Picture')} />
    </RibbonGroup>
  )
}

/** Picture Format › Size. "Size" alone is the paper's in the phrase catalogues of some languages. */
export function PictureSizeGroup() {
  const { t } = useKitEditor()
  return (
    <RibbonGroup id="menu:Picture Format/Size" label={t('pictureSizeTitle')} icon={ScalingIcon}>
      <CommandButton command="image.size" label={t('pictureSizeTitle')} />
    </RibbonGroup>
  )
}
