import { useEffect, useState } from 'react'
import { Search, SpellCheck, Upload, WandSparkles } from 'lucide-react'
import type { Bridge, FontCheck, FontInfo, FontSettings, FontState, Game } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { FontPreview } from './FontPreview'
import { describeError } from './workflow'

type Props = {
  api: Bridge
  game: Game
  dismiss: () => void
  applied: (message: string) => void
}

const categories = [['dialogue', '对白'], ['name', '姓名'], ['choice', '选项'], ['interface', '界面']] as const

function label(info: FontInfo) {
  const source = info.source === 'bundled' ? '内置' : info.source === 'custom' ? '本地' :
    info.source === 'system' ? '系统' : ''
  return info.name + (source ? ' · ' + source : '') + (!info.chinese && source ? '（中文有限）' : '')
}

function Coverage({ checks, fonts }: { checks: FontCheck[]; fonts: FontInfo[] }) {
  const missing = checks.filter(item => item.count > 0)
  const name = (font: string) => font === 'auto' ? '自动推荐' : fonts.find(info => info.font === font)?.name || font
  return (
    <div role="status" className="grid gap-1 text-[13px]">
      {missing.length ? missing.map(item => (
        <p key={item.font} className="text-amber-800">
          {name(item.font)}缺少 {item.count.toLocaleString()} 个字{item.missing && '，例如“' + item.missing + '”'}。
          {item.recommended && item.recommended !== item.font
            ? '建议改用' + name(item.recommended) + '。' : '请导入其他中文字体后重试。'}
        </p>
      )) : <p className="text-emerald-700">{checks.length ? '已检查的文字未发现缺字。' : '没有可检查的字体，请在游戏中确认。'}</p>}
    </div>
  )
}

