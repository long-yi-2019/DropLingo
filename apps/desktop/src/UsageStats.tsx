import type { Progress, StageUsage, Usage } from './bridge'

export type Pace = { minutes: number; eta?: number; elapsed: number }

// Wall-clock time (unlike provider time) accounts for concurrent requests.
// Anchor a stage at the first progress event to exclude resumed work.
export function runClock() {
  const started = performance.now()
  let last: { stage: string; done: number; start: number } | undefined
  return {
    measure(progress: Progress): Pace | undefined {
      const stage = progress.stage ?? 'translating'
      const extra = stage === 'polish' || stage === 'consistency'
      if (stage !== 'translating' && !extra) return
      const done = extra ? (progress.pipelineDone ?? 0) : progress.done
      const total = extra ? (progress.pipelineTotal ?? 0) : progress.total
      const now = performance.now()
      if (!last || last.stage !== stage || last.done > done) last = { stage, done, start: now }
      const seconds = (now - last.start) / 1000
      if (done <= last.done || seconds < 1) return
      const perSecond = (done - last.done) / seconds
      return {
        minutes: 60 * perSecond,
        elapsed: seconds,
        eta: total > done ? Math.ceil((total - done) / perSecond) : undefined,
      }
    },
    finish(lines: number): Pace | undefined {
      const elapsed = (performance.now() - started) / 1000
      if (!lines || elapsed <= 0) return
      return { minutes: lines * 60 / elapsed, elapsed }
    },
  }
}

