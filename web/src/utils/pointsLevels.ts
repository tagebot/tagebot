export interface PointsLevel { label: string; min_points: number }

export function defaultPointsLevels(): PointsLevel[] {
  return [
    { label: '社群新人', min_points: 0 }, { label: '青铜成员', min_points: 100 },
    { label: '白银活跃', min_points: 300 }, { label: '黄金骨干', min_points: 800 },
    { label: '钻石先锋', min_points: 2000 }, { label: '传奇元老', min_points: 5000 },
  ]
}

export function validatePointsLevels(levels: PointsLevel[]): string {
  if (!levels.length || levels.length > 30) return '请设置 1 至 30 个等级。'
  const names = new Set<string>()
  for (let i = 0; i < levels.length; i++) {
    const { label, min_points } = levels[i]
    if (!label || label !== label.trim() || [...label].length > 16 || !/^[\p{L}\p{N} _-]+$/u.test(label)) {
      return `第 ${i + 1} 级标签需为 1 至 16 个字，只能含文字、数字、空格、连字符或下划线，首尾不能有空格。`
    }
    if (names.has(label.toLowerCase())) return '等级标签不能重复。'
    names.add(label.toLowerCase())
    if (!Number.isSafeInteger(min_points) || min_points < 0) return '积分门槛需为非负安全整数。'
    if (i === 0 && min_points !== 0) return '第一级积分门槛必须为 0。'
    if (i > 0 && min_points <= levels[i - 1].min_points) return '积分门槛必须按等级从低到高递增，不能重复。'
  }
  return ''
}

export function pointsLevelProgress(points: number, configured?: PointsLevel[]) {
  const levels = configured?.length && !validatePointsLevels(configured) ? configured : defaultPointsLevels()
  const balance = Math.max(0, Number.isFinite(points) ? points : 0)
  let index = 0
  for (let i = 1; i < levels.length && balance >= levels[i].min_points; i++) index = i
  const next = levels[index + 1]
  return {
    label: levels[index].label,
    next_label: next?.label || null,
    points_to_next: next ? Math.max(0, next.min_points - balance) : 0,
  }
}
