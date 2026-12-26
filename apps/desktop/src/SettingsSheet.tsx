import { useState } from 'react'
import { CheckCircle2, Eye, EyeOff, LoaderCircle, ShieldCheck } from 'lucide-react'
import type { Bridge, Game, Mode, Settings, SettingsInput } from './bridge'
import { BudgetControls, prices, toPolicy } from './BudgetControls'
import { MemorySettings } from './MemorySettings'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'
import { Dialog } from './components/ui/dialog'
import { changeEndpoint, describeError } from './workflow'

type Props = {
  api: Bridge
  openBudget?: boolean
  game?: Game | null
  onClear?: () => void
  settings: Settings
  mode: Mode
  draftSource?: string
  onForget: () => void
  onSave: (settings: Settings) => Promise<void>
  onDismiss: () => void
}

export function SettingsSheet({ api, openBudget, settings, game, mode, draftSource, onSave, onDismiss, onClear, onForget }: Props) {
  const [fields, setFields] = useState(() => prices(settings.policy))
  const policy = toPolicy(fields)
  const [draft, setDraft] = useState<SettingsInput>({
    model: settings.model, baseUrl: settings.baseUrl,
    rememberKey: settings.rememberKey, apiKey: '',
  })
  const [visible, setVisible] = useState(false)
  const [busy, setBusy] = useState<'test' | 'save' | 'reset' | null>(null)
  const [feedback, setFeedback] = useState<{ ok: boolean, text: string }>()
  const hasKey = settings.hasKey && settings.baseUrl === draft.baseUrl.trim()
  const enabled = !!draft.model.trim() && !!draft.baseUrl.trim() && !busy && typeof policy !== 'string'

  function update(fields: Partial<SettingsInput>) {
    setDraft({ ...draft, ...fields })
    setFeedback(undefined)
  }

  async function submit(mode: 'test' | 'save') {
    if (!enabled) return
    setBusy(mode)
    setFeedback(undefined)
    const input: SettingsInput = { ...draft, model: draft.model.trim(), baseUrl: draft.baseUrl.trim() }
    if (settings.policy || Object.values(fields).some(Boolean)) input.policy = policy
    try {
      if (mode === 'save') {
        await onSave(await api.saveSettings(input))
      } else {
        await api.testConnection(input)
        setFeedback({ ok: true, text: '连接成功，模型已返回有效译文。' })
      }
    } catch (error) {
      setFeedback({ ok: false, text: describeError(error) })
    } finally {
      setBusy(null)
    }
  }

  return (
    <Dialog
      sheet title="模型设置" description="使用你自己的 OpenAI 兼容接口。"
      locked={busy === 'save' || busy === 'reset'} onDismiss={onDismiss}
    >
      <form className="mt-5 flex min-h-0 grow flex-col gap-4" onSubmit={e => { e.preventDefault(); void submit('save') }}>
        <div className="-mx-1 min-h-0 overflow-y-auto p-1">
          <fieldset disabled={!!busy} className="grid min-w-0 gap-4">
            <div className="grid gap-1.5">
              <label className="font-semibold" htmlFor="url">Base URL</label>
              <Input id="url" placeholder="https://api.example.com/v1" spellCheck={false}
                value={draft.baseUrl} autoComplete="off"
                onChange={e => update(changeEndpoint(draft, e.target.value))} />
            </div>
            <div className="grid gap-1.5">
              <label className="font-semibold" htmlFor="key">API Key</label>
              <div className="relative">
                <Input id="key" type={visible ? 'text' : 'password'} className="pr-11"
                  placeholder={hasKey ? '已配置，留空沿用当前密钥' : '输入密钥，本机服务可留空'}
                  value={draft.apiKey} spellCheck={false} autoComplete="off"
                  onChange={e => update({ apiKey: e.target.value })} />
                <Button type="button" variant="ghost" size="icon" className="absolute top-0.5 right-1"
                  aria-label={visible ? '隐藏密钥' : '显示密钥'} onClick={() => setVisible(!visible)}>
                  {visible ? <EyeOff /> : <Eye />}
                </Button>
              </div>
            </div>
            <div className="grid gap-1.5">
              <label className="font-semibold" htmlFor="model">模型名称</label>
              <Input id="model" autoComplete="off" spellCheck={false} placeholder="例如 deepseek-chat"
                value={draft.model} onChange={e => update({ model: e.target.value })} />
            </div>
            <div>
              <label className="flex cursor-pointer items-center gap-2">
                <input type="checkbox" className="size-4 accent-primary" checked={draft.rememberKey}
                  onChange={e => update({ rememberKey: e.target.checked })} />
                记住 API Key
              </label>
              <p className="mt-1.5 flex items-center gap-1 text-xs text-muted-foreground">
                <ShieldCheck className="size-4" />
                {draft.rememberKey ? '密钥将保存在 Windows 凭据管理器中。' : '仅本次使用密钥，退出应用后需重新输入。'}
              </p>
            </div>
            <BudgetControls api={api} initiallyOpen={openBudget} game={game} fields={fields} edit={values => { setFields(values); setFeedback(undefined) }}
              locked={!!busy} onClear={onClear} resetBusy={active => setBusy(active ? 'reset' : null)} />
            {game && <MemorySettings api={api} game={game} mode={mode} draftSource={draftSource} onForget={onForget}
              resetBusy={active => setBusy(active ? 'reset' : null)} />}
          </fieldset>
        </div>
        {feedback && (
          <p role={feedback.ok ? 'status' : 'alert'}
            className={feedback.ok ? 'flex items-center gap-2 text-emerald-700' : 'text-destructive'}>
            {feedback.ok && <CheckCircle2 className="size-4" />}
            {feedback.text}
          </p>
        )}
        <div className="mt-auto shrink-0">
          <p className="mb-3 text-xs leading-relaxed text-muted-foreground">
            测试连接会发送示例文本，可能计费，不计入游戏预算。
          </p>
          <div className="grid grid-cols-2 gap-3">
            <Button type="button" variant="outline" disabled={!enabled} onClick={() => submit('test')}>
              {busy === 'test' && <LoaderCircle className="animate-spin" />}
              {busy === 'test' ? '正在测试' : '测试连接'}
            </Button>
            <Button type="submit" disabled={!enabled}>
              {busy === 'save' ? '正在保存' : '保存设置'}
            </Button>
          </div>
        </div>
      </form>
    </Dialog>
  )
}
