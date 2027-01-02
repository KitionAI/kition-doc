import { PICTURE_TYPES, base64, hostKeepsAssets, putAsset, toast, useHostPick, useKitEditor } from '@kition/base/editor'
import { PicturesUnavailable, keepPicture } from './assets'

/** Asks for a picture with the host's file picker, and gives it to the command: a new one, or in place of the one selected. */
export type PickPicture = (command: 'image.insert' | 'image.change') => void

/**
 * The host's file picker for a picture of the document. A picture is kept in the host's asset store
 * first (the document names it by its hash); a host that keeps no assets takes no picture (assets.ts).
 */
export function usePickPicture(): { can: boolean; pick: PickPicture } {
  const { run, t, host } = useKitEditor()
  const picker = useHostPick()
  const work = async (command: Parameters<PickPicture>[0]) => {
    if (!hostKeepsAssets(host)) {
      toast('error', t('picturesUnavailable'))
      return
    }
    const file = await picker.pick('picture', PICTURE_TYPES)
    if (!file) return
    try {
      const store = { keeps: () => hostKeepsAssets(host), put: (bytes: Uint8Array, mime: string, name?: string) => putAsset(host, bytes, mime, name), get: async () => null }
      await keepPicture(store, new Uint8Array(file.bytes), t('picturesUnavailable'), file.name)
    } catch (error) {
      toast('error', error instanceof PicturesUnavailable ? error.message : t('pictureFailed'))
      return
    }
    await run(command, { data: base64(file.bytes) })
  }
  return { can: picker.can, pick: (command) => void work(command) }
}
