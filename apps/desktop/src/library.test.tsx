import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import App from './App'
import { version } from '../package.json'
import { bridge, type Bridge, type Game } from './bridge'
import type { Library, LibraryApi, LibraryEntry } from './library'

const first: Game = { path: 'D:/games/one', name: 'Night Train', count: 20, installed: false, warnings: [] }
const second = { ...first, path: 'D:/games/two', name: 'Silver Moon' }
const row = (g: Game): LibraryEntry => ({
  path: g.path, name: g.name, version: '1.0', missing: false, pinned: false, status: 'scanned', done: 0, total: g.count,
})
const initial: Library = { entries: [row(first), row(second)], lastPath: first.path }
const button = (name: string) => screen.getByRole('button', { name })
const side = () => within(screen.getByRole('complementary', { name: '游戏库' }))

function mount(start: Library, overrides: Partial<Bridge> = {}, lib: Partial<LibraryApi> = {}) {
  let db = start
  const scan = vi.fn(async (path: string) => path === first.path ? first : { ...second, path })
  const translate = vi.fn<Bridge['translate']>()
  const api: Bridge = {
    ...bridge, scan, translate, memorySources: async () => [], onDrop: async () => () => {},
    getSettings: async () => ({ model: 'demo', baseUrl: 'http://localhost', configured: true, hasKey: true, rememberKey: false }),
    chooseGame: async () => first.path, ...overrides,
  }
  const library: LibraryApi = {
    list: vi.fn(async () => db),
    remember: vi.fn(async (entry, previousPath) => {
      db = { entries: [entry, ...db.entries.filter(e => e.path !== entry.path && e.path !== previousPath)], lastPath: entry.path }
      return db
    }),
    pin: vi.fn(async (path, pinned) => ({ ...db, entries: db.entries.map(e => e.path === path ? { ...e, pinned } : e) })),
    remove: vi.fn(async path => ({ entries: db.entries.filter(e => e.path !== path), lastPath: null })),
    ...lib,
  }
  render(<App api={api} library={library} />)
  return { user: userEvent.setup(), scan, library, translate }
}

it('shows the build version on the empty shelf', async () => {
  mount({ entries: [], lastPath: null })
  expect(await screen.findByText('DropLingo · ' + version)).toBeTruthy()
})

it('opens the last game locally, searches and pins without running a translation', async () => {
  const { user, scan, library, translate } = mount(initial)
  await waitFor(() => expect(scan).toHaveBeenCalledWith(first.path, expect.any(Function)))
  await user.click(button('搜索游戏'))
  await user.type(screen.getByRole('searchbox', { name: '搜索游戏' }), 'moon')
  expect(side().queryByText(first.name)).toBeNull()
  await user.click(button('管理 Silver Moon'))
  await user.click(button('置顶'))
  await waitFor(() => expect(library.pin).toHaveBeenCalledWith(second.path, true))
  await user.click(button('打开 Silver Moon'))
  await waitFor(() => expect(scan).toHaveBeenCalledTimes(2))
  expect(translate).not.toHaveBeenCalled()
})

it('imports with a local scan, and removes only the index after explicit confirmation', async () => {
  const clearTask = vi.fn(), uninstall = vi.fn()
  const { user, library } = mount({ entries: [], lastPath: null }, { clearTask, uninstall })
  await user.click(button('选择文件夹'))
  await waitFor(() => expect(library.remember).toHaveBeenCalledWith(expect.objectContaining({
    path: first.path, status: 'scanned', total: 20,
  }), null))
  await user.click(button('管理 Night Train'))
  await user.click(button('从游戏库移除'))
  expect(library.remove).not.toHaveBeenCalled()
  await user.click(button('确认移除'))
  await waitFor(() => expect(library.remove).toHaveBeenCalledWith(first.path))
  expect(side().queryByText(first.name)).toBeNull()
  expect(clearTask).not.toHaveBeenCalled()
  expect(uninstall).not.toHaveBeenCalled()
})

it('keeps a missing game until a successful replacement scan, and never scans missing paths on launch', async () => {
  const chooseGame = vi.fn().mockResolvedValueOnce(null).mockResolvedValueOnce('D:/games/new')
  const { user, scan, library } = mount({ entries: [{ ...row(first), missing: true }], lastPath: first.path }, { chooseGame })
  await screen.findByText('路径失效')
  expect(scan).not.toHaveBeenCalled()
  for (let i = 0; i < 2; i++) {
    await user.click(button('管理 Night Train'))
    await user.click(button('重新定位'))
    if (!i) expect(library.remember).not.toHaveBeenCalled()
  }
  await waitFor(() => expect(library.remember).toHaveBeenCalledWith(
    expect.objectContaining({ path: 'D:/games/new' }), first.path))
})

it('keeps the active game selected when browsing another entry while translating', async () => {
  const { user, scan, translate } = mount(initial)
  translate.mockImplementation(async update => {
    update({ done: 10, total: 20, stage: 'translating' })
    return new Promise(() => {})
  })
  await screen.findByRole('button', { name: '管理 Night Train' })
  await waitFor(() => expect(button('开始汉化')).toBeEnabled())
  await user.click(button('开始汉化'))
  await user.click(button('打开 Silver Moon'))
  expect(screen.getByRole('dialog')).toHaveTextContent(second.path)
  expect(scan).toHaveBeenCalledTimes(1)
  await user.keyboard('{Escape}')
  expect(side().getByText(/翻译中.*50%/)).toBeVisible()
})

