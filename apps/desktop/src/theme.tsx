import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Check, Monitor, Moon, Sun } from 'lucide-react'
import './theme.css'

const choices = [
  { value: 'night', label: '黑夜模式', icon: Moon },
  { value: 'day', label: '白天模式', icon: Sun },
  { value: 'system', label: '跟随系统', icon: Monitor },
] as const
type Theme = typeof choices[number]['value']
type Palette = Exclude<Theme, 'system'>
const storageKey = 'droplingo.theme'

function readTheme(): Theme {
  try {
    const stored = localStorage.getItem(storageKey)
    if (stored === 'day' || stored === 'system') return stored
  } catch {
    // An unavailable webview profile should not prevent opening a game.
  }
  return 'night'
}

function usePalette(theme: Theme) {
  const [palette, setPalette] = useState<Palette>('night')
  useLayoutEffect(() => {
    const query = theme === 'system' ? window.matchMedia?.('(prefers-color-scheme: dark)') : undefined
    function apply() {
      const color = theme === 'day' || query?.matches === false ? 'day' : 'night'
      // Apply to the root so portalled dialogs and sheets inherit the same theme.
      document.documentElement.dataset.theme = color
      setPalette(color)
    }
    apply()
    query?.addEventListener('change', apply)
    return () => query?.removeEventListener('change', apply)
  }, [theme])
  return palette
}

export function ThemePicker() {
  const [theme, setTheme] = useState(readTheme)
  const [open, setOpen] = useState(false)
  const group = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const menu = useRef<HTMLDivElement>(null)
  const id = useId()
  const Icon = usePalette(theme) === 'night' ? Moon : Sun

  useLayoutEffect(() => {
    if (!open) return
    menu.current?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus()
    function outside(event: PointerEvent) {
      if (!group.current?.contains(event.target as Node)) setOpen(false)
    }
    document.addEventListener('pointerdown', outside)
    return () => document.removeEventListener('pointerdown', outside)
  }, [open])

  function close() {
    trigger.current?.focus()
    setOpen(false)
  }

  function select(value: Theme) {
    setTheme(value)
    try {
      localStorage.setItem(storageKey, value)
    } catch {
      // Keep this session's selection even if storage is blocked.
    }
    close()
  }

  function navigate(event: KeyboardEvent<HTMLDivElement>) {
    if (open && (event.key === 'Escape' || (event.key === 'Tab' && event.shiftKey))) {
      event.preventDefault()
      close()
      return
    }
    if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return
    event.preventDefault()
    if (!menu.current) {
      setOpen(true)
      return
    }
    const items = Array.from(menu.current.querySelectorAll('button'))
    const index = items.indexOf(document.activeElement as HTMLButtonElement)
    const delta = event.key === 'ArrowUp' ? -1 : 1
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
      : (index + delta + items.length) % items.length
    items[next]?.focus()
  }

  return (
    <div className="theme-picker" ref={group} onKeyDown={navigate} onBlur={e => {
      if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) setOpen(false)
    }}>
      <button type="button" className="theme-trigger" aria-label="切换主题" title="切换主题"
        ref={trigger} aria-expanded={open} aria-haspopup="menu" aria-controls={open ? id : undefined}
        onClick={() => setOpen(value => !value)}>
        <Icon aria-hidden="true" size={19} />
      </button>
      {open && <div ref={menu} id={id} role="menu" aria-label="外观主题" className="theme-menu">
        {choices.map(({ value, label, icon: Glyph }) =>
          <button key={value} type="button" role="menuitemradio" tabIndex={-1}
            aria-checked={value === theme} onClick={() => select(value)}>
            <Glyph aria-hidden="true" size={16} />
            {label}
            {value === theme && <Check aria-hidden="true" size={15} />}
          </button>)}
      </div>}
    </div>
  )
}
