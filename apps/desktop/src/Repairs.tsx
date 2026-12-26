import { useEffect, useState } from 'react'
import { ChevronLeft, ChevronRight, FilePenLine } from 'lucide-react'
import type { Bridge, Game, Page, Settings, Task } from './bridge'
import type { Preflight } from './Preflight'
import { budgetLimits } from './Forecast'
import { UsageLine } from './UsageStats'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { cn } from './lib/utils'
import { describeError, formatIssues } from './workflow'

const pageSize = 20

function repairTitle(task: Task) {
  return formatIssues(task) ? '处理异常' : '处理拒译'
}

export function publishable(task: Task) {
  return task.options.mode !== 'expert' && task.sourceMatches && !task.installed && task.stage === 'complete' && task.done === task.total
}

export function RepairButton({ task, open }: { task: Task, open: () => void }) {
  if (task.options.mode === 'expert' || !task.sourceMatches || !(task.refused || publishable(task))) return null
  return (
    <Button size="sm" variant="outline" onClick={open}
      className={cn(task.refused && 'border-amber-200 bg-amber-50 text-amber-900 hover:border-amber-400')}>
      <FilePenLine />{task.refused ? repairTitle(task) + '（' + task.refused.toLocaleString() + '）' : '重新生成补丁'}
    </Button>
  )
}

type Props = {
  api: Bridge
  task: Task
  game: Game
  settings: Settings | null
  preflight: Preflight
  dismiss: () => void
  saved: (updated: Task) => void
  published: (message: string) => void
}

