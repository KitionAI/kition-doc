import { useContext, type ReactNode } from 'react'
import { RibbonFitContext } from '@kition/tessera/ui'

/**
 * Keeps the label of a group's one menu button (Read Aloud, Arrange) however far the ribbon gives
 * way for want of room: it may go from large to small, never to an icon alone.
 */
export function Labelled({ children }: { children: ReactNode }) {
  const fit = useContext(RibbonFitContext)
  if (fit.size !== 'icon') return children
  return <RibbonFitContext.Provider value={{ ...fit, size: 'small' }}>{children}</RibbonFitContext.Provider>
}
