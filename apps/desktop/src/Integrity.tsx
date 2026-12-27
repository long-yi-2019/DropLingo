import { useRef, useState } from 'react'
import { AlertTriangle, ArrowRight, Check, CircleDashed, LoaderCircle, RotateCw, ShieldCheck } from 'lucide-react'
import type { Bridge, Game, Integrity, Mode, Settings } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { hasFlow } from './DataFlow'
import { DisplayCheck } from './DisplayCheck'
import { TranslationStateReport } from './TranslationState'
import { describeError } from './workflow'

export function status(r: Integrity) {
  const p = r.playback
  const verified = r.translationState?.checked ? r.translationState : null
  if (r.missingKeys || p?.missing || r.repairable || verified?.repairable || verified?.missing) return '待处理'
  if (!p) return '未回放'
  if (!p.complete || !p.menu || !p.opening || !p.layouts) return '部分验证'
  return r.unmatched || p.italic || verified?.ineffective || verified?.risks ? '有提示' : '抽查通过'
}

function Item({ title, detail, state }: { title: string, detail: string, state: 'good' | 'warn' | 'unknown' }) {
  const Icon = state === 'good' ? Check : state === 'warn' ? AlertTriangle : CircleDashed
  return <li className="flex gap-3 py-3">
    <Icon className={state === 'good' ? 'size-4 shrink-0 text-emerald-700' : state === 'warn'
      ? 'size-4 shrink-0 text-amber-700' : 'size-4 shrink-0 text-muted-foreground'} />
    <div><h3 className="font-medium leading-4">{title}</h3>
      <p className="mt-1.5 text-[13px] leading-5 text-muted-foreground">{detail}</p></div>
  </li>
}

