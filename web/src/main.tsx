import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, loadPhrases } from '@kition/sdk/editor'
import '@kition/sdk/editor/styles.css'
import './app.css'
import { App } from './App'
import { storedFirst, type DocAssets } from './assets'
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

// Comments are the document's threads only (D2): the kit does not hand them to a host to keep
// (no `comment-anchors`); the comments panel reads and writes them on every host alike. `exports`:
// the formats the editor frame's Export… dialog offers (KitCommon CM-F4), `file.export` answering
// each as base64 under `data`.
void connectHost({
  id: manifest.id,
  version: manifest.version,
  capabilities: ['ai', 'kdm-state', 'presence', 'history-authors'],
  brand: manifest.ui.brand,
  display: manifest.ui.display,
  exports: manifest.exports,
  exportData: manifest.agent.export.data,
  // agent.editorOnly: the editor refuses an agent's step a parameter the kit keeps for a person.
  agent: manifest.agent,
}).then(async (host) => {
  window.clearTimeout(alone)
  const phrase = await loadPhrases(PHRASES, host.init.locale)
  registerFileMenuIcons(phrase)
  // Every write of the document's file goes through `host.files` (Save, the autosave, an agent's,
  // the host's own): a .kdoc is written once the host holds its pictures (assets.ts).
  const t = createKitStrings(CATALOGS, host.init.locale)
  const openAssets: { current: DocAssets | null } = { current: null }
  host.files = storedFirst(host.files, () => openAssets.current?.keepAll() ?? null, (count) => t('picturesNotStored', { count }))
  // No StrictMode: its doubled effects would open the document twice, in two engine workers.
  root.render(<App host={host} phrase={phrase} openAssets={openAssets} />)
})
