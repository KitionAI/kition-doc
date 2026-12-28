import { useImperativeHandle, type Ref } from 'react'
import { Checkbox, EditorFrame, useFrameFind, useFramePalette, useKitEditor, type EditorFrameProps } from '@kition/base/editor'

/** The editor frame; its comments panel reads and writes the document's own threads (D2). */
export function DocFrame(props: EditorFrameProps) {
  return <EditorFrame {...props} />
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
