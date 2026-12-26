import { useEffect, useRef, useState } from 'react'
import { ChevronDown } from 'lucide-react'
import type { Bridge, Game, Policy, Usage } from './bridge'
import { UsageDetails, UsageLine } from './UsageStats'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'

export type PriceFields = Record<keyof Policy, string>
export function prices(policy?: Policy): PriceFields {
  return {
    inputPrice: String(policy?.inputPrice || ''),
    cachedPrice: String(policy?.cachedPrice ?? ''),
    outputPrice: String(policy?.outputPrice || ''),
    tokenLimit: String(policy?.tokenLimit || ''),
    costLimit: String(policy?.costLimit || ''),
  }
}

export function toPolicy(fields: PriceFields): Policy | string {
  const valid = (s: string) => !s.trim() || (/^(?:\d+\.?\d*|\.\d+)$/.test(s.trim()) && Number.isFinite(+s))
  if (!Object.values(fields).every(valid)) return '单价和上限应为非负数字。'
  if (!Number.isSafeInteger(+fields.tokenLimit)) return 'Token 上限应为有效整数。'
  const policy = {
    inputPrice: +fields.inputPrice, cachedPrice: fields.cachedPrice.trim() ? +fields.cachedPrice : null,
    outputPrice: +fields.outputPrice, tokenLimit: +fields.tokenLimit, costLimit: +fields.costLimit,
  }
  if (policy.costLimit && (!policy.inputPrice || !policy.outputPrice)) return '设置金额上限时，请填写普通输入和输出单价。'
  if ((policy.cachedPrice ?? 0) > policy.inputPrice) return '缓存输入单价不能高于普通输入单价。'
  return policy
}

type Props = {
  api: Bridge
  initiallyOpen?: boolean
  game?: Game | null
  fields: PriceFields
  edit: (fields: PriceFields) => void
  onClear?: () => void
  locked: boolean
  resetBusy: (busy: boolean) => void
}

export function BudgetControls({ api, initiallyOpen = false, game, fields, edit, onClear, locked, resetBusy }: Props) {
  const [show, setShow] = useState(initiallyOpen)
  const toggle = useRef<HTMLButtonElement>(null)
  const [usage, setUsage] = useState<Usage>()
  const [confirm, setConfirm] = useState<Usage | 'analysis'>()
  const [feedback, setFeedback] = useState('')
  const [loading, setLoading] = useState(false)
  const policy = toPolicy(fields)
  // Resetting usage refreshes Game in place. Only refetch on a new game
  // or an explicit reopen, so resetting does not clear its own feedback.
  const gamePath = game?.path

  useEffect(() => {
    if (!show) return
    toggle.current?.scrollIntoView?.({ block: 'start' })
    if (!gamePath) return
    let active = true
    setConfirm(undefined)
    setFeedback('')
    setLoading(true)
    api.getUsage().then(usage => {
      if (active) setUsage(usage)
    }, () => {
      if (!active) return
      setUsage(undefined)
      setFeedback('无法读取本游戏用量，请重新展开查看。')
    }).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [api, gamePath, show])

  function ask(action: Usage | 'analysis') {
    setFeedback('')
    setConfirm(action)
  }

  async function reset(expected: Usage | 'analysis') {
    setFeedback('')
    resetBusy(true)
    try {
      if (expected === 'analysis') {
        const removed = await api.clearAnalysis()
        setFeedback(removed ? '已删除本游戏的分析缓存。' : '本游戏没有分析缓存。')
      } else {
        await api.resetUsage(expected)
        onClear?.()
        setUsage(undefined)
        setFeedback('用量已清零。历史费用仍以服务商账单为准。')
      }
    } catch (error) {
      setFeedback(error instanceof Error ? error.message : '操作失败，请稍后重试。')
    } finally {
      setConfirm(undefined)
      resetBusy(false)
    }
  }

  function field(key: keyof Policy, label: string, placeholder: string) {
    return (
      <label key={key} className="grid gap-1 text-xs">
        {label}
        <Input className="h-8 px-2" inputMode={key === 'tokenLimit' ? 'numeric' : 'decimal'} placeholder={placeholder}
          autoComplete="off" value={fields[key]} aria-label={label} onChange={e => edit({ ...fields, [key]: e.target.value })} />
      </label>
    )
  }

  return (
    <div className="rounded-lg border">
      <button type="button" aria-label="计价与预算" ref={toggle} aria-expanded={show} disabled={locked} onClick={() => setShow(!show)}
        className="flex w-full items-center justify-between rounded-lg px-3 py-2 font-medium hover:bg-accent">
        <span>计价与预算</span>
        <span className="flex items-center gap-1 text-xs font-normal text-muted-foreground">
          {+fields.costLimit > 0 || +fields.tokenLimit > 0 ? '有上限' : '可选'}<ChevronDown className={'size-4 ' + (show ? 'rotate-180' : '')} />
        </span>
      </button>
      {show && (
        <div className="grid gap-3 border-t px-3 py-3">
          <p className="text-xs text-muted-foreground">单位为元 / 百万 Token。缓存单价留空按普通输入计算。单价用于后续请求，切换模型后请核对。</p>
          <div className="grid grid-cols-3 gap-2">
            {field('inputPrice', '普通输入单价', '未配置')}
            {field('cachedPrice', '缓存输入单价', '同输入')}
            {field('outputPrice', '输出单价', '未配置')}
          </div>
          <div className="grid grid-cols-2 gap-2">
            {field('tokenLimit', 'Token 上限', '不限')}
            {field('costLimit', '金额上限', '不限（元）')}
          </div>
          <p className="text-xs leading-relaxed text-muted-foreground">
            每个游戏目录单独累计，跨档位计算分析、翻译及重试。达到任一上限前会先预留用量，余额不足时暂停请求。留空或填 0 不限。
          </p>
          {game && (
            <div className="grid gap-1.5 border-t pt-2">
              <h3 className="truncate text-[13px] font-medium" title={game.name}>{game.name} · 累计用量</h3>
              {loading ? <p>正在读取…</p> : usage && (
                <>
                  <UsageLine usage={usage} />
                  <UsageDetails usage={usage} />
                </>
              )}
              {!loading && (confirm ? <>
                <p className="text-xs text-amber-800">{confirm === 'analysis'
                  ? '将删除质量档和专家档共享的分析缓存。已有术语、译文和累计用量保留。下次分析可能计费。'
                  : '这会清除当前游戏全部模式的本地用量记录，预算重新累计。不会删除译文，请先核对账单。'}</p>
                <div className="flex flex-wrap gap-2">
                  <Button type="button" size="sm" variant="outline" onClick={() => setConfirm(undefined)}>取消</Button>
                  <Button type="button" size="sm" variant="destructive" onClick={() => reset(confirm)}>
                    {confirm === 'analysis' ? '确认删除分析缓存' : '确认清零'}
                  </Button>
                </div>
              </> : <div className="flex flex-wrap gap-x-5">
                {usage && <Button type="button" size="sm" className="px-0" variant="link"
                  disabled={!usage.requests && !usage.blocked} onClick={() => ask(usage)}>清零用量</Button>}
                <Button type="button" size="sm" className="px-0" variant="link" onClick={() => ask('analysis')}>删除分析缓存</Button>
              </div>)}
              {feedback && <p role="status" className="text-xs">{feedback}</p>}
            </div>
          )}
        </div>
      )}
      {typeof policy === 'string' && <p className="px-3 pb-2 text-xs text-destructive" role="alert">{policy}</p>}
    </div>
  )
}
