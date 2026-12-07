import assert from 'node:assert/strict'
import test from 'node:test'
import { build } from 'esbuild'
import { fileURLToPath } from 'node:url'

const bundled = await build({
  entryPoints: [fileURLToPath(new URL('../src/stores/group.ts', import.meta.url))],
  bundle: true, write: false, platform: 'node', format: 'esm',
  plugins: [{ name: 'store-test-dependencies', setup(b) {
    b.onResolve({ filter: /^(pinia|\.\.\/api\/client)$/ }, args => ({ path: args.path, namespace: 'test' }))
    b.onLoad({ filter: /.*/, namespace: 'test' }, args => ({
      loader: 'js',
      contents: args.path === 'pinia'
        ? `export function defineStore(_, definition) { return () => { const state = definition.state(); for (const [key, value] of Object.entries(definition.actions)) state[key] = value.bind(state); return state } }`
        : `export function apiFetch(...args) { return globalThis.__groupTestFetch(...args) }`,
    }))
  }}],
})
const { useGroupStore } = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].contents).toString('base64')}`)

function storage() {
  const data = new Map()
  return { getItem: key => data.get(key) ?? null, setItem: (key, value) => data.set(key, String(value)), removeItem: key => data.delete(key) }
}

test('legacy report settings receive the Chinese command without changing existing notification settings', () => {
  globalThis.localStorage = storage()
  const store = useGroupStore()
  store.currentGroup = { settings: {} }
  store.ensureNestedDefaults()
  assert.equal(store.currentGroup.settings.report.command, '举报')
  store.currentGroup.settings.report = { enabled: false, auto_delete_threshold: 9, admin_log_chat_id: -100123 }
  store.ensureNestedDefaults()
  assert.deepEqual(store.currentGroup.settings.report, { enabled: false, command: '举报', auto_delete_threshold: 9, admin_log_chat_id: -100123 })
  store.currentGroup.settings.report.command = '投诉违规'
  store.ensureNestedDefaults()
  assert.equal(store.currentGroup.settings.report.command, '投诉违规')
})

test('empty or inaccessible group clears selection and persistent cache', async () => {
  globalThis.localStorage = storage()
  localStorage.setItem('teleops_current_group_id', 'removed')
  globalThis.__groupTestFetch = async () => ({ groups: [] })
  const store = useGroupStore()
  await store.loadGroups()
  assert.equal(store.currentGroupId, '')
  assert.equal(store.currentGroup, null)
  assert.equal(localStorage.getItem('teleops_current_group_id'), null)
  globalThis.__groupTestFetch = async () => { throw new Error('group not found') }
  await assert.rejects(store.selectGroup('removed'))
  assert.equal(store.currentGroupId, '')
  assert.equal(localStorage.getItem('teleops_current_group_id'), null)
})

test('older group requests cannot restore a removed group', async () => {
  globalThis.localStorage = storage()
  const store = useGroupStore()
  let completeSelection
  globalThis.__groupTestFetch = path => path === '/api/groups/removed'
    ? new Promise(resolve => { completeSelection = resolve })
    : Promise.resolve({ groups: [] })
  const pending = store.selectGroup('removed')
  await store.loadGroups()
  completeSelection({ group: { id: 'removed', settings: {} } })
  await pending
  assert.equal(store.currentGroup, null)
  assert.equal(store.currentGroupId, '')

  let completeOldLoad
  globalThis.__groupTestFetch = () => new Promise(resolve => { completeOldLoad = resolve })
  const stale = store.loadGroups()
  globalThis.__groupTestFetch = async () => ({ groups: [] })
  await store.loadGroups()
  completeOldLoad({ groups: [{ id: 'removed' }] })
  await stale
  assert.deepEqual(store.groups, [])
  assert.equal(localStorage.getItem('teleops_current_group_id'), null)
})

test('returning to the same group ignores its earlier unfinished request', async () => {
  globalThis.localStorage = storage()
  const pending = []
  globalThis.__groupTestFetch = path => new Promise((resolve, reject) => pending.push({ path, resolve, reject }))
  const store = useGroupStore()
  const oldA = store.selectGroup('a')
  const b = store.selectGroup('b')
  const newA = store.selectGroup('a')
  pending[2].resolve({ group: { id: 'a', title: 'new', settings: {} } })
  await newA
  pending[0].reject(new Error('stale'))
  pending[1].resolve({ group: { id: 'b', settings: {} } })
  await Promise.all([oldA, b])
  assert.equal(store.currentGroupId, 'a')
  assert.equal(store.currentGroup.title, 'new')
  assert.equal(localStorage.getItem('teleops_current_group_id'), 'a')
})
