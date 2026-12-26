import { useState } from 'react'
import { ArrowLeft, Check, ChevronDown, CircleCheck, Eye, EyeOff, NotebookPen, RotateCcw, Sparkles, Zap } from 'lucide-react'
import { ReuseSavings, UsageLine } from './UsageStats'
import type { Analysis, Game, Mode, Options, Settings, Task, Term } from './bridge'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'
import { cn } from './lib/utils'
import { formatIssues, otherFlags, qualityCounts, qualityStages, savedStage } from './workflow'
import { RecoveryCounts } from './Recovery'
import { publishable, RepairButton } from './Repairs'
import { EstimateLine, type Preflight } from './Preflight'
import { ForecastLine } from './Forecast'

const choices = [
  { mode: 'fast', label: '快速', icon: Zap, detail: '自动翻译并安装补丁' },
  { mode: 'quality', label: '质量', icon: Sparkles, detail: '选择译名、风格与 AI 校对' },
  { mode: 'expert', label: '专家', icon: NotebookPen, detail: '配置术语，逐条编辑译文' },
] as const

export const styles = ['自然流畅', '忠于原文', '轻小说风格', '保留日式称谓']

export function initialOptions(mode: Mode): Options {
  return {
    mode, style: styles[0], world: '', prompt: '', terms: [],
    review: mode === 'quality', polish: false, rules: [], examples: true, budget: 4096, batchSize: 24,
    memory: mode !== 'fast', memoryNotes: [], concurrency: mode === 'expert' ? 1 : 2, warmup: true, reuse: true,
    sharedUi: true, references: false, memorySource: '', compactContext: true, semanticReview: true,
  }
}

export function savedOptions(task: Task): Options {
  return { ...initialOptions(task.options.mode), ...task.options }
}

export function AnalysisEstimate({ game }: { game: Game }) {
  if (game.candidateCount == null || game.analysisCalls == null) return null
  return <span className="text-[13px] text-muted-foreground">
    优先复用本地分析 · 分析 {game.candidateCount.toLocaleString()} 个候选，预计最多 {game.analysisCalls} 次请求
  </span>
}

export function analysisSource(cached?: boolean) {
  return cached ? '已复用本地分析' : cached === false ? '已完成新分析' : '分析完成'
}

export type QualityDraft = { options: Options; recommended: Term[]; cached?: boolean }

export function qualityDraft({ world, terms, cached }: Analysis, previous?: QualityDraft): QualityDraft {
  const options = previous?.options ?? initialOptions('quality')
  // A refresh may reorder or omit suggestions. Preserve the player's
  // choices by source, including any customized rows no longer returned.
  const edited = new Map<string, Term>()
  const recommended = [...terms]
  if (previous) {
    const names = new Set(terms.map(t => t.source))
    previous.options.terms.forEach((term, i) => {
      if (term === previous.recommended[i]) return
      edited.set(term.source, term)
      if (!names.has(term.source)) recommended.push(previous.recommended[i])
    })
  }
  const selected = recommended.map(term => {
    const custom = edited.get(term.source)
    return custom ? { ...term, target: custom.target } : term
  })
  const background = options.memorySource && options.world ? options.world : world
  return { options: { ...options, world: background, terms: selected }, recommended, cached }
}

export function ReviewSettings({ options, update }: {
  options: Options, update: (fields: Partial<Options>) => void
}) {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1">
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={options.review} onChange={e => update({ review: e.target.checked })} />
        AI 自动校对
      </label>
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={options.polish} onChange={e => update({ polish: e.target.checked })} />
        AI 全文精校
      </label>
      <span className={cn('text-[13px] text-muted-foreground', options.polish && 'text-amber-800')}>
        {options.polish ? '全文精校会再次发送译文，产生额外费用。'
          : options.review ? '仅校对重点条目，可能增加模型费用。' : '全文精校会增加模型请求和费用。'}
      </span>
    </div>
  )
}