const count = (n: number) => n.toLocaleString('zh-CN', { maximumFractionDigits: 1 })
export const money = (n: number) => n > 0 && n < .0001 ? '< ¥0.0001' :
  '¥' + n.toLocaleString('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 4 })

export function interval(seconds: number) {
  const time = Math.ceil(seconds)
  if (time < 60) return time + ' 秒'
  if (time >= 3600) return Math.floor(time / 3600) + ' 小时 ' + Math.floor(time % 3600 / 60) + ' 分'
  return Math.floor(time / 60) + ' 分 ' + time % 60 + ' 秒'
}

export function Speed({ pace, final }: { pace?: Pace; final?: boolean }) {
  if (!pace) return null
  return <p className="mt-2 flex flex-wrap gap-x-4 text-[13px] text-muted-foreground tabular-nums">
    <span>{final ? '本次平均 ' : ''}{count(pace.minutes)} 条/分钟</span>
    {final ? <span>本次用时 {interval(pace.elapsed)}</span> :
      pace.eta != null && <span>本阶段剩余约 {interval(pace.eta)}</span>}
  </p>
}

type CacheUsage = Pick<StageUsage, 'cached' | 'reportedInput' | 'input' | 'unknown' | 'pending'>

function ratio({ cached, reportedInput, input, unknown, pending }: CacheUsage) {
  if (!(reportedInput > 0)) return '未知'
  const partial = reportedInput < input || unknown > 0 || pending > 0
  return count(100 * cached / reportedInput) + '%' + (partial ? '（部分）' : '')
}

function expense(usage: Usage | StageUsage) {
  if (!(usage.cost > 0)) return ''
  const partial = usage.unpriced || usage.unknown || usage.pending
  return (partial ? '部分预估费用 ' : '预估费用 ') + money(usage.cost)
}

const labels = { analyze: '分析', translate: '正文', review: '校对', polish: '精校' }

function StageBreakdown({ usage }: { usage: Usage }) {
  const phases = (Object.keys(labels) as (keyof typeof labels)[]).flatMap(key => {
    const stats = usage.stages?.[key]
    return stats?.requests ? [{ key, stats }] : []
  })
  const historical = usage.requests - phases.reduce((n, { stats }) => n + stats.requests, 0)
  // Each reported input token has equal weight. Never assign a legacy
  // request to a phase or count an unreported input as a cache miss.
  const combined = { cached: 0, reportedInput: 0, input: 0, unknown: 0, pending: 0 }
  let hasText = false
  for (const { key, stats } of phases) {
    if (key !== 'translate' && key !== 'review') continue
    hasText = true
    combined.input += stats.input
    combined.cached += stats.cached
    combined.reportedInput += stats.reportedInput
    combined.unknown += stats.unknown
    combined.pending += stats.pending
  }
  return <>
    {phases.length > 0 && (
      <div className="my-1 grid gap-1.5 rounded-md border bg-card/70 px-2.5 py-2">
        {hasText && <p className="font-medium text-foreground">正文 + 校对累计命中率 {ratio(combined)}</p>}
        {phases.map(({ key, stats: s }) => (
          <div key={key} role="group" aria-label={labels[key] + '累计用量'}
            className="grid grid-cols-[auto_1fr] gap-x-3 border-t pt-1.5 first:border-0 first:pt-0">
            <span className="font-medium text-foreground">{labels[key]}</span>
            <div className="min-w-0">
              <p>{count(s.requests)} 次 · {s.input > 0
                ? (s.unknown || s.pending ? '已知' : '') + '输入 ' + count(s.input) + ' · 输出 ' + count(s.output)
                : s.pending && !s.unknown ? '待结算' : '用量未知'}</p>
              <p>{s.reportedInput > 0
                ? '命中 ' + count(s.cached) + ' · 未命中 ' + count(s.reportedInput - s.cached) + ' · ' + ratio(s)
                : '命中率未知'}
                {s.cost > 0 ? ' · ' + expense(s) : s.unpriced > 0 ? ' · 未计价' : ''}
              </p>
            </div>
          </div>
        ))}
      </div>
    )}
    {historical > 0 && <p>历史记录中有 {count(historical)} 次请求未分阶段，仅计入游戏总计。</p>}
  </>
}

export function UsageLine({ usage }: { usage?: Usage }) {
  if (!usage?.requests) return null
  const known = !!usage.input
  const quantity = known ? (usage.unknown ? '已知 ' : '') + count(usage.input + usage.output) + ' Token' : '用量未知'
  return <p className="text-center text-xs text-muted-foreground tabular-nums">
    {['本游戏累计 ' + quantity, 'API 缓存命中率 ' + ratio(usage), expense(usage)].filter(Boolean).join(' · ')}
  </p>
}

export function UsageDetails({ usage }: { usage: Usage }) {
  const { input, output, cached, reportedInput, requests, unknown, unpriced, pending } = usage
  return (
    <div className="grid gap-1 text-left text-xs leading-relaxed text-muted-foreground tabular-nums">
      <p>本游戏累计 {count(requests)} 次请求{input > 0 && '，输入 ' + count(input) + '，输出 ' + count(output) + ' Token'}。</p>
      {reportedInput ? <p>缓存命中 {count(cached)} / {count(reportedInput)} 个有缓存明细的输入 Token。
        未命中 {count(reportedInput - cached)} 个。
        {reportedInput < input && '部分请求未返回缓存明细。'}</p> :
        <p>尚无缓存明细，命中率未知。</p>}
      <StageBreakdown usage={usage} />
      {Number(usage.saved) > 0 && <p>按已计价请求的缓存折扣预计节省 {money(usage.saved)}。</p>}
      {!!unpriced && <p>{count(unpriced)} 次请求未配置完整单价，未计入费用。</p>}
      {(!!usage.retries || !!usage.throttled) && <p>重试 {usage.retries} 次 · 限流 {usage.throttled} 次</p>}
      {!!pending && <p>{count(pending)} 次请求尚未结算。</p>}
      {!!unknown && <p className="text-amber-800">{count(unknown)} 次请求未返回完整用量，只显示已知合计。</p>}
      {usage.reservedTokens > 0 && <p>另已预留 {count(usage.reservedTokens)} Token
        {usage.reservedCost > 0 && '，约 ' + money(usage.reservedCost)}。</p>}
      {usage.blocked && <p className="text-amber-800">用量超出预留，请先核对服务商账单。</p>}
    </div>
  )
}

export function ReuseSavings({ reused, total }: { reused?: number; total: number }) {
  if (!reused || !total) return null
  return <p className="text-xs text-emerald-700 tabular-nums">
    本地复用省去 {count(reused)} 条初译，占本任务 {count(reused * 100 / total)}%
  </p>
}

export function UsageStats({ usage, reused, total }: { usage?: Usage; reused?: number; total?: number }) {
  if (!usage?.requests && !reused) return null
  const { input = 0, output = 0, unknown = 0, unpriced = 0, pending = 0 } = usage ?? {}
  const hit = usage ? ratio(usage) : '未知'
  const metrics = [
    { title: '本游戏累计', value: input && usage ? count(input + output) + ' Token' : unknown ? '用量未知' : '暂无用量' },
    { title: 'API 缓存命中率', value: hit },
    ...(reused !== undefined ? [{ title: '本任务本地复用', value: count(reused) + ' 条' }] : []),
    ...(usage && usage.cost > 0 ? [{ title: unpriced || unknown || pending ? '部分预估费用' : '预估费用', value: money(usage.cost) }] : []),
  ]
  return (
    <div className="usage-stats mt-3 w-full rounded-lg bg-muted px-3 py-2.5 text-left text-xs text-muted-foreground tabular-nums">
      <dl className="grid gap-x-2" style={{gridTemplateColumns: 'repeat(' + metrics.length + ',minmax(0,1fr))'}}>
        {metrics.map(({ title, value }) => <div key={title}>
          <dt>{title}</dt>
          <dd className="mt-0.5 font-semibold text-foreground">{value}</dd>
        </div>)}
      </dl>
      {total != null && <ReuseSavings reused={reused} total={total} />}
      {!!usage?.requests && (
        <details className="mt-2">
          <summary className="text-primary">用量详情</summary>
          <div className="mt-1"><UsageDetails usage={usage} /></div>
        </details>
      )}
    </div>
  )
}
