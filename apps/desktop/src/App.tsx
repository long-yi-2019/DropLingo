import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { CircleAlert, FolderOpen, LoaderCircle, NotebookPen, Play, Settings as Cog, Sparkles, X } from 'lucide-react'
import type { Bridge, Calibration, Game, Mode, PackageMetadata, Progress, Settings, Task } from './bridge'
import { TrialButton, TrialDialog, TrialResult } from './Calibration'
import { ForecastDetails, useForecast } from './Forecast'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { SettingsSheet } from './SettingsSheet'
import { FontSheet } from './FontSheet'
import { CompatibilitySheet, type GamePanel } from './GameTools'
import { ChineseOffer } from './NativeChinese'
import { usePreflight } from './Preflight'
import { PatchManager, UninstallDialog } from './PatchManager'
import { InstallPackage } from './InstallPackage'
import { RepairDialog } from './Repairs'
import { ExpertWorkspace } from './ExpertWorkspace'
import { AnalysisEstimate, Billing, initialOptions, ModePicker, qualityDraft, QualityPanel, savedOptions, TaskSummary, type QualityDraft } from './Modes'
import { MemoryChoice, UpdateDialog, useTranslationMemory } from './TranslationMemory'
import { TaskControls } from './TaskControls'
import { runClock, type Pace } from './UsageStats'
import { LivePanel, RunPreferences, useLive } from './Live'
import { Studio } from './Studio'
import { useLibrary, type LibraryApi } from './library'
import { DropArea, GameCard, ModelSummary, ProgressPanel, ScanPanel, SuccessPanel } from './Workspace'
import { actions, analyzeGame, describeError, errorSettings, initialMode, type View } from './workflow'

import { IntegritySheet } from './Integrity'
const defaults: Settings = { model: '', baseUrl: '', rememberKey: false, configured: false, hasKey: false }
type Panel = 'settings' | 'budget' | 'help' | 'uninstall' | 'replace' | 'delete' | 'restart' | 'update' | 'repairs'
  | 'trial' | 'trialResult' | 'forecast' | GamePanel | { install: string } | null
type Notice = { message: string, error?: boolean, retryPath?: string, previousPath?: string, settings?: 'settings' | 'budget' }

