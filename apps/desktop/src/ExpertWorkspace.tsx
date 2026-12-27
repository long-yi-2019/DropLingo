import { useState } from 'react'
import { ArrowLeft, BookOpen, Bookmark, FileCheck2, Languages, ListChecks, LoaderCircle, Replace, Settings as Cog, SlidersHorizontal, Sparkles, X } from 'lucide-react'
import type { Bridge, Calibration, Game, Options, Progress, Settings, Task, Term, Translation } from './bridge'
import { TrialButton, TrialDialog, TrialResult } from './Calibration'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { ExpertRows } from './ExpertRows'
import { ExpertRules } from './ExpertRules'
import { ExpertMemory } from './ExpertMemory'
import { ReuseSavings, runClock, Speed, type Pace } from './UsageStats'
import { Glossary, Preferences, validateOptions } from './ExpertOptions'
import { AnalysisEstimate, analysisSource, Billing, savedOptions } from './Modes'
import { TaskControls } from './TaskControls'
import { LivePanel, useLive } from './Live'
import { ProgressPanel } from './Workspace'
import type { Preflight } from './Preflight'
import { actions, analyzeGame, describeError, formatIssues, qualityCounts, savedStage } from './workflow'
import { RecoveryCounts } from './Recovery'
import { cn } from './lib/utils'

const tabs = [
  { id: 'rows', name: '译文', icon: Languages },
  { id: 'checks', name: '质量检查', icon: ListChecks },
  { id: 'terms', name: '术语与角色', icon: BookOpen },
  { id: 'memory', name: '剧情记忆', icon: Bookmark },
  { id: 'rules', name: '翻译规则', icon: Replace },
  { id: 'preferences', name: '翻译配置', icon: SlidersHorizontal },
] as const

type Props = {
  api: Bridge
  game: Game
  settings: Settings
  preflight: Preflight
  task: Task
  onSettings: () => void
  onPublish: (result: Translation, pace?: Pace) => void
  onTask: (task: Task) => void
  onBack: () => void
}

type Operation = '翻译' | '重译选中条目' | '分析游戏' | '保存译文' | '保存配置' | '生成补丁' | '重建工作区'
type Notice = { text: string; error?: boolean }

