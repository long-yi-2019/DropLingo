import { useEffect, useState } from 'react'
import { ChevronLeft, ChevronRight, Plus } from 'lucide-react'
import type { Bridge, MemoryNote, MemoryPage, Options } from './bridge'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'

const limit = 30
const maxEdits = 512
const badText = (text: string) => Array.from(text).length > 256 || /[\p{Cc}]/u.test(text)

export function validateNotes(notes: MemoryNote[]) {
  if (notes.length > maxEdits) return '手动记忆最多 512 条。'
  if (notes.some(n => badText(n.text))) return '记忆最多 256 字，不能包含控制字符。'
}

type Props = {
  api: Bridge
  count: number
  options: Options
  saved: MemoryNote[]
  update: (fields: Partial<Options>) => void
}

export function ExpertMemory({ api, count, options, saved, update }: Props) {
  const [offset, setOffset] = useState(0)
  const [manual, setManual] = useState(false)
  const [page, setPage] = useState<MemoryPage>()
  const [loadError, setLoadError] = useState('')
  const [retry, setRetry] = useState(0)
  const [anchor, setAnchor] = useState('')
  const [text, setText] = useState('')
  const notes = options.memoryNotes
  const edits = new Map(notes.map(n => [n.id, n.text]))
  const savedIds = new Set(saved.map(n => n.id))
  const id = Number(anchor) - 1
  const valid = Number.isSafeInteger(id) && id >= 0 && id < count
  const error = anchor && !valid ? '请输入 1 至 ' + count.toLocaleString() + ' 的编号。' :
    notes.length >= maxEdits ? '手动记忆已达 512 条。' :
    valid && edits.has(id) ? '该编号已有修正，请在手动记录中编辑。' : ''
  const total = manual ? notes.length : (page?.total ?? 0)
  const rows = manual ? notes.slice(offset, offset + limit) : (page?.rows ?? [])

  useEffect(() => {
    if (manual) return
    let current = true
    setPage(undefined)
    setLoadError('')
    api.memories(offset, limit).then(value => {
      if (!current) return
      if (offset && offset >= value.total) setOffset(Math.max(0, offset - limit))
      else setPage(value)
    }, error => {
      if (current) setLoadError(error instanceof Error ? error.message : '无法读取剧情记忆。')
    })
    return () => { current = false }
  }, [api, offset, manual, retry])

  function setNote(id: number, value?: string) {
    if (value === undefined) edits.delete(id)
    else edits.set(id, value)
    const next = [...edits].map(([id, text]) => ({ id, text })).sort((a, b) => a.id - b.id)
    update({ memoryNotes: next })
    if (manual && offset && offset >= next.length) setOffset(offset - limit)
    return next
  }

  function add() {
    if (!valid || error || !text.trim()) return
    const next = setNote(id, text.trim())
    setManual(true)
    setOffset(Math.floor(next.findIndex(n => n.id === id) / limit) * limit)
    setAnchor('')
    setText('')
  }

  return (
    <section className="flex min-h-0 flex-col rounded-xl border bg-card shadow-card">
      <div className="grid gap-2 border-b px-4 py-3">
        <div className="flex items-center gap-3">
          <label className="flex items-center gap-2 font-semibold">
            <input type="checkbox" checked={options.memory} onChange={e => update({ memory: e.target.checked })} />
            启用长期记忆
          </label>
          <span className="text-xs text-muted-foreground">{options.memory ? '按剧情路线引用已有事件和人物关系。' : '已停用，保留手动记录。'}</span>
          <Button size="sm" className="ml-auto px-2" variant={manual ? 'default' : 'outline'} aria-pressed={manual}
            onClick={() => { setOffset(0); setManual(!manual) }}>
            手动记录 · {notes.length}
          </Button>
        </div>
        <div className="flex gap-2">
          <Input aria-label="译文编号" className="h-8 w-28 shrink-0" placeholder="译文编号" type="number" min={1}
            max={count} value={anchor} onChange={e => setAnchor(e.target.value)} />
          <Input aria-label="新记忆" className="h-8" maxLength={256} value={text}
            placeholder="在此条记录一个事件或称呼变化" onChange={e => setText(e.target.value)} />
          <Button size="sm" variant="outline" disabled={!valid || !!error || !text.trim()} onClick={add}>
            <Plus />添加记忆
          </Button>
        </div>
        <p className={'text-xs ' + (error ? 'text-amber-800' : 'text-muted-foreground')}>
          {error || '可改写自动提取的内容。清空记忆将停用此条，保存配置后用于后续翻译。'}
        </p>
      </div>
      <div key={String(manual) + offset} className="min-h-0 grow divide-y overflow-y-auto px-4">
        {!manual && loadError ? (
          <div role="alert" className="py-4 text-destructive">{loadError}
            <Button size="sm" variant="link" onClick={() => setRetry(n => n + 1)}>重试读取</Button>
          </div>
        ) : !manual && !page ? <p className="py-4 text-muted-foreground">正在读取记忆…</p> :
          !rows.length ? <p className="py-4 text-muted-foreground">
            {manual ? '还没有手动记录。' : '本地暂无剧情记忆。可按译文编号手动添加。'}
          </p> : rows.map(row => {
            const n = row.id + 1
            const changed = edits.has(row.id)
            const restoring = !changed && savedIds.has(row.id)
            const context = 'source' in row ? row as MemoryPage['rows'][number] : undefined
            return (
              <div key={row.id} className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)_5rem] items-center gap-3 py-2">
                <div className="min-w-0">
                  <p className="truncate text-xs text-muted-foreground">#{n}　{context?.scene}　{context?.speaker}</p>
                  {context && <p className="line-clamp-2 text-[13px]" title={context.source}>{context.source}</p>}
                </div>
                <Input aria-label={'记忆 ' + n} maxLength={256} value={restoring ? '' : (edits.get(row.id) ?? row.text)}
                  placeholder={restoring ? '保存后恢复自动提取' : '此条已停用'}
                  disabled={!changed && edits.size >= maxEdits}
                  onChange={e => setNote(row.id, e.target.value)} />
                {changed ? <Button variant="ghost" size="sm" onClick={() => setNote(row.id, undefined)}>移除修正</Button> :
                  <span className="text-center text-xs text-muted-foreground">{restoring ? '待恢复' : '自动提取'}</span>}
              </div>
            )
          })}
      </div>
      <div className="flex items-center gap-2 border-t px-4 py-2 text-xs text-muted-foreground">
        <span className="mr-auto">{manual ? '手动记录' : '已保存的记忆'} · 共 {total.toLocaleString()} 条</span>
        <Button variant="ghost" size="icon" aria-label="上一页" disabled={!offset} onClick={() => setOffset(offset - limit)}>
          <ChevronLeft />
        </Button>
        <span>{offset / limit + 1} / {Math.max(1, Math.ceil(total / limit))}</span>
        <Button variant="ghost" size="icon" aria-label="下一页" disabled={offset + limit >= total} onClick={() => setOffset(offset + limit)}>
          <ChevronRight />
        </Button>
      </div>
    </section>
  )
}
