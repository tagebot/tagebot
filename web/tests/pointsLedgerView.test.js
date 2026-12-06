import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('ledger shows current member names and exports them safely, retaining unknown users', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/points/ledger' })
  for (const key of ['window', 'document', 'Node', 'Element', 'HTMLElement', 'SVGElement', 'Event']) globalThis[key] = dom.window[key]
  const { reactive } = await import('vue')
  globalThis.__botUiTestGroupStore = reactive({ currentGroupId: 'group-1', currentGroup: { id: 'group-1' } })
  globalThis.__botUiTestApi = async () => ({ ledger: [
    { id: 'one', tg_user_id: 123, username: 'alice', first_name: 'Alice', last_name: 'Wang', delta: 5, balance_after: 20, source: 'checkin', remark: '=1+1', created_at: 42 },
    { id: 'two', tg_user_id: 456, username: '', first_name: '', last_name: '', delta: -2, balance_after: 0, source: 'test', remark: '', created_at: 43 },
  ] })
  let blob
  const originalCreate = URL.createObjectURL
  const originalRevoke = URL.revokeObjectURL
  URL.createObjectURL = value => { blob = value; return 'blob:test' }
  URL.revokeObjectURL = () => {}
  dom.window.HTMLAnchorElement.prototype.click = () => {}
  const source = await fs.readFile(new URL('../src/views/PointsLedgerView.vue', import.meta.url), 'utf8')
  const descriptor = parse(source).descriptor
  const script = compileScript(descriptor, { id: 'ledger-test', inlineTemplate: true }).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'", 'const NoGroupSelected = () => null')
  const output = await transform(script, { loader: 'ts', format: 'esm' })
  const tmp = new URL(`./.ledger-${randomUUID()}.mjs`, import.meta.url)
  await fs.writeFile(tmp, output.code)
  let app
  try {
    const { default: View } = await import(pathToFileURL(fileURLToPath(tmp)).href)
    const { createApp, nextTick } = await import('vue')
    app = createApp(View)
    app.mount('#app')
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    const rows = [...document.querySelectorAll('tbody tr')]
    assert.equal(rows.length, 2)
    assert.match(rows[0].textContent, /Alice Wang/)
    assert.match(rows[0].textContent, /@alice/)
    assert.match(rows[1].textContent, /456/)
    assert.equal([...rows[1].querySelectorAll('td')].filter(td => td.textContent === '—').length, 2)
    ;[...document.querySelectorAll('button')].find(el => el.textContent.includes('导出 CSV')).click()
    const csv = await blob.text()
    assert.match(csv, /TGUserID,Username,FirstName,LastName/)
    assert.match(csv, /123,"alice","Alice","Wang",5,20,"checkin","'=1\+1",42/)
    assert.match(csv, /456,"","","",-2,0/)

    // An older group's slow response must not overwrite the current group's ledger.
    let resolveSlow
    globalThis.__botUiTestApi = url => url.includes('/group-slow/')
      ? new Promise(resolve => { resolveSlow = resolve })
      : Promise.resolve({ ledger: [{ id: 'new', tg_user_id: 999, username: 'new', delta: 1, balance_after: 1 }] })
    globalThis.__botUiTestGroupStore.currentGroupId = 'group-slow'
    await nextTick()
    assert.equal(document.querySelectorAll('tbody tr').length, 0)
    globalThis.__botUiTestGroupStore.currentGroupId = 'group-fast'
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    assert.match(document.querySelector('tbody').textContent, /999/)
    resolveSlow({ ledger: [{ id: 'old', tg_user_id: 111, delta: 1, balance_after: 1 }] })
    await new Promise(resolve => setTimeout(resolve, 0))
    await nextTick()
    assert.match(document.querySelector('tbody').textContent, /999/)
    assert.doesNotMatch(document.querySelector('tbody').textContent, /111/)
    globalThis.__botUiTestGroupStore.currentGroupId = ''
    await nextTick()
    assert.equal(document.querySelectorAll('tbody tr').length, 0)
  } finally {
    app?.unmount()
    await fs.unlink(tmp).catch(() => {})
    URL.createObjectURL = originalCreate
    URL.revokeObjectURL = originalRevoke
    delete globalThis.__botUiTestApi
    delete globalThis.__botUiTestGroupStore
    dom.window.close()
  }
})
