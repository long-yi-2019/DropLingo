import { useEffect, useState } from 'react'
import { History } from 'lucide-react'
import type { Bridge, Game, MemoryPreview, MemorySource, Mode, Options, Task } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { initialOptions } from './Modes'

export function sourceName(source: MemorySource) {
  return source.name + ' · ' + (source.current ? '本目录' : source.id.slice(0, 6)) + (source.history ? ' · 历史' : '')
}

export function SharedUi({ checked, disabled, change }: {
  checked: boolean, disabled?: boolean, change: (value: boolean) => void
}) {
  return (
    <label className="flex items-center gap-2" title="仅跨项目复用常见界面词。其他游戏的剧情默认不参与翻译。">
      <input type="checkbox" className="size-4 accent-primary" disabled={disabled} checked={!disabled && checked}
        onChange={e => change(e.target.checked)} />
      复用通用界面译文
    </label>
  )
}

function References({ checked, change }: { checked: boolean, change: (value: boolean) => void }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <label className="flex items-center gap-2">
        <input type="checkbox" className="size-4 accent-primary" checked={checked} onChange={e => change(e.target.checked)} />
        参考相似译文
      </label>
      <span className="text-xs text-muted-foreground">开启后会向模型发送少量旧原文和译文。</span>
      <span className="ml-auto text-xs text-muted-foreground">语境有变时重译，优先保留手改和锁定译文。</span>
    </div>
  )
}

type Selection = {
  game: Game
  mode: Mode
  sources?: MemorySource[]
  source?: MemorySource
  preview?: MemoryPreview
  error?: string
  full: boolean
  sharedUi: boolean
  references: boolean
}

export function useTranslationMemory(api: Bridge, game: Game | null, mode: Mode, task?: Task) {
  const [selection, setSelection] = useState<Selection>()
  const [refresh, setRefresh] = useState<{ game: Game | null, mode: Mode, source?: MemorySource }>()
  const enabled = game && game.count && !game.tasksUnavailable &&
    (!task?.sourceMatches || !task.promptMatches || (task.installed && mode !== 'expert'))
  const current = enabled && selection?.game === game && selection.mode === mode ? selection : undefined
  const source = current?.source
  const preview = current?.preview
  const reload = () => setRefresh({ game, mode, source })

  // Keep both reads scoped to this scan, mode and explicit source, even
  // if the player reimports the same path before the read completes.
  useEffect(() => {
    if (!enabled || !game) { setSelection(undefined); return }
    let active = true
    setSelection(s => ({
      mode, game, full: false, references: false,
      sharedUi: s?.game === game && s.mode === mode ? s.sharedUi : task?.options.sharedUi ?? true,
    }))
    api.memorySources(mode).then(sources => {
      if (!active) return
      const local = task && !task.sourceMatches
        ? sources.find(s => s.current && !s.history) ?? sources.find(s => s.current)
        : undefined
      // The source id contains a revision. Re-read it before retrying.
      // A changed external project requires another explicit selection.
      const prior = refresh?.game === game && refresh.mode === mode ? refresh.source : undefined
      const selected = !prior ? local : prior.current && !prior.history
        ? sources.find(s => s.current && !s.history) : sources.find(s => s.id === prior.id)
      setSelection(s => s && { ...s, sources, source: selected })
    }, error => {
      if (active) setSelection(s => s && { ...s, error: error.message || '无法读取翻译记忆。' })
    })
    return () => { active = false }
  }, [api, enabled, game, mode, task, refresh])

  useEffect(() => {
    if (!source) return
    let active = true
    api.memoryPreview(mode, source.id).then(result => {
      if (result.options.mode !== mode || result.options.memorySource !== source.id) {
        throw new Error('旧项目已变化，请重新对比。')
      }
      if (active) setSelection(s => s?.source === source ? { ...s, preview: result } : s)
    }).catch(error => {
      if (active) setSelection(s => s?.source === source ? { ...s, error: error.message || '无法对比旧项目。' } : s)
    })
    return () => { active = false }
  }, [api, mode, source])

  function change(fields: Partial<Selection>) {
    if (current) setSelection({ ...current, ...fields })
  }
  function select(next?: MemorySource) {
    change({ source: next, error: undefined, preview: undefined, full: false, references: false })
  }
  const linked = preview && !current.full
  const options: Options = {
    ...initialOptions(mode), ...(linked && preview.options),
    sharedUi: current?.sharedUi ?? true, reuse: !current?.full,
    references: !!linked && mode === 'expert' && current.references,
  }
  const loading = !!enabled && !current?.error && (!current?.sources || (!!source && !preview))
  return { current, options, loading, blocked: loading || !!current?.error, change, select, reload }
}

