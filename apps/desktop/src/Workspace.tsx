import {
  ArrowRight, Box, Check, CheckCheck, ChevronRight, CircleCheck, CircleHelp,
  Cpu, File, FolderOpen, Gamepad2, Globe2, LoaderCircle, PackageOpen, Settings as Cog, X,
} from 'lucide-react'
import { useState, type ReactNode } from 'react'
import type { Calibration, Game, PackageMetadata, Policy, Progress, ScanProgress, Settings, Task } from './bridge'
import { LiveForecast } from './Forecast'
import { GameTools, type GamePanel } from './GameTools'
import { chineseLabels, ChineseSummary } from './NativeChinese'
import { RepairButton } from './Repairs'
import { Cooldown, RecoveryCounts } from './Recovery'
import { checkStage, formatIssues, otherFlags, qualityCounts, qualityStages } from './workflow'
import { version } from '../package.json'
import { Speed, UsageStats, type Pace } from './UsageStats'
import { Button } from './components/ui/button'
import { cn } from './lib/utils'
import mark from '../src-tauri/icons/mark.svg'
import folder from './game-folder.svg'

type SetupProps = {
  settings: Settings | null
  disabled: boolean
  onSettings: () => void
}

export function Header({ settings, disabled, onSettings }: SetupProps) {
  const configured = settings?.configured
  return (
    <header className="border-b border-border/80 bg-card">
      <div className="page flex h-[72px] items-center justify-between">
        <h1 className="flex items-center gap-2.5 text-[22px] font-bold tracking-[-.7px]">
          <img src={mark} width={37} height={37} alt="" draggable={false} />
          DropLingo
        </h1>
        <div className="flex items-center gap-4">
          <span className="flex items-center gap-2 text-[13px] text-muted-foreground">
            <span className={cn('size-2 rounded-full bg-slate-400', configured && 'bg-emerald-500')} />
            {configured ? 'API 已配置' : 'API 未配置'}
          </span>
          <span className="h-4 border-l" />
          <Button variant="ghost" size="sm" className="-mr-2 px-2 text-foreground"
            disabled={disabled} onClick={onSettings}>
            <Cog className="size-[17px]" /> 设置
          </Button>
        </div>
      </div>
    </header>
  )
}

export function DropArea({ over, choose, pending, clear }: {
  over: boolean, choose: (directory: boolean | null) => void, pending?: PackageMetadata, clear: () => void
}) {
  return (
    <section data-dragging={over}
      className="drop-area flex min-h-60 grow flex-col items-center justify-center rounded-2xl py-5">
      <img className="mb-2 h-[90px]" alt="" src={folder} draggable={false} />
      <h2 className="text-[22px] font-semibold tracking-wide">{over ? '松开以导入' : pending ? '选择要安装补丁的游戏' : '拖入游戏或汉化补丁'}</h2>
      {pending ? (
        <div className="mt-2 flex max-w-[90%] items-center gap-2 rounded-lg border bg-card pl-3">
          <PackageOpen className="size-4 text-primary" />
          <span className="truncate" title={pending.gameName + ' · ' + (pending.author || '未署名')}>
            {pending.gameName} · 游戏 {pending.gameVersion || '版本未知'} · 补丁 {pending.patchVersion} · {pending.author || '未署名'}
          </span>
          <Button variant="ghost" size="sm" aria-label="移除补丁包" onClick={clear}><X /></Button>
        </div>
      ) : <p className="mt-1.5 text-muted-foreground">选择 Ren’Py 游戏 EXE 或文件夹。本机扫描、安装 .dlpatch 补丁均无需 API。</p>}
      <div className="mt-5 flex flex-wrap justify-center gap-3">
        <Button variant="outline" onClick={() => choose(false)}>
          <File className="text-primary" />选择游戏
        </Button>
        <Button variant="outline" onClick={() => choose(true)}>
          <FolderOpen className="text-primary" />选择文件夹
        </Button>
        {!pending && <Button variant="outline" onClick={() => choose(null)}>
          <PackageOpen className="text-primary" />导入补丁
        </Button>}
      </div>
    </section>
  )
}

