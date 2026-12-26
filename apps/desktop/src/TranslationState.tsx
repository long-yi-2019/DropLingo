import { useState } from 'react'
import { ChevronRight, Wrench } from 'lucide-react'
import type { TranslationState } from './bridge'
import { Button } from './components/ui/button'
import { cn } from './lib/utils'

const paths = { lookup: '查找译文', raw: '直接显示', mixed: '混合路径', unknown: '未知' }

function Examples({ entries, preview }: { entries: TranslationState['examples'], preview: boolean }) {
  if (!entries.length) return null
  return <ol tabIndex={0} aria-label="翻译状态示例"
    className="mt-2 max-h-56 divide-y overflow-y-auto rounded-lg border bg-card px-3 text-xs leading-5 wrap-anywhere">
    {entries.map(({ source, file, line, state, reason, before, after }, i) => (
      <li key={i} className="space-y-1 py-2.5">
        <p className="text-muted-foreground">
          <span className="mr-2 rounded bg-accent px-1.5 py-0.5 font-medium text-accent-foreground">{paths[state]}</span>
          <bdi>{file}</bdi> · 第 {line} 行
        </p>
        <p dir="auto" className="whitespace-pre-wrap text-[13px]">{source}</p>
        {reason && <p className="text-muted-foreground">{reason}</p>}
        {preview && before && after && <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-1 rounded-md bg-background p-2">
          <dt>修复前</dt><dd dir="auto" className="font-mono whitespace-pre-wrap">{before}</dd>
          <dt>修复后</dt><dd dir="auto" className="font-mono whitespace-pre-wrap text-emerald-800">{after}</dd>
        </dl>}
      </li>
    ))}
  </ol>
}

type Actions = {
  confirming: boolean
  confirm: (open: boolean) => void
  repair: () => void
  disabled: boolean
}

export function TranslationStateReport({ data, actions }: { data?: TranslationState, actions?: Actions }) {
  const [open, setOpen] = useState(false)
  if (!data?.sites) return null
  const { checked, examples } = data
  const counts = checked
    ? [['已匹配译文', data.covered, 'text-emerald-700'], ['可能未生效', data.ineffective, 'text-amber-700'],
      ['缺少译文', data.missing, 'text-destructive'], ['待核实', data.unverified, 'text-muted-foreground']] as const
    : [['查找译文', data.lookup, 'text-primary'], ['直接显示', data.raw, 'text-amber-700'],
      ['混合路径', data.mixed, 'text-amber-700'], ['未知', data.unknown, 'text-muted-foreground']] as const
  const preview = checked && data.repairable > 0
  const confirming = preview && actions?.confirming
  const repairs = confirming ? examples.filter(e => e.before && e.after) : []
  return <section aria-label="翻译状态分析" className="mt-4 min-w-0 rounded-xl bg-background p-3.5 text-[13px]">
    <div className="flex flex-wrap justify-between gap-1">
      <h3 className="font-semibold">翻译状态分析</h3>
      <span className="text-xs text-muted-foreground">{data.sites.toLocaleString()} 处显示位置</span>
    </div>
    <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1.5 tabular-nums">
      {counts.map(([title, value, color]) =>
        <div className="flex flex-wrap justify-between gap-x-1" key={title}>
          <dt>{title}</dt> <dd className={cn('font-medium', value ? color : 'text-muted-foreground')}>{value.toLocaleString()}</dd>
        </div>)}
    </dl>
    <p className="mt-2 text-xs leading-5 text-muted-foreground">
      {checked
        ? '已核对当前补丁。部分变量可能直接显示原文，即使译表中已有译文。'
        : '按脚本中的显示路径统计。安装补丁后可在完整性检查中核对译文。'}
    </p>
    {checked && data.repaired > 0 && <p className="mt-2 font-medium text-emerald-800">已修复 {data.repaired.toLocaleString()} 处</p>}
    {!confirming && examples.length > 0 && <div className="mt-2 border-t pt-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}
        className="flex items-center gap-1 font-medium text-primary">
        <ChevronRight className={cn('size-4', open && 'rotate-90')} />
        {open ? '收起' : '查看'}分析详情（{examples.length} 条）
      </button>
      {open && <Examples entries={examples} preview={checked} />}
    </div>}
    {preview && <div className="mt-3 border-t pt-3">
      <p className="font-medium">可自动修复 {data.repairable.toLocaleString()} 处{!actions && '，请打开“完整性检查”。'}</p>
      {actions && (confirming ? <>
        <p className="mt-1.5 leading-5">请先退出游戏。将在本机备份补丁，为变量添加翻译标记并复测。保留原译稿，不调用模型。</p>
        <Examples entries={repairs} preview />
        {repairs.length < data.repairable && <p className="mt-1 text-xs text-muted-foreground">
          本次将修复全部 {data.repairable.toLocaleString()} 处，当前列出 {repairs.length} 处示例。
        </p>}
        <div className="mt-3 flex flex-wrap justify-end gap-2">
          <Button variant="outline" size="sm" onClick={() => actions.confirm(false)}>取消</Button>
          <Button size="sm" onClick={actions.repair}>确认修复 {data.repairable.toLocaleString()} 处</Button>
        </div>
      </> : <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs text-muted-foreground">本地修复 · 不调用模型</span>
        <Button size="sm" disabled={actions.disabled} onClick={() => actions.confirm(true)}><Wrench />自动修复并复测</Button>
      </div>)}
    </div>}
  </section>
}
