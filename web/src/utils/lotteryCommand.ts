export function normalizeLotteryCommand(value: string): string {
  const command = value.trim()
  return command.startsWith('/') ? command.toLowerCase() : command
}

export function lotteryCommandError(value: string): string {
  const command = normalizeLotteryCommand(value)
  if (!command) return ''
  if ([...command].length > 32) return '参与指令最多 32 个字符。'
  if (command.startsWith('/')) {
    return /^\/[a-z0-9_]+$/.test(command) ? '' : '斜杠指令仅支持英文字母、数字与下划线，例如 /join_event。'
  }
  return /^[\p{L}\p{N}_]+$/u.test(command) ? '' : '文字指令仅支持文字、数字与下划线，不能含空格、@ 或标点。'
}
