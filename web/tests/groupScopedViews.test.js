import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('lottery list follows group and Bot even when older requests finish later', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/lotteries/list' })
  for (const key of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[key] = dom.window[key]
  const { createApp, reactive, nextTick } = await import('vue')
  const store = reactive({ currentGroupId: 'a' })
  globalThis.__botUiTestGroupStore = store
  globalThis.__botUiTestRoute = reactive({ name: 'lotteries-list' })
  const pending = []
  const groups = [{ id:'a', bot_id:'bot-a', title:'共同群', tg_chat_id:-100, chat_type:'supergroup', is_active:true }, { id:'b', bot_id:'bot-b', title:'共同群', tg_chat_id:-100, chat_type:'supergroup', is_active:true }]
  globalThis.__botUiTestApi = url => url === '/api/groups' ? Promise.resolve({groups}) : new Promise(resolve => pending.push({url,resolve}))
  const key = randomUUID()
  const viewFile = new URL(`./.scoped-view-${key}.mjs`, import.meta.url)
  const utilFile = new URL(`./.scoped-util-${key}.mjs`, import.meta.url)
  const util = await fs.readFile(new URL('../src/utils/lotteryCommand.ts',import.meta.url),'utf8')
  await fs.writeFile(utilFile,(await transform(util,{loader:'ts',format:'esm'})).code)
  const view = await fs.readFile(new URL('../src/views/LotteriesView.vue',import.meta.url),'utf8')
  const script = compileScript(parse(view).descriptor,{id:'scope-test',inlineTemplate:true}).content
    .replace("import TelegramEditor from '../components/TelegramEditor.vue'", "import { NInput as TelegramEditor } from './fixtures/bot-ui-stubs.mjs'")
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/auth'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from 'vue-router'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../utils/lotteryCommand'", `from './.scoped-util-${key}.mjs'`)
  await fs.writeFile(viewFile,(await transform(script,{loader:'ts',format:'esm'})).code)
  const lottery = (id, group, bot) => ({id,group_id:group,bot_id:bot,title:id,status:'drawn',conditions:{},prizes:[]})
  let app
  try {
    app=createApp((await import(viewFile.href)).default);app.mount('#app');await nextTick()
    assert.equal(pending[0].url,'/api/lotteries?group_id=a')
    store.currentGroupId='b'; await nextTick()
    assert.equal(pending[1].url,'/api/lotteries?group_id=b')
    pending[1].resolve({lotteries:[lottery('B活动','b','bot-b'),lottery('错误Bot','b','bot-a')]})
    await new Promise(resolve=>setTimeout(resolve,0)); await nextTick()
    assert.match(document.body.textContent,/B活动/)
    assert.doesNotMatch(document.body.textContent,/错误Bot/)
    pending[0].resolve({lotteries:[lottery('旧A活动','a','bot-a')]})
    await new Promise(resolve=>setTimeout(resolve,0)); await nextTick()
    assert.match(document.body.textContent,/B活动/)
    assert.doesNotMatch(document.body.textContent,/旧A活动/)
    store.currentGroupId=''; await nextTick()
    assert.doesNotMatch(document.body.textContent,/B活动/)
    assert.equal([...document.querySelectorAll('button')].find(b => b.textContent === '+ 新建抽奖活动').disabled,false)
    assert.equal(pending.length,2)
  } finally {
    app?.unmount(); await fs.unlink(viewFile).catch(()=>{}); await fs.unlink(utilFile).catch(()=>{})
    delete globalThis.__botUiTestGroupStore; delete globalThis.__botUiTestApi; delete globalThis.__botUiTestRoute; dom.window.close()
  }
})

