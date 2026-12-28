import { BookOpenIcon as BookOpen, FileTextIcon as FileText, GlobeIcon as Globe, ListTreeIcon as ListTree, MaximizeIcon as Maximize, ScanSearchIcon as ScanSearch, StretchHorizontalIcon as StretchHorizontal, FileIcon as File, NotebookTextIcon as NotebookText, PanelLeftIcon as PanelLeft } from '@kition/tessera/icons/react'
import { CommandButton, RibbonButton, RibbonGroup, RibbonStack, useKitEditor } from '@kition/base/editor'
import type { ViewState } from '../doc'
import { useDocQueries } from '../queries'

/** What the page view's zoom can do (`App.tsx`): View › Zoom's buttons and the status bar's menu. */
export type ZoomActions = {
  /** The view's zoom now (1 is 100%: a CSS pixel per point). */
  zoom: number
  /** Zooms the view to `zoom` (clamped to 10%–500%). */
  zoomTo: (zoom: number) => void
  /** The current page's width fills the view. */
  pageWidth: () => void
  /** The current page whole in view. */
  onePage: () => void
}

/**
 * View › Zoom zooms the page view as the status bar's zoom does: 100%, the current page whole, its
 * width. Show has the Navigation Pane (`NavigationPane.tsx`); its Ruler and Gridlines are not here:
 * the editor draws no ruler or gridlines (no button that shows nothing); the commands stay for agents
 * and the command search.
 */
export function ViewTab({ zoom }: { zoom: ZoomActions }) {
  const { phrase: p, t } = useKitEditor()
  const view: ViewState = useDocQueries().view ?? {}
  return (
    <>
      <RibbonGroup label={p('Views')} icon={BookOpen}>
        <CommandButton command="view.readMode" icon={BookOpen} size="large" pressed={view.readMode} label={p('Read Mode')} />
        <CommandButton command="view.printLayout" icon={FileText} size="large" pressed={view.mode === 'print'} label={p('Print Layout')} />
        <CommandButton command="view.webLayout" icon={Globe} size="large" pressed={view.mode === 'web'} label={p('Web Layout')} />
        <RibbonStack>
          <CommandButton command="view.outline" icon={ListTree} pressed={view.mode === 'outline'} label={p('Outline')} />
          <CommandButton command="view.draft" icon={NotebookText} pressed={view.mode === 'draft'} label={p('Draft')} />
        </RibbonStack>
      </RibbonGroup>
      <RibbonGroup label={p('Show')} icon={PanelLeft}>
        <CommandButton command="view.navigationPane" icon={PanelLeft} size="large" pressed={view.navPane} label={p('Navigation Pane')} />
      </RibbonGroup>
      <RibbonGroup label={p('Immersive')} icon={Maximize}>
        <CommandButton command="view.focus" icon={Maximize} size="large" pressed={view.focusMode} label={p('Focus')} />
      </RibbonGroup>
      <RibbonGroup label={p('Zoom')} icon={ScanSearch}>
        <RibbonButton icon={ScanSearch} size="large" label={t('zoom100')} onClick={() => zoom.zoomTo(1)} data-testid="doc-zoom-100" />
        <RibbonStack>
          <RibbonButton icon={File} label={t('onePage')} onClick={zoom.onePage} data-testid="doc-zoom-page" />
          <RibbonButton icon={StretchHorizontal} label={t('pageWidth')} onClick={zoom.pageWidth} data-testid="doc-zoom-width" />
        </RibbonStack>
      </RibbonGroup>
    </>
  )
}
