import { useEffect, useRef, useState } from 'react'
import { BookOpen, ChevronDown, EyeOff, Languages, SlidersHorizontal } from 'lucide-react'
import type { Bridge, Calibration, Options, PreviewLine, Progress } from './bridge'
import { styles } from './Modes'
import './live.css'

// A preview lives for a single run. The regular progress state, library and job options
// never receive its text. Ignore messages left in the IPC queue after pausing or hiding.
export function useLive(api: Bridge) {
  const [visible, show] = useState(false)
  const [pending, wait] = useState(false)
  const [error, warn] = useState('')
  const [rows, replace] = useState<PreviewLine[]>([])
  const [following, follow] = useState(true)
  const active = useRef(false)
  const accept = useRef(false)
  const latest = useRef<PreviewLine[]>([])
  const frozen = useRef(false)
  const generation = useRef(0)

  function clear() {
    latest.current = []
    replace([])
    frozen.current = false
    follow(true)
  }
  function reset() {
    generation.current++
    active.current = accept.current = false
    clear()
    show(false)
    wait(false)
    warn('')
  }
  async function toggle() {
    if (pending) return
    const next = !visible
    if (!active.current) { show(next); return }
    const current = generation.current
    warn('')
    wait(true)
    if (!next) {
      accept.current = false
      show(false)
      clear()
    }
    try {
      await api.setPreview(next)
      if (generation.current !== current) return
      accept.current = next
      show(next)
    } catch {
      if (generation.current === current) warn(next ? '暂时无法显示译文，稍后可重试。' : '已隐藏译文，未能确认后台停止预览。')
    } finally {
      if (generation.current === current) wait(false)
    }
  }
  async function run(update: (p: Progress) => void, options: Options, resume: boolean, calibration?: Calibration) {
    const current = ++generation.current
    clear()
    active.current = true
    accept.current = visible
    function receive({ preview, ...stats }: Progress) {
      if (current !== generation.current) return
      if (accept.current && preview?.length) {
        latest.current = preview.slice(-8)
        if (!frozen.current) replace(latest.current)
      }
      update(stats)
    }
    try {
      if (visible) return await api.translate(receive, options, resume, calibration, true)
      return await (calibration ? api.translate(receive, options, resume, calibration) : api.translate(receive, options, resume))
    } finally {
      if (current === generation.current) reset()
    }
  }
  return {
    rows, visible, pending, error, following, toggle, run, reset,
    toggleFollow() {
      frozen.current = !frozen.current
      follow(!frozen.current)
      if (!frozen.current) replace(latest.current)
    },
  }
}
type Live = ReturnType<typeof useLive>
function Toggle({ label, enabled, change, disabled }: {
  label: string; enabled: boolean; change: () => void; disabled?: boolean
}) {
  return <button type="button" className="run-toggle" role="switch" aria-checked={enabled} disabled={disabled} onClick={change}>
    <span aria-hidden="true" />{label}
  </button>
}
export function RunPreferences({ live, options, setStyle }: {live: Live; options: Options; setStyle?: (s:string) => void}) {
  const [open, expand] = useState(false)
  return <section className="run-config">
    <div>
      <button type="button" aria-label="翻译配置" aria-expanded={open} onClick={() => expand(!open)}>
        <SlidersHorizontal size={15} />翻译配置<ChevronDown size={14} />
      </button>
      <span>{options.style} · {options.concurrency} 并发 · 每批最多 {options.batchSize} 条</span>
      <Toggle label="防剧透" enabled={!live.visible} change={live.toggle} />
    </div>
    {open && <div className="config-body">
      {setStyle && <div className="style-choices">{styles.map(s =>
        <button type="button" key={s} aria-pressed={s === options.style} onClick={() => setStyle(s)}>{s}</button>)}</div>}
      <p>{setStyle ? '风格用于本次翻译。' : '沿用当前任务的翻译配置。'}防剧透会隐藏实时译文和本轮术语，任务结束后自动重新开启。</p>
    </div>}
  </section>
}