test('item list and open card-key dialog clear on group switch', async () => {
  const dom = new JSDOM('<div id="app"></div>', { url: 'https://admin.example.test/mall/items' })
  for (const key of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[key] = dom.window[key]
  const { createApp, reactive, nextTick } = await import('vue')
  const store = reactive({ currentGroupId:'a', currentGroup:{id:'a'} })
  globalThis.__botUiTestGroupStore = store
  const pending=[]
  globalThis.__botUiTestApi = url => new Promise(resolve => pending.push({url,resolve}))
  const file = new URL(`./.scoped-mall-${randomUUID()}.mjs`,import.meta.url)
  const source=await fs.readFile(new URL('../src/views/MallItemsView.vue',import.meta.url),'utf8')
  const script=compileScript(parse(source).descriptor,{id:'mall-scope-test',inlineTemplate:true}).content
    .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'", 'const NoGroupSelected = () => null')
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    app=createApp((await import(file.href)).default);app.mount('#app');await nextTick()
    pending[0].resolve({items:[{id:'a-item',title:'A商品',stock:1,is_active:true}]})
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    const button=[...document.querySelectorAll('button')].find(b=>b.textContent.includes('导入虚拟卡密'))
    assert.ok(button);button.click();await nextTick();assert.ok(document.querySelector('[role="dialog"]'))
    store.currentGroupId='b';store.currentGroup={id:'b'};await nextTick()
    assert.equal(document.querySelector('[role="dialog"]'),null)
    assert.doesNotMatch(document.body.textContent,/A商品/)
    pending[1].resolve({items:[{id:'b-item',title:'B商品',stock:1,is_active:true}]})
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    assert.match(document.body.textContent,/B商品/)
  } finally {
    app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestGroupStore;delete globalThis.__botUiTestApi;dom.window.close()
  }
})

for (const {view, endpoint, key, row} of [
  {view:'GrowthInvitesView',endpoint:'invites',key:'invites',row:name=>({id:name,creator_name:name,creator_tg_id:1,invite_url:'https://t.me/example',uses_count:1})},
  {view:'ModerationAutoReplyView',endpoint:'auto-replies',key:'rules',row:name=>({id:name,keyword:name,match_type:'contains',reply_text:'reply'})},
]) {
  test(`${view} rejects a late response from the previous group`, async () => {
    const dom=new JSDOM('<div id="app"></div>',{url:'https://admin.example.test/'})
    for (const name of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[name]=dom.window[name]
    const {createApp,reactive,nextTick}=await import('vue')
    const store=reactive({currentGroupId:'a',currentGroup:{id:'a',settings:{}}})
    globalThis.__botUiTestGroupStore=store
    const pending=[]
    globalThis.__botUiTestApi=url=>new Promise(resolve=>pending.push({url,resolve}))
    const file=new URL(`./.scoped-${randomUUID()}.mjs`,import.meta.url)
    const source=await fs.readFile(new URL(`../src/views/${view}.vue`,import.meta.url),'utf8')
    const script=compileScript(parse(source).descriptor,{id:`scope-${view}`,inlineTemplate:true}).content
      .replace("import TelegramEditor from '../components/TelegramEditor.vue'", "import { NInput as TelegramEditor } from './fixtures/bot-ui-stubs.mjs'")
      .replace("from 'naive-ui'", "from './fixtures/bot-ui-stubs.mjs'")
      .replace("from '../api/client'", "from './fixtures/bot-ui-stubs.mjs'")
      .replace("from '../stores/group'", "from './fixtures/bot-ui-stubs.mjs'")
      .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'", 'const NoGroupSelected = () => null')
    await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
    let app
    try {
      app=createApp((await import(file.href)).default);app.mount('#app');await nextTick()
      assert.equal(pending[0].url,`/api/groups/a/${endpoint}`)
      store.currentGroupId='b';store.currentGroup={id:'b',settings:{}};await nextTick()
      assert.equal(pending[1].url,`/api/groups/b/${endpoint}`)
      pending[1].resolve({[key]:[row('B组数据')]});await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
      pending[0].resolve({[key]:[row('A组旧数据')]});await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
      assert.match(document.body.textContent,/B组数据/)
      assert.doesNotMatch(document.body.textContent,/A组旧数据/)
    } finally {
      app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestGroupStore;delete globalThis.__botUiTestApi;dom.window.close()
    }
  })
}
