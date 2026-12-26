import { useState } from 'react'
import type { Compatibility, Estimate, Forecast, Mode, Settings } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { chineseLabels } from './NativeChinese'
import { interval, money } from './UsageStats'

const format = (n: number) => n.toLocaleString('zh-CN')

function costs(estimate: Estimate, settings: Settings | null) {
  const rates = settings?.policy
  if (!rates || rates.inputPrice <= 0 || rates.outputPrice <= 0) return '未设置单价'
  return money((estimate.input * rates.inputPrice + estimate.output * rates.outputPrice) / 1_000_000)
}

export function EstimateLine({ estimate, settings, retry }: {
  estimate: Estimate, settings: Settings | null, retry: boolean
}) {
  const { problem, requests, tokens, input, output, seconds } = estimate
  if (problem) return retry ? (
    <p className="text-center text-[13px] text-amber-800">默认预算不足，将在发送前按已保存的配置重新检查。</p>
  ) : (
    <p className="text-center text-[13px] text-destructive">{problem} 请在专家档的翻译配置中调高上下文预算。</p>
  )
  return (
    <section aria-label="整作估算" className="text-center text-[13px] tabular-nums"
      title={'预计输入 ' + format(input) + '、输出 ' + format(output) + ' Token。按当前单价计算，不计缓存折扣。'}>
      <span className="text-muted-foreground">按默认配置估算全篇</span>
      {' · '}{format(requests)} 次请求 · {format(tokens)} Token · {interval(seconds)} · {costs(estimate, settings)}
    </section>
  )
}

export type Preflight = ReturnType<typeof usePreflight>

// Consent belongs to one scan, endpoint and model, including the subsequent translation.
// The backend rechecks the actual expert configuration before making requests.
export function usePreflight(info: Compatibility | undefined, mode: Mode, settings: Settings | null, largerBudget: boolean,
  forecast: Forecast | undefined, remaining: boolean, openForecast: () => void) {
  const [accepted, setAccepted] = useState(false)
  const [pending, setPending] = useState<() => void>()
  const estimate = info?.estimates[mode]
  const retry = mode === 'expert' && largerBudget
  const blocked = info?.level === 'blocked' || (!!estimate?.problem && !retry)
  const native = info?.nativeChinese
  const existing = native && native.status !== 'none'
  const warning = !accepted && info && (info.level === 'warning' || existing) && (
    <div className="mt-4 rounded-lg bg-amber-50 p-3 text-[13px] text-amber-900">
      {existing ? (
        <p><strong>{chineseLabels[native.status]}</strong>。请先检查游戏的语言菜单，继续翻译可能产生额外费用。</p>
      ) : <p className="font-semibold">预检有提示，请核对后继续</p>}
      <ul className="mt-1 max-h-44 space-y-1 overflow-y-auto leading-relaxed">
        {info.checks.filter(check => check.level === 'warning' && !(existing && check.label === '已有汉化')).map(({ label, detail }, i) =>
          <li key={i}><strong>{label}</strong> · {detail}</li>)}
      </ul>
    </div>
  )
  function request(work: () => void, confirmed = false) {
    if (blocked) return
    if (warning && !confirmed) {
      setPending(() => work)
      return
    }
    if (warning) setAccepted(true)
    setPending(undefined)
    work()
  }
  const dismiss = () => setPending(undefined)
  const dialog = pending && (
    <Dialog title="确认预检提示" description={'将向 ' + settings?.baseUrl + ' 发送相关游戏文本，使用模型 ' + settings?.model + '，可能计费。重新扫描、更换服务或模型后需再次确认。'}
      onDismiss={dismiss}>
      {warning}
      <div className="mt-6 flex justify-end gap-3">
        <Button variant="outline" onClick={dismiss}>取消</Button>
        <Button onClick={() => request(pending, true)}>继续</Button>
      </div>
    </Dialog>
  )
  return { request, warning, blocked, dialog, estimate, retry, forecast, remaining, openForecast,
    reset() { setAccepted(false); dismiss() } }
}
