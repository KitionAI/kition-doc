import { Button, useKitEditor } from '@kition/base/editor'
import { Panel } from '@kition/tessera/ui'
import { useDocQueries } from './queries'

/**
 * Read Mode says so: while it is on, a bar over the pages tells the person the document is open
 * for reading (typing does nothing) and has the way out, as Print Layout is.
 */
export function ReadModeBar() {
  const { run, t } = useKitEditor()
  const view = useDocQueries().view
  if (!view?.readMode) return null
  return (
    <Panel aria-label={t('readModeOn')} className="doc-bar" bodyProps={{ className: 'doc-bar-row', role: 'status' }} testId="doc-read-mode">
      <span>{t('readModeOn')}</span>
      <span style={{ flex: 1 }} />
      <Button variant="secondary" onClick={() => void run('view.printLayout')} data-testid="doc-read-mode-exit">
        {t('readModeExit')}
      </Button>
    </Panel>
  )
}
