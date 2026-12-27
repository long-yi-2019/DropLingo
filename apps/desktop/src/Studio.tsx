import { useEffect, useState, type ReactNode } from 'react'
import {
  BookOpen, Check, ChevronRight, CircleHelp, Ellipsis, File, FolderOpen, FolderSearch,
  LibraryBig, ListX, PanelLeft, Pin, PinOff, Plus, Search, Settings, X,
} from 'lucide-react'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import type { Game, Mode } from './bridge'
import { describe, gameTitle, type LibraryEntry, type Shelf } from './library'
import { ThemePicker } from './theme'
import { Calico, type CalicoState } from './Calico'
import { Artwork } from './Artwork'
import { version as appVersion } from '../package.json'
import './shell.css'

const titleOf = { fast: '快速模式', quality: '质量模式', expert: '专家模式' }
const narrow = '(max-width: 979px)'

type ShellProps = {
  children: ReactNode
  game: Game | null
  mode: Mode
  shelf: Shelf
  configured: boolean
  busy: boolean
  locked: boolean
  actionsDisabled: boolean
  onSettings: () => void
  onHelp: () => void
  onClose: () => void
  select: (source: string | boolean, oldPath?: string) => void
  className: string
  cat?: CalicoState
  footer?: string
}

function Cover({ game, mode, shelf }: Pick<ShellProps, 'game' | 'mode' | 'shelf'>) {
  const name = game && gameTitle(game)
  const version = game?.compatibility?.version
  return <section className="studio-cover">
    {game && shelf.entries.some(e => !e.missing && e.path === game.path) &&
      <Artwork key={game.path} path={game.path} load={shelf.cover} banner />}
    <div>
      <h2 title={name ?? undefined} dir="auto">{name || 'DropLingo'}</h2>
      <p>{game ? <>
        {version && <span>{/^v/i.test(version) ? version : 'v' + version}</span>}
        <span>Ren’Py</span><span>{titleOf[mode]}</span>
      </> : <span>Ren’Py 游戏汉化</span>}</p>
    </div>
  </section>
}

function Entry({ entry, current, open, manage, load }: {
  load: Shelf['cover']
  entry: LibraryEntry, current: boolean, open: () => void, manage: () => void
}) {
  const seed = [...entry.name].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 7, 0)
  return <li className="shelf-entry" data-selected={current}>
    <button type="button" title={entry.path} aria-label={'打开 ' + entry.name} aria-current={current}
      className="shelf-open" onClick={open}>
      <span className={'book book-' + seed} aria-hidden="true">{Array.from(entry.name)[0]}
        {!!load && !entry.missing && <Artwork path={entry.path} load={load} />}
      </span>
      <span className="shelf-copy">
        <strong dir="auto">{entry.name}</strong>
        <small>{entry.pinned && <Pin size={12} aria-label="已置顶" />}{describe(entry)}</small>
      </span>
    </button>
    <button type="button" className="shelf-more" title="管理游戏" aria-label={'管理 ' + entry.name}
      onClick={manage}><Ellipsis size={17} /></button>
  </li>
}

