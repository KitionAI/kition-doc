import type { OverlayDrawer } from '@kition/base/editor'
import { overlayCss } from '@kition/base/editor'

/**
 * The labels of the header and footer areas while one of them is edited: the engine draws a dashed
 * edge along each area and names it `Header` or `Footer` at its left
 * (`bindings/wasm/src/stories.rs`); the editor draws the name in the person's language as a small
 * tab on the edge, inside its own area (above the header's edge, below the footer's), so it never
 * covers the body's text; in the kit's colour on the page's.
 */
export function flowLabels(name: (area: 'header' | 'footer') => string): OverlayDrawer {
  return (overlay, { context, toScreen, style }) => {
    if (overlay.kind !== 'label' || (overlay.text !== 'Header' && overlay.text !== 'Footer')) return false
    const header = overlay.text === 'Header'
    const text = name(header ? 'header' : 'footer')
    const at = toScreen(overlay.x, overlay.y)
    context.font = style.font
    const width = Math.ceil(context.measureText(text).width) + 12
    const height = 18
    const top = header ? at.y - height : at.y
    const color = overlayCss(overlay.color)
    context.fillStyle = style.surface
    context.strokeStyle = color
    context.lineWidth = 1
    context.beginPath()
    context.roundRect(Math.round(at.x) + 0.5, Math.round(top) + 0.5, width, height, header ? [3, 3, 0, 0] : [0, 0, 3, 3])
    context.fill()
    context.stroke()
    context.fillStyle = color
    context.textBaseline = 'middle'
    context.fillText(text, Math.round(at.x) + 6.5, Math.round(top) + height / 2 + 0.5)
    return true
  }
}
