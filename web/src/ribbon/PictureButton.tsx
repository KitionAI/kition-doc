import { ImageIcon } from '@kition/tessera/icons/react'
import { RibbonButton, useKitEditor } from '@kition/base/editor'
import { usePickPicture, type PickPicture } from '../pickPicture'

/** A button that asks for a picture with the host's file picker, grey where the host has none: Insert › Pictures, and Picture Format › Change Picture. */
export function PictureButton({ command, label, size }: { command: Parameters<PickPicture>[0]; label: string; size?: 'large' }) {
  const { enabled, testId } = useKitEditor()
  const picture = usePickPicture()
  return <RibbonButton icon={ImageIcon} label={label} size={size} disabled={!picture.can || !enabled(command)} onClick={() => picture.pick(command)} data-testid={`${testId}-picture`} />
}
