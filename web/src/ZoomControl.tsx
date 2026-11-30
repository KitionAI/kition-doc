/**
 * The page view's zoom in the status bar: − and + go 10 points at a time to a multiple of 10, the
 * slider covers 10%–500%, the percentage opens the choices (200%, 100%, 75%, Page Width, One Page,
 * a percentage typed in), and Fit shows the current page whole, never every page squeezed into the
 * window.
 */
import { useState } from 'react'
import { Button, MenuButton, MenuItem, MenuSeparator, TextInput, ZoomControl as TesseraZoom, useKitEditor } from '@kition/sdk/editor'
import { MAX_ZOOM, MIN_ZOOM, clampZoom } from './zoom'
import { focusText } from './focus'

/** The zoom presets the choices offer, in percent. */
const PRESETS = [200, 100, 75]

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

/** The choices under the percentage. */
function ZoomChoices({ zoom, zoomTo, pageWidth, onePage }: ZoomActions) {
  const { t } = useKitEditor()
  const percent = Math.round(zoom * 100)
  const [typed, setTyped] = useState(String(percent))
  const done = (action: () => void) => () => {
    action()
    focusText()
  }
  const apply = () => {
    const value = Number(typed.replace('%', '').trim())
    if (Number.isFinite(value) && value > 0) zoomTo(value / 100)
    focusText()
  }
  return (
    <>
      {PRESETS.map((value) => (
        <MenuItem key={value} label={`${value}%`} checked={percent === value} onSelect={done(() => zoomTo(value / 100))} testId={`doc-zoom-menu-${value}`} />
      ))}
      <MenuItem label={t('pageWidth')} onSelect={done(pageWidth)} testId="doc-zoom-menu-width" />
      <MenuItem label={t('onePage')} onSelect={done(onePage)} testId="doc-zoom-menu-page" />
      <MenuSeparator />
      <div className="doc-zoom-custom">
        <span>{t('zoomCustom')}</span>
        <TextInput
          size="xs"
          width={52}
          inputMode="numeric"
          aria-label={t('zoomCustom')}
          value={typed}
          onFocus={(event) => event.currentTarget.select()}
          onChange={(event) => setTyped(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== 'Escape') event.stopPropagation()
            if (event.key === 'Enter') {
              event.preventDefault()
              // The Apply button's click: it applies and closes the menu.
              event.currentTarget.parentElement?.querySelector<HTMLButtonElement>('button')?.click()
            }
          }}
          data-testid="doc-zoom-menu-field"
        />
        <span>%</span>
        <Button variant="ghost" size="xs" onClick={apply} data-testid="doc-zoom-menu-apply">
          {t('zoomApply')}
        </Button>
      </div>
    </>
  )
}

/**
 * The status bar's zoom: Tessera's, − and + in tens, the slider giving the keyboard back to the text
 * when let go, the percentage that opens the choices, and Fit (the current page whole).
 */
export function ZoomControl(actions: ZoomActions) {
  const { t } = useKitEditor()
  const { zoom, zoomTo, onePage } = actions
  return (
    <TesseraZoom
      zoom={clampZoom(zoom)}
      onZoom={zoomTo}
      onFit={onePage}
      min={MIN_ZOOM}
      max={MAX_ZOOM}
      step="tens"
      labels={{ out: t('zoomOut'), in: t('zoomIn'), slider: t('zoomMenu'), fit: t('onePage') }}
      onSlideEnd={() => focusText()}
      testId="doc-zoom"
      renderValue={() => (
        <MenuButton
          placement="auto"
          align="end"
          trigger={({ open, toggle }) => (
            <Button variant="ghost" size="2xs" className="doc-zoom-value" aria-expanded={open} aria-haspopup="menu" title={t('zoomMenu')} onClick={toggle} data-testid="kit-zoom">
              {Math.round(zoom * 100)}%
            </Button>
          )}
        >
          <ZoomChoices {...actions} />
        </MenuButton>
      )}
    />
  )
}
