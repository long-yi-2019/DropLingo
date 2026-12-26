import { useState } from 'react'
import { status } from './Integrity'
import { ChevronRight, CircleAlert, CircleCheck, CircleX, Package, Type } from 'lucide-react'
import type { Compatibility, Estimate, Forecast, Game, Policy } from './bridge'
import { DataFlowReport, hasFlow } from './DataFlow'
import { ChineseEvidence } from './NativeChinese'
import { TranslationStateReport } from './TranslationState'
import { ForecastDetails } from './Forecast'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { cn } from './lib/utils'

export type GamePanel = 'compatibility' | 'fonts' | 'patches' | 'integrity'

const levels = {
  ok: { label: '预检通过', icon: CircleCheck, color: 'text-emerald-700', background: 'bg-emerald-50' },
  warning: { label: '预检有提示', icon: CircleAlert, color: 'text-amber-800', background: 'bg-amber-50' },
  blocked: { label: '预检未通过', icon: CircleX, color: 'text-destructive', background: 'bg-red-50' },
}

export function GameTools({ game, open }: { game: Game, open: (panel: GamePanel) => void }) {
  const { label, icon: Icon, color, background } = levels[game.compatibility?.level ?? 'warning']
  return (
    <div className="flex shrink-0 items-center gap-1.5">
      {game.installed && game.count > 0 && <Button variant="outline" size="sm"
        className={cn('gap-1 px-2', game.integrity && (status(game.integrity) === '抽查通过' ? 'text-emerald-700' : 'text-amber-800'))}
        onClick={() => open('integrity')}>完整性检查{game.integrity ? ' · ' + status(game.integrity) : ''}</Button>}
      {game.compatibility && (
        <Button size="sm" variant="ghost" aria-label="兼容性详情" title="查看兼容性详情"
          className={cn('gap-1 px-2 text-[13px]', color, background)} onClick={() => open('compatibility')}>
          <Icon />{label}<ChevronRight className="size-3.5" />
        </Button>
      )}
      <Button size="sm" variant="outline" className="gap-1.5 px-2.5" onClick={() => open('fonts')}>
        <Type className="text-primary" />字体设置
      </Button>
      <Button size="sm" variant="outline" className="gap-1.5 px-2.5" onClick={() => open('patches')}>
        <Package className="text-primary" />补丁管理
      </Button>
    </div>
  )
}

function Conflicts({ keys }: { keys: string[] }) {
  const [open, setOpen] = useState(false)
  const [offset, setOffset] = useState(0)
  const size = 25
  return (
    <div className="mt-2 text-[13px]">
      <button className="flex items-center gap-1 font-medium text-amber-800" aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronRight className={cn('size-4', open && 'rotate-90')} />查看已排除的 {keys.length.toLocaleString()} 个冲突键
      </button>
      {open && <>
        <p className="my-2 text-muted-foreground">下列原文已在默认语言表中定义，不会加入本次翻译。</p>
        <ol className="max-h-40 divide-y overflow-y-auto rounded-lg border px-3" key={offset}>
          {keys.slice(offset, offset + size).map((text, i) =>
            <li key={i} className="py-1.5 whitespace-pre-wrap wrap-anywhere" dir="auto">{text}</li>)}
        </ol>
        {keys.length > size && (
          <div className="mt-1 flex items-center justify-between">
            <Button variant="ghost" size="sm" disabled={!offset} onClick={() => setOffset(offset - size)}>上一页</Button>
            {offset / size + 1} / {Math.ceil(keys.length / size)}
            <Button variant="ghost" size="sm" disabled={offset + size >= keys.length} onClick={() => setOffset(offset + size)}>下一页</Button>
          </div>
        )}
      </>}
    </div>
  )
}

export function CompatibilitySheet({ info, count, estimate, forecast, remaining, policy, dismiss }: {
  info: Compatibility, count: number, estimate?: Estimate, forecast?: Forecast, remaining: boolean, policy?: Policy, dismiss: () => void
}) {
  return (
    <Dialog sheet title="兼容性详情" description="已在本机完成预检。更换游戏文件后，请重新拖入检查。" onDismiss={dismiss} className="compatibility-sheet">
      <dl className="mt-5 grid grid-cols-[auto_1fr] gap-x-5 gap-y-2 rounded-xl bg-background p-4 [&>dt]:text-muted-foreground">
        <dt>游戏名称</dt><dd>{info.title || '未识别'}</dd>
        <dt>游戏版本</dt><dd>{info.version || '未识别'}</dd>
        <dt>引擎版本</dt><dd>Ren’Py {info.engine || '未识别'}</dd>
      </dl>
      <div className="mt-4 text-[13px]">
        <h3 className={cn('mb-1 font-semibold', levels[info.level].color)}>{levels[info.level].label}</h3>
        提取 {info.occurrences.toLocaleString()} 处 · 去重后 {info.unique.toLocaleString()} 条 · 待翻译 {count.toLocaleString()} 条
        {info.excluded.length > 0 && <Conflicts keys={info.excluded} />}
      </div>
      {info.level === 'blocked' && <p className="mt-3 rounded-lg bg-red-50 p-3 text-destructive">
        已暂停翻译、安装和字体修改。请处理以下问题，再重新扫描。
      </p>}
      {info.nativeChinese && <ChineseEvidence info={info.nativeChinese} />}
      {hasFlow(info.flow) && <DataFlowReport flow={info.flow} count={count} />}
      <TranslationStateReport data={info.translationState} />
      <ul className="mt-3 divide-y">
        {info.checks.map(({ level, label, detail }, index) => {
          const { icon: Icon, color } = level === 'ok' ? levels.ok : level === 'blocked' ? levels.blocked : levels.warning
          return (
            <li key={index} className="flex items-start gap-2.5 py-3">
              <Icon className={cn('mt-px size-[18px] shrink-0', color)} />
              <div className="min-w-0 wrap-anywhere">
                <h3 className="font-semibold">{label}</h3>
                <p className="mt-1 text-[13px] leading-relaxed text-muted-foreground">{detail}</p>
              </div>
            </li>
          )
        })}
      </ul>
      {forecast ? <ForecastDetails forecast={forecast} remaining={remaining} policy={policy} /> : estimate && !estimate.problem && (
        <p className="rounded-lg bg-background p-3 text-[13px] leading-relaxed text-muted-foreground">
          按当前档位默认配置估算全篇，输入约 {estimate.input.toLocaleString()} Token，输出约 {estimate.output.toLocaleString()} Token。
          费用按设置中的单价计算，不计缓存折扣。实际用量与耗时受复用、重试和模型速度影响。
        </p>
      )}
    </Dialog>
  )
}
