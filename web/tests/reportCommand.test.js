import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

const source = await fs.readFile(new URL('../src/utils/reportCommand.ts', import.meta.url), 'utf8')
const utilCode = (await transform(source, { loader: 'ts', format: 'esm' })).code
const { reportCommandError } = await import(`data:text/javascript;base64,${Buffer.from(utilCode).toString('base64')}`)

test('report command validation retains native commands and rejects ambiguous custom prefixes', () => {
  for (const command of ['举报', '投诉违规', 'report_here', '举'.repeat(32)]) assert.equal(reportCommandError(command), '')
  for (const command of ['', '举报 违规', ' 举报', '举报\n', '/report', '@admin', '举报@bot', '举'.repeat(33), '举报\0']) assert.notEqual(reportCommandError(command), '')
})

test('report form previews the custom command, prevents invalid saves and shows the notification destination', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/moderation/reports' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const { reactive, createApp, nextTick } = await import('vue')
  const saved = []
  const store = reactive({
    currentGroup: { id: 'one', settings: { report: { command: '举报', enabled: true, auto_delete_threshold: 3, admin_log_chat_id: null } } },
    saving: false,
    async saveSettings() { saved.push(JSON.parse(JSON.stringify(this.currentGroup.settings))) },
  })
  globalThis.__botUiTestGroupStore = store
  const key = randomUUID()
  const tempUtil = new URL(`./.report-util-${key}.mjs`, import.meta.url)
  const tempView = new URL(`./.report-view-${key}.mjs`, import.meta.url)
  await fs.writeFile(tempUtil, utilCode)
  const view = await fs.readFile(new URL('../src/views/ModerationReportsView.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(view).descriptor, { id: 'report-command-test', inlineTemplate: true }).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../utils/reportCommand'", `from './.report-util-${key}.mjs'`)
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'", 'const NoGroupSelected = () => null')
  await fs.writeFile(tempView, (await transform(script, { loader: 'ts', format: 'esm' })).code)
  let app
  try {
    app = createApp((await import(tempView.href)).default)
    app.mount('#app')
    await nextTick()
    assert.match(document.body.textContent, /举报 理由/)
    assert.match(document.body.textContent, /举报通知将在当前群发送/)
    const input = document.querySelector('input[placeholder="例如：举报"]')
    const button = document.querySelector('button')
    input.value = '/report'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    await nextTick()
    assert.equal(button.disabled, true)
    button.click()
    await nextTick()
    assert.equal(saved.length, 0)
    input.value = '投诉违规'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    store.currentGroup.settings.report.admin_log_chat_id = 0
    await nextTick()
    assert.equal(button.disabled, true)
    button.click()
    await nextTick()
    assert.equal(saved.length, 0)
    store.currentGroup.settings.report.admin_log_chat_id = -1001234567890
    await nextTick()
    assert.match(document.body.textContent, /投诉违规 理由/)
    assert.match(document.body.textContent, /-1001234567890/)
    button.click()
    await nextTick()
    assert.equal(saved.length, 1)
    assert.equal(saved[0].report.command, '投诉违规')
    assert.equal(saved[0].report.admin_log_chat_id, -1001234567890)
    assert.equal(saved[0].report.auto_delete_threshold, 3)
  } finally {
    app?.unmount()
    await fs.unlink(tempUtil).catch(() => {})
    await fs.unlink(tempView).catch(() => {})
    delete globalThis.__botUiTestGroupStore
    dom.window.close()
  }
})