export function ModePicker({ mode, tasks, onChange }: {
  mode: Mode, tasks: Task[], onChange: (mode: Mode) => void
}) {
  return (
    <section aria-label="翻译模式" className="grid grid-cols-3 gap-3">
      {choices.map(({ mode: value, label, detail, icon: Icon }) => {
        const selected = mode === value
        const task = tasks.find(t => t.options.mode === value)
        const oldDraft = task?.sourceMatches && !task.promptMatches && !task.installed
        return (
          <button key={value} aria-label={label} aria-pressed={selected} onClick={() => onChange(value)}
            aria-description={oldDraft ? '模板已更新，选择此模式查看旧稿处理方式。' : undefined}
            className={cn('mode-choice rounded-xl border bg-card px-4 py-4 text-left shadow-card transition-colors hover:border-ring',
              selected && 'border-primary bg-accent ring-1 ring-primary')}>
            <span className="flex items-center gap-2.5">
              <span className={cn('grid size-8 place-items-center rounded-lg bg-accent text-primary',
                selected && 'bg-primary text-primary-foreground')}><Icon className="size-[18px]" /></span>
              <span className="text-base font-semibold">{label}</span>
                {oldDraft && <span className="text-xs text-amber-800">模板已更新</span>}
              {selected ? <CircleCheck className="ml-auto size-[18px] fill-primary text-primary-foreground" /> :
                <span className="ml-auto size-4 rounded-full border border-slate-300" />}
            </span>
            <span className="mt-2 block truncate text-[13px] text-muted-foreground">
              {task?.refused && task.sourceMatches
                ? <span className="text-amber-800">{formatIssues(task) ? '待处理' : '模型拒译'} {task.refused.toLocaleString()} 条</span>
                  : oldDraft ? '旧稿 ' + task.done.toLocaleString() + ' / ' + task.total.toLocaleString() + ' 条'
                  : task?.compatible && !task.installed ? '已保存 ' + task.done.toLocaleString() + ' / ' + task.total.toLocaleString() + ' 条' : detail}
            </span>
          </button>
        )
      })}
    </section>
  )
}

export function TaskSummary({ task, onDelete, repair }: { task: Task, onDelete: () => void, repair: () => void }) {
  const canOpen = task.options.mode === 'expert' && task.sourceMatches
  const stage = savedStage(task) || qualityStages(task)
  return (
    <div className="flex items-center gap-2 rounded-lg bg-accent px-3 text-[13px] text-accent-foreground">
      <RotateCcw className="size-4" />
      <div className="grow py-1">
        {publishable(task) ? '本地草稿已保存 · 可离线生成补丁'
          : task.sourceMatches && !task.promptMatches
          ? '提示词模板已更新，' + (canOpen ? '可打开旧稿，重建后再翻译。' : '可关联旧项目或重新开始。原补丁不受影响。')
          : task.sourceMatches && task.refused ? (canOpen ? '打开本地工作区' : task.installed ? '已安装补丁' : '已保存进度') + ' · 已处理 ' + task.done.toLocaleString() + ' / ' + task.total.toLocaleString() + ' 条'
          : task.installed && !canOpen ? '上次已完成汉化 · ' + task.done.toLocaleString() + ' 条已校验' : task.compatible
          ? (canOpen ? '打开本地工作区' : '沿用上次的翻译设置') + ' · ' + task.done.toLocaleString() + ' 条已校验'
          : !task.sourceMatches ? '原文已变化 · 旧任务已校验 ' + task.done.toLocaleString() + ' 条'
          : canOpen ? '模型已变化，可查看并手动编辑原有译文。' : '模型已变化，请切回原模型后继续，或重新开始。'}
        {task.sourceMatches && <ReuseSavings reused={task.reused} total={task.total} />}
        {task.sourceMatches && task.recovery && <div><RecoveryCounts recovery={task.recovery} /></div>}
        {task.sourceMatches && (task.options.mode !== 'fast' || stage || otherFlags(task) || task.corrected) ? (
          <p className="text-xs">
            {stage && <span>{stage} · </span>}
            <span>{qualityCounts(task)}</span>
            {task.compatible && !task.installed && task.options.polish && task.stage !== 'complete' &&
              <span className="text-amber-800"> · 精校可能产生额外费用</span>}
          </p>
        ) : null}
      </div>
      <RepairButton task={task} open={repair} />
      <Button size="sm" variant="link" onClick={onDelete}>删除记录</Button>
    </div>
  )
}

export function Billing({ game, settings, preflight }: { game: Game, settings: Settings | null, preflight: Preflight }) {
  return (
    <div className="grid gap-1">
      <UsageLine usage={game.usage} />
      {preflight.forecast && !preflight.blocked
        ? <ForecastLine forecast={preflight.forecast} remaining={preflight.remaining} policy={settings?.policy} open={preflight.openForecast} />
        : preflight.estimate && <EstimateLine estimate={preflight.estimate} settings={settings} retry={preflight.retry} />}
      <p className="flex min-w-0 justify-center gap-2 text-[13px] text-muted-foreground">
        {!preflight.estimate && game.tokens != null && <span className="shrink-0">原文约 {game.tokens.toLocaleString()} Token</span>}
        {settings?.configured && <>
          <span className="truncate" title={settings.baseUrl}>AI 请求将发送至 {settings.baseUrl}</span>
          <span className="shrink-0" title="实际用量还包括上下文、提示词和输出。">可能计费，请先退出游戏</span>
        </>}
      </p>
    </div>
  )
}

