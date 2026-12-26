import { useEffect, useState } from 'react'
import { Timer } from 'lucide-react'
import type { Recovery } from './bridge'
import { cn } from './lib/utils'

export function RecoveryCounts({ recovery, live, className }: { recovery?: Recovery, live?: boolean, className?: string }) {
  if (!recovery) return null
  const { repaired, queued, unresolved } = recovery
  if (!live && !(repaired || queued || unresolved)) return null
  return (
    <span className={cn('inline-flex flex-wrap items-center gap-x-3 gap-y-1 text-[13px] text-muted-foreground tabular-nums', className)}>
      {(live || repaired > 0) && <span className={cn(repaired > 0 && 'text-emerald-700')}>自动修复 {repaired.toLocaleString()} 条</span>}
      {(live || queued > 0) && <span className={cn(queued > 0 && 'text-amber-800')}>待补译 {queued.toLocaleString()} 条</span>}
      {(live || unresolved > 0) && <span className={cn(unresolved > 0 && 'text-amber-800')}>保留原文 {unresolved.toLocaleString()} 条</span>}
    </span>
  )
}

// Only the backend can resume requests. The local clock just fills gaps between progress events.
export function Cooldown({ seconds }: { seconds: number }) {
  const [left, setLeft] = useState(seconds)
  useEffect(() => {
    if (seconds <= 0) return
    const until = performance.now() + seconds * 1000
    const timer = window.setInterval(() => {
      const remaining = Math.max(0, Math.ceil((until - performance.now()) / 1000))
      setLeft(remaining)
      if (!remaining) window.clearInterval(timer)
    }, 1000)
    return () => window.clearInterval(timer)
  }, [seconds])
  return (
    <p role="status" className="mt-3 flex items-center gap-2 rounded-lg bg-amber-50 px-3 py-2 text-[13px] text-amber-900 tabular-nums">
      <Timer className="size-4" />
      {left > 0 ? left + ' 秒后自动重试，可随时暂停任务。' : '等待服务恢复…'}
    </p>
  )
}
