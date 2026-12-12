import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('robot controls open, submit only changed settings and register a webhook', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/bots' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event', 'localStorage']) globalThis[key] = dom.window[key]
  const requests = []
  let groupRefreshes = 0
  let groupReloadFails = false
  const groupStore = {
    groups: [], currentGroupId: '', currentGroup: null,
    async loadGroups() { groupRefreshes++; if (groupReloadFails) throw new Error('offline') },
  }
  globalThis.__botUiTestGroupStore = groupStore
  const bot = { id: 'bot-1', name: 'Original', mode: 'polling', is_active: true, webhook_url: '', username: 'test_bot', tg_bot_id: 123 }
  globalThis.__botUiTestApi = async (path, options = {}) => {
    requests.push({ path, options })
    if (path === '/api/bots' && options.method === 'POST') return { ok: true, webhook_setup: 'failed' }
    if (path === '/api/bots') return { bots: [bot] }
    if (path.endsWith('/reception-status')) return { mode: 'polling', webhook_matches: false, pending_update_count: 3, last_error_message: 'conflict' }
    if (path.endsWith('/webhook')) return { webhook_url: 'https://admin.example.test/api/webhook/bot-1' }
    return { ok: true }
  }
  const source = await fs.readFile(new URL('../src/views/BotsView.vue', import.meta.url), 'utf8')
  const descriptor = parse(source).descriptor
  const script = compileScript(descriptor, { id: 'bots-test', inlineTemplate: true }).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/auth'", "from './fixtures/bot-ui-stubs.mjs'")
  const output = await transform(script, { loader: 'ts', format: 'esm' })
  const tmp = new URL(`./.bots-${randomUUID()}.mjs`, import.meta.url)
  await fs.writeFile(tmp, output.code)
  let app
  try {
    const { default: BotsView } = await import(pathToFileURL(fileURLToPath(tmp)).href)
    const { createApp, nextTick } = await import('vue')
    app = createApp(BotsView)
    app.mount('#app')
    const tick = async () => { await new Promise(resolve => setTimeout(resolve, 0)); await nextTick() }
    await tick()
    const button = text => [...document.querySelectorAll('button')].find(el => el.textContent.includes(text))
    assert.ok(button('设置 Webhook'))
    button('设置 Webhook').click()
    await tick()
    assert.match(document.querySelector('[role="dialog"]').textContent, /注册 Telegram Webhook/)
    const webhookInput = document.querySelector('[role="dialog"] input')
    assert.equal(webhookInput.value, 'https://admin.example.test')
    webhookInput.value = 'http://admin.example.test'
    webhookInput.dispatchEvent(new Event('input', { bubbles: true }))
    button('立即注册 Webhook').click()
    await tick()
    assert.match(document.querySelector('[role="dialog"]').textContent, /请输入有效的公网 HTTPS 地址/)
    assert.equal(requests.some(x => x.path.endsWith('/webhook')), false)
    webhookInput.value = 'https://admin.example.test'
    webhookInput.dispatchEvent(new Event('input', { bubbles: true }))
    button('立即注册 Webhook').click()
    await tick()
    assert.deepEqual(JSON.parse(requests.find(x => x.path.endsWith('/webhook')).options.body), { public_base_url: 'https://admin.example.test' })
    button('编辑配置').click()
    await tick()
    const dialog = document.querySelector('[role="dialog"]')
    assert.match(dialog.textContent, /编辑机器人配置/)
    const name = dialog.querySelector('input')
    name.value = 'Updated'
    name.dispatchEvent(new Event('input', { bubbles: true }))
    button('保存配置').click()
    await tick()
    const update = requests.find(x => x.path === '/api/bots/bot-1' && x.options.method === 'PUT')
    assert.deepEqual(JSON.parse(update.options.body), { name: 'Updated' })
    button('+ 添加机器人').click()
    await tick()
    const createDialog = document.querySelector('[role="dialog"]')
    const mode = createDialog.querySelector('select')
    mode.value = 'webhook'
    mode.dispatchEvent(new Event('change', { bubbles: true }))
    await tick()
    const publicUrl = [...createDialog.querySelectorAll('input')].find(el => el.placeholder.includes('PUBLIC_URL'))
    assert.equal(publicUrl.value, 'https://admin.example.test')
    button('保存机器人').click()
    await tick()
    assert.match(document.body.textContent, /机器人已添加，但 Webhook 自动注册未能确认/)
    const create = requests.find(x => x.path === '/api/bots' && x.options.method === 'POST')
    assert.equal(JSON.parse(create.options.body).public_base_url, 'https://admin.example.test')
    assert.ok(button('设置 Webhook'))
    button('删除').click()
    await tick()
    assert.equal(requests.some(x => x.path === '/api/bots/bot-1' && x.options.method === 'DELETE'), true)
    assert.equal(groupRefreshes, 1)
    groupStore.groups = [{ id: 'g1', bot_id: 'bot-1' }, { id: 'g2', bot_id: 'bot-2' }]
    groupStore.currentGroupId = 'g1'
    groupStore.currentGroup = groupStore.groups[0]
    dom.window.localStorage.setItem('tagebot_current_group_id', 'g1')
    groupReloadFails = true
    button('删除').click()
    await tick()
    assert.deepEqual(groupStore.groups, [{ id: 'g2', bot_id: 'bot-2' }])
    assert.equal(groupStore.currentGroupId, '')
    assert.equal(groupStore.currentGroup, null)
    assert.equal(dom.window.localStorage.getItem('tagebot_current_group_id'), null)
    button('检查接收状态').click()
    await tick()
    assert.match(document.querySelector('[role="dialog"]').textContent, /不一致/)
    assert.match(document.querySelector('[role="dialog"]').textContent, /最近错误：conflict/)
  } finally {
    app?.unmount()
    await fs.unlink(tmp).catch(() => {})
    delete globalThis.__botUiTestApi
    delete globalThis.__botUiTestGroupStore
    dom.window.close()
  }
})