function Suggestion({ term, original, onChange, reveal }: {
  term: Term, original: Term, onChange: (value: string) => void, reveal: boolean
}) {
  return (
    <div className="grid grid-cols-[1fr_2fr_1.2fr] items-center gap-2 px-5 py-2">
      <strong className="truncate font-medium" title={term.source}>{term.source}</strong>
      <div className="flex flex-wrap gap-1">
        {[...new Set([original.target, ...original.alternatives])].map(value =>
          <Button key={value} size="sm" variant={term.target === value ? 'link' : 'ghost'}
            className={cn('h-7 max-w-full gap-1 px-2 text-[13px]', term.target === value && 'bg-accent')}
            aria-pressed={term.target === value} onClick={() => onChange(value)}>
            {value === original.target && <Sparkles className="size-3" />}
            <span className="truncate" title={value}>{value}</span>
          </Button>)}
      </div>
      <Input aria-label={term.source + ' 的译名'} className="h-8" maxLength={256} placeholder="自定义译名"
        value={term.target} onChange={e => onChange(e.target.value)} />
      {reveal && term.note && <p className="col-span-full text-[13px] text-muted-foreground">{term.note}</p>}
    </div>
  )
}

export function QualityPanel({ options, recommended, cached, change, back, refresh }: QualityDraft & {
  change: (options: Options) => void, back: () => void, refresh: () => void
}) {
  const [reveal, setReveal] = useState(false)
  const [expanded, setExpanded] = useState(false)
  const more = options.terms.length - 5
  const characters = options.terms.filter(t => t.kind === 'character').length
  function setTerm(index: number, target: string) {
    change({ ...options, terms: options.terms.map((t, i) => i === index ? { ...t, target } : t) })
  }
  return (
    <section className="flex min-h-0 grow flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="icon" aria-label="返回模式选择" onClick={back}><ArrowLeft /></Button>
        <h2 className="text-lg font-semibold">质量 · 确认翻译偏好</h2>
        <span className="text-xs text-muted-foreground">{options.memorySource && cached == null ? '沿用历史偏好' : analysisSource(cached)}</span>
        <Button size="sm" variant="link" className="px-1" onClick={refresh}
          title="跳过本地分析缓存，可能产生费用。保留已修改的译名。">重新分析</Button>
        <Button className="ml-auto" variant="ghost" size="sm" aria-pressed={reveal} onClick={() => setReveal(!reveal)}>
          {reveal ? <EyeOff /> : <Eye />} {reveal ? '隐藏背景' : '显示背景'}
        </Button>
        <Button variant="outline" size="sm" disabled={!recommended.length}
          onClick={() => change({ ...options, terms: recommended })}><Check />采用全部推荐</Button>
      </div>
      <div className="flex min-h-32 grow flex-col overflow-hidden rounded-xl border bg-card shadow-card">
        <div className="grid grid-cols-[1fr_2fr_1.2fr] gap-2 border-b bg-muted px-5 py-2 text-[13px] text-muted-foreground">
          <span>原文</span>
          <span className="flex items-center gap-1">
            候选译名 · <Sparkles className="size-3.5" /> 推荐
            <span className="ml-auto mr-3">角色 {characters} · 术语 {options.terms.length - characters}</span>
          </span>
          <span>最终译名</span>
        </div>
        <div className="min-h-0 grow divide-y overflow-y-auto">
          {reveal && options.world && <p className="px-5 py-3 text-muted-foreground">{options.world}</p>}
          {(expanded ? options.terms : options.terms.slice(0, 5)).map((term, i) =>
            <Suggestion key={i} term={term} original={recommended[i]} reveal={reveal} onChange={v => setTerm(i, v)} />)}
          {!options.terms.length && <p className="p-5 text-muted-foreground">没有需要确认的译名，请选择翻译风格。</p>}
        </div>
        {more > 0 && (
          <Button variant="link" size="sm" className="rounded-none border-t" aria-expanded={expanded}
            onClick={() => setExpanded(!expanded)}>
            {expanded ? '收起' : '展开其余 ' + more + ' 个译名'}
            <ChevronDown className={expanded ? 'rotate-180' : undefined} />
          </Button>
        )}
      </div>
      <div className="flex items-center gap-2">
        <span className="mr-2 font-semibold">翻译风格</span>
        {styles.map(style =>
          <Button key={style} size="sm" className="transition-none" aria-pressed={options.style === style}
            variant={options.style === style ? 'default' : 'outline'} onClick={() => change({ ...options, style })}>
            {style}
          </Button>)}
      </div>
      <ReviewSettings options={options} update={fields => change({ ...options, ...fields })} />
    </section>
  )
}
