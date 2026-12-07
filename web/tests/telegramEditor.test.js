import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('Telegram editor formats selected text, adds links and safely previews content', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://example.test' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const { createApp, h, ref, nextTick } = await import('vue')
  const file = new URL(`./.telegram-editor-${randomUUID()}.mjs`, import.meta.url)
  const source = await fs.readFile(new URL('../src/components/TelegramEditor.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(source).descriptor, { id: 'telegram-editor-test', inlineTemplate: true }).content
    .replace("from '../utils/previewHtml'", "from '../src/utils/previewHtml.js'")
  await fs.writeFile(file, (await transform(script, { loader: 'ts', format: 'esm' })).code)
  let app
  try {
    const Editor = (await import(file.href)).default
    const value = ref('你好 world')
    app = createApp({ setup: () => () => h(Editor, { value: value.value, 'onUpdate:value': v => { value.value = v } }) })
    app.mount('#app')
    const text = document.querySelector('textarea')
    const button = label => [...document.querySelectorAll('button')].find(b => b.textContent === label)
    text.setSelectionRange(0, 2)
    button('粗体').click()
    await nextTick()
    assert.equal(value.value, '<b>你好</b> world')
    text.setSelectionRange(10, 15)
    const url = document.querySelector('input[aria-label="链接地址"]')
    url.value = 'https://example.test/?a=1&b=2'
    url.dispatchEvent(new Event('input', { bubbles: true }))
    await nextTick()
    button('链接').click()
    await nextTick()
    assert.match(value.value, /<a href="https:\/\/example.test\/\?a=1&amp;b=2">world<\/a>/)
    value.value = '<b>安全</b><img src=x onerror=alert(1)>'
    await nextTick()
    assert.equal(document.querySelector('details b').textContent, '安全')
    assert.equal(document.querySelector('details img'), null)
  } finally {
    app?.unmount()
    await fs.unlink(file).catch(() => {})
    dom.window.close()
  }
})
