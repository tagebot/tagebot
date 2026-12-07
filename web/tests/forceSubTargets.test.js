import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('force-sub target diagnostics reject invalid IDs and do not display stale results', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const { reactive, createApp, nextTick } = await import('vue')
  const data = reactive({ groupId: 'group-one', chats: [{ chat_id: 0, title: '', invite_link: '' }] })
  const calls = []
  globalThis.__botUiTestApi = async (path, options) => {
    calls.push({ path, body: JSON.parse(options.body) })
    return { status: 'ready', message: '机器人具有管理员权限' }
  }
  const temp = new URL(`./.force-sub-${randomUUID()}.mjs`, import.meta.url)
  const source = await fs.readFile(new URL('../src/components/ForceSubTargets.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(source).descriptor, { id: 'force-sub-test', inlineTemplate: true }).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
  await fs.writeFile(temp, (await transform(script, { loader: 'ts', format: 'esm' })).code)
  let app
  try {
    app = createApp((await import(temp.href)).default, data)
    app.mount('#app')
    await nextTick()
    let check = [...document.querySelectorAll('button')].find(b => b.textContent.includes('检查机器人权限'))
    check.click(); await nextTick()
    assert.equal(calls.length, 0)
    assert.match(document.body.textContent, /请输入完整的负数/)
    data.chats[0].chat_id = -1001234567890
    await nextTick(); check.click(); await nextTick(); await nextTick()
    assert.deepEqual(calls[0], { path: '/api/groups/group-one/force-sub/check', body: { chat_id: -1001234567890 } })
    assert.match(document.body.textContent, /机器人具有管理员权限/)
    data.chats[0].chat_id = -100999
    await nextTick()
    assert.doesNotMatch(document.body.textContent, /机器人具有管理员权限/)
  } finally {
    app?.unmount(); await fs.unlink(temp).catch(() => {}); delete globalThis.__botUiTestApi; dom.window.close()
  }
})