const tabs = ['实时译文', '术语表', '问题记录'] as const
export function LivePanel({ live, options, progress }: { live: Live; options: Options; progress: Progress | null }) {
  const [tab, select] = useState<typeof tabs[number]>('实时译文')
  const [filter, search] = useState('')
  const table = useRef<HTMLDivElement>(null)
  const text = tab === tabs[0]
  const issues = tab === tabs[2]
  useEffect(() => {
    if (!live.visible) search('')
    const viewport = table.current
    if (!text || !live.following || !viewport) return
    function pinLastLine() {
      const grid = viewport?.querySelector('table')
      if (!viewport || !grid?.tHead) return
      // A raw scroll-to-bottom can leave half a line under the sticky header.
      // Spend the leftover space below the last whole row, unless a long
      // paragraph would leave most of the pane empty.
      let space = viewport.clientHeight - grid.tHead.getBoundingClientRect().height
      let tail = 0
      let offset = 0
      for (const row of Array.from(grid.tBodies[0].rows).reverse()) {
        const height = row.getBoundingClientRect().height
        if (height > space) {
          if (space > 0 && space <= 64) tail = Math.ceil(space) + 1
          break
        }
        space -= height
        offset = row.getBoundingClientRect().top - grid.tBodies[0].getBoundingClientRect().top
      }
      // scrollHeight rounds to pixels. Target the row boundary directly.
      grid.style.marginBottom = tail + 'px'
      viewport.scrollTop = tail ? offset : viewport.scrollHeight
    }
    pinLastLine()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(pinLastLine)
    observer.observe(viewport)
    return () => observer.disconnect()
  }, [text, live.visible, live.following, live.rows])
  const terms = tab === tabs[1] && live.visible
    ? options.terms.filter(t => !filter || (t.source + ' ' + t.target).toLowerCase().includes(filter.toLowerCase()))
    : []
  const recovery = progress?.recovery
  const waiting = !progress || progress.stage === 'publishing'
  return <section className="live-view" aria-label="翻译跟踪">
    <div className="live-nav">
      <nav aria-label="任务视图">{tabs.map(t =>
        <button key={t} type="button" aria-pressed={t === tab} onClick={() => select(t)}>{t}</button>)}</nav>
      {text && live.visible && <Toggle label="跟随最新" enabled={live.following} change={live.toggleFollow} />}
      <Toggle label="防剧透" enabled={!live.visible} disabled={live.pending || (!live.visible && waiting)} change={live.toggle} />
    </div>
    {live.error && <p role="alert">{live.error}</p>}
    {issues ? <div className="live-issues">
      <dl>{[['建议复查', progress?.flagged], ['校对修正', progress?.corrected], ['已修复', recovery?.repaired],
        ['等待补译', recovery?.queued], ['仍未解决', recovery?.unresolved]].map(([name, n]) =>
        <div key={name}><dt>{name}</dt><dd>{n ?? 0}</dd></div>)}</dl>
      <p>当前统计随任务更新。完成后可在结果页检查需要补译的条目。</p>
    </div> : !live.visible ? <div className="live-placeholder">
      <EyeOff size={25} /><strong>防剧透已开启</strong>
      <p>关闭防剧透后，可查看接下来保存的译文和本轮术语。</p>
    </div> : !text ? <div className="live-glossary">
      {options.terms.length > 0 && <input type="search" aria-label="搜索本轮术语" placeholder="搜索原文或译名" value={filter} onChange={e => search(e.target.value)} />}
      {terms.length ? <dl>{terms.slice(0, 100).map(t =>
        <div key={t.source}><dt>{t.source}</dt><dd>{t.target}</dd></div>)}</dl> :
        <div className="live-placeholder"><BookOpen size={22} />{filter ? '没有匹配的术语' : '当前任务未指定术语'}</div>}
      {terms.length > 100 && <p>显示前 100 条，可搜索更多译名。</p>}
    </div> : !live.rows.length ? <div className="live-placeholder">
      <Languages size={25} /><strong>等待下一批译文</strong><p>只显示通过校验并已保存的内容。</p>
    </div> : <div className="live-scroll" ref={table} tabIndex={0} aria-label="最近保存的译文">
      <table className="live-table">
        <thead><tr><th>角色</th><th>原文</th><th>简体中文</th></tr></thead>
        <tbody>{live.rows.map(line => <tr key={line.id}>
          <td>{line.speaker || '—'}</td><td dir="auto">{line.source}</td><td>{line.target}</td>
        </tr>)}</tbody>
      </table>
    </div>}
  </section>
}
