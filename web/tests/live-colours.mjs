import assert from 'node:assert/strict'
import { open } from './hand/harness.mjs'

const e = await open({ query: 'locale=en-US&presence=1&leases=1&replica=1' })
const peer = { name: 'Ada', principal: 'ada', color: '#bd4776', selection: [] }
const pos = off => ({ story: 'body', path: [0], off })
try {
  await e.setup('select.range', { anchor: pos(0), focus: pos(3) })
  assert(await e.until(() => e.page.evaluate(() => Boolean(window.devHost.presences.at(-1)?.textRange))), 'presence carries both ends of the selected text')
  const current = await e.page.evaluate(() => window.devHost.presences.at(-1))
  for (const scheme of ['light', 'dark']) {
    await e.page.evaluate(({ current, peer, scheme }) => {
      window.devHost.setScheme(scheme)
      window.devHost.setPeers([{ ...peer, selection: current.selection, caret: current.caret, textRange: current.textRange }])
    }, { current, peer, scheme })
    for (const kind of ['caret', 'selection']) {
      const mark = e.kit.locator('[data-mark="' + kind + '"]').first()
      await mark.waitFor()
      if (kind === 'caret') assert.equal(await mark.locator('.kui-collaborator-flag').textContent(), peer.name)
      const png = await mark.screenshot()
      assert(await e.page.evaluate(async encoded => {
        const image = new Image()
        image.src = 'data:image/png;base64,' + encoded
        await image.decode()
        const canvas = document.createElement('canvas')
        canvas.width = image.width
        canvas.height = image.height
        const ctx = canvas.getContext('2d')
        ctx.drawImage(image, 0, 0)
        const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height).data
        for (let i = 0; i < pixels.length; i += 4) {
          if (pixels[i] === 189 && pixels[i + 1] === 71 && pixels[i + 2] === 118) return true
        }
        return false
      }, png.toString('base64')), scheme + ' ' + kind + ' includes the assigned colour')
    }
  }
  await e.page.emulateMedia({ media: 'print' })
  assert(await e.kit.locator('[data-mark="caret"]').first().isHidden())
} finally {
  await e.close()
}
