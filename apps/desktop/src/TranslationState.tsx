import { useState } from 'react'
import { ChevronRight, Wrench } from 'lucide-react'
import type { DisplayFinding, TranslationState } from './bridge'
import { Button } from './components/ui/button'
import { cn } from './lib/utils'

const paths = { lookup: '查找译文', raw: '直接显示', mixed: '混合路径', unknown: '未知' }
const labels = { risk: '可能漏译', skip: '无需翻译', review: '待核实', examples: '分析详情' }
const pageSize = 20

function Evidence({ entries, title }: { entries: DisplayFinding[], title: string }) {
  const [start, setStart] = useState(0)
  return <>
    <ol key={start} tabIndex={0} aria-label={title + '依据'}
      className="mt-1 max-h-64 divide-y overflow-y-auto rounded-lg border bg-card px-3 text-xs leading-5 wrap-anywhere">
      {entries.slice(start, start + pageSize).map(({ file, line, source, valueType, origin, reason, candidates }, index) => (
        <li key={index} className="space-y-1 py-2.5">
          <p className="text-muted-foreground"><bdi>{file}</bdi> · 第 {line} 行</p>
          <p dir="auto" className="whitespace-pre-wrap font-mono text-[13px]">{source}</p>
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 [&>dt]:text-muted-foreground">
            <dt>类型</dt><dd>{valueType}</dd>
            <dt>来源</dt><dd>{origin}</dd>
            <dt>依据</dt><dd>{reason}</dd>
            {!!candidates.length && <>
              <dt>候选原文</dt>
              <dd>{candidates.map((text, i) => <p key={i} dir="auto" className="whitespace-pre-wrap">{text}</p>)}</dd>
            </>}
          </dl>
        </li>
      ))}
    </ol>
    {entries.length > pageSize && <div className="mt-1 flex flex-wrap items-center justify-between gap-1 text-xs">
      <Button variant="ghost" size="sm" disabled={!start} onClick={() => setStart(start - pageSize)}>上一页</Button>
      {start / pageSize + 1} / {Math.ceil(entries.length / pageSize)}
      <Button variant="ghost" size="sm" disabled={start + pageSize >= entries.length} onClick={() => setStart(start + pageSize)}>下一页</Button>
    </div>}
  </>
}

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

function Details({ findings = [], examples, checked, risks, skipped, unverified }: TranslationState) {
  const [open, setOpen] = useState<keyof typeof labels>()
  if (!findings.length && !examples.length) return null
  const totals = { risk: risks, skip: skipped, review: unverified, examples: undefined }
  const groups = ['risk', 'skip', 'review', 'examples'] as const
  return <div className="mt-2 border-t pt-1">
    {groups.map(kind => {
      const entries = kind === 'examples' ? [] : findings.filter(e => e.kind === kind)
      const size = kind === 'examples' ? examples.length : entries.length
      if (!size) return null
      const expanded = open === kind
      const sample = size < (totals[kind] ?? 0)
      return <div key={kind}>
        <button type="button" aria-expanded={expanded} onClick={() => setOpen(expanded ? undefined : kind)}
          className="flex w-full items-center gap-1 py-1 font-medium text-primary">
          <ChevronRight className={cn('size-4', expanded && 'rotate-90')} />
          {expanded ? '收起' : '查看'}{labels[kind]}（{sample && '示例 '}{size.toLocaleString()} 条）
        </button>
        {expanded && (kind === 'examples'
          ? <Examples entries={examples} preview={checked} />
          : <Evidence entries={entries} title={labels[kind]} />)}
      </div>
    })}
  </div>
}

export function TranslationStateReport({ data, actions }: { data?: TranslationState, actions?: Actions }) {
  if (!data?.sites) return null
  const { checked, examples, skipped, risks } = data
  const typed = skipped !== undefined && risks !== undefined
  const counts: [string, number, string][] = []
  if (checked) counts.push(['已匹配译文', data.covered, 'text-emerald-700'], ['可能未生效', data.ineffective, 'text-amber-700'],
    ['缺少译文', data.missing, 'text-destructive'])
  if (typed) counts.push([labels.risk, risks, 'text-amber-700'], [labels.skip, skipped, 'text-emerald-700'])
  if (checked || typed) counts.push([labels.review, data.unverified, 'text-muted-foreground'])
  else counts.push([paths.lookup, data.lookup, 'text-primary'], [paths.raw, data.raw, 'text-amber-700'],
    [paths.mixed, data.mixed, 'text-amber-700'], [paths.unknown, data.unknown, 'text-muted-foreground'])
  const preview = checked && data.repairable > 0
  const confirming = preview && actions?.confirming
  const repairs = confirming ? examples.filter(e => e.before && e.after) : []
  return <section aria-label="翻译状态分析" className="mt-4 min-w-0 rounded-xl bg-background p-3.5 text-[13px]">
    <div className="flex flex-wrap justify-between gap-1">
      <h3 className="font-semibold">翻译状态分析</h3>
      <span className="text-xs text-muted-foreground">{data.sites.toLocaleString()} 处显示位置</span>
    </div>
    {!checked && typed && <>
      <p className="mt-2 text-xs leading-5 text-muted-foreground">
        查找译文 {data.lookup.toLocaleString()} · 直接显示 {data.raw.toLocaleString()} · 混合路径 {data.mixed.toLocaleString()} · 未知 {data.unknown.toLocaleString()}
      </p>
      {skipped + risks + data.unverified > data.unknown &&
        <p className="mt-1 text-xs leading-5 text-muted-foreground">下方分类包括未知 {data.unknown.toLocaleString()} 处和直接显示的代号 {(skipped + risks + data.unverified - data.unknown).toLocaleString()} 处。</p>}
      {data.unknown > 0 && skipped + risks + data.unverified === data.unknown &&
        <p className="mt-1 text-xs leading-5 text-muted-foreground">在未知位置中，按变量类型和来源进一步判断。</p>}
    </>}
    <dl className={cn('mt-2 grid gap-y-1.5 tabular-nums', typed && !checked ? 'grid-cols-3 gap-x-2' : 'grid-cols-2 gap-x-4')}>
      {counts.map(([title, value, color]) =>
        <div className={cn('flex flex-wrap justify-between gap-x-1', typed && !checked && 'flex-col gap-y-0.5')} key={title}>
          <dt>{title}</dt> <dd className={cn('font-medium', value ? color : 'text-muted-foreground')}>{value.toLocaleString()}</dd>
        </div>)}
    </dl>
    <p className="mt-2 text-xs leading-5 text-muted-foreground">
      {checked ? '已核对当前补丁。' : '安装补丁后可在完整性检查中核对译文。'}
      {!!risks && '可能漏译的内容需在游戏中确认。'}
      {checked && !!data.ineffective && '部分变量可能直接显示原文，即使译表中已有译文。'}
    </p>
    {checked && data.repaired > 0 && <p className="mt-2 font-medium text-emerald-800">已修复 {data.repaired.toLocaleString()} 处</p>}
    {!confirming && <Details {...data} />}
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