export default function App({ api, library }: { api: Bridge, library?: LibraryApi }) {
  const [settings, setSettings] = useState<Settings | null>(null)
  const [view, setView] = useState<View>({ kind: 'empty' })
  const [panel, setPanel] = useState<Panel>(null)
  const [notice, setNotice] = useState<Notice>()
  const [over, setOver] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const [pace, setPace] = useState<Pace>()
  const [reuse, setReuse] = useState(true)
  // Keep the fallback provisional if the initial task read failed.
  const live = useLive(api)
  const [fastStyle, setFastStyle] = useState<string>()
  const [selectedMode, setMode] = useState<Mode>()
  const mode = selectedMode ?? 'fast'
  const [quality, setQuality] = useState<QualityDraft>()
  const [expert, setExpert] = useState<Task>()
  const [operation, setOperation] = useState<'分析游戏' | '打开工作区' | '更新记录' | '读取补丁' | '隔离检查菜单和开场'>()
  const [pending, setPending] = useState<{ path: string, metadata: PackageMetadata }>()
  const [translateAnyway, setTranslateAnyway] = useState(false)
  const selectedPath = useRef('')
  const importing = useRef(false)
  const game = 'game' in view ? view.game : null
  const retryPath = notice?.retryPath
  const suggestion = notice?.settings
  const controls = actions(view, settings?.configured ?? false)
  const busy = controls.busy || !!operation
  const tasks = game?.tasks ?? []
  const task = tasks.find(t => t.options.mode === mode)
  const resume = !!task?.compatible && !task.installed && !quality
  // Returning players keep their task and patch controls. Entering the translation
  // workflow is separate from consenting to a model request.
  const native = game?.compatibility?.nativeChinese
  const offer = view.kind === 'ready' && !operation && !translateAnyway && !quality && !expert &&
    native?.status === 'likely' && !view.game.installed && !tasks.length && !view.game.tasksUnavailable &&
    view.game.count > 0 && view.game.compatibility?.level !== 'blocked'
  const memory = useTranslationMemory(api, view.kind === 'ready' && !expert && !offer ? game : null, mode, task)
  const defaultsForMode = quality?.options ?? memory.options
  const next = mode === 'fast' && fastStyle && !defaultsForMode.memorySource
    ? { ...defaultsForMode, style: fastStyle } : defaultsForMode
  const updating = !resume && (!!next.memorySource || !next.reuse)
  const canOpen = mode === 'expert' && task?.sourceMatches && !updating
  const analyze = mode === 'quality' && !quality && !resume
  const comparing = !quality && memory.blocked
  const estimateOptions = expert ? savedOptions(expert) : resume ? savedOptions(task) : next
  const includeAnalysis = analyze && !next.memorySource
  const forecast = useForecast(api, !busy && !comparing && !offer ? game : null, settings,
    estimateOptions, !!expert || resume, includeAnalysis)
  const remaining = !!expert || resume || !!quality
  const preflight = usePreflight(game?.compatibility, mode, settings,
    (expert?.options.budget ?? task?.options.budget ?? 0) > initialOptions('expert').budget,
    forecast, remaining, () => setPanel('forecast'))

  const shelf = useLibrary(library, view, path => {
    if (!importing.current && view.kind === 'empty' && !panel && !pending && !notice) void choose(path)
  })

  function report(error: unknown, path?: string, hint = '', previousPath?: string) {
    const message = describeError(error, path ? 'scan' : 'general')
    const cancelled = /^已(取消|暂停)/.test(message)
    const separator = hint && !/[。！？.!?]$/.test(message) ? '。' : ''
    setNotice({ message: message + separator + hint, error: !cancelled, retryPath: cancelled ? undefined : path, previousPath,
      settings: path || cancelled ? undefined : errorSettings(message) })
  }

  async function scan(path: string, completed?: string, previousPath: string | null = null) {
    let listening = true
    preflight.reset()
    live.reset()
    setFastStyle(undefined)
    // A rescan can also start from the quality panel after uninstall.
    // A stale draft would block both the picker and drag-and-drop on failure.
    setQuality(undefined)
    setTranslateAnyway(false)
    try {
      setNotice(undefined)
      setPanel(null)
      setCancelling(false)
      setView({ kind: 'scanning', progress: null })
      const scanned = await api.scan(path, progress => {
        if (listening) setView({ kind: 'scanning', progress })
      })
      if (!completed) setMode(scanned.tasksUnavailable ? undefined : initialMode(scanned))
      // Keep the explicitly selected EXE across rescans.
      selectedPath.current = path
      shelf.scanned(scanned, previousPath)
      setView({ kind: 'ready', game: scanned })
      if (completed) setNotice({ message: completed })
      else if (pending) {
        setPanel({ install: pending.path })
        setPending(undefined)
      }
    } catch (error) {
      setView({ kind: 'empty' })
      if (completed) setNotice({ message: completed + ' 刷新失败。' + describeError(error, 'scan'), error: true, retryPath: path })
      else report(error, path, '', previousPath ?? undefined)
    } finally {
      listening = false
    }
  }

  async function choose(source: string | boolean | null, previousPath?: string) {
    shelf.interact()
    if (busy || panel || preflight.dialog || importing.current || expert || quality) return
    importing.current = true
    setOver(false)
    try {
      const path = typeof source === 'string' ? source : source === null ? await api.choosePatch() : await api.chooseGame(source)
      if (!path) return
      if (typeof source === 'string' && /\.zip$/i.test(path)) {
        setNotice({ error: true, message: '请先解压 ZIP。独立补丁按包内说明安装，DropLingo 可直接导入 .dlpatch 文件。' })
        return
      }
      if (typeof source === 'boolean' || (source !== null && !/\.dlpatch$/i.test(path))) return await scan(path, undefined, previousPath)
      setNotice(undefined)
      if (game) setPanel({ install: path })
      else {
        setPending(undefined)
        setOperation('读取补丁')
        setPending({ path, metadata: await api.inspectPackage(path) })
      }
    } catch (error) {
      setNotice({ message: describeError(error, 'local'), error: true })
    } finally {
      setOperation(undefined)
      importing.current = false
    }
  }

  const onDrop = useEffectEvent((path: string) => {
    if (!document.querySelector('[role="dialog"]')) void choose(path)
  })
  const onHover = useEffectEvent((hover: boolean) => setOver(hover && !controls.busy && !panel && !preflight.dialog))
  useEffect(() => {
    let disposed = false
    let disconnect: (() => void) | undefined
    api.getSettings().then(
      saved => { if (!disposed) setSettings(saved) },
      error => { if (!disposed) { setSettings(defaults); report(error) } },
    )
    async function subscribe() {
      try {
        const stop = await api.onDrop(
          path => { if (!disposed) onDrop(path) },
          hover => { if (!disposed) onHover(hover) },
        )
        if (disposed) stop()
        else disconnect = stop
      } catch {
        if (!disposed) setNotice({ message: '拖放不可用，请使用选择按钮。', error: true })
      }
    }
    void subscribe()
    return () => { disposed = true; disconnect?.() }
  }, [api])

  async function refresh(target: Game, onError: (error: unknown) => void = report) {
    try {
      const loaded = await api.tasks()
      const usage = loaded[0]?.usage ?? await api.getUsage().catch(() => target.usage)
      const updated = { ...target, tasks: loaded, usage, tasksUnavailable: false,
        warnings: target.warnings.filter(text => !text.startsWith('无法读取本地任务。')) }
      setMode(selected => selected ?? initialMode(updated))
      setView({ kind: 'ready', game: updated })
      if (expert) setExpert(updated.tasks.find(t => t.options.mode === 'expert'))
      return updated
    } catch (error) {
      setView({ kind: 'ready', game: { ...target, tasksUnavailable: true } })
      setExpert(undefined)
      setQuality(undefined)
      onError(error)
    }
  }

  async function retryTasks(target: Game) {
    setOperation('更新记录')
    setNotice(undefined)
    await refresh(target)
    setOperation(undefined)
  }

  async function prepare(target: Game, replace = false) {
    setPanel(null)
    setNotice(undefined)
    try {
      if (mode === 'expert') {
        setOperation('打开工作区')
        const opened = replace ? await api.prepareExpert(next, false, true)
          : await api.prepareExpert(canOpen ? savedOptions(task) : next, !!canOpen)
        setExpert(opened)
        setView({ kind: 'ready', game: { ...target, tasks: [...tasks.filter(t => t.options.mode !== mode), opened] } })
      } else if (next.memorySource && !quality) {
        // Historical selections, like edited suggestions, must survive a fresh analysis.
        setQuality({ options: next, recommended: next.terms.map(t => ({ ...t })) })
      } else {
        setOperation('分析游戏')
        const result = await analyzeGame(api, !!quality, usage => setView({ kind: 'ready', game: { ...target, usage } }))
        setQuality(qualityDraft(result, quality ?? { options: next, recommended: [] }))
      }
    } catch (error) {
      report(error)
    } finally {
      setOperation(undefined)
    }
  }

  async function finish(target: Game, result: Task) {
    setOperation('隔离检查菜单和开场')
    setView({ kind: 'ready', game: target })
    setCancelling(false)
    let integrity
    try {
      integrity = await api.inspectIntegrity(result.options.mode)
    } catch (error) {
      setNotice({ message: '补丁已安装，显示检查未完成。' + describeError(error, 'general') })
    } finally {
      setOperation(undefined)
      setCancelling(false)
    }
    setView({ kind: 'done', task: result, game: { ...target, integrity } })
  }

  async function translate(target: Game, calibration?: Calibration) {
    setPanel(null)
    setNotice(undefined)
    const options = resume ? savedOptions(task) : target.installed && !updating ? { ...next, reuse } : next
    const clock = runClock()
    setPace(undefined)
    let listening = true
    setView({ kind: 'translating', game: target, progress: null, calibration })
    try {
      const update = (progress: Progress) => {
        if (!listening) return
        setPace(clock.measure(progress))
        setView(current => current.kind === 'translating' ? { ...current, progress } : current)
      }
      const result = await live.run(update, options, calibration ? false : resume, calibration)
      if (calibration && result.calibration) {
        setQuality(undefined)
        setView({ kind: 'ready', game: { ...target, usage: result.usage ?? target.usage,
          tasks: [...tasks.filter(t => t.options.mode !== mode), result] } })
        setPanel('trialResult')
        return
      }
      if (!result.installed) throw new Error('本次译文已保存，尚未安装补丁。')
      setQuality(undefined)
      setPace(clock.finish(result.done - (resume ? task.done : 0)))
      listening = false
      await finish({ ...target, usage: result.usage, installed: true, count: result.total, warnings: result.warnings ?? target.warnings,
        tasks: [...tasks.filter(t => t.options.mode !== mode), result] }, result)
    } catch (error) {
      listening = false
      const updated = await refresh(target, readError => {
        const reason = readError instanceof Error ? readError.message : String(readError)
        report(error, undefined, ` 本地进度读取失败（${reason}）。`)
      })
      if (!updated) return
      const saved = updated.tasks.find(t => t.options.mode === mode && !t.installed && t.compatible)
      if (saved) setQuality(undefined)
      const retry = saved && /网络|超时|无法连接|服务异常|限流|429/.test(String(error))
      report(error, undefined, retry ? ' 服务恢复后点“继续汉化”，沿用已保存的进度。' : '')
    } finally {
      listening = false
    }
  }

  async function clear(target: Game) {
    setPanel(null)
    setOperation('更新记录')
    try {
      await api.clearTask(mode)
      setView({ kind: 'ready', game: { ...target, tasks: tasks.filter(t => t.options.mode !== mode) } })
      setNotice(undefined)
    } catch (error) { report(error) }
    finally { setOperation(undefined) }
  }

  async function cancel() {
    setCancelling(true)
    try { await api.cancel() }
    catch (error) { setCancelling(false); report(error) }
  }

  async function uninstall(target: Game) {
    setPanel(null)
    setNotice(undefined)
    setView({ kind: 'removing', game: target })
    try {
      await api.uninstall()
      setNotice({ message: '汉化补丁已卸载。' })
      if (target.compatibility && target.count) await scan(selectedPath.current, '汉化补丁已卸载。')
      else if (target.count) await refresh({ ...target, installed: false })
      else setView({ kind: 'empty' })
    } catch (error) {
      report(error)
      setView({ kind: 'ready', game: target })
    }
  }

  function reset() {
    setQuality(undefined)
    setExpert(undefined)
    setView({ kind: 'empty' })
    setNotice(undefined)
  }

  function primary() {
    if (!game || controls.disabled || game.tasksUnavailable || comparing) return
    if (view.kind === 'done') {
      setNotice(undefined)
      void api.openFolder().catch(report)
    } else if (mode === 'expert') {
      if (updating) setPanel('update')
      else if (task && !canOpen) setPanel('restart')
      else void prepare(game)
    } else if (!settings?.configured) setPanel('settings')
    else if (analyze && next.memorySource) void prepare(game)
    else if (analyze) preflight.request(() => prepare(game))
    else if (updating) setPanel('update')
    else if (game.installed) { setReuse(true); setPanel('replace') }
    else if (task && !resume && !task.installed) setPanel('restart')
    else preflight.request(() => translate(game))
  }

  const setup = { settings, disabled: busy || !settings, onSettings: () => setPanel('settings') }
  const dismiss = () => setPanel(null)
  const rescan = (message: string) => scan(selectedPath.current, message)
  const done = view.kind === 'done'
  const active = view.kind === 'translating'
  const scanning = view.kind === 'scanning'
  const ready = view.kind === 'ready' && !operation
  const modes = ready && view.game.count > 0 && !offer
  const canTry = modes && mode !== 'expert' && !analyze && !!settings?.configured &&
    !task && !view.game.installed && !view.game.tasksUnavailable && !updating &&
    !preflight.blocked && !comparing && !quality?.options.terms.some(t => !t.target.trim())
  const label = !modes ? controls.main : mode === 'expert' ? '进入专家工作区'
    : !settings?.configured ? controls.main : analyze ? next.memorySource ? '确认翻译偏好' : 'AI 分析游戏'
    : resume ? '继续汉化' : controls.main

  const settingsPanel = (panel === 'settings' || panel === 'budget') && settings && (
    <SettingsSheet openBudget={panel === 'budget'} api={api} settings={settings} game={game} onDismiss={dismiss}
      mode={mode} onForget={memory.reload} draftSource={quality?.options.memorySource}
      onClear={() => {
        if (view.kind === 'done' || view.kind === 'ready') {
          const cleared = { ...view.game, usage: undefined, tasks: tasks.map(t => ({ ...t, usage: undefined })) }
          if (view.kind === 'done') setView({ ...view, task: { ...view.task, usage: undefined }, game: cleared })
          else setView({ ...view, game: cleared })
        }
        if (expert) setExpert({ ...expert, usage: undefined })
      }}
      onSave={async saved => {
        if (saved.baseUrl !== settings.baseUrl || saved.model !== settings.model) preflight.reset()
        setSettings(saved)
        setNotice(undefined)
        if (game && !done && (tasks.length || game.tasksUnavailable)) await refresh(game)
        dismiss()
      }} />
  )

  const details = panel === 'forecast' && forecast && (
    <Dialog title="翻译估算" className="w-[500px]" description={remaining
      ? '仅估算剩余工作，已完成的用量另见本游戏累计。'
      : includeAnalysis ? '全篇估算含预计 AI 分析。命中本地分析时无需再次计费。' : '按当前配置在本机估算，不发送游戏文本。'} onDismiss={dismiss}>
      <ForecastDetails forecast={forecast} policy={settings?.policy} remaining={remaining} />
    </Dialog>
  )

  if (expert && game && settings) return (
    <>
      <ExpertWorkspace api={api} game={game} task={expert} settings={settings} preflight={preflight}
        onSettings={setup.onSettings} onBack={() => setExpert(undefined)}
        onTask={updated => {
          setExpert(updated)
          setView({ kind: 'ready', game: { ...game, usage: updated.usage ?? game.usage, tasks: [...tasks.filter(t => t.options.mode !== 'expert'), updated] } })
        }}
        onPublish={({ count, warnings }, timing) => {
          setExpert(undefined)
          setPace(timing)
          const published = { ...expert, installed: true }
          void finish({ ...game, count, warnings, installed: true,
            tasks: [...tasks.filter(t => t.options.mode !== 'expert'), published] }, published)
        }} />
      {settingsPanel}
      {details}
      {preflight.dialog}
    </>
  )

  return (
    <Studio shelf={shelf} game={game} mode={mode} configured={!!settings?.configured} busy={busy}
      cat={notice?.error ? 'error' : active || operation === '分析游戏' ? 'translating' : done ? 'done' : resume ? 'paused' : 'idle'}
      footer={game && settings?.model ? settings.model + ' · ' + estimateOptions.style : undefined}
      locked={!!panel || !!preflight.dialog || !!quality} actionsDisabled={setup.disabled} onSettings={setup.onSettings}
      onHelp={() => setPanel('help')} select={choose} onClose={reset} className={'flex min-h-0 flex-col' + (view.kind === 'empty' ? ' home-page' : '') +
      (modes ? ' mode-page' : '') + (modes && quality ? ' quality-page' : '') +
      (active || done ? ' task-page' : '')}>
      <main className={`page flex min-h-0 grow flex-col pb-1.5 ${notice ? 'gap-2.5 pt-2' : modes ? 'gap-4 pt-5' : 'gap-[18px] pt-6'}`}>
        {notice && (
          <div role={notice.error ? 'alert' : 'status'}
            className={'flex items-center gap-2 rounded-lg px-3 py-2 ' +
              (notice.error ? 'bg-red-50 text-destructive' : 'bg-accent text-accent-foreground')}>
            <CircleAlert className="size-4" />
            <p className="max-h-10 grow overflow-y-auto">{notice.message}</p>
            {suggestion && <Button variant="link" size="sm" className="h-6 px-1"
              disabled={setup.disabled} onClick={() => setPanel(suggestion)}>
              {suggestion === 'budget' ? '查看预算' : '检查设置'}
            </Button>}
            {retryPath && (
              <Button variant="link" size="sm" className="h-6 px-1" onClick={() => choose(retryPath, notice.previousPath)}>
                重新扫描
              </Button>
            )}
            <Button variant="ghost" size="icon" className="size-6" aria-label="关闭提示"
              onClick={() => setNotice(undefined)}><X /></Button>
          </div>
        )}
        {view.kind === 'empty' && !operation && <DropArea over={over} choose={choose}
          pending={pending?.metadata} clear={() => setPending(undefined)} />}
        {scanning && <ScanPanel progress={view.progress} />}
        {view.kind === 'removing' && (
          <p role="status" className="flex min-h-44 grow items-center justify-center gap-2 rounded-2xl border bg-card">
            <LoaderCircle className="size-5 animate-spin text-primary" />
            正在卸载补丁…
          </p>
        )}
        {operation && (
          <section className="flex grow items-center justify-center gap-3 rounded-xl border bg-card text-base">
            <LoaderCircle className="size-5 animate-spin text-primary" />正在{operation}…
          </section>
        )}
        {ready && !quality && <GameCard game={view.game} remove={reset} open={setPanel}>
          {offer && <ChineseOffer info={native} api={api} canLaunch={!!view.game.compatibility?.canLaunch}
            details={() => setPanel('compatibility')} proceed={() => setTranslateAnyway(true)} />}
        </GameCard>}
        {modes && !quality && (
          <>
            <ModePicker mode={mode} tasks={tasks} onChange={setMode} />
            {view.game.tasksUnavailable ? (
              <div className="flex items-center justify-between rounded-lg bg-amber-50 px-3 text-[13px] text-amber-900">
                无法读取本地任务，已暂停新任务以保护已有译文。
                <Button size="sm" variant="link" onClick={() => retryTasks(view.game)}>重试读取</Button>
              </div>
            ) : task && <TaskSummary task={task} onDelete={() => setPanel('delete')} repair={() => setPanel('repairs')} />}
            <MemoryChoice memory={memory} />
          </>
        )}
        {modes && quality && (
          <QualityPanel {...quality} change={options => setQuality({ ...quality, options })}
            back={() => setQuality(undefined)} refresh={() => preflight.request(() => prepare(view.game))} />
        )}
        {modes && mode !== 'expert' && !view.game.tasksUnavailable &&
          <RunPreferences key={mode} live={live} options={estimateOptions}
            setStyle={mode === 'fast' && !resume && !next.memorySource ? setFastStyle : undefined} />}
        {active && <>
          <ProgressPanel game={view.game} progress={view.progress} pace={pace} policy={settings?.policy} calibration={view.calibration}
            controls={<TaskControls api={api} progress={view.progress} canStop={controls.cancel} onError={report} />} />
          <LivePanel live={live} options={estimateOptions} progress={view.progress} />
        </>}
        {done && <SuccessPanel game={view.game} task={view.task} pace={pace} open={setPanel} repair={() => setPanel('repairs')} />}
        {!done && !busy && !quality && !pending && !offer && <ModelSummary {...setup} compact={!!notice} inline={modes} />}
        {!offer && !active && <section className="grid gap-2.5">
          {modes && analyze && !next.memorySource && !comparing &&
            <div className="text-center"><AnalysisEstimate game={view.game} /></div>}
          {modes && <Billing game={view.game} settings={settings} preflight={preflight} />}
          {scanning ? (
            <Button variant="outline" size="lg" disabled={!controls.cancel || cancelling} onClick={cancel}>
              {cancelling ? '正在取消扫描…' : '取消扫描'}
            </Button>
          ) : operation === '隔离检查菜单和开场' ? (
            <Button size="lg" variant="outline" onClick={cancel} disabled={cancelling}>跳过显示检查，保留补丁</Button>
          ) : operation === '分析游戏' ? (
            <TaskControls api={api} canStop onError={report} />
          ) : !operation && !pending && (
            <div className="flex gap-3">
              {controls.uninstall && (
                <Button variant="outline" size="lg" className="text-destructive"
                  onClick={() => setPanel('uninstall')}>卸载汉化</Button>
              )}
              {canTry && <TrialButton open={() => setPanel('trial')} />}
              {done && <Button variant="outline" size="lg" onClick={reset}>汉化其他游戏</Button>}
              <Button size="lg" className="grow rounded-xl disabled:opacity-55"
                disabled={controls.disabled || !settings || game?.tasksUnavailable || comparing ||
                  (modes && mode !== 'expert' && settings.configured && preflight.blocked) ||
                  quality?.options.terms.some(term => !term.target.trim())} onClick={primary}>
                {done ? <FolderOpen /> : modes && mode === 'expert' ? <NotebookPen /> : game && !settings?.configured ? <Cog /> :
                  resume ? <Play /> : <Sparkles className="size-[19px]" />}
                {label}
              </Button>
            </div>
          )}
        </section>}
      </main>
      {settingsPanel}
      {preflight.dialog}
      {details}
      {panel === 'trial' && game && settings && <TrialDialog settings={settings} quality={!!quality} warning={preflight.warning}
        dismiss={dismiss} start={limits => preflight.request(() => translate(game, limits), true)} />}
      {panel === 'trialResult' && task && settings && <TrialResult settings={settings} task={task} dismiss={dismiss} resume={primary} />}
      {panel === 'repairs' && game && task && <RepairDialog api={api} task={task} game={game} dismiss={dismiss}
        settings={settings} preflight={preflight}
        saved={updated => {
          setNotice(undefined)
          setView({ kind: 'ready', game: {
            ...game, usage: updated.usage ?? game.usage, tasks: tasks.map(t => t.options.mode === mode ? updated : t),
          } })
        }} published={rescan} />}
      {panel === 'integrity' && game && <IntegritySheet api={api} game={game} settings={settings} dismiss={dismiss}
        mode={done ? view.task.options.mode : task?.installed ? mode : tasks.find(t => t.installed)?.options.mode ?? null}
        update={(integrity, refreshTasks) => {
          const sync = (loaded?: Task[]) => setView(current => {
            if ((current.kind !== 'ready' && current.kind !== 'done') || current.game.path !== game.path) return current
            if (loaded && current.game.integrity !== integrity) return current
            const summary = current.game.compatibility
            const updated = { ...current.game, integrity, tasks: loaded?.length ? loaded : current.game.tasks,
              // A stale inspection invalidates previews from the initial scan as well.
              compatibility: !integrity && summary?.translationState?.checked
                ? { ...summary, translationState: undefined } : summary,
              usage: loaded?.[0]?.usage ?? current.game.usage }
            if (current.kind === 'done') return { ...current, game: updated,
              task: loaded?.find(t => t.options.mode === current.task.options.mode) ?? current.task }
            return { ...current, game: updated }
          })
          sync()
          if (refreshTasks) void api.tasks().then(sync, () => setNotice({ message: '请重新扫描以刷新本地任务用量。' }))
        }} />}
      {panel === 'compatibility' && game?.compatibility && <CompatibilitySheet
        info={{ ...game.compatibility, translationState: game.integrity?.translationState ?? game.compatibility.translationState }}
        count={game.count} estimate={preflight.estimate} forecast={forecast} remaining={remaining} policy={settings?.policy} dismiss={dismiss} />}
      {game && panel === 'fonts' && <FontSheet api={api} game={game} dismiss={dismiss}
        applied={message => { dismiss(); if (game.installed) void rescan(message); else setNotice({ message }) }} />}
      {game && panel && typeof panel === 'object' &&
        <InstallPackage api={api} game={game} path={panel.install} dismiss={dismiss} installed={rescan} />}
      {game && panel === 'patches' && <PatchManager api={api} game={game} task={task} dismiss={dismiss}
        uninstall={() => setPanel('uninstall')} review={install => setPanel({ install })} restored={rescan}
        complete={draft => {
          dismiss()
          setNotice(undefined)
          setMode('expert')
          setView({ kind: 'ready', game: { ...game, tasks: [...tasks.filter(t => t.options.mode !== 'expert'), draft] } })
          setExpert(draft)
        }} />}
      {panel === 'help' && (
        <Dialog title="使用帮助" description="支持 Ren’Py 的 UTF-8 .rpy 源脚本、标准 RPA-3.0 归档和 RPC2 编译脚本。" onDismiss={dismiss}>
          <ol className="mt-5 list-decimal space-y-3 pl-5 leading-relaxed">
            <li>请先备份游戏并退出。拖入 EXE 或游戏文件夹，只在本机扫描。</li>
            <li>发现中文资源时，请先在游戏语言菜单中检查。点“仍要翻译”可以选择翻译模式，不会立即调用模型。</li>
            <li>已有 .dlpatch 时，可先拖入补丁再选择游戏。核对版本和匹配报告后安装，无需 API。</li>
            <li>字体设置可分别预览对白、姓名、选项和界面。补丁管理可导入、导出或恢复备份。修改前请退出游戏。</li>
            <li>填写接口地址、密钥与模型后即可使用内置提示词。快速档自动汉化，质量档可选译名和风格，专家档可先离线编辑。</li>
            <li>质量档默认校对重点条目。全文精校需要额外请求，默认关闭。专家可设定翻译规则，在质量检查中重译或还原原译文。</li>
            <li>更新后导入同一目录可在本机对比版本。若更换目录，请手动关联同一游戏的旧项目。默认只跨项目复用通用界面词。</li>
            <li>点击预检结果可核对待译数量和已排除的冲突键。点估算行可看用量和费用范围。单价和缓存信息完整时估算含缓存折扣。</li>
            <li>确认 AI 分析、试译或翻译后才会发送相关游戏文本。首次调用前请核对预检提示，服务商按实际用量计费。</li>
            <li>可选“试译并估算”会在独立上限内选择不同类型的批次。质量档先完成分析，专家档先打开空白工作区。已保存的译文可直接续传。</li>
            <li>格式出错时只重试异常条目，服务异常时会暂停请求。仍未修复的条目保留原文。可在结果页手动修改或单条补译，再重新生成补丁。</li>
            <li>质量档和专家档可利用前文记忆。专家档能在“剧情记忆”中补充事件和称谓，也可在“翻译配置”中调整并发数和自动修复策略。</li>
            <li>在设置的“计价与预算”中可选填单价和上限。本地用量按游戏目录跨模式累计，清零不影响服务商账单。</li>
            <li>任务原文、译文和术语保存在本机。选择游戏和对应模式后可删除记录，已安装的补丁不受影响。</li>
            <li>完成后从原来的 EXE 启动，选择游戏原始语言。重新拖入已汉化的游戏即可卸载。</li>
          </ol>
          <p className="mt-4 text-muted-foreground">已校验的批次保存在本机。游戏、模型和提示词模板一致时可续传。暂不支持定制或受保护的格式。</p>
        </Dialog>
      )}
      {panel === 'update' && game &&
        <UpdateDialog options={next} game={game} settingsUrl={settings?.baseUrl} dismiss={dismiss}
          warning={mode !== 'expert' && preflight.warning}
          confirm={() => mode === 'expert' ? prepare(game, !!task) : preflight.request(() => translate(game), true)} />}
      {(panel === 'delete' || panel === 'restart') && game && (
        <Dialog title={panel === 'delete' ? '删除本地记录？' : '重新开始？'}
          description={panel === 'restart' && mode === 'expert' && !task?.sourceMatches
            ? '原文已变化，旧编号可能指向其他台词。重新开始会清除手动记忆和翻译配置，保留本目录原文匹配的手改和锁定译文。已安装的补丁不受影响。'
            : panel === 'delete' ? '将删除当前模式的本地任务和历史译文，包括原文、译文、术语和进度。已安装的补丁不受影响。'
            : '将替换当前模式的本地任务。已安装的补丁不受影响。'} onDismiss={dismiss}>
          {panel === 'restart' && mode !== 'expert' && preflight.warning}
          <div className="mt-6 flex justify-end gap-3">
            <Button variant="outline" onClick={dismiss}>取消</Button>
            {panel === 'delete' ? <Button variant="destructive" onClick={() => clear(game)}>确认删除</Button> :
              <Button onClick={() => mode === 'expert' ? prepare(game, true) : preflight.request(() => translate(game), true)}>确认重新开始</Button>}
          </div>
        </Dialog>
      )}
      {panel === 'uninstall' && game && (
        <UninstallDialog api={api} game={game} dismiss={dismiss} uninstall={() => uninstall(game)} />
      )}
      {panel === 'replace' && game && (
        <Dialog title="重新汉化游戏？"
          description={'请先退出游戏。将发送待译文本至 ' + settings?.baseUrl + '，可能再次计费。' +
              (resume ? '会沿用已校验批次。' : reuse ? '优先复用本地匹配译文。' : '将从头翻译并更新本地任务。') + '成功后才会替换现有补丁。'}
          onDismiss={dismiss}>
          {preflight.warning}
          {!resume && (
            <label className="mt-4 flex items-center gap-2">
              <input type="checkbox" className="size-4 accent-primary" checked={reuse} onChange={e => setReuse(e.target.checked)} />
              复用匹配译文（节省调用）
            </label>
          )}
          <div className="mt-6 flex justify-end gap-3">
            <Button variant="outline" onClick={dismiss}>取消</Button>
            <Button onClick={() => preflight.request(() => translate(game), true)}>确认重新汉化</Button>
          </div>
        </Dialog>
      )}
    </Studio>
  )
}