export function ModelSummary({ settings, disabled, onSettings, compact, inline }: SetupProps & { compact: boolean, inline?: boolean }) {
  if (inline) return (
    <section aria-label="汉化设置" className="model-summary flex h-12 shrink-0 items-center gap-2.5 rounded-xl border bg-card px-4 text-[13px] shadow-card">
      <Cpu className="size-4 text-muted-foreground" />
      <span className="min-w-0 truncate font-medium" title={settings?.model}>{settings?.model || '尚未设置'}</span>
      <Button size="sm" variant="link" className="gap-0.5 px-1.5" onClick={onSettings} disabled={disabled}>
        {settings?.configured ? '更换' : '设置模型'}<ChevronRight />
      </Button>
      <span className="ml-auto flex shrink-0 items-center gap-2 text-muted-foreground">
        <Globe2 className="size-4" />英语 / 日语<ArrowRight className="size-4" />简体中文
      </span>
    </section>
  )
  const row = cn('flex items-center gap-3', compact ? 'h-10' : 'h-[54px]')
  return (
    <section aria-label="汉化设置" className="divide-y rounded-xl border bg-card px-5 shadow-card">
      <div className={row}>
        <Cpu className="size-[18px] text-muted-foreground" />
        <span className="w-20 shrink-0 text-muted-foreground">翻译模型</span>
        <span className="min-w-0 truncate font-medium" title={settings?.model}>
          {settings?.model || '尚未设置'}
        </span>
        <Button variant="link" size="sm" className="-mr-2 ml-auto gap-1 px-2"
          onClick={onSettings} disabled={disabled}>
          {settings?.configured ? '更换' : '设置模型'}<ChevronRight />
        </Button>
      </div>
      <div className={row}>
        <Globe2 className="size-[18px] text-muted-foreground" />
        <span className="w-20 text-muted-foreground">翻译语言</span>
        <span>英语 / 日语</span><ArrowRight className="size-4 text-muted-foreground" /><span>简体中文</span>
      </div>
    </section>
  )
}

function Warnings({ warnings }: Pick<Game, 'warnings'>) {
  if (!warnings.length) return null
  return (
    <div className="game-warnings mt-3 rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900">
      <div className="max-h-10 overflow-y-auto">
        {warnings.map((warning, i) => <p key={i}>{warning}</p>)}
      </div>
    </div>
  )
}

export function GameCard({ game, remove, open, children }: {
  game: Game, remove: () => void, open: (panel: GamePanel) => void, children?: ReactNode
}) {
  const native = game.compatibility?.nativeChinese
  const summary = [
    game.archives ? game.archives.toLocaleString() + ' 个 RPA 归档' : '',
    game.compiled ? game.compiled.toLocaleString() + ' 个编译脚本' : '',
  ].filter(Boolean).join(' · ')
  return (
    <section className="game-card flex grow flex-col justify-center rounded-2xl border bg-card px-5 py-4 shadow-card">
      <div className="flex items-center gap-4">
        <div className="grid size-12 shrink-0 place-items-center rounded-xl bg-accent text-primary">
          <Gamepad2 className="size-7" />
        </div>
        <div className="min-w-0 grow">
          <h2 className="truncate text-xl font-semibold" title={game.name}>{game.name}</h2>
          <p className="truncate text-[13px] text-muted-foreground" title={game.path} dir="ltr">{game.path}</p>
        </div>
        <GameTools game={game} open={open} />
        <Button variant="ghost" size="sm" className="-mr-2 px-1" onClick={remove} aria-label="移除" title="移除游戏">
          <X />
        </Button>
      </div>
      <dl className="mt-3 flex flex-wrap justify-between gap-x-3 gap-y-1 border-t pt-3 text-[13px]">
        <div className="flex gap-2"><dt className="text-muted-foreground">Ren’Py</dt>
          <dd>{summary || '游戏脚本'}</dd></div>
        <div className="flex gap-2"><dt className="text-muted-foreground">{native && native.status !== 'none' ? '可译原文' : '待翻译文本'}</dt><dd className="font-semibold">{game.count.toLocaleString()} 条</dd></div>
        {native?.status === 'none' && <div><dt className="sr-only">游戏原有中文</dt><dd>{chineseLabels.none}</dd></div>}
        <div className="flex gap-2">
          <dt className="text-muted-foreground">DropLingo 补丁</dt>
          <dd className={cn('font-semibold', game.installed && 'text-emerald-700')}>
            {game.installed ? '已安装' : '未安装'}
          </dd>
        </div>
      </dl>
      {children || (native && native.status !== 'none' && <ChineseSummary info={native} installed={game.installed} />)}
      <Warnings warnings={game.warnings} />
    </section>
  )
}

