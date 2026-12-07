import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('command guide follows the selected group and copies complete examples', async () => {
  const dom=new JSDOM('<div id="app"></div>',{url:'https://admin.example.test/commands-guide'})
  for(const name of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[name]=dom.window[name]
  const copied=[]
  Object.defineProperty(globalThis,'navigator',{configurable:true,value:{clipboard:{writeText:async text=>copied.push(text)}}})
  const {createApp,reactive,nextTick}=await import('vue')
  const store=reactive({currentGroup:{settings:{checkin_enabled:true,checkin_keyword:'签到甲',checkin_rank_command:'排行甲',checkin_calendar_command:'日历甲',
    report:{enabled:true,command:'举报甲'},lottery:{query_command:'抽奖甲'},curfew:{commands_enabled:true,start_command:'休息',end_command:'开工'},
    level_content_permissions:{enabled:true,whitelist_add_command:'允许发图',whitelist_remove_command:'取消发图'}}}})
  globalThis.__botUiTestGroupStore=store
  const file=new URL(`./.commands-${randomUUID()}.mjs`,import.meta.url)
  const source=await fs.readFile(new URL('../src/views/CommandsGuideView.vue',import.meta.url),'utf8')
  const script=compileScript(parse(source).descriptor,{id:'commands-guide-test',inlineTemplate:true}).content
    .replace("from 'naive-ui'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'","from './fixtures/bot-ui-stubs.mjs'")
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    app=createApp((await import(file.href)).default);app.mount('#app');await nextTick()
    assert.ok(document.body.textContent.includes('休息'))
    assert.ok(document.body.textContent.includes('允许发图'))
    const points=[...document.querySelectorAll('tr')].find(row=>row.textContent.includes('加积分 50'))
    points.querySelector('button').click();await nextTick()
    assert.equal(copied[0],'加积分 50')
    store.currentGroup={settings:{checkin_enabled:true,checkin_keyword:'签到乙',report:{enabled:false},lottery:{},curfew:{commands_enabled:false},level_content_permissions:{enabled:false}}}
    await nextTick()
    assert.ok(document.body.textContent.includes('签到乙'))
    assert.ok(!document.body.textContent.includes('签到甲'))
    assert.ok(!document.body.textContent.includes('允许发图'))
    assert.ok(!document.body.textContent.includes('休息'))
    globalThis.navigator.clipboard.writeText=async()=>{throw new Error('denied')}
    points.querySelector('button').click();await new Promise(resolve=>setTimeout(resolve,0))
    assert.match(globalThis.__botUiTestLastError,/无法访问剪贴板/)
  } finally {
    app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestGroupStore;delete globalThis.__botUiTestLastError;delete globalThis.navigator;dom.window.close()
  }
})
