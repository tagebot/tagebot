export function reportCommandError(value: string): string {
  if (!value || Array.from(value).length > 32) return '举报口令需要 1–32 个字'
  if (/[\s\p{Cc}]/u.test(value)) return '举报口令不能包含空白或控制字符'
  if (value.startsWith('/') || value.includes('@')) return '自定义举报口令不能以 / 开头或包含 @；/report 和 @admin 已内置支持'
  return ''
}
