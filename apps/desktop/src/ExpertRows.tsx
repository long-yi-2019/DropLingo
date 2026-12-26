import { useEffect, useRef, useState } from 'react'
import { CircleAlert, ChevronLeft, ChevronRight, LockKeyhole, MessagesSquare, RefreshCw, Search } from 'lucide-react'
import type { Bridge, Filter, Page, Query, Row } from './bridge'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'
import { cn } from './lib/utils'

const rowHeight = 64
const qualityFilters = { flagged: '需复查', refused: '拒译与格式异常', corrected: '已修正' }
const filters = { all: '全部状态', pending: '未翻译', done: '已翻译', locked: '已锁定', ...qualityFilters }
const initial: Query = { query: '', filter: 'all', scene: '', offset: 0, limit: 100 }
const batchLimit = 64

type Props = {
  api: Bridge
  checks: boolean
  revision: number
  enabled: boolean
  onDraft: (dirty: boolean) => void
  save: (row: Row) => Promise<boolean>
  retranslate: (ids: number[]) => void
}

type ListProps = {
  rows: Row[]
  current?: number
  choose: (row: Row) => void
  ids: number[]
  toggle: (id: number) => void
  disabled: boolean
}

// Limit the DOM even on a full page of long dialogue. Keep a few rows outside
// the viewport to avoid revealing a blank gap when scrolling with the wheel.
function RowList({ rows, current, choose, ids, toggle, disabled }: ListProps) {
  const list = useRef<HTMLDivElement>(null)
  const [top, setTop] = useState(0)
  const [height, setHeight] = useState(540)
  useEffect(() => {
    if (!list.current || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(entries => setHeight(entries[0].contentRect.height))
    observer.observe(list.current)
    return () => observer.disconnect()
  }, [])
  const first = Math.max(0, Math.floor(top / rowHeight) - 3)
  const last = Math.ceil((top + height) / rowHeight) + 3
  return (
    <div ref={list} className="min-h-0 grow overflow-y-auto" onScroll={e => setTop(e.currentTarget.scrollTop)}>
      <div style={{ height: rows.length * rowHeight, paddingTop: first * rowHeight }}>
        {rows.slice(first, last).map(row => {
          const selected = row.id === current
          const checked = ids.includes(row.id)
          return (
            <div key={row.id} style={{ height: rowHeight }}
              className={cn('flex items-center gap-3 border-b border-l-[3px] border-l-transparent px-3 hover:bg-background',
                selected && 'border-l-primary bg-accent hover:bg-accent')}>
              <input type="checkbox" aria-label={'选择第 ' + (row.id + 1) + ' 条'} checked={checked}
                disabled={row.locked || disabled || (!checked && ids.length >= batchLimit)} onChange={() => toggle(row.id)} />
              <button className="flex min-w-0 grow items-center gap-2 text-left" aria-pressed={selected}
                disabled={disabled} onClick={() => choose(row)}>
                <span className="min-w-0 grow">
                  <span className="block truncate">
                    {row.speaker && <span className="mr-2 text-[13px] text-primary">{row.speaker}</span>}
                    {row.source}
                  </span>
                  <span className={cn('mt-1 block truncate text-[13px] text-muted-foreground', !row.target && 'text-slate-400')}>
                    {row.target || '待翻译'}
                  </span>
                </span>
                {row.issue && <CircleAlert className="size-4 text-amber-600" aria-label="需复查" />}
                {row.locked && <LockKeyhole className="size-4 text-muted-foreground" aria-label="已锁定" />}
              </button>
            </div>
          )
        })}
      </div>
    </div>
  )
}

function Context({ api, id }: { api: Bridge, id: number }) {
  const [lines, setLines] = useState<string[]>()
  useEffect(() => {
    let live = true
    api.context(id).then(
      data => { if (live) setLines(data) },
      error => { if (live) setLines([error.message]) },
    )
    return () => { live = false }
  }, [api, id])
  return (
    <div className="space-y-1.5 text-[13px] text-muted-foreground">
      <h3 className="flex items-center gap-1.5 text-sm font-semibold text-foreground"><MessagesSquare className="size-4" />上下文</h3>
      {lines?.map((line, i) => <p key={i} className={line.startsWith('▶') ? 'text-primary' : ''}>{line}</p>)}
    </div>
  )
}

export function ExpertRows({ api, checks, enabled, revision, onDraft, save, retranslate }: Props) {
  const [query, setQuery] = useState<Query>(checks ? { ...initial, filter: 'flagged' } : initial)
  const [text, setText] = useState('')
  const [scenes, setScenes] = useState<string[]>([])
  const [page, setPage] = useState<Page>()
  const [error, setError] = useState('')
  const [ids, setIds] = useState<number[]>([])
  const [draft, setDraft] = useState<Row>()
  const [active, setActive] = useState<number>()
  const row = page?.rows.find(r => r.id === active) ?? page?.rows[0]
  const current = draft ?? row
  const pages = Math.max(1, Math.ceil((page?.total ?? 0) / query.limit))
  const number = 1 + query.offset / query.limit
  const position = useRef<number | undefined>(undefined)
  const label = checks ? '搜索原文、译文或问题' : '搜索原文或译文'
  const unlocked = page?.rows.filter(row => !row.locked).map(row => row.id) ?? []
  const selected = ids.length > 0 && ids.length === Math.min(unlocked.length, batchLimit)

  useEffect(() => {
    let live = true
    api.scenes().then(
      data => { if (live) setScenes(data) },
      error => { if (live) setError(error.message) },
    )
    return () => { live = false }
  }, [api])

  useEffect(() => {
    let live = true
    api.rows(query).then(data => {
      if (!live) return
      if (!data.rows.length && query.offset > 0) {
        setQuery({ ...query, offset: Math.max(0, Math.ceil(data.total / query.limit) - 1) * query.limit })
        return
      }
      setPage(data)
      setIds([])
      setActive(position.current)
    }, error => { if (live) setError(error.message) })
    return () => { live = false }
  }, [api, query, revision])

  function search(change: Partial<Query>) {
    if (draft) return
    setError('')
    setPage(undefined)
    setIds([])
    position.current = undefined
    setQuery({ ...query, offset: 0, query: text, ...change })
  }

  function edit(value?: Row) {
    const changed = value != null && (row?.target !== value.target || row?.locked !== value.locked)
    setDraft(changed ? value : undefined)
    onDraft(changed)
  }

  return (
    <div className="grid min-h-0 grid-cols-[minmax(0,1.55fr)_minmax(280px,1fr)] gap-3">
      <section className="flex min-h-0 flex-col rounded-xl border bg-card shadow-card">
        <form className="flex gap-2 border-b p-2.5" onSubmit={e => { e.preventDefault(); search({}) }}>
          <div className="relative min-w-0 grow">
            <Input className="h-9 pr-9" aria-label={label} type="search" placeholder={label}
              value={text} disabled={!!draft} onChange={e => setText(e.target.value)} />
            <Button size="icon" variant="ghost" className="absolute top-0 right-0" disabled={!!draft} aria-label="搜索"><Search /></Button>
          </div>
          <select aria-label="章节" className="field max-w-[26%]" value={query.scene} disabled={!!draft}
            onChange={e => search({ scene: e.target.value })}>
            <option value="">全部章节</option>
            {scenes.filter(Boolean).map(scene => <option key={scene}>{scene}</option>)}
          </select>
          <select aria-label="筛选状态" className="field max-w-[26%]" value={query.filter} disabled={!!draft}
            onChange={e => search({ filter: e.target.value as Filter })}>
            {Object.entries(checks ? qualityFilters : filters).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </form>
        {error && <p role="alert" className="px-4 py-2 text-destructive">{error}</p>}
        {page?.rows.length ? (
          <RowList rows={page.rows} current={row?.id} ids={ids} disabled={!!draft}
            choose={row => { setActive(row.id); position.current = row.id }}
            toggle={id => setIds(ids.includes(id) ? ids.filter(n => n !== id) : [...ids, id])} />
        ) : (
          <p className="m-auto text-muted-foreground">{error ? '' : !page ? '正在读取…' :
            query.filter === 'refused' && !query.query && !query.scene ? '暂无拒译或格式异常' :
            checks && !query.query && !query.scene ? query.filter === 'flagged' ? '暂无待复查译文' : '暂无自动修正的译文' :
              '没有符合条件的条目'}</p>
        )}
        <div className="flex items-center gap-1 border-t px-2 py-1 text-xs tabular-nums">
          {checks && <Button size="sm" variant="ghost" className="px-2" disabled={!!draft || !unlocked.length}
            onClick={() => setIds(selected ? [] : unlocked.slice(0, batchLimit))} title="选择本页前 64 条未锁定译文">
            {selected ? '取消选择' : unlocked.length > batchLimit ? '选前 64 条' : '选择本页'}
          </Button>}
          <Button size="sm" variant="link" disabled={!enabled || !!draft || !ids.length} className="mr-auto px-2"
            onClick={() => retranslate(ids)} title="每次最多重译 64 条">
            <RefreshCw />重译选中{ids.length ? ' (' + ids.length + ')' : ''}
          </Button>
          <Button variant="ghost" size="icon" aria-label="上一页" disabled={!!draft || number <= 1}
            onClick={() => search({ offset: query.offset - query.limit })}><ChevronLeft /></Button>
          <form className="flex items-center gap-1" title={(page?.total ?? 0).toLocaleString() + ' 条'}
            onSubmit={e => {
              e.preventDefault()
              const value = Number(new FormData(e.currentTarget).get('number'))
              if (Number.isInteger(value) && value >= 1 && value <= pages) search({ offset: (value - 1) * query.limit })
            }}>
            {pages > 1 ? <input key={number} name="number" aria-label="跳至页码" title="输入页码后按回车"
              className="h-6 w-12 rounded border text-center" inputMode="numeric" pattern="[0-9]+" disabled={!!draft}
              defaultValue={number} onBlur={e => { e.currentTarget.value = String(number) }} /> : number}
            <span>/ {pages}</span>
          </form>
          <Button variant="ghost" size="icon" aria-label="下一页" disabled={!!draft || number >= pages}
            onClick={() => search({ offset: query.offset + query.limit })}><ChevronRight /></Button>
        </div>
      </section>
      <aside className="min-h-0 space-y-3 overflow-y-auto rounded-xl border bg-card p-4 shadow-card">
        {current ? (
          <>
            <div className="flex items-center gap-2 text-[13px] text-muted-foreground">
              <span className="shrink-0 font-semibold text-primary">#{current.id + 1}</span>
              <span className="truncate" title={current.scene}>{current.scene}</span>
              {current.ambiguous && <span className="ml-auto shrink-0 text-amber-700">多处出现</span>}
            </div>
            <p className="whitespace-pre-wrap">{current.source}</p>
            {current.issue && <p className="rounded-lg bg-amber-50 px-3 py-1.5 text-[13px] text-amber-900">{current.issue}</p>}
            {checks && current.ambiguous && !current.issue && (
              <p className="rounded-lg bg-amber-50 px-3 py-1.5 text-[13px] text-amber-900">
                这句原文在多处出现，请核对不同语境是否适合同一译法。
              </p>
            )}
            {current.originalTarget && (
              <div className="rounded-lg bg-background px-3 py-2 text-[13px]">
                <div className="flex items-center justify-between gap-2 text-muted-foreground">
                  自动修改前
                  <Button size="sm" variant="link" className="h-6 px-1 text-[13px]"
                    disabled={!!draft || current.target === current.originalTarget}
                    onClick={() => edit({ ...current, target: current.originalTarget })}>还原原译文</Button>
                </div>
                <p className="mt-1 whitespace-pre-wrap">{current.originalTarget}</p>
              </div>
            )}
            <textarea className="field block w-full" aria-label="译文" rows={3} value={current.target}
              placeholder="输入简体中文译文" onChange={e => edit({ ...current, target: e.target.value })} />
            <div className="flex items-center gap-1 border-b pb-3">
              <label className="mr-auto flex items-center gap-1.5 text-[13px] whitespace-nowrap">
                <input type="checkbox" checked={current.locked} onChange={e => edit({ ...current, locked: e.target.checked })} />
                锁定译文
              </label>
              {draft && <Button variant="ghost" size="sm" className="px-1.5" onClick={() => edit()}>还原</Button>}
              {query.filter === 'refused' && !draft
                ? <Button size="sm" className="px-2" onClick={() => save(current)}>确认保留</Button>
                : <Button size="sm" className="px-2" disabled={!draft?.target.trim()}
                  onClick={async () => { if (draft && await save(draft)) edit() }}>保存译文</Button>}
            </div>
            <Context key={current.id} api={api} id={current.id} />
          </>
        ) : <p className="text-muted-foreground">选择条目以查看上下文</p>}
      </aside>
    </div>
  )
}
