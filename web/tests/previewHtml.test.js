import test from 'node:test'
import assert from 'node:assert/strict'
import { JSDOM } from 'jsdom'

// DOMPurify binds to the browser window at module initialization.
const { window } = new JSDOM('')
globalThis.window = window
const { sanitizePreviewHtml } = await import('../src/utils/previewHtml.js')

test('preserves common Telegram formatting in previews', () => {
  const clean = sanitizePreviewHtml('<b>粗体</b> <i>斜体</i> <code>代码</code> <a href="https://example.com">链接</a>')
  assert.equal(clean, '<b>粗体</b> <i>斜体</i> <code>代码</code> <a>链接</a>')
})

test('removes executable tags, event handlers, URLs and styling', () => {
  const dirty = '<script>alert(1)</script><img src=x onerror=alert(2)><b onclick="alert(3)" style="color:red">安全文本</b><a href="javascript:alert(4)">链接</a><svg onload=alert(5)></svg><iframe srcdoc="<script>alert(6)</script>"></iframe>'
  const clean = sanitizePreviewHtml(dirty)
  assert.equal(clean, '<b>安全文本</b><a>链接</a>')
})

test('removes hostile markup introduced through substituted values', () => {
  const template = '<b>{sponsor}</b> {refundNote}'
  const preview = template.replace('{sponsor}', '<img src=x onerror=alert(1)>赞助商')
    .replace('{refundNote}', '<a href="javascript:alert(2)" onclick="alert(3)">退款</a>')
  assert.equal(sanitizePreviewHtml(preview), '<b>赞助商</b> <a>退款</a>')
})
