import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

const source = await fs.readFile(new URL('../src/utils/lotteryCommand.ts', import.meta.url), 'utf8')
const utilCode = (await transform(source, { loader: 'ts', format: 'esm' })).code
const helpers = await import(`data:text/javascript;base64,${Buffer.from(utilCode).toString('base64')}`)

test('lottery command validation supports literal Chinese text and normalizes slash commands', () => {
  assert.equal(helpers.normalizeLotteryCommand(' /JOIN_Event '), '/join_event')
  for (const command of ['', '参加周年庆', 'VIP2026', '/join_event', '奖'.repeat(32)]) assert.equal(helpers.lotteryCommandError(command), '')
  for (const command of ['参加 活动', '报名@bot', '/', '/中文', '奖'.repeat(33), '🎁抽奖']) assert.notEqual(helpers.lotteryCommandError(command), '')
})

test('lottery editor creates, edits and disables per-activity participation commands', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/lotteries/list' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const records = [{ id: 'active', group_id: 'group', bot_id: 'bot-a', title: '周年庆', status: 'active', cost_points: 20, conditions: { join_command: '周年报名' } }, { id: 'finished', group_id: 'group', bot_id: 'bot-a', title: '历史活动', status: 'drawn', conditions: {} }]
  const { reactive } = await import('vue')
  globalThis.__botUiTestGroupStore = reactive({ currentGroupId: 'group' })
  globalThis.__botUiTestRoute = reactive({ name: 'lotteries-list' })
  const writes = []
  globalThis.__botUiTestApi = async (url, options) => {
    if (!options) return url === '/api/groups' ? { groups: [{ id: 'other', bot_id: 'bot-b', title: '其他群', tg_chat_id: -200, chat_type: 'supergroup', is_active: true }, { id: 'group', bot_id: 'bot-a', title: '测试群', tg_chat_id: -100, chat_type: 'supergroup', is_active: true }] } : { lotteries: records }
    const body = JSON.parse(options.body)
    writes.push({ url, method: options.method, body })
    if (options.method === 'PUT') records[0].conditions.join_command = body.join_command
    if (url === '/api/lotteries/preview') return { ok: true, recipient: { id: 123, name: '测试群主' } }
    return { ok: true, lottery: records[0] }
  }
  const key = randomUUID()
  const tempUtil = new URL(`./.lottery-util-${key}.mjs`, import.meta.url)
  const tempView = new URL(`./.lottery-view-${key}.mjs`, import.meta.url)
  await fs.writeFile(tempUtil, utilCode)
  const view = await fs.readFile(new URL('../src/views/LotteriesView.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(view).descriptor, { id: 'lottery-command-test', inlineTemplate: true }).content
    .replace("import TelegramEditor from '../components/TelegramEditor.vue'", "import { NInput as TelegramEditor } from './fixtures/bot-ui-stubs.mjs'")
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/auth'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from 'vue-router'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../utils/lotteryCommand'", `from './.lottery-util-${key}.mjs'`)
  await fs.writeFile(tempView, (await transform(script, { loader: 'ts', format: 'esm' })).code)
  let app
  try {
    const { createApp, nextTick } = await import('vue')
    const flush = async () => { await new Promise(resolve => setTimeout(resolve, 0)); await nextTick() }
    const button = name => [...document.querySelectorAll('button')].find(el => el.textContent === name)
    const input = (placeholder, value) => { const el = document.querySelector(`input[placeholder="${placeholder}"]`); el.value = value; el.dispatchEvent(new Event('input', { bubbles: true })) }
    app = createApp((await import(tempView.href)).default)
    app.mount('#app')
    await flush()
    assert.equal([...document.querySelectorAll('button')].filter(el => el.textContent === '设置参与指令').length, 1)
    assert.match(document.body.textContent, /周年报名/)
    button('设置参与指令').click()
    await flush()
    assert.match(document.querySelector('[role="dialog"]').textContent, /首次报名消耗 20 积分/)
    input('留空关闭文字指令参与', '报名@bot')
    await nextTick()
    button('保存参与指令').click()
    await flush()
    assert.equal(writes.length, 0)
    input('留空关闭文字指令参与', ' /JOIN_EVENT ')
    await nextTick()
    button('保存参与指令').click()
    await flush()
    assert.deepEqual(writes[0], { url: '/api/lotteries/active/join-command', method: 'PUT', body: { join_command: '/join_event' } })
    assert.match(document.body.textContent, /\/join_event/)
    button('设置参与指令').click()
    await flush()
    input('留空关闭文字指令参与', '')
    await nextTick()
    button('保存参与指令').click()
    await flush()
    assert.equal(writes[1].body.join_command, '')
    button('+ 新建抽奖活动').click()
    await flush()
    assert.equal(globalThis.__botUiTestRoute.name, 'lotteries-create')
    assert.match(document.body.textContent, /发布目标：测试群（-100）/)
    input('例如：参加周年庆 或 /join_event', '参加新活动')
    input('留空使用群组默认模板；支持 Telegram HTML 格式', '<b>{title}</b> {conditions}')
    input('留空继承群组抽奖配置中的开奖消息模板；支持 Telegram HTML 格式', '<b>{title}</b> {winnersList}')
    await nextTick()
    button('向当前群主发送活动卡片和开奖公告预览').click()
    await flush()
    assert.equal(writes[2].url, '/api/lotteries/preview')
    assert.equal(writes[2].body.group_id, 'group')
    assert.equal(writes[2].body.admin_tg_user_id, undefined)
    assert.equal(writes[2].body.conditions.announcement_template, '<b>{title}</b> {conditions}')
    assert.equal(writes[2].body.conditions.draw_announcement_template, '<b>{title}</b> {winnersList}')
    await nextTick()
    button('创建并发送到群组').click()
    await flush()
    assert.equal(writes[3].url, '/api/lotteries')
    assert.equal(writes[3].body.conditions.join_command, '参加新活动')
    assert.equal(writes[3].body.conditions.announcement_template, writes[2].body.conditions.announcement_template)
    assert.equal(writes[3].body.conditions.recheck_on_draw, true)
    assert.equal(writes[3].body.group_id, 'group')
    globalThis.__botUiTestGroupStore.currentGroupId = 'other'
    button('+ 新建抽奖活动').click()
    await flush()
    assert.equal(globalThis.__botUiTestRoute.name, 'lotteries-create')
    assert.match(document.body.textContent, /发布目标：其他群（-200）/)
  } finally {
    app?.unmount()
    await fs.unlink(tempUtil).catch(() => {})
    await fs.unlink(tempView).catch(() => {})
    delete globalThis.__botUiTestApi
    delete globalThis.__botUiTestGroupStore
    delete globalThis.__botUiTestRoute
    dom.window.close()
  }
})
