import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('curfew editor saves group-specific overnight schedules and manual actions', async () => {
  const dom=new JSDOM('<div id="app"></div>',{url:'https://admin.example.test/moderation/curfew'})
  for(const key of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[key]=dom.window[key]
  const {createApp,reactive,nextTick}=await import('vue')
  const group={id:'group-a',settings:{timezone_offset_hours:8,curfew:{schedule_enabled:true,commands_enabled:true,start_command:'下课',end_command:'上课',command_mapping_version:1,start_notice:'当前{start_command}，请{end_command}后再来',end_notice:'已经{end_command}',windows:[{weekdays:[1,2,3,4,5],start_minute:1320,end_minute:420}]}}}
  globalThis.__botUiTestGroupStore=reactive({currentGroupId:group.id,currentGroup:group})
  const calls=[]
  globalThis.__botUiTestApi=async (url,options={})=>{calls.push({url,options});return options.method==='POST'?{ok:true,active:true}:{ok:true,curfew:{phase:'off',last_error:''}}}
  const file=new URL(`./.curfew-${randomUUID()}.mjs`,import.meta.url)
  const source=await fs.readFile(new URL('../src/views/CurfewView.vue',import.meta.url),'utf8')
  const script=compileScript(parse(source).descriptor,{id:'curfew-test',inlineTemplate:true}).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'",'const NoGroupSelected = () => null')
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    app=createApp((await import(file.href)).default);app.mount('#app');await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    assert.equal(document.querySelector('input[placeholder="22:00"]').value,'22:00')
    assert.equal(document.querySelector('input[placeholder="07:00"]').value,'07:00')
    ;[...document.querySelectorAll('button')].find(b=>b.textContent==='保存宵禁配置').click()
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    const saved=calls.find(c=>c.options.method==='PUT')
    assert.equal(saved.url,'/api/groups/group-a/settings')
    assert.deepEqual(JSON.parse(saved.options.body).curfew.windows,[{weekdays:[1,2,3,4,5],start_minute:1320,end_minute:420}])
    assert.equal(JSON.parse(saved.options.body).curfew.start_command,'下课')
    assert.equal(JSON.parse(saved.options.body).curfew.end_command,'上课')
    assert.equal(JSON.parse(saved.options.body).curfew.start_notice,'当前{start_command}，请{end_command}后再来')
    ;[...document.querySelectorAll('button')].find(b=>b.textContent==='立即开启').click()
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    const action=calls.find(c=>c.options.method==='POST')
    assert.equal(action.url,'/api/groups/group-a/curfew')
    assert.deepEqual(JSON.parse(action.options.body),{enabled:true})
  } finally {
    app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestApi;delete globalThis.__botUiTestGroupStore;dom.window.close()
  }
})
