import DOMPurify from 'dompurify'

// Previews accept Telegram's formatting tags, but never activate links, CSS,
// event handlers or other attributes in the admin's browser.
const PREVIEW_TAGS = [
  'a', 'b', 'strong', 'i', 'em', 'u', 'ins', 's', 'strike', 'del',
  'span', 'tg-spoiler', 'tg-emoji', 'code', 'pre', 'blockquote',
]

export function sanitizePreviewHtml(html) {
  return DOMPurify.sanitize(String(html ?? ''), {
    ALLOWED_TAGS: PREVIEW_TAGS,
    ALLOWED_ATTR: [],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
  })
}
