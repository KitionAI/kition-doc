// Chinese by hand: a double click selects a Chinese word (公园, not the whole sentence) and a single
// character on its own (的), Alt+→ goes a word at a time; the Font box takes a typed 宋体 and says
// which face draws it here; the Font Size box takes 小四 (12 pt) from its list and a typed 13, and in
// a Chinese interface shows 12 as 小四; Tab at the start of a paragraph indents its first line by
// about two characters and puts no tab in the text, Backspace takes it away; the status bar shows
// "selected / total" words, the same number Word Count shows; the Numbering menu has the Chinese
// numbers. The editor runs in Chinese (locale zh-CN).
// node tests/hand/chinese.mjs [chromium|webkit] [segment…]
import assert from 'node:assert/strict'
import { open, segments } from './harness.mjs'

const PARK = '我们一起去公园散步的时候很开心。'
const at = (path, off = 0) => ({ story: 'body', path, off })
/** Byte offset of character `ch` of `text`. */
const bytes = (text, ch) => Buffer.from([...text].slice(0, ch).join(''), 'utf8').length

/** Setup (the agent's): one 12 pt paragraph of Chinese in place of the sample's text. */
async function park(e) {
  await e.agent([
    { command: 'edit.selectAll', params: {} },
    { command: 'text.delete', params: {} },
    { command: 'text.insert', params: { text: PARK } },
    { command: 'edit.selectAll', params: {} },
    { command: 'format.fontSize', params: { size: 12 } },
    { command: 'select.range', params: { anchor: at([0]), focus: at([0]) } },
  ])
  await e.until(async () => (await e.paragraphs())[0] === PARK)
}
/** The middle of character `ch` of the first paragraph, on the page. */
async function middleOf(e, ch) {
  const a = await e.textPoint(0, ch)
  const b = await e.textPoint(0, ch + 1)
  return { x: (a.x + b.x) / 2, y: a.y }
}
/** A person's double click at `point`, apart from any press before. */
async function doubleClick(e, point) {
  await e.wait(600)
  await e.page.mouse.move(point.x, point.y)
  await e.page.mouse.down({ clickCount: 1 })
  await e.page.mouse.up({ clickCount: 1 })
  await e.page.mouse.down({ clickCount: 2 })
  await e.page.mouse.up({ clickCount: 2 })
  await e.wait(250)
}
const status = (e) => e.kit.getByTestId('doc-words').textContent()

