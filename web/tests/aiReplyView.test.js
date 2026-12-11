import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { JSDOM } from 'jsdom'
import { parse, compileScript } from '@vue/compiler-sfc'
import { transform } from 'esbuild'

test('AI editor isolates group changes and never carries a typed key to another group', async () => {
  const dom=new JSDOM('<div id="app"></div>',{url:'https://admin.example.test/system/ai'})
  for(const name of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[name]=dom.window[name]
  const {createApp,reactive,nextTick}=await import('vue')
  const store=reactive({currentGroupId:'a',currentGroup:{id:'a'}})
  globalThis.__botUiTestGroupStore=store
  let resolveA
  const calls=[]
  globalThis.__botUiTestApi=(url,options={})=>{
    calls.push({url,options})
    if(url==='/api/groups/a/ai') return new Promise(resolve=>{resolveA=resolve})
    return Promise.resolve({ok:true,settings:{enabled:false,endpoint:'https://b.example/chat',model:'model-b',system_prompt:'b',cooldown_seconds:10,has_api_key:false}})
  }
  const file=new URL(`./.ai-${randomUUID()}.mjs`,import.meta.url)
  const source=await fs.readFile(new URL('../src/views/AiReplyView.vue',import.meta.url),'utf8')
  const script=compileScript(parse(source).descriptor,{id:'ai-test',inlineTemplate:true}).content
    .replace("from 'naive-ui'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'",'const NoGroupSelected=()=>null')
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    app=createApp((await import(file.href)).default);app.mount('#app');await nextTick()
    store.currentGroupId='b';store.currentGroup={id:'b'};await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    resolveA({ok:true,settings:{enabled:true,endpoint:'https://a.example/chat',model:'model-a',system_prompt:'a',cooldown_seconds:10,has_api_key:true}})
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    const inputs=[...document.querySelectorAll('input')]
    assert.equal(inputs.find(i=>i.placeholder.includes('Chat')||i.placeholder.includes('example.com')).value,'https://b.example/chat')
    const key=inputs.find(i=>i.type==='password');key.value='typed-secret';key.dispatchEvent(new dom.window.Event('input'))
    store.currentGroupId='c';store.currentGroup={id:'c'};await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    assert.equal(document.querySelector('input[type=password]').value,'')
    ;[...document.querySelectorAll('button')].find(b=>b.textContent==='保存配置').click()
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    const save=calls.find(call=>call.options.method==='PUT')
    assert.equal(save.url,'/api/groups/c/ai')
    assert.equal(JSON.parse(save.options.body).api_key,null)
  } finally {
    app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestApi;delete globalThis.__botUiTestGroupStore;dom.window.close()
  }
})

test('successful provider test warns when group auto-reply is disabled', async () => {
  const dom=new JSDOM('<div id="app"></div>',{url:'https://admin.example.test/system/ai'})
  for(const name of ['window','document','Node','Element','HTMLElement','SVGElement','Event']) globalThis[name]=dom.window[name]
  const {createApp,reactive,nextTick}=await import('vue')
  globalThis.__botUiTestGroupStore=reactive({currentGroupId:'group',currentGroup:{id:'group'}})
  globalThis.__botUiTestApi=async (_url,options={})=>options.method==='POST'
    ? {ok:true,answer:'测试成功',enabled:false}
    : {ok:true,settings:{enabled:false,endpoint:'https://ai.example/chat',model:'m',system_prompt:'s',cooldown_seconds:10,has_api_key:true}}
  const file=new URL(`./.ai-${randomUUID()}.mjs`,import.meta.url)
  const source=await fs.readFile(new URL('../src/views/AiReplyView.vue',import.meta.url),'utf8')
  const script=compileScript(parse(source).descriptor,{id:'ai-disabled-test',inlineTemplate:true}).content
    .replace("from 'naive-ui'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../api/client'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("from '../stores/group'","from './fixtures/bot-ui-stubs.mjs'")
    .replace("import NoGroupSelected from '../components/NoGroupSelected.vue'",'const NoGroupSelected=()=>null')
  await fs.writeFile(file,(await transform(script,{loader:'ts',format:'esm'})).code)
  let app
  try {
    app=createApp((await import(file.href)).default);app.mount('#app');await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    ;[...document.querySelectorAll('button')].find(button=>button.textContent==='测试连接与回复').click()
    await new Promise(resolve=>setTimeout(resolve,0));await nextTick()
    assert.ok(document.body.textContent.includes('测试成功'))
    assert.ok(document.body.textContent.includes('本群 AI 自动回复尚未启用'))
  } finally {
    app?.unmount();await fs.unlink(file).catch(()=>{});delete globalThis.__botUiTestApi;delete globalThis.__botUiTestGroupStore;dom.window.close()
  }
})