export function ExpertWorkspace({ api, game, settings, task, preflight, onSettings, onPublish, onTask, onBack }: Props) {
  const live = useLive(api)
  const [tab, setTab] = useState<typeof tabs[number]['id']>('rows')
  const [draft, setDraft] = useState<Options>()
  const [suggestions, setSuggestions] = useState<{ world?: string; terms: Map<string, Term> }>()
  const [editing, setEditing] = useState(false)
  const [revision, setRevision] = useState(0)
  const [operation, setOperation] = useState<Operation>()
  const [pace, setPace] = useState<Pace>()
  const [progress, setProgress] = useState<Progress | null>(null)
  const [notice, setNotice] = useState<Notice>()
  const [confirm, setConfirm] = useState<'publish' | 'restart' | 'rebuild' | 'trial' | 'trialResult'>()
  const [trial, setTrial] = useState<Calibration>()
  const [stopError, setStopError] = useState('')
  const saved = savedOptions(task)
  const options = draft ?? saved
  const invalid = draft && validateOptions(draft)
  const editingRows = tab === 'rows' || tab === 'checks'
  const stage = savedStage(task)
  const translated = task.done === task.total && task.total > 0
  const pendingPolish = saved.polish && task.promptMatches && task.stage !== 'complete'
  const complete = translated && !pendingPolish && !(stage && task.compatible) && !task.calibration
  const blocked = editing || !!draft || !!operation
  const canRequest = settings.configured && task.compatible && !preflight.blocked
  // Analysis shares the quality-mode plan even after the expert raises their translation budget.
  const analysisProblem = game.compatibility?.estimates.quality?.problem
  const running = operation === '翻译'
  const canRestart = task.done > 0 && !complete && task.compatible
  const canTry = canRequest && !task.done && !game.installed && !saved.memorySource && saved.reuse && !task.calibration
  const update = (fields: Partial<Options>) => setDraft({ ...options, ...fields })

  function changeTask(next: Task) {
    onTask(next)
    setRevision(n => n + 1)
  }

  async function perform(label: Operation, work: () => Promise<void>) {
    if (operation) return false
    setConfirm(undefined)
    setOperation(label)
    setStopError('')
    setProgress(null)
    setNotice(undefined)
    try {
      await work()
      return true
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error)
      setNotice({
        text: label === '保存译文' || label === '保存配置' ? text : describeError(error),
        error: !/^已(暂停|取消)/.test(text),
      })
      return false
    } finally {
      setOperation(undefined)
    }
  }

  function analyze() {
    return perform('分析游戏', async () => {
      const analysis = await analyzeGame(api, !!suggestions, usage => onTask({ ...task, usage }))
      // The editor replaces a row on any edit. Only refresh untouched,
      // unsaved AI suggestions, respecting prior deletions and manual rows.
      const proposed = new Map(suggestions?.terms)
      const names = new Set(options.terms.map(t => t.source.trim()))
      const next = new Map(analysis.terms.map(t => [t.source.trim(), t]))
      const fresh = analysis.terms.filter(t => !names.has(t.source.trim()) && !proposed.has(t.source.trim()))
      for (const t of fresh) proposed.set(t.source.trim(), t)
      const retained = options.terms.map(t => {
        const source = t.source.trim()
        if (proposed.get(source) !== t) return t
        const replacement = next.get(source) ?? t
        proposed.set(source, replacement)
        return replacement
      })
      const terms = [...retained, ...fresh]
      const fillWorld = suggestions ? options.world === suggestions.world : !options.world
      const world = fillWorld ? analysis.world : options.world
      setSuggestions({ terms: proposed, world: fillWorld ? world : undefined })
      update({ world, terms })
      setTab('terms')
      setNotice({ text: analysisSource(analysis.cached) + '。新增 ' + fresh.length + ' 个建议，保留手动编辑。请确认后保存配置。' })
    })
  }

  function translate(resume: boolean, calibration?: Calibration) {
    setTrial(calibration)
    return perform('翻译', async () => {
      let listening = true
      const clock = runClock()
      setPace(undefined)
      try {
        const update = (p: Progress) => {
          if (listening) { setProgress(p); setPace(clock.measure(p)) }
        }
        const next = await live.run(update, saved, calibration ? true : resume, calibration)
        changeTask(next)
        if (calibration && next.calibration) {
          setConfirm('trialResult')
          return
        }
        setPace(clock.finish(next.done - (resume ? task.done : 0)))
        setNotice({ text: '批量翻译完成。请检查译文，确认后生成补丁。' })
      } catch (error) {
        const cached = (await api.tasks()).find(t => t.options.mode === 'expert')
        if (cached) changeTask(cached)
        throw error
      } finally {
        listening = false
      }
    })
  }

  function publish() {
    return perform('生成补丁', async () => onPublish(await api.publish(), pace))
  }

  function rebuild() {
    return perform('重建工作区', async () => {
      const options = { ...saved, memorySource: '', references: false,
        memoryNotes: task.sourceMatches ? saved.memoryNotes : [] }
      changeTask(await api.prepareExpert(options, false, true))
      setNotice({ text: '工作区已重建，可使用当前模型继续翻译。' })
    })
  }

  return (
    <main className="expert flex h-dvh flex-col">
      <div className="flex min-h-0 grow flex-col" inert={!!operation}>
        <header className="border-b bg-card">
          <div className="mx-auto flex h-16 max-w-[1680px] items-center gap-3 px-5">
            <Button size="icon" variant="ghost" aria-label="返回模式选择" disabled={blocked} onClick={onBack}>
              <ArrowLeft className="size-5" />
            </Button>
            <div className="min-w-0 flex-1">
              <h1 className="text-base font-semibold">专家工作区</h1>
              <p className="truncate text-xs text-muted-foreground" title={game.name}>{game.name}</p>
            </div>
            <nav aria-label="工作区视图" className="flex h-full items-stretch gap-3 lg:gap-5">
              {tabs.map(({ id, name, icon: Icon }) => (
                <button key={id} aria-pressed={tab === id} disabled={editing || (!!draft && (id === 'rows' || id === 'checks'))}
                  className={cn('flex items-center gap-1.5 border-b-2 border-transparent px-1 font-medium text-muted-foreground hover:text-primary disabled:opacity-50',
                    tab === id && 'border-primary text-primary')}
                  onClick={() => { setTab(id); setNotice(undefined) }}>
                  <Icon className="size-4 max-[950px]:hidden" />{name}
                </button>
              ))}
            </nav>
            <div className="flex min-w-0 flex-1 justify-end">
              <Button size="sm" className="max-w-full px-2" variant="ghost" disabled={blocked} onClick={onSettings}>
                <Cog /><span className="truncate">{settings.configured ? settings.model : '配置 API'}</span>
              </Button>
            </div>
          </div>
        </header>

        <div className="mx-auto flex min-h-0 w-full max-w-[1680px] grow flex-col gap-3 px-5 py-4">
          {notice && (
            <div role={notice.error ? 'alert' : 'status'} className={cn('flex items-center gap-3 rounded-lg bg-accent px-3 py-1.5 text-[13px] text-accent-foreground',
              notice.error && 'bg-red-50 text-destructive')}>
              <span className="max-h-12 grow overflow-auto">{notice.text}</span>
              <Button size="icon" variant="ghost" className="size-6" aria-label="关闭提示" onClick={() => setNotice(undefined)}><X /></Button>
            </div>
          )}

          <div className="grid min-h-0 grow grid-rows-[minmax(0,1fr)]">
            {editingRows ? (
              <ExpertRows key={tab} checks={tab === 'checks'} api={api} revision={revision} onDraft={setEditing}
                enabled={canRequest && !blocked}
                save={row => perform('保存译文', async () => {
                  changeTask(await api.editRow(row.id, row.target, row.locked))
                  setNotice({ text: '译文已通过校验并保存。' })
                })}
                retranslate={ids => preflight.request(() => perform('重译选中条目', async () => {
                  const next = await api.retranslate(ids, saved)
                  changeTask(next)
                  setNotice({ text: next.refused ? '重译请求结束。请在质量检查中核对剩余异常。' : '选中条目已重译，未更改已安装的补丁。' })
                }))} />
            ) : tab === 'terms' ? (
              <Glossary api={api} options={options} update={update} />
            ) : tab === 'memory' ? (
              <ExpertMemory key={revision} api={api} count={task.total} options={options}
                saved={saved.memoryNotes} update={update} />
            ) : tab === 'rules' ? (
              <ExpertRules api={api} rules={options.rules} update={rules => update({ rules })} />
            ) : <Preferences options={options} update={update} promptVersion={task.promptVersion} />}
          </div>

          <div className="flex items-center justify-between gap-3">
            {editingRows ? (
              <>
                <div className="min-w-0">
                  <p className="flex flex-wrap items-center gap-x-3 font-medium tabular-nums">
                    <span>{task.refused ? '已处理' : '已校验'} {task.done.toLocaleString()} / {task.total.toLocaleString()} 条</span>
                    <span className={cn('text-[13px] text-muted-foreground', task.flagged > 0 && 'text-amber-700')}>{qualityCounts(task)}</span>
                    <RecoveryCounts recovery={task.recovery} />
                    {!!task.refused && <span className="text-[13px] text-amber-800">{formatIssues(task) ? '待处理' : '模型拒译'} {task.refused.toLocaleString()} 条，可按状态筛选</span>}
                  </p>
                  <ReuseSavings reused={task.reused} total={task.total} />
                  {pace && !operation && notice?.text.startsWith('批量翻译完成') && <Speed pace={pace} final />}
                  <p className="mt-1 text-xs text-muted-foreground">
                    {editing ? '请保存译文或还原后继续。' :
                      !task.promptMatches ? '提示词模板已更新，可手动编辑，重建后再翻译。' :
                      !task.compatible ? '模型已变化，请切回原模型或重建工作区。' :
                      translated && pendingPolish ? (stage || '待精校') + ' · 继续翻译或在配置中关闭精校后发布。' :
                      stage ? stage + ' · 继续翻译以完成检查。' :
                      game.installed ? '生成补丁前请退出游戏，原补丁将被替换。' : '批量翻译只保存译文，生成补丁后才会安装。'}
                    {saved.polish && !complete && <span className="text-amber-800"> 精校可能产生额外费用。</span>}
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  {canTry && <TrialButton small disabled={blocked} open={() => setConfirm('trial')} />}
                  {canRestart && <Button variant="ghost" size="sm" disabled={blocked || !canRequest}
                    onClick={() => setConfirm('restart')}>全部重译</Button>}
                  {!task.compatible ? (
                    <Button variant="outline" disabled={blocked || !settings.configured} onClick={() => setConfirm('rebuild')}>重建工作区</Button>
                  ) : <Button variant={complete ? 'outline' : 'default'} disabled={blocked || !canRequest}
                    onClick={() => complete ? setConfirm('restart') : preflight.request(() => translate(true))}>
                    <Sparkles />{complete ? '全部重译' : canRestart ? '继续翻译' : '批量翻译'}
                  </Button>}
                  <Button variant={complete ? 'default' : 'outline'} disabled={!complete || blocked}
                    onClick={() => game.installed || task.flagged ? setConfirm('publish') : publish()}>
                    <FileCheck2 />生成补丁
                  </Button>
                </div>
              </>
            ) : (
              <>
                <Button variant="outline" disabled={!canRequest || !!analysisProblem} onClick={() => preflight.request(analyze)}>
                  <Sparkles />{suggestions ? '重新分析' : 'AI 分析游戏'}
                </Button>
                <div className="mr-auto text-[13px] text-muted-foreground">
                  {analysisProblem ? <span className="text-amber-800">AI 分析使用质量档默认配置，暂不可用。{analysisProblem}</span> :
                    suggestions ? '重新分析会跳过本地缓存，可能计费。' : <AnalysisEstimate game={game} />}
                  <p className={cn(invalid && 'text-destructive')}>
                    {!task.promptMatches ? '提示词模板已更新，重建工作区后可保存配置。' :
                      !task.compatible ? '模型已变化，切回原模型后可保存配置。' :
                      invalid || (draft ? '有尚未保存的配置。' : 'AI 分析会保留已填写的内容。')}
                  </p>
                </div>
                {draft && <Button variant="ghost" onClick={() => { setDraft(undefined); setSuggestions(undefined); setNotice(undefined) }}>放弃更改</Button>}
                <Button disabled={!task.compatible || !draft || !!invalid} onClick={() => perform('保存配置', async () => {
                  changeTask(await api.saveOptions(options))
                  setDraft(undefined)
                  setSuggestions(undefined)
                  setNotice({ text: '配置已保存在本地工作区。' })
                })}>保存配置</Button>
              </>
            )}
          </div>
          <Billing game={{ ...game, usage: task.usage ?? game.usage }} settings={settings} preflight={preflight} />
        </div>
      </div>

      {operation && (
        <div className="fixed inset-0 z-10 grid place-items-center bg-overlay">
          <div className={cn("grid max-h-[94dvh] gap-4 overflow-y-auto rounded-2xl bg-card p-5 shadow-dialog", running ? 'w-[min(980px,94vw)]' : 'w-[min(560px,90vw)]')} role={running ? 'region' : 'status'} aria-label={operation}>
            {running ? <>
              <ProgressPanel game={game} progress={progress} expert pace={pace} policy={settings.policy} calibration={trial}
                controls={<TaskControls api={api} progress={progress} canStop={actions({kind:'translating',game,progress}, true).cancel}
                  onError={error => setStopError(describeError(error))} />} />
              <LivePanel live={live} options={saved} progress={progress} />
            </> :
              <p className="flex items-center justify-center gap-2 py-5"><LoaderCircle className="size-5 animate-spin text-primary" />
                正在{operation}…</p>}
            {stopError && <p role="alert" className="text-destructive">{stopError}</p>}
            {!running && operation !== '保存配置' && operation !== '保存译文' && (
              <TaskControls api={api} canStop
                onError={error => setStopError(describeError(error))} />
            )}
          </div>
        </div>
      )}

      {confirm === 'trial' ? <TrialDialog settings={settings} warning={preflight.warning} dismiss={() => setConfirm(undefined)}
        start={limits => preflight.request(() => translate(true, limits), true)} />
        : confirm === 'trialResult' ? <TrialResult task={task} settings={settings}
          dismiss={() => setConfirm(undefined)} resume={() => translate(true)} />
        : confirm && (
        <Dialog title={confirm === 'publish' ? '确认生成补丁？' : confirm === 'rebuild' ? '重建专家工作区？' : '重新翻译全部未锁定条目？'}
          description={confirm === 'rebuild' && !task.sourceMatches
            ? '原文已变化，旧编号可能指向其他台词。重建会清除手动记忆和相似译文参考，保留本目录原文匹配的手改和锁定译文。已安装的补丁不受影响。'
            : confirm === 'rebuild' ? '将使用当前模型和模板重建本地任务，保留配置和锁定译文、手改译文，清除其他译文及相似译文参考。已安装的补丁不受影响。' :
            confirm === 'publish' ? (task.flagged ? '还有 ' + task.flagged + ' 条译文需要复查。' : '') +
            (task.refused ? '其中有 ' + task.refused.toLocaleString() + ' 条待处理，将保留原文或现有译文。' : '') +
            '请先退出游戏。' + (game.installed ? '成功后将替换已安装的补丁。' : '将在游戏中安装新补丁。') :
            '保留已锁定的译文，其他条目将跳过本地缓存重新翻译。此操作会覆盖工作区中未锁定的译文，并可能产生费用。'}
          onDismiss={() => setConfirm(undefined)}>
          {confirm === 'restart' && preflight.warning}
          <div className="mt-6 flex justify-end gap-2">
            <Button variant="outline" onClick={() => setConfirm(undefined)}>取消</Button>
            <Button onClick={() => confirm === 'publish' ? publish() : confirm === 'rebuild' ? rebuild() : preflight.request(() => translate(false), true)}>
              {confirm === 'publish' ? '确认生成补丁' : confirm === 'rebuild' ? '确认重建' : '确认全部重译'}
            </Button>
          </div>
        </Dialog>
      )}
    </main>
  )
}