function Meter({ label, caption, progress }: { label: string, caption: string, progress: Pick<Progress, 'done' | 'total'> | null }) {
  const percent = progress && progress.total > 0 ? Math.floor(progress.done * 100 / progress.total) : undefined
  return (
    <>
      <div className="meter-caption mt-7 flex justify-between text-muted-foreground tabular-nums">
        <span>{caption}</span>
        {percent !== undefined && <strong className="text-base text-primary">{percent}%</strong>}
      </div>
      <div role="progressbar" aria-label={label} aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}
        className="mt-2 h-2.5 overflow-hidden rounded-full bg-muted">
        <div className={cn('h-full rounded-full bg-primary transition-all', percent === undefined && 'animate-pulse bg-primary/25')}
          style={{ width: percent === undefined ? '100%' : percent + '%' }} />
      </div>
    </>
  )
}

function Steps({ labels, current }: { labels: string[], current: number }) {
  return (
    <ol className="mt-7 grid gap-3">
      {labels.map((label, i) => (
        <li key={label} aria-current={i === current ? 'step' : undefined}
          className={cn('flex items-center gap-3 text-muted-foreground', i === current && 'font-semibold text-primary')}>
          {i < current ? <CircleCheck className="size-4 text-emerald-600" /> :
            <span className={cn('size-4 rounded-full border-2', i === current && 'border-4 border-primary')} />}
          {label}
        </li>
      ))}
    </ol>
  )
}

const stages = { archives: '读取归档', scripts: '解析脚本', extract: '提取文本' }

export function ScanPanel({ progress }: { progress: ScanProgress | null }) {
  const stage = progress?.stage
  const caption = progress?.total
    ? `已处理 ${progress.done.toLocaleString()} / ${progress.total.toLocaleString()} 个${stage === 'archives' ? '归档' : '脚本'}`
    : '正在检查游戏文件…'
  return (
    <section className="flex grow flex-col justify-center rounded-2xl border bg-card p-8 shadow-card">
      <div className="flex items-center gap-3">
        <LoaderCircle className="size-6 animate-spin text-primary" />
        <h2 className="text-xl font-semibold">正在分析游戏资源</h2>
      </div>
      <Meter key={stage} label={stage ? stages[stage] : '扫描游戏'} caption={caption} progress={progress} />
      <Steps labels={Object.values(stages)} current={stage ? Object.keys(stages).indexOf(stage) : -1} />
      <p className="mt-6 text-[13px] text-muted-foreground">只在本机扫描，不调用模型，也不会启动游戏。</p>
    </section>
  )
}

export function ProgressPanel({ game, progress, expert, pace, policy, calibration }: {
  game: Game, progress: Progress | null, expert?: boolean, pace?: Pace, policy?: Policy, calibration?: Calibration
}) {
  const [started] = useState(() => performance.now())
  const { done, total } = progress ?? { done: 0, total: game.count }
  const stage = progress?.stage
  const retrying = stage === 'repairing' && done < total
  const check = retrying ? undefined : checkStage(stage)
  const checking = progress?.checking || stage === 'checking'
  const writing = stage === 'publishing' || (!stage && done === total)
  const cooling = stage === 'cooldown'
  const recovery = progress?.recovery
  const title = cooling ? '服务异常，已暂停发送' : retrying ? '正在自动修复异常译文' :
    calibration ? '正在试译并估算' : check ? '正在进行 ' + check : checking
    ? (done === total ? '安装前正在复查游戏文件' : '翻译前正在复查游戏文件')
    : writing ? '正在安装补丁' : '正在汉化 ' + game.name
  const meter = check && progress?.pipelineTotal ? { done: progress.pipelineDone ?? 0, total: progress.pipelineTotal } : { done, total }
  const verified = (recovery?.queued || recovery?.unresolved ? '已处理 ' : '已校验 ') + done.toLocaleString() + ' / ' + total.toLocaleString() + ' 条'
  const caption = calibration ? '全篇' + verified
    : check && progress?.pipelineTotal ? '本阶段 ' + meter.done.toLocaleString() + ' / ' + meter.total.toLocaleString() : verified
  const steps = ['扫描游戏', '提取文本', 'AI 翻译与校验', expert || calibration ? '保存至工作区' : '生成并安装补丁']
  if (check && stage !== 'review') steps.splice(3, 0, check)
  return (
    <section className="progress-panel flex grow flex-col justify-center rounded-2xl border bg-card p-8 shadow-card">
      <div className="flex items-center gap-3">
        <LoaderCircle className="size-6 animate-spin text-primary" />
        <h2 className="truncate text-xl font-semibold">{title}</h2>
      </div>
      <Meter key={stage} label="汉化进度" caption={caption} progress={calibration ? { done, total } : meter} />
      {!calibration && progress && (check || progress.corrected || progress.flagged) ? (
        <div className="mt-2 flex justify-between text-[13px] text-muted-foreground tabular-nums">
          {caption !== verified && <span>{verified}</span>}
          <span>{qualityCounts(progress)}</span>
        </div>
      ) : null}
      {recovery && !checking && !writing && <div className="mt-2"><RecoveryCounts recovery={recovery} live /></div>}
      {cooling ? <Cooldown key={recovery?.waitSeconds} seconds={recovery?.waitSeconds ?? 0} /> :
        progress?.forecast ? <LiveForecast forecast={progress.forecast} policy={policy} usage={progress.usage} started={started} /> : <Speed pace={pace} />}
      <UsageStats usage={progress?.usage} reused={progress?.reused} total={total} />
      <Steps labels={steps} current={writing || steps.length > 4 ? 3 : 2} />
      <p className="mt-5 text-[13px] text-muted-foreground">{calibration
        ? '试译上限 ' + calibration.batches + ' 批 · ' + calibration.requests + ' 次请求 · ' + calibration.tokens.toLocaleString() + ' Token。估算覆盖剩余全篇。'
        : '每批校验通过后自动保存。暂停或取消后可继续，已发请求仍可能计费。'}</p>
      <details className="mt-5 text-[13px] text-muted-foreground">
        <summary>查看详细信息</summary>
        <p className="mt-2">进度按当前阶段计算。翻译后的检查、精校和生成补丁可能需要额外时间，请保持游戏关闭。</p>
      </details>
    </section>
  )
}

