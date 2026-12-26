import { useState, type ReactNode } from 'react'
import { FlaskConical, Play } from 'lucide-react'
import type { Calibration, Settings, Task } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { Input } from './components/ui/input'
import { ForecastDetails } from './Forecast'
import { UsageLine } from './UsageStats'
import { RecoveryCounts } from './Recovery'

export function TrialButton({ open, small, disabled }: { open: () => void; small?: boolean; disabled?: boolean }) {
  return <Button variant="outline" size={small ? 'default' : 'lg'} disabled={disabled}
    className={small ? 'px-3' : 'rounded-xl'} onClick={open}>
    <FlaskConical className={small ? 'max-[920px]:hidden' : 'size-[18px]'} />试译并估算
  </Button>
}

const fields = [
  { key: 'batches', label: '试译批次', min: 1, max: 32 },
  { key: 'tokens', label: 'Token 上限', min: 10000, max: 2000000 },
  { key: 'requests', label: '请求上限', min: 1, max: 128 },
] as const

export function TrialDialog({ settings, quality, warning, dismiss, start }: {
  settings: Settings; quality?: boolean; warning: ReactNode; dismiss: () => void; start: (limits: Calibration) => void
}) {
  const [values, setValues] = useState({ batches: '6', tokens: '60000', requests: '20' })
  const invalid = fields.find(({ key, min, max }) => !/^\d+$/.test(values[key]) || +values[key] < min || +values[key] > max)
  return <Dialog title="试译并估算" className="w-[520px]" onDismiss={dismiss}
    description="从不同类型和长度的文本中选择完整批次，试译后更新估算并停下。译文保存到本地，继续翻译时复用，不会自动安装补丁。">
    <div className="mt-4 grid grid-cols-3 gap-3">
      {fields.map(({ key, min, max, label }) => <label key={key} className="grid gap-1 text-[13px]">
        {label}
        <Input aria-label={label} aria-invalid={invalid?.key === key} inputMode="numeric" value={values[key]}
          onChange={e => setValues({ ...values, [key]: e.target.value })} />
        <span className="text-xs text-muted-foreground">{min.toLocaleString()} – {max.toLocaleString()}</span>
      </label>)}
    </div>
    {invalid && <p role="alert" className="mt-2 text-xs text-destructive">{invalid.label}应为范围内的整数。</p>}
    <div className="mt-4 grid gap-1 rounded-lg bg-background p-3 text-[13px] leading-relaxed text-muted-foreground">
      <p className="wrap-anywhere font-medium text-foreground">{settings.model} · {settings.baseUrl}</p>
      <p>将发送相关游戏文本，可能计费。试译另设上限，同时计入本游戏预算。任一上限不足会停止。{quality && '此前的 AI 分析按实际调用单独计费。'}</p>
    </div>
    {warning}
    <div className="mt-5 flex justify-end gap-2">
      <Button variant="outline" onClick={dismiss}>取消</Button>
      <Button disabled={!!invalid} onClick={() => start({ batches: +values.batches, tokens: +values.tokens, requests: +values.requests })}>
        <FlaskConical />开始试译
      </Button>
    </div>
  </Dialog>
}

export function TrialResult({ task, settings, dismiss, resume }: {
  task: Task; settings: Settings; dismiss: () => void; resume: () => void
}) {
  const expert = task.options.mode === 'expert'
  return <Dialog title="试译结果" className="w-[490px]" onDismiss={dismiss}
    description={(task.done ? task.done.toLocaleString() + ' 条已保存' : '尚无通过校验的条目') + '，未安装补丁。' +
      (task.done === task.total ? '请继续完成检查。' : '继续时会复用已保存的译文和初译草稿，后续调用仍可能计费。')}>
    <RecoveryCounts recovery={task.recovery} className="mt-3" />
    {!!task.warnings?.length && (
      <div className="mt-3 max-h-20 overflow-y-auto rounded-lg bg-amber-50 px-3 py-2 text-[13px] text-amber-900">
        {task.warnings.map((message, index) => <p key={index}>{message}</p>)}
      </div>
    )}
    {task.forecast && <ForecastDetails forecast={task.forecast} policy={settings.policy} remaining />}
    <div className="mt-4"><UsageLine usage={task.usage} /></div>
    <div className="mt-5 flex justify-end gap-2">
      <Button variant="outline" onClick={dismiss}>稍后继续</Button>
      <Button onClick={resume}><Play />{expert ? '继续翻译' : '继续汉化'}</Button>
    </div>
  </Dialog>
}
