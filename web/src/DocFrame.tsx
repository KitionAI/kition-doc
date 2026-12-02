import { useEffect, useImperativeHandle, type Ref } from 'react'
import { Checkbox, EditorFrame, useFrameFind, useFramePalette, useKitEditor, useUi, type EditorFrameProps } from '@kition/sdk/editor'
import { anchorOf } from './hostAnchors'

/** A host can keep its threads and either use Doc's composer or take over the panel as well. */
export function DocFrame(props: EditorFrameProps) {
  const { host, opens, report, t } = useKitEditor()
  const ui = useUi()
  const hostPanel = host.commentAnchors === true && ui.state('panel:comments').hostHidden
  const newAllowed = host.hasService('comment.create') && !ui.state('command:comment.add').denied
  const selectionAnchor = props.commentOptions?.selectionAnchor
  useEffect(() => {
    if (!hostPanel) return
    return opens('comment.add', async () => {
      if (!newAllowed) return
      const selection = await selectionAnchor?.()
      const anchor = anchorOf(selection, selection?.label)
      if (!anchor) return
      try {
        await host.service('comment.create', { anchor })
      } catch (error) {
        const refusal = error as { data?: { reason?: string } }
        if (refusal?.data?.reason !== 'cancelled') report(t('commandFailed'), error)
      }
    })
  }, [host, hostPanel, newAllowed, opens, report, selectionAnchor, t])
  return <EditorFrame {...props} commentOptions={hostPanel ? { ...props.commentOptions, panel: false } : props.commentOptions} />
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
