import { useState } from 'react'
import { CircleCheck, FolderOpen, Languages, Play } from 'lucide-react'
import type { Bridge, NativeChinese } from './bridge'
import { Button } from './components/ui/button'
import { describeError } from './workflow'

export const chineseLabels = {
  likely: '检测到较完整的中文翻译',
  partial: '检测到部分中文翻译',
  unknown: '发现中文资源，完整性未知',
  none: '未发现中文翻译',
}

const count = (value: number) => value.toLocaleString('zh-CN')

function storyMatch(info: NativeChinese) {
  return info.storyTotal
    ? `剧情标识匹配 ${count(info.storyMatched)} / ${count(info.storyTotal)}`
    : '无法确定剧情标识总数'
}

export function ChineseOffer({ info, api, canLaunch, details, proceed }: {
  info: NativeChinese, api: Bridge, canLaunch: boolean, details: () => void, proceed: () => void
}) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [started, setStarted] = useState(false)

  async function open() {
    setBusy(true)
    setError('')
    try {
      if (canLaunch) {
        await api.launchGame()
        setStarted(true)
      } else await api.openFolder()
    } catch (error) {
      setError(describeError(error, 'local'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section aria-label="游戏原有中文" className="mt-4 rounded-xl border border-emerald-100 bg-emerald-50/60 p-5">
      <h3 className="flex items-center gap-2 text-lg font-semibold text-emerald-800">
        <CircleCheck className="size-5" />{chineseLabels[info.status]}
      </h3>
      <p className="mt-2 text-[13px] text-muted-foreground tabular-nums">
        {storyMatch(info)}{info.hasSwitch && ' · 已发现语言切换入口'}{info.hasFont && ' · 中文目录附带字体'}
      </p>
      <p className="mt-3">{!canLaunch && '请从原来的 EXE 启动游戏。'}建议先在游戏的语言菜单中查看中文选项，无需调用模型。</p>
      <div className="mt-4 flex flex-wrap gap-2.5">
        <Button disabled={busy} onClick={open}>
          {canLaunch ? <><Play />启动游戏</> : <><FolderOpen />打开游戏目录</>}
        </Button>
        <Button disabled={busy} variant="outline" onClick={details}>查看详情</Button>
        <Button disabled={busy} variant="ghost" className="ml-auto text-primary" onClick={proceed}>仍要翻译</Button>
      </div>
      {error ? <p role="alert" className="mt-2 text-sm text-destructive wrap-anywhere">{error}</p>
        : started && <p role="status" className="mt-2 text-sm">已启动游戏。安装或修改补丁前请先退出。</p>}
    </section>
  )
}

export function ChineseSummary({ info, installed }: { info: NativeChinese, installed: boolean }) {
  return (
    <div className="mt-2 flex flex-wrap items-center gap-x-2 rounded-lg bg-accent px-3 py-2 text-[13px]">
      <strong className="flex items-center gap-1.5 text-accent-foreground"><Languages className="size-4" />{chineseLabels[info.status]}</strong>
      {installed ? '使用 DropLingo 补丁时，请切回游戏原始语言。'
        : info.status === 'partial' ? '部分文字可能仍为原文，请先在游戏中查看。' : '请先检查游戏的语言菜单，避免重复翻译。'}
    </div>
  )
}

export function ChineseEvidence({ info }: { info: NativeChinese }) {
  if (info.status === 'none') return null
  return (
    <section aria-label="中文识别依据" className="mt-3 space-y-1 rounded-xl bg-background p-3 text-[13px] leading-relaxed tabular-nums wrap-anywhere">
      <h3 className="font-semibold">{chineseLabels[info.status]}{info.language && ' · ' + info.language}</h3>
      <p>{storyMatch(info)}，含汉字的译文 {count(info.storyTranslated)} 条。</p>
      <p>字符串表匹配 {count(info.stringsMatched)} 条，含汉字的译文 {count(info.stringsTranslated)} 条。</p>
      <p>空译文 {count(info.empty)} 条 · 原译相同 {count(info.unchanged)} 条</p>
      <p>{info.hasSwitch ? '发现' : '未发现'}语言切换入口 · 中文目录{info.hasFont ? '附带' : '未发现'}字体</p>
      {info.limited && <p className="text-amber-800">存在重复键或分析已达上限，无法判断翻译是否完整。</p>}
      <p className="text-muted-foreground">标识匹配不代表译文完整或准确。请在游戏中检查中文选项和实际显示。</p>
    </section>
  )
}