export function SuccessPanel({ game, task, pace, open, repair }: {
  game: Game, task: Task, pace?: Pace, open: (panel: GamePanel) => void, repair: () => void
}) {
  const stages = qualityStages(task)
  const remaining = otherFlags(task)
  const refusals = (task.refused ?? 0) - formatIssues(task)
  const prefix = remaining + ' 条建议复查，'
  const warnings = game.warnings
    .filter(w => !task.refused || !w.startsWith(task.refused + ' 条模型拒译'))
    .map(w => w.startsWith(prefix) ? w.slice(prefix.length) : w)
  return (
    <section className="success-panel flex grow flex-col items-center justify-center rounded-2xl border bg-card p-7 text-center shadow-card">
      <span className="mb-5 grid size-[68px] place-items-center rounded-full bg-emerald-50 text-emerald-600">
        <Check className="size-9" />
      </span>
      <h2 className="text-2xl font-semibold">{task.refused ? '补丁已安装，部分条目待处理' : '汉化完成'}</h2>
      <p className="mt-3 max-w-full truncate text-base">{game.name}</p>
      <div className="mt-4 flex gap-6 text-muted-foreground">
        <span className="flex items-center gap-2"><CheckCheck className="size-4" />{task.refused ? '已处理' : '已翻译'} {game.count.toLocaleString()} 条</span>
        <span className="flex items-center gap-2"><Box className="size-4" />补丁已安装</span>
      </div>
      <RecoveryCounts recovery={task.recovery} className="mt-3" />
      {task.refused ? <div className="mt-3 flex flex-wrap items-center justify-center gap-3 text-[13px] text-amber-800">
        {refusals > 0 && <span>模型拒译 {refusals.toLocaleString()} 条，已保留原文或草稿。</span>}
        {task.options.mode === 'expert' ? '可在专家工作区筛选。' : <RepairButton task={task} open={repair} />}
      </div> : <p className="mt-6 text-muted-foreground">从原来的 EXE 启动游戏，使用游戏的原始语言。</p>}
      <div className="mt-3"><GameTools game={game} open={open} /></div>
      {(task.options.mode !== 'fast' || remaining || task.corrected) ? (
        <p className="mt-3 flex flex-wrap justify-center gap-x-4 text-[13px] text-muted-foreground">
          {stages && <span>{stages}</span>}
          <span className={cn(remaining > 0 && 'text-amber-800')}>{qualityCounts(task)}</span>
        </p>
      ) : null}
      <Speed pace={pace} final />
      <UsageStats usage={task.usage ?? game.usage} reused={task.reused} total={task.total} />
      <Warnings warnings={warnings} />
    </section>
  )
}

export function Footer({ onHelp, busy, privacy }: { onHelp: () => void, busy: boolean, privacy?: boolean }) {
  return (
    <footer className="page flex h-12 items-center justify-between text-[13px] text-muted-foreground">
      <span>v{version}</span>
      {privacy && <span className="text-xs">任务原文、译文和术语保存在本机，删除记录不会卸载补丁。</span>}
      <Button className="-mr-2 gap-1.5 px-2 text-[13px]" onClick={onHelp} disabled={busy} variant="ghost" size="sm">
        <CircleHelp />使用帮助
      </Button>
    </footer>
  )
}
