import type { HostConnection, KitModuleManifest } from '@kition/sdk/editor'
import { canvasColor } from './backdrop'
import { FONTS, LAZY_FONTS } from './fonts'
import { onMac } from './keys'
import kit from '../../kit.json'

/** Where the package serves font files from. */
const served = (files: string[]) => files.map((file) => new URL(`./fonts/${file}`, document.baseURI).href)

/** The engine, from this package's own folder, on the host's canvas color. Called after the theme is applied. */
export function engineManifest(host: HostConnection): KitModuleManifest {
  const identity = host.init.document.comments
  const readOnly = host.readOnly === true
  const canvas = canvasColor()
  return {
    kitId: 'kit.doc',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_doc_kit',
    documentClass: 'DocDocument',
    // Readers see the printed page, including full-strength headers and footers.
    setup: [
      { method: 'setEditing', args: [!readOnly] },
      ...(identity?.me || identity?.name ? [{ method: 'setCommentIdentity', args: [identity.me ?? '', identity.name ?? ''] }] : []),
      // A Mac's keys: Cmd+Left and Cmd+Right go to the ends of the line, Option+Left and
      // Option+Right a word (the engine has no platform of its own).
      ...(onMac() ? [{ method: 'setMac', args: [true] }] : []),
      ...(canvas ? [{ method: 'setBackdrop', args: [canvas] }] : []),
      ...(readOnly && identity?.canComment ? [{ method: 'setCommentOnly', args: [true] }] : []),
      // Comments are named by their KDM objects' ids, and a read-only session refuses a command
      // that makes the KDM state (`comment.list` too): every comment is one from the start.
      ...(readOnly ? [{ method: 'holdComments', args: [] }] : []),
    ],
    fonts: served(FONTS),
    lazyFonts: served(LAZY_FONTS),
    // What a commenter's read-only session runs (kit.json `collaboration.comments.commands`).
    commentCommands: kit.collaboration.comments.commands,
  }
}
