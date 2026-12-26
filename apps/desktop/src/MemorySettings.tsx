import { useEffect, useRef, useState } from 'react'
import { ChevronDown } from 'lucide-react'
import type { Bridge, Game, MemorySource, Mode } from './bridge'
import { sourceName } from './TranslationMemory'
import { ReuseSavings } from './UsageStats'
import { Button } from './components/ui/button'

type Props = {
  api: Bridge
  game: Game
  mode: Mode
  draftSource?: string
  onForget: () => void
  resetBusy: (busy: boolean) => void
}

export function MemorySettings({ api, game, mode, draftSource, onForget, resetBusy }: Props) {
  const toggle = useRef<HTMLButtonElement>(null)
  const [show, setShow] = useState(false)
  const [selected, setSelected] = useState(mode)
  const [sources, setSources] = useState<MemorySource[]>()
  const [confirm, setConfirm] = useState<MemorySource>()
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const task = game.tasks?.find(t => t.options.mode === selected)

  useEffect(() => {
    if (show) toggle.current?.scrollIntoView?.({ block: 'start' })
  }, [show, sources, confirm])

  useEffect(() => {
    if (!show) return
    setSources(undefined)
    setError('')
    setMessage('')
    setConfirm(undefined)
    let active = true
    api.memorySources(selected).then(
      rows => { if (active) setSources(rows) },
      e => { if (active) setError(e.message || '无法读取翻译记忆，请重新展开。') },
    )
    return () => { active = false }
  }, [api, selected, show])

  async function remove(source: MemorySource) {
    resetBusy(true)
    setError('')
    setMessage('')
    try {
      await api.forgetMemory(selected, source.id)
      setSources(sources?.filter(s => s.id !== source.id))
      setMessage('已删除该项目的历史译文。')
      onForget()
    } catch (e) {
      setError(e instanceof Error ? e.message : '删除失败，请重新展开后重试。')
    } finally {
      resetBusy(false)
      setConfirm(undefined)
    }
  }

  return (
    <div className="min-w-0 rounded-lg border">
      <button type="button" ref={toggle} aria-expanded={show} onClick={() => setShow(!show)}
        className="flex w-full items-center justify-between rounded-lg px-3 py-2 font-medium hover:bg-accent">
        翻译记忆 <ChevronDown className={'size-4 ' + (show ? 'rotate-180' : '')} />
      </button>
      {show && (
        <div className="grid gap-2 border-t p-3 text-xs">
          <div className="flex items-center justify-between gap-2">
            <strong className="truncate text-[13px]" title={game.name}>{game.name}</strong>
            <select className="field py-1 text-[13px]" aria-label="记忆档位" value={selected}
              onChange={e => setSelected(e.target.value as Mode)}>
              <option value="fast">快速</option>
              <option value="quality">质量</option>
              <option value="expert">专家</option>
            </select>
          </div>
          {task && <ReuseSavings reused={task.reused} total={task.total} />}
          <p className="leading-relaxed text-muted-foreground">每个项目按档位保留最近一份历史译文。跨项目默认只复用通用界面词，剧情需手动关联。当前任务请从模式选择页删除。</p>
          {confirm ? (
            <>
              <p className="text-amber-800">将删除「{sourceName(confirm)}」的历史原文、译文和配置。当前任务和补丁不受影响。</p>
              <div className="flex gap-2">
                <Button type="button" variant="outline" size="sm" onClick={() => setConfirm(undefined)}>取消</Button>
                <Button type="button" variant="destructive" size="sm" onClick={() => remove(confirm)}>确认删除历史</Button>
              </div>
            </>
          ) : sources ? (
            sources.length ? <ul className="max-h-52 divide-y overflow-y-auto">
              {sources.map(s => (
                <li key={s.id} className="flex items-center justify-between gap-2 py-2">
                  <div className="min-w-0">
                    <p className="truncate text-[13px]" title={sourceName(s)}>{sourceName(s)}</p>
                    <span className="text-muted-foreground">{s.history ? '历史译文' : '当前任务'} · {s.done.toLocaleString()} / {s.total.toLocaleString()} 条</span>
                  </div>
                  {s.history && (draftSource === s.id ? <span>偏好编辑中</span> :
                    <Button type="button" size="sm" variant="ghost" className="px-2 text-destructive"
                      aria-label={'删除历史 ' + sourceName(s)}
                      onClick={() => { setConfirm(s); setMessage(''); setError('') }}>删除历史</Button>)}
                </li>
              ))}
            </ul> : <p>此档位暂无可用的翻译记忆。</p>
          ) : !error && <p>正在读取…</p>}
          {error && <p role="alert" className="text-destructive">{error}</p>}
          {message && <p role="status" className="text-emerald-700">{message}</p>}
        </div>
      )}
    </div>
  )
}