export function FontSheet({ api, game, dismiss, applied }: Props) {
  const [state, setState] = useState<FontState>()
  const [search, setSearch] = useState('')
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [feedback, setFeedback] = useState('')
  const [checks, setChecks] = useState<FontCheck[]>()
  const blocked = game.compatibility?.level === 'blocked'

  useEffect(() => {
    let active = true
    api.fontState().then(
      result => { if (active) setState(result) },
      error => { if (active) setError(describeError(error, 'local')) },
    )
    return () => { active = false }
  }, [api])

  function clearFeedback() {
    setError('')
    setFeedback('')
    setChecks(undefined)
  }

  function change(settings: FontSettings) {
    if (!state) return
    clearFeedback()
    setState({ ...state, settings })
  }

  async function run(label: string, job: (current: FontState) => Promise<void>) {
    if (busy || !state) return
    clearFeedback()
    setBusy(label)
    try {
      await job(state)
    } catch (error) {
      setError(describeError(error, 'local'))
    } finally {
      setBusy('')
    }
  }

  function importFont() {
    return run('正在导入字体', async current => {
      const path = await api.chooseFont()
      if (!path) return
      const info = await api.inspectFont(path)
      if (!current.fonts.some(f => f.font === info.font)) setState({ ...current, fonts: [...current.fonts, info] })
      setSearch(info.name)
      setFeedback('已导入“' + info.name + '”，请在下方选择使用它的文字类别。')
    })
  }

  function recommend() {
    if (!state) return
    const next = { ...state.settings }
    for (const [key] of categories) next[key] = { ...next[key], font: 'auto' }
    change(next)
    setSearch('')
  }

  const query = search.trim().toLowerCase()
  const matches = state?.fonts.filter(f => (label(f) + ' ' + f.font).toLowerCase().includes(query)) ?? []
  const description = game.installed ? '请先退出游戏。应用后重启游戏即可生效，无需重新翻译。'
    : '偏好在安装补丁时生效。安装前仅检查示例文字。'
  return (
    <Dialog sheet title="字体设置" className="font-sheet w-[508px]" description={description} locked={!!busy} onDismiss={dismiss}>
      {state ? (
        <>
          <div className="-mx-1 min-h-0 grow overflow-y-auto px-1 pb-1">
            <FontPreview api={api} {...state} />
            <fieldset disabled={!!busy} className="mt-4 grid min-w-0 gap-2.5">
              <div className="flex items-center gap-2">
                <div className="relative grow">
                  <Search className="absolute top-2.5 left-2.5 size-4 text-muted-foreground" />
                  <input type="search" aria-label="搜索字体" placeholder="搜索字体" className="field w-full pl-8"
                    value={search} onChange={e => setSearch(e.target.value)} />
                </div>
                <Button variant="outline" size="sm" className="h-9 px-2.5" onClick={importFont} title="导入 TTF、OTF 或 TTC 字体文件">
                  <Upload />导入字体
                </Button>
                <Button variant="link" size="sm" className="px-1.5" onClick={recommend} title="全部类别改用自动推荐，保留字号比例">
                  <WandSparkles />自动推荐
                </Button>
              </div>
              {!matches.length && query && <p className="text-xs text-amber-800">没有匹配的字体，请更换关键词或导入字体。</p>}
              {feedback && <p role="status" className="text-[13px] text-accent-foreground">{feedback}</p>}
              {categories.map(([key, title]) => {
                const { settings, fonts } = state
                const { font, scale } = settings[key]
                const current = fonts.find(f => f.font === font)
                return (
                  <div key={key} className="grid grid-cols-[auto_minmax(0,1fr)_98px_42px] items-center gap-2.5">
                    <span className="font-medium">{title}</span>
                    <select aria-label={title + '字体'} className="field w-full truncate text-[13px]" value={font}
                      title={current?.font === 'original' ? current.name : current?.font}
                      onChange={e => change({ ...settings, [key]: { font: e.target.value, scale } })}>
                      <option value="auto">自动推荐</option>
                      {font !== 'auto' && !current && <option value={font}>未找到 · {font}</option>}
                      {current && !matches.includes(current) && <option value={font}>{label(current)}</option>}
                      {matches.map(item => <option key={item.font} value={item.font}>{label(item)}</option>)}
                    </select>
                    <input aria-label={title + '字号比例'} type="range" min="50" max="200" step="1"
                      className="w-full accent-primary" value={scale} aria-valuetext={scale + '%'}
                      onChange={e => change({ ...settings, [key]: { font, scale: Number(e.target.value) } })} />
                    <span className="text-right text-[13px] text-muted-foreground tabular-nums">{scale}%</span>
                  </div>
                )
              })}
            </fieldset>
            <p className="mt-3 text-xs leading-relaxed text-muted-foreground">
              支持 TTF、OTF、TTC。请保留本地字体文件。实际字号和字体以游戏样式为准。
            </p>
          </div>
          <div className="mt-3 grid shrink-0 gap-2 border-t pt-3">
            {checks && <Coverage checks={checks} fonts={state.fonts} />}
            {blocked && <p className="text-[13px] text-destructive">请先查看兼容性详情，解决写入问题后重试。</p>}
            {busy && <p role="status" className="text-muted-foreground">{busy}…</p>}
            {error && <p role="alert" className="text-destructive">{error}</p>}
            <div className="flex gap-3">
              <Button variant="outline" disabled={!!busy}
                onClick={() => run('正在检查缺字', async ({ settings }) => setChecks(await api.checkFonts(settings)))}>
                <SpellCheck />检查缺字
              </Button>
              <Button className="grow" disabled={!!busy || blocked} onClick={() => run('正在应用字体', async ({ settings }) => {
                await api.applyFonts(settings)
                applied(game.installed ? '已应用字体，重新启动游戏后生效。' : '已保存字体设置，安装补丁时生效。')
              })}>应用字体</Button>
            </div>
          </div>
        </>
      ) : error ? <p role="alert" className="mt-5 text-destructive">{error}</p> :
        <p role="status" className="mt-5 text-muted-foreground">正在读取字体…</p>}
    </Dialog>
  )
}
