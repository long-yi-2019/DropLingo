import { useEffect, useEffectEvent, useRef, useState } from 'react'
import type { Game } from './bridge'
import type { View } from './workflow'

export type LibraryEntry = {
  name: string
  version: string
  path: string
  pinned: boolean
  missing: boolean
  status: 'scanned' | 'paused' | 'completed' | 'installed' | 'translating' | 'failed'
  done: number
  total: number
}
export type Library = { entries: LibraryEntry[], lastPath: string | null }

export type LibraryCover = { kind: 'cover' | 'icon', src: string, fallbackSrc?: string }
export interface LibraryApi {
  cover?(path: string): Promise<LibraryCover | null>
  list(): Promise<Library>
  remember(entry: LibraryEntry, previousPath: string | null): Promise<Library>
  pin(path: string, pinned: boolean): Promise<Library>
  remove(path: string): Promise<Library>
}

export function gameTitle(game: Game) {
  return game.compatibility?.title?.trim() || game.name
}

export function summarize(game: Game): LibraryEntry {
  const tasks = game.tasks ?? []
  const paused = tasks.find(t => !t.installed && t.compatible && t.stage !== 'complete' && (t.done > 0 || t.stage === 'translating'))
  const finished = tasks.find(t => t.sourceMatches && (t.installed || t.stage === 'complete'))
  const status = game.tasksUnavailable || game.compatibility?.level === 'blocked' ? 'failed'
    : game.installed ? 'installed' : paused ? 'paused' : finished ? 'completed' : 'scanned'
  const task = game.installed ? tasks.find(t => t.installed) : paused ?? finished
  return {
    path: game.path, name: gameTitle(game), version: game.compatibility?.version ?? '',
    missing: false, pinned: false, status, done: task?.done ?? 0, total: task?.total ?? game.count,
  }
}

export function describe(entry: LibraryEntry) {
  if (entry.missing) return '路径失效'
  const progress = entry.total ? ' · ' + Math.floor(entry.done / entry.total * 100) + '%' : ''
  return {
    paused: '可继续' + progress, translating: '翻译中' + progress,
    completed: '已完成', installed: '已安装', scanned: '已扫描', failed: '需检查',
  }[entry.status]
}

// The shelf is a disposable index. It never replaces the actual game scan or the
// current task. The startup read must not steal focus after a drop or a click.
export function useLibrary(api: LibraryApi | undefined, view: View, onRestore: (path: string) => void) {
  const [items, setItems] = useState<LibraryEntry[]>([])
  const [error, setError] = useState('')
  const interacted = useRef(false)
  const writes = useRef(Promise.resolve(true))
  const last = useRef('')
  const started = useRef(false)
  const restore = useEffectEvent(onRestore)
  const interact = () => { interacted.current = true }

  useEffect(() => {
    if (!api) return
    let disposed = false
    void api.list().then(result => {
      if (disposed || started.current) return
      setItems(result.entries)
      const selected = result.entries.find(e => e.path === result.lastPath)
      if (!interacted.current && selected && !selected.missing) restore(selected.path)
    }, () => {
      if (!disposed && !started.current) setError('游戏库暂时无法读取，仍可选择游戏。')
    })
    return () => { disposed = true }
  }, [api])

  // Serialize mutations including pin/remove, so a late scan result cannot
  // re-insert a removed game or overwrite the latest selection.
  function mutate(action: (service: LibraryApi) => Promise<Library>) {
    if (!api) return
    started.current = true
    writes.current = writes.current.then(async () => {
      try {
        const state = await action(api)
        setItems(state.entries)
        setError('')
        return true
      } catch (reason) {
        setError('游戏库写入失败。' + (reason instanceof Error ? reason.message : '请重试。'))
        return false
      }
    })
    return writes.current
  }

  function scanned(game: Game, previousPath: string | null) {
    const snapshot = summarize(game)
    last.current = JSON.stringify(snapshot)
    mutate(service => service.remember(snapshot, previousPath))
  }

  // Only stable scan/task transitions go to SQLite, never the live progress stream.
  const settled = view.kind === 'ready' || view.kind === 'done' ? view.game : null
  const synchronize = useEffectEvent((g: Game) => {
    if (last.current && last.current !== JSON.stringify(summarize(g))) scanned(g, null)
  })
  useEffect(() => { if (settled) synchronize(settled) }, [settled])

  const entries = view.kind === 'translating' ? items.map(entry => entry.path !== view.game.path ? entry : {
    ...entry, status: 'translating' as const, done: view.progress?.done ?? entry.done,
    total: view.progress?.total || entry.total,
  }) : items
  return {
    cover: api?.cover, entries, error, dismiss: () => setError(''), interact, scanned,
    pin: (e: LibraryEntry) => mutate(service => service.pin(e.path, !e.pinned)),
    remove: (e: LibraryEntry) => mutate(service => service.remove(e.path)),
  }
}

export type Shelf = ReturnType<typeof useLibrary>
