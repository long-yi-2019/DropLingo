import { useEffect, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import type { Bridge, Forecast, Game, Options, Policy, Settings, Usage } from './bridge'
import { interval, money } from './UsageStats'

const count = (n: number) => n.toLocaleString('zh-CN')

// A forecast is for one selection and option set. Discard late replies even
// when a second scan has the same path, or the user switches model or mode.
export function useForecast(api: Bridge, game: Game | null, settings: Settings | null, options: Options,
  resume: boolean, includeAnalysis: boolean) {
  const [result, setResult] = useState<{ game: Game; settings: Settings; key: string; forecast: Forecast }>()
  const key = game?.count && settings?.configured && !game.tasksUnavailable && game.compatibility?.level !== 'blocked'
    ? JSON.stringify({ options, resume, includeAnalysis }) : undefined
  useEffect(() => {
    if (!game || !settings || !key) return
    let active = true
    // Coalesce rapid option edits before asking Rust to build the batches.
    const timer = setTimeout(() => {
      const args = JSON.parse(key)
      api.forecast(args.options, args.resume, args.includeAnalysis).then(forecast => {
        if (active && forecast && !forecast.problem) setResult({ game, settings, key, forecast })
      }).catch(() => { /* Keep the offline scan estimate when history is unavailable. */ })
    }, 100)
    return () => { active = false; clearTimeout(timer) }
  }, [api, game, settings, key])
  return result?.game === game && result.settings === settings && result.key === key ? result.forecast : undefined
}

function range(mid: number, error: number, fmt: (n: number) => string, spent = 0) {
  const delta = mid * Math.max(0, Math.min(1, error))
  const low = fmt(spent + mid - delta)
  const high = fmt(spent + mid + delta)
  return low === high ? low : low + ' – ' + high
}

function price(f: Forecast, policy?: Policy) {
  if (!policy?.inputPrice || !policy.outputPrice) return
  const hit = Math.min(f.input, Math.max(0, f.cached ?? 0))
  return ((f.input - hit) * policy.inputPrice + hit * (policy.cachedPrice ?? policy.inputPrice)
    + f.output * policy.outputPrice) / 1_000_000
}

const yuan = (value: number) => value >= 1 ? '¥' + value.toFixed(2) : money(value)
const source = (f: Forecast) => f.current > 0 ? '本次实测' : f.samples > 0 ? '历史估算' : '初步估算'
const timing = (f: Forecast) => range(f.seconds, f.timeError, interval)

function expenses(f: Forecast, policy?: Policy, spent = 0) {
  const predicted = price(f, policy)
  return predicted == null ? '未设置单价' : range(predicted, f.tokenError, yuan, spent)
}

export function ForecastLine({ forecast: f, policy, open, remaining }: {
  forecast: Forecast; policy?: Policy; open: () => void; remaining: boolean
}) {
  return (
    <section aria-label="整作估算" className="text-center text-[13px] tabular-nums">
      <button aria-label="估算详情" onClick={open} className="inline-flex flex-wrap items-center justify-center gap-x-1.5 rounded-md hover:text-primary">
        <span className="text-primary">{remaining ? '剩余 · ' : ''}{source(f)}</span>
        <span>{count(f.requests)} 次请求 · {count(f.tokens)} Token</span>
        <span>· {timing(f)}</span>
        <span>· {expenses(f, policy)}</span>
        <ChevronRight className="size-4 text-primary" />
      </button>
    </section>
  )
}

function explanation(f: Forecast) {
  const observed = f.samples - f.current
  const evidence = [observed > 0 && count(observed) + ' 次历史请求', f.current > 0 && '本次 ' + count(f.current) + ' 次请求']
    .filter(Boolean).join('与')
  return (evidence ? '参考 ' + evidence + '。' : '') +
    (Math.max(f.samples, f.current) < 10 ? '样本不足，主要依据默认经验值。' : '')
}

export function ForecastDetails({ forecast: f, policy, remaining }: {
  forecast: Forecast; policy?: Policy; remaining: boolean
}) {
  const central = price(f, policy)
  const rate = f.cached == null || !f.input ? '未知' : count(Math.round(1000 * f.cached / f.input) / 10) + '%'
  const discount = policy?.cachedPrice != null && f.cached != null
  const prefix = remaining ? '剩余' : '全篇'
  return (
    <section className="mt-4 text-[13px] leading-relaxed text-muted-foreground tabular-nums">
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 rounded-xl bg-accent px-4 py-3 text-accent-foreground [&>dd]:text-right [&>dd]:font-medium">
        <dt>{prefix}用时</dt><dd>{timing(f)}</dd>
        <dt>{prefix}费用</dt><dd>{expenses(f, policy)}</dd>
        <dt>预计工作量</dt><dd>{count(f.remaining)} 条 · {count(f.requests)} 次请求</dd>
        <dt>预计输入</dt><dd>{count(f.input)} Token</dd>
        <dt>预计输出</dt><dd>{count(f.output)} Token</dd>
        <dt>预计缓存命中率</dt><dd>{rate}</dd>
      </dl>
      <p className="mt-3">{explanation(f)}用量和耗时会随术语、校对、限流或重试变化。范围仅供参考。</p>
      {central != null && <p className="mt-2">按当前单价{discount ? '和预计缓存命中量' : ''}约 {yuan(central)}。
        {!discount && '缓存信息不完整，暂不计缓存折扣。'}实际费用以服务商账单为准。</p>}
    </section>
  )
}

function Elapsed({ started }: { started: number }) {
  const [now, setNow] = useState(() => performance.now())
  useEffect(() => {
    const timer = setInterval(() => setNow(performance.now()), 1000)
    return () => clearInterval(timer)
  }, [])
  return <div><dt>本次已用</dt><dd>{interval(Math.floor((now - started) / 1000))}</dd></div>
}

export function budgetLimits(policy?: Policy) {
  return [policy?.costLimit && money(policy.costLimit), policy?.tokenLimit && count(policy.tokenLimit) + ' Token']
    .filter(Boolean).join(' / ')
}

export function LiveForecast({ forecast: f, policy, usage, started, speed }: {
  forecast: Forecast; policy?: Policy; usage?: Usage; started: number; speed?: number
}) {
  // The remaining prediction includes requests in flight. Add only settled cost.
  const partial = !usage || usage.unknown || usage.unpriced
  const limits = budgetLimits(policy)
  return (
    <section aria-label="动态估算" className="mt-3 grid gap-1 rounded-xl bg-accent px-3 py-2.5 text-xs text-accent-foreground tabular-nums">
      <dl className="flex flex-wrap gap-x-5 gap-y-1 [&>div]:flex [&>div]:gap-1.5 [&_dd]:font-semibold">
        <Elapsed started={started} />
        {speed != null && <div><dt>速度</dt><dd>{Math.round(speed).toLocaleString()} 条/分</dd></div>}
        <div><dt>预计剩余</dt><dd>{timing(f)}</dd></div>
        <div><dt>{partial ? '剩余费用' : '本游戏预计累计'}</dt>
          <dd>{expenses(f, policy, partial ? 0 : usage.cost)}</dd></div>
      </dl>
      <p>{explanation(f)}{!partial && !!usage.pending && '含待结算估值。'}{limits && ' 本游戏上限 ' + limits}</p>
    </section>
  )
}