const list = [
  ['chinese-double-click', async (e) => {
    await park(e)
    await doubleClick(e, await middleOf(e, 5))
    assert(await e.until(async () => (await e.selection())?.text === '公园'), `a double click on 公 selects 公园 (${(await e.selection())?.text})`)
    await doubleClick(e, await middleOf(e, 9))
    assert(await e.until(async () => (await e.selection())?.text === '的'), `a double click on 的 selects it alone (${(await e.selection())?.text})`)
  }],
  ['alt-arrow-by-word', async (e) => {
    await park(e)
    await e.setup('caret.set', { pos: at([0]) })
    const offs = []
    for (let step = 0; step < 3; step += 1) {
      await e.page.keyboard.press('Alt+ArrowRight')
      await e.wait(120)
      offs.push((await e.selection())?.focus?.off)
    }
    assert.equal(offs[0], bytes(PARK, 2), `Alt+→ once: after 我们 (${offs})`)
    const chars = [0, ...offs].map((off) => [...Buffer.from(PARK, 'utf8').subarray(0, off).toString('utf8')].length)
    for (let index = 1; index < chars.length; index += 1) {
      const went = chars[index] - chars[index - 1]
      assert(went >= 1 && went <= 4, `each Alt+→ goes one word, not the sentence (${chars})`)
    }
    await e.page.keyboard.press('Alt+ArrowLeft')
    await e.wait(120)
    assert.equal((await e.selection())?.focus?.off, offs[1], 'Alt+← a word back')
  }],
  ['font-box', async (e) => {
    await park(e)
    await e.setup('select.range', { anchor: at([0]), focus: at([0], bytes(PARK, 15)) })
    const box = e.kit.getByTestId('doc-font')
    await box.click()
    await e.page.keyboard.press('ControlOrMeta+a')
    await e.page.keyboard.type('宋体')
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontFamilyEastAsian === '宋体'), `the selection's Chinese font is 宋体 (${JSON.stringify(await e.read('format.state'))})`)
    const state = (await e.read('format.state'))?.effective
    assert.equal(state.fontFamily, '宋体', 'its font too')
    assert(await e.until(async () => (await box.inputValue()) === '宋体'), 'the box shows 宋体')
    // The box shows the font's name alone; the face that draws it here is in its tooltip, named as
    // the engine draws it.
    const holder = e.kit.getByTestId('doc-font-box')
    assert(await e.until(async () => (await holder.getAttribute('data-font-shown')) === state.fontFamilyShown), `the box says which face draws it here (${await holder.getAttribute('data-font-shown')})`)
    assert.equal(await holder.getAttribute('title'), `显示为 ${state.fontShown}`, 'in its tooltip')
    assert.equal(await box.inputValue(), '宋体', 'the box holds the font\'s name alone')
    assert.equal(await holder.getByText(state.fontShown, { exact: false }).count(), 0, 'nothing beside the name')
    assert(state.fontShown && state.fontShown !== '宋体', `no face is named 宋体 here (${state.fontShown})`)
    assert(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink'), `the keyboard is back in the text (${await e.active()})`)
    assert.equal((await e.selection())?.text, PARK.slice(0, 15), 'the selection stays')
    // The list: the document's fonts, the Chinese fonts, each with what draws it.
    await e.kit.getByTestId('doc-font-arrow').click()
    const chinese = e.kit.getByTestId('doc-font-group-chinese')
    assert(await e.until(() => chinese.isVisible()), 'the list has the Chinese fonts')
    for (const name of ['黑体', '楷体', '仿宋', '微软雅黑', '等线']) assert((await chinese.getByTestId(`doc-font-item-${name}`).count()) === 1, `${name} is listed`)
    assert((await e.kit.getByTestId('doc-font-group-document').getByTestId('doc-font-item-宋体').count()) === 1, '宋体 is among the document\'s fonts now')
    await chinese.getByTestId('doc-font-item-黑体').click()
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontFamilyEastAsian === '黑体'), 'a click on 黑体 sets it')
    assert(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink'), `the keyboard is back in the text (${await e.active()})`)
  }],
  ['size-box', async (e) => {
    await park(e)
    await e.setup('select.range', { anchor: at([0]), focus: at([0], bytes(PARK, 4)) })
    await e.setup('format.fontSize', { size: 20 })
    const box = e.kit.getByTestId('doc-size')
    await e.kit.getByTestId('doc-size-arrow').click()
    const item = e.kit.getByTestId('doc-size-item-小四')
    assert(await e.until(() => item.isVisible()), 'the list has the Chinese sizes')
    await item.click()
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 12), `小四 is 12 pt (${(await e.read('format.state'))?.effective?.fontSize})`)
    assert(await e.until(async () => (await box.inputValue()) === '小四'), `a Chinese interface shows 12 as 小四 (${await box.inputValue()})`)
    await box.click()
    await e.page.keyboard.press('ControlOrMeta+a')
    await e.page.keyboard.type('13')
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 13), `a typed 13 is 13 pt (${(await e.read('format.state'))?.effective?.fontSize})`)
    assert(await e.until(async () => (await box.inputValue()) === '13'), 'the box shows 13')
    await box.click()
    await e.page.keyboard.press('ControlOrMeta+a')
    await e.page.keyboard.type('五号')
    await e.page.keyboard.press('Enter')
    assert(await e.until(async () => (await e.read('format.state'))?.effective?.fontSize === 10.5), 'a typed 五号 is 10.5 pt')
    assert(await e.until(async () => (await e.active()) === 'textarea.kui-text-sink'), `the keyboard is back in the text (${await e.active()})`)
  }],
  ['tab-first-line-indent', async (e) => {
    await park(e)
    await e.setup('caret.set', { pos: at([0]) })
    await e.page.keyboard.press('Tab')
    assert(await e.until(async () => Math.abs(((await e.paragraph(0))?.resolved?.indentFirst ?? 0) - 24) < 0.01), `two characters of 12 pt text: 24 pt (${(await e.paragraph(0))?.resolved?.indentFirst})`)
    assert.equal((await e.paragraphs())[0], PARK, 'no tab character in the paragraph')
    await e.page.keyboard.press('Backspace')
    assert(await e.until(async () => ((await e.paragraph(0))?.resolved?.indentFirst ?? 0) === 0), 'Backspace takes the indent away')
    assert.equal((await e.paragraphs())[0], PARK, 'and deletes nothing')
    // Inside the text Tab is a tab character.
    await e.setup('caret.set', { pos: at([0], bytes(PARK, 2)) })
    await e.page.keyboard.press('Tab')
    assert(await e.until(async () => (await e.paragraphs())[0] === `我们\t${PARK.slice(2)}`), 'Tab inside the text: a tab character')
  }],
  ['word-count', async (e) => {
    await park(e)
    await e.setup('caret.set', { pos: at([0]) })
    assert(await e.until(async () => (await status(e)) === '15 个字'), `fifteen characters, the full stop not counted (${await status(e)})`)
    await doubleClick(e, await middleOf(e, 5))
    assert(await e.until(async () => (await status(e)) === '2/15 个字'), `selected / total (${await status(e)})`)
    await e.setup('caret.set', { pos: at([0]) })
    await e.kit.getByTestId('ribbon-tab-review').click()
    await e.wait(250)
    await (await e.ribbon('doc-cmd-file.wordCount')).click()
    const words = e.kit.getByTestId('doc-word-count-words')
    assert(await e.until(async () => (await words.textContent()) === '15'), `Word Count says the same (${await words.textContent()})`)
    await e.kit.getByTestId('doc-word-count-ok').click()
    await e.kit.getByTestId('ribbon-tab-home').click()
  }],
  ['chinese-numbering', async (e) => {
    await park(e)
    await e.setup('caret.set', { pos: at([0]) })
    await e.kit.getByTestId('doc-numbering').click()
    const item = e.kit.getByText('一、 二、 三、')
    assert(await e.until(() => item.isVisible()), 'the Numbering menu has 一、二、三、')
    await item.click()
    const level = async () => (await e.read('list.get').catch(() => null))?.levels?.[0] ?? null
    assert(await e.until(async () => (await level())?.format === 'chineseCounting'), `the paragraph is numbered in Chinese (${JSON.stringify(await level())})`)
    assert.equal((await level()).text, '%1、', 'as 一、')
  }],
]

await segments('chinese', list, async (which) => {
  const e = await open({ which, query: 'locale=zh-CN' })
  return e
})
