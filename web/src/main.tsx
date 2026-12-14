import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, loadPhrases } from '@kition/sdk/editor'
import '@kition/sdk/editor/styles.css'
import './app.css'
import { App } from './App'
import { CATALOGS } from './strings'
import manifest from '../../kit.json'
import { registerFileMenuIcons } from './commandIcons'

const root = createRoot(document.getElementById('root')!)

// Opened outside a host, the page says where it belongs instead of waiting forever.
const alone = window.setTimeout(() => {
  const t = createKitStrings(CATALOGS, navigator.language)
  root.render(<div className="kui-alone">{t('noHost')}</div>)
}, 3000)

// The upstream editor's translations of its English labels and command titles.
const PHRASES = import.meta.glob('./i18n/upstream/*.tsv', { query: '?raw', import: 'default' })

// The SDK negotiates comment anchors only when the host explicitly owns new threads.
const kit = {
  id: manifest.id,
  version: manifest.version,
  capabilities: ['ai', 'replica', 'presence', 'history-authors'],
  hostComments: { reveal: true },
  brand: manifest.ui.brand,
  display: manifest.ui.display,
  exports: manifest.exports,
  exportData: manifest.agent.export.data,
  // agent.editorOnly: the editor refuses an agent's step a parameter the kit keeps for a person.
  agent: manifest.agent,
}
void connectHost(kit).then(async (host) => {
  window.clearTimeout(alone)
  const phrase = await loadPhrases(PHRASES, host.init.locale)
  registerFileMenuIcons(phrase)
  // No StrictMode: its doubled effects would open the document twice, in two engine workers.
  root.render(<App host={host} phrase={phrase} />)
})
