// What each event costs in a long document, counted, never timed in milliseconds: in an 88-page
// document made with the engine, a click, a typed character and an arrow key each send the engine
// at most a few messages and repaint the canvas at most a few times; a typed character repaints
// only the lines it changed; the picture after typing is the one a whole repaint draws; an idle
// editor repaints nothing; and 100 characters typed without a pause are all in the document within
// twice the time they take in a 5-page document. Cases:
// regressions/issue-roundtrips-per-event,
// regressions/issue-typing-burst-long-document.
// node tests/hand/roundtrips.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { makeDocument, open, segments } from './harness.mjs'

/** At most this many messages to the engine, and repaints of the canvas, per event. */
const LIMITS = {
  click: { messages: 7, repaints: 4 },
  character: { messages: 6, repaints: 4 },
  arrow: { messages: 5, repaints: 3 },
}

/**
 * Records of the editor's frame: the messages to the engine's worker (and its answers still out),
 * the canvas's repaints (each copy of the pages onto the canvas surface), and the pixels the
 * engine's renders put into the canvas's picture.
 */
const COUNT_INIT = () => {
  const counts = (window.__rt = { messages: 0, open: 0, last: 0, repaints: 0, painted: 0, patches: [] })
  const now = () => performance.now()
  const Native = window.Worker
  if (Native) {
    const post = Native.prototype.postMessage
    Native.prototype.postMessage = function (...args) {
      counts.messages += 1
      if (args[0]?.id != null) counts.open += 1
      counts.last = now()
      return post.apply(this, args)
    }
    window.Worker = function (...args) {
      const worker = new Native(...args)
      worker.addEventListener('message', (event) => {
        if (event.data?.id != null) counts.open = Math.max(0, counts.open - 1)
        counts.last = now()
      })
      return worker
    }
    window.Worker.prototype = Native.prototype
  }
  for (const Context of [window.CanvasRenderingContext2D, window.OffscreenCanvasRenderingContext2D]) {
    const proto = Context?.prototype
    if (!proto) continue
    const draw = proto.drawImage
    proto.drawImage = function (...args) {
      if (this.canvas?.classList?.contains('kui-canvas-surface')) counts.repaints += 1
      return draw.apply(this, args)
    }
    const put = proto.putImageData
    proto.putImageData = function (...args) {
      const data = args[0]
      if (data?.width) {
        counts.painted += data.width * data.height
        counts.patches.push([data.width, data.height])
      }
      return put.apply(this, args)
    }
  }
}

const LONG = 'The harbour office opens at seven and the first ferry leaves at a quarter past. Tickets are sold at the green window, and anyone carrying a bicycle pays a little more. On windy days the small boat stays tied up and everyone waits for the large one, which is slower but does not mind the waves.'

/** 700 paragraphs under a heading every ten (88 pages); `count` fewer for a short one. */
const document = (count) =>
  makeDocument('long.docx', (run) => {
    for (let index = 1; index <= count; index += 1) {
      if (index % 10 === 1) {
        run('paragraph.style', { style: 'Heading 1' })
        run('text.insert', { text: `Section ${Math.ceil(index / 10)}` })
        run('text.newParagraph')
        run('paragraph.style', { style: 'Normal' })
      }
      run('text.insert', { text: `Paragraph ${index}. ${LONG}` })
      run('text.newParagraph')
    }
    run('caret.docStart')
  })

const counts = (e) => e.frame().evaluate(() => ({ ...window.__rt, patches: window.__rt.patches.length }))
const reset = (e) => e.frame().evaluate(() => Object.assign(window.__rt, { messages: 0, repaints: 0, painted: 0, patches: [] }))
/** Until the engine has answered everything and nothing went to it for a while. */
const quiet = (e) =>
  e.until(() => e.frame().evaluate(() => window.__rt.open === 0 && performance.now() - window.__rt.last > 150), 100, 30)

/** Each event's messages and repaints, counted alone, over `events` events. */
async function perEvent(e, events, act) {
  let messages = 0
  let repaints = 0
  for (let index = 0; index < events; index += 1) {
    await quiet(e)
    await reset(e)
    await act(index)
    await quiet(e)
    const now = await counts(e)
    messages = Math.max(messages, now.messages)
    repaints = Math.max(repaints, now.repaints)
  }
  return { messages, repaints }
}

