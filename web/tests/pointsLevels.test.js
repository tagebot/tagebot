import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

const utilSource = await fs.readFile(new URL('../src/utils/pointsLevels.ts', import.meta.url), 'utf8')
const utilCode = (await transform(utilSource, { loader: 'ts', format: 'esm' })).code
const helpers = await import(`data:text/javascript;base64,${Buffer.from(utilCode).toString('base64')}`)

test('levels validate Telegram-compatible labels and calculate exact thresholds, downgrades and maximum level', () => {
  const levels = [{ label: '新人', min_points: 0 }, { label: '骨干', min_points: 100 }, { label: '元老', min_points: 300 }]
  assert.equal(helpers.validatePointsLevels(levels), '')
  assert.deepEqual(helpers.pointsLevelProgress(99, levels), { label: '新人', next_label: '骨干', points_to_next: 1 })
  assert.deepEqual(helpers.pointsLevelProgress(100, levels), { label: '骨干', next_label: '元老', points_to_next: 200 })
  assert.deepEqual(helpers.pointsLevelProgress(300, levels), { label: '元老', next_label: null, points_to_next: 0 })
  assert.equal(helpers.pointsLevelProgress(99, levels).label, '新人')
  assert.equal(helpers.pointsLevelProgress(0).label, '社群新人')
  assert.notEqual(helpers.validatePointsLevels([{ label: 'level', min_points: 0 }, { label: 'LEVEL', min_points: 10 }]), '')
  assert.equal(helpers.pointsLevelProgress(100, [{ label: 'bad', min_points: 10 }]).label, '青铜成员')
  for (const invalid of [[], [{ label: '新人', min_points: 1 }], [{ label: '🔥新人', min_points: 0 }], [{ label: '新'.repeat(17), min_points: 0 }], [{ label: ' 新人', min_points: 0 }], [{ label: '新人', min_points: 0 }, { label: '新人', min_points: 100 }], [{ label: '新人', min_points: 0 }, { label: '骨干', min_points: 0 }], [{ label: '新人', min_points: 0 }, { label: '骨干', min_points: Number.MAX_SAFE_INTEGER + 1 }]]) {
    assert.notEqual(helpers.validatePointsLevels(invalid), '')
  }
})

test('level editor saves validated group settings and never applies an old save to the newly selected group', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/points/levels' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const { reactive, createApp, nextTick } = await import('vue')
  const initial = { points_levels: [{ label: '新人', min_points: 0 }, { label: '骨干', min_points: 100 }], telegram_level_tags_enabled: true, checkin_enabled: true, level_content_permissions:{enabled:true, rules:[{min_points:0,photos:false}], notices:{},whitelist_add_command:'加入白名单',whitelist_remove_command:'移出白名单'} }
  globalThis.__botUiTestGroupStore = reactive({ currentGroupId: 'one', currentGroup: { id: 'one', settings: initial } })
  const calls = []
  let finishSave
  globalThis.__botUiTestApi = (url, options) => { calls.push({ url, body: JSON.parse(options.body) }); return new Promise(resolve => { finishSave = resolve }) }
  const key = randomUUID()
  const tempUtil = new URL(`./.level-util-${key}.mjs`, import.meta.url)
  const tempView = new URL(`./.level-view-${key}.mjs`, import.meta.url)
  await fs.writeFile(tempUtil, utilCode)
  const source = await fs.readFile(new URL('../src/views/PointsLevelsView.vue', import.meta.url), 'utf8')
  const script = compileScript(parse(source).descriptor, { id: 'level-test', inlineTemplate: true }).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../utils/pointsLevels'", `from './.level-util-${key}.mjs'`)
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'", 'const NoGroupSelected = () => null')
  await fs.writeFile(tempView, (await transform(script, { loader: 'ts', format: 'esm' })).code)
  let app
  try {
    app = createApp((await import(tempView.href)).default)
    app.mount('#app')
    await nextTick()
    const label = document.querySelector('input[placeholder="例如：青铜成员"]')
    label.value = '🔥'
    label.dispatchEvent(new Event('input', { bubbles: true }))
    await nextTick()
    const saveButton = [...document.querySelectorAll('button')].find(button => button.textContent.includes('保存等级'))
    assert.equal(saveButton.disabled, true)
    assert.equal(globalThis.__botUiTestGroupStore.currentGroup.settings.points_levels[0].label, '新人')
    label.value = '见习'
    label.dispatchEvent(new Event('input', { bubbles: true }))
    const photoNotice = document.querySelector('input[placeholder="图片提示词"]')
    photoNotice.value = '达到{required_level}才能发图'
    photoNotice.dispatchEvent(new Event('input', { bubbles:true }))
    await nextTick()
    saveButton.click()
    await nextTick()
    assert.equal(calls.length, 1)
    assert.equal(calls[0].url, '/api/groups/one/settings')
    assert.equal(calls[0].body.points_levels[0].label, '见习')
    assert.equal(calls[0].body.checkin_enabled, true)
    assert.equal(calls[0].body.telegram_level_tags_enabled, true)
    assert.equal(calls[0].body.level_content_permissions.rules[0].photos, false)
    assert.equal(calls[0].body.level_content_permissions.notices.photos, '达到{required_level}才能发图')
    assert.equal(calls[0].body.level_content_permissions.whitelist_add_command, '加入白名单')
    globalThis.__botUiTestGroupStore.currentGroupId = 'two'
    globalThis.__botUiTestGroupStore.currentGroup = { id: 'two', settings: { points_levels: [{ label: '新群等级', min_points: 0 }], telegram_level_tags_enabled: false } }
    finishSave({ ok: true })
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    assert.equal(globalThis.__botUiTestGroupStore.currentGroup.settings.points_levels[0].label, '新群等级')
    assert.match(document.body.textContent, /已达到最高等级/)
  } finally {
    app?.unmount()
    await fs.unlink(tempUtil).catch(() => {})
    await fs.unlink(tempView).catch(() => {})
    delete globalThis.__botUiTestApi
    delete globalThis.__botUiTestGroupStore
    dom.window.close()
  }
})