export function RepairDialog({ api, task, game, settings, preflight, dismiss, saved, published }: Props) {
  const mode = task.options.mode
  const count = task.refused ?? 0
  const [page, setPage] = useState<Page>()
  const [index, setIndex] = useState(0)
  const [retry, setRetry] = useState(0)
  const [edit, setEdit] = useState<string>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [confirm, setConfirm] = useState<'publish' | 'retry' | undefined>(count ? undefined : 'publish')
  const [notice, setNotice] = useState('')
  const offset = Math.floor(index / pageSize) * pageSize
  const row = page?.rows[index - offset]
  const text = edit ?? row?.target ?? ''
  const dirty = !!row && text !== row.target
  const blocked = game.compatibility?.level === 'blocked'
  const unavailable = !settings?.configured ? '请先配置 API。' : preflight.blocked ? '请先解决预检中的问题。'
    : !task.compatible ? '请切回原模型并核对提示词版本。' : ''

  useEffect(() => {
    if (!count) return
    let active = true
    setPage(undefined)
    setError('')
    api.refusedRows(mode, offset).then(result => {
      if (!active) return
      if (!result.rows.length || result.total !== count) {
        setError('条目已变化，请关闭窗口并重新扫描游戏。')
        return
      }
      setPage(result)
    }, err => { if (active) setError(describeError(err, 'local')) })
    return () => { active = false }
  }, [api, mode, offset, count, retry])

  function choose(next: number) {
    setEdit(undefined)
    setError('')
    setNotice('')
    setIndex(next)
  }

  async function save(online = false) {
    if (!row || busy || (online ? unavailable || dirty : !text.trim())) return
    setBusy(true)
    setError('')
    try {
      const updated = online ? await api.retryRepair(mode, row.id) : await api.saveRefused(mode, row.id, text)
      // A resolved entry leaves the filtered page. Stay at the same position
      // unless we just resolved the last item on the final page.
      setPage(undefined)
      choose(Math.max(0, Math.min(index, (updated.refused ?? 0) - 1)))
      if (online && updated.refused === count) {
        setRetry(n => n + 1)
        setNotice('本条仍待处理，已保留原文或现有译文。')
      } else if (online) setNotice('补译已保存到本机。')
      saved(updated)
    } catch (err) {
      if (online) {
        const usage = await api.getUsage().catch(() => undefined)
        if (usage) saved({ ...task, usage })
      }
      setError(describeError(err, online ? 'general' : 'local'))
    } finally {
      setConfirm(undefined)
      setBusy(false)
    }
  }

  async function apply() {
    if (blocked || busy || !publishable(task)) return
    setBusy(true)
    setError('')
    try {
      const result = await api.publishRepairs(mode)
      published(['已重新生成并安装补丁。', ...result.warnings].join(' '))
    } catch (err) {
      setError(describeError(err, 'local'))
      setBusy(false)
    }
  }

  if (confirm === 'retry' && row && settings) {
    const limits = budgetLimits(settings.policy)
    const cancel = () => setConfirm(undefined)
    return (
      <Dialog title={'补译第 ' + (row.id + 1) + ' 条？'} onDismiss={cancel} locked={busy}
        description={'将把本条原文和必要上下文发送到 ' + settings.baseUrl + '，使用 ' + settings.model + ' 补译所选条目，可能计费。网络异常时会自动重试，重试也可能计费。只更新本机草稿。'}>
        <p className="mt-4 max-h-28 overflow-auto rounded-lg bg-background p-3 break-words whitespace-pre-wrap">{row.source}</p>
        <p className="my-2 text-center text-xs text-muted-foreground">{limits ? '本游戏上限 ' + limits : '本游戏未设置预算上限'}</p>
        <UsageLine usage={task.usage ?? game.usage} />
        {preflight.warning}
        <div className="mt-5 flex justify-end gap-3">
          <Button variant="outline" disabled={busy} onClick={cancel}>取消</Button>
          <Button disabled={busy || !!unavailable} onClick={() => preflight.request(() => save(true), true)}>
            {busy ? '正在补译…' : '确认补译'}
          </Button>
        </div>
      </Dialog>
    )
  }

  if (confirm === 'publish') return (
    <Dialog title="重新生成补丁？" onDismiss={dismiss} locked={busy}
      description={'请先退出游戏。使用本机保存的译文' + (game.installed ? '替换已安装的补丁。' : '安装补丁。') + '不会调用模型。'}>
      {!!count && <p className="mt-3 text-amber-800">还有 {count.toLocaleString()} 条待处理，将保留原文或现有译文。</p>}
      {blocked && <p className="mt-3 text-destructive">请先解决兼容性详情中的写入问题。</p>}
      {error && <p role="alert" className="mt-3 text-destructive">{error}</p>}
      <div className="mt-5 flex justify-end gap-3">
        <Button variant="outline" disabled={busy} onClick={dismiss}>取消</Button>
        <Button disabled={busy || blocked || !publishable(task)} onClick={apply}>{busy ? '正在生成…' : '确认生成'}</Button>
      </div>
    </Dialog>
  )

  return (
    <Dialog title={count ? repairTitle(task) : '异常处理完成'} description={task.stage === 'complete'
      ? '离线保存后移除该条标记。重新生成补丁才会更新游戏。'
      : '任务尚未完成。可离线修改已保存的条目，进度会保留。完成任务后再生成补丁。'}
      sheet locked={busy || dirty} onDismiss={dismiss} className="w-[496px]">
      {count ? (
        <div className="mt-3 flex min-h-0 grow flex-col gap-3">
          <div className="flex items-center gap-2 text-[13px] tabular-nums">
            <span className="mr-auto">待处理 {count.toLocaleString()} 条</span>
            <Button size="icon" variant="ghost" aria-label="上一页" disabled={busy || dirty || !offset}
              onClick={() => choose(offset - pageSize)}><ChevronLeft /></Button>
            {offset / pageSize + 1} / {Math.ceil(count / pageSize)}
            <Button size="icon" variant="ghost" aria-label="下一页" disabled={busy || dirty || offset + pageSize >= count}
              onClick={() => choose(offset + pageSize)}><ChevronRight /></Button>
          </div>
          {row && page ? (
            <>
              <div className="min-h-16 grow overflow-y-auto rounded-lg border">
                {page.rows.map((item, i) => (
                  <button key={item.id} aria-pressed={row.id === item.id} disabled={busy || dirty} onClick={() => choose(offset + i)}
                    className="flex w-full gap-2 border-b px-2.5 py-2 text-left text-[13px] last:border-0 hover:bg-background aria-pressed:bg-accent aria-pressed:text-primary">
                    <span className="shrink-0 text-muted-foreground">#{item.id + 1}</span>
                    <span className="truncate">{item.source}</span>
                  </button>
                ))}
              </div>
              <div className="shrink-0 space-y-2">
                <p className="truncate text-[13px] text-muted-foreground">{['#' + (row.id + 1), row.scene, row.speaker].filter(Boolean).join(' · ')}</p>
                <p className="max-h-20 overflow-y-auto break-words whitespace-pre-wrap">{row.source}</p>
                <p className="text-[13px] text-amber-800">{row.issue}</p>
                <textarea className="field block max-h-40 w-full" rows={3} aria-label="译文" disabled={busy}
                  value={text} onChange={e => { setEdit(e.target.value); setError('') }} />
                {unavailable && <p className="text-xs text-muted-foreground">AI 补译不可用。{unavailable}</p>}
                <div className="flex flex-wrap justify-end gap-2">
                  <Button size="sm" variant="outline" className="mr-auto" disabled={busy || dirty || !!unavailable}
                    onClick={() => { setNotice(''); setError(''); setConfirm('retry') }}>AI 补译本条</Button>
                  {dirty && <Button size="sm" variant="ghost" disabled={busy} onClick={() => choose(index)}>还原</Button>}
                  <Button size="sm" disabled={busy || !text.trim()} onClick={() => save()}>{dirty ? '保存译文' : '确认保留'}</Button>
                </div>
              </div>
            </>
          ) : error ? <Button variant="outline" onClick={() => setRetry(retry + 1)}>重试读取</Button> :
            <p role="status">正在读取条目…</p>}
        </div>
      ) : <p role="status" className="mt-6 grow text-accent-foreground">已保存，所有异常条目均已处理。</p>}
      {count > 0 && notice && <p role="status" className="mt-2 text-[13px] text-accent-foreground">{notice}</p>}
      {error && <p role="alert" className="mt-2 text-destructive">{error}</p>}
      {publishable(task) && <div className="mt-3 flex shrink-0 justify-end gap-2 border-t pt-3">
        <Button variant="outline" disabled={busy || dirty} onClick={dismiss}>稍后处理</Button>
        <Button disabled={busy || dirty} onClick={() => { setError(''); setConfirm('publish') }}>重新生成补丁</Button>
      </div>}
    </Dialog>
  )
}