export function IntegritySheet({ api, game, mode, settings, dismiss, update }: {
  api: Bridge, game: Game, mode: Mode | null, settings: Settings | null,
  dismiss: () => void, update: (report?: Integrity, refresh?: boolean) => void,
}) {
  const [result, setResult] = useState(game.integrity)
  const [error, setError] = useState('')
  const [fixed, setFixed] = useState<number>()
  const [busy, setBusy] = useState('')
  const [confirm, setConfirm] = useState<'local' | 'display' | 'paid' | null>(null)
  const [drafts, setDrafts] = useState(new Map<string, string>())
  const [discard, setDiscard] = useState(false)
  const running = useRef(false)
  async function go(page: number) {
    const data = result?.display
    if (!result || !data?.ticket || running.current || confirm) return
    running.current = true
    setBusy('正在读取界面文字')
    setError('')
    try {
      const next = await api.displayPage(data.ticket, page)
      setResult({ ...result, display: next })
    } catch (e) {
      setError(describeError(e, 'general'))
    } finally {
      setBusy('')
      running.current = false
    }
  }
  async function check(action: 'inspect' | 'local' | 'display' | 'paid' = 'inspect', edits: Record<string, string> = {}) {
    if (running.current) return
    const display = action === 'display' ? result?.display?.ticket : null
    if (action === 'display' && !display) return
    const ticket = action === 'paid' ? result?.ticket : null
    if (action === 'paid' && !ticket) return
    running.current = true
    setBusy(display ? '正在备份补丁、补全界面文字并复测' : action === 'local' ? '正在备份、修复并复测补丁' : ticket ? '正在补译并更新补丁' : '正在检查补丁和游戏显示')
    setError('')
    setFixed(undefined)
    setConfirm(null)
    if (!display) setResult(undefined)
    try {
      if (ticket) {
        setFixed(await api.repairVisible(ticket))
        setBusy('正在复测更新后的补丁')
      }
      const value = display ? await api.repairDisplays(mode, display, edits, result?.display?.page ?? 0)
        : action === 'local' ? await api.repairLookups(mode) : await api.inspectIntegrity(mode)
      if (!value.display?.missing) setDrafts(new Map())
      else if (display) setDrafts(previous => {
        const next = new Map(previous)
        for (const [key, text] of Object.entries(edits)) if (text.trim()) next.delete(key)
        return next
      })
      setResult(value)
      update(value, !!ticket || !!display)
    } catch (e) {
      setError(describeError(e, action === 'local' ? 'local' : 'general'))
      update(undefined, !!ticket || !!display)
    } finally {
      setBusy('')
      running.current = false
    }
  }
  const r = busy || discard ? undefined : result
  const p = r?.playback
  const flow = game.compatibility?.flow
  return <Dialog sheet title="汉化完整性检查" description="在本机核对译文并隔离回放开场。检查不会调用模型，也不会使用你的存档。"
    locked={!!busy} onDismiss={() => drafts.size ? setDiscard(true) : dismiss()}>
    {discard && <div role="alert" className="mt-5 space-y-3">
      <p>还有未提交的界面补译草稿，关闭后会丢失。</p>
      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={() => setDiscard(false)}>继续编辑</Button>
        <Button variant="destructive" onClick={dismiss}>放弃草稿并关闭</Button>
      </div>
    </div>}
    {busy && <div className="my-auto flex flex-col items-center gap-4 py-8" role="status">
      <LoaderCircle className="size-7 animate-spin text-primary" />{busy}…
      {busy !== '正在读取界面文字' && <Button variant="outline" onClick={() => { void api.cancel().catch(e => setError(describeError(e, 'general'))) }}>取消</Button>}
    </div>}
    {error && <p className="my-3 text-destructive" role="alert">{error}</p>}
    {!discard && !busy && !r && !error && <p className="my-5">当前补丁还没有检查记录。回放会在临时目录复制游戏资源，结束后清理。</p>}
    {!busy && fixed !== undefined && <p className="mt-4 rounded-md bg-accent p-3 text-sm" role="status">
      {fixed ? '已补译 ' + fixed + ' 条并重新生成补丁。' : '本轮没有合格的新译文，已保留原补丁。'}</p>}
    {r && <>
      <div className="mt-4 flex items-center gap-2 rounded-xl bg-accent px-4 py-3 text-base font-semibold">
        <ShieldCheck className="size-5 text-primary" />{status(r)}
        <span className="ml-auto text-sm font-normal">{(r.total - r.missingKeys).toLocaleString()} / {r.total.toLocaleString()} 条</span>
      </div>
      {r.display && <DisplayCheck data={r.display} inputs={drafts} setInputs={setDrafts} go={go} disabled={!!confirm && confirm !== 'display'}
        confirm={confirm === 'display'} setConfirm={open => setConfirm(open ? 'display' : null)}
        repair={edits => void check('display', edits)} />}
      <TranslationStateReport data={r.translationState} actions={{
        confirming: confirm === 'local', confirm: open => setConfirm(open ? 'local' : null),
        repair: () => void check('local'), disabled: confirm === 'paid' || confirm === 'display',
      }} />
      <ul className="mt-2 divide-y">
        <Item title="静态文本" state={r.missingKeys ? 'warn' : 'good'}
          detail={'交叉检查新增 ' + r.supplemental.toLocaleString() + ' 条待译原文。' + (r.missingKeys ? '当前补丁缺少 ' + r.missingKeys + ' 条，请更新或补全补丁。' : '已识别的原文均有对应条目。')} />
        {hasFlow(flow) && <Item title="动态文本" state={flow.partial || flow.unknown || flow.truncated ? 'unknown' : 'good'}
          detail={'追踪新增 ' + flow.added.toLocaleString() + ' 条。部分解析 ' + flow.partial.toLocaleString() +
            ' 处，未解析 ' + flow.unknown.toLocaleString() + ' 处。' + (flow.truncated ? '达到分析上限。' : '') +
            '详见“兼容性详情”。'} />}
        <Item title="中文字体" state={r.uncheckedFonts ? 'unknown' : 'good'}
          detail={'已配置 ' + r.fallbacks + ' 款自定义字体回退。' + (r.uncheckedFonts ? r.uncheckedFonts + ' 处字体仍需确认。' : '中文字体默认使用正体。')} />
        {!p && <Item title="尚未验证游戏显示" state="unknown" detail={r.note || '隔离回放不可用，请检查安装包是否完整。'} />}
        {p && <>
          <Item title="主菜单与开场" state={p.complete && p.menu && p.opening ? 'good' : 'unknown'}
            detail={['主菜单' + (p.menu ? '已显示' : '未验证'), '开场' + (p.opening ? '已显示' : '未验证'),
              p.input ? '已到输入框' : '', p.dialogue ? '已到对白' : '', !p.complete ? '回放未完成' : ''].filter(Boolean).join(' · ')} />
          <Item title="实际中文字形" state={p.missing || p.italic ? 'warn' : p.layouts ? 'good' : 'unknown'}
            detail={'观察到 ' + p.layouts + ' 次中文排版，缺字 ' + p.missing + ' 个，斜体 ' + p.italic + ' 处。' + (p.missingChars ? '缺字示例「' + p.missingChars + '」' : '')} />
          <Item title="回放中的疑似漏译" state={r.unmatched || r.repairable ? 'warn' : p.layouts ? 'good' : 'unknown'}
            detail={'可自动补译 ' + r.repairable + ' 条，另有 ' + r.unmatched + ' 条需核对，可能含名称、动态文字或受保护的条目。'} />
        </>}
      </ul>
      <p className="mt-1 text-xs leading-5 text-muted-foreground">
        {!hasFlow(flow) && r.uncertain > 0 && <>{r.uncertain} 处动态表达式无法静态确认。</>}
        未走到的分支和图片内文字不在抽查范围内。
      </p>
    </>}
    <div className="mt-auto pt-5">
      {confirm === 'paid' && r ? <div className="space-y-3 rounded-xl border border-amber-200 bg-amber-50 p-4">
        <p className="text-sm leading-6 text-amber-950">将调用 {settings?.model} 发送这些条目的原文和必要上下文，按当前设置计费。退出游戏后继续。合格译文会写入工作区，自动备份并更新补丁，然后复测。</p>
        <div className="flex justify-end gap-2">
          <Button variant="outline" onClick={() => setConfirm(null)}>取消</Button>
          <Button onClick={() => check('paid')}>确认补译 {r.repairable} 条</Button>
        </div>
      </div> : !discard && !busy && !confirm && <div className="flex flex-wrap items-center justify-end gap-2">
        <Button variant="outline" onClick={() => check()}><RotateCw />{r ? '重新检查' : '开始检查'}</Button>
        {!!r?.repairable && !!r.ticket && settings?.configured && <Button onClick={() => setConfirm('paid')}>自动补译并复测<ArrowRight /></Button>}
      </div>}
    </div>
  </Dialog>
}