it('does not let a slow initial list replace an explicitly selected game', async () => {
  let release!: (v: Library) => void
  const list = () => new Promise<Library>(resolve => { release = resolve })
  const { user, scan } = mount(initial, { chooseGame: async () => second.path }, { list })
  await user.click(button('选择文件夹'))
  await waitFor(() => expect(scan).toHaveBeenCalledTimes(1))
  await act(async () => release(initial))
  expect(scan).toHaveBeenCalledTimes(1)
  expect(button('打开 Silver Moon')).toHaveAttribute('aria-current', 'true')
})

it('shows a non-blocking notice on index failure and keeps game controls usable', async () => {
  const { user } = mount({ entries: [], lastPath: null }, {}, { remember: async () => { throw Error('busy') } })
  await user.click(button('选择文件夹'))
  expect(await screen.findByText(/游戏库.*写入失败/)).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
})

it('keeps the removal dialog locked while the write is pending', async () => {
  let release!: (v: Library) => void
  const remove = () => new Promise<Library>(resolve => { release = resolve })
  const { user } = mount(initial, {}, { remove })
  await user.click(await screen.findByRole('button', { name: '管理 Night Train' }))
  await user.click(button('从游戏库移除'))
  await user.click(button('确认移除'))
  await user.keyboard('{Escape}')
  expect(screen.getByRole('dialog')).toBeVisible()
  await act(async () => release({ entries: [row(second)], lastPath: null }))
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
})

it('preserves the previous path if the replacement needs a rescan', async () => {
  const scan = vi.fn<Bridge['scan']>().mockRejectedValueOnce(new Error('文件暂不可用')).mockResolvedValue(second)
  const { user, library } = mount({ entries: [row(first)], lastPath: null }, {
    scan, chooseGame: async () => second.path,
  })
  await user.click(await screen.findByRole('button', { name: '管理 Night Train' }))
  await user.click(button('重新定位'))
  await user.click(await screen.findByRole('button', { name: '重新扫描' }))
  await waitFor(() => expect(library.remember).toHaveBeenCalledWith(expect.objectContaining({ path: second.path }), first.path))
})

it('keeps an installed patch visible when another mode has a draft', async () => {
  const { summarize } = await import('./library')
  const { initialOptions } = await import('./Modes')
  const task = { options: initialOptions('fast'), compatible: true, installed: false, sourceMatches: true,
    done: 3, total: 20, promptVersion: null, promptMatches: true, flagged: 0 }
  expect(summarize({ ...first, installed: true, tasks: [task, { ...task, options: initialOptions('quality'),
    installed: true, done: 20 }] })).toMatchObject({ status: 'installed', done: 20 })
  expect(summarize({ ...first, tasks: [{ ...task, done: 0 }] })).toMatchObject({ status: 'scanned' })
})

it('resolves local artwork independently and never puts a square game icon on the banner', async () => {
  const image = 'data:image/png;base64,AA=='
  const { user } = mount(initial, {}, { cover: async path => ({
    kind: path === first.path ? 'cover' : 'icon', src: image,
  }) })
  await waitFor(() => expect(button('打开 Night Train').querySelector('img')).toHaveAttribute('src', image))
  expect(document.querySelector('.studio-cover img')).toHaveAttribute('src', image)
  await user.click(button('打开 Silver Moon'))
  await waitFor(() => expect(button('打开 Silver Moon')).toHaveAttribute('aria-current', 'true'))
  expect(button('打开 Silver Moon').querySelector('img')).toHaveAttribute('src', image)
  expect(document.querySelector('.studio-cover img')).toBeNull()
})

it('rejects remote local artwork URLs and falls back if the thumbnail cannot be read', async () => {
  const { user } = mount(initial, {}, { cover: async path => {
    if (path !== first.path) throw Error('offline')
    return { kind: 'cover', src: 'https://example.invalid/cover.jpg' }
  } })
  await screen.findByRole('button', { name: '开始汉化' })
  expect(button('打开 Night Train')).toHaveTextContent('N')
  expect(document.querySelector('img[src^="http"]')).toBeNull()
  await user.click(button('打开 Silver Moon'))
  expect(button('打开 Silver Moon').querySelector('img')).toBeNull()
})

it('uses a local fallback for an undecodable declared cover, then returns to the book on double failure', async () => {
  const src = 'data:image/webp;base64,AACD'
  const fallbackSrc = 'data:image/png;base64,CCE='
  mount(initial, {}, { cover: async () => ({ kind:'cover', src, fallbackSrc }) })
  const art = () => button('打开 Night Train').querySelector('img')
  await waitFor(() => expect(art()).toHaveAttribute('src', src))
  fireEvent.error(art()!)
  expect(art()).toHaveAttribute('src', fallbackSrc)
  fireEvent.error(art()!)
  expect(art()).toBeNull()
})
