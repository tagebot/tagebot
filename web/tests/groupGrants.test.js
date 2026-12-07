import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('super admin reviews and changes one user’s group grants', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://example.test/users' })
  for (const key of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[key] = dom.window[key]
  globalThis.__botUiTestAuthStore = { isSuperAdmin: true, user: { id: 'root' } }
  const calls = []
  globalThis.__botUiTestApi = async (url, options = {}) => {
    calls.push({url, method: options.method || 'GET'})
    if (url === '/api/users') return { users: [{id:'operator',username:'Alice',role:'group_mod',is_active:true}] }
    if (url === '/api/groups') return { groups: [{id:'ga',title:'群 A',tg_chat_id:-100,bot_id:'bot'},{id:'gb',title:'群 B',tg_chat_id:-200,bot_id:'bot'}] }
    if (url === '/api/bots') return { bots: [{id:'bot',name:'共享 Bot'}] }
    if (url === '/api/users/operator/group-grants') return { grants:[{group_id:'ga'}] }
    return { ok:true }
  }
  const file = new URL(`./.group-grants-${randomUUID()}.mjs`, import.meta.url)
  const source = await fs.readFile(new URL('../src/views/UsersView.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(source).descriptor,{id:'group-grants',inlineTemplate:true}).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/auth'", "from './fixtures/bot-ui-stubs.mjs'")
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    const { createApp, nextTick } = await import('vue')
    const flush = async () => { await new Promise(r => setTimeout(r,0)); await nextTick() }
    app = createApp((await import(file.href)).default); app.mount('#app'); await flush()
    const button = name => [...document.querySelectorAll('button')].find(b => b.textContent === name)
    button('管理群授权').click(); await flush()
    const select = document.querySelector('[role="dialog"] select')
    assert.equal(select.multiple,true)
    assert.deepEqual([...select.selectedOptions].map(o => o.value),['ga'])
    for (const option of select.options) option.selected = option.value === 'gb'
    assert.deepEqual([...select.options].filter(o => o.selected).map(o => o.value),['gb'])
    assert.deepEqual([...select.selectedOptions].map(o => o.value),['gb'])
    select.dispatchEvent(new Event('change',{bubbles:true})); await nextTick()
    button('保存群授权').click(); await flush()
    assert.ok(calls.some(c => c.url === '/api/users/operator/group-grants/ga' && c.method === 'DELETE'))
    assert.ok(calls.some(c => c.url === '/api/users/operator/group-grants/gb' && c.method === 'PUT'), JSON.stringify({calls,error:globalThis.__botUiTestLastError}))
  } finally {
    app?.unmount(); await fs.unlink(file).catch(() => {}); delete globalThis.__botUiTestAuthStore; delete globalThis.__botUiTestApi; dom.window.close()
  }
})