export function MemoryChoice({ memory }: { memory: ReturnType<typeof useTranslationMemory> }) {
  const { current, loading, change, select, reload } = memory
  if (!current) return null
  const { source, sources, mode, preview, error, full } = current
  const percent = preview?.total ? (100 * preview.reusable / preview.total).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) : 0
  return (
    <div className="memory-choice grid gap-2 rounded-xl border bg-card px-4 py-2 text-[13px] shadow-card">
      <div className="flex min-w-0 flex-wrap items-center gap-x-5 gap-y-1">
        <SharedUi checked={current.sharedUi} disabled={full} change={sharedUi => change({ sharedUi })} />
        {sources?.length ? (
          <label className="ml-auto flex min-w-0 items-center gap-2">
            <History className="size-4 text-muted-foreground" />关联旧项目
            <select className="field max-w-64 truncate py-1 text-[13px]" aria-label="关联旧项目"
              value={source?.id ?? ''} onChange={e => select(sources.find(s => s.id === e.target.value))}>
              <option value="">不关联旧项目</option>
              {sources.map(s => <option key={s.id} value={s.id}>{sourceName(s)}</option>)}
            </select>
          </label>
        ) : <span className="text-xs text-muted-foreground">其他项目的剧情默认不参与翻译。</span>}
      </div>
      {loading && <p role="status" className="text-muted-foreground">正在本地{source ? '对比版本' : '读取翻译记忆'}…</p>}
      {error && <div className="flex items-center gap-2">
        <p role="alert" className="grow text-destructive">{error}</p>
        <Button variant="link" size="sm" onClick={reload}>重试对比</Button>
        {!sources && <Button variant="outline" size="sm" onClick={() => change({ sources: [], error: undefined, full: true })}>
          跳过复用
        </Button>}
      </div>}
      {preview && (
        <section aria-label="版本对比" className="grid gap-2 border-t pt-2">
          <div className="flex flex-wrap items-center justify-between gap-1 tabular-nums">
            <strong className="text-emerald-700">可复用 {preview.reusable.toLocaleString()} 条 · {percent}%</strong>
            <span title="原文相同但语境有变，将重新翻译">需复查 {preview.review.toLocaleString()}</span>
            <span>修改 {preview.modified.toLocaleString()}</span>
            <span>新增 {preview.added.toLocaleString()}</span>
            <span>删除 {preview.removed.toLocaleString()}</span>
            {preview.protected > 0 && <span>其中手改或锁定 {preview.protected.toLocaleString()} 条</span>}
          </div>
          <div className="flex flex-wrap items-center gap-x-5 gap-y-1">
            <label className="flex items-center gap-1.5 font-medium">
              <input type="radio" name="update" className="size-4 accent-primary" checked={!full}
                onChange={() => change({ full: false })} />增量翻译（推荐）
            </label>
            <label className="flex items-center gap-1.5">
              <input type="radio" name="update" className="size-4 accent-primary" checked={full}
                onChange={() => change({ full: true, references: false })} />全部重译
            </label>
            <span className="text-xs text-muted-foreground">{full ? '跳过本地复用，可能增加费用。' :
              mode === 'expert' ? '按所选历史估算。当前手改、界面复用与偏好变化会影响实际数量。' :
              '按所选历史估算。需复查项将重译，界面复用和偏好变化会影响实际数量。'}</span>
          </div>
          {mode === 'expert' && !full &&
            <References checked={current.references} change={references => change({ references })} />}
        </section>
      )}
    </div>
  )
}

export function UpdateDialog({ options, game, settingsUrl, dismiss, confirm, warning }: {
  options: Options, game: Game, settingsUrl?: string, dismiss: () => void, confirm: () => void, warning: React.ReactNode
}) {
  const expert = options.mode === 'expert'
  const action = options.memorySource ? '增量翻译' : '全部重译'
  const replace = game.tasks?.some(t => t.options.mode === options.mode)
  const description = [
    options.memorySource ? '沿用旧项目的匹配译文和翻译偏好。' : '跳过本地复用，重新翻译。',
    replace && '将替换当前档位的本地任务。',
    expert && '保留本目录原文匹配的手改和锁定译文。先在本机打开工作区，生成补丁时再安装。',
    options.references && '翻译时会将少量旧原文和译文发送给模型。',
    !expert && '请先退出游戏。待译文本和相关上下文将发送至 ' + settingsUrl + '，可能计费。',
    !expert && game.installed && '成功后才会替换现有补丁。',
  ].filter(Boolean).join('')
  return (
    <Dialog title={'确认' + action + '？'} description={description} onDismiss={dismiss}>
      {warning}
      <div className="mt-6 flex justify-end gap-3">
        <Button variant="outline" onClick={dismiss}>取消</Button>
        <Button onClick={confirm}>确认{action}</Button>
      </div>
    </Dialog>
  )
}