function Library({ shelf, cat, game, select, busy, locked, onSettings, onHelp, onClose, actionsDisabled, closeDrawer }:
  Omit<ShellProps, 'className' | 'children' | 'mode' | 'configured'> & { closeDrawer: () => void }) {
  const [removing, setRemoving] = useState(false)
  const [query, setQuery] = useState<string | null>(null)
  const [menu, setMenu] = useState<'add' | { entry: LibraryEntry, action: 'info' | 'remove' | 'manage' }>()
  const entry = menu && menu !== 'add' ? menu.entry : undefined
  const clear = () => setMenu(undefined)
  const term = query?.trim().toLowerCase()
  const entries = term ? shelf.entries.filter(e => [e.name, e.path].some(s => s.toLowerCase().includes(term))) : shelf.entries
  const open = (path: string | boolean, oldPath?: string) => {
    clear()
    setQuery(null)
    closeDrawer()
    select(path, oldPath)
  }
  function inspect(e: LibraryEntry) {
    if (busy || locked) setMenu({ entry: e, action: 'info' })
    else if (e.missing) setMenu({ entry: e, action: 'manage' })
    else if (e.path === game?.path) closeDrawer()
    else open(e.path)
  }
  const noSwitch = busy || locked
  return <aside aria-label="游戏库" className="studio-shelf">
    <button type="button" className="shelf-add" disabled={noSwitch} onClick={() => {
      shelf.interact()
      setMenu('add')
    }}><Plus size={18} />添加游戏</button>
    <div className="shelf-heading">
      {query !== null ? <>
        <input type="search" value={query} autoFocus placeholder="搜索游戏" aria-label="搜索游戏"
          onChange={e => setQuery(e.target.value)} onKeyDown={e => {
            if (e.key === 'Escape') { e.stopPropagation(); setQuery(null) }
          }} />
        <button type="button" aria-label="关闭搜索" onClick={() => setQuery(null)}><X size={16} /></button>
      </> : <>
        <h2>游戏库</h2>
        <button type="button" title="搜索游戏" aria-label="搜索游戏" onClick={() => setQuery('')}><Search size={17} /></button>
      </>}
    </div>
    <div className="shelf-list">
      {entries.length ? <ul>{entries.map(e => <Entry key={e.path} entry={e} load={shelf.cover} current={e.path === game?.path}
        open={() => inspect(e)} manage={() => setMenu({ entry: e, action: 'manage' })} />)}</ul>
        : <div className="shelf-empty"><LibraryBig size={22} />
          <p>{term ? '未找到匹配的游戏' : '扫描后，游戏会出现在这里'}</p></div>}
    </div>
    <Calico state={cat} />
    <div className="shelf-bottom">
      <button type="button" disabled={busy} onClick={onHelp}><CircleHelp size={17} />使用帮助</button>
      <button type="button" disabled={actionsDisabled} onClick={onSettings}><Settings size={17} />设置</button>
    </div>
    {menu === 'add' && <Dialog title="添加游戏" description="选择游戏启动程序或所在目录。扫描只在本机进行。" onDismiss={clear}>
      <div className="shelf-actions">
        <Button disabled={noSwitch} onClick={() => open(false)}><File />选择游戏</Button>
        <Button disabled={noSwitch} variant="outline" onClick={() => open(true)}><FolderOpen />选择文件夹</Button>
      </div>
    </Dialog>}
    {entry && menu && menu !== 'add' && (menu.action === 'remove' ?
      <Dialog title="从游戏库移除？" description={'只移除「' + entry.name + '」的快捷记录。保留游戏、存档、补丁、译稿和用量记录。'} locked={removing} onDismiss={clear}>
        <div className="mt-5 flex justify-end gap-2">
          <Button variant="outline" disabled={removing} onClick={clear}>取消</Button>
          <Button variant="destructive" disabled={noSwitch || removing} onClick={async () => {
            setRemoving(true)
            const removed = await shelf.remove(entry)
            if (removed && entry.path === game?.path) onClose()
            setRemoving(false)
            clear()
          }}>{removing ? '正在移除…' : '确认移除'}</Button>
        </div>
      </Dialog> :
      <Dialog title={entry.name} description={entry.path} onDismiss={clear}>
        <p className="mt-3 text-muted-foreground">{[entry.version, describe(entry), entry.total + ' 条'].filter(Boolean).join(' · ')}</p>
        {menu.action === 'info' ? <p className="mt-4">当前任务或编辑结束后可以切换游戏。</p> : <>
          <div className="shelf-actions">
            <Button variant="outline" onClick={() => { clear(); void shelf.pin(entry) }}>
              {entry.pinned ? <><PinOff />取消置顶</> : <><Pin />置顶</>}
            </Button>
            <Button variant="outline" disabled={noSwitch} onClick={() => open(!/\.exe$/i.test(entry.path), entry.path)}>
              <FolderSearch />重新定位</Button>
            <Button variant="ghost" className="text-destructive" disabled={noSwitch}
              onClick={() => setMenu({ entry, action: 'remove' })}><ListX />从游戏库移除</Button>
          </div>
          <p className="mt-3 text-xs text-muted-foreground">重新定位只更新路径。移动后的游戏需重新关联旧译稿，费用记录按目录独立累计。</p>
        </>}
      </Dialog>)}
  </aside>
}

export function Studio({ className, children, configured, mode, ...props }: ShellProps) {
  const { game, shelf } = props
  const [compact, setCompact] = useState(() => window.matchMedia?.(narrow).matches ?? false)
  const [shown, setShown] = useState(!compact)
  useEffect(() => {
    const size = window.matchMedia?.(narrow)
    function resize(e: MediaQueryListEvent) { setCompact(e.matches); setShown(!e.matches) }
    size?.addEventListener('change', resize)
    return () => size?.removeEventListener('change', resize)
  }, [])
  const drawer = compact && shown
  const closeDrawer = () => { if (compact) setShown(false) }
  const toggleLabel = shown ? '收起游戏库' : '展开游戏库'
  return <div className="studio" data-sidebar={shown} data-drawer={drawer}
    onKeyDown={e => { if (drawer && e.key === 'Escape' && !document.querySelector('[role="dialog"]')) closeDrawer() }}>
    <header className="studio-header">
      <h1><BookOpen size={27} strokeWidth={1.65} />DropLingo</h1>
      <button className="studio-icon" title={toggleLabel} aria-label={toggleLabel} aria-expanded={shown}
        onClick={() => setShown(!shown)}><PanelLeft size={18} /></button>
      <div className="studio-crumb"><span>游戏库</span><ChevronRight size={14} />
        <span>{game ? (game.name !== gameTitle(game) ? game.name : '游戏详情') : '添加游戏'}</span></div>
      <span className="studio-api" data-ready={configured}>{configured ? 'API 已配置' : 'API 未配置'}</span>
      {!shown && <>
        <button className="studio-icon" aria-label="使用帮助" onClick={props.onHelp} disabled={props.busy}><CircleHelp size={17} /></button>
        <button className="studio-icon" aria-label="设置" onClick={props.onSettings} disabled={props.actionsDisabled}><Settings size={17} /></button>
      </>}
      <ThemePicker />
    </header>
    {drawer && <button className="studio-mask" aria-label="关闭侧栏" tabIndex={-1} onClick={closeDrawer} />}
    {shown && <Library {...props} closeDrawer={closeDrawer} />}
    <div className={'studio-main ' + className} inert={drawer}>
      {shelf.error && <div className="studio-alert" role="status">{shelf.error}
        <button type="button" aria-label="关闭游戏库提示" onClick={shelf.dismiss}><X size={16} /></button>
      </div>}
      <Cover game={game} mode={mode} shelf={shelf} />
      {children}
      <footer className="studio-foot">
        <span><Check size={14} />{props.cat === 'translating' ? '每批校验后自动保存，已发请求可能计费' : game ? '任务原文、译文和术语保存在本机，删除记录不会卸载补丁。' : '游戏与补丁由本机读取'}</span>
        <span>{props.footer || 'DropLingo · ' + appVersion}</span>
      </footer>
    </div>
  </div>
}