/** Points on the screen of `count` places in the text that are in view now. */
async function placesInView(e, count) {
  const places = []
  for (let paragraph = 0; places.length < count && paragraph < 40; paragraph += 1) {
    for (const ch of [3, 17, 40, 75]) {
      const at = await e.textPoint(paragraph, ch)
      if (at) places.push(at)
      if (places.length >= count) break
    }
  }
  return places
}

/** The canvas as it shows now. */
const picture = async (e) => e.page.screenshot({ clip: await e.surface() })

let short = null
let long = null
const list = [
  ['roundtrips-per-event', async (e) => {
    await e.openFile('long.docx', long)
    assert((await e.details()).pages.length >= 80, 'the long document has its pages')
    const places = await placesInView(e, 30)
    assert.equal(places.length, 30, 'thirty places in view')
    const click = await perEvent(e, 30, async (index) => {
      const { x, y } = places[index]
      await e.page.mouse.move(x, y)
      await e.page.mouse.down()
      await e.page.mouse.up()
    })
    assert(click.messages <= LIMITS.click.messages, `a click sends at most ${LIMITS.click.messages} messages (${click.messages}; 11 before stage 8)`)
    assert(click.repaints <= LIMITS.click.repaints, `a click repaints at most ${LIMITS.click.repaints} times (${click.repaints})`)
    const at = await e.textPoint(1, 20)
    await e.page.mouse.click(at.x, at.y)
    const typed = 'the quick brown fox jumps over lazy dogs'
    const character = await perEvent(e, typed.length, (index) => e.page.keyboard.type(typed[index]))
    assert(character.messages <= LIMITS.character.messages, `a character sends at most ${LIMITS.character.messages} messages (${character.messages}; 10 before stage 8)`)
    assert(character.repaints <= LIMITS.character.repaints, `a character repaints at most ${LIMITS.character.repaints} times (${character.repaints})`)
    assert((await e.paragraph(1)).paragraph.text.includes(typed), 'the text is in the document')
    const arrow = await perEvent(e, 40, () => e.page.keyboard.press('ArrowRight'))
    assert(arrow.messages <= LIMITS.arrow.messages, `an arrow sends at most ${LIMITS.arrow.messages} messages (${arrow.messages}; 9 before stage 8)`)
    assert(arrow.repaints <= LIMITS.arrow.repaints, `an arrow repaints at most ${LIMITS.arrow.repaints} times (${arrow.repaints})`)
    console.log(`  per event at most: click ${JSON.stringify(click)}, character ${JSON.stringify(character)}, arrow ${JSON.stringify(arrow)}`)
  }],
  ['click-with-comments-open', async (e) => {
    await e.openFile('long.docx', long)
    const places = await placesInView(e, 30)
    assert.equal(places.length, 30)
    await e.kit.getByTestId('doc-comments').click()
    await e.kit.getByTestId('doc-comments-panel').waitFor({ state: 'visible' })
    const click = await perEvent(e, 30, async (index) => {
      const { x, y } = places[index]
      await e.page.mouse.move(x, y)
      await e.page.mouse.down()
      await e.page.mouse.up()
    })
    assert(click.messages <= LIMITS.click.messages, `click with comments open: ${click.messages} messages`)
    console.log(`  click with comments open at most: ${JSON.stringify(click)}`)
  }],
  ['typing-repaints-its-lines', async (e) => {
    await e.openFile('long.docx', long)
    // Near the end of a paragraph of four lines: its last line changes, the three before it stay.
    const at = await e.textPoint(3, [...(await e.paragraph(3)).paragraph.text].length - 12)
    await e.page.mouse.click(at.x, at.y)
    const box = await e.surface()
    const shown = await e.view()
    for (const key of 'abcde') {
      await quiet(e)
      await reset(e)
      await e.page.keyboard.type(key)
      await quiet(e)
      const now = await counts(e)
      // Three lines of the page's width at the zoom shown (the line and as much again above and
      // below it), not the paragraph nor the canvas.
      const lines = 612 * shown.zoom * 3.5 * 22.4 * shown.zoom
      assert(now.painted > 0, 'the character is drawn')
      console.log(`  character ${key}: ${now.painted} pixels drawn, ${now.patches} patch(es)`)
      assert(now.painted <= lines, `a character repaints its lines (${now.painted} pixels, at most ${Math.round(lines)}; the canvas is ${Math.round(box.width * box.height)})`)
    }
  }],
  ['picture-is-a-whole-repaint', async (e) => {
    await e.openFile('long.docx', long)
    const at = await e.textPoint(2, 12)
    await e.page.mouse.click(at.x, at.y)
    await e.page.keyboard.type('typed by hand ', { delay: 40 })
    await e.page.keyboard.type('and fast without a pause', { delay: 0 })
    await e.page.keyboard.press('Backspace')
    await e.page.keyboard.press('Enter')
    await e.page.keyboard.type('a new paragraph that pushes the rest down', { delay: 0 })
    await quiet(e)
    const typed = await picture(e)
    // Show/Hide ¶ on and off: the engine draws the pages afresh, the same as before.
    await e.page.keyboard.press('ControlOrMeta+8')
    await e.until(async () => (await e.read('view.state')).marks === true)
    await e.page.keyboard.press('ControlOrMeta+8')
    await e.until(async () => (await e.read('view.state')).marks === false)
    await quiet(e)
    await e.wait(300)
    assert((await picture(e)).equals(typed), 'the picture after typing is the one a whole repaint draws')
  }],
  ['idle-repaints-nothing', async (e) => {
    await e.openFile('long.docx', long)
    const at = await e.textPoint(1, 5)
    await e.page.mouse.click(at.x, at.y)
    await quiet(e)
    await e.wait(500)
    await reset(e)
    await e.wait(2000)
    const now = await counts(e)
    assert.equal(now.repaints, 0, 'no repaint while nothing happens')
    assert.equal(now.messages, 0, 'no message to the engine while nothing happens')
  }],
  ['typing-burst-long-document', async (e) => {
    const burst = async (bytes) => {
      await e.openFile('burst.docx', bytes)
      const at = await e.textPoint(0, 0)
      await e.page.mouse.click(at.x, at.y)
      await quiet(e)
      const text = 'abcdefghij'.repeat(10)
      const started = Date.now()
      await e.page.keyboard.type(text, { delay: 0 })
      assert(await e.until(async () => (await e.paragraph(0)).paragraph.text.startsWith(text), 300, 20), 'all 100 characters are in the document')
      return Date.now() - started
    }
    // The short document first and last, the longer of the two, so a busy moment counts against it.
    const before = await burst(short)
    const longTime = await burst(long)
    const after = await burst(short)
    const shortTime = Math.max(before, after)
    console.log(`  100 characters: 88 pages ${longTime} ms, 5 pages ${before} and ${after} ms`)
    assert(longTime <= 2 * shortTime, `100 characters in the 88-page document take at most twice the 5-page one's time (${longTime} ms against ${shortTime} ms)`)
  }],
  ['burst-types-as-keys', async (e) => {
    await e.openFile('long.docx', long)
    const typed = 'teh cat sat. it is (c) here -- ok '
    const text = async (index) => (await e.paragraph(index)).paragraph.text
    const [slowBefore, fastBefore] = [await text(5), await text(7)]
    const slow = await e.textPoint(5, 0)
    await e.page.mouse.click(slow.x, slow.y)
    await e.page.keyboard.press('Home')
    await e.page.keyboard.type(typed, { delay: 120 })
    await quiet(e)
    const fast = await e.textPoint(7, 0)
    await e.page.mouse.click(fast.x, fast.y)
    await e.page.keyboard.press('Home')
    await e.page.keyboard.type(typed, { delay: 0 })
    await quiet(e)
    const head = async (index) => (await text(index)).slice(0, 40)
    assert.equal(await head(7), await head(5), 'typed fast, AutoCorrect and AutoFormat as typed slowly')
    assert.notEqual((await head(5)).slice(0, typed.length), typed, 'AutoCorrect ran')
    // Cmd+Z takes back the fast keys in as many steps as the slow ones.
    const undoUntil = async (index, was) => {
      let steps = 0
      while ((await text(index)) !== was && steps < 40) {
        await e.page.keyboard.press('ControlOrMeta+z')
        await quiet(e)
        steps += 1
      }
      return steps
    }
    const fastSteps = await undoUntil(7, fastBefore)
    const slowSteps = await undoUntil(5, slowBefore)
    assert(fastSteps > 0 && fastSteps < 40, `the fast keys are undone (${fastSteps} steps)`)
    assert.equal(fastSteps, slowSteps, 'the same undo steps as typed slowly')
  }],
]

await segments('roundtrips', list, async (which) => {
  long = await document(700)
  short = await document(40)
  return open({ which, init: COUNT_INIT })
})
