import { createRoot } from 'react-dom/client'
import { connectHost, createKitStrings, loadPhrases, toast } from '@kition/base/editor'
import '@kition/base/editor/styles.css'
import './app.css'
import { App } from './App'
import { PICTURES_WAIT_MS, Saves, answersAfter, ownFile, type PageAssets } from './assets'
import { savedWithout } from './leftOut'
import { CATALOGS } from './strings'
import manifest from '../../kit.json'
import { registerFileMenuIcons } from './commandIcons'

// Notices (Saved, a refusal) show above the status bar: at the top they covered the ribbon.
toast.configure({ placement: 'bottom', offset: 40 })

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
  // A page that goes away saves with what it has: there is no time to wait for a picture.
  let leaving = false
  window.addEventListener('pagehide', () => { leaving = true }, true)
  window.addEventListener('pageshow', () => { leaving = false })
  // Every save (Save, the autosave, an agent's, the host's own) waits for the pictures on their way
  // and is held back by none; the person is told what the file lacks (assets.ts).
  const t = createKitStrings(CATALOGS, host.init.locale)
  const load = async () => assets.open?.load()
  const assets: PageAssets = { open: null, saves: new Saves(load, () => leaving), wait: () => (leaving ? 0 : PICTURES_WAIT_MS) }
  answersAfter(host.peer as unknown as Parameters<typeof answersAfter>[0], assets.saves, load)
  host.files = ownFile(host.files, () => assets.open?.assets ?? null, (left) => {
    const { title, description } = savedWithout(t, left)
    toast.warning(title, { description })
  })
  // No StrictMode: its doubled effects would open the document twice, in two engine workers.
  root.render(<App host={host} phrase={phrase} assets={assets} />)
})
