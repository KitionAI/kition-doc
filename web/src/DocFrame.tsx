import { useImperativeHandle, type Ref } from 'react'
import { Checkbox, EditorFrame, useFrameFind, useFramePalette, useKitEditor, useUi, type EditorFrameProps } from '@kition/sdk/editor'

/** A host can keep its threads and either use Doc's composer or take over the panel as well. */
export function DocFrame(props: EditorFrameProps) {
  const { host } = useKitEditor()
  const ui = useUi()
  const hostPanel = host.commentAnchors === true && ui.state('panel:comments').hostHidden
  if (!hostPanel) return <EditorFrame {...props} />
  return <EditorFrame {...props} commentOptions={{
    ...props.commentOptions,
    panel: false,
    // A host can show existing threads without offering a composer.
    selectionAnchor: host.hasService('comment.create') ? props.commentOptions?.selectionAnchor : () => null,
    onNew: (anchor) => host.service('comment.create', { anchor }),
  }} />
}

/** The File menu lives above the frame's palette provider. */
export function PaletteAction({ action }: { action: Ref<{ show: () => void } | null> }) {
  const palette = useFramePalette()
  useImperativeHandle(action, () => ({ show: () => palette?.show() }), [palette])
  return null
}

export function RegexOption({ checked, set }: { checked: boolean; set: (value: boolean) => void }) {
  const find = useFrameFind()
  const { phrase } = useKitEditor()
  return <Checkbox label={phrase('Wildcards (regex)')} checked={checked} testId="doc-find-regex" onChange={(value) => {
    set(value)
    if (find?.query) find.setQuery(find.query)
  }} />
}
