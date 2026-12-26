import type { Bridge, Calibration, Game, Progress, ScanProgress, SettingsInput, Task, Usage } from './bridge'

export async function analyzeGame(api: Bridge, force: boolean, updateUsage: (usage: Usage) => void) {
  const result = await api.analyze(force).catch(async error => {
    // Even cancelled analyses may have completed and paid for earlier batches.
    const usage = await api.getUsage().catch(() => undefined)
    if (usage) updateUsage(usage)
    throw error
  })
  if (result.usage) updateUsage(result.usage)
  return result
}

export type View =
  | { kind: 'empty' }
  | { kind: 'scanning', progress: ScanProgress | null }
  | { kind: 'ready' | 'removing', game: Game }
  | { kind: 'done', game: Game, task: Task }
  | { kind: 'translating', game: Game, progress: Progress | null, calibration?: Calibration }

export function actions(view: View, configured: boolean) {
  const busy = view.kind === 'translating' || view.kind === 'removing' || view.kind === 'scanning'
  const game = 'game' in view ? view.game : null
  const main = view.kind === 'done' ? '打开游戏目录'
    : game?.count && !configured ? '配置 API'
    : game?.installed ? '重新汉化' : '开始汉化'
  return {
    busy,
    uninstall: !busy && Boolean(game?.installed),
    main,
    disabled: busy || !game?.count || (view.kind !== 'done' && game.compatibility?.level === 'blocked'),
    cancel: view.kind === 'scanning'
      ? view.progress !== null
      : view.kind === 'translating' && view.progress !== null &&
        view.progress.stage !== 'publishing' &&
        (view.progress.stage != null || view.progress.checking === true || view.progress.done < view.progress.total),
  }
}

export function checkStage(stage?: string) {
  if (stage === 'repairing') return '集中补译'
  if (stage === 'review') return 'AI 自动校对'
  if (stage === 'consistency') return '全局一致性检查'
  if (stage === 'polish') return 'AI 全文精校'
}

export function savedStage(task: Task) {
  const label = task.stage === 'cooldown' ? '等待服务恢复' : checkStage(task.stage)
  if (!label) return ''
  return task.stageTotal ? label + ' ' + (task.stageDone ?? 0).toLocaleString() + ' / ' + task.stageTotal.toLocaleString() : label
}

export function qualityStages(task: Task) {
  if (task.stage !== 'complete' || task.options.mode === 'fast') return ''
  return [
    task.options.review && checkStage('review'), checkStage('consistency'), task.options.polish && checkStage('polish'),
  ].filter(Boolean).join(' · ')
}

type QualityTally = Pick<Progress, 'corrected' | 'flagged' | 'recovery'> & Pick<Task, 'refused'>

// The task's historical "refused" filter also covers queued and failed format repairs.
export function formatIssues({ recovery }: QualityTally) {
  return recovery ? recovery.unresolved + recovery.queued : 0
}

export function otherFlags(tally: QualityTally) {
  return Math.max(0, (tally.flagged ?? 0) - (tally.refused ?? formatIssues(tally)))
}

export function qualityCounts(tally: QualityTally) {
  return '已修正 ' + (tally.corrected ?? 0).toLocaleString() + ' 条 · ' + otherFlags(tally).toLocaleString() + ' 条待复查'
}

export function changeEndpoint(draft: SettingsInput, baseUrl: string) {
  return { ...draft, baseUrl, apiKey: '' }
}

// A single unfinished task is a useful default after restart. Never start it
// automatically or choose between competing drafts on behalf of the player.
export function initialMode(game: Game) {
  const paused = game.tasks?.filter(task => task.compatible && !task.installed &&
    task.stage !== 'complete' && (task.done > 0 || task.stage === 'translating'))
  return paused?.length === 1 ? paused[0].options.mode : 'fast'
}

export function errorSettings(message: string) {
  if (/剩余预算|金额上限|未结算|超出预留|清零累计/.test(message)) return 'budget'
  if (/401|403/.test(message)) return 'settings'
}

export function describeError(error: unknown, source: 'scan' | 'general' | 'local' = 'general') {
  const message = error instanceof Error ? error.message : String(error)
  if (/冲突|归属|同名|已手动修改/.test(message) && !message.includes('备份')) {
    return message + ' 请先备份并核对补丁文件。'
  }
  if (source === 'local') {
    if (/请|建议|重试|重新|退出游戏/.test(message)) return message
    if (/权限|拒绝访问|占用|只读/.test(message)) return message + ' 请退出游戏，检查目录写入权限后重试。'
    if (/字体/.test(message)) return message + ' 请改用自动推荐或重新选择有效的字体文件。'
    if (/补丁|版本|文件|格式|JSON/.test(message)) return message + ' 请核对游戏版本和文件完整性后重新导入。'
    return message
  }
  if (source === 'scan') return message
  const target = errorSettings(message)
  if (target === 'budget') {
    return message + ' 请在设置的“计价与预算”中核对本游戏用量和上限。'
  }
  if (target === 'settings') return message + '。请在设置中检查 API 密钥和模型权限。'
  if (/429|限流/.test(message) && !message.includes('稍后')) return message + '。请稍后再试。'
  if (/译文|模型返回|格式错误|JSON/.test(message)) return message + ' 请检查模型是否支持按要求返回 JSON。'
  return message
}
